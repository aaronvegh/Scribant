//! External contacts (spec 4.8, 8.3): outside addresses, known so that mail can name them.
//!
//! A contact is a principal, so a mail item's addressing fields hold it as they hold people and
//! groups. It can hold no grant, join no group and hold no org role, which the database itself
//! refuses: it only receives the mail it is addressed in. Naming one in a granting field keeps
//! it in `field_contacts`, not `grants` (see `field_grants`). Contacts are not in the directory.
//!
//! Any active member may find a contact by its address, made the first time anyone does: one
//! address is one contact. A contact's address and name are read by its id only by someone who
//! found it by its address, or who sees it named on an object they can view; an id alone
//! reveals nothing (spec 4.14).

use std::collections::{BTreeMap, BTreeSet};

use scribant_model::{EmailAddress, Object, PrincipalId};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::Store;
use crate::audit;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::feed::Reader;
use crate::objects::decl_of;
use crate::people::check_name;
use crate::rows::{self, object_columns};

/// The most contacts read at once: every recipient of one mail item.
pub const MAX_CONTACTS: usize = 1500;

/// How many objects naming each contact are looked at to decide whether the reader sees it.
const OBJECTS_PER_CONTACT: i64 = 20;

/// An external contact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contact {
    /// Its id, as mail names it.
    pub id: PrincipalId,
    /// Its address.
    pub address: EmailAddress,
    /// Its display name, if it was given one when it was first found.
    pub name: Option<String>,
}

fn contact_of(row: &sqlx::postgres::PgRow) -> Result<Contact> {
    let address: String = row.try_get("address")?;
    let name: String = row.try_get("name")?;
    let address = EmailAddress::parse(&address)
        .map_err(|e| StoreError::Corrupt(format!("a contact's address: {e}")))?;
    Ok(Contact {
        id: PrincipalId::from_uuid(row.try_get("id")?),
        name: (name != address.as_str()).then_some(name),
        address,
    })
}

impl Store {
    /// The external contact with `address`, made if it is new, for addressing mail to someone
    /// outside the org (spec 4.8). Any active member may. A new contact takes `name`, if
    /// given, as its display name; an existing one keeps the name it has, since others may
    /// know it by that.
    ///
    /// # Errors
    /// If the actor is not an active member, or `name` is empty or too long.
    #[tracing::instrument(skip(self, name), fields(org = %ctx.org()))]
    pub async fn find_contact(
        &self,
        ctx: &PermissionContext,
        address: &EmailAddress,
        name: Option<&str>,
    ) -> Result<Contact> {
        let name = name.map(check_name).transpose()?;
        // The org's write lock makes finding and making one step: one address, one contact.
        let (mut tx, now) = self.begin_write(ctx.org()).await?;
        Self::require_member(&mut tx, ctx).await?;
        // An address on one of the org's own domains is a mailbox's or nobody's, never an
        // outside contact's: mail to it must not go out and come back in (spec 8.3).
        if crate::mail_domains::is_own_domain(&mut tx, address.domain()).await? {
            return Err(StoreError::MailRefused(format!(
                "no mailbox has the address {address}, which is on one of the org's own mail domains"
            )));
        }
        let found = sqlx::query(
            "SELECT c.id, c.address, p.name FROM external_contacts c \
             JOIN principals p ON p.id = c.id WHERE c.address = $1",
        )
        .bind(address.as_str())
        .fetch_optional(&mut *tx)
        .await?;
        let contact = if let Some(row) = found {
            contact_of(&row)?
        } else {
            let id = PrincipalId::generate();
            sqlx::query(
                "INSERT INTO principals (id, org_id, kind, name, created_at, created_by) \
                 VALUES ($1, $2, 'contact', $3, $4, $5)",
            )
            .bind(id.as_uuid())
            .bind(ctx.org().as_uuid())
            .bind(name.unwrap_or(address.as_str()))
            .bind(now)
            .bind(ctx.actor().as_uuid())
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "INSERT INTO external_contacts (org_id, id, address, created_at) \
                 VALUES ($1, $2, $3, $4)",
            )
            .bind(ctx.org().as_uuid())
            .bind(id.as_uuid())
            .bind(address.as_str())
            .bind(now)
            .execute(&mut *tx)
            .await?;
            // Audited, without the address: the contact's row holds it. Nobody's directory
            // changes, so no event.
            audit::append(
                &mut tx,
                audit::Record {
                    org: ctx.org(),
                    actor: Some(ctx.actor()),
                    action: "contact_created",
                    object: None,
                    details: json!({ "contact": id }),
                    event_seq: None,
                },
            )
            .await?;
            tracing::info!(org = %ctx.org(), contact = %id, "external contact created");
            Contact {
                id,
                address: address.clone(),
                name: name.map(str::to_owned),
            }
        };
        sqlx::query(
            "INSERT INTO contacts_found (org_id, contact_id, user_id, found_at) \
             VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING",
        )
        .bind(ctx.org().as_uuid())
        .bind(contact.id.as_uuid())
        .bind(ctx.actor().as_uuid())
        .bind(now)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(contact)
    }

    /// Of the contacts `ids` names, those the actor may read, in id order: each one they found
    /// by its address, or see named on an object they can view (spec 4.8). Any other id, a
    /// contact or not, is left out, as if it did not exist.
    ///
    /// # Errors
    /// If more than [`MAX_CONTACTS`] are asked for, or the actor is not an active member.
    #[tracing::instrument(skip(self, ids), fields(org = %ctx.org(), ids = ids.len()))]
    pub async fn contacts(
        &self,
        ctx: &PermissionContext,
        ids: &[PrincipalId],
    ) -> Result<Vec<Contact>> {
        if ids.len() > MAX_CONTACTS {
            return Err(StoreError::TooManyContacts(MAX_CONTACTS));
        }
        let mut reader = self.reader(ctx).await?;
        if !reader.active() {
            return Err(StoreError::Forbidden {
                action: "use the org".into(),
                object: None,
            });
        }
        let contacts = reader.contacts(ids).await?;
        reader.finish().await?;
        Ok(contacts)
    }
}

