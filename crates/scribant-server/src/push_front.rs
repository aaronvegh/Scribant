//! The push relay's front (decision 0143). On our instance the relay runs as a container of
//! its own beside the server, in plain HTTP on the private network. The server holds port 443
//! and the certificates, so it passes on what is sent to the relay's host name: a registration
//! or a push, each a POST of at most a kilobyte, with the three signing headers, and the
//! address it came from. Anything else for that name is not found.
//!
//! The relay checks every signature itself; the server only carries the request.

use std::net::IpAddr;
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use http_body_util::{BodyExt as _, Full, Limited};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use scribant_push::wire::{
    DATE_HEADER, INSTANCE_HEADER, MAX_BODY, PUSH_PATH, REGISTER_PATH, SIGNATURE_HEADER,
};

use crate::config::PushFrontConfig;

/// How long the relay has to answer, with Apple's time inside it.
const RELAY_TIMEOUT: Duration = Duration::from_secs(40);
/// The most of the relay's answer passed back.
const MAX_ANSWER: usize = 4096;

/// The front, with its connection to the relay.
pub(crate) struct PushFront {
    host: String,
    relay: String,
    http: Client<HttpConnector, Full<Bytes>>,
}

impl PushFront {
    pub(crate) fn new(config: &PushFrontConfig) -> Self {
        let mut connect = HttpConnector::new();
        connect.set_connect_timeout(Some(Duration::from_secs(5)));
        connect.set_nodelay(true);
        Self {
            host: config.host.to_ascii_lowercase(),
            relay: config.relay.trim_end_matches('/').to_owned(),
            http: Client::builder(TokioExecutor::new()).build(connect),
        }
    }

    /// Whether a request for `host` is the relay's.
    pub(crate) fn is_for(&self, host: Option<&str>) -> bool {
        host.is_some_and(|h| h.eq_ignore_ascii_case(&self.host))
    }

    /// Passes `request`, from `peer`, on to the relay, and its answer back.
    pub(crate) async fn forward(&self, request: Request<Body>, peer: Option<IpAddr>) -> Response {
        let path = request.uri().path().to_owned();
        if request.method() != Method::POST || !(path == PUSH_PATH || path == REGISTER_PATH) {
            return StatusCode::NOT_FOUND.into_response();
        }
        let (parts, body) = request.into_parts();
        let Ok(body) = axum::body::to_bytes(body, MAX_BODY).await else {
            return StatusCode::PAYLOAD_TOO_LARGE.into_response();
        };
        let mut out = Request::builder()
            .method(Method::POST)
            .uri(format!("{}{path}", self.relay));
        for name in [
            header::CONTENT_TYPE.as_str(),
            INSTANCE_HEADER,
            DATE_HEADER,
            SIGNATURE_HEADER,
        ] {
            if let Some(value) = parts.headers.get(name) {
                out = out.header(name, value);
            }
        }
        if let Some(peer) = peer {
            out = out.header("x-forwarded-for", peer.to_string());
        }
        let Ok(out) = out.body(Full::new(body)) else {
            return StatusCode::BAD_REQUEST.into_response();
        };
        let answer = tokio::time::timeout(RELAY_TIMEOUT, async {
            let response = self.http.request(out).await?;
            let status = response.status();
            let retry_after = response.headers().get(header::RETRY_AFTER).cloned();
            let body = Limited::new(response.into_body(), MAX_ANSWER)
                .collect()
                .await
                .map(http_body_util::Collected::to_bytes)
                .unwrap_or_default();
            Ok::<_, hyper_util::client::legacy::Error>((status, retry_after, body))
        })
        .await;
        match answer {
            Ok(Ok((status, retry_after, body))) => {
                let mut headers = HeaderMap::new();
                if let Some(retry_after) = retry_after {
                    headers.insert(header::RETRY_AFTER, retry_after);
                }
                (status, headers, body).into_response()
            }
            Ok(Err(error)) => {
                tracing::warn!(%error, "the push relay could not be reached");
                StatusCode::BAD_GATEWAY.into_response()
            }
            Err(_) => {
                tracing::warn!("the push relay did not answer in time");
                StatusCode::GATEWAY_TIMEOUT.into_response()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use std::sync::{Arc, Mutex};

    use axum::routing::post;

    use super::*;

    /// A stand-in relay that keeps what it is sent, and answers 429 with a wait.
    async fn relay() -> (String, Arc<Mutex<Vec<(String, HeaderMap, Bytes)>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&seen);
        let app = axum::Router::new().fallback(post(move |request: Request<Body>| {
            let kept = Arc::clone(&kept);
            async move {
                let path = request.uri().path().to_owned();
                let headers = request.headers().clone();
                let body = axum::body::to_bytes(request.into_body(), 4096)
                    .await
                    .unwrap();
                kept.lock().unwrap().push((path, headers, body));
                (
                    StatusCode::TOO_MANY_REQUESTS,
                    [(header::RETRY_AFTER, "7")],
                    "slow down",
                )
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await });
        (format!("http://{address}"), seen)
    }

    fn front(relay: &str) -> PushFront {
        PushFront::new(&PushFrontConfig {
            host: "Push.Example.com".to_owned(),
            relay: relay.to_owned(),
        })
    }

    #[tokio::test]
    async fn a_push_is_passed_on_with_its_signature_and_where_it_came_from() {
        let (address, seen) = relay().await;
        let front = front(&address);
        assert!(front.is_for(Some("push.example.com")));
        assert!(!front.is_for(Some("acme.example.com")));
        let request = Request::post(PUSH_PATH)
            .header(INSTANCE_HEADER, "key")
            .header(DATE_HEADER, "1")
            .header(SIGNATURE_HEADER, "signature")
            .header("cookie", "not passed on")
            .body(Body::from(r#"{"token":"x"}"#))
            .unwrap();
        let response = front
            .forward(request, Some("203.0.113.9".parse().unwrap()))
            .await;
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response.headers()[header::RETRY_AFTER], "7");

        let seen = seen.lock().unwrap();
        let (path, headers, body) = &seen[0];
        assert_eq!(path, PUSH_PATH);
        assert_eq!(headers[INSTANCE_HEADER], "key");
        assert_eq!(headers[SIGNATURE_HEADER], "signature");
        assert_eq!(headers["x-forwarded-for"], "203.0.113.9");
        assert!(headers.get("cookie").is_none());
        assert_eq!(body.as_ref(), br#"{"token":"x"}"#);
    }

    #[tokio::test]
    async fn only_the_relays_two_posts_are_passed_on() {
        let (address, seen) = relay().await;
        let front = front(&address);
        for request in [
            Request::get(PUSH_PATH).body(Body::empty()).unwrap(),
            Request::post("/rpc").body(Body::empty()).unwrap(),
        ] {
            assert_eq!(
                front.forward(request, None).await.status(),
                StatusCode::NOT_FOUND
            );
        }
        let large = Request::post(PUSH_PATH)
            .body(Body::from(vec![b'x'; MAX_BODY + 1]))
            .unwrap();
        assert_eq!(
            front.forward(large, None).await.status(),
            StatusCode::PAYLOAD_TOO_LARGE
        );
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_relay_that_is_down_is_a_bad_gateway() {
        let front = front("http://127.0.0.1:9");
        let request = Request::post(REGISTER_PATH).body(Body::from("{}")).unwrap();
        assert_eq!(
            front.forward(request, None).await.status(),
            StatusCode::BAD_GATEWAY
        );
    }
}
