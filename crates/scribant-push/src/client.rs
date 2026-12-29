//! What a server uses to reach the relay (spec 5.10, decision 0143): it registers its key, then
//! sends each push signed with it.
//!
//! Trust comes from the system's root certificates, or from one given authority's only, as for
//! the server's other calls out. Plain HTTP is allowed only when asked for, for a relay on the
//! same host.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use http::{Method, Request, StatusCode, Uri};
use http_body_util::{BodyExt as _, Full, Limited};
use hyper_rustls::HttpsConnector;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use rustls_pki_types::CertificateDer;
use rustls_pki_types::pem::PemObject as _;

use crate::wire::{InstanceKey, Outcome, PUSH_PATH, Push, REGISTER_PATH, Register};

/// How long a connection may take to open.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a whole request may take.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// The most of an answer that is read.
const MAX_ANSWER: usize = 4096;

/// Why a request to the relay failed.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// The relay's address is not an http or https URL.
    #[error("the relay's address is not an http or https URL: {0}")]
    Address(String),
    /// The trusted certificates could not be read.
    #[error("the relay's certificates: {0}")]
    Certificates(String),
    /// The relay could not be reached, or did not answer in time.
    #[error("the relay could not be reached: {0}")]
    Unreachable(String),
    /// The relay refused the request as malformed or wrongly signed.
    #[error("the relay refused the request: {status}")]
    Refused {
        /// Its status.
        status: StatusCode,
    },
    /// The relay could not send it on, or failed.
    #[error("the relay failed: {status}")]
    Failed {
        /// Its status.
        status: StatusCode,
    },
}

/// A relay, at its address.
#[derive(Clone)]
pub struct RelayClient {
    base: String,
    http: Client<HttpsConnector<HttpConnector>, Full<Bytes>>,
}

