//! `scribant-blob://` (spec 9.1, decision 0031): how the web view shows a file's content, such
//! as an image or a video, from the encrypted cache, without the bytes passing through a
//! command.
//!
//! A URL names an account, a file, a version (or `current`) and `content`, `thumbnail` or
//! `preview`, an Office file's PDF (decision 0110):
//! `scribant-blob://localhost/<account>/<file>/<version>/<kind>`. The client core downloads the
//! content into the cache if this device does not hold it, and answers ranges, as media
//! elements ask (`@scribant/bridge`'s `blobUrl` makes these URLs).
//!
//! A link preview's image, which the server encoded again and this device keeps, is
//! `scribant-blob://localhost/<account>/link-preview/<key>`, its key the hash of the link
//! (decision 0055; `previewImageUrl` makes these).
//!
//! A remote image in mail from outside, which the server fetches only when asked, is
//! `scribant-blob://localhost/<account>/mail-image/<item>/<hex of its address>` (decision 0100;
//! `mailImageUrl` makes these). Nothing is kept: each request asks the server.

use scribant_client_core::cache::Rendition;
use scribant_client_core::{Client, ClientError};
use tauri::http::{Method, Request, Response, StatusCode};

/// The scheme's name.
pub(crate) const SCHEME: &str = "scribant-blob";

/// What a URL asks for.
#[derive(Debug, PartialEq, Eq)]
struct Wanted<'a> {
    account: &'a str,
    file: &'a str,
    version: Option<u32>,
    rendition: Rendition,
}

/// Reads a URL's path: `/<account>/<file>/<version>/<kind>`.
fn wanted(path: &str) -> Option<Wanted<'_>> {
    let mut parts = path.strip_prefix('/')?.split('/');
    let (account, file, version, kind) =
        (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || account.is_empty() || file.is_empty() {
        return None;
    }
    let version = match version {
        "current" => None,
        v => Some(v.parse().ok().filter(|v| *v > 0)?),
    };
    let rendition = match kind {
        "content" => Rendition::Content,
        "thumbnail" => Rendition::Thumbnail,
        "preview" => Rendition::Preview,
        _ => return None,
    };
    Some(Wanted {
        account,
        file,
        version,
        rendition,
    })
}

fn status(code: StatusCode) -> Response<Vec<u8>> {
    let mut response = Response::new(Vec::new());
    *response.status_mut() = code;
    response
}

/// Reads a link preview image's path: `/<account>/link-preview/<key>`, the key 64 hex digits.
fn preview(path: &str) -> Option<(&str, &str)> {
    let mut parts = path.strip_prefix('/')?.split('/');
    let (account, kind, key) = (parts.next()?, parts.next()?, parts.next()?);
    let hex = key.len() == 64
        && key
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    (parts.next().is_none() && !account.is_empty() && kind == "link-preview" && hex)
        .then_some((account, key))
}

