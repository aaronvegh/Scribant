//! Push to a phone, on the phone's side (spec 5.10, decision 0144).
//!
//! A push names only a device and a notification. The phone's Notification Service Extension
//! wakes with it and has a few seconds and little memory: it cannot open the account's
//! database or sync. So the app keeps, for each account, what signing in takes, in a store the
//! extension shares, which on iOS is the keychain group the device key is in; and the
//! extension signs in as the device, fetches the notification, and ends the connection
//! ([`fetch_pushed`]).
//!
//! What it keeps is the account's [`AccountRecord`]: the org's address and the address to
//! connect to, the extra roots, the org's pinned key, the device, the user and the org's
//! name. Nothing of the database, and no secret: the device key stays in the Secure Enclave.

use std::collections::BTreeMap;
use std::sync::Mutex;

use scribant_model::{AnnotationId, DeviceId, Object, ObjectId, OrgId, PublicKey};
use scribant_proto::convert;
use scribant_proto::scribant_capnp::{objects, session};
use serde::{Deserialize, Serialize};

use crate::connection::{Connection, Endpoint};
use crate::error::{ClientError, Result};
use crate::keys::KeyVault;
use crate::store::AccountRecord;

/// What the extension needs to sign in to one account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushAccount {
    /// The account's id on this device, which names its device key.
    pub account: String,
    /// The account as the app last recorded it.
    pub record: AccountRecord,
}

/// Where the app keeps each account's [`PushAccount`] for the extension, by the device's id,
/// which is how a push names its account.
pub trait PushAccounts: Send + Sync {
    /// Keeps `account`, replacing what was kept for its device.
    ///
    /// # Errors
    /// If the store cannot be written.
    fn put(&self, account: &PushAccount) -> Result<()>;

    /// What is kept for `device`, if anything.
    ///
    /// # Errors
    /// If the store cannot be read, as before the device's first unlock, or what is kept is
    /// not a [`PushAccount`].
    fn get(&self, device: DeviceId) -> Result<Option<PushAccount>>;

    /// Forgets what is kept for `device`, if anything.
    ///
    /// # Errors
    /// If the store cannot be written.
    fn delete(&self, device: DeviceId) -> Result<()>;
}

/// Push accounts in memory, for tests and for platforms without push.
#[derive(Debug, Default)]
pub struct MemoryPushAccounts(Mutex<BTreeMap<DeviceId, PushAccount>>);

impl MemoryPushAccounts {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, BTreeMap<DeviceId, PushAccount>>> {
        self.0
            .lock()
            .map_err(|_| ClientError::Storage("the push accounts' lock was poisoned".into()))
    }
}

impl PushAccounts for MemoryPushAccounts {
    fn put(&self, account: &PushAccount) -> Result<()> {
        self.lock()?.insert(account.record.device, account.clone());
        Ok(())
    }

    fn get(&self, device: DeviceId) -> Result<Option<PushAccount>> {
        Ok(self.lock()?.get(&device).cloned())
    }

    fn delete(&self, device: DeviceId) -> Result<()> {
        self.lock()?.remove(&device);
        Ok(())
    }
}

/// Push accounts in the data protection keychain, one generic password item per device, in
/// the group the app shares with its extension: readable after the first unlock, on this
/// device only, never synchronised, as the device key is (decision 0004).
#[cfg(any(target_os = "macos", target_os = "ios"))]
#[derive(Debug, Clone)]
pub struct KeychainPushAccounts {
    service: String,
    access_group: Option<String>,
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
impl KeychainPushAccounts {
    /// The service push accounts are kept under, the same in the app and the extension.
    pub const SERVICE: &str = "com.innoveghtive.coldline.push";

    /// Push accounts in `access_group`, the group the extension shares.
    #[must_use]
    pub fn new(access_group: Option<String>) -> Self {
        Self {
            service: Self::SERVICE.to_owned(),
            access_group,
        }
    }

