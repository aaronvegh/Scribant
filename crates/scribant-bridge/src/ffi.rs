//! The three C functions through which Swift reaches the core in the app's own process.
//!
//! This module is the one place in Scribant's own code where `unsafe` is allowed (decision
//! 0174, with Aaron's agreement). A C function takes pointers, and reading what a pointer
//! points at is `unsafe` whatever is done about it. Each use below says what it relies on, and
//! everything it leads to, [`Bridge`], is safe Rust. `include/scribant_bridge.h` declares these
//! functions for Swift, and says the same of each.
//!
//! A panic never leaves these functions: each catches it, and logs it.

#![allow(
    unsafe_code,
    reason = "the C boundary with Swift, the one place unsafe is allowed (decision 0174)"
)]

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, PoisonError, RwLock};

use serde_json::json;

use crate::{Bridge, BridgeError, Config, Out};

/// Called with each line the core sends, on any thread: `line` is `length` bytes of UTF-8,
/// and is the caller's only until the call returns. `context` is what was given to
/// [`scribant_bridge_start`].
pub type LineCallback = extern "C" fn(context: *mut c_void, line: *const u8, length: usize);

/// The app's context for its callback, which the core hands back and never reads.
struct Context(*mut c_void);

// SAFETY: the core never reads through the pointer; it only passes it back to the app's
// callback. `scribant_bridge_start` requires of the app that the callback may be called with it
// from any thread, which is what `Send` and `Sync` say.
unsafe impl Send for Context {}
// SAFETY: as above.
unsafe impl Sync for Context {}

/// The door the core's lines leave by. The app's callback and its context are the app's only
/// until [`scribant_bridge_stop`] has returned, and the core has threads of its own that may
/// still have a line to send as it stops: a request being answered, or an account that is
/// slow to close. So each line goes out through the door, and stopping shuts it: that waits
/// for a line on its way out, and nothing goes out after.
struct Door {
    open: RwLock<bool>,
}

impl Door {
    fn new() -> Self {
        Self {
            open: RwLock::new(true),
        }
    }

    /// Calls `send` if the door is open, and holds it open until `send` returns.
    fn pass(&self, send: impl FnOnce()) {
        let open = self.open.read().unwrap_or_else(PoisonError::into_inner);
        if *open {
            send();
        }
    }

    /// Shuts the door, once whatever is passing through it has passed.
    fn shut(&self) {
        *self.open.write().unwrap_or_else(PoisonError::into_inner) = false;
    }
}

/// What [`scribant_bridge_start`] hands the app: the bridge, and the door its lines leave by.
pub struct Started {
    bridge: Bridge,
    door: Arc<Door>,
}

/// The bytes at `pointer` as text, or none when they are not UTF-8.
///
/// # Safety
/// `pointer` must point at `length` bytes that stay readable and unchanged for `'a`, or be
/// anything at all when `length` is 0.
unsafe fn text<'a>(pointer: *const u8, length: usize) -> Option<&'a str> {
    if length == 0 || pointer.is_null() {
        return Some("");
    }
    // SAFETY: not null, and the caller promises `length` readable, unchanging bytes for `'a`.
    let bytes = unsafe { std::slice::from_raw_parts(pointer, length) };
    std::str::from_utf8(bytes).ok()
}

/// Starts the core.
///
/// `config` is `config_length` bytes of JSON, as [`Config`] reads it. Each line the core sends
/// goes to `callback` with `context`. Returns the bridge, to pass to the other two functions,
/// or null when it could not start; the reason is then sent to `callback` first, as
/// `{"event": "failed", "error": {"kind": "failed", "message": "…"}}`.
///
/// # Safety
/// `config` must point at `config_length` readable bytes. `callback` must be safe to call from
/// any thread, with `context`, until [`scribant_bridge_stop`] has returned; it is not called
/// after that. It must not call [`scribant_bridge_stop`] itself.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn scribant_bridge_start(
    config: *const u8,
    config_length: usize,
    callback: LineCallback,
    context: *mut c_void,
) -> *mut Started {
    let context = Context(context);
    let door = Arc::new(Door::new());
    let through = Arc::clone(&door);
    let out: Out = Arc::new(move |line: &str| {
        // Borrowed whole, so that the closure holds `Context`, which is `Send`, not the bare
        // pointer inside it.
        let context = &context;
        through.pass(|| callback(context.0, line.as_ptr(), line.len()));
    });
    // SAFETY: the caller promises `config_length` readable bytes at `config`, and they are
    // read only within this call.
    let config = unsafe { text(config, config_length) };
    let started = catch_unwind(AssertUnwindSafe(|| {
        let config = config.ok_or_else(|| BridgeError::Config("not UTF-8".to_owned()))?;
        let config: Config =
            serde_json::from_str(config).map_err(|error| BridgeError::Config(error.to_string()))?;
        Bridge::start(&config, Arc::clone(&out))
    }));
    let error = match started {
        Ok(Ok(bridge)) => return Box::into_raw(Box::new(Started { bridge, door })),
        Ok(Err(error)) => error.to_string(),
        Err(_) => "the core panicked while starting".to_owned(),
    };
    tracing::error!(%error, "the bridge could not start");
    out(&json!({ "event": "failed", "error": { "kind": "failed", "message": error } }).to_string());
    std::ptr::null_mut()
}

