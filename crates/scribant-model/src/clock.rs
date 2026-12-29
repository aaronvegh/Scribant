//! The server's clock (spec 7.3; decision 0071). Every time the server uses comes from one
//! clock: the times the store writes and compares, the job queue, sessions, and apps through
//! the SDK's `context.now`. The running server's clock is the system clock. Only
//! `scribant fixtures` moves a clock of its own, in its own process, and tests.

use std::fmt::Debug;
use std::sync::Mutex;

use time::{Duration, OffsetDateTime};

/// A source of the current time, in UTC, to the microsecond PostgreSQL keeps.
pub trait Clock: Send + Sync + Debug {
    /// The time now.
    fn now(&self) -> OffsetDateTime;
}

/// The system clock: the running server's.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> OffsetDateTime {
        to_micros(OffsetDateTime::now_utc())
    }
}

/// A clock that stands still until it is moved, and is never moved back.
#[derive(Debug)]
pub struct SetClock {
    at: Mutex<OffsetDateTime>,
}

impl SetClock {
    /// A clock showing `at`.
    #[must_use]
    pub fn new(at: OffsetDateTime) -> Self {
        Self {
            at: Mutex::new(to_micros(at)),
        }
    }

    /// Moves the clock on to `at`. A time before the clock's own leaves it where it is: the
    /// server's times never go back.
    pub fn set(&self, at: OffsetDateTime) {
        let at = to_micros(at);
        let mut now = self
            .at
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if at > *now {
            *now = at;
        }
    }

    /// Moves the clock on by `by`, which must not be negative.
    pub fn advance(&self, by: Duration) {
        let mut now = self
            .at
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if by.is_positive() {
            *now = to_micros(*now + by);
        }
    }
}

impl Clock for SetClock {
    fn now(&self) -> OffsetDateTime {
        *self
            .at
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// `at`, cut to the microsecond, so that a time read back from PostgreSQL equals the one
/// written.
fn to_micros(at: OffsetDateTime) -> OffsetDateTime {
    let micros = at.microsecond();
    at.replace_microsecond(micros).unwrap_or(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_clock_moves_only_forward() {
        let start = OffsetDateTime::UNIX_EPOCH + Duration::days(20_000);
        let clock = SetClock::new(start);
        clock.advance(Duration::hours(1));
        assert_eq!(clock.now(), start + Duration::hours(1));
        clock.set(start);
        assert_eq!(clock.now(), start + Duration::hours(1));
        clock.advance(Duration::hours(-2));
        assert_eq!(clock.now(), start + Duration::hours(1));
    }

    #[test]
    fn times_are_in_microseconds() {
        let at = OffsetDateTime::UNIX_EPOCH + Duration::nanoseconds(1_234_567_891);
        assert_eq!(SetClock::new(at).now().nanosecond(), 234_567_000);
        assert_eq!(SystemClock.now().nanosecond() % 1_000, 0);
    }
}
