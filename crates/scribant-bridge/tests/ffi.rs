//! The C functions Swift calls: the core starts, answers a request through the callback, and
//! stops; and a start that fails says why and returns null.

#![allow(
    unsafe_code,
    clippy::unwrap_used,
    reason = "tests of the C boundary, which can only be called unsafely"
)]

use std::ffi::c_void;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use scribant_bridge::ffi::{scribant_bridge_send, scribant_bridge_start, scribant_bridge_stop};
use serde_json::{Value, json};

/// What the callback is given as its context: the lines it has been called with.
type Lines = Mutex<Vec<Value>>;

extern "C" fn keep(context: *mut c_void, line: *const u8, length: usize) {
    // SAFETY: `context` is the `Lines` each test passes to `scribant_bridge_start`, which
    // outlives the bridge; `line` is `length` bytes of UTF-8 for as long as this call lasts.
    let (lines, line) = unsafe {
        (
            &*context.cast::<Lines>(),
            std::slice::from_raw_parts(line, length),
        )
    };
    lines
        .lock()
        .unwrap()
        .push(serde_json::from_slice(line).unwrap());
}

fn wait_for(lines: &Lines, what: &str, found: impl Fn(&Value) -> bool) -> Value {
    let began = Instant::now();
    loop {
        if let Some(line) = lines.lock().unwrap().iter().find(|line| found(line)) {
            return line.clone();
        }
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "no {what} came: {:?}",
            lines.lock().unwrap()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn the_core_starts_answers_and_stops() {
    let folder = tempfile::tempdir().unwrap();
    let config = json!({ "dataDir": folder.path(), "keys": { "kind": "files" } }).to_string();
    let lines = Box::new(Lines::default());
    let context = std::ptr::from_ref::<Lines>(&lines)
        .cast_mut()
        .cast::<c_void>();
    // SAFETY: `config` is that many readable bytes; `keep` may be called from any thread with
    // `context`, which lives until after the bridge is stopped.
    let bridge = unsafe { scribant_bridge_start(config.as_ptr(), config.len(), keep, context) };
    assert!(
        !bridge.is_null(),
        "it did not start: {:?}",
        lines.lock().unwrap()
    );

    let request = json!({ "id": 1, "op": "accounts" }).to_string();
    // SAFETY: `bridge` is live, and `request` is that many readable bytes.
    unsafe { scribant_bridge_send(bridge, request.as_ptr(), request.len()) };
    let answer = wait_for(&lines, "answer", |line| line["id"] == 1);
    assert_eq!(answer["ok"], json!([]), "a new folder holds no account");

    // A line that is not UTF-8, and a null bridge, are ignored and harm nothing.
    let not_text = [0xFF_u8, 0xFE];
    // SAFETY: `bridge` is live, and the bytes are readable; the second call's bridge is null,
    // which the function allows.
    unsafe {
        scribant_bridge_send(bridge, not_text.as_ptr(), not_text.len());
        scribant_bridge_send(std::ptr::null(), request.as_ptr(), request.len());
    }
    let request = json!({ "id": 2, "op": "accounts" }).to_string();
    // SAFETY: as above.
    unsafe { scribant_bridge_send(bridge, request.as_ptr(), request.len()) };
    wait_for(&lines, "second answer", |line| line["id"] == 2);

    // The channel this device takes releases from (spec 9.5): Stable until another is chosen,
    // and kept with the accounts, which a folder with its keys in files has in `client`.
    let request = json!({ "id": 3, "op": "updateSettings" }).to_string();
    // SAFETY: as above.
    unsafe { scribant_bridge_send(bridge, request.as_ptr(), request.len()) };
    let answer = wait_for(&lines, "the channel", |line| line["id"] == 3);
    assert_eq!(
        answer["ok"],
        json!({ "channel": "stable", "appcastChannels": [] })
    );
    let request = json!({ "id": 4, "op": "setUpdateChannel", "channel": "nightly" }).to_string();
    // SAFETY: as above.
    unsafe { scribant_bridge_send(bridge, request.as_ptr(), request.len()) };
    let answer = wait_for(&lines, "the channel chosen", |line| line["id"] == 4);
    assert_eq!(
        answer["ok"],
        json!({ "channel": "nightly", "appcastChannels": ["beta", "nightly"] })
    );
    assert!(folder.path().join("client/updates.json").is_file());

    // SAFETY: `bridge` came from `scribant_bridge_start` and is not used again; null is allowed.
    unsafe {
        scribant_bridge_stop(bridge);
        scribant_bridge_stop(std::ptr::null_mut());
    }
}

/// An app with its keys in the keychain keeps its accounts in its data folder itself, where
/// the Mac app has kept them since its first release (decision 0180): the channel chosen there
/// is the one found. Nothing here reaches the keychain, which holds a key only once the device
/// joins an org.
#[cfg(target_os = "macos")]
#[test]
fn an_apps_own_folder_holds_its_accounts_themselves() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(
        folder.path().join("updates.json"),
        r#"{ "channel": "beta" }"#,
    )
    .unwrap();
    let config = json!({
        "dataDir": folder.path(),
        "keys": { "kind": "apple", "service": "test.bridge.folder" },
    })
    .to_string();
    let lines = Box::new(Lines::default());
    let context = std::ptr::from_ref::<Lines>(&lines)
        .cast_mut()
        .cast::<c_void>();
    // SAFETY: as in `the_core_starts_answers_and_stops`.
    let bridge = unsafe { scribant_bridge_start(config.as_ptr(), config.len(), keep, context) };
    assert!(
        !bridge.is_null(),
        "it did not start: {:?}",
        lines.lock().unwrap()
    );
    let request = json!({ "id": 1, "op": "updateSettings" }).to_string();
    // SAFETY: `bridge` is live, and `request` is that many readable bytes.
    unsafe { scribant_bridge_send(bridge, request.as_ptr(), request.len()) };
    let answer = wait_for(&lines, "the channel", |line| line["id"] == 1);
    assert_eq!(
        answer["ok"],
        json!({ "channel": "beta", "appcastChannels": ["beta"] })
    );
    assert!(!folder.path().join("client").exists());
    // SAFETY: `bridge` came from `scribant_bridge_start` and is not used again.
    unsafe { scribant_bridge_stop(bridge) };
}

#[test]
fn a_start_that_fails_says_why() {
    let lines = Box::new(Lines::default());
    let context = std::ptr::from_ref::<Lines>(&lines)
        .cast_mut()
        .cast::<c_void>();
    for config in [
        "not JSON".to_owned(),
        json!({ "dataDir": "/nowhere" }).to_string(),
        json!({ "dataDir": "/dev/null/no-folder-here", "keys": { "kind": "files" } }).to_string(),
    ] {
        lines.lock().unwrap().clear();
        // SAFETY: `config` is that many readable bytes; `keep` and `context` as above.
        let bridge = unsafe { scribant_bridge_start(config.as_ptr(), config.len(), keep, context) };
        assert!(bridge.is_null(), "it started from {config}");
        let said = lines.lock().unwrap().clone();
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(said[0]["event"], "failed");
        assert_eq!(said[0]["error"]["kind"], "failed");
        let why = said[0]["error"]["message"].as_str();
        assert!(why.is_some_and(|why| !why.is_empty()), "{said:?}");
    }
}
