//! File content over HTTPS (spec 5.9, decision 0031): `PUT /files/upload/<ticket>/<n>` stores
//! one part of an upload, and `GET /files/download/<ticket>` serves a file, whole or in a range.
//!
//! Tickets are bearer secrets in the path, issued over a signed-in session. They are never
//! logged. A ticket that is unknown, expired, used up, or whose holder can no longer view the
//! file is answered 404, the same as one that never existed.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use scribant_files::{FilesError, PART_SIZE};
use scribant_model::OrgId;
use scribant_proto::range::{Requested, requested};
use scribant_store::StoreError;

use crate::net::host;
use crate::rpc::Shared;

/// How long one part may take to arrive: 8 MiB at about 75 kbit/s. A part cut off is sent again.
const PART_TIMEOUT: Duration = Duration::from_mins(15);

/// Characters a `filename*` value may hold unencoded (RFC 8187 `attr-char`).
fn is_attr_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&b)
}

/// A `Content-Disposition` that saves the file under its name, never shows it inline.
fn disposition(name: &str) -> HeaderValue {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut value = String::from("attachment; filename*=UTF-8''");
    for b in name.bytes() {
        if is_attr_char(b) {
            value.push(char::from(b));
        } else {
            value.push('%');
            value.push(char::from(HEX[usize::from(b >> 4)]));
            value.push(char::from(HEX[usize::from(b & 0xf)]));
        }
    }
    // Only ASCII went in, so this cannot fail; fall back to no name if it somehow does.
    HeaderValue::from_str(&value).unwrap_or(HeaderValue::from_static("attachment"))
}

/// The org a request's host names, or the status that refuses it.
async fn org(shared: &Shared, headers: &HeaderMap) -> Result<OrgId, StatusCode> {
    let Some(host) = host(headers) else {
        return Err(StatusCode::BAD_REQUEST);
    };
    match shared.store.org_for_host(host).await {
        Ok(Some(org)) => Ok(org),
        Ok(None) => Err(StatusCode::NOT_FOUND),
        Err(error) => {
            tracing::error!(%error, "looking up a host");
            Err(StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}

/// A file service error as an HTTP response.
fn refused(error: FilesError) -> Response {
    match error {
        FilesError::NoTicket
        | FilesError::Store(StoreError::NoSuchTicket | StoreError::NoSuchUpload(_)) => {
            StatusCode::NOT_FOUND.into_response()
        }
        FilesError::Invalid(_) | FilesError::Mismatch(_) | FilesError::Incomplete(_) => {
            (StatusCode::BAD_REQUEST, error.to_string()).into_response()
        }
        FilesError::Unsatisfiable(size) => (
            StatusCode::RANGE_NOT_SATISFIABLE,
            [(header::CONTENT_RANGE, format!("bytes */{size}"))],
        )
            .into_response(),
        FilesError::Store(StoreError::Database(error)) => {
            tracing::error!(%error, "the store failed serving a file");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
        error => {
            tracing::error!(%error, "the file service failed");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// `PUT /files/upload/<ticket>/<n>`: part `n`, exactly the size the upload expects.
async fn put_part(
    State(shared): State<Arc<Shared>>,
    Path((ticket, part)): Path<(String, u32)>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let org = match org(&shared, &headers).await {
        Ok(org) => org,
        Err(status) => return status.into_response(),
    };
    let declared = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if declared.is_none_or(|n| n > PART_SIZE as u64) {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            format!("a part has a Content-Length of at most {PART_SIZE} bytes"),
        )
            .into_response();
    }
    let bytes =
        match tokio::time::timeout(PART_TIMEOUT, axum::body::to_bytes(body, PART_SIZE)).await {
            Ok(Ok(bytes)) => bytes,
            // Cut off, or longer than declared: the client sends the part again.
            Ok(Err(_)) => return StatusCode::BAD_REQUEST.into_response(),
            Err(_) => return StatusCode::REQUEST_TIMEOUT.into_response(),
        };
    match shared.files.put_part(org, &ticket, part, &bytes).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => refused(error),
    }
}

/// `GET /files/download/<ticket>`: the content, or the one range asked for (RFC 9110).
async fn download(
    State(shared): State<Arc<Shared>>,
    Path(ticket): Path<String>,
    headers: HeaderMap,
) -> Response {
    let org = match org(&shared, &headers).await {
        Ok(org) => org,
        Err(status) => return status.into_response(),
    };
    let range_header = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let mut partial = false;
    let opened = shared
        .files
        .open_download(org, &ticket, |size| {
            match requested(range_header.as_deref(), size) {
                Requested::Whole => Some(0..size),
                Requested::Part(range) => {
                    partial = true;
                    Some(range)
                }
                Requested::Unsatisfiable => None,
            }
        })
        .await;
    let download = match opened {
        Ok(download) => download,
        Err(error) => return refused(error),
    };
    let size = download.content.blob.size;
    let range = download.range.clone();
    let media_type = HeaderValue::from_str(&download.content.media_type)
        .unwrap_or(HeaderValue::from_static("application/octet-stream"));
    let mut response = Response::new(Body::from_stream(download.body));
    let h = response.headers_mut();
    h.insert(header::CONTENT_TYPE, media_type);
    h.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from(range.end - range.start),
    );
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(
        header::CONTENT_DISPOSITION,
        disposition(&download.content.name),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox; default-src 'none'"),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    if partial {
        *response.status_mut() = StatusCode::PARTIAL_CONTENT;
        if let Ok(value) = HeaderValue::from_str(&format!(
            "bytes {}-{}/{size}",
            range.start,
            range.end.saturating_sub(1)
        )) {
            response.headers_mut().insert(header::CONTENT_RANGE, value);
        }
    }
    response
}

/// The file routes, over `shared`.
pub(crate) fn routes(shared: Arc<Shared>) -> Router {
    Router::new()
        .route("/files/upload/{ticket}/{part}", put(put_part))
        .route("/files/download/{ticket}", get(download))
        .with_state(shared)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_name_is_encoded_and_cannot_break_the_header() {
        assert_eq!(
            disposition("plan v2.pdf"),
            "attachment; filename*=UTF-8''plan%20v2.pdf"
        );
        assert_eq!(
            disposition("a\r\nSet-Cookie: x=\"1\";.txt"),
            "attachment; filename*=UTF-8''a%0D%0ASet-Cookie%3A%20x%3D%221%22%3B.txt"
        );
        assert_eq!(disposition("é"), "attachment; filename*=UTF-8''%C3%A9");
    }
}
