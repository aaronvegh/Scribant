//! An org's mail domains, their DKIM keys, and external addresses on them (spec 6.8, 8.3,
//! 10.1).
//!
//! A domain belongs to one org on the whole instance, since mail coming in is routed by its
//! domain. Each has a DKIM key, made by the server and sealed under the org key; the store
//! keeps it sealed and never opens it. An external address is a local part on one of the org's
//! domains, delivered to a mailbox: a person's own, made the first time it is needed, or a
//! role mailbox. Only Owners and Admins manage them ([`OrgAction::ManageMail`]).

use scribant_authz::OrgAction;
use scribant_model::{ObjectId, OrgId, PrincipalId, builtin};
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::access::Authz;
use crate::audit;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::mail::Mailbox;

/// The longest domain name (RFC 1035).
pub const MAX_DOMAIN_CHARS: usize = 253;

/// The longest local part of an external address, as for a role mailbox's address.
pub const MAX_LOCAL_PART_CHARS: usize = 64;

/// Checks a mail domain's name, and returns it in lower case without a final dot: at most
/// [`MAX_DOMAIN_CHARS`] characters, in at least two dot-separated labels of 1 to 63 letters,
/// digits and hyphens that neither start nor end with a hyphen, the last not all digits.
///
/// # Errors
/// [`StoreError::InvalidName`] if it is not such a name.
pub fn check_mail_domain(name: &str) -> Result<String> {
    let name = name.trim();
    let name = name.strip_suffix('.').unwrap_or(name).to_ascii_lowercase();
    let label_ok = |label: &str| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    let labels: Vec<&str> = name.split('.').collect();
    let ok = name.len() <= MAX_DOMAIN_CHARS
        && labels.len() >= 2
        && labels.iter().all(|l| label_ok(l))
        && labels
            .last()
            .is_some_and(|tld| !tld.bytes().all(|b| b.is_ascii_digit()));
    if ok {
        Ok(name)
    } else {
        Err(StoreError::InvalidName(format!(
            "not a mail domain: {name:?}; a domain is at most {MAX_DOMAIN_CHARS} characters, \
             in two or more labels of letters, digits and hyphens, such as example.com"
        )))
    }
}

/// Checks an external address's local part, and returns it in lower case: 1 to
/// [`MAX_LOCAL_PART_CHARS`] lower-case letters, digits, `.`, `_` and `-`, starting with a
/// letter or digit, as a role mailbox's address.
///
/// # Errors
/// [`StoreError::InvalidName`] if it is not such a part.
pub fn check_local_part(local: &str) -> Result<String> {
    let local = local.trim().to_ascii_lowercase();
    let ok = (1..=MAX_LOCAL_PART_CHARS).contains(&local.len())
        && local
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && local.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'_' || b == b'-'
        });
    if ok {
        Ok(local)
    } else {
        Err(StoreError::InvalidName(format!(
            "not an address's local part: {local:?}; it takes 1 to {MAX_LOCAL_PART_CHARS} \
             letters, digits, `.`, `_` and `-`, starting with a letter or digit"
        )))
    }
}

/// Splits an external address into its local part and domain, each checked and in lower
/// case.
///
/// # Errors
/// [`StoreError::InvalidName`] if it is not `local@domain`, or either part is not valid.
pub fn split_address(address: &str) -> Result<(String, String)> {
    let Some((local, domain)) = address.trim().rsplit_once('@') else {
        return Err(StoreError::InvalidName(format!(
            "not an address: {address:?}; give it as local@domain"
        )));
    };
    Ok((check_local_part(local)?, check_mail_domain(domain)?))
}

/// A new domain's DKIM key, made and sealed by the server.
#[derive(Clone, PartialEq, Eq)]
pub struct NewDkimKey {
    /// The selector it is published under, at `<selector>._domainkey.<domain>`.
    pub selector: String,
    /// The public key, as a DER `SubjectPublicKeyInfo`.
    pub public_key: Vec<u8>,
    /// The private key, sealed under the org key bound to the domain's id.
    pub sealed: Vec<u8>,
    /// The version of the org key it is sealed under.
    pub key_version: u32,
}

impl std::fmt::Debug for NewDkimKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewDkimKey")
            .field("selector", &self.selector)
            .field("key_version", &self.key_version)
            .finish_non_exhaustive()
    }
}