    fn options(&self, device: DeviceId) -> security_framework::passwords_options::PasswordOptions {
        let mut options =
            security_framework::passwords_options::PasswordOptions::new_generic_password(
                &self.service,
                &device.to_string(),
            );
        options.use_protected_keychain();
        if let Some(group) = &self.access_group {
            options.set_access_group(group);
        }
        options
    }
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn keychain_error(what: &str, error: security_framework::base::Error) -> ClientError {
    ClientError::Key(format!("keychain, {what}: {error}"))
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
impl PushAccounts for KeychainPushAccounts {
    fn put(&self, account: &PushAccount) -> Result<()> {
        use security_framework::access_control::{ProtectionMode, SecAccessControl};

        let bytes = serde_json::to_vec(account)
            .map_err(|e| ClientError::Storage(format!("a push account: {e}")))?;
        self.delete(account.record.device)?;
        let mut options = self.options(account.record.device);
        let access = SecAccessControl::create_with_protection(
            Some(ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly),
            0,
        )
        .map_err(|e| keychain_error("access control", e))?;
        options.set_access_control(access);
        options.set_access_synchronized(Some(false));
        security_framework::passwords::set_generic_password_options(&bytes, options)
            .map_err(|e| keychain_error("keeping a push account", e))
    }

    fn get(&self, device: DeviceId) -> Result<Option<PushAccount>> {
        match security_framework::passwords::generic_password(self.options(device)) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|e| ClientError::Storage(format!("a push account: {e}"))),
            Err(e) if e.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(None),
            Err(e) => Err(keychain_error("reading a push account", e)),
        }
    }

    fn delete(&self, device: DeviceId) -> Result<()> {
        match security_framework::passwords::delete_generic_password_options(self.options(device)) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(()),
            Err(e) => Err(keychain_error("forgetting a push account", e)),
        }
    }
}

/// A pushed notification, as the extension fetched it: enough to word its alert and set the
/// badge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pushed {
    /// The account it came to, on this device.
    pub account: String,
    /// The org's name, as the app last recorded it.
    pub org_name: String,
    /// The notification.
    pub notification: String,
    /// Why it was made: `mention`, `share`, `message`, `reply`, `activity`, `mail`,
    /// `reminder`, `not_sent`, `app`, or another the app does not know yet.
    pub trigger: String,
    /// The object it is about.
    pub object: String,
    /// The object's name, if it has one (decision 0048: its `name`, `title` or `subject`).
    pub object_name: Option<String>,
    /// Where it is, by name: the nearest of the object and its containers that has one, as a
    /// message's channel or a comment's issue. `None` if none of them has a name.
    pub place_name: Option<String>,
    /// Whether it is in a direct conversation, which has no name of its own.
    pub in_direct: bool,
    /// Who caused it, by name, if the directory shows them.
    pub actor_name: Option<String>,
    /// An app's own title and text, for an app's notification.
    pub title: Option<String>,
    /// An app's own text.
    pub text: Option<String>,
    /// How many of the person's notifications in this account are unread.
    pub unread: u32,
}

/// The org's name for `device`'s account, if the app kept it: the extension words its
/// fallback alert with it before it fetches anything.
///
/// # Errors
/// If the store cannot be read.
pub fn org_name(accounts: &dyn PushAccounts, device: &str) -> Result<Option<String>> {
    let device = parse_device(device)?;
    Ok(accounts.get(device)?.map(|a| a.record.org_name))
}

fn parse_device(device: &str) -> Result<DeviceId> {
    uuid::Uuid::parse_str(device)
        .map(DeviceId::from_uuid)
        .map_err(|_| ClientError::Protocol(format!("{device:?} is not a device")))
}

