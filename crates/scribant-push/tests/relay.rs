//! The relay against a stand-in for Apple's push service (Phase 3 step 7, decision 0143): what
//! Apple is sent holds an account's id and a notification's and nothing more, a server that has
//! not registered is refused, a token Apple reports gone is reported to the server to forget,
//! and the limits hold.
#![cfg(feature = "relay")]
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

use std::collections::HashMap;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bytes::Bytes;
use http::{Request, Response, StatusCode};
use http_body_util::{BodyExt as _, Full};
use p256::ecdsa::signature::Verifier as _;
use p256::pkcs8::DecodePrivateKey as _;
use scribant_push::apns::ApnsConfig;
use scribant_push::client::{ClientError, RelayClient};
use scribant_push::relay::{Config, Limits};
use scribant_push::wire::{DeviceToken, Environment, InstanceKey, Outcome, PUSH_PATH, Push};
use tokio::net::TcpListener;
use uuid::Uuid;

/// A request as the stand-in for Apple received it.
#[derive(Debug, Clone)]
struct Received {
    path: String,
    headers: HashMap<String, String>,
    body: serde_json::Value,
}

/// A stand-in for Apple's push service: HTTP/2 over TLS, keeping what it is sent, and answering
/// as told for each token.
struct Apple {
    url: String,
    received: Arc<Mutex<Vec<Received>>>,
    answers: Arc<Mutex<HashMap<String, (StatusCode, &'static str)>>>,
}

impl Apple {
    async fn start(cert: &rcgen::CertifiedKey<rcgen::KeyPair>) -> Self {
        let tls = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![cert.cert.der().clone()],
            rustls_pki_types::PrivateKeyDer::try_from(cert.signing_key.serialize_der()).unwrap(),
        )
        .unwrap();
        let mut tls = tls;
        tls.alpn_protocols = vec![b"h2".to_vec()];
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(tls));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let received = Arc::new(Mutex::new(Vec::new()));
        let answers: Arc<Mutex<HashMap<String, (StatusCode, &'static str)>>> = Arc::default();
        let (r, a) = (received.clone(), answers.clone());
        tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let (acceptor, r, a) = (acceptor.clone(), r.clone(), a.clone());
                tokio::spawn(async move {
                    let Ok(stream) = acceptor.accept(stream).await else {
                        return;
                    };
                    let service = hyper::service::service_fn(
                        move |request: Request<hyper::body::Incoming>| {
                            let (r, a) = (r.clone(), a.clone());
                            async move {
                                let path = request.uri().path().to_owned();
                                let headers = request
                                    .headers()
                                    .iter()
                                    .map(|(k, v)| {
                                        (k.as_str().to_owned(), v.to_str().unwrap().to_owned())
                                    })
                                    .collect();
                                let body = request.into_body().collect().await.unwrap().to_bytes();
                                let token = path.rsplit('/').next().unwrap().to_owned();
                                r.lock().unwrap().push(Received {
                                    path,
                                    headers,
                                    body: serde_json::from_slice(&body).unwrap(),
                                });
                                let (status, reason) = a
                                    .lock()
                                    .unwrap()
                                    .get(&token)
                                    .copied()
                                    .unwrap_or((StatusCode::OK, ""));
                                let body = if reason.is_empty() {
                                    Bytes::new()
                                } else {
                                    Bytes::from(format!(r#"{{"reason":"{reason}"}}"#))
                                };
                                Ok::<_, Infallible>(
                                    Response::builder()
                                        .status(status)
                                        .body(Full::new(body))
                                        .unwrap(),
                                )
                            }
                        },
                    );
                    let _ = hyper::server::conn::http2::Builder::new(
                        hyper_util::rt::TokioExecutor::new(),
                    )
                    .serve_connection(hyper_util::rt::TokioIo::new(stream), service)
                    .await;
                });
            }
        });
        Self {
            url: format!("https://localhost:{port}"),
            received,
            answers,
        }
    }

    fn received(&self) -> Vec<Received> {
        self.received.lock().unwrap().clone()
    }

    fn answer(&self, token: &DeviceToken, status: StatusCode, reason: &'static str) {
        self.answers
            .lock()
            .unwrap()
            .insert(token.as_str().to_owned(), (status, reason));
    }
}