/// A domain to add.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMailDomain {
    /// Its id, chosen by the caller, who seals the DKIM key bound to it.
    pub id: Uuid,
    /// Its name.
    pub name: String,
    /// Its first DKIM key.
    pub dkim: NewDkimKey,
}

/// One of the org's mail domains.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailDomain {
    /// Its id.
    pub id: Uuid,
    /// Its name, in lower case.
    pub name: String,
    /// When it was added.
    pub created_at: OffsetDateTime,
    /// Who added it.
    pub created_by: PrincipalId,
    /// When its DNS records were last checked, if ever.
    pub checked_at: Option<OffsetDateTime>,
    /// When a check last found every record right, if the last check did.
    pub verified_at: Option<OffsetDateTime>,
    /// What the last check found, as the server recorded it.
    pub last_check: Option<Value>,
    /// The active DKIM key's selector.
    pub dkim_selector: String,
    /// The active DKIM key's public key, as a DER `SubjectPublicKeyInfo`.
    pub dkim_public_key: Vec<u8>,
}

/// A domain's active DKIM key, still sealed: what signing mail needs (spec 6.8).
#[derive(Clone, PartialEq, Eq)]
pub struct DkimKey {
    /// The domain's id, which the key is sealed bound to.
    pub domain: Uuid,
    /// The selector it is published under.
    pub selector: String,
    /// The public key, as a DER `SubjectPublicKeyInfo`.
    pub public_key: Vec<u8>,
    /// The private key, sealed under the org key.
    pub sealed: Vec<u8>,
    /// The version of the org key it is sealed under.
    pub key_version: u32,
}

impl std::fmt::Debug for DkimKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DkimKey")
            .field("domain", &self.domain)
            .field("selector", &self.selector)
            .field("key_version", &self.key_version)
            .finish_non_exhaustive()
    }
}

/// Where an external address delivers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressTarget {
    /// A person's own mailbox, made now if they have none.
    User(PrincipalId),
    /// A mailbox, such as a role mailbox.
    Mailbox(ObjectId),
}

/// An external address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailAddress {
    /// The whole address, `local@domain`.
    pub address: String,
    /// The mailbox it delivers to.
    pub mailbox: ObjectId,
    /// For a personal mailbox, its user.
    pub user: Option<PrincipalId>,
    /// For a role mailbox, its internal address, without the `@`.
    pub role_address: Option<String>,
    /// When it was added.
    pub created_at: OffsetDateTime,
    /// Who added it.
    pub created_by: PrincipalId,
    /// Whether its domain is verified, so that mail can go out from it.
    pub verified: bool,
    /// Whether its mailbox's mail goes out from it: the one chosen, or else the oldest on a
    /// verified domain.
    pub sends: bool,
}

const DOMAIN_COLUMNS: &str = "d.id, d.name, d.created_at, d.created_by, d.checked_at, \
     d.verified_at, d.last_check, k.selector, k.public_key";

const DOMAIN_FROM: &str = "mail_domains d \
     JOIN dkim_keys k ON k.domain_id = d.id AND k.org_id = d.org_id AND k.active";

fn domain_row(row: &sqlx::postgres::PgRow) -> Result<MailDomain> {
    Ok(MailDomain {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        created_at: row.try_get("created_at")?,
        created_by: PrincipalId::from_uuid(row.try_get("created_by")?),
        checked_at: row.try_get("checked_at")?,
        verified_at: row.try_get("verified_at")?,
        last_check: row.try_get("last_check")?,
        dkim_selector: row.try_get("selector")?,
        dkim_public_key: row.try_get("public_key")?,
    })
}

const ADDRESS_COLUMNS: &str = "a.local_part || '@' || d.name AS address, a.mailbox_id, \
     o.body->>'user' AS user_id, o.body->>'address' AS role_address, a.created_at, a.created_by, \
     d.verified_at IS NOT NULL AS verified";

/// The order of a mailbox's addresses `a` on verified domains by which its mail goes out from:
/// the first is the one.
pub(crate) const SENDS_FIRST: &str = "a.sends DESC, a.created_at, a.local_part, a.domain_id";