/// Answers a request for a link preview's image.
async fn answer_preview(client: &Client, account: &str, key: &str) -> Response<Vec<u8>> {
    let found = match client.account(account) {
        Ok(account) => account.preview_image(key).await,
        Err(error) => Err(error),
    };
    match found {
        Ok(Some((bytes, media_type))) => {
            let mut response = Response::new(bytes);
            if let Ok(value) = tauri::http::HeaderValue::from_str(&media_type) {
                response
                    .headers_mut()
                    .insert(tauri::http::header::CONTENT_TYPE, value);
            }
            response
        }
        Ok(None) | Err(ClientError::NoAccount) => status(StatusCode::NOT_FOUND),
        Err(error) => {
            tracing::debug!(%error, "a link preview's image could not be read");
            status(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

/// Reads a remote mail image's path: `/<account>/mail-image/<item>/<address in hex>`.
fn mail_image(path: &str) -> Option<(&str, &str, String)> {
    let mut parts = path.strip_prefix('/')?.split('/');
    let (account, kind, item, hex) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || account.is_empty() || item.is_empty() || kind != "mail-image" {
        return None;
    }
    if hex.len() % 2 != 0 || hex.len() > 2 * 2048 {
        return None;
    }
    let bytes = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
        .collect::<Option<Vec<u8>>>()?;
    Some((account, item, String::from_utf8(bytes).ok()?))
}

/// Answers a request for a remote image in mail from outside.
async fn answer_mail_image(
    client: &Client,
    account: &str,
    item: &str,
    url: &str,
) -> Response<Vec<u8>> {
    let found = match client.account(account) {
        Ok(account) => account.mail_image(item, url).await,
        Err(error) => Err(error),
    };
    match found {
        Ok((bytes, media_type)) => {
            let mut response = Response::new(bytes);
            if let Ok(value) = tauri::http::HeaderValue::from_str(&media_type) {
                response
                    .headers_mut()
                    .insert(tauri::http::header::CONTENT_TYPE, value);
            }
            response
        }
        Err(error) => {
            tracing::debug!(%error, "a mail image could not be fetched");
            status(match error {
                ClientError::Network(_) => StatusCode::SERVICE_UNAVAILABLE,
                _ => StatusCode::NOT_FOUND,
            })
        }
    }
}

/// Answers one request.
pub(crate) async fn answer(client: &Client, request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    if request.method() != Method::GET {
        return status(StatusCode::METHOD_NOT_ALLOWED);
    }
    if let Some((account, key)) = preview(request.uri().path()) {
        return answer_preview(client, account, key).await;
    }
    if let Some((account, item, url)) = mail_image(request.uri().path()) {
        return answer_mail_image(client, account, item, &url).await;
    }
    let Some(wanted) = wanted(request.uri().path()) else {
        return status(StatusCode::NOT_FOUND);
    };
    let range = request
        .headers()
        .get(tauri::http::header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let served = match client.account(wanted.account) {
        Ok(account) => {
            account
                .serve_file(wanted.file, wanted.version, wanted.rendition, range)
                .await
        }
        Err(error) => Err(error),
    };
    match served {
        Ok(served) => {
            let mut response = Response::new(served.body);
            *response.status_mut() =
                StatusCode::from_u16(served.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            for (name, value) in served.headers {
                if let Ok(value) = tauri::http::HeaderValue::from_str(&value) {
                    response.headers_mut().insert(name, value);
                }
            }
            response
        }
        Err(error) => {
            tracing::debug!(%error, "a scribant-blob request failed");
            status(match error {
                ClientError::Network(_) => StatusCode::SERVICE_UNAVAILABLE,
                ClientError::NotAllowed(_) => StatusCode::BAD_REQUEST,
                ClientError::Refused(_) | ClientError::NoAccount => StatusCode::NOT_FOUND,
                _ => StatusCode::INTERNAL_SERVER_ERROR,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_images_are_named_by_their_item_and_address_in_hex() {
        let hex = "https://x.example/a.png"
            .bytes()
            .fold(String::new(), |mut hex, b| {
                use std::fmt::Write as _;
                let _ = write!(hex, "{b:02x}");
                hex
            });
        assert_eq!(
            mail_image(&format!("/acc/mail-image/item/{hex}")),
            Some(("acc", "item", "https://x.example/a.png".to_owned()))
        );
        for bad in [
            "/acc/mail-image/item/6",
            "/acc/mail-image/item/zz",
            "/acc/mail-image//6162",
            "/acc/link-preview/item/6162",
            "/acc/mail-image/item/6162/more",
        ] {
            assert_eq!(mail_image(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn urls_name_an_account_a_file_a_version_and_a_kind() {
        assert_eq!(
            wanted("/acc/file/current/content"),
            Some(Wanted {
                account: "acc",
                file: "file",
                version: None,
                rendition: Rendition::Content
            })
        );
        assert_eq!(
            wanted("/acc/file/3/thumbnail").map(|w| (w.version, w.rendition)),
            Some((Some(3), Rendition::Thumbnail))
        );
        assert_eq!(
            wanted("/acc/file/2/preview").map(|w| (w.version, w.rendition)),
            Some((Some(2), Rendition::Preview))
        );
        for bad in [
            "",
            "/",
            "/acc/file/current",
            "/acc/file/0/content",
            "/acc/file/x/content",
            "/acc/file/1/pdf",
            "/acc/file/1/content/more",
            "//file/1/content",
        ] {
            assert_eq!(wanted(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn preview_images_are_named_by_the_hash_of_their_link() {
        let key = "0123456789abcdef".repeat(4);
        assert_eq!(
            preview(&format!("/acc/link-preview/{key}")),
            Some(("acc", key.as_str()))
        );
        for bad in [
            format!("/acc/link-preview/{}", key.to_uppercase()),
            format!("/acc/link-preview/{}", &key[1..]),
            format!("/acc/link-preview/{key}/more"),
            format!("//link-preview/{key}"),
            format!("/acc/preview/{key}"),
            "/acc/link-preview/../../etc".to_owned(),
        ] {
            assert_eq!(preview(&bad), None, "{bad:?}");
        }
    }
}
