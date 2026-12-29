//! What Settings changes for the user in the org (spec 8.6, 5.3; decisions 0078, 0136, 0137):
//! their notification level and settings, and their devices.
//!
//! What these show is read with the `notificationSettings` and `notificationLevel` live
//! queries, so that a change made on another device shows.

use scribant_client_core::Client;
use scribant_client_core::view::NotificationSettingsView;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::protocol::Failure;

/// A request of Settings', by its `op`.
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Request {
    /// Sets the level on a container: `everything`, `mentions` or `nothing`; or with none, lets
    /// it follow the container above. On the org's root, it is the user's level wherever they
    /// have not chosen otherwise.
    SetNotificationLevel {
        account: String,
        container: String,
        level: Option<String>,
    },
    /// Sets quiet hours, their time zone, and whether this device is muted.
    SetNotificationSettings {
        account: String,
        settings: NotificationSettingsView,
    },
    /// The user's devices in the org, this one first.
    OwnDevices { account: String },
    /// A code for the user's next device, good for ten minutes, once (decision 0136).
    OfferADevice { account: String },
    /// Signs one of the user's devices out: it can never connect again.
    SignOutDevice { account: String, device: String },
}

/// Whether `op` is one of these.
pub(crate) fn asks(op: &str) -> bool {
    matches!(
        op,
        "setNotificationLevel"
            | "setNotificationSettings"
            | "ownDevices"
            | "offerADevice"
            | "signOutDevice"
    )
}

/// Answers one of these requests.
pub(crate) async fn answer(client: &Client, request: Value) -> Result<Value, Failure> {
    let request: Request = serde_json::from_value(request)
        .map_err(|error| Failure::not_allowed(format!("not a request: {error}")))?;
    let account = |id: &str| client.account(id).map_err(Failure::from);
    match request {
        Request::SetNotificationLevel {
            account: id,
            container,
            level,
        } => {
            account(&id)?
                .set_notification_level(&container, level.as_deref())
                .await?;
            Ok(Value::Null)
        }
        Request::SetNotificationSettings {
            account: id,
            settings,
        } => {
            account(&id)?.set_notification_settings(settings).await?;
            Ok(Value::Null)
        }
        Request::OwnDevices { account: id } => Ok(json!(account(&id)?.own_devices().await?)),
        Request::OfferADevice { account: id } => Ok(json!(account(&id)?.offer_a_device().await?)),
        Request::SignOutDevice {
            account: id,
            device,
        } => {
            account(&id)?.revoke_device(&device).await?;
            Ok(Value::Null)
        }
    }
}
