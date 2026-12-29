//! Enrolment (spec 5.3, 10.3, decision 0011): single-use codes, the enrolment itself, and the
//! org signing key that clients pin.
//!
//! The store never sees a code, only its hash, and never sees the org's private key in the
//! clear: the server seals it with the instance master key (spec 6.5). Two calls take no
//! permission context, because they run before anyone is signed in: [`Store::enrol`], which
//! is its own proof (a code issued by an Owner or Admin), and [`Store::public_org`], which
//! reads only what `/.well-known/coldline` publishes (spec 5.2). [`Store::org_signing_key`]
//! is the server reading its own key.

use scribant_authz::OrgAction;
use scribant_model::{DeviceId, KeyKind, OrgId, Platform, PrincipalId, PublicKey};
use serde_json::json;
use sqlx::{Postgres, Row, Transaction};
use time::{Duration, OffsetDateTime};

use crate::Store;
use crate::check_host;
use crate::context::PermissionContext;
use crate::devices::{Device, DeviceState};
use crate::error::{Result, StoreError};
use crate::journal::{self, Change, Reach};
use crate::people::{check_name, insert_user, require_active_user};

/// How long an enrolment code is valid (spec 5.3).
pub const ENROLMENT_CODE_HOURS: i64 = 72;

/// How long a code a device offers for its user's new device is valid (spec 5.3, decision
/// 0136): long enough to pick up the other device and scan it, and no longer.
pub const OFFER_MINUTES: i64 = 10;

/// An org's signing key as stored: the public key, and the private key sealed by the server.
#[derive(Clone, PartialEq, Eq)]
pub struct OrgSigningKey {
    /// The public key clients pin.
    pub public_key: PublicKey,
    /// The private key, sealed with the instance master key.
    pub sealed_key: Vec<u8>,
}

impl std::fmt::Debug for OrgSigningKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OrgSigningKey")
            .field("public_key", &self.public_key)
            .finish_non_exhaustive()
    }
}

/// What `/.well-known/coldline` says about an org (spec 5.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicOrg {
    /// The org.
    pub org: OrgId,
    /// Its name.
    pub name: String,
    /// Its signing key.
    pub signing_key: PublicKey,
}

/// An enrolment code that has been issued.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IssuedCode {
    /// The user it enrols a device for.
    pub user: PrincipalId,
    /// When it stops working.
    pub expires_at: OffsetDateTime,
}

/// A device asking to enrol (spec 5.3, step 4).
#[derive(Debug, Clone)]
pub struct NewEnrolment {
    /// The name its user knows it by.
    pub name: String,
    /// What it runs.
    pub platform: Platform,
    /// Where it keeps its key, as the client says. Attestation, which would show it, arrives
    /// with the policy that needs it (spec 10.2, decision 0011).
    pub key_kind: KeyKind,
    /// Its public key. The server has already checked that the device holds the private key.
    pub public_key: PublicKey,
}

