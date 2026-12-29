//! The Rust side of Scribant's Notification Service Extension on iOS (spec 5.10, decision
//! 0144).
//!
//! A push names only a device and a notification. The extension, woken by it with the app
//! not running, calls [`ffi::scribant_push_alert`]: this signs in as the device with the
//! app's own sign-in, from what the app kept for it in the keychain group they share, fetches
//! the notification, and words its alert from the app's Fluent messages. If that takes too
//! long, the extension shows [`ffi::scribant_push_fallback`], which names the org.
//!
//! The C interface is in [`ffi`], the crate's one module with `unsafe` (decision 0144).

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub mod ffi;
pub mod words;

use std::time::Duration;

use scribant_client_core::KeyVault;
use scribant_client_core::push::{self, PushAccounts};

pub use words::{Alert, Words};

/// How long the fetch may take. iOS gives the extension about 30 seconds; what is left is for
/// the fallback.
pub const DEADLINE: Duration = Duration::from_secs(20);

/// Signs in as `device`, fetches `notification` and words its alert, within [`DEADLINE`].
///
/// It makes its own current-thread runtime, as the extension's thread has none.
///
/// # Errors
/// Why there is no alert to show, in words for the log: no account for the device, no device
/// key, the server unreachable or refusing, the notification not the person's, or time up.
pub fn fetch_alert_with(
    accounts: &dyn PushAccounts,
    vault: &dyn KeyVault,
    device: &str,
    notification: &str,
) -> Result<Alert, String> {
    let words = Words::english()?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("a runtime: {e}"))?;
    let local = tokio::task::LocalSet::new();
    let fetched = runtime.block_on(local.run_until(async {
        tokio::time::timeout(
            DEADLINE,
            Box::pin(push::fetch_pushed(accounts, vault, device, notification)),
        )
        .await
    }));
    let pushed = fetched
        .map_err(|_| "the fetch took too long".to_owned())?
        .map_err(|e| e.to_string())?;
    Ok(words.alert(&pushed))
}

/// What the extension shows if it runs out of time: "New activity in" and the org's name, if
/// the app kept it for `device`.
#[must_use]
pub fn fallback_with(accounts: &dyn PushAccounts, device: &str) -> String {
    let org = push::org_name(accounts, device).ok().flatten();
    Words::english().map_or_else(|_| String::new(), |w| w.fallback(org.as_deref()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use scribant_client_core::SoftwareVault;
    use scribant_client_core::push::MemoryPushAccounts;
    use scribant_client_core::secrets::MemorySecrets;

    use super::*;

    #[test]
    fn a_device_with_no_account_here_has_no_alert_and_a_plain_fallback() {
        let accounts = MemoryPushAccounts::default();
        let vault = SoftwareVault::new(std::sync::Arc::new(MemorySecrets::default()));
        let nobody = "00000000-0000-0000-0000-000000000000";
        assert!(fetch_alert_with(&accounts, &vault, nobody, nobody).is_err());
        assert!(fetch_alert_with(&accounts, &vault, "not a device", nobody).is_err());
        assert_eq!(fallback_with(&accounts, nobody), "New activity");
    }
}