/// Signs in to the account of `device` as that device, fetches `notification`, and ends the
/// connection (spec 5.10). The sign-in is the app's own: the org's key is checked against the
/// pinned one, and the signature is bound to the TLS session (decision 0010).
///
/// It runs inside a [`tokio::task::LocalSet`] on a current-thread runtime, as the engine's
/// thread does: Cap'n Proto's RPC is not `Send`, and the device key never leaves the thread it
/// was found on.
///
/// # Errors
/// [`ClientError::NoAccount`] if no account on this phone is `device`'s; or if the device
/// key is missing, the server cannot be reached or refuses, or the notification is not the
/// person's to see.
pub async fn fetch_pushed(
    accounts: &dyn PushAccounts,
    vault: &dyn KeyVault,
    device: &str,
    notification: &str,
) -> Result<Pushed> {
    let device = parse_device(device)?;
    let id = uuid::Uuid::parse_str(notification)
        .map(AnnotationId::from_uuid)
        .map_err(|_| ClientError::Protocol(format!("{notification:?} is not a notification")))?;
    let PushAccount { account, record } = accounts.get(device)?.ok_or(ClientError::NoAccount)?;
    let key = vault
        .find(&crate::client::key_label(&account))?
        .ok_or_else(|| ClientError::Key("the device key is missing".into()))?;
    let org_key = PublicKey::from_sec1(&record.org_key)
        .map_err(|e| ClientError::Protocol(format!("the pinned org key: {e}")))?;
    let endpoint = Endpoint {
        host: record.host.clone(),
        port: record.port,
        connect_to: record.connect_to,
        extra_roots: record.extra_roots.clone(),
    };
    let connection = Connection::open(&endpoint).await?;
    let session = connection
        .sign_in(&org_key, record.device, key.as_ref())
        .await?;
    let notifications = session
        .notifications_request()
        .send()
        .pipeline
        .get_notifications();
    let mut request = notifications.fetch_request();
    request.get().set_id(id.as_uuid().as_bytes());
    let response = request.send().promise.await?;
    let reply = response.get()?;
    let annotation = convert::read_annotation(reply.get_notification()?)
        .map_err(|e| ClientError::Protocol(e.to_string()))?;
    let object = convert::read_object(record.org, reply.get_object()?)
        .map_err(|e| ClientError::Protocol(e.to_string()))?;
    let text = |field: &str| {
        annotation
            .value
            .get(field)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    };
    let actor_name = reply.get_actor_name()?.to_str().unwrap_or_default().trim();
    let place = place_of(&session, record.org, &object).await;
    Ok(Pushed {
        account,
        org_name: record.org_name,
        notification: annotation.id.to_string(),
        trigger: text("trigger").unwrap_or_default(),
        object: annotation.object.to_string(),
        object_name: object_name(&object.body),
        place_name: match &place {
            Place::Named(name) => Some(name.clone()),
            Place::Direct | Place::Nameless => None,
        },
        in_direct: place == Place::Direct,
        actor_name: (!actor_name.is_empty()).then(|| actor_name.to_owned()),
        title: text("title"),
        text: text("text"),
        unread: reply.get_unread(),
    })
}

/// The type of a direct conversation, which is named by who is in it, not by a name of its own.
const DIRECT: &str = "coldline.chat.direct";
/// The most containers looked through for a name: a message's conversation, a comment's issue.
const PLACE_DEPTH: usize = 3;

/// Where a notification is, as its alert names it (decision 0048: "in Roadmap").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// The nearest of the object and its containers with a name.
    Named(String),
    /// A direct conversation, which has no name to give.
    Direct,
    /// None of them has a name.
    Nameless,
}

/// One step in finding where an object is: its own name, a direct conversation, or its
/// container to look at next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaceStep {
    /// The place is found.
    Found(Place),
    /// The object has no name: its container is looked at next.
    Up(ObjectId),
}

/// Where `object` is, or the container to look at next.
#[must_use]
pub fn place_step(object: &Object) -> PlaceStep {
    if object.type_ref.name.as_str() == DIRECT {
        return PlaceStep::Found(Place::Direct);
    }
    if let Some(name) = object_name(&object.body) {
        return PlaceStep::Found(Place::Named(name));
    }
    object
        .parent
        .map_or(PlaceStep::Found(Place::Nameless), PlaceStep::Up)
}

/// Where `object` is: itself if it has a name, else the nearest of its containers that has
/// one, as a message's channel. A container that cannot be fetched leaves it nameless: the
/// alert is still shown, with less in it.
async fn place_of(session: &session::Client, org: OrgId, object: &Object) -> Place {
    let objects = session.objects_request().send().pipeline.get_objects();
    let mut step = place_step(object);
    for _ in 0..PLACE_DEPTH {
        let PlaceStep::Up(parent) = step else { break };
        let mut request = objects.get_request();
        request.get().set_id(parent.as_uuid().as_bytes());
        let fetched = match request.send().promise.await {
            Ok(response) => response
                .get()
                .and_then(objects::get_results::Reader::get_object)
                .ok()
                .and_then(|o| convert::read_object(org, o).ok()),
            Err(error) => {
                tracing::debug!(%error, "fetching a notification's container");
                None
            }
        };
        let Some(container) = fetched else {
            return Place::Nameless;
        };
        step = place_step(&container);
    }
    match step {
        PlaceStep::Found(place) => place,
        PlaceStep::Up(_) => Place::Nameless,
    }
}

