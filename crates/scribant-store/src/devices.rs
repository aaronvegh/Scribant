//! Enrolled devices, and the steps of sign-in that come before a permission context exists
//! (spec 2.3, 2.4, 5.3, decision 0010).
//!
//! Three calls here take no permission context, because they run before anyone is signed in:
//! [`Store::org_for_host`], [`Store::device_for_sign_in`] and [`Store::signed_in`]. They read
//! only what sign-in needs, and only `signed_in` writes, after the device's signature has been
//! checked. A fourth, [`Store::revoked_among`], is the server watching its own sessions: it
//! reads only whether devices may still sign in (decision 0011). Every other call takes a
//! context as usual.

use scribant_authz::OrgAction;
use scribant_model::{DeviceId, KeyKind, OrgId, Platform, PrincipalId, PublicKey};
use serde_json::json;
use sqlx::Row;
use sqlx::postgres::PgRow;
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::access::Authz;
use crate::audit;
use crate::check_host;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::journal::{self, Change, Reach};

/// Whether a device may sign in (spec 5.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceState {
    /// Enrolled, waiting for an Owner's or Admin's approval, when org policy asks for it
    /// (spec 10.2). Policies arrive with the admin console; until then none is pending.
    Pending,
    /// May sign in.
    Active,
    /// May never sign in again.
    Revoked,
}

impl DeviceState {
    /// The state as it is stored and sent.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Active => "active",
            Self::Revoked => "revoked",
        }
    }

    pub(crate) fn parse(name: &str) -> Result<Self> {
        match name {
            "pending" => Ok(Self::Pending),
            "active" => Ok(Self::Active),
            "revoked" => Ok(Self::Revoked),
            other => Err(StoreError::Corrupt(format!("device state `{other}`"))),
        }
    }
}

/// An enrolled device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// Its id.
    pub id: DeviceId,
    /// The user it belongs to.
    pub user: PrincipalId,
    /// The name its user knows it by.
    pub name: String,
    /// What it runs.
    pub platform: Platform,
    /// Where it keeps its key.
    pub key_kind: KeyKind,
    /// Its public key.
    pub public_key: PublicKey,
    /// Whether it may sign in.
    pub state: DeviceState,
    /// When it was added.
    pub added_at: OffsetDateTime,
    /// When it last signed in.
    pub last_seen_at: Option<OffsetDateTime>,
    /// When it was revoked.
    pub revoked_at: Option<OffsetDateTime>,
}

/// A sign-in the store has recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedIn {
    /// The session's permission context.
    pub ctx: PermissionContext,
    /// The org's last event when the device was last seen to be active. A revocation after
    /// this has a later sequence number, so that a session watching from here cannot miss it.
    pub seq: u64,
}

/// Which of a server's sessions must end (spec 5.3), from [`Store::revoked_among`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revoked {
    /// The devices asked about that may no longer sign in.
    pub devices: Vec<DeviceId>,
    /// The org's last event: everything up to it has been taken into account.
    pub seq: u64,
}

/// A device that has enrolled, as the gate sees it before it is signed in: to answer one that
/// waits for approval (spec 5.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrolledDevice {
    /// The key its signature must verify with.
    pub public_key: PublicKey,
    /// Whether it waits, may sign in, or was turned down or revoked.
    pub state: DeviceState,
}

/// What sign-in needs to know about a device before it is signed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignInDevice {
    /// The user it belongs to.
    pub user: PrincipalId,
    /// The key its signature must verify with.
    pub public_key: PublicKey,
}

macro_rules! device_columns {
    () => {
        "id, user_id, name, platform, key_kind, public_key, state, added_at, last_seen_at, revoked_at"
    };
}

pub(crate) fn device_row(row: &PgRow) -> Result<Device> {
    let corrupt = |what: &str| StoreError::Corrupt(format!("device {what}"));
    let key: Vec<u8> = row.try_get("public_key")?;
    let platform: String = row.try_get("platform")?;
    let key_kind: String = row.try_get("key_kind")?;
    let state: String = row.try_get("state")?;
    Ok(Device {
        id: DeviceId::from_uuid(row.try_get("id")?),
        user: PrincipalId::from_uuid(row.try_get("user_id")?),
        name: row.try_get("name")?,
        platform: platform.parse().map_err(|_| corrupt("platform"))?,
        key_kind: key_kind.parse().map_err(|_| corrupt("key kind"))?,
        public_key: PublicKey::from_sec1(&key).map_err(|_| corrupt("key"))?,
        state: DeviceState::parse(&state)?,
        added_at: row.try_get("added_at")?,
        last_seen_at: row.try_get("last_seen_at")?,
        revoked_at: row.try_get("revoked_at")?,
    })
}

