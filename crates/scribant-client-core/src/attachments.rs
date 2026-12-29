//! What a message or mail item attaches, as its views show it (decision 0076).
//!
//! A body names its files by id, in `attachments`. Each is shown from the file object this
//! device holds, which sync brings to everyone who can view what attaches it; or, while this
//! device is still uploading it, from the upload, with its progress; or, failing both, as
//! restricted: a file the reader cannot view (spec 4.5), or one not yet arrived.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use scribant_model::{ObjectId, State, builtin};

use crate::error::Result;
use crate::store::LocalStore;
use crate::view::UploadView;

/// One file a message or mail item attaches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentView {
    /// The file's id.
    pub id: String,
    /// Its name; none when it is restricted.
    pub name: Option<String>,
    /// Its media type.
    pub media_type: Option<String>,
    /// Its size in bytes.
    #[ts(type = "number | null")]
    pub size: Option<u64>,
    /// Whether the server made a thumbnail of it.
    pub thumbnail: bool,
    /// An image's width and height, in pixels, when known.
    pub width: Option<u32>,
    /// Its height.
    pub height: Option<u32>,
    /// Whether the reader cannot see it, or it has not arrived.
    pub restricted: bool,
    /// While this device is uploading it: how far along, or why it stopped.
    pub upload: Option<UploadView>,
}

impl AttachmentView {
    pub(crate) fn restricted(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            name: None,
            media_type: None,
            size: None,
            thumbnail: false,
            width: None,
            height: None,
            restricted: true,
            upload: None,
        }
    }
}

/// The ids of the files a body attaches, in order.
pub(crate) fn ids_in(body: &Value) -> Vec<String> {
    body.get("attachments")
        .and_then(Value::as_array)
        .map(|files| {
            files
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// The files a body attaches, not yet looked up: each shown as restricted until
/// [`LocalStore::resolve_attachments`] fills it in.
pub(crate) fn unresolved(body: &Value) -> Vec<AttachmentView> {
    ids_in(body)
        .iter()
        .map(|id| AttachmentView::restricted(id))
        .collect()
}

impl LocalStore {
    /// Fills in attachments [`unresolved`] made, from what this device holds.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub(crate) fn resolve_attachments(&self, shown: &mut Vec<AttachmentView>) -> Result<()> {
        if !shown.is_empty() {
            let ids: Vec<String> = shown.iter().map(|a| a.id.clone()).collect();
            *shown = self.attachments_view(&ids)?;
        }
        Ok(())
    }

    /// The files `ids` names, as this device knows them.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn attachments_view(&self, ids: &[String]) -> Result<Vec<AttachmentView>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let uploads = self.attachment_uploads()?;
        let mut shown = Vec::with_capacity(ids.len());
        for id in ids {
            let Ok(file) = id.parse::<ObjectId>() else {
                shown.push(AttachmentView::restricted(id));
                continue;
            };
            let upload = uploads.get(&file).cloned();
            let held = self
                .object(file)?
                .filter(|o| o.type_ref.name == builtin::file() && o.state == State::Live);
            let view = match (held, upload) {
                (Some(object), upload) => {
                    let body = &object.body;
                    let text = |f: &str| body.get(f).and_then(Value::as_str).map(str::to_owned);
                    let number = |f: &str| body.get(f).and_then(Value::as_u64);
                    AttachmentView {
                        id: id.clone(),
                        name: text("name"),
                        media_type: text("media_type"),
                        size: number("size"),
                        thumbnail: body.get("thumbnail").and_then(Value::as_bool) == Some(true),
                        width: number("width").and_then(|w| u32::try_from(w).ok()),
                        height: number("height").and_then(|h| u32::try_from(h).ok()),
                        restricted: false,
                        upload,
                    }
                }
                (None, Some(upload)) => AttachmentView {
                    id: id.clone(),
                    name: Some(upload.name.clone()),
                    media_type: Some(upload.media_type.clone()),
                    size: Some(upload.size),
                    thumbnail: false,
                    width: None,
                    height: None,
                    restricted: false,
                    upload: Some(upload),
                },
                (None, None) => AttachmentView::restricted(id),
            };
            shown.push(view);
        }
        Ok(shown)
    }
}
