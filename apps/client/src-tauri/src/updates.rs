//! Updates (spec 9.5, decision 0050): what the updater is doing, for the Settings window.
//!
//! Sparkle does the work ([`crate::sparkle`]): it checks the appcast every six hours, downloads
//! a newer release in the background, checks its signature, and installs it when Scribant
//! quits. This module holds what the UI shows of that, tells the UI each time it changes, and
//! passes on what the person asks for: another channel, a check now, or a restart now.
//!
//! A build without Sparkle, such as one made on a developer's Mac, says so and never updates.

#![cfg_attr(
    not(target_os = "macos"),
    allow(
        dead_code,
        reason = "only the Mac has an updater to report on; the UI is one, so the view's types stay"
    )
)]

use std::sync::{Mutex, OnceLock};

use scribant_client_core::updates::UpdateChannel;
use serde::Serialize;
use tauri::{AppHandle, Emitter as _, Wry};
use ts_rs::TS;

/// The event that carries an [`UpdatesView`] to the UI.
pub(crate) const UPDATES_EVENT: &str = "updates";

/// What the updater is doing.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum UpdateStatus {
    /// Waiting for the next check.
    Idle,
    /// Asking the appcast for a newer release.
    Checking,
    /// The last check found nothing newer.
    UpToDate,
    /// Downloading a release.
    Downloading {
        /// Bytes received so far.
        #[ts(type = "number")]
        received: u64,
        /// Bytes in all, once the server has said.
        #[ts(type = "number | null")]
        total: Option<u64>,
    },
    /// Unpacking and checking what was downloaded.
    Preparing,
    /// A release is ready: it is installed when Scribant quits, or now with a restart.
    Ready {
        /// Its version, as people read it.
        version: String,
    },
    /// Installing, with Scribant about to restart.
    Installing,
    /// The last check or download failed. The details are in the log.
    Failed,
}

/// The updater as the Settings window shows it.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdatesView {
    /// Whether this build updates itself: false for one made on a developer's Mac.
    pub available: bool,
    /// This build's version, such as `0.1.0` or `0.1.0-nightly.57`.
    pub version: String,
    /// This build's number, which only grows from one release to the next.
    pub build: String,
    /// The channel this device takes releases from.
    pub channel: UpdateChannel,
    /// What the updater is doing.
    pub status: UpdateStatus,
    /// When the appcast was last checked, in milliseconds since 1970, if ever.
    #[ts(type = "number | null")]
    pub last_checked: Option<u64>,
}

/// The view, changed by the updater on the main thread and read by commands on any.
static VIEW: Mutex<Option<UpdatesView>> = Mutex::new(None);

/// The app, to tell the UI of each change.
static APP: OnceLock<AppHandle<Wry>> = OnceLock::new();

/// Starts the updater, if this build has one, on the channel chosen.
pub(crate) fn start(app: &AppHandle<Wry>, channel: UpdateChannel) {
    let _ = APP.set(app.clone());
    let build = crate::sparkle::build_number();
    let version = app.package_info().version.to_string();
    let available = crate::sparkle::start(app, channel);
    set(|view| {
        *view = Some(UpdatesView {
            available,
            version,
            build,
            channel,
            status: UpdateStatus::Idle,
            last_checked: None,
        });
    });
    crate::sparkle::refresh_last_checked(app);
}

/// The view now.
pub(crate) fn view() -> Option<UpdatesView> {
    VIEW.lock().ok().and_then(|view| view.clone())
}

/// Changes the view, and tells the UI if that changed it.
fn set(change: impl FnOnce(&mut Option<UpdatesView>)) {
    let changed = {
        let Ok(mut view) = VIEW.lock() else {
            tracing::error!("the updater's view lock was poisoned");
            return;
        };
        let before = view.clone();
        change(&mut view);
        (*view != before).then(|| view.clone()).flatten()
    };
    if let (Some(view), Some(app)) = (changed, APP.get())
        && let Err(error) = app.emit(UPDATES_EVENT, view)
    {
        tracing::warn!(%error, "telling the UI about the updater");
    }
}

/// Sets what the updater is doing.
pub(crate) fn status(status: UpdateStatus) {
    tracing::debug!(?status, "updater");
    set(|view| {
        if let Some(view) = view {
            view.status = status;
        }
    });
}

/// Adds to the bytes downloaded.
pub(crate) fn received(bytes: u64) {
    set(|view| {
        if let Some(UpdatesView {
            status: UpdateStatus::Downloading { received, .. },
            ..
        }) = view
        {
            *received = received.saturating_add(bytes);
        }
    });
}

/// Sets how many bytes the download holds in all.
pub(crate) fn expected(bytes: u64) {
    set(|view| {
        if let Some(UpdatesView {
            status: UpdateStatus::Downloading { total, .. },
            ..
        }) = view
        {
            *total = Some(bytes);
        }
    });
}

/// Records when the appcast was last checked.
pub(crate) fn checked_at(millis: Option<u64>) {
    set(|view| {
        if let Some(view) = view {
            view.last_checked = millis;
        }
    });
}

/// Records the channel chosen, and has the updater check it soon.
pub(crate) fn channel_changed(app: &AppHandle<Wry>, channel: UpdateChannel) {
    set(|view| {
        if let Some(view) = view {
            view.channel = channel;
        }
    });
    crate::sparkle::set_channel(app, channel);
}

/// Checks for a newer release now, as the person asked.
pub(crate) fn check_now(app: &AppHandle<Wry>) -> Result<(), String> {
    if !view().is_some_and(|v| v.available) {
        return Err("this build does not update itself".into());
    }
    crate::sparkle::check_now(app);
    Ok(())
}

/// Installs the release that is ready, restarting Scribant.
pub(crate) fn install_now(app: &AppHandle<Wry>) -> Result<(), String> {
    if !view().is_some_and(|v| matches!(v.status, UpdateStatus::Ready { .. })) {
        return Err("no update is ready to install".into());
    }
    crate::sparkle::install_now(app);
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn the_view_is_what_the_ui_reads() {
        let view = UpdatesView {
            available: true,
            version: "0.1.0-nightly.57".into(),
            build: "57".into(),
            channel: UpdateChannel::Nightly,
            status: UpdateStatus::Downloading {
                received: 10,
                total: None,
            },
            last_checked: Some(1_763_200_000_000),
        };
        assert_eq!(
            serde_json::to_value(&view).unwrap(),
            serde_json::json!({
                "available": true,
                "version": "0.1.0-nightly.57",
                "build": "57",
                "channel": "nightly",
                "status": { "kind": "downloading", "received": 10, "total": null },
                "lastChecked": 1_763_200_000_000_u64,
            })
        );
        assert_eq!(
            serde_json::to_value(UpdateStatus::Ready {
                version: "0.2.0".into()
            })
            .unwrap(),
            serde_json::json!({ "kind": "ready", "version": "0.2.0" })
        );
    }
}