const ADDRESS_FROM: &str = "mail_addresses a \
     JOIN mail_domains d ON d.id = a.domain_id AND d.org_id = a.org_id \
     JOIN objects o ON o.id = a.mailbox_id AND o.org_id = a.org_id";

/// Every external address of the org, as `address_row` reads it.
fn addresses_sql() -> String {
    format!(
        "SELECT {ADDRESS_COLUMNS}, d.name AS domain, a.local_part, \
         d.verified_at IS NOT NULL AND row_number() OVER \
         (PARTITION BY a.mailbox_id, d.verified_at IS NOT NULL ORDER BY {SENDS_FIRST}) = 1 AS sends \
         FROM {ADDRESS_FROM}"
    )
}

fn address_row(row: &sqlx::postgres::PgRow) -> Result<MailAddress> {
    let user = row
        .try_get::<Option<String>, _>("user_id")?
        .map(|u| {
            u.parse::<PrincipalId>()
                .map_err(|_| StoreError::Corrupt(format!("the mailbox's user `{u}`")))
        })
        .transpose()?;
    Ok(MailAddress {
        address: row.try_get("address")?,
        mailbox: ObjectId::from_uuid(row.try_get("mailbox_id")?),
        user,
        role_address: row.try_get("role_address")?,
        created_at: row.try_get("created_at")?,
        created_by: PrincipalId::from_uuid(row.try_get("created_by")?),
        verified: row.try_get("verified")?,
        sends: row.try_get("sends")?,
    })
}

async fn domain_named(tx: &mut Transaction<'_, Postgres>, name: &str) -> Result<MailDomain> {
    let name = check_mail_domain(name)?;
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {DOMAIN_COLUMNS} FROM {DOMAIN_FROM} WHERE d.name = $1"
    )))
    .bind(&name)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(StoreError::NoSuchMailDomain(name))?;
    domain_row(&row)
}

async fn address_named(
    tx: &mut Transaction<'_, Postgres>,
    local: &str,
    domain: &str,
) -> Result<Option<MailAddress>> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT * FROM ({}) every WHERE local_part = $1 AND domain = $2",
        addresses_sql()
    )))
    .bind(local)
    .bind(domain)
    .fetch_optional(&mut **tx)
    .await?
    .as_ref()
    .map(address_row)
    .transpose()
}

fn i32_of(version: u32) -> Result<i32> {
    i32::try_from(version)
        .map_err(|_| StoreError::Corrupt("an org key version out of range".into()))
}

impl Store {
    /// A read for an Owner or Admin who may manage mail.
    async fn mail_admin_read(
        &self,
        ctx: &PermissionContext,
    ) -> Result<Transaction<'static, Postgres>> {
        let mut tx = self.begin(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        Authz::load(&mut tx, ctx, &registry, self.now())
            .await?
            .require_org(OrgAction::ManageMail)?;
        Ok(tx)
    }

    /// Checks that the actor may manage the org's mail domains and addresses, before the
    /// server does the work of making a DKIM key. Adding the domain checks again.
    ///
    /// # Errors
    /// If the actor is not an active Owner or Admin.
    pub async fn may_manage_mail(&self, ctx: &PermissionContext) -> Result<()> {
        self.mail_admin_read(ctx).await?.commit().await?;
        Ok(())
    }

