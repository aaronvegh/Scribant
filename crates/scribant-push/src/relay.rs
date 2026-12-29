//! The relay (spec 5.10, decision 0143): it takes a server's signed push and sends the wake-up
//! through Apple, and keeps no content, because it is given none.
//!
//! - A server registers its key once. The relay keeps each key as an empty file named by it,
//!   in its data folder, and refuses a push signed by any other.
//! - Every request's signature is checked, and a push's is taken once while its time is
//!   accepted.
//! - What one server may send is limited, and what one device may be sent, and how many keys
//!   one address may register.
//! - When Apple says a device's token is gone, the relay says so, and the server forgets it.
//!
//! The relay speaks plain HTTP, behind the instance's own TLS (decision 0143).

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Context as _;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde::Deserialize;

use crate::apns::{Apns, ApnsConfig, Delivery};
use crate::wire::{
    self, DATE_HEADER, Headers, INSTANCE_HEADER, InstanceId, MAX_BODY, MAX_SKEW_SECS, PUSH_PATH,
    Push, REGISTER_PATH, Refused, Register, SIGNATURE_HEADER,
};

/// The relay's settings, from its TOML file.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Where to listen, for plain HTTP from the instance's front.
    pub listen: SocketAddr,
    /// Where registered keys are kept.
    pub data_dir: PathBuf,
    /// Whether the address a request came from is the last one in `X-Forwarded-For`, which
    /// the front in front of the relay adds. Otherwise it is the connection's.
    #[serde(default)]
    pub forwarded_for: bool,
    /// Apple's push service.
    pub apns: ApnsConfig,
    /// The limits.
    #[serde(default)]
    pub limits: Limits,
}

/// How much is allowed, each as a burst and a steady rate.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Limits {
    /// Pushes one server may send at once.
    pub server_burst: u32,
    /// Pushes one server may send each minute, after its burst.
    pub server_per_minute: u32,
    /// Pushes one device may be sent at once.
    pub device_burst: u32,
    /// Pushes one device may be sent each minute, after its burst.
    pub device_per_minute: u32,
    /// Keys one address may register at once.
    pub registrations_burst: u32,
    /// Keys one address may register each hour, after its burst.
    pub registrations_per_hour: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            server_burst: 600,
            server_per_minute: 300,
            device_burst: 20,
            device_per_minute: 10,
            registrations_burst: 5,
            registrations_per_hour: 5,
        }
    }
}

/// A bucket that fills at a steady rate up to its burst, and is emptied one at a time.
#[derive(Debug, Clone, Copy)]
struct Bucket {
    level: f64,
    at: Instant,
}

/// Buckets by key.
struct Buckets<K> {
    burst: f64,
    per_second: f64,
    held: HashMap<K, Bucket>,
}

impl<K: std::hash::Hash + Eq + Clone> Buckets<K> {
    fn new(burst: u32, per: u32, over: Duration) -> Self {
        Self {
            burst: f64::from(burst.max(1)),
            per_second: f64::from(per) / over.as_secs_f64(),
            held: HashMap::new(),
        }
    }

    /// Takes one for `key`, or gives the seconds until there is one.
    fn take(&mut self, key: &K, now: Instant) -> Result<(), u64> {
        // Buckets full again are forgotten, so the map holds only who sent lately.
        if self.held.len() > 100_000 {
            let (burst, rate) = (self.burst, self.per_second);
            self.held
                .retain(|_, b| b.level + now.duration_since(b.at).as_secs_f64() * rate < burst);
        }
        let bucket = self.held.entry(key.clone()).or_insert(Bucket {
            level: self.burst,
            at: now,
        });
        bucket.level = (bucket.level
            + now.duration_since(bucket.at).as_secs_f64() * self.per_second)
            .min(self.burst);
        bucket.at = now;
        if bucket.level >= 1.0 {
            bucket.level -= 1.0;
            Ok(())
        } else if self.per_second > 0.0 {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a small positive number of seconds"
            )]
            let wait = ((1.0 - bucket.level) / self.per_second).ceil() as u64;
            Err(wait.max(1))
        } else {
            Err(3600)
        }
    }
}

