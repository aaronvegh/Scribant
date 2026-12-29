//! Push to phones, through the push relay (spec 5.10, decision 0144).
//!
//! Each notification that alerts queues a `push` job with it. The job reads again what it is to
//! send: nothing if the notification has gone, been read, or no longer alerts, or if its holder
//! is using one of their devices now (spec 8.6). Otherwise it sends each of their phones a push
//! naming the device and the notification, signed with the instance's key, which is made the
//! first time it is needed, kept sealed with the master key, and registered with the relay
//! before the first push and again whenever the relay says it does not know it.
//!
//! A push is a wake-up, and a late one is worse than none: one for a notification older than
//! [`STALE_AFTER`] is not sent. A failure is tried again only while no phone has been sent the
//! push, so that a phone is never woken twice for one notification.

use std::sync::Arc;
use std::time::Duration;

use scribant_events::Hub;
use scribant_model::{AnnotationId, OrgId};
use scribant_push::client::{ClientError, RelayClient};
use scribant_push::wire::{DeviceToken, Environment, InstanceKey, Outcome, Push};
use scribant_store::{PushEnvironment, PushTarget, Store};
use tokio::sync::OnceCell;

use crate::config::PushConfig;
use crate::secrets::MasterKey;

/// How old a notification may be and still be pushed.
const STALE_AFTER: Duration = Duration::from_mins(15);

/// Sends pushes for the job workers.
pub(crate) struct Pusher {
    store: Store,
    master: Arc<MasterKey>,
    hub: Arc<Hub>,
    relay: RelayClient,
    key: OnceCell<InstanceKey>,
}

/// How one phone's push went.
enum Sent {
    /// The relay took it.
    Yes,
    /// It was not sent, and may be tried again.
    No(String),
}

impl Pusher {
    /// The pusher `config` asks for, or `None` if this instance sends no pushes.
    ///
    /// # Errors
    /// If the relay's address or certificates are wrong.
    pub(crate) fn from_config(
        config: &PushConfig,
        store: &Store,
        master: &Arc<MasterKey>,
        hub: &Arc<Hub>,
    ) -> anyhow::Result<Option<Arc<Self>>> {
        if !config.enabled {
            tracing::info!("push to phones is off for this instance");
            return Ok(None);
        }
        // Plain HTTP only reaches a relay on the install's own network; the config says so.
        let relay = RelayClient::new(&config.relay, config.ca_file.as_deref(), true)
            .map_err(|e| anyhow::anyhow!("push.relay: {e}"))?;
        Ok(Some(Arc::new(Self {
            store: store.clone(),
            master: Arc::clone(master),
            hub: Arc::clone(hub),
            relay,
            key: OnceCell::new(),
        })))
    }

    /// Runs the push job for `notification` in `org`.
    ///
    /// # Errors
    /// If no phone could be sent it and it may be tried again: the relay could not be
    /// reached, or limited this instance.
    pub(crate) async fn send(&self, org: OrgId, notification: AnnotationId) -> Result<(), String> {
        let Some(targets) = self
            .store
            .push_targets(org, notification)
            .await
            .map_err(|e| e.to_string())?
        else {
            return Ok(());
        };
        if targets.devices.is_empty() {
            return Ok(());
        }
        let age = self.store.now() - targets.made_at;
        if age > STALE_AFTER {
            tracing::info!(%notification, "a push not sent: its notification is no longer new");
            return Ok(());
        }
        if self.hub.presence().in_use(org, targets.holder).await {
            tracing::debug!(%notification, "no push: its holder is using a device");
            return Ok(());
        }
        let key = self.key().await?;
        let mut sent = 0;
        let mut failures = Vec::new();
        for target in &targets.devices {
            match self.push(org, key, notification, target).await {
                Sent::Yes => sent += 1,
                Sent::No(why) => failures.push(why),
            }
        }
        if failures.is_empty() {
            return Ok(());
        }
        if sent == 0 {
            return Err(failures.join("; "));
        }
        // Some phones have it: trying again would wake them twice.
        tracing::warn!(%notification, failures = %failures.join("; "), "a push reached only some phones");
        Ok(())
    }

