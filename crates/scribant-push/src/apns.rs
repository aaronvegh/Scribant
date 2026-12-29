//! Apple's push service, as the relay reaches it (spec 5.10, decision 0143): HTTP/2 over TLS,
//! with a token the relay signs with Apple's push key, ES256, renewed every half hour as Apple
//! asks (at least every 20 minutes apart, and within the hour).
//!
//! What Apple is sent holds the account's id and the notification's, and the fixed fields that
//! make the system run the app's service extension, which fetches the rest.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Context as _;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bytes::Bytes;
use http::{Method, Request, StatusCode};
use http_body_util::{BodyExt as _, Full, Limited};
use hyper_rustls::HttpsConnector;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use p256::ecdsa::SigningKey;
use p256::ecdsa::signature::Signer as _;
use p256::pkcs8::DecodePrivateKey as _;
use rustls_pki_types::CertificateDer;
use rustls_pki_types::pem::PemObject as _;
use serde::Deserialize;
use uuid::Uuid;

use crate::wire::{DeviceToken, Environment};

/// Apple's push service for the App Store and `TestFlight`.
pub const PRODUCTION_URL: &str = "https://api.push.apple.com";
/// Apple's push service for builds from Xcode.
pub const DEVELOPMENT_URL: &str = "https://api.sandbox.push.apple.com";

/// How long a signed token is used before another is made.
const TOKEN_LIFETIME: Duration = Duration::from_mins(30);
/// How long a connection may take to open.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long Apple has to answer.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// How long Apple keeps trying a device that is off: the notification lasts 30 days on the
/// server, but a wake-up a day late is no use.
const EXPIRES_AFTER_SECS: u64 = 24 * 60 * 60;
/// The most of Apple's answer that is read.
const MAX_ANSWER: usize = 4096;

/// The alert the system shows if the service extension cannot replace it in time. It is the
/// app's own words, by key, in the person's language, so the relay sends no text.
pub const FALLBACK_ALERT_KEY: &str = "PUSH_NEW_ACTIVITY";

/// What the relay needs to reach Apple.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApnsConfig {
    /// Apple's push key, the `.p8` file Apple gives, PKCS#8 in PEM.
    pub key_file: std::path::PathBuf,
    /// The key's id, from Apple.
    pub key_id: String,
    /// The team the key belongs to.
    pub team_id: String,
    /// The app's bundle identifier, which pushes are for.
    pub topic: String,
    /// Apple's production service; Apple's own unless a test says otherwise.
    #[serde(default = "production_url")]
    pub production_url: String,
    /// Apple's development service; Apple's own unless a test says otherwise.
    #[serde(default = "development_url")]
    pub development_url: String,
    /// Trust only the certificates in this file, rather than the system's: for tests.
    #[serde(default)]
    pub only_ca: Option<std::path::PathBuf>,
}

fn production_url() -> String {
    PRODUCTION_URL.to_owned()
}

fn development_url() -> String {
    DEVELOPMENT_URL.to_owned()
}

/// What Apple did with a push.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Delivery {
    /// Apple took it.
    Sent,
    /// The token is no longer the app's, or never was.
    Gone,
    /// Apple asks for fewer.
    Limited,
    /// Apple refused or failed, for this reason.
    Failed(String),
}

/// Apple's answer when it refuses.
#[derive(Deserialize)]
struct Reason {
    reason: String,
}

/// A signed token and when it was made.
struct ProviderToken {
    jwt: String,
    made: Instant,
}

/// Apple's push service, reached with the relay's key.
#[derive(Clone)]
pub struct Apns {
    config: Arc<ApnsConfig>,
    key: Arc<SigningKey>,
    token: Arc<Mutex<Option<ProviderToken>>>,
    http: Client<HttpsConnector<HttpConnector>, Full<Bytes>>,
}

impl Apns {
    /// Reads Apple's key and makes the connection's settings.
    ///
    /// # Errors
    /// If the key cannot be read or is not a P-256 key, or the certificates cannot be read.
    pub fn new(config: ApnsConfig) -> anyhow::Result<Self> {
        let pem = std::fs::read_to_string(&config.key_file)
            .with_context(|| format!("reading Apple's push key, {}", config.key_file.display()))?;
        let key = SigningKey::from_pkcs8_pem(&pem)
            .map_err(|e| anyhow::anyhow!("Apple's push key is not a P-256 key in PKCS#8: {e}"))?;
        let tls = tls_config(config.only_ca.as_deref())?;
        let mut connect = HttpConnector::new();
        connect.enforce_http(false);
        connect.set_connect_timeout(Some(CONNECT_TIMEOUT));
        connect.set_nodelay(true);
        let connector = hyper_rustls::HttpsConnectorBuilder::new()
            .with_tls_config(tls)
            .https_only()
            .enable_http2()
            .wrap_connector(connect);
        let http = Client::builder(TokioExecutor::new())
            .http2_only(true)
            .build(connector);
        Ok(Self {
            config: Arc::new(config),
            key: Arc::new(key),
            token: Arc::new(Mutex::new(None)),
            http,
        })
    }

    /// Sends the wake-up for `notification` of `account` to the device with `token`.
    pub async fn send(
        &self,
        environment: Environment,
        token: &DeviceToken,
        account: Uuid,
        notification: Uuid,
    ) -> Delivery {
        match self
            .try_send(environment, token, account, notification)
            .await
        {
            // Apple says the token it was given has expired, or is not yet valid for it: one
            // more try with a new one.
            Err(Retry) => {
                self.forget_token();
                self.try_send(environment, token, account, notification)
                    .await
                    .unwrap_or_else(|Retry| Delivery::Failed("ExpiredProviderToken".to_owned()))
            }
            Ok(delivery) => delivery,
        }
    }