/// The relay's state.
struct Relay {
    data_dir: PathBuf,
    forwarded_for: bool,
    apns: Apns,
    registered: Mutex<HashSet<InstanceId>>,
    seen: Mutex<HashMap<[u8; 64], u64>>,
    servers: Mutex<Buckets<InstanceId>>,
    devices: Mutex<Buckets<String>>,
    registrations: Mutex<Buckets<IpAddr>>,
}

/// Starts the relay with `config`, and serves until the process is told to stop.
///
/// # Errors
/// If Apple's key or the data folder cannot be read, or the address cannot be listened on.
pub async fn serve(config: Config) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind(config.listen)
        .await
        .with_context(|| format!("listening on {}", config.listen))?;
    tracing::info!(address = %config.listen, "the push relay is listening");
    serve_on(listener, config, shutdown()).await
}

/// Serves on `listener` until `stop` finishes.
///
/// # Errors
/// If Apple's key or the data folder cannot be read.
pub async fn serve_on(
    listener: tokio::net::TcpListener,
    config: Config,
    stop: impl std::future::Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    let router = router(config)?;
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(stop)
    .await?;
    Ok(())
}

/// The relay's routes over its state.
fn router(config: Config) -> anyhow::Result<Router> {
    let instances = instances_dir(&config.data_dir);
    std::fs::create_dir_all(&instances)
        .with_context(|| format!("making {}", instances.display()))?;
    let registered = read_registered(&instances)?;
    tracing::info!(servers = registered.len(), "registered servers read");
    let limits = config.limits;
    let relay = Arc::new(Relay {
        data_dir: config.data_dir,
        forwarded_for: config.forwarded_for,
        apns: Apns::new(config.apns)?,
        registered: Mutex::new(registered),
        seen: Mutex::new(HashMap::new()),
        servers: Mutex::new(Buckets::new(
            limits.server_burst,
            limits.server_per_minute,
            Duration::from_secs(60),
        )),
        devices: Mutex::new(Buckets::new(
            limits.device_burst,
            limits.device_per_minute,
            Duration::from_secs(60),
        )),
        registrations: Mutex::new(Buckets::new(
            limits.registrations_burst,
            limits.registrations_per_hour,
            Duration::from_secs(3600),
        )),
    });
    Ok(Router::new()
        .route(REGISTER_PATH, post(register))
        .route(PUSH_PATH, post(push))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(relay))
}

fn instances_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("instances")
}

/// The keys registered, from their files' names.
fn read_registered(dir: &Path) -> anyhow::Result<HashSet<InstanceId>> {
    let mut found = HashSet::new();
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let name = entry?.file_name();
        if let Some(id) = name.to_str().and_then(|n| InstanceId::decode(n).ok()) {
            found.insert(id);
        }
    }
    Ok(found)
}