    /// Adds a mail domain with its first DKIM key (spec 6.8). Needs an Owner or Admin.
    ///
    /// # Errors
    /// If the actor may not, the name is not valid, any org on the instance has it already,
    /// or the database fails.
    #[tracing::instrument(skip(self, new), fields(org = %ctx.org(), domain = %new.name))]
    pub async fn add_mail_domain(
        &self,
        ctx: &PermissionContext,
        new: &NewMailDomain,
    ) -> Result<MailDomain> {
        let name = check_mail_domain(&new.name)?;
        let (mut tx, now) = self.org_write(ctx, OrgAction::ManageMail).await?;
        let inserted = sqlx::query(
            "INSERT INTO mail_domains (org_id, id, name, created_at, created_by) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(ctx.org().as_uuid())
        .bind(new.id)
        .bind(&name)
        .bind(now)
        .bind(ctx.actor().as_uuid())
        .execute(&mut *tx)
        .await;
        if let Err(sqlx::Error::Database(e)) = &inserted
            && e.is_unique_violation()
        {
            return Err(StoreError::MailDomainTaken(name));
        }
        inserted?;
        sqlx::query(
            "INSERT INTO dkim_keys (org_id, domain_id, selector, public_key, sealed, key_version, \
             created_at, active) VALUES ($1, $2, $3, $4, $5, $6, $7, true)",
        )
        .bind(ctx.org().as_uuid())
        .bind(new.id)
        .bind(&new.dkim.selector)
        .bind(&new.dkim.public_key)
        .bind(&new.dkim.sealed)
        .bind(i32_of(new.dkim.key_version)?)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        audit::append(
            &mut tx,
            audit::Record {
                org: ctx.org(),
                actor: Some(ctx.actor()),
                action: "mail_domain_added",
                object: None,
                details: json!({
                    "domain": new.id,
                    "name": name,
                    "dkim_selector": new.dkim.selector,
                }),
                event_seq: None,
            },
        )
        .await?;
        let domain = domain_named(&mut tx, &name).await?;
        tx.commit().await?;
        tracing::info!(domain = %name, "mail domain added");
        Ok(domain)
    }

    /// The org's mail domains, by name. Needs an Owner or Admin.
    ///
    /// # Errors
    /// If the actor may not, or the database fails.
    pub async fn mail_domains(&self, ctx: &PermissionContext) -> Result<Vec<MailDomain>> {
        let mut tx = self.mail_admin_read(ctx).await?;
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {DOMAIN_COLUMNS} FROM {DOMAIN_FROM} ORDER BY d.name"
        )))
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        rows.iter().map(domain_row).collect()
    }

    /// One of the org's mail domains, by name. Needs an Owner or Admin.
    ///
    /// # Errors
    /// If the actor may not, the org has no such domain, or the database fails.
    pub async fn mail_domain(&self, ctx: &PermissionContext, name: &str) -> Result<MailDomain> {
        let mut tx = self.mail_admin_read(ctx).await?;
        let domain = domain_named(&mut tx, name).await?;
        tx.commit().await?;
        Ok(domain)
    }

    /// Records what a check of a domain's DNS records found (spec 6.8): `found`, as the server
    /// describes it, and whether every record was right, which sets `verified_at` to now, or
    /// clears it. Needs an Owner or Admin.
    ///
    /// # Errors
    /// If the actor may not, the org has no such domain, or the database fails.
    #[tracing::instrument(skip(self, found), fields(org = %ctx.org()))]
    pub async fn record_mail_domain_check(
        &self,
        ctx: &PermissionContext,
        name: &str,
        found: &Value,
        verified: bool,
    ) -> Result<MailDomain> {
        let (mut tx, now) = self.org_write(ctx, OrgAction::ManageMail).await?;
        let domain = domain_named(&mut tx, name).await?;
        sqlx::query(
            "UPDATE mail_domains SET checked_at = $2, last_check = $3, \
             verified_at = CASE WHEN $4 THEN $2 END WHERE id = $1",
        )
        .bind(domain.id)
        .bind(now)
        .bind(found)
        .bind(verified)
        .execute(&mut *tx)
        .await?;
        if verified != domain.verified_at.is_some() {
            audit::append(
                &mut tx,
                audit::Record {
                    org: ctx.org(),
                    actor: Some(ctx.actor()),
                    action: if verified {
                        "mail_domain_verified"
                    } else {
                        "mail_domain_unverified"
                    },
                    object: None,
                    details: json!({ "domain": domain.id, "name": domain.name, "found": found }),
                    event_seq: None,
                },
            )
            .await?;
        }
        let domain = domain_named(&mut tx, &domain.name).await?;
        tx.commit().await?;
        Ok(domain)
    }

    /// Removes a mail domain and its DKIM keys. Refused while any address is on it. Needs an
    /// Owner or Admin.
    ///
    /// # Errors
    /// If the actor may not, the org has no such domain, addresses are on it, or the database
    /// fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn remove_mail_domain(&self, ctx: &PermissionContext, name: &str) -> Result<()> {
        let (mut tx, _) = self.org_write(ctx, OrgAction::ManageMail).await?;
        let domain = domain_named(&mut tx, name).await?;
        let used: i64 =
            sqlx::query_scalar("SELECT count(*) FROM mail_addresses WHERE domain_id = $1")
                .bind(domain.id)
                .fetch_one(&mut *tx)
                .await?;
        if used > 0 {
            return Err(StoreError::MailRefused(format!(
                "{} still has {used} address(es); remove them first",
                domain.name
            )));
        }
        sqlx::query("DELETE FROM mail_domains WHERE id = $1")
            .bind(domain.id)
            .execute(&mut *tx)
            .await?;
        audit::append(
            &mut tx,
            audit::Record {
                org: ctx.org(),
                actor: Some(ctx.actor()),
                action: "mail_domain_removed",
                object: None,
                details: json!({ "domain": domain.id, "name": domain.name }),
                event_seq: None,
            },
        )
        .await?;
        tx.commit().await?;
        tracing::info!(domain = %domain.name, "mail domain removed");
        Ok(())
    }

    /// Gives `target` the external address `address`, on one of the org's domains (spec 6.8).
    /// A person's own mailbox is made now if they have none. Needs an Owner or Admin.
    ///
    /// # Errors
    /// If the actor may not, the address is not valid or is taken, its domain is not the
    /// org's, the person is not an active user, the mailbox is not one, or the database fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn add_mail_address(
        &self,
        ctx: &PermissionContext,
        address: &str,
        target: AddressTarget,
    ) -> Result<MailAddress> {
        let (local, domain_name) = split_address(address)?;
        let mut write = self.write(ctx).await?;
        write.authz.require_org(OrgAction::ManageMail)?;
        let domain = domain_named(&mut write.tx, &domain_name).await?;
        let mailbox = match target {
            AddressTarget::User(user) => write.personal_mailbox(user).await?.id,
            AddressTarget::Mailbox(id) => {
                let object = crate::objects::fetch(&mut write.tx, id).await?;
                if object.type_ref.name != builtin::mail_mailbox() {
                    return Err(StoreError::MailRefused(format!("{id} is not a mailbox")));
                }
                if object.state != scribant_model::State::Live {
                    return Err(StoreError::NotLive {
                        id,
                        state: object.state,
                    });
                }
                id
            }
        };
        let inserted = sqlx::query(
            "INSERT INTO mail_addresses (org_id, domain_id, local_part, mailbox_id, created_at, \
             created_by) VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(ctx.org().as_uuid())
        .bind(domain.id)
        .bind(&local)
        .bind(mailbox.as_uuid())
        .bind(write.now)
        .bind(ctx.actor().as_uuid())
        .execute(&mut *write.tx)
        .await;
        if let Err(sqlx::Error::Database(e)) = &inserted
            && e.is_unique_violation()
        {
            return Err(StoreError::MailRefused(format!(
                "{local}@{domain_name} is already taken"
            )));
        }
        inserted?;
        audit::append(
            &mut write.tx,
            audit::Record {
                org: ctx.org(),
                actor: Some(ctx.actor()),
                action: "mail_address_added",
                object: Some(mailbox),
                details: json!({ "address": format!("{local}@{domain_name}") }),
                event_seq: None,
            },
        )
        .await?;
        let added = address_named(&mut write.tx, &local, &domain_name)
            .await?
            .ok_or_else(|| StoreError::Corrupt("an address just added is gone".into()))?;
        write.commit().await?;
        Ok(added)
    }

    /// The org's external addresses, by domain and then local part. Needs an Owner or Admin.
    ///
    /// # Errors
    /// If the actor may not, or the database fails.
    pub async fn mail_addresses(&self, ctx: &PermissionContext) -> Result<Vec<MailAddress>> {
        let mut tx = self.mail_admin_read(ctx).await?;
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "{} ORDER BY d.name, a.local_part",
            addresses_sql()
        )))
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        rows.iter().map(address_row).collect()
    }

    /// Chooses `address` as the one its mailbox's mail goes out from, from now on (spec 8.3).
    /// What was sent stays as it went. Needs an Owner or Admin.
    ///
    /// # Errors
    /// If the actor may not, the org has no such address, its domain is not verified, or the
    /// database fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn send_mail_from(
        &self,
        ctx: &PermissionContext,
        address: &str,
    ) -> Result<MailAddress> {
        let (local, domain) = split_address(address)?;
        let (mut tx, _) = self.org_write(ctx, OrgAction::ManageMail).await?;
        let missing = || StoreError::NoSuchMailAddress(format!("{local}@{domain}"));
        let found = address_named(&mut tx, &local, &domain)
            .await?
            .ok_or_else(missing)?;
        if !found.verified {
            return Err(StoreError::MailRefused(format!(
                "mail cannot go out from {} until {domain} is verified",
                found.address
            )));
        }
        // One at a time, as the index asks: the one before lets go first.
        sqlx::query("UPDATE mail_addresses SET sends = false WHERE mailbox_id = $1 AND sends")
            .bind(found.mailbox.as_uuid())
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE mail_addresses a SET sends = true FROM mail_domains d \
             WHERE d.id = a.domain_id AND a.local_part = $1 AND d.name = $2",
        )
        .bind(&local)
        .bind(&domain)
        .execute(&mut *tx)
        .await?;
        audit::append(
            &mut tx,
            audit::Record {
                org: ctx.org(),
                actor: Some(ctx.actor()),
                action: "mail_address_chosen",
                object: Some(found.mailbox),
                details: json!({ "address": found.address }),
                event_seq: None,
            },
        )
        .await?;
        let chosen = address_named(&mut tx, &local, &domain)
            .await?
            .ok_or_else(missing)?;
        tx.commit().await?;
        Ok(chosen)
    }

    /// Takes an external address away; mail to it is then refused. Its mailbox stays. Needs an
    /// Owner or Admin.
    ///
    /// # Errors
    /// If the actor may not, the org has no such address, or the database fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn remove_mail_address(&self, ctx: &PermissionContext, address: &str) -> Result<()> {
        let (local, domain) = split_address(address)?;
        let (mut tx, _) = self.org_write(ctx, OrgAction::ManageMail).await?;
        let found = address_named(&mut tx, &local, &domain)
            .await?
            .ok_or_else(|| StoreError::NoSuchMailAddress(format!("{local}@{domain}")))?;
        sqlx::query(
            "DELETE FROM mail_addresses a USING mail_domains d \
             WHERE d.id = a.domain_id AND a.local_part = $1 AND d.name = $2",
        )
        .bind(&local)
        .bind(&domain)
        .execute(&mut *tx)
        .await?;
        audit::append(
            &mut tx,
            audit::Record {
                org: ctx.org(),
                actor: Some(ctx.actor()),
                action: "mail_address_removed",
                object: Some(found.mailbox),
                details: json!({ "address": found.address }),
                event_seq: None,
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// The mailbox mail to `address` is delivered to in `org`, if the address is one of the
    /// org's, on one of its domains: for the SMTP gateway, which acts for the instance rather
    /// than a person (spec 6.8). An address that is not valid is simply not found.
    ///
    /// # Errors
    /// If the database fails.
    #[tracing::instrument(skip(self))]
    pub async fn mailbox_for_external_address(
        &self,
        org: OrgId,
        address: &str,
    ) -> Result<Option<Mailbox>> {
        let Ok((local, domain)) = split_address(address) else {
            return Ok(None);
        };
        let mut tx = self.begin(org).await?;
        let found = mailbox_at(&mut tx, &local, &domain).await?;
        tx.commit().await?;
        Ok(found)
    }

    /// The mailbox with the external address `address`, for a member addressing mail to it: so
    /// that mail to one of the org's own addresses goes to its mailbox, never out and back in
    /// (spec 8.3). `None` if the address is not on one of the org's domains, or no mailbox has
    /// it.
    ///
    /// # Errors
    /// If the actor is not an active member.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn mailbox_with_address(
        &self,
        ctx: &PermissionContext,
        address: &scribant_model::EmailAddress,
    ) -> Result<Option<Mailbox>> {
        let mut tx = self.begin(ctx.org()).await?;
        Self::require_member(&mut tx, ctx).await?;
        let found = mailbox_at(&mut tx, address.local(), address.domain()).await?;
        tx.commit().await?;
        Ok(found)
    }

    /// The active DKIM key of `org`'s domain `name`, still sealed, if the org has that domain:
    /// for signing mail going out (spec 6.8), which the server does for the instance.
    ///
    /// # Errors
    /// If the database fails, or the stored key version is out of range.
    #[tracing::instrument(skip(self))]
    pub async fn active_dkim_key(&self, org: OrgId, name: &str) -> Result<Option<DkimKey>> {
        let Ok(name) = check_mail_domain(name) else {
            return Ok(None);
        };
        let mut tx = self.begin(org).await?;
        let row = sqlx::query(
            "SELECT k.domain_id, k.selector, k.public_key, k.sealed, k.key_version \
             FROM dkim_keys k JOIN mail_domains d ON d.id = k.domain_id AND d.org_id = k.org_id \
             WHERE k.org_id = $1 AND d.name = $2 AND k.active",
        )
        .bind(org.as_uuid())
        .bind(&name)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        row.map(|r| {
            let version: i32 = r.try_get("key_version")?;
            Ok(DkimKey {
                domain: r.try_get("domain_id")?,
                selector: r.try_get("selector")?,
                public_key: r.try_get("public_key")?,
                sealed: r.try_get("sealed")?,
                key_version: u32::try_from(version)
                    .map_err(|_| StoreError::Corrupt("an org key version out of range".into()))?,
            })
        })
        .transpose()
    }
}