    async fn try_send(
        &self,
        environment: Environment,
        token: &DeviceToken,
        account: Uuid,
        notification: Uuid,
    ) -> Result<Delivery, Retry> {
        let base = match environment {
            Environment::Production => &self.config.production_url,
            Environment::Development => &self.config.development_url,
        };
        let jwt = match self.provider_token() {
            Ok(jwt) => jwt,
            Err(e) => return Ok(Delivery::Failed(e.to_string())),
        };
        let expires = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
            + EXPIRES_AFTER_SECS;
        let request = Request::builder()
            .method(Method::POST)
            .uri(format!("{base}/3/device/{}", token.as_str()))
            .header(http::header::AUTHORIZATION, format!("bearer {jwt}"))
            .header("apns-topic", &self.config.topic)
            .header("apns-push-type", "alert")
            .header("apns-priority", "10")
            .header("apns-expiration", expires.to_string())
            .header(http::header::CONTENT_TYPE, "application/json")
            .body(Full::new(Bytes::from(payload(account, notification))));
        let request = match request {
            Ok(request) => request,
            Err(e) => return Ok(Delivery::Failed(e.to_string())),
        };
        let answer = tokio::time::timeout(REQUEST_TIMEOUT, async {
            let response = self.http.request(request).await?;
            let status = response.status();
            let body = Limited::new(response.into_body(), MAX_ANSWER)
                .collect()
                .await
                .map(http_body_util::Collected::to_bytes)
                .unwrap_or_default();
            Ok::<_, hyper_util::client::legacy::Error>((status, body))
        })
        .await;
        let (status, body) = match answer {
            Ok(Ok(answer)) => answer,
            Ok(Err(e)) => return Ok(Delivery::Failed(format!("Apple could not be reached: {e}"))),
            Err(_) => return Ok(Delivery::Failed("Apple did not answer in time".to_owned())),
        };
        let reason =
            serde_json::from_slice::<Reason>(&body).map_or_else(|_| String::new(), |r| r.reason);
        Ok(match (status, reason.as_str()) {
            (StatusCode::OK, _) => Delivery::Sent,
            (StatusCode::GONE, _)
            | (StatusCode::BAD_REQUEST, "BadDeviceToken" | "DeviceTokenNotForTopic") => {
                Delivery::Gone
            }
            (StatusCode::FORBIDDEN, "ExpiredProviderToken" | "InvalidProviderToken") => {
                return Err(Retry);
            }
            (StatusCode::TOO_MANY_REQUESTS, _) => Delivery::Limited,
            (status, reason) => Delivery::Failed(format!("{status} {reason}")),
        })
    }

    /// The signed token, made again when it is half an hour old.
    fn provider_token(&self) -> anyhow::Result<String> {
        let mut held = self.token.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(token) = held.as_ref()
            && token.made.elapsed() < TOKEN_LIFETIME
        {
            return Ok(token.jwt.clone());
        }
        let issued = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let header = serde_json::json!({ "alg": "ES256", "kid": self.config.key_id });
        let claims = serde_json::json!({ "iss": self.config.team_id, "iat": issued });
        let signed = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header)?),
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims)?)
        );
        let signature: p256::ecdsa::Signature = self.key.sign(signed.as_bytes());
        let jwt = format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes()));
        *held = Some(ProviderToken {
            jwt: jwt.clone(),
            made: Instant::now(),
        });
        Ok(jwt)
    }

    fn forget_token(&self) {
        *self.token.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Apple said to try again with a new token.
struct Retry;

/// What Apple is sent: the two ids, and the fixed fields that run the service extension, with
/// the app's own words to show if it cannot.
#[must_use]
pub fn payload(account: Uuid, notification: Uuid) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "aps": {
            "alert": { "loc-key": FALLBACK_ALERT_KEY },
            "mutable-content": 1,
            "sound": "default",
        },
        "a": account,
        "n": notification,
    }))
    .unwrap_or_default()
}

fn tls_config(only_ca: Option<&Path>) -> anyhow::Result<rustls::ClientConfig> {
    let mut roots = rustls::RootCertStore::empty();
    if let Some(path) = only_ca {
        for cert in CertificateDer::pem_file_iter(path)
            .with_context(|| format!("reading {}", path.display()))?
        {
            roots.add(cert?)?;
        }
    } else {
        let found = rustls_native_certs::load_native_certs();
        for error in &found.errors {
            tracing::warn!(%error, "reading the system's root certificates");
        }
        roots.add_parsable_certificates(found.certs);
    }
    anyhow::ensure!(
        !roots.is_empty(),
        "no root certificates to trust Apple's service with"
    );
    Ok(rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_root_certificates(roots)
    .with_no_client_auth())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn the_payload_holds_two_ids_and_the_fixed_fields_only() {
        let account = Uuid::from_u128(1);
        let notification = Uuid::from_u128(2);
        let value: serde_json::Value =
            serde_json::from_slice(&payload(account, notification)).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "aps": { "alert": { "loc-key": "PUSH_NEW_ACTIVITY" }, "mutable-content": 1, "sound": "default" },
                "a": account.to_string(),
                "n": notification.to_string(),
            })
        );
    }
}