async fn register(
    State(relay): State<Arc<Relay>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let signed = match relay.verify(REGISTER_PATH, &headers, &body, false) {
        Ok(signed) => signed,
        Err(refused) => return refuse(&refused),
    };
    if wire::read_body::<Register>(&body).is_err() {
        return refuse(&Refused::Body);
    }
    if relay.is_registered(&signed.instance) {
        return StatusCode::OK.into_response();
    }
    let from = relay.address(peer, &headers);
    if let Err(wait) = lock(&relay.registrations).take(&from, Instant::now()) {
        tracing::warn!(%from, "too many registrations from one address");
        return limited(wait);
    }
    let file = instances_dir(&relay.data_dir).join(signed.instance.encode());
    if let Err(error) = tokio::fs::write(&file, b"").await {
        tracing::error!(%error, "a server's key could not be kept");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    lock(&relay.registered).insert(signed.instance);
    tracing::info!(server = %signed.instance.encode(), %from, "a server registered");
    StatusCode::OK.into_response()
}

async fn push(State(relay): State<Arc<Relay>>, headers: HeaderMap, body: Bytes) -> Response {
    let signed = match relay.verify(PUSH_PATH, &headers, &body, true) {
        Ok(signed) => signed,
        Err(refused) => return refuse(&refused),
    };
    if !relay.is_registered(&signed.instance) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let push: Push = match wire::read_body(&body) {
        Ok(push) => push,
        Err(refused) => return refuse(&refused),
    };
    let now = Instant::now();
    if let Err(wait) = lock(&relay.servers).take(&signed.instance, now) {
        tracing::warn!(server = %signed.instance.encode(), "a server sent too many pushes");
        return limited(wait);
    }
    if let Err(wait) = lock(&relay.devices).take(&push.token.as_str().to_owned(), now) {
        return limited(wait);
    }
    match relay
        .apns
        .send(
            push.environment,
            &push.token,
            push.account,
            push.notification,
        )
        .await
    {
        Delivery::Sent => StatusCode::OK.into_response(),
        Delivery::Gone => StatusCode::GONE.into_response(),
        Delivery::Limited => limited(60),
        Delivery::Failed(reason) => {
            tracing::warn!(%reason, "Apple did not take a push");
            StatusCode::BAD_GATEWAY.into_response()
        }
    }
}

impl Relay {
    /// Checks a request's signature, and if `once`, takes it only once. A registration is
    /// harmless to take again, and a server retrying within a second sends the same one.
    fn verify(
        &self,
        path: &str,
        headers: &HeaderMap,
        body: &[u8],
        once: bool,
    ) -> Result<wire::Signed, Refused> {
        let text = |name| headers.get(name).and_then(|v| v.to_str().ok());
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let signed = wire::verify(
            path,
            Headers {
                instance: text(INSTANCE_HEADER),
                date: text(DATE_HEADER),
                signature: text(SIGNATURE_HEADER),
            },
            body,
            now,
        )?;
        if !once {
            return Ok(signed);
        }
        let mut seen = lock(&self.seen);
        seen.retain(|_, date| date.abs_diff(now) <= MAX_SKEW_SECS);
        if seen.insert(signed.signature, signed.date).is_some() {
            return Err(Refused::Stale);
        }
        Ok(signed)
    }

    fn is_registered(&self, id: &InstanceId) -> bool {
        lock(&self.registered).contains(id)
    }

    /// Where a request came from: the front's last forwarded address, or the connection's.
    fn address(&self, peer: SocketAddr, headers: &HeaderMap) -> IpAddr {
        if self.forwarded_for
            && let Some(last) = headers
                .get_all("x-forwarded-for")
                .iter()
                .filter_map(|v| v.to_str().ok())
                .flat_map(|v| v.split(','))
                .next_back()
            && let Ok(address) = last.trim().parse()
        {
            return address;
        }
        peer.ip()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn refuse(refused: &Refused) -> Response {
    let status = match refused {
        Refused::Header(_) | Refused::Body => StatusCode::BAD_REQUEST,
        Refused::Stale | Refused::Signature => StatusCode::UNAUTHORIZED,
    };
    (status, refused.to_string()).into_response()
}

fn limited(retry_after: u64) -> Response {
    (
        StatusCode::TOO_MANY_REQUESTS,
        [(axum::http::header::RETRY_AFTER, retry_after.to_string())],
    )
        .into_response()
}

/// Finishes when the process is told to stop.
async fn shutdown() {
    let interrupt = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        let Ok(mut terminate) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        else {
            let _ = interrupt.await;
            return;
        };
        tokio::select! {
            _ = interrupt => {}
            _ = terminate.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = interrupt.await;
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn the_instances_settings_read_as_the_relays() {
        let text = include_str!("../../../deploy/push/relay.toml");
        let config: Config = toml::from_str(text).unwrap();
        assert!(config.forwarded_for);
        assert_eq!(config.apns.topic, "com.innoveghtive.Coldline");
        assert_eq!(config.apns.production_url, crate::apns::PRODUCTION_URL);
    }

    #[test]
    fn a_bucket_gives_its_burst_then_its_rate() {
        let mut buckets = Buckets::new(2, 60, Duration::from_secs(60));
        let start = Instant::now();
        assert!(buckets.take(&1, start).is_ok());
        assert!(buckets.take(&1, start).is_ok());
        assert_eq!(buckets.take(&1, start), Err(1));
        assert!(buckets.take(&2, start).is_ok());
        assert!(buckets.take(&1, start + Duration::from_secs(1)).is_ok());
        assert!(buckets.take(&1, start + Duration::from_secs(1)).is_err());
    }
}
