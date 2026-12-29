//! What the app can ask about any object: what its user may do to it, and that they have
//! seen what it told them.

use scribant_client_core::Client;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::protocol::Failure;

/// A request about an object, by its `op`.
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Request {
    /// What the user may do to an object: its verbs, by name, and whether the server gave
    /// them now or they are as they were when last asked.
    Verbs { account: String, object: String },
    /// Marks read the user's notifications about an object and what is under it. How many.
    ReadNotificationsUnder { account: String, object: String },
    /// Makes sure the device holds an object the user can view, to open it where it is
    /// (decision 0078). Whether it holds it now.
    Reveal { account: String, object: String },
}

/// Whether `op` is one of these.
pub(crate) fn asks(op: &str) -> bool {
    matches!(op, "verbs" | "readNotificationsUnder" | "reveal")
}

/// Answers one of these requests.
pub(crate) async fn answer(client: &Client, request: Value) -> Result<Value, Failure> {
    let request: Request = serde_json::from_value(request)
        .map_err(|error| Failure::not_allowed(format!("not a request: {error}")))?;
    let account = |id: &str| client.account(id).map_err(Failure::from);
    match request {
        Request::Verbs {
            account: id,
            object,
        } => Ok(json!(account(&id)?.verbs(&object).await?)),
        Request::ReadNotificationsUnder {
            account: id,
            object,
        } => Ok(json!(
            account(&id)?.read_notifications_under(&object).await?
        )),
        Request::Reveal {
            account: id,
            object,
        } => Ok(json!(account(&id)?.reveal(&object).await?)),
    }
}
