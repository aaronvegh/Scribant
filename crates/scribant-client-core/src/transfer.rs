//! File content over HTTPS (spec 5.9, decision 0031): upload parts sent with
//! `PUT /files/upload/<ticket>/<n>`, and downloads fetched with `GET /files/download/<ticket>`,
//! on the org's own host, over TLS 1.3 checked as the RPC connection is.
//!
//! Tickets are secrets: they go in the request path and nowhere else, and are never logged.

use http_body_util::{BodyExt as _, Empty, Full, Limited};
use hyper::body::{Bytes, Incoming};
use hyper::{Request, Response, StatusCode, header};
use hyper_util::rt::TokioIo;

use crate::connection::{Endpoint, tls};
use crate::error::{ClientError, Result};

/// The most of an error answer the client reads.
const MAX_ERROR_BYTES: usize = 4 * 1024;

fn network(error: impl std::fmt::Display) -> ClientError {
    ClientError::Network(error.to_string())
}

fn host(endpoint: &Endpoint) -> String {
    if endpoint.port == 443 {
        endpoint.host.clone()
    } else {
        format!("{}:{}", endpoint.host, endpoint.port)
    }
}

/// Sends one request on a connection of its own. The connection lasts until the answer's body
/// has been read or dropped.
async fn send<B>(endpoint: &Endpoint, request: Request<B>) -> Result<Response<Incoming>>
where
    B: hyper::body::Body + Send + 'static,
    B::Data: Send,
    B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    let (stream, _) = tls(endpoint).await?;
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .map_err(network)?;
    tokio::spawn(async move {
        if let Err(error) = connection.await {
            tracing::debug!(%error, "a file transfer's connection ended");
        }
    });
    sender.send_request(request).await.map_err(network)
}

async fn error_text(response: Response<Incoming>) -> String {
    let status = response.status();
    let body = Limited::new(response.into_body(), MAX_ERROR_BYTES)
        .collect()
        .await
        .map(|b| String::from_utf8_lossy(&b.to_bytes()).into_owned())
        .unwrap_or_default();
    if body.is_empty() {
        format!("HTTP {status}")
    } else {
        body
    }
}

/// How the server took a part.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Put {
    /// Stored.
    Stored,
    /// The ticket no longer works: the upload expired, finished or was cancelled, or the
    /// device or user is no longer active.
    TicketGone,
    /// Refused, in words the user may see.
    Refused(String),
}

/// Sends part `part` of the upload a ticket is for.
///
/// # Errors
/// [`ClientError::Network`] if the server cannot be reached or the part is cut off, for the
/// caller to send it again.
pub(crate) async fn put_part(
    endpoint: &Endpoint,
    ticket: &str,
    part: u32,
    body: Bytes,
) -> Result<Put> {
    let request = Request::put(format!("/files/upload/{ticket}/{part}"))
        .header(header::HOST, host(endpoint))
        .header(header::CONTENT_LENGTH, body.len())
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .body(Full::new(body))
        .map_err(|e| ClientError::Protocol(e.to_string()))?;
    let response = send(endpoint, request).await?;
    match response.status() {
        StatusCode::NO_CONTENT | StatusCode::OK => Ok(Put::Stored),
        StatusCode::NOT_FOUND => Ok(Put::TicketGone),
        status if status.is_client_error() && status != StatusCode::REQUEST_TIMEOUT => {
            Ok(Put::Refused(error_text(response).await))
        }
        _ => Err(ClientError::Network(error_text(response).await)),
    }
}

/// A download under way.
pub(crate) enum Got {
    /// The content from the offset asked for.
    Body(Incoming),
    /// The ticket no longer works.
    TicketGone,
}

/// Fetches what a download ticket is for, from byte `from`.
///
/// # Errors
/// [`ClientError::Network`] if the server cannot be reached; [`ClientError::Protocol`] if it
/// does not answer with the bytes asked for.
pub(crate) async fn get(endpoint: &Endpoint, ticket: &str, from: u64) -> Result<Got> {
    let mut request =
        Request::get(format!("/files/download/{ticket}")).header(header::HOST, host(endpoint));
    if from > 0 {
        request = request.header(header::RANGE, format!("bytes={from}-"));
    }
    let request = request
        .body(Empty::<Bytes>::new())
        .map_err(|e| ClientError::Protocol(e.to_string()))?;
    let response = send(endpoint, request).await?;
    let status = response.status();
    let expected = if from > 0 {
        StatusCode::PARTIAL_CONTENT
    } else {
        StatusCode::OK
    };
    if status == StatusCode::NOT_FOUND {
        return Ok(Got::TicketGone);
    }
    if status != expected {
        let text = error_text(response).await;
        return Err(if status.is_server_error() {
            ClientError::Network(text)
        } else {
            ClientError::Protocol(format!("a download: {text}"))
        });
    }
    if from > 0 {
        let starts = response
            .headers()
            .get(header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("bytes "))
            .and_then(|v| v.split_once('-'))
            .and_then(|(start, _)| start.parse::<u64>().ok());
        if starts != Some(from) {
            return Err(ClientError::Protocol(
                "a download resumed at the wrong place".into(),
            ));
        }
    }
    Ok(Got::Body(response.into_body()))
}
