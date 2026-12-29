//! Which releases this device takes (spec 9.5, decision 0050), for the app's updater.
//!
//! The core keeps the channel the person chose, and knows which of the appcast's channels each
//! one takes. The app's updater asks here, so that it holds none of that itself.

use scribant_client_core::Client;
use scribant_client_core::updates::{UpdateChannel, UpdateSettings};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::protocol::Failure;

/// A request about the device's updates, by its `op`.
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Request {
    /// The channel this device takes, and the appcast's channels that come with it.
    UpdateSettings,
    /// Takes releases from `channel` from now on. Answered as `updateSettings` is.
    SetUpdateChannel { channel: UpdateChannel },
}

/// Whether `op` is one of these requests.
pub(crate) fn asks(op: &str) -> bool {
    matches!(op, "updateSettings" | "setUpdateChannel")
}

/// Answers one of these requests.
pub(crate) fn answer(client: &Client, request: &Value) -> Result<Value, Failure> {
    let request = Request::deserialize(request)
        .map_err(|error| Failure::not_allowed(format!("not a request: {error}")))?;
    let channel = match request {
        Request::UpdateSettings => client.update_settings()?.channel,
        Request::SetUpdateChannel { channel } => {
            client.set_update_settings(UpdateSettings { channel })?;
            channel
        }
    };
    Ok(json!({
        "channel": channel,
        // Besides Stable's releases, which the appcast gives no channel.
        "appcastChannels": channel.appcast_channels(),
    }))
}