/// Sends the core one request, a line of JSON of `length` bytes. Its answer comes to the
/// callback. A null `bridge`, or a line that is not UTF-8, is ignored.
///
/// # Safety
/// `bridge` must be null or what [`scribant_bridge_start`] returned, not yet passed to
/// [`scribant_bridge_stop`]. `line` must point at `length` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn scribant_bridge_send(
    bridge: *const Started,
    line: *const u8,
    length: usize,
) {
    // SAFETY: the caller promises `bridge` is null or a live bridge from `scribant_bridge_start`,
    // which made it with `Box::into_raw`; `as_ref` turns null into `None`.
    let Some(Started { bridge, .. }) = (unsafe { bridge.as_ref() }) else {
        return;
    };
    // SAFETY: the caller promises `length` readable bytes at `line`, read only within this call:
    // `Bridge::send` parses the line before it returns, and keeps none of it.
    let Some(line) = (unsafe { text(line, length) }) else {
        return;
    };
    if catch_unwind(AssertUnwindSafe(|| bridge.send(line))).is_err() {
        tracing::error!("the core panicked while taking a request");
    }
}

/// Stops the core and frees the bridge. It waits a few seconds at most for each account to
/// close its store. Once it returns the callback is not called again, whatever of the core
/// is still winding down. A null `bridge` is ignored.
///
/// # Safety
/// `bridge` must be null or what [`scribant_bridge_start`] returned, and must not be used again,
/// by this or any other thread, once this is called. It must not be called from the callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn scribant_bridge_stop(bridge: *mut Started) {
    if bridge.is_null() {
        return;
    }
    // SAFETY: not null, and the caller promises it came from `scribant_bridge_start`, which made
    // it with `Box::into_raw`, and that nothing uses it after this: so the box is whole and ours.
    let Started { bridge, door } = *unsafe { Box::from_raw(bridge) };
    if catch_unwind(AssertUnwindSafe(|| bridge.stop())).is_err() {
        tracing::error!("the core panicked while stopping");
    }
    // Last, so that what the core says while it stops is still heard.
    door.shut();
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    #[test]
    fn nothing_passes_a_door_once_it_is_shut_and_shutting_waits_for_what_is_passing() {
        let door = Arc::new(Door::new());
        let passed = Arc::new(AtomicUsize::new(0));
        door.pass(|| {
            passed.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!(passed.load(Ordering::SeqCst), 1);

        // A line on its way out when the door is shut: shutting waits for it.
        let (entered, has_entered) = mpsc::channel();
        let slow = {
            let (door, passed) = (Arc::clone(&door), Arc::clone(&passed));
            std::thread::spawn(move || {
                door.pass(|| {
                    entered.send(()).unwrap();
                    std::thread::sleep(Duration::from_millis(150));
                    passed.fetch_add(1, Ordering::SeqCst);
                });
            })
        };
        has_entered.recv().unwrap();
        door.shut();
        assert_eq!(
            passed.load(Ordering::SeqCst),
            2,
            "shut before the line was out"
        );
        slow.join().unwrap();

        // And nothing after, from any thread.
        door.pass(|| {
            passed.fetch_add(1, Ordering::SeqCst);
        });
        let late = {
            let (door, passed) = (Arc::clone(&door), Arc::clone(&passed));
            std::thread::spawn(move || {
                door.pass(|| {
                    passed.fetch_add(1, Ordering::SeqCst);
                });
            })
        };
        late.join().unwrap();
        assert_eq!(passed.load(Ordering::SeqCst), 2);
    }
}