/// A relay, with its two stand-ins for Apple, and the files it was given.
struct Running {
    client: RelayClient,
    address: SocketAddr,
    production: Apple,
    development: Apple,
    apple_key: String,
    data_dir: PathBuf,
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "scribant-push-{name}-{}-{}",
        std::process::id(),
        Uuid::now_v7()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn start(name: &str, limits: Limits) -> Running {
    let dir = scratch(name);
    start_in(&dir, limits).await
}

async fn start_in(dir: &Path, limits: Limits) -> Running {
    // Apple's TLS certificate, and the push key Apple would give.
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
    let ca = dir.join("apple.pem");
    std::fs::write(&ca, cert.cert.pem()).unwrap();
    let apple_key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)
        .unwrap()
        .serialize_pem();
    let key_file = dir.join("AuthKey_TEST123456.p8");
    std::fs::write(&key_file, &apple_key).unwrap();
    let production = Apple::start(&cert).await;
    let development = Apple::start(&cert).await;
    let config = Config {
        listen: "127.0.0.1:0".parse().unwrap(),
        data_dir: dir.join("data"),
        forwarded_for: false,
        apns: ApnsConfig {
            key_file,
            key_id: "TEST123456".to_owned(),
            team_id: "TEAM654321".to_owned(),
            topic: "com.innoveghtive.Coldline".to_owned(),
            production_url: production.url.clone(),
            development_url: development.url.clone(),
            only_ca: Some(ca),
        },
        limits,
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(scribant_push::relay::serve_on(
        listener,
        config,
        std::future::pending(),
    ));
    Running {
        client: RelayClient::new(&format!("http://{address}"), None, true).unwrap(),
        address,
        production,
        development,
        apple_key,
        data_dir: dir.to_owned(),
    }
}

fn server_key() -> InstanceKey {
    InstanceKey::from_pkcs8(&InstanceKey::generate().unwrap()).unwrap()
}

fn token(byte: u8) -> DeviceToken {
    DeviceToken::try_from(format!("{byte:02x}").repeat(32)).unwrap()
}

fn push(token: DeviceToken, environment: Environment) -> Push {
    Push {
        token,
        environment,
        account: Uuid::now_v7(),
        notification: Uuid::now_v7(),
    }
}

#[tokio::test]
async fn apple_is_sent_an_account_id_and_a_notification_id_and_nothing_more() {
    let relay = start("ids", Limits::default()).await;
    let key = server_key();
    relay.client.register(&key).await.unwrap();
    let sent = push(token(0xab), Environment::Production);
    assert_eq!(relay.client.push(&key, &sent).await.unwrap(), Outcome::Sent);

    let received = relay.production.received();
    assert_eq!(received.len(), 1);
    let got = &received[0];
    assert_eq!(got.path, format!("/3/device/{}", sent.token.as_str()));
    assert_eq!(got.headers["apns-topic"], "com.innoveghtive.Coldline");
    assert_eq!(got.headers["apns-push-type"], "alert");
    assert_eq!(got.headers["apns-priority"], "10");
    assert_eq!(
        got.body,
        serde_json::json!({
            "aps": { "alert": { "loc-key": "PUSH_NEW_ACTIVITY" }, "mutable-content": 1, "sound": "default" },
            "a": sent.account.to_string(),
            "n": sent.notification.to_string(),
        })
    );

    // The token is Apple's own kind, signed with Apple's key, naming the key and the team.
    let jwt = got.headers["authorization"]
        .strip_prefix("bearer ")
        .unwrap();
    let parts: Vec<&str> = jwt.split('.').collect();
    let header: serde_json::Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[0]).unwrap()).unwrap();
    let claims: serde_json::Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
    assert_eq!(
        header,
        serde_json::json!({ "alg": "ES256", "kid": "TEST123456" })
    );
    assert_eq!(claims["iss"], "TEAM654321");
    let verifying = *p256::ecdsa::SigningKey::from_pkcs8_pem(&relay.apple_key)
        .unwrap()
        .verifying_key();
    let signature =
        p256::ecdsa::Signature::from_slice(&URL_SAFE_NO_PAD.decode(parts[2]).unwrap()).unwrap();
    verifying
        .verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &signature)
        .unwrap();

    assert!(relay.development.received().is_empty());
}

#[tokio::test]
async fn a_build_from_xcode_is_pushed_through_apples_development_service() {
    let relay = start("development", Limits::default()).await;
    let key = server_key();
    relay.client.register(&key).await.unwrap();
    let sent = push(token(0x01), Environment::Development);
    assert_eq!(relay.client.push(&key, &sent).await.unwrap(), Outcome::Sent);
    assert_eq!(relay.development.received().len(), 1);
    assert!(relay.production.received().is_empty());
}

#[tokio::test]
async fn a_server_that_has_not_registered_is_refused() {
    let relay = start("unregistered", Limits::default()).await;
    let outcome = relay
        .client
        .push(&server_key(), &push(token(0x02), Environment::Production))
        .await
        .unwrap();
    assert_eq!(outcome, Outcome::Unregistered);
    assert!(relay.production.received().is_empty());
}

#[tokio::test]
async fn a_token_apple_reports_gone_is_reported_to_the_server_to_forget() {
    let relay = start("gone", Limits::default()).await;
    let key = server_key();
    relay.client.register(&key).await.unwrap();
    let (unregistered, bad) = (token(0x03), token(0x04));
    relay
        .production
        .answer(&unregistered, StatusCode::GONE, "Unregistered");
    relay
        .production
        .answer(&bad, StatusCode::BAD_REQUEST, "BadDeviceToken");
    for gone in [unregistered, bad] {
        assert_eq!(
            relay
                .client
                .push(&key, &push(gone, Environment::Production))
                .await
                .unwrap(),
            Outcome::Gone
        );
    }
}

