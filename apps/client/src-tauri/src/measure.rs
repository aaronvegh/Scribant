//! Timings for the performance budgets of spec 9.4 (decision 0089). They are taken only when
//! the app is started with `SCRIBANT_MEASURE=1`, as `scripts/measure-mac.sh` starts it, and are
//! written to the log as `measured` events on the `coldline::measure` target. Nothing is kept or
//! sent anywhere else.
//!
//! - **Cold start:** from the start of `main` to the first view the person can use, painted
//!   from the cache. The page says when, once.
//! - **The rest** are timed by the page, which knows when what it shows has been painted:
//!   switching conversation or mailbox, a sent message showing, a search's results arriving,
//!   and the frame rate while a list scrolls.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// What the page may report.
const KINDS: [&str; 5] = [
    "switch-conversation",
    "switch-mailbox",
    "send",
    "search",
    "scroll",
];
/// The longest detail kept, such as a scroll's frame counts.
const MAX_DETAIL: usize = 80;
/// The longest time believed: anything longer is a mistake in the page, not a measure.
const MAX_MILLIS: f64 = 600_000.0;

static STARTED: OnceLock<Instant> = OnceLock::new();
static USABLE: AtomicBool = AtomicBool::new(false);

/// Notes when the process started. Called first thing in `main`.
pub(crate) fn started() {
    STARTED.get_or_init(Instant::now);
}

/// Whether timings are being taken.
pub(crate) fn on() -> bool {
    std::env::var_os("SCRIBANT_MEASURE").is_some_and(|v| v == "1")
}

/// Logs a timing the page took.
///
/// # Errors
/// If the kind is not one the page may report, the time is not believable, or the detail is
/// too long or has control characters.
pub(crate) fn record(kind: &str, millis: f64, detail: &str) -> Result<(), String> {
    if !on() {
        return Ok(());
    }
    check(kind, millis, detail)?;
    tracing::info!(target: "coldline::measure", kind, millis, detail, "measured");
    Ok(())
}

/// Whether a timing from the page is one to log.
fn check(kind: &str, millis: f64, detail: &str) -> Result<(), String> {
    if !KINDS.contains(&kind) {
        return Err(format!("{kind:?} is not something measured"));
    }
    if !(0.0..=MAX_MILLIS).contains(&millis) {
        return Err(format!("{millis} ms is not a believable time"));
    }
    if detail.len() > MAX_DETAIL || detail.chars().any(char::is_control) {
        return Err("the detail is too long, or has control characters".into());
    }
    Ok(())
}

/// Logs the cold start, the first time the page says a view is usable.
pub(crate) fn usable() {
    if !on() || USABLE.swap(true, Ordering::Relaxed) {
        return;
    }
    if let Some(started) = STARTED.get() {
        let millis = started.elapsed().as_secs_f64() * 1000.0;
        tracing::info!(target: "coldline::measure", kind = "cold-start", millis, detail = "", "measured");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_kinds_and_believable_times_are_logged() {
        assert!(check("send", 12.5, "").is_ok());
        assert!(check("scroll", 1000.0, "fps=60 frames=60 slow=0").is_ok());
        assert!(check("reboot", 1.0, "").is_err());
        assert!(check("send", -1.0, "").is_err());
        assert!(check("send", f64::NAN, "").is_err());
        assert!(check("send", 1.0, "a\nb").is_err());
        assert!(check("send", 1.0, &"x".repeat(MAX_DETAIL + 1)).is_err());
    }
}