/// Withdraws `user`'s unused enrolment codes.
pub(crate) async fn withdraw_codes(
    tx: &mut Transaction<'_, Postgres>,
    user: PrincipalId,
    now: OffsetDateTime,
) -> Result<()> {
    sqlx::query(
        "UPDATE enrolment_codes SET withdrawn_at = $2 \
         WHERE user_id = $1 AND used_at IS NULL AND withdrawn_at IS NULL",
    )
    .bind(user.as_uuid())
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Withdraws the unused codes `device` offered: what revoking it does, so that a code shown on
/// a lost device stops working with it.
pub(crate) async fn withdraw_offers(
    tx: &mut Transaction<'_, Postgres>,
    device: DeviceId,
    now: OffsetDateTime,
) -> Result<()> {
    sqlx::query(
        "UPDATE enrolment_codes SET withdrawn_at = $2 \
         WHERE offered_by = $1 AND used_at IS NULL AND withdrawn_at IS NULL",
    )
    .bind(device.as_uuid())
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Who issues a code.
#[derive(Debug, Clone, Copy)]
enum Issuer {
    /// The server's machine: at setup, or to let an Owner back in.
    Host,
    /// An Owner or Admin, for a code that lasts [`ENROLMENT_CODE_HOURS`].
    Admin(PrincipalId),
    /// The user themselves, from one of their devices, for a code that lasts
    /// [`OFFER_MINUTES`].
    Device(PrincipalId, DeviceId),
}

impl Issuer {
    const fn by(self) -> Option<PrincipalId> {
        match self {
            Self::Host => None,
            Self::Admin(by) | Self::Device(by, _) => Some(by),
        }
    }
}

/// Issues a code for `user`, withdrawing any earlier unused one, so that a user has at most
/// one code that works.
async fn insert_code(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    user: PrincipalId,
    code_hash: &[u8; 32],
    now: OffsetDateTime,
    issuer: Issuer,
) -> Result<IssuedCode> {
    withdraw_codes(tx, user, now).await?;
    let (expires_at, offered_by) = match issuer {
        Issuer::Device(_, device) => (now + Duration::minutes(OFFER_MINUTES), Some(device)),
        Issuer::Host | Issuer::Admin(_) => (now + Duration::hours(ENROLMENT_CODE_HOURS), None),
    };
    let by = issuer.by();
    sqlx::query(
        "INSERT INTO enrolment_codes \
         (org_id, id, user_id, code_hash, issued_at, issued_by, expires_at, offered_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(org.as_uuid())
    .bind(uuid::Uuid::now_v7())
    .bind(user.as_uuid())
    .bind(code_hash.as_slice())
    .bind(now)
    .bind(by.map(|b| b.as_uuid()))
    .bind(expires_at)
    .bind(offered_by.map(|d| d.as_uuid()))
    .execute(&mut **tx)
    .await?;
    journal::record(
        tx,
        org,
        by,
        Change {
            kind: "enrolment_code_issued",
            object: None,
            principal: Some(user),
            reach: Reach::None,
            properties: None,
            // A code issued by nobody in the org came from the server's machine: at setup, or
            // to let an Owner back in.
            details: json!({
                "expires_at": expires_at.unix_timestamp(),
                "on_host": by.is_none(),
                "offered_by": offered_by,
            }),
        },
    )
    .await?;
    Ok(IssuedCode { user, expires_at })
}

/// Stores an org's first signing key, inside the transaction that creates the org.
pub(crate) async fn insert_signing_key(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    key: &OrgSigningKey,
    now: OffsetDateTime,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO org_signing_keys (org_id, public_key, sealed_key, created_at) VALUES ($1, $2, $3, $4)",
    )
    .bind(org.as_uuid())
    .bind(key.public_key.as_bytes().as_slice())
    .bind(&key.sealed_key)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Issues the first Owner's code, inside the transaction that creates the org.
pub(crate) async fn insert_owner_code(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    owner: PrincipalId,
    code_hash: &[u8; 32],
    now: OffsetDateTime,
) -> Result<IssuedCode> {
    insert_code(tx, org, owner, code_hash, now, Issuer::Host).await
}

fn public_key(bytes: &[u8], what: &str) -> Result<PublicKey> {
    PublicKey::from_sec1(bytes).map_err(|_| StoreError::Corrupt(format!("{what} key")))
}

impl Store {
    /// Issues an enrolment code for `user`, valid for 72 hours, and withdraws any earlier one
    /// that is unused (spec 5.3). The caller makes the code and passes its hash
    /// ([`scribant_model::EnrolmentCode::hash`]). Needs an Owner or Admin; this is also how an
    /// admin recovers an account (spec 2.3).
    ///
    /// # Errors
    /// If the actor may not, or `user` is not an active user.
    #[tracing::instrument(skip(self, code_hash), fields(org = %ctx.org()))]
    pub async fn issue_enrolment_code(
        &self,
        ctx: &PermissionContext,
        user: PrincipalId,
        code_hash: &[u8; 32],
    ) -> Result<IssuedCode> {
        let (mut tx, now) = self.org_write(ctx, OrgAction::ManagePeople).await?;
        require_active_user(&mut tx, user).await?;
        let issued = insert_code(
            &mut tx,
            ctx.org(),
            user,
            code_hash,
            now,
            Issuer::Admin(ctx.actor()),
        )
        .await?;
        tx.commit().await?;
        Ok(issued)
    }

    /// Issues a code with which the actor enrols another device of their own, offered by
    /// `device`, the one they are signed in on (spec 5.3, 10.3, decision 0136). It needs no
    /// Owner or Admin: any active user adds their own devices, as they list and revoke them. It
    /// works once and for [`OFFER_MINUTES`], withdraws any earlier unused code of theirs, and is
    /// withdrawn if `device` is revoked before it is used.
    ///
    /// # Errors
    /// If the actor is not an active user, or `device` is not an active device of theirs.
    #[tracing::instrument(skip(self, code_hash), fields(org = %ctx.org()))]
    pub async fn offer_device_code(
        &self,
        ctx: &PermissionContext,
        device: DeviceId,
        code_hash: &[u8; 32],
    ) -> Result<IssuedCode> {
        let (mut tx, now) = self.begin_write(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        let authz = crate::access::Authz::load(&mut tx, ctx, &registry, now).await?;
        if !authz.subject.active {
            return Err(StoreError::UnknownActor(ctx.actor()));
        }
        let offering: Option<String> = sqlx::query_scalar(
            "SELECT state FROM devices WHERE id = $1 AND user_id = $2 FOR UPDATE",
        )
        .bind(device.as_uuid())
        .bind(ctx.actor().as_uuid())
        .fetch_optional(&mut *tx)
        .await?;
        if offering.as_deref().map(DeviceState::parse).transpose()? != Some(DeviceState::Active) {
            return Err(StoreError::DeviceNotFound(device));
        }
        let user = ctx.actor();
        let issued = insert_code(
            &mut tx,
            ctx.org(),
            user,
            code_hash,
            now,
            Issuer::Device(user, device),
        )
        .await?;
        tx.commit().await?;
        Ok(issued)
    }

    /// Invites a new person (spec 10.3): adds the user and issues their enrolment code, in one
    /// step. Needs an Owner or Admin.
    ///
    /// # Errors
    /// If the actor may not, or the name is not valid.
    #[tracing::instrument(skip(self, code_hash), fields(org = %ctx.org()))]
    pub async fn invite(
        &self,
        ctx: &PermissionContext,
        name: &str,
        code_hash: &[u8; 32],
    ) -> Result<IssuedCode> {
        let name = check_name(name)?;
        let (mut tx, now) = self.org_write(ctx, OrgAction::ManagePeople).await?;
        let user = PrincipalId::generate();
        insert_user(&mut tx, ctx.org(), user, name, now, Some(ctx.actor())).await?;
        journal::record(
            &mut tx,
            ctx.org(),
            Some(ctx.actor()),
            Change {
                kind: "user_created",
                object: None,
                principal: Some(user),
                reach: Reach::None,
                properties: None,
                details: json!({}),
            },
        )
        .await?;
        let issued = insert_code(
            &mut tx,
            ctx.org(),
            user,
            code_hash,
            now,
            Issuer::Admin(ctx.actor()),
        )
        .await?;
        // Every user is in All Members (decision 0061).
        crate::everyone::join(&mut tx, ctx.org(), user, now).await?;
        tx.commit().await?;
        Ok(issued)
    }

    /// Issues a new enrolment code for `owner`, an active Owner, from the server's machine
    /// (`scribant owner-code`). This is how an org gets back in when no Owner can sign in: the
    /// first Owner's code expired before they enrolled, or every Owner lost their devices. It
    /// takes no permission context: like setting up the org, it needs access to the server's
    /// machine and database. It is audited as done there, by nobody in the org.
    ///
    /// # Errors
    /// [`StoreError::Forbidden`] if `owner` is not an active Owner, or if the store fails.
    #[tracing::instrument(skip(self, code_hash))]
    pub async fn issue_owner_code_on_host(
        &self,
        org: OrgId,
        owner: PrincipalId,
        code_hash: &[u8; 32],
    ) -> Result<IssuedCode> {
        let (mut tx, now) = self.begin_write(org).await?;
        let is_active_owner: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM users u JOIN org_role_assignments r ON r.user_id = u.id \
             WHERE u.id = $1 AND u.active AND r.role = 'owner')",
        )
        .bind(owner.as_uuid())
        .fetch_one(&mut *tx)
        .await?;
        if !is_active_owner {
            return Err(StoreError::Forbidden {
                action: "issue an Owner's code to someone who is not an active Owner".into(),
                object: None,
            });
        }
        let issued = insert_code(&mut tx, org, owner, code_hash, now, Issuer::Host).await?;
        tx.commit().await?;
        Ok(issued)
    }

    /// Enrols a device with the code whose hash is `code_hash` (spec 5.3, step 5). The server
    /// has already checked that the device holds the private key of `new.public_key`. The code
    /// is spent, and the device is active at once: no org policy asks for approval yet (spec
    /// 10.2, decision 0011).
    ///
    /// No permission context: the code is the proof. Every refusal is the same
    /// [`StoreError::EnrolmentRefused`], whatever the reason.
    ///
    /// # Errors
    /// [`StoreError::InvalidName`] if the device name is not valid;
    /// [`StoreError::EnrolmentRefused`] if the code is unknown, spent, withdrawn or expired,
    /// its user is disabled, or the key is already enrolled; or if the store fails.
    #[tracing::instrument(skip(self, code_hash, new), fields(platform = %new.platform))]
    pub async fn enrol(
        &self,
        org: OrgId,
        code_hash: &[u8; 32],
        new: NewEnrolment,
    ) -> Result<Device> {
        let name = check_name(&new.name)?.to_owned();
        let (mut tx, now) = self.begin_write(org).await?;
        let row = sqlx::query(
            "SELECT c.id, c.user_id, c.offered_by FROM enrolment_codes c JOIN users u ON u.id = c.user_id \
             WHERE c.code_hash = $1 AND c.used_at IS NULL AND c.withdrawn_at IS NULL \
             AND c.expires_at > $2 AND u.active FOR UPDATE OF c",
        )
        .bind(code_hash.as_slice())
        .bind(now)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(StoreError::EnrolmentRefused)?;
        let code: uuid::Uuid = row.try_get("id")?;
        let user = PrincipalId::from_uuid(row.try_get("user_id")?);
        // The device is told only that it was refused, as for any failure; why is in the
        // audit log, for whoever runs the org. The code stays unused.
        let against = against_policy(&mut tx, org, user, &new).await?;
        if let Some(against) = against {
            refused_by_policy(&mut tx, org, user, &new, against).await?;
            tx.commit().await?;
            return Err(StoreError::EnrolmentRefused);
        }
        let offered: Option<uuid::Uuid> = row.try_get("offered_by")?;
        let pending = waits_for_approval(&mut tx, org, user, offered.is_some()).await?;
        let device = Device {
            id: DeviceId::generate(),
            user,
            name,
            platform: new.platform,
            key_kind: new.key_kind,
            public_key: new.public_key,
            state: if pending {
                DeviceState::Pending
            } else {
                DeviceState::Active
            },
            added_at: now,
            last_seen_at: None,
            revoked_at: None,
        };
        let inserted = sqlx::query(
            "INSERT INTO devices (id, org_id, user_id, name, platform, key_kind, public_key, state, added_at, added_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $3)",
        )
        .bind(device.id.as_uuid())
        .bind(org.as_uuid())
        .bind(user.as_uuid())
        .bind(&device.name)
        .bind(device.platform.as_str())
        .bind(device.key_kind.as_str())
        .bind(device.public_key.as_bytes().as_slice())
        .bind(device.state.as_str())
        .bind(now)
        .execute(&mut *tx)
        .await;
        if let Err(sqlx::Error::Database(e)) = &inserted
            && e.is_unique_violation()
        {
            // The key is enrolled already. The code stays unused.
            return Err(StoreError::EnrolmentRefused);
        }
        inserted?;
        sqlx::query("UPDATE enrolment_codes SET used_at = $2, device_id = $3 WHERE id = $1")
            .bind(code)
            .bind(now)
            .bind(device.id.as_uuid())
            .execute(&mut *tx)
            .await?;
        journal::record(
            &mut tx,
            org,
            Some(user),
            Change {
                kind: "device_enrolled",
                object: None,
                principal: Some(user),
                reach: Reach::None,
                properties: None,
                details: json!({
                    "device": device.id,
                    "platform": device.platform.as_str(),
                    "key_kind": device.key_kind.as_str(),
                    "pending": pending,
                }),
            },
        )
        .await?;
        tx.commit().await?;
        tracing::info!(device = %device.id, user = %user, pending, "device enrolled");
        Ok(device)
    }

    /// What `/.well-known/coldline` publishes about the org reached at `host` (spec 5.2), if
    /// any. Before sign-in: all of it is public.
    ///
    /// # Errors
    /// If the store fails.
    #[tracing::instrument(skip(self))]
    pub async fn public_org(&self, host: &str) -> Result<Option<PublicOrg>> {
        let Ok(host) = check_host(host) else {
            return Ok(None);
        };
        let org: Option<uuid::Uuid> =
            sqlx::query_scalar("SELECT org_id FROM org_hosts WHERE host = $1")
                .bind(&host)
                .fetch_optional(&self.pool)
                .await?;
        let Some(org) = org.map(OrgId::from_uuid) else {
            return Ok(None);
        };
        let mut tx = self.begin(org).await?;
        let row = sqlx::query(
            "SELECT o.body->>'name' AS name, k.public_key FROM orgs g \
             JOIN objects o ON o.org_id = g.id AND o.id = g.root_id \
             JOIN org_signing_keys k ON k.org_id = g.id WHERE g.id = $1",
        )
        .bind(org.as_uuid())
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(StoreError::NoSigningKey)?;
        tx.commit().await?;
        let key: Vec<u8> = row.try_get("public_key")?;
        Ok(Some(PublicOrg {
            org,
            name: row.try_get("name")?,
            signing_key: public_key(&key, "org signing")?,
        }))
    }

    /// The org's signing key, for the server to unseal (spec 5.2).
    ///
    /// # Errors
    /// [`StoreError::NoSigningKey`] if it has none, or if the store fails.
    #[tracing::instrument(skip(self))]
    pub async fn org_signing_key(&self, org: OrgId) -> Result<OrgSigningKey> {
        let mut tx = self.begin(org).await?;
        let row =
            sqlx::query("SELECT public_key, sealed_key FROM org_signing_keys WHERE org_id = $1")
                .bind(org.as_uuid())
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(StoreError::NoSigningKey)?;
        tx.commit().await?;
        let key: Vec<u8> = row.try_get("public_key")?;
        Ok(OrgSigningKey {
            public_key: public_key(&key, "org signing")?,
            sealed_key: row.try_get("sealed_key")?,
        })
    }
}

/// The device policy of the org (spec 10.2) that refuses `new` as another device of `user`, if
/// one does: `software_keys`, or `max_devices`, counting every device of theirs not revoked.
async fn against_policy(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    user: PrincipalId,
    new: &NewEnrolment,
) -> Result<Option<&'static str>> {
    let policy = sqlx::query(
        "SELECT o.software_keys, o.max_devices, \
           (SELECT count(*) FROM devices d WHERE d.user_id = $2 AND d.state <> 'revoked') AS devices \
         FROM orgs o WHERE o.id = $1",
    )
    .bind(org.as_uuid())
    .bind(user.as_uuid())
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(StoreError::OrgNotFound)?;
    let software: bool = policy.try_get("software_keys")?;
    let most: Option<i32> = policy.try_get("max_devices")?;
    let devices: i64 = policy.try_get("devices")?;
    Ok(if new.key_kind == KeyKind::Software && !software {
        Some("software_keys")
    } else if most.is_some_and(|most| devices >= i64::from(most)) {
        Some("max_devices")
    } else {
        None
    })
}

/// Whether a device `user` enrols now waits for an Owner or Admin to approve it (spec 5.3,
/// 10.2): the org asks for approval, and there is someone who could give it.
///
/// - With no Owner or Admin who has a device that may sign in, nobody could approve, and the
///   org would be locked out of itself: the code is then enough, as with the policy off. Codes
///   come only from Owners, Admins and the server's own machine.
/// - A code an Owner or Admin offered from a device of their own, for another of theirs, is
///   their approval.
async fn waits_for_approval(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    user: PrincipalId,
    offered: bool,
) -> Result<bool> {
    let row = sqlx::query(
        "SELECT o.device_approval, \
           EXISTS (SELECT 1 FROM devices d JOIN users u ON u.id = d.user_id \
                   JOIN org_role_assignments r ON r.user_id = d.user_id \
                   WHERE d.state = 'active' AND u.active AND r.role IN ('owner', 'admin')) AS approvers, \
           EXISTS (SELECT 1 FROM org_role_assignments r \
                   WHERE r.user_id = $2 AND r.role IN ('owner', 'admin')) AS runs_the_org \
         FROM orgs o WHERE o.id = $1",
    )
    .bind(org.as_uuid())
    .bind(user.as_uuid())
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(StoreError::OrgNotFound)?;
    let asked: bool = row.try_get("device_approval")?;
    let approvers: bool = row.try_get("approvers")?;
    let own: bool = row.try_get("runs_the_org")?;
    Ok(asked && approvers && !(offered && own))
}

/// Audits an enrolment that a device policy refused, with which policy it was.
async fn refused_by_policy(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    user: PrincipalId,
    new: &NewEnrolment,
    against: &'static str,
) -> Result<()> {
    journal::record(
        tx,
        org,
        Some(user),
        Change {
            kind: "enrolment_refused",
            object: None,
            principal: Some(user),
            reach: Reach::None,
            properties: None,
            details: json!({
                "policy": against,
                "platform": new.platform.as_str(),
                "key_kind": new.key_kind.as_str(),
            }),
        },
    )
    .await?;
    Ok(())
}
