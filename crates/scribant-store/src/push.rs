//! Push in the app (spec 5.10, 10.2, decision 0144): the org's switch for mobile push, each
//! device's push token, what a push job reads when it runs, and the instance's sealed key for
//! the push relay.
//!
//! A token is registered by its own device, and only while the device is active. A push job
//! reads everything again when it runs, so a notification read or gone, a device revoked or
//! muted, or the org's switch turned off meanwhile, sends nothing.

use scribant_model::{AnnotationId, DeviceId, OrgId, PrincipalId};
use serde_json::Value;
use sqlx::Row as _;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};

/// Which of Apple's push services a token belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushEnvironment {
    /// The App Store and `TestFlight`.
    Production,
    /// A build from Xcode.
    Development,
}

impl PushEnvironment {
    /// The environment as stored and sent.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Production => "production",
            Self::Development => "development",
        }
    }

    /// The environment named `name`.
    ///
    /// # Errors
    /// If it names none.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "production" => Ok(Self::Production),
            "development" => Ok(Self::Development),
            other => Err(StoreError::BadPushToken(format!(
                "unknown environment `{other}`"
            ))),
        }
    }
}

/// One device a push is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushTarget {
    /// The device, which is how the phone finds the account the push is for.
    pub device: DeviceId,
    /// Its token, as lower-case hex.
    pub token: String,
    /// Its token's push service.
    pub environment: PushEnvironment,
}

/// What a push job sends: the notification's holder, and their phones that should hear of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushTargets {
    /// Who the notification is for.
    pub holder: PrincipalId,
    /// When the notification was made.
    pub made_at: OffsetDateTime,
    /// Their devices to send it to. Empty when none should hear of it.
    pub devices: Vec<PushTarget>,
}

/// The instance's key for the push relay, as kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushIdentity {
    /// The key, sealed with the master key.
    pub sealed: Vec<u8>,
    /// Whether the relay has accepted it.
    pub registered: bool,
}

/// Checks that `token` is Apple's lower-case hex, 32 to 100 bytes, as the relay takes it.
fn check_token(token: &str) -> Result<()> {
    let good = (64..=200).contains(&token.len())
        && token.len().is_multiple_of(2)
        && token
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    if good {
        Ok(())
    } else {
        Err(StoreError::BadPushToken(
            "it must be 32 to 100 bytes of lower-case hex".to_owned(),
        ))
    }
}

