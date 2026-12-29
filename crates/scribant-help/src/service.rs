//! The service (decision 0194): two requests at one address, behind the site's web server.
//!
//! - `GET` gives the page a token when it is opened.
//! - `POST` takes the form, a question and perhaps a file, with that token in its address
//!   (`?token=`). It answers when the support address's server has taken the mail, so that
//!   "sent" is true when the asker reads it.
//!
//! What turns a post away, in order: it is not from a page of the site; it is not a form's
//! post; its token is not ours, is too young for a person to have written anything, too
//! old, or used, which is known before its body is read; too many posts are being read;
//! the field no person sees is filled in; it is not a question within the limits; its
//! address has sent its share; everyone together has sent the support address its share.
//! Each answer is a word the page has a sentence for.
//!
//! The service speaks plain HTTP and keeps nothing. It logs what was refused and why, and
//! never who asked or what.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::{
    ACCESS_CONTROL_ALLOW_ORIGIN, CACHE_CONTROL, CONTENT_TYPE, ORIGIN, RETRY_AFTER, VARY,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde::Deserialize;
use tokio::sync::Semaphore;

use crate::mail::{MailConfig, Mailer, SetupError};
use crate::question::{self, Form, MAX_BODY};
use crate::token::Tokens;

/// The service's settings, from its TOML file.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Where to listen, for plain HTTP from the site's web server.
    pub listen: SocketAddr,
    /// The site, as a browser names it: `https://site.example`. Only its pages may post.
    pub origin: String,
    /// The address the form posts to, on the site.
    #[serde(default = "path")]
    pub path: String,
    /// Whether the address a request came from is the last one in `X-Forwarded-For`, which
    /// the web server in front adds. Otherwise it is the connection's.
    #[serde(default)]
    pub forwarded_for: bool,
    /// Where the mail goes and who it is from.
    pub mail: MailConfig,
    /// The limits.
    #[serde(default)]
    pub limits: Limits,
}

fn path() -> String {
    "/help/ask".to_owned()
}

/// How much is allowed.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Limits {
    /// The least time between a page's opening and its post, in seconds: less than a
    /// person takes to write a question.
    pub seconds_before_sending: u64,
    /// Questions one address may send at once.
    pub address_burst: u32,
    /// Questions one address may send each hour, after its burst.
    pub address_per_hour: u32,
    /// Questions everyone together may send at once.
    pub all_burst: u32,
    /// Questions everyone together may send each hour, after that burst.
    pub all_per_hour: u32,
    /// Tokens one address may be given at once.
    pub tokens_burst: u32,
    /// Tokens one address may be given each hour, after its burst.
    pub tokens_per_hour: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            seconds_before_sending: 4,
            address_burst: 3,
            address_per_hour: 3,
            all_burst: 30,
            all_per_hour: 30,
            tokens_burst: 20,
            tokens_per_hour: 60,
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
    fn hourly(burst: u32, per_hour: u32) -> Self {
        Self {
            burst: f64::from(burst.max(1)),
            per_second: f64::from(per_hour) / 3600.0,
            held: HashMap::new(),
        }
    }

    /// Takes one for `key`, or gives the seconds until there is one.
    fn take(&mut self, key: &K, now: Instant) -> Result<(), u64> {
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
    fn give_back(&mut self, key: &K) {
        if let Some(bucket) = self.held.get_mut(key) {
            bucket.level = (bucket.level + 1.0).min(self.burst);
        }
    }
}

/// The service's state.
struct Help {
    origin: String,
    forwarded_for: bool,
    mailer: Mailer,
    tokens: Tokens,
    asking: Mutex<Buckets<IpAddr>>,
    everyone: Mutex<Buckets<()>>,
    opening: Mutex<Buckets<IpAddr>>,
    /// A permit for each post that may be read at once.
    reading: Semaphore,
}