impl Store {
    /// The devices of a user. A user sees their own; Owners and Admins see everyone's.
    ///
    /// # Errors
    /// If the actor may not.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn devices(&self, ctx: &PermissionContext, user: PrincipalId) -> Result<Vec<Device>> {
        let mut tx = self.begin(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, self.now()).await?;
        if !authz.subject.active {
            return Err(StoreError::UnknownActor(ctx.actor()));
        }
        if user != ctx.actor() {
            authz.require_org(OrgAction::ManagePeople)?;
        }
        let rows = sqlx::query(concat!(
            "SELECT ",
            device_columns!(),
            " FROM devices WHERE user_id = $1 ORDER BY added_at, id"
        ))
        .bind(user.as_uuid())
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        rows.iter().map(device_row).collect()
    }

    /// Every device of the org, by its person and then oldest first, as the console's Devices
    /// lists them: those that may sign in, those waiting and those revoked. Needs an Owner or
    /// Admin.
    ///
    /// # Errors
    /// If the actor may not, or a row cannot be read.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn org_devices(&self, ctx: &PermissionContext) -> Result<Vec<Device>> {
        let mut tx = self.begin(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        Authz::load(&mut tx, ctx, &registry, self.now())
            .await?
            .require_org(OrgAction::ManagePeople)?;
        let rows = sqlx::query(concat!(
            "SELECT ",
            device_columns!(),
            " FROM devices ORDER BY user_id, added_at, id"
        ))
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        rows.iter().map(device_row).collect()
    }

    /// The org reached at `host`, if any (spec 5.2). Before sign-in: host names are public.
    ///
    /// # Errors
    /// If the store fails. A name that is not a host name is simply not found.
    #[tracing::instrument(skip(self))]
    pub async fn org_for_host(&self, host: &str) -> Result<Option<OrgId>> {
        let Ok(host) = check_host(host) else {
            return Ok(None);
        };
        let org: Option<uuid::Uuid> =
            sqlx::query_scalar("SELECT org_id FROM org_hosts WHERE host = $1")
                .bind(&host)
                .fetch_optional(&self.pool)
                .await?;
        Ok(org.map(OrgId::from_uuid))
    }

    /// The main address of `org` (spec 5.2, decision 0199): where its mail domains' MX records point
    /// (spec 6.8). Host names are public.
    ///
    /// # Errors
    /// If the org has no host name, or the store fails.
    #[tracing::instrument(skip(self))]
    pub async fn host_of_org(&self, org: OrgId) -> Result<String> {
        let mut tx = self.begin(org).await?;
        let host: Option<String> =
            sqlx::query_scalar("SELECT host FROM org_hosts WHERE org_id = $1 AND main")
                .bind(org.as_uuid())
                .fetch_optional(&mut *tx)
                .await?;
        tx.commit().await?;
        host.ok_or(StoreError::OrgNotFound)
    }

    /// The key to check a device's sign-in signature with, if the device may sign in: it is
    /// active, and so is its user (spec 2.4, 10.3). Before sign-in; reveals nothing else.
    ///
    /// A device that has not signed in for longer than the org lets one stay away (spec 5.11,
    /// 10.2) is revoked here, as it comes back: it is then refused, asks how it stands, and
    /// wipes itself, whether or not it had done so already while it was away.
    ///
    /// # Errors
    /// If the store fails.
    #[tracing::instrument(skip(self))]
    pub async fn device_for_sign_in(
        &self,
        org: OrgId,
        device: DeviceId,
    ) -> Result<Option<SignInDevice>> {
        let mut tx = self.begin(org).await?;
        let row = sqlx::query(
            "SELECT d.user_id, d.public_key, \
               coalesce(coalesce(d.last_seen_at, d.added_at) \
                        < coldline_now() - make_interval(days => o.wipe_days), false) AS away \
             FROM devices d JOIN users u ON u.id = d.user_id JOIN orgs o ON o.id = d.org_id \
             WHERE d.id = $1 AND d.state = 'active' AND u.active",
        )
        .bind(device.as_uuid())
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        if let Some(row) = &row
            && row.try_get::<bool, _>("away")?
        {
            let user = PrincipalId::from_uuid(row.try_get("user_id")?);
            let (mut tx, now) = self.begin_write(org).await?;
            revoke(&mut tx, org, None, user, &[device], now).await?;
            audit::append(
                &mut tx,
                audit::Record {
                    org,
                    actor: None,
                    action: "device_away_too_long",
                    object: None,
                    details: json!({ "device": device, "principal": user }),
                    event_seq: None,
                },
            )
            .await?;
            tx.commit().await?;
            tracing::info!(%org, %device, "a device away too long was revoked as it came back");
            return Ok(None);
        }
        row.map(|row| {
            let key: Vec<u8> = row.try_get("public_key")?;
            Ok(SignInDevice {
                user: PrincipalId::from_uuid(row.try_get("user_id")?),
                public_key: PublicKey::from_sec1(&key)
                    .map_err(|_| StoreError::Corrupt("device key".into()))?,
            })
        })
        .transpose()
    }

    /// A device by its id, whatever its state, for the gate to answer one that waits for
    /// approval. Only a device whose user may sign in is found. The gate checks the device's
    /// signature before it says anything of it.
    ///
    /// # Errors
    /// If the store fails.
    #[tracing::instrument(skip(self))]
    pub async fn enrolled_device(
        &self,
        org: OrgId,
        device: DeviceId,
    ) -> Result<Option<EnrolledDevice>> {
        let mut tx = self.begin(org).await?;
        let row = sqlx::query(
            "SELECT d.public_key, d.state FROM devices d JOIN users u ON u.id = d.user_id \
             WHERE d.id = $1 AND u.active",
        )
        .bind(device.as_uuid())
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        row.map(|row| {
            let key: Vec<u8> = row.try_get("public_key")?;
            let state: String = row.try_get("state")?;
            Ok(EnrolledDevice {
                public_key: PublicKey::from_sec1(&key)
                    .map_err(|_| StoreError::Corrupt("device key".into()))?,
                state: DeviceState::parse(&state)?,
            })
        })
        .transpose()
    }

    /// Tells the org's Owners and Admins that `device` waits for one of them to approve it
    /// (spec 5.3, 10.2), as its person, who is not told. Nobody is told of a device that does
    /// not wait. Returns how many were told.
    ///
    /// # Errors
    /// If the store fails.
    #[tracing::instrument(skip(self))]
    pub async fn notify_device_waiting(&self, org: OrgId, device: DeviceId) -> Result<usize> {
        let mut tx = self.begin(org).await?;
        let user: Option<Uuid> = sqlx::query_scalar(
            "SELECT d.user_id FROM devices d JOIN users u ON u.id = d.user_id \
             WHERE d.id = $1 AND d.state = 'pending' AND u.active",
        )
        .bind(device.as_uuid())
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        let Some(user) = user else { return Ok(0) };
        let user = PrincipalId::from_uuid(user);
        let ctx = PermissionContext::new(org, user);
        let mut write = self.write(&ctx).await?;
        let told = write
            .tell_admins(crate::notifications::OrgNotice::DeviceWaiting, user)
            .await?;
        write.commit().await?;
        Ok(told)
    }

    /// Approves a device that waits (spec 5.3, 10.2): it may then sign in. Needs an Owner or
    /// Admin. Approving a device that may already sign in changes nothing.
    ///
    /// # Errors
    /// If the actor may not; [`StoreError::DeviceNotFound`] if there is no such device; or
    /// [`StoreError::DeviceRefused`] if it was turned down or revoked, which is not undone.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn approve_device(&self, ctx: &PermissionContext, device: DeviceId) -> Result<()> {
        let (mut tx, _) = self.org_write(ctx, OrgAction::ManagePeople).await?;
        let row = sqlx::query("SELECT user_id, state FROM devices WHERE id = $1 FOR UPDATE")
            .bind(device.as_uuid())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::DeviceNotFound(device))?;
        let user = PrincipalId::from_uuid(row.try_get("user_id")?);
        let state: String = row.try_get("state")?;
        match DeviceState::parse(&state)? {
            DeviceState::Active => return Ok(()),
            DeviceState::Revoked => return Err(StoreError::DeviceRefused),
            DeviceState::Pending => {}
        }
        sqlx::query("UPDATE devices SET state = 'active' WHERE id = $1")
            .bind(device.as_uuid())
            .execute(&mut *tx)
            .await?;
        journal::record(
            &mut tx,
            ctx.org(),
            Some(ctx.actor()),
            Change {
                kind: "device_approved",
                object: None,
                principal: Some(user),
                reach: Reach::None,
                properties: None,
                details: json!({ "device": device }),
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Withdraws a device that waits for approval, as the device itself asks once the gate has
    /// checked its signature (spec 5.3): it is removed from the org's devices. Says whether it
    /// was waiting.
    ///
    /// # Errors
    /// If the store fails.
    #[tracing::instrument(skip(self))]
    pub async fn withdraw_device(&self, org: OrgId, device: DeviceId) -> Result<bool> {
        let (mut tx, now) = self.begin_write(org).await?;
        let user: Option<uuid::Uuid> = sqlx::query_scalar(
            "SELECT user_id FROM devices WHERE id = $1 AND state = 'pending' FOR UPDATE",
        )
        .bind(device.as_uuid())
        .fetch_optional(&mut *tx)
        .await?;
        let Some(user) = user.map(PrincipalId::from_uuid) else {
            return Ok(false);
        };
        revoke(&mut tx, org, Some(user), user, &[device], now).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Records a sign-in whose signature has been checked, and returns the permission context
    /// for the session. Checks again, in the same transaction, that the device and its user are
    /// still active, so that a revocation between challenge and answer holds. Sign-in is
    /// audited, but makes no event: nothing anyone sees has changed (decision 0010). `host` is
    /// the name it signed in at, kept so that an address left behind can be removed once no
    /// device uses it (decision 0199).
    ///
    /// # Errors
    /// [`StoreError::DeviceRefused`] if the device or its user is no longer active, or if the
    /// store fails.
    #[tracing::instrument(skip(self))]
    pub async fn signed_in(&self, org: OrgId, device: DeviceId, host: &str) -> Result<SignedIn> {
        let mut tx = self.begin(org).await?;
        let user: Option<uuid::Uuid> = sqlx::query_scalar(
            "UPDATE devices d SET last_seen_at = coldline_now(), host = lower($2) FROM users u \
             WHERE d.id = $1 AND d.state = 'active' AND u.id = d.user_id AND u.active \
             RETURNING d.user_id",
        )
        .bind(device.as_uuid())
        .bind(host)
        .fetch_optional(&mut *tx)
        .await?;
        let user = PrincipalId::from_uuid(user.ok_or(StoreError::DeviceRefused)?);
        audit::append(
            &mut tx,
            audit::Record {
                org,
                actor: Some(user),
                action: "sign_in",
                object: None,
                details: json!({ "device": device }),
                event_seq: None,
            },
        )
        .await?;
        // Read after the device row is locked by the update above: a revocation that has not
        // committed yet waits for this transaction, and gets a later sequence number.
        let seq = event_seq(&mut tx, org).await?;
        tx.commit().await?;
        Ok(SignedIn {
            ctx: PermissionContext::new(org, user),
            seq,
        })
    }

    /// Revokes a device (spec 5.3): it can never sign in again, and the server ends its live
    /// sessions. A user may revoke their own devices; Owners and Admins may revoke anyone's
    /// (spec 2.3). Revoking a revoked device changes nothing.
    ///
    /// # Errors
    /// [`StoreError::DeviceNotFound`] if there is no such device, or it is another user's and
    /// the actor is not an Owner or Admin; or if the actor is not an active user.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn revoke_device(&self, ctx: &PermissionContext, device: DeviceId) -> Result<()> {
        let (mut tx, now) = self.begin_write(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, now).await?;
        if !authz.subject.active {
            return Err(StoreError::UnknownActor(ctx.actor()));
        }
        let row = sqlx::query("SELECT user_id, state FROM devices WHERE id = $1 FOR UPDATE")
            .bind(device.as_uuid())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::DeviceNotFound(device))?;
        let user = PrincipalId::from_uuid(row.try_get("user_id")?);
        if user != ctx.actor() && authz.require_org(OrgAction::ManagePeople).is_err() {
            // Other people's devices are not shown to members, so they are not found either.
            return Err(StoreError::DeviceNotFound(device));
        }
        let state: String = row.try_get("state")?;
        if DeviceState::parse(&state)? != DeviceState::Revoked {
            revoke(&mut tx, ctx.org(), Some(ctx.actor()), user, &[device], now).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Which of `devices` may no longer sign in, taking into account every event after
    /// `after`. The server calls this as its org's events arrive, to end the sessions of
    /// revoked devices and disabled users (spec 5.3, 10.3). It reads nothing but the devices'
    /// standing, and only looks when an event since `after` could have changed it.
    ///
    /// # Errors
    /// If the store fails.
    #[tracing::instrument(skip(self, devices), fields(devices = devices.len()))]
    pub async fn revoked_among(
        &self,
        org: OrgId,
        after: u64,
        devices: &[DeviceId],
    ) -> Result<Revoked> {
        let mut tx = self.begin(org).await?;
        let seq = event_seq(&mut tx, org).await?;
        let mut revoked = Vec::new();
        if seq > after && !devices.is_empty() {
            let after = i64::try_from(after).unwrap_or(i64::MAX);
            let changed: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM events WHERE org_id = $1 AND seq > $2 \
                 AND kind IN ('device_revoked', 'user_disabled'))",
            )
            .bind(org.as_uuid())
            .bind(after)
            .fetch_one(&mut *tx)
            .await?;
            if changed {
                let ids: Vec<uuid::Uuid> = devices.iter().map(DeviceId::as_uuid).collect();
                let active: Vec<uuid::Uuid> = sqlx::query_scalar(
                    "SELECT d.id FROM devices d JOIN users u ON u.id = d.user_id \
                     WHERE d.id = ANY($1) AND d.state = 'active' AND u.active",
                )
                .bind(&ids)
                .fetch_all(&mut *tx)
                .await?;
                revoked = devices
                    .iter()
                    .filter(|d| !active.contains(&d.as_uuid()))
                    .copied()
                    .collect();
            }
        }
        tx.commit().await?;
        Ok(Revoked {
            devices: revoked,
            seq,
        })
    }
}