impl Store {
    /// Whether the org sends mobile push (spec 10.2).
    ///
    /// # Errors
    /// If the org does not exist, or the database fails.
    pub async fn mobile_push(&self, ctx: &PermissionContext) -> Result<bool> {
        let mut tx = self.begin(ctx.org()).await?;
        let on: bool = sqlx::query("SELECT mobile_push FROM orgs WHERE id = $1")
            .bind(ctx.org().as_uuid())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::OrgNotFound)?
            .try_get("mobile_push")?;
        tx.commit().await?;
        Ok(on)
    }

    /// Turns mobile push on or off for the org (spec 10.2). Needs an Owner or Admin. Off, no
    /// push is sent for anyone in the org; tokens are kept, for when it is on again.
    ///
    /// # Errors
    /// If the actor may not.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn set_mobile_push(&self, ctx: &PermissionContext, on: bool) -> Result<()> {
        self.set_policy(ctx, crate::policies::Policy::MobilePush(on))
            .await
    }

    /// Keeps `token` as `device`'s push token, replacing any it had, or forgets its token when
    /// `token` is `None`. The device must be the actor's own and active: a device registers
    /// only itself.
    ///
    /// # Errors
    /// If the token is not one, or the device is not the actor's active device.
    #[tracing::instrument(skip(self, token), fields(org = %ctx.org()))]
    pub async fn register_push(
        &self,
        ctx: &PermissionContext,
        device: DeviceId,
        token: Option<(&str, PushEnvironment)>,
    ) -> Result<()> {
        if let Some((token, _)) = token {
            check_token(token)?;
        }
        let mut tx = self.begin(ctx.org()).await?;
        let state: Option<String> = sqlx::query_scalar(
            "SELECT state FROM devices WHERE id = $1 AND user_id = $2 FOR UPDATE",
        )
        .bind(device.as_uuid())
        .bind(ctx.actor().as_uuid())
        .fetch_optional(&mut *tx)
        .await?;
        if state.as_deref() != Some("active") {
            return Err(StoreError::DeviceNotFound(device));
        }
        match token {
            Some((token, environment)) => {
                sqlx::query(
                    "INSERT INTO push_tokens (org_id, device_id, token, environment, updated_at) \
                     VALUES ($1, $2, $3, $4, coldline_now()) \
                     ON CONFLICT (org_id, device_id) DO UPDATE \
                     SET token = EXCLUDED.token, environment = EXCLUDED.environment, updated_at = EXCLUDED.updated_at",
                )
                .bind(ctx.org().as_uuid())
                .bind(device.as_uuid())
                .bind(token)
                .bind(environment.as_str())
                .execute(&mut *tx)
                .await?;
            }
            None => {
                sqlx::query("DELETE FROM push_tokens WHERE device_id = $1")
                    .bind(device.as_uuid())
                    .execute(&mut *tx)
                    .await?;
            }
        }
        tx.commit().await?;
        Ok(())
    }

    /// What a push job for `notification` sends, as things are now: `None` if the
    /// notification is gone or read, or does not alert. Otherwise its holder, and those of
    /// their devices to send to: active, with a token, and not muted by them (spec 8.6), while
    /// the org sends mobile push.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn push_targets(
        &self,
        org: OrgId,
        notification: AnnotationId,
    ) -> Result<Option<PushTargets>> {
        let mut tx = self.begin(org).await?;
        let row = sqlx::query(
            "SELECT a.holder, a.value, a.set_at, coalesce(o.path[1], o.id) AS root \
             FROM annotations a JOIN objects o ON o.id = a.object_id \
             WHERE a.id = $1 AND a.kind = $2",
        )
        .bind(notification.as_uuid())
        .bind(scribant_model::builtin::notification().as_str())
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            tx.commit().await?;
            return Ok(None);
        };
        let holder: Option<Uuid> = row.try_get("holder")?;
        let value: Value = row.try_get("value")?;
        let root: Uuid = row.try_get("root")?;
        let made_at: OffsetDateTime = row.try_get("set_at")?;
        let Some(holder) = holder.map(PrincipalId::from_uuid) else {
            return Err(StoreError::Corrupt(
                "a notification without a holder".into(),
            ));
        };
        let alerts = value.get("alert").and_then(Value::as_bool) == Some(true);
        let read = value.get("read").and_then(Value::as_bool) == Some(true);
        if !alerts || read {
            tx.commit().await?;
            return Ok(None);
        }
        let on: bool = sqlx::query_scalar("SELECT mobile_push FROM orgs WHERE id = $1")
            .bind(org.as_uuid())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::OrgNotFound)?;
        if !on {
            tx.commit().await?;
            return Ok(Some(PushTargets {
                holder,
                made_at,
                devices: Vec::new(),
            }));
        }
        let settings: Option<Value> = sqlx::query_scalar(
            "SELECT value FROM annotations WHERE kind = $1 AND holder = $2 AND object_id = $3",
        )
        .bind(scribant_model::builtin::notification_settings().as_str())
        .bind(holder.as_uuid())
        .bind(root)
        .fetch_optional(&mut *tx)
        .await?;
        let muted: Vec<Uuid> = settings
            .as_ref()
            .and_then(|s| s.get("muted_devices"))
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .filter_map(|d| Uuid::parse_str(d).ok())
                    .collect()
            })
            .unwrap_or_default();
        let rows = sqlx::query(
            "SELECT t.device_id, t.token, t.environment FROM push_tokens t \
             JOIN devices d ON d.org_id = t.org_id AND d.id = t.device_id \
             WHERE d.user_id = $1 AND d.state = 'active' AND NOT (t.device_id = ANY($2)) \
             ORDER BY d.added_at, d.id",
        )
        .bind(holder.as_uuid())
        .bind(&muted)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        let devices = rows
            .iter()
            .map(|r| {
                Ok(PushTarget {
                    device: DeviceId::from_uuid(r.try_get("device_id")?),
                    token: r.try_get("token")?,
                    environment: PushEnvironment::parse(r.try_get("environment")?)
                        .map_err(|_| StoreError::Corrupt("a push token's environment".into()))?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Some(PushTargets {
            holder,
            made_at,
            devices,
        }))
    }

    /// Forgets `device`'s push token if it is still `token`: Apple said it is gone.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn forget_push_token(&self, org: OrgId, device: DeviceId, token: &str) -> Result<()> {
        let mut tx = self.begin(org).await?;
        sqlx::query("DELETE FROM push_tokens WHERE device_id = $1 AND token = $2")
            .bind(device.as_uuid())
            .bind(token)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// The instance's key for the push relay, if it has one yet.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn push_identity(&self) -> Result<Option<PushIdentity>> {
        let mut tx = self.begin_worker().await?;
        let row = sqlx::query("SELECT sealed, registered_at FROM push_identity")
            .fetch_optional(&mut *tx)
            .await?;
        tx.commit().await?;
        row.map(|r| {
            Ok(PushIdentity {
                sealed: r.try_get("sealed")?,
                registered: r
                    .try_get::<Option<OffsetDateTime>, _>("registered_at")?
                    .is_some(),
            })
        })
        .transpose()
    }

    /// Keeps `sealed` as the instance's key for the push relay, unless another worker kept one
    /// first, and returns the one kept.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn keep_push_identity(&self, sealed: &[u8]) -> Result<PushIdentity> {
        let mut tx = self.begin_worker().await?;
        sqlx::query(
            "INSERT INTO push_identity (sealed, created_at) VALUES ($1, coldline_now()) ON CONFLICT DO NOTHING",
        )
        .bind(sealed)
        .execute(&mut *tx)
        .await?;
        let row = sqlx::query("SELECT sealed, registered_at FROM push_identity")
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(PushIdentity {
            sealed: row.try_get("sealed")?,
            registered: row
                .try_get::<Option<OffsetDateTime>, _>("registered_at")?
                .is_some(),
        })
    }

    /// Records whether the relay has accepted the instance's key: it has, or it said it does
    /// not know it.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn set_push_registered(&self, registered: bool) -> Result<()> {
        let mut tx = self.begin_worker().await?;
        sqlx::query(
            "UPDATE push_identity SET registered_at = CASE WHEN $1 THEN coldline_now() END",
        )
        .bind(registered)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }
}