#[tokio::test]
async fn apple_failing_is_the_relays_failure_not_the_servers() {
    let relay = start("failing", Limits::default()).await;
    let key = server_key();
    relay.client.register(&key).await.unwrap();
    let failing = token(0x05);
    relay.production.answer(
        &failing,
        StatusCode::INTERNAL_SERVER_ERROR,
        "InternalServerError",
    );
    let error = relay
        .client
        .push(&key, &push(failing, Environment::Production))
        .await
        .unwrap_err();
    assert!(matches!(error, ClientError::Failed { status } if status == StatusCode::BAD_GATEWAY));
}

#[tokio::test]
async fn a_request_is_taken_once_and_only_as_signed() {
    let relay = start("signed", Limits::default()).await;
    let key = server_key();
    relay.client.register(&key).await.unwrap();
    let body = serde_json::to_vec(&push(token(0x06), Environment::Production)).unwrap();
    let date = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let headers = key.sign(PUSH_PATH, date, &body);
    let raw = |body: Vec<u8>| {
        let mut request = Request::post(format!("http://{}{PUSH_PATH}", relay.address));
        for (name, value) in &headers {
            request = request.header(*name, value);
        }
        request.body(Full::new(Bytes::from(body))).unwrap()
    };
    let http = hyper_util::client::legacy::Client::builder(hyper_util::rt::TokioExecutor::new())
        .build_http::<Full<Bytes>>();

    assert_eq!(
        http.request(raw(body.clone())).await.unwrap().status(),
        StatusCode::OK
    );
    // The same request again, and the same signature over another body.
    assert_eq!(
        http.request(raw(body.clone())).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    let mut changed = body;
    let last = changed.len() - 3;
    changed[last] ^= 1;
    assert_eq!(
        http.request(raw(changed)).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(relay.production.received().len(), 1);
}

#[tokio::test]
async fn a_device_is_sent_at_most_its_limit() {
    let limits = Limits {
        device_burst: 2,
        device_per_minute: 1,
        ..Limits::default()
    };
    let relay = start("device-limit", limits).await;
    let key = server_key();
    relay.client.register(&key).await.unwrap();
    let busy = token(0x07);
    for _ in 0..2 {
        assert_eq!(
            relay
                .client
                .push(&key, &push(busy.clone(), Environment::Production))
                .await
                .unwrap(),
            Outcome::Sent
        );
    }
    let third = relay
        .client
        .push(&key, &push(busy, Environment::Production))
        .await
        .unwrap();
    assert!(matches!(third, Outcome::Limited { retry_after } if retry_after >= 1));
    // Another device is not held back.
    assert_eq!(
        relay
            .client
            .push(&key, &push(token(0x08), Environment::Production))
            .await
            .unwrap(),
        Outcome::Sent
    );
    assert_eq!(relay.production.received().len(), 3);
}

#[tokio::test]
async fn a_server_sends_at_most_its_limit() {
    let limits = Limits {
        server_burst: 3,
        server_per_minute: 1,
        ..Limits::default()
    };
    let relay = start("server-limit", limits).await;
    let (busy, other) = (server_key(), server_key());
    relay.client.register(&busy).await.unwrap();
    relay.client.register(&other).await.unwrap();
    for byte in 0x10..0x13 {
        assert_eq!(
            relay
                .client
                .push(&busy, &push(token(byte), Environment::Production))
                .await
                .unwrap(),
            Outcome::Sent
        );
    }
    let fourth = relay
        .client
        .push(&busy, &push(token(0x13), Environment::Production))
        .await
        .unwrap();
    assert!(matches!(fourth, Outcome::Limited { .. }));
    assert_eq!(
        relay
            .client
            .push(&other, &push(token(0x14), Environment::Production))
            .await
            .unwrap(),
        Outcome::Sent
    );
}

#[tokio::test]
async fn one_address_registers_at_most_its_limit_and_again_is_harmless() {
    let limits = Limits {
        registrations_burst: 2,
        registrations_per_hour: 1,
        ..Limits::default()
    };
    let relay = start("registrations", limits).await;
    let first = server_key();
    relay.client.register(&first).await.unwrap();
    relay.client.register(&server_key()).await.unwrap();
    let error = relay.client.register(&server_key()).await.unwrap_err();
    assert!(
        matches!(error, ClientError::Refused { status } if status == StatusCode::TOO_MANY_REQUESTS)
    );
    // A key already registered registers again without counting.
    relay.client.register(&first).await.unwrap();
}

#[tokio::test]
async fn a_registration_outlasts_the_relay() {
    let relay = start("restart", Limits::default()).await;
    let key = server_key();
    relay.client.register(&key).await.unwrap();
    let again = start_in(&relay.data_dir, Limits::default()).await;
    assert_eq!(
        again
            .client
            .push(&key, &push(token(0x09), Environment::Production))
            .await
            .unwrap(),
        Outcome::Sent
    );
}
