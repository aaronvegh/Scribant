//! What the Try page asks the desk, behind the site's web server: three requests at one
//! address.
//!
//! - `GET` says whether there is a demo to start, or when there will be. With a visitor's
//!   token (`Authorization: Bearer`), it gives their demo again.
//! - `POST` starts one, and gives its token. With the review key (`Scribant-Review`), it may
//!   have one that is kept.
//! - `DELETE`, with the token, ends it.
//!
//! No request has a body. A demo is started or ended only from a page of the site, and each
//! address may start only so many. The desk logs that a demo began or ended, and never whose
//! it was.

use std::fmt::Write as _;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use axum::Router;
use axum::extract::{ConnectInfo, State};
use axum::http::header::{AUTHORIZATION, CACHE_CONTROL, CONTENT_TYPE, ORIGIN, RETRY_AFTER};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse as _, Response};
use axum::routing::get;
use ring::digest::{SHA256, digest};
use scribant_help::limits::{self, Buckets};
use scribant_model::{EnrolmentCode, EnrolmentLink};
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::places::{Demo, Desk, Unavailable};

struct Web {
    desk: Arc<Desk>,
    /// The review key's SHA-256: comparing these says nothing of the key.
    review: Option<Vec<u8>>,
    starting: Mutex<Buckets<IpAddr>>,
}

/// The desk's routes.
///
/// # Errors
/// If the review key cannot be read.
pub fn router(desk: Arc<Desk>) -> anyhow::Result<Router> {
    let settings = desk.settings();
    let limits = settings.limits;
    let path = settings.path.clone();
    let review = settings
        .review_key()?
        .map(|key| digest(&SHA256, key.as_bytes()).as_ref().to_vec());
    let web = Arc::new(Web {
        review,
        starting: Mutex::new(Buckets::hourly(limits.burst, limits.per_hour)),
        desk,
    });
    Ok(Router::new()
        .route(&path, get(look).post(start).delete(end))
        .with_state(web))
}

fn answer(status: StatusCode, body: &Value) -> Response {
    let mut response = (status, body.to_string()).into_response();
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn refused(status: StatusCode, reason: &str) -> Response {
    answer(status, &json!({ "reason": reason }))
}

fn rfc3339(at: OffsetDateTime) -> String {
    at.format(&Rfc3339).unwrap_or_default()
}

/// The link's QR code as the page draws it: how many squares to a side, and an SVG path of
/// the dark ones.
fn qr(link: &str) -> Option<Value> {
    let code = qrcodegen::QrCode::encode_text(link, qrcodegen::QrCodeEcc::Medium).ok()?;
    let size = code.size();
    let mut path = String::new();
    for y in 0..size {
        for x in (0..size).filter(|x| code.get_module(*x, y)) {
            let _ = write!(path, "M{x} {y}h1v1h-1z");
        }
    }
    Some(json!({ "size": size, "path": path }))
}

/// A demo, as the page shows it.
fn shown(demo: &Demo) -> Option<Value> {
    let mut fingerprint = [0u8; 32];
    for (byte, pair) in fingerprint
        .iter_mut()
        .zip(demo.org.fingerprint.as_bytes().chunks(2))
    {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    let code = EnrolmentCode::parse(&demo.org.code).ok()?;
    let link = EnrolmentLink::new(&demo.address, fingerprint, code)
        .ok()?
        .to_string();
    Some(json!({
        "address": demo.address,
        "code": demo.org.code,
        "qr": qr(&link)?,
        "link": link,
        "endsAt": rfc3339(demo.ends_at),
    }))
}

fn given(demo: &Demo, token: Option<&str>) -> Response {
    let Some(shown) = shown(demo) else {
        tracing::error!("a demo cannot be shown");
        return refused(StatusCode::INTERNAL_SERVER_ERROR, "failed");
    };
    let mut body = json!({ "demo": shown });
    if let (Some(token), Some(body)) = (token, body.as_object_mut()) {
        body.insert("token".into(), json!(token));
    }
    answer(StatusCode::OK, &body)
}

fn token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

impl Web {
    /// The address that is counted: for IPv6 the network, of which one person has many
    /// addresses.
    fn address(&self, peer: SocketAddr, headers: &HeaderMap) -> IpAddr {
        match limits::address(self.desk.settings().forwarded_for, peer, headers) {
            IpAddr::V6(v6) if v6.to_ipv4_mapped().is_none() => {
                IpAddr::V6(Ipv6Addr::from(u128::from(v6) >> 64 << 64))
            }
            address => address.to_canonical(),
        }
    }

    fn is_the_site(&self, headers: &HeaderMap) -> bool {
        headers.get(ORIGIN).and_then(|v| v.to_str().ok())
            == Some(self.desk.settings().origin.as_str())
    }

    /// Whether the request has the review key.
    fn reviews(&self, headers: &HeaderMap) -> bool {
        let given = headers
            .get("scribant-review")
            .map(|key| digest(&SHA256, key.as_bytes()));
        given.is_some_and(|given| self.review.as_deref() == Some(given.as_ref()))
    }

    fn full(next: OffsetDateTime) -> Response {
        answer(
            StatusCode::OK,
            &json!({ "free": false, "next": rfc3339(next) }),
        )
    }
}

async fn look(State(web): State<Arc<Web>>, headers: HeaderMap) -> Response {
    if let Some(token) = token(&headers) {
        return web.desk.mine(token).map_or_else(
            || refused(StatusCode::NOT_FOUND, "ended"),
            |demo| given(&demo, None),
        );
    }
    match web.desk.free() {
        Err(Unavailable::Full(next)) if !web.reviews(&headers) => Web::full(next),
        _ => answer(StatusCode::OK, &json!({ "free": true })),
    }
}

async fn start(
    State(web): State<Arc<Web>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    if !web.is_the_site(&headers) {
        return refused(StatusCode::FORBIDDEN, "origin");
    }
    let from = web.address(peer, &headers);
    let review = web.reviews(&headers);
    let starting = || web.starting.lock().unwrap_or_else(PoisonError::into_inner);
    if !review && let Err(wait) = starting().take(&from, Instant::now()) {
        let mut response = refused(StatusCode::TOO_MANY_REQUESTS, "enough");
        response
            .headers_mut()
            .insert(RETRY_AFTER, HeaderValue::from(wait));
        return response;
    }
    // Seen through whatever becomes of the request: a page closed too soon does not leave a
    // place half given.
    let desk = Arc::clone(&web.desk);
    let result = tokio::spawn(async move { desk.take(from, review).await }).await;
    let why = match result {
        Ok(Ok((demo, token))) => return given(&demo, Some(&token)),
        Ok(Err(why)) => why,
        Err(error) => {
            tracing::error!(%error, "giving a demo failed");
            Unavailable::Failed
        }
    };
    if !review {
        starting().give_back(&from);
    }
    match why {
        Unavailable::Full(next) => Web::full(next),
        Unavailable::Enough => refused(StatusCode::TOO_MANY_REQUESTS, "enough"),
        Unavailable::Failed => refused(StatusCode::SERVICE_UNAVAILABLE, "failed"),
    }
}

async fn end(State(web): State<Arc<Web>>, headers: HeaderMap) -> Response {
    if !web.is_the_site(&headers) {
        return refused(StatusCode::FORBIDDEN, "origin");
    }
    if token(&headers).is_some_and(|token| web.desk.end(token)) {
        answer(StatusCode::OK, &json!({ "ended": true }))
    } else {
        refused(StatusCode::NOT_FOUND, "ended")
    }
}
