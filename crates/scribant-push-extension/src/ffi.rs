//! The C interface the Notification Service Extension calls (decision 0144): a few functions
//! that take text and give text back, which Swift frees with [`scribant_push_free`].
//!
//! This is the crate's one module allowed `unsafe`, which Aaron agreed to (decision 0144), as
//! for the Mac's notification centre (decision 0048): reading the C strings Swift passes, and
//! giving back strings Swift must hand back to be freed. Each function's safety comment says
//! what the caller promises.

#![allow(unsafe_code, reason = "decision 0144: the extension's C interface")]

use std::ffi::{CStr, CString, c_char};

use scribant_client_core::keys::enclave::EnclaveVault;
use scribant_client_core::push::KeychainPushAccounts;
use serde_json::json;

/// The text `pointer` points to, if it is not null and is UTF-8.
///
/// # Safety
/// `pointer` is null, or points to a NUL-terminated string that stays valid and unchanged
/// while the returned text is used.
unsafe fn text<'a>(pointer: *const c_char) -> Option<&'a str> {
    if pointer.is_null() {
        return None;
    }
    // SAFETY: not null, and the caller promises a NUL-terminated string that outlives 'a.
    unsafe { CStr::from_ptr(pointer) }.to_str().ok()
}

/// Text for Swift, which it frees with [`scribant_push_free`]. Text with a NUL in it, which
/// none of ours has, gives null.
fn give(text: &str) -> *mut c_char {
    CString::new(text).map_or(std::ptr::null_mut(), CString::into_raw)
}

/// The keychain group, as Swift read it from the extension's `Info.plist`: none if empty.
fn group(group: Option<&str>) -> Option<String> {
    group.filter(|g| !g.is_empty()).map(str::to_owned)
}

/// Signs in as `device`, fetches `notification`, and words its alert. Gives back JSON:
/// `{"alert": {...}}` with the alert's `title`, `subtitle`, `body`, `unread`, `account`,
/// `notification` and `object`, or `{"error": "..."}`. It blocks for at most
/// [`crate::DEADLINE`].
///
/// # Safety
/// `device`, `notification` and `keychain_group` are each null or a NUL-terminated string
/// that stays valid and unchanged until this returns. The result is given to
/// [`scribant_push_free`] once, and not used after.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn scribant_push_alert(
    device: *const c_char,
    notification: *const c_char,
    keychain_group: *const c_char,
) -> *mut c_char {
    // SAFETY: the caller promises each pointer is null or a string valid for this call.
    let (device, notification, keychain_group) =
        unsafe { (text(device), text(notification), text(keychain_group)) };
    let answer = match (device, notification) {
        (Some(device), Some(notification)) => {
            let group = group(keychain_group);
            let accounts = KeychainPushAccounts::new(group.clone());
            let vault = EnclaveVault::new(group);
            match crate::fetch_alert_with(&accounts, &vault, device, notification) {
                Ok(alert) => json!({ "alert": alert }),
                Err(error) => json!({ "error": error }),
            }
        }
        _ => json!({ "error": "the push named no device or notification" }),
    };
    give(&answer.to_string())
}

/// What to show if the fetch runs out of time: "New activity in" and the org's name, if the
/// app kept it for `device`, or "New activity".
///
/// # Safety
/// As [`scribant_push_alert`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn scribant_push_fallback(
    device: *const c_char,
    keychain_group: *const c_char,
) -> *mut c_char {
    // SAFETY: the caller promises each pointer is null or a string valid for this call.
    let (device, keychain_group) = unsafe { (text(device), text(keychain_group)) };
    let accounts = KeychainPushAccounts::new(group(keychain_group));
    give(&crate::fallback_with(&accounts, device.unwrap_or_default()))
}

/// Frees text this library gave.
///
/// # Safety
/// `text` is null, or was given by a function of this library and not freed before.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn scribant_push_free(text: *mut c_char) {
    if !text.is_null() {
        // SAFETY: the caller promises it came from `CString::into_raw` here, freed only now.
        drop(unsafe { CString::from_raw(text) });
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    /// The text at `pointer`, freed.
    fn take(pointer: *mut c_char) -> String {
        assert!(!pointer.is_null());
        // SAFETY: given by this library, NUL-terminated, and freed once, after reading.
        let text = unsafe { CStr::from_ptr(pointer) }
            .to_str()
            .unwrap()
            .to_owned();
        // SAFETY: given by this library, not yet freed.
        unsafe { scribant_push_free(pointer) };
        text
    }

    #[test]
    fn text_goes_in_and_comes_back_to_be_freed() {
        let device = CString::new("00000000-0000-0000-0000-000000000000").unwrap();
        // SAFETY: null, or strings that outlive each call.
        let fallback = take(unsafe { scribant_push_fallback(device.as_ptr(), std::ptr::null()) });
        assert_eq!(fallback, "New activity");
        // SAFETY: as above.
        let answer = take(unsafe {
            scribant_push_alert(std::ptr::null(), device.as_ptr(), std::ptr::null())
        });
        let answer: serde_json::Value = serde_json::from_str(&answer).unwrap();
        assert!(answer["error"].is_string(), "{answer}");
        // SAFETY: null is allowed.
        unsafe { scribant_push_free(std::ptr::null_mut()) };
    }
}
