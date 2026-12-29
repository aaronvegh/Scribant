//! Updates on iOS and iPadOS: the App Store's, or `TestFlight`'s, and none of ours (spec 9.2).
//!
//! Stands where `sparkle` does on the Mac, so that the rest of the app is one. The app tells the
//! UI that this build does not update itself, and the UI then shows no updater.

use objc2_foundation::{NSBundle, NSString};
use scribant_client_core::updates::UpdateChannel;
use tauri::{AppHandle, Wry};

/// This build's number (`CFBundleVersion`), or the package version without a bundle.
pub(crate) fn build_number() -> String {
    NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&NSString::from_str("CFBundleVersion"))
        .and_then(|value| value.downcast::<NSString>().ok())
        .map_or_else(|| env!("CARGO_PKG_VERSION").to_owned(), |v| v.to_string())
}

/// There is no updater to start: false.
pub(crate) fn start(_app: &AppHandle<Wry>, _channel: UpdateChannel) -> bool {
    false
}

/// The channel is kept for the person's Macs; nothing here follows it.
pub(crate) fn set_channel(_app: &AppHandle<Wry>, _channel: UpdateChannel) {}

/// Never reached: the app refuses first, since this build does not update itself.
pub(crate) fn check_now(_app: &AppHandle<Wry>) {}

/// Never reached: no update is ever ready here.
pub(crate) fn install_now(_app: &AppHandle<Wry>) {}

/// Nothing has ever checked.
pub(crate) fn refresh_last_checked(_app: &AppHandle<Wry>) {}