impl std::fmt::Debug for RelayClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelayClient")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl RelayClient {
    /// The relay at `base`, such as `https://push.example.com`. Its certificate is checked
    /// against the system's roots, or only against those in `only_ca`. An `http` address is
    /// refused unless `allow_http`.
    ///
    /// # Errors
    /// If the address is not one, or the certificates cannot be read.
    pub fn new(base: &str, only_ca: Option<&Path>, allow_http: bool) -> Result<Self, ClientError> {
        let base = base.trim_end_matches('/').to_owned();
        let uri: Uri = base
            .parse()
            .map_err(|_| ClientError::Address(base.clone()))?;
        match uri.scheme_str() {
            Some("https") => {}
            Some("http") if allow_http => {}
            _ => return Err(ClientError::Address(base)),
        }
        if uri.host().is_none() || uri.path() != "/" && !uri.path().is_empty() {
            return Err(ClientError::Address(base));
        }
        let tls = client_config(only_ca)?;
        let mut connect = HttpConnector::new();
        connect.enforce_http(false);
        connect.set_connect_timeout(Some(CONNECT_TIMEOUT));
        connect.set_nodelay(true);
        let builder = hyper_rustls::HttpsConnectorBuilder::new().with_tls_config(tls);
        let connector = if allow_http {
            builder
                .https_or_http()
                .enable_http1()
                .wrap_connector(connect)
        } else {
            builder.https_only().enable_http1().wrap_connector(connect)
        };
        Ok(Self {
            base,
            http: Client::builder(TokioExecutor::new()).build(connector),
        })
    }

    /// Registers `key` with the relay. Registering again is harmless.
    ///
    /// # Errors
    /// If the relay cannot be reached, or refuses it.
    pub async fn register(&self, key: &InstanceKey) -> Result<(), ClientError> {
        let body =
            serde_json::to_vec(&Register {}).map_err(|e| ClientError::Address(e.to_string()))?;
        let status = self.send(key, REGISTER_PATH, body).await?.0;
        match status {
            StatusCode::OK => Ok(()),
            status if status.is_client_error() => Err(ClientError::Refused { status }),
            status => Err(ClientError::Failed { status }),
        }
    }

    /// Sends `push`, signed with `key`.
    ///
    /// # Errors
    /// If the relay cannot be reached, refuses the request, or fails.
    pub async fn push(&self, key: &InstanceKey, push: &Push) -> Result<Outcome, ClientError> {
        let body = serde_json::to_vec(push).map_err(|e| ClientError::Address(e.to_string()))?;
        let (status, retry_after) = self.send(key, PUSH_PATH, body).await?;
        match status {
            StatusCode::OK => Ok(Outcome::Sent),
            StatusCode::GONE => Ok(Outcome::Gone),
            StatusCode::TOO_MANY_REQUESTS => Ok(Outcome::Limited {
                retry_after: retry_after.unwrap_or(60),
            }),
            StatusCode::UNAUTHORIZED => Ok(Outcome::Unregistered),
            status if status.is_client_error() => Err(ClientError::Refused { status }),
            status => Err(ClientError::Failed { status }),
        }
    }

    /// Sends a signed request; gives its status, and how long to wait if it says.
    async fn send(
        &self,
        key: &InstanceKey,
        path: &str,
        body: Vec<u8>,
    ) -> Result<(StatusCode, Option<u64>), ClientError> {
        let date = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let mut request = Request::builder()
            .method(Method::POST)
            .uri(format!("{}{path}", self.base))
            .header(http::header::CONTENT_TYPE, "application/json");
        for (name, value) in key.sign(path, date, &body) {
            request = request.header(name, value);
        }
        let request = request
            .body(Full::new(Bytes::from(body)))
            .map_err(|e| ClientError::Address(e.to_string()))?;
        tokio::time::timeout(REQUEST_TIMEOUT, async {
            let response = self
                .http
                .request(request)
                .await
                .map_err(|e| ClientError::Unreachable(e.to_string()))?;
            let status = response.status();
            let retry_after = response
                .headers()
                .get(http::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse().ok());
            // Read what there is, so the connection is reused; it is not needed.
            let _ = Limited::new(response.into_body(), MAX_ANSWER)
                .collect()
                .await;
            Ok((status, retry_after))
        })
        .await
        .map_err(|_| ClientError::Unreachable("no answer in time".to_owned()))?
    }
}

/// A TLS client configuration trusting the system's roots, or only the certificates in
/// `only_ca`.
fn client_config(only_ca: Option<&Path>) -> Result<rustls::ClientConfig, ClientError> {
    let mut roots = rustls::RootCertStore::empty();
    if let Some(path) = only_ca {
        let fail = |e: &dyn std::fmt::Display| {
            ClientError::Certificates(format!("{}: {e}", path.display()))
        };
        for cert in CertificateDer::pem_file_iter(path).map_err(|e| fail(&e))? {
            roots
                .add(cert.map_err(|e| fail(&e))?)
                .map_err(|e| fail(&e))?;
        }
        if roots.is_empty() {
            return Err(fail(&"holds no certificate"));
        }
    } else {
        let found = rustls_native_certs::load_native_certs();
        for error in &found.errors {
            tracing::warn!(%error, "reading the system's root certificates");
        }
        roots.add_parsable_certificates(found.certs);
        if roots.is_empty() {
            return Err(ClientError::Certificates(
                "no root certificates were found on this system".to_owned(),
            ));
        }
    }
    Ok(rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| ClientError::Certificates(e.to_string()))?
    .with_root_certificates(roots)
    .with_no_client_auth())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn only_an_https_address_is_a_relay_unless_http_is_asked_for() {
        assert!(RelayClient::new("https://push.example.com", None, false).is_ok());
        assert!(RelayClient::new("https://push.example.com/", None, false).is_ok());
        assert!(RelayClient::new("http://push:8080", None, false).is_err());
        assert!(RelayClient::new("http://push:8080", None, true).is_ok());
        assert!(RelayClient::new("https://push.example.com/v1", None, false).is_err());
        assert!(RelayClient::new("push.example.com", None, false).is_err());
    }
}