/// What a notification's alert says it is about, as this device holds it: the object's name,
/// and where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    /// The object's name, if it has one.
    pub name: Option<String>,
    /// Where it is.
    pub place: Place,
}

impl crate::client::Account {
    /// What a notification about `object` is about, from what this device holds: the Mac
    /// words its alert with it (decision 0048), as the phone's extension words a pushed one
    /// with what it fetches. An object or container the device does not hold leaves the alert
    /// with less in it, never without one.
    ///
    /// # Errors
    /// If `object` is not an id, the store cannot be read, or the account is gone.
    pub async fn notification_about(&self, object: &str) -> Result<About> {
        let id = crate::client::parse_id(object)?;
        self.handle
            .call(move |shared| {
                shared.with_store(|store| {
                    let Some(object) = store.object(id)? else {
                        return Ok(About {
                            name: None,
                            place: Place::Nameless,
                        });
                    };
                    let mut step = place_step(&object);
                    for _ in 0..PLACE_DEPTH {
                        let PlaceStep::Up(parent) = step else { break };
                        step = store
                            .object(parent)?
                            .map_or(PlaceStep::Found(Place::Nameless), |c| place_step(&c));
                    }
                    Ok(About {
                        name: object_name(&object.body),
                        place: match step {
                            PlaceStep::Found(place) => place,
                            PlaceStep::Up(_) => Place::Nameless,
                        },
                    })
                })
            })
            .await
    }
}

/// An object's name, as the Mac's alerts take it (decision 0048): its `name`, `title` or
/// `subject`, whichever comes first and is not blank.
#[must_use]
pub fn object_name(body: &serde_json::Value) -> Option<String> {
    ["name", "title", "subject"].iter().find_map(|field| {
        body.get(field)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use serde_json::json;

    use super::*;

    #[test]
    fn an_object_is_named_by_its_name_title_or_subject() {
        assert_eq!(
            object_name(&json!({ "name": "general" })).as_deref(),
            Some("general")
        );
        assert_eq!(
            object_name(&json!({ "name": " ", "title": "Plan" })).as_deref(),
            Some("Plan")
        );
        assert_eq!(
            object_name(&json!({ "subject": "Hello" })).as_deref(),
            Some("Hello")
        );
        assert_eq!(object_name(&json!({ "name": 3 })), None);
        assert_eq!(object_name(&json!({})), None);
    }

    /// An object of `type_name` with `body`, in `parent`.
    fn object(type_name: &str, parent: Option<ObjectId>, body: serde_json::Value) -> Object {
        let path: Vec<ObjectId> = parent.into_iter().collect();
        let mut object = crate::store::tests::object(ObjectId::generate(), &path, 1);
        object.type_ref.name = type_name.parse().unwrap();
        object.body = body;
        object
    }

    #[test]
    fn a_notification_is_where_the_nearest_named_object_is() {
        // A message has no name: its conversation is looked at next (decision 0048).
        let channel = ObjectId::generate();
        let message = object(
            "coldline.chat.message",
            Some(channel),
            json!({ "text": "hi" }),
        );
        assert_eq!(place_step(&message), PlaceStep::Up(channel));
        let named = object("coldline.chat.channel", None, json!({ "name": "home" }));
        assert_eq!(
            place_step(&named),
            PlaceStep::Found(Place::Named("home".into()))
        );
        // A direct conversation has no name to give.
        let direct = object("coldline.chat.direct", Some(channel), json!({}));
        assert_eq!(place_step(&direct), PlaceStep::Found(Place::Direct));
        // Nothing above, and no name: nameless.
        let root = object("coldline.space", None, json!({}));
        assert_eq!(place_step(&root), PlaceStep::Found(Place::Nameless));
    }

    #[test]
    fn a_device_that_is_not_one_is_refused() {
        let accounts = MemoryPushAccounts::default();
        assert!(org_name(&accounts, "not a device").is_err());
        assert_eq!(
            org_name(&accounts, &uuid::Uuid::nil().to_string()).unwrap(),
            None
        );
    }
}