/// The org's last event.
async fn event_seq(tx: &mut Transaction<'_, Postgres>, org: OrgId) -> Result<u64> {
    let seq: i64 = sqlx::query_scalar("SELECT event_seq FROM orgs WHERE id = $1")
        .bind(org.as_uuid())
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(StoreError::OrgNotFound)?;
    u64::try_from(seq).map_err(|_| StoreError::Corrupt("event sequence".into()))
}

/// Revokes `devices`, all `user`'s, with one event each (spec 5.3).
pub(crate) async fn revoke(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: Option<PrincipalId>,
    user: PrincipalId,
    devices: &[DeviceId],
    now: OffsetDateTime,
) -> Result<()> {
    for device in devices {
        let was: Option<String> = sqlx::query_scalar(
            "UPDATE devices d SET state = 'revoked', revoked_at = $2, revoked_by = $3 \
             FROM (SELECT id, state FROM devices WHERE id = $1 FOR UPDATE) was \
             WHERE d.id = was.id RETURNING was.state",
        )
        .bind(device.as_uuid())
        .bind(now)
        .bind(actor.map(|a| a.as_uuid()))
        .fetch_optional(&mut **tx)
        .await?;
        // A device that never got as far as signing in was turned down, by an Owner or Admin,
        // or withdrawn, by its own person; one that could sign in is revoked.
        let kind = match (was.as_deref(), actor == Some(user)) {
            (Some("pending"), true) => "device_withdrawn",
            (Some("pending"), false) => "device_refused",
            _ => "device_revoked",
        };
        journal::record(
            tx,
            org,
            actor,
            Change {
                kind,
                object: None,
                principal: Some(user),
                reach: Reach::None,
                properties: None,
                details: json!({ "device": device }),
            },
        )
        .await?;
        // A code it offered for a new device goes with it (decision 0136), and so does its push
        // token (decision 0144).
        crate::enrolment::withdraw_offers(tx, *device, now).await?;
        sqlx::query("DELETE FROM push_tokens WHERE device_id = $1")
            .bind(device.as_uuid())
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

/// Revokes every device `user` has that is not already revoked, and withdraws their unused
/// enrolment codes: what disabling a user does (spec 10.3).
pub(crate) async fn revoke_all(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: Option<PrincipalId>,
    user: PrincipalId,
    now: OffsetDateTime,
) -> Result<()> {
    let devices: Vec<uuid::Uuid> = sqlx::query_scalar(
        "SELECT id FROM devices WHERE user_id = $1 AND state <> 'revoked' ORDER BY added_at, id FOR UPDATE",
    )
    .bind(user.as_uuid())
    .fetch_all(&mut **tx)
    .await?;
    let devices: Vec<DeviceId> = devices.into_iter().map(DeviceId::from_uuid).collect();
    revoke(tx, org, actor, user, &devices, now).await?;
    crate::enrolment::withdraw_codes(tx, user, now).await
}