    /// Sends one phone its push, registering the instance's key first if the relay does not
    /// know it.
    async fn push(
        &self,
        org: OrgId,
        key: &InstanceKey,
        notification: AnnotationId,
        target: &PushTarget,
    ) -> Sent {
        let Ok(token) = DeviceToken::try_from(target.token.clone()) else {
            // The store checks tokens as it takes them, so this is not one Apple gave.
            tracing::warn!(device = %target.device, "a push token the relay would refuse; forgetting it");
            self.forget(org, target).await;
            return Sent::Yes;
        };
        let push = Push {
            token,
            environment: match target.environment {
                PushEnvironment::Production => Environment::Production,
                PushEnvironment::Development => Environment::Development,
            },
            account: target.device.as_uuid(),
            notification: notification.as_uuid(),
        };
        for _ in 0..2 {
            match self.relay.push(key, &push).await {
                Ok(Outcome::Sent) => return Sent::Yes,
                Ok(Outcome::Gone) => {
                    tracing::info!(device = %target.device, "Apple says a push token is gone; forgetting it");
                    self.forget(org, target).await;
                    return Sent::Yes;
                }
                Ok(Outcome::Unregistered) => {
                    if let Err(error) = self.store.set_push_registered(false).await {
                        tracing::warn!(%error, "could not record that the relay forgot this instance");
                    }
                    if let Err(error) = self.register(key).await {
                        return Sent::No(error);
                    }
                }
                Ok(Outcome::Limited { retry_after }) => {
                    return Sent::No(format!(
                        "the relay limits this instance; it may send again in {retry_after}s"
                    ));
                }
                Err(error @ (ClientError::Refused { .. } | ClientError::Address(_))) => {
                    // A push the relay refuses as malformed would be refused again.
                    tracing::warn!(%error, device = %target.device, "the relay refused a push");
                    return Sent::Yes;
                }
                Err(error) => return Sent::No(error.to_string()),
            }
        }
        Sent::No("the relay forgot this instance as soon as it registered".to_owned())
    }

    async fn forget(&self, org: OrgId, target: &PushTarget) {
        if let Err(error) = self
            .store
            .forget_push_token(org, target.device, &target.token)
            .await
        {
            tracing::warn!(%error, device = %target.device, "could not forget a push token");
        }
    }

    /// The instance's key, made and kept the first time, and registered with the relay if it
    /// is not yet.
    async fn key(&self) -> Result<&InstanceKey, String> {
        self.key
            .get_or_try_init(|| async {
                let found = self
                    .store
                    .push_identity()
                    .await
                    .map_err(|e| e.to_string())?;
                let kept = if let Some(kept) = found {
                    kept
                } else {
                    let pkcs8 = InstanceKey::generate()
                        .map_err(|_| "no randomness for the relay key".to_owned())?;
                    let sealed = self
                        .master
                        .seal_relay_key(&pkcs8)
                        .map_err(|e| e.to_string())?;
                    // Another worker may have made one first: theirs is kept, and used.
                    self.store
                        .keep_push_identity(&sealed)
                        .await
                        .map_err(|e| e.to_string())?
                };
                let pkcs8 = self
                    .master
                    .open_relay_key(&kept.sealed)
                    .map_err(|e| format!("the relay key: {e}"))?;
                let key = InstanceKey::from_pkcs8(&pkcs8)
                    .map_err(|_| "the relay key is not an Ed25519 key".to_owned())?;
                if !kept.registered {
                    self.register(&key).await?;
                }
                Ok(key)
            })
            .await
    }

    async fn register(&self, key: &InstanceKey) -> Result<(), String> {
        self.relay
            .register(key)
            .await
            .map_err(|e| format!("registering with the relay: {e}"))?;
        tracing::info!(instance = %key.id().encode(), "registered with the push relay");
        self.store
            .set_push_registered(true)
            .await
            .map_err(|e| e.to_string())
    }
}