/// The live mailbox the org's address `local@domain` belongs to, if any.
pub(crate) async fn mailbox_at(
    tx: &mut Transaction<'_, Postgres>,
    local: &str,
    domain: &str,
) -> Result<Option<Mailbox>> {
    let row = sqlx::query(
        "SELECT a.mailbox_id, p.id AS audience FROM mail_addresses a \
         JOIN mail_domains d ON d.id = a.domain_id AND d.org_id = a.org_id \
         JOIN objects o ON o.id = a.mailbox_id AND o.org_id = a.org_id AND o.state = 'live' \
         JOIN principals p ON p.mailbox = a.mailbox_id AND p.org_id = a.org_id \
         WHERE a.local_part = $1 AND d.name = $2",
    )
    .bind(local)
    .bind(domain)
    .fetch_optional(&mut **tx)
    .await?;
    row.map(|r| {
        Ok(Mailbox {
            id: ObjectId::from_uuid(r.try_get("mailbox_id")?),
            audience: PrincipalId::from_uuid(r.try_get("audience")?),
        })
    })
    .transpose()
}

/// Is `domain` one of the org's mail domains?
pub(crate) async fn is_own_domain(
    tx: &mut Transaction<'_, Postgres>,
    domain: &str,
) -> Result<bool> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM mail_domains WHERE name = $1)")
            .bind(domain)
            .fetch_one(&mut **tx)
            .await?,
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn domains_are_checked_and_lower_cased() {
        assert_eq!(check_mail_domain("Example.COM").unwrap(), "example.com");
        assert_eq!(
            check_mail_domain(" mail.example.com. ").unwrap(),
            "mail.example.com"
        );
        assert_eq!(check_mail_domain("a-1.b2.io").unwrap(), "a-1.b2.io");
        let longest = format!(
            "{}.{}.{}.{}",
            "a".repeat(63),
            "b".repeat(63),
            "c".repeat(63),
            "d".repeat(61)
        );
        assert_eq!(longest.len(), 253);
        assert!(check_mail_domain(&longest).is_ok());
        for bad in [
            "",
            "localhost",
            "example..com",
            ".example.com",
            "-a.com",
            "a-.com",
            "a_b.com",
            "exa mple.com",
            "ex@mple.com",
            "1.2.3.4",
            "例え.jp",
            &format!("{}.com", "a".repeat(64)),
            &format!("{longest}a"),
        ] {
            assert!(check_mail_domain(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn addresses_split_into_checked_parts() {
        assert_eq!(
            split_address("Sales.Team@Example.com").unwrap(),
            ("sales.team".to_owned(), "example.com".to_owned())
        );
        assert_eq!(
            split_address(&format!("{}@x.io", "a".repeat(64)))
                .unwrap()
                .0,
            "a".repeat(64)
        );
        for bad in [
            "example.com",
            "@example.com",
            "a@",
            "a@localhost",
            ".a@example.com",
            "a+b@example.com",
            "a b@example.com",
            "a@b@example.com",
            &format!("{}@x.io", "a".repeat(65)),
        ] {
            assert!(split_address(bad).is_err(), "{bad:?}");
        }
    }
}
