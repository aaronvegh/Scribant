//! `GET /.well-known/coldline` (spec 5.2): what a client learns about an org before it
//! enrols, to show the user for confirmation (spec 5.3, step 3).

use http_body_util::{BodyExt as _, Empty, Limited};
use hyper::body::Bytes;
use hyper_util::rt::TokioIo;
use scribant_model::OrgId;
use serde::Deserialize;

use crate::connection::{Endpoint, tls};
use crate::error::{ClientError, Result};

/// The most the document may hold.
const MAX_BYTES: usize = 64 * 1024;

/// What an org publishes about itself.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct OrgInfo {
    /// The org's id.
    pub org_id: OrgId,
    /// Its name.
    pub name: String,
    /// The protocol versions its server speaks.
    pub protocol_versions: Vec<String>,
    /// Where to connect.
    pub websocket_url: String,
    /// The fingerprint of its signing key, in lower-case hex, for the user to confirm.
    pub signing_key_fingerprint: String,
}

impl OrgInfo {
    /// The fingerprint as people read it: groups of four hex digits.
    #[must_use]
    pub fn fingerprint_for_people(&self) -> String {
        self.signing_key_fingerprint
            .as_bytes()
            .chunks(4)
            .map(|c| String::from_utf8_lossy(c).into_owned())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Fetches `endpoint`'s `/.well-known/coldline` over TLS.
///
/// # Errors
/// If the server cannot be reached, is not trusted, has no such org, or answers something
/// that is not the document.
pub async fn discover(endpoint: &Endpoint) -> Result<OrgInfo> {
    let (stream, _) = tls(endpoint).await?;
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .map_err(|e| ClientError::Network(e.to_string()))?;
    let driver = tokio::spawn(async move {
        if let Err(error) = connection.await {
            tracing::debug!(%error, "discovery connection ended");
        }
    });
    let host = if endpoint.port == 443 {
        endpoint.host.clone()
    } else {
        format!("{}:{}", endpoint.host, endpoint.port)
    };
    let request = hyper::Request::get("/.well-known/coldline")
        .header(hyper::header::HOST, host)
        .header(hyper::header::ACCEPT, "application/json")
        .body(Empty::<Bytes>::new())
        .map_err(|e| ClientError::Protocol(e.to_string()))?;
    let response = sender
        .send_request(request)
        .await
        .map_err(|e| ClientError::Network(e.to_string()))?;
    let status = response.status();
    let body = Limited::new(response.into_body(), MAX_BYTES)
        .collect()
        .await
        .map_err(|e| ClientError::Protocol(format!("the org document: {e}")))?
        .to_bytes();
    driver.abort();
    if status == hyper::StatusCode::NOT_FOUND {
        return Err(ClientError::Refused(format!(
            "there is no Scribant org at {}",
            endpoint.host
        )));
    }
    if !status.is_success() {
        return Err(ClientError::Protocol(format!(
            "the org document: HTTP {status}"
        )));
    }
    let info: OrgInfo = serde_json::from_slice(&body)
        .map_err(|e| ClientError::Protocol(format!("the org document: {e}")))?;
    if info.signing_key_fingerprint.len() != 64
        || !info
            .signing_key_fingerprint
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(ClientError::Protocol(
            "the org document has no valid key fingerprint".into(),
        ));
    }
    Ok(info)
}