/// The most posts read at once.
const MAX_AT_ONCE: usize = 4;

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Help {
    /// The address a request came from: the connection's, or what the web server in front
    /// says it took it from.
    fn address(&self, peer: SocketAddr, headers: &HeaderMap) -> IpAddr {
        if !self.forwarded_for {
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

    /// An answer, as the page reads it. The site may be served from somewhere else than
    /// this service, so its pages are told they may read the answer.
    fn answer(&self, status: StatusCode, body: String) -> Response {
        let mut response = (status, body).into_response();
        let headers = response.headers_mut();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        headers.insert(VARY, HeaderValue::from_static("Origin"));
        if let Ok(origin) = HeaderValue::from_str(&self.origin) {
            headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        }
        response
    }

    fn sent(&self) -> Response {
        self.answer(StatusCode::OK, r#"{"sent":true}"#.to_owned())
    }

    /// Not sent, and why: a word the page has a sentence for, and the field at fault.
    fn refused(&self, status: StatusCode, reason: &str, field: Option<&str>) -> Response {
        let field = field.map_or_else(String::new, |f| format!(r#","field":"{f}""#));
        self.answer(
            status,
            format!(r#"{{"sent":false,"reason":"{reason}"{field}}}"#),
        )
    }

    fn too_often(&self, wait: u64) -> Response {
        let mut response = self.refused(StatusCode::TOO_MANY_REQUESTS, "too_often", None);
        response
            .headers_mut()
            .insert(RETRY_AFTER, HeaderValue::from(wait));
        response
    }
}

/// Why the service could not start.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// The settings name something that cannot be used.
    #[error(transparent)]
    Setup(#[from] SetupError),
    /// The settings' `origin` or `path` is not one.
    #[error("{0}")]
    Settings(String),
    /// The system gave no random numbers for the tokens' key.
    #[error(transparent)]
    Random(#[from] crate::token::NoRandom),
    /// The address could not be listened on, or serving failed.
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

/// The service's routes, for `config`.
///
/// # Errors
/// If the settings cannot be used; see [`StartError`].
pub fn router(config: &Config) -> Result<Router, StartError> {
    let origin = config.origin.trim_end_matches('/');
    if !(origin.starts_with("https://") || origin.starts_with("http://"))
        || origin.matches('/').count() != 2
    {
        return Err(StartError::Settings(format!(
            "origin must be the site as a browser names it, such as https://site.example, not {:?}",
            config.origin
        )));
    }
    if !config.path.starts_with('/') {
        return Err(StartError::Settings(format!(
            "path must begin with /, not {:?}",
            config.path
        )));
    }
    let mailer = Mailer::new(&config.mail)?;
    if !mailer.signs() {
        tracing::warn!(
            "no [mail.dkim] key is set: the mail is not signed, and may be held as spam"
        );
    }
    let limits = config.limits;
    let help = Arc::new(Help {
        origin: origin.to_owned(),
        forwarded_for: config.forwarded_for,
        mailer,
        tokens: Tokens::new(limits.seconds_before_sending)?,
        asking: Mutex::new(Buckets::hourly(
            limits.address_burst,
            limits.address_per_hour,
        )),
        everyone: Mutex::new(Buckets::hourly(limits.all_burst, limits.all_per_hour)),
        opening: Mutex::new(Buckets::hourly(limits.tokens_burst, limits.tokens_per_hour)),
        reading: Semaphore::new(MAX_AT_ONCE),
    });
    Ok(Router::new()
        .route(&config.path, get(open).post(ask))
        .with_state(help))
}

/// Starts the service with `config`, and serves until the process is told to stop.
///
/// # Errors
/// If the settings cannot be used, or the address cannot be listened on.
pub async fn serve(config: Config) -> Result<(), StartError> {
    let router = router(&config)?;
    let listener = tokio::net::TcpListener::bind(config.listen).await?;
    tracing::info!(address = %config.listen, path = %config.path, "the help form is listening");
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown())
    .await?;
    Ok(())
}

/// The page was opened: a token for its post.
async fn open(
    State(help): State<Arc<Help>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    let from = help.address(peer, &headers);
    if let Err(wait) = lock(&help.opening).take(&from, Instant::now()) {
        return help.too_often(wait);
    }
    match help.tokens.give(now()) {
        Ok(token) => help.answer(StatusCode::OK, format!(r#"{{"token":"{token}"}}"#)),
        Err(error) => {
            tracing::error!(%error, "no token could be given");
            help.refused(StatusCode::SERVICE_UNAVAILABLE, "later", None)
        }
    }
}

/// The form was posted.
async fn ask(
    State(help): State<Arc<Help>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
) -> Response {
    let headers = request.headers();
    // A browser says which site's page posts. Another site's page, or a program that does
    // not say, is not the form.
    let origin = headers.get(ORIGIN).and_then(|v| v.to_str().ok());
    if origin != Some(help.origin.as_str()) {
        tracing::info!(reason = "origin", "a post was refused");
        return help.refused(StatusCode::FORBIDDEN, "origin", None);
    }
    let boundary = headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(question::boundary)
        .map(str::to_owned);
    let Some(boundary) = boundary else {
        tracing::info!(reason = "content type", "a post was refused");
        return help.refused(StatusCode::UNSUPPORTED_MEDIA_TYPE, "unreadable", None);
    };
    // The token is in the address, so that it is checked before anything large is read.
    let token = request
        .uri()
        .query()
        .and_then(|query| {
            query
                .split('&')
                .find_map(|pair| pair.strip_prefix("token="))
        })
        .unwrap_or_default()
        .to_owned();
    if let Err(refused) = help.tokens.check(&token, now()) {
        tracing::info!(reason = refused.code(), "a post was refused");
        return help.refused(StatusCode::BAD_REQUEST, refused.code(), None);
    }
    let from = help.address(peer, headers);
    // Each post may hold a file at its limit in memory, so only a few are read at once.
    let Ok(_reading) = help.reading.try_acquire() else {
        tracing::warn!(reason = "busy", "a post was refused");
        return help.refused(StatusCode::SERVICE_UNAVAILABLE, "later", None);
    };
    let Ok(body) = axum::body::to_bytes(request.into_body(), MAX_BODY).await else {
        tracing::info!(reason = "size", "a post was refused");
        let refused = question::Refused::FileSize;
        return help.refused(
            StatusCode::PAYLOAD_TOO_LARGE,
            refused.code(),
            refused.field(),
        );
    };
    let question = match question::read(&boundary, &body) {
        Ok(Form::Asked(question)) => question,
        Ok(Form::Trap) => {
            // A program filled in the field no person sees. It is told what it wants to hear.
            tracing::info!(reason = "trap", "a post was dropped");
            return help.sent();
        }
        Err(refused) => {
            tracing::info!(reason = refused.code(), "a post was refused");
            return help.refused(StatusCode::BAD_REQUEST, refused.code(), refused.field());
        }
    };
    drop(body);
    if let Err(refused) = help.tokens.take(&token, now()) {
        tracing::info!(reason = refused.code(), "a post was refused");
        return help.refused(StatusCode::BAD_REQUEST, refused.code(), None);
    }
    let at = Instant::now();
    if let Err(wait) = lock(&help.asking).take(&from, at) {
        tracing::warn!(reason = "one address", "too many questions");
        return help.too_often(wait);
    }
    if let Err(wait) = lock(&help.everyone).take(&(), at) {
        lock(&help.asking).give_back(&from);
        tracing::warn!(reason = "everyone", "too many questions");
        return help.too_often(wait);
    }
    #[allow(clippy::cast_possible_wrap, reason = "seconds since 1970 fit")]
    let sent = help.mailer.send(&question, now() as i64).await;
    match sent {
        Ok(()) => {
            tracing::info!(file = question.file.is_some(), "a question was sent");
            help.sent()
        }
        Err(error) => {
            // Nothing is kept to send later, so nothing counts against the asker either.
            lock(&help.asking).give_back(&from);
            lock(&help.everyone).give_back(&());
            tracing::error!(%error, "a question was not sent");
            help.refused(StatusCode::SERVICE_UNAVAILABLE, "later", None)
        }
    }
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

    use std::time::Duration;

    use super::*;

    #[test]
    fn a_bucket_gives_its_burst_then_its_rate_and_takes_one_back() {
        let mut buckets = Buckets::hourly(2, 3600);
        let start = Instant::now();
        assert!(buckets.take(&1, start).is_ok());
        assert!(buckets.take(&1, start).is_ok());
        assert_eq!(buckets.take(&1, start), Err(1));
        assert!(buckets.take(&2, start).is_ok());
        assert!(buckets.take(&1, start + Duration::from_secs(1)).is_ok());
        assert!(buckets.take(&1, start + Duration::from_secs(1)).is_err());
        buckets.give_back(&1);
        assert!(buckets.take(&1, start + Duration::from_secs(1)).is_ok());
    }

    #[test]
    fn our_own_settings_read_as_the_services() {
        let text = include_str!("../../../deploy/help/help.toml");
        let config: Config = toml::from_str(text).unwrap();
        assert!(config.forwarded_for);
        assert_eq!(config.path, "/help/ask");
        assert!(config.mail.dkim.is_some());
    }
}
