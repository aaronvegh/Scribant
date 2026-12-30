//! How often one address, or everyone together, may ask something of a service behind the
//! site's web server: the help form's, and the demo servers' desk (decision 0198).

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::time::Instant;

use axum::http::HeaderMap;

/// The address a request came from: the connection's, or with `forwarded_for`, the last in
/// `X-Forwarded-For`, which the web server in front adds.
#[must_use]
pub fn address(forwarded_for: bool, peer: SocketAddr, headers: &HeaderMap) -> IpAddr {
    if !forwarded_for {
        return peer.ip();
    }
    headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .filter_map(|a| a.trim().parse().ok())
        .next_back()
        .unwrap_or_else(|| peer.ip())
}

/// A bucket that fills at a steady rate up to its burst, and is emptied one at a time.
#[derive(Debug, Clone, Copy)]
struct Bucket {
    level: f64,
    at: Instant,
}

/// Buckets by key: how often each may ask.
#[derive(Debug)]
pub struct Buckets<K> {
    burst: f64,
    per_second: f64,
    held: HashMap<K, Bucket>,
}

impl<K: std::hash::Hash + Eq + Clone> Buckets<K> {
    /// Buckets that hold `burst`, and fill at `per_hour`.
    #[must_use]
    pub fn hourly(burst: u32, per_hour: u32) -> Self {
        Self {
            burst: f64::from(burst.max(1)),
            per_second: f64::from(per_hour) / 3600.0,
            held: HashMap::new(),
        }
    }

    /// Takes one for `key`, or gives the seconds until there is one.
    ///
    /// # Errors
    /// The seconds to wait, when the bucket is empty.
    pub fn take(&mut self, key: &K, now: Instant) -> Result<(), u64> {
        // Buckets full again are forgotten, so the map holds only who sent lately.
        let (burst, rate) = (self.burst, self.per_second);
        if self.held.len() > 10_000 {
            self.held
                .retain(|_, b| b.level + now.duration_since(b.at).as_secs_f64() * rate < burst);
        }
        let bucket = self.held.entry(key.clone()).or_insert(Bucket {
            level: burst,
            at: now,
        });
        bucket.level =
            (bucket.level + now.duration_since(bucket.at).as_secs_f64() * rate).min(burst);
        bucket.at = now;
        if bucket.level >= 1.0 {
            bucket.level -= 1.0;
            Ok(())
        } else if rate > 0.0 {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a small positive number of seconds"
            )]
            let wait = ((1.0 - bucket.level) / rate).ceil() as u64;
            Err(wait.max(1))
        } else {
            Err(3600)
        }
    }

    /// Gives back the one taken for `key`, when nothing came of it.
    pub fn give_back(&mut self, key: &K) {
        if let Some(bucket) = self.held.get_mut(key) {
            bucket.level = (bucket.level + 1.0).min(self.burst);
        }
    }
}