impl Reader {
    async fn contacts(&mut self, ids: &[PrincipalId]) -> Result<Vec<Contact>> {
        let ids: Vec<Uuid> = ids
            .iter()
            .map(PrincipalId::as_uuid)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let actor = self.ctx.actor().as_uuid();
        let rows = sqlx::query(
            "SELECT c.id, c.address, p.name, EXISTS (SELECT 1 FROM contacts_found f \
             WHERE f.contact_id = c.id AND f.user_id = $2) AS found \
             FROM external_contacts c JOIN principals p ON p.id = c.id \
             WHERE c.id = ANY($1) ORDER BY c.id",
        )
        .bind(&ids)
        .bind(actor)
        .fetch_all(&mut *self.tx)
        .await?;
        let mut contacts = BTreeMap::new();
        let mut unseen = Vec::new();
        for row in &rows {
            let contact = contact_of(row)?;
            if !row.try_get::<bool, _>("found")? {
                unseen.push(contact.id);
            }
            contacts.insert(contact.id, contact);
        }
        if !unseen.is_empty() {
            let named = self.named_on_viewable(&unseen).await?;
            contacts.retain(|id, _| !unseen.contains(id) || named.contains(id));
        }
        Ok(contacts.into_values().collect())
    }

    /// Of `contacts`, those named on an object the actor can view, in what they may see of
    /// it: so a contact on a Bcc line counts only for who sees that line (decision 0030).
    async fn named_on_viewable(
        &mut self,
        contacts: &[PrincipalId],
    ) -> Result<BTreeSet<PrincipalId>> {
        let ids: Vec<Uuid> = contacts.iter().map(PrincipalId::as_uuid).collect();
        // The SQL only narrows the candidates, a few for each contact: the decision is
        // `scribant-authz`'s, made on each object below.
        let rows = sqlx::query(concat!(
            "SELECT ",
            object_columns!(),
            " FROM objects WHERE id IN (",
            "SELECT x.object_id FROM unnest($1::uuid[]) AS c (id) CROSS JOIN LATERAL (",
            "SELECT fc.object_id FROM field_contacts fc JOIN objects t ON t.id = fc.object_id ",
            "WHERE fc.contact_id = c.id AND (t.created_by = $2 OR t.owner = $2 OR (NOT fc.hidden ",
            "AND EXISTS (SELECT 1 FROM access_entries e WHERE e.boundary_id = t.acl_root ",
            "AND e.principal_id = ANY($3) AND (e.expires_at IS NULL OR e.expires_at > $4)))) ",
            "ORDER BY fc.object_id DESC LIMIT $5) x)"
        ))
        .bind(&ids)
        .bind(self.ctx.actor().as_uuid())
        .bind(self.authz.principal_uuids())
        .bind(self.authz.now)
        .bind(OBJECTS_PER_CONTACT)
        .fetch_all(&mut *self.tx)
        .await?;
        let candidates = rows.iter().map(rows::object).collect::<Result<Vec<_>>>()?;
        let viewable = self.viewable_among(candidates).await?;
        let mut named = BTreeSet::new();
        for object in viewable.values() {
            named.extend(self.named_in(object, contacts)?);
        }
        Ok(named)
    }

    /// Which of `contacts` the granting fields of `object`, as the actor sees it, name.
    fn named_in(&self, object: &Object, contacts: &[PrincipalId]) -> Result<Vec<PrincipalId>> {
        let decl = decl_of(&self.registry, &object.type_ref)?;
        Ok(decl
            .granting_fields()
            .flat_map(|(field, _, _)| scribant_authz::field_principals(&object.body, field))
            .filter(|p| contacts.contains(p))
            .collect())
    }
}
