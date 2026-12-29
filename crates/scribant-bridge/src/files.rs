//! What the app can ask about files: those a message or mail attaches (decision 0076). Their
//! content is kept sealed in the device's cache, and leaves it in the clear only when the
//! person opens a file in another app or saves it somewhere.

use std::path::PathBuf;

use base64::Engine as _;
use scribant_client_core::Client;
use scribant_client_core::cache::Rendition;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::protocol::Failure;

/// A request about an account's files, by its `op`.
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Request {
    /// Attaches the file at a path: copied, sealed, into the cache and uploaded. The upload's
    /// `attachment` is the id a message or mail names at once.
    #[serde(rename_all = "camelCase")]
    AttachFile {
        account: String,
        path: String,
        #[serde(default)]
        media_type: Option<String>,
    },
    /// Takes back a file attached to something not yet sent.
    CancelAttachment { account: String, file: String },
    /// Makes a file's content available on this device, downloading it if needed: its name,
    /// media type and size.
    OpenFile { account: String, file: String },
    /// A file's content, or its thumbnail or preview, to show inside the app, as a picture
    /// in a message is: its media type, and its bytes in base64. Nothing is written in the
    /// clear.
    ReadFile {
        account: String,
        file: String,
        #[serde(default)]
        rendition: Shown,
    },
    /// Writes a plain copy of a file's content where the person asked for it: a place they
    /// chose to save it, or a folder of the app's own to open it from.
    ExportFile {
        account: String,
        file: String,
        /// One of its earlier versions; the newest when not given.
        #[serde(default)]
        version: Option<u32>,
        dest: PathBuf,
    },
}

/// The largest file handed to the app whole, to show: 32 MiB.
const SHOWN_AT_MOST: u64 = 32 << 20;

/// Which form of a file to show.
#[derive(Debug, Default, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Shown {
    /// What was uploaded.
    #[default]
    Content,
    /// The small picture of it the server made.
    Thumbnail,
    /// The larger one.
    Preview,
}

impl From<Shown> for Rendition {
    fn from(shown: Shown) -> Self {
        match shown {
            Shown::Content => Self::Content,
            Shown::Thumbnail => Self::Thumbnail,
            Shown::Preview => Self::Preview,
        }
    }
}

/// Whether `op` is one of these.
pub(crate) fn asks(op: &str) -> bool {
    matches!(
        op,
        "attachFile" | "cancelAttachment" | "openFile" | "readFile" | "exportFile"
    )
}

/// Answers one request about files.
pub(crate) async fn answer(client: &Client, request: Value) -> Result<Value, Failure> {
    let request: Request = serde_json::from_value(request)
        .map_err(|error| Failure::not_allowed(format!("not a request: {error}")))?;
    let account = |id: &str| client.account(id).map_err(Failure::from);
    match request {
        Request::AttachFile {
            account: id,
            path,
            media_type,
        } => Ok(json!(
            account(&id)?
                .attach_file(&path, media_type.as_deref())
                .await?
        )),
        Request::CancelAttachment { account: id, file } => {
            account(&id)?.cancel_attachment(&file).await?;
            Ok(Value::Null)
        }
        Request::OpenFile { account: id, file } => Ok(json!(
            account(&id)?
                .open_file(&file, None, Rendition::Content)
                .await?
        )),
        Request::ReadFile {
            account: id,
            file,
            rendition,
        } => {
            let rendition = Rendition::from(rendition);
            let account = account(&id)?;
            let content = account.open_file(&file, None, rendition).await?;
            if content.size > SHOWN_AT_MOST {
                return Err(Failure::not_allowed("too large to show; open it instead"));
            }
            let bytes = account
                .read_file(&file, Some(content.version), rendition, 0..content.size)
                .await?;
            let data = base64::engine::general_purpose::STANDARD.encode(bytes);
            Ok(json!({ "mediaType": content.media_type, "data": data }))
        }
        Request::ExportFile {
            account: id,
            file,
            version,
            dest,
        } => {
            if !dest.is_absolute() {
                return Err(Failure::not_allowed("a copy is written to a whole path"));
            }
            Ok(json!(
                account(&id)?.export_file(&file, version, &dest).await?
            ))
        }
    }
}
