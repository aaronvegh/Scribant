//! What the app asks about the user's notifications (spec 8.6, decisions 0033, 0048): what an
//! alert is about, marking them read, telling the server whether the person is using this
//! Mac, so that it pushes to their phone while they are away, and giving it the phone's push
//! token (decision 0144).
//!
//! The core decides what alerts and raises it as the `notified` change; the app words the alert
//! and posts it, and keeps the Dock's count from the `notifications` live query.

use scribant_client_core::Client;
use scribant_client_core::push::Place;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::protocol::Failure;

/// A request about notifications, by its `op`.
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Request {
    /// What a notification about `object` is about, from what the device holds: the
    /// object's name, if it has one, and where it is: `{"kind": "named", "name": …}`,
    /// `{"kind": "direct"}` for a direct conversation, or `{"kind": "nameless"}`.
    NotificationAbout { account: String, object: String },
    /// Marks a notification read, or unread.
    MarkNotification {
        account: String,
        notification: String,
        read: bool,
    },
    /// Marks read the notifications about what the user has already seen (decision 0145).
    /// How many.
    ReadSeenNotifications { account: String },
    /// Whether the person is using this device: the server pushes to their phone only while
    /// they use none of their devices (spec 8.6).
    SetActive { account: String, active: bool },
    /// Gives the server this device's push token (spec 5.10, decision 0144): the token as hex,
    /// and `production` or `development`. An empty token forgets it.
    RegisterPush {
        account: String,
        token: String,
        environment: String,
    },
}

/// Whether `op` is one of these.
pub(crate) fn asks(op: &str) -> bool {
    matches!(
        op,
        "notificationAbout"
            | "markNotification"
            | "readSeenNotifications"
            | "setActive"
            | "registerPush"
    )
}

/// Answers one of these requests.
pub(crate) async fn answer(client: &Client, request: Value) -> Result<Value, Failure> {
    let request: Request = serde_json::from_value(request)
        .map_err(|error| Failure::not_allowed(format!("not a request: {error}")))?;
    let account = |id: &str| client.account(id).map_err(Failure::from);
    match request {
        Request::NotificationAbout {
            account: id,
            object,
        } => {
            let about = account(&id)?.notification_about(&object).await?;
            let place = match about.place {
                Place::Named(name) => json!({ "kind": "named", "name": name }),
                Place::Direct => json!({ "kind": "direct" }),
                Place::Nameless => json!({ "kind": "nameless" }),
            };
            Ok(json!({ "name": about.name, "place": place }))
        }
        Request::MarkNotification {
            account: id,
            notification,
            read,
        } => {
            account(&id)?.mark_notification(&notification, read).await?;
            Ok(Value::Null)
        }
        Request::ReadSeenNotifications { account: id } => {
            Ok(json!(account(&id)?.read_seen_notifications().await?))
        }
        Request::SetActive {
            account: id,
            active,
        } => {
            account(&id)?.set_active(active).await?;
            Ok(Value::Null)
        }
        Request::RegisterPush {
            account: id,
            token,
            environment,
        } => {
            account(&id)?.register_push(&token, &environment).await?;
            Ok(Value::Null)
        }
    }
}
