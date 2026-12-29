//! Text and Markdown files edited in Docs' editor (decision 0115, spec 8.4).
//!
//! A `.txt` or `.md` file opens as a document: Markdown formatted, text as a paragraph a line.
//! Each save writes the file back, as Markdown or text, and uploads it as a new version of the
//! same file. The content waits, sealed, in the cache until it is sent: never as a plain file.
//!
//! One person edits at a time. This device remembers the version an edit builds on; a save
//! made after someone else uploaded a newer one is refused and the editor offers to reload.
//! While an edit of this device's is still being sent, a newer one replaces it.

use rusqlite::{OptionalExtension as _, params};
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use uuid::Uuid;
use zeroize::Zeroizing;

use scribant_formats::{markdown, text};
use scribant_model::ObjectId;

use super::{
    CacheEntry, EDITED, LocalUpload, Source, Target, cache_folder, current_version, entry_path,
    open, parse_object, remove_entry_file,
};
use crate::cache::{self, CacheKey, EntryKind, Rendition, Writer};
use crate::client::Account;
use crate::engine::Shared;
use crate::error::{ClientError, Result};
use crate::store::{LocalStore, id_bytes, storage};
use crate::view::{Change, TextFileView, TextFormat, TextSaved, UploadStatus};

/// The largest text file edited as a document: larger ones open in their app.
pub const MAX_TEXT_BYTES: u64 = 4 << 20;

/// How a file named `name`, of `media_type`, is edited as a document, if it is.
#[must_use]
pub fn text_format(name: &str, media_type: &str) -> Option<TextFormat> {
    let media_type = media_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let extension = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(media_type.as_str(), "text/markdown" | "text/x-markdown")
        || matches!(extension.as_str(), "md" | "markdown")
    {
        Some(TextFormat::Markdown)
    } else if media_type == "text/plain" || extension == "txt" {
        Some(TextFormat::Plain)
    } else {
        None
    }
}

fn not_text(reason: impl Into<String>) -> ClientError {
    ClientError::NotAllowed(reason.into())
}

/// A document of a text file's content.
fn as_document(format: TextFormat, content: &str) -> Result<(Value, bool)> {
    match format {
        TextFormat::Markdown => Ok((
            markdown::import(content).map_err(|e| not_text(e.to_string()))?,
            markdown::unkept(content),
        )),
        TextFormat::Plain => Ok((
            text::import(content).map_err(|e| not_text(e.to_string()))?,
            false,
        )),
    }
}

/// A file's content written from a document.
fn as_file(format: TextFormat, doc: &Value) -> Result<Vec<u8>> {
    let (doc, ..) = scribant_model::rich_text::validate_document(doc).map_err(|errors| {
        not_text(
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; "),
        )
    })?;
    let written = match format {
        TextFormat::Markdown => markdown::export(&doc),
        TextFormat::Plain => text::export(&doc),
    };
    Ok(written.into_bytes())
}

/// What this device remembers of a file being edited.
struct Editing {
    /// The version the edit builds on.
    base: u32,
    /// What that version holds, or this device's edit on its way: saving it again makes none.
    sha256: [u8; 32],
    name: String,
    media_type: String,
}

impl LocalStore {
    fn editing(&self, file: ObjectId) -> Result<Option<Editing>> {
        self.conn
            .query_row(
                "SELECT base, name, media_type, sha256 FROM text_edits WHERE file = ?1",
                [id_bytes(file).as_slice()],
                |r| {
                    let sha256: Vec<u8> = r.get(3)?;
                    Ok((
                        Editing {
                            base: r.get(0)?,
                            sha256: [0; 32],
                            name: r.get(1)?,
                            media_type: r.get(2)?,
                        },
                        sha256,
                    ))
                },
            )
            .optional()
            .map_err(storage)?
            .map(|(editing, sha256)| {
                Ok(Editing {
                    sha256: sha256
                        .try_into()
                        .map_err(|_| storage("a SHA-256 that is not 32 bytes"))?,
                    ..editing
                })
            })
            .transpose()
    }

    fn set_editing(&self, file: ObjectId, editing: &Editing) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO text_edits (file, base, name, media_type, sha256) \
                 VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT (file) DO UPDATE SET \
                 base = excluded.base, name = excluded.name, media_type = excluded.media_type, \
                 sha256 = excluded.sha256",
                params![
                    id_bytes(file).as_slice(),
                    editing.base,
                    editing.name,
                    editing.media_type,
                    editing.sha256.as_slice()
                ],
            )
            .map_err(storage)?;
        Ok(())
    }

    /// This device's edits of `file` not yet sent.
    fn edits_of(&self, file: ObjectId) -> Result<Vec<LocalUpload>> {
        Ok(self
            .uploads()?
            .into_iter()
            .filter(|u| u.target == Target::Edit(file))
            .collect())
    }
}

/// An edit of `file`, whose content's SHA-256 is `sha256`, arrived as version `made`: later
/// edits build on it. Called as its upload is removed, in the same call.
pub(super) fn edit_sent(
    store: &mut LocalStore,
    file: ObjectId,
    sha256: [u8; 32],
    made: Option<&scribant_model::Object>,
) -> Result<()> {
    let version = made
        .and_then(|o| o.body.get("file_version"))
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok());
    if let (Some(version), Some(mut editing)) = (version, store.editing(file)?)
        && version > editing.base
    {
        editing.base = version;
        editing.sha256 = sha256;
        store.set_editing(file, &editing)?;
    }
    if let Some(object) = made {
        store.apply_objects(std::slice::from_ref(object), &[])?;
    }
    Ok(())
}

/// Removes the cached edit of `file` once no upload reads it.
pub(super) fn forget_edit(shared: &Shared, file: ObjectId) {
    let kind = EntryKind {
        file,
        version: EDITED,
        rendition: Rendition::Content,
    };
    let removed = shared.with_store(|s| {
        if !s.edits_of(file)?.is_empty() {
            return Ok(None);
        }
        let entry = s.cache_entry(kind)?;
        if entry.is_some() {
            s.remove_cache_entry(kind)?;
        }
        Ok(entry)
    });
    match removed {
        Ok(Some(entry)) => remove_entry_file(shared, &entry.entry),
        Ok(None) => {}
        Err(error) => tracing::warn!(%error, "removing a sent edit from the cache"),
    }
}

/// Reads a cache entry whole.
fn read_entry(shared: &Shared, entry: &CacheEntry) -> Result<Vec<u8>> {
    let key = shared.with_store(|s| s.cache_key())?;
    cache::read(
        &entry_path(shared, &entry.entry),
        &key,
        entry.kind,
        entry.size,
        0..entry.size,
    )
}

/// Seals `bytes` into the cache as the edit of `file`, in a new entry.
fn seal_edit(
    shared: &Shared,
    file: ObjectId,
    name: &str,
    media_type: &str,
    bytes: &[u8],
) -> Result<CacheEntry> {
    let kind = EntryKind {
        file,
        version: EDITED,
        rendition: Rendition::Content,
    };
    let key: Zeroizing<[u8; 32]> =
        shared.with_store(|s| Ok(Zeroizing::new(*s.cache_key()?.bytes())))?;
    let folder = cache_folder(shared);
    std::fs::create_dir_all(&folder).map_err(storage)?;
    let entry = Uuid::now_v7().to_string();
    let path = folder.join(&entry);
    let size = u64::try_from(bytes.len()).map_err(storage)?;
    let sealed = (|| {
        let key = CacheKey::from_slice(key.as_slice())?;
        let mut writer = Writer::open(&path, &key, kind, size)?;
        writer.write(bytes)?;
        writer.finish()
    })();
    let sha256 = match sealed {
        Ok(sha256) => sha256,
        Err(error) => {
            let _ = std::fs::remove_file(&path);
            return Err(error);
        }
    };
    Ok(CacheEntry {
        kind,
        entry,
        name: name.to_owned(),
        media_type: media_type.to_owned(),
        size,
        sha256,
        complete: true,
    })
}

impl Account {
    /// Opens a text or Markdown file for editing as a document (decision 0115): its newest
    /// content, or this device's edit of it not yet sent. Works offline once the file is held.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if it is not a text or Markdown file, is larger than
    /// [`MAX_TEXT_BYTES`], is not UTF-8, or makes a document past the format's limits; as
    /// [`Account::open_file`] otherwise.
    pub async fn open_text_file(&self, file: &str) -> Result<TextFileView> {
        let file = parse_object(file)?;
        self.handle
            .call_async(move |shared| async move {
                let edited = EntryKind {
                    file,
                    version: EDITED,
                    rendition: Rendition::Content,
                };
                let pending = shared.with_store(|s| {
                    Ok(if s.edits_of(file)?.is_empty() {
                        None
                    } else {
                        s.cache_entry(edited)?
                            .filter(|e| e.complete)
                            .zip(s.editing(file)?)
                    })
                })?;
                let (entry, base) = if let Some((entry, editing)) = pending {
                    (entry, editing.base)
                } else {
                    let entry = open(&shared, file, None, Rendition::Content).await?;
                    let base = entry.kind.version;
                    (entry, base)
                };
                let format = text_format(&entry.name, &entry.media_type).ok_or_else(|| {
                    not_text(format!("{} is not a text or Markdown file", entry.name))
                })?;
                if entry.size > MAX_TEXT_BYTES {
                    return Err(not_text(format!(
                        "{} is too large to edit in Docs",
                        entry.name
                    )));
                }
                let bytes = read_entry(&shared, &entry)?;
                let content = String::from_utf8(bytes)
                    .map_err(|_| not_text(format!("{} is not UTF-8 text", entry.name)))?;
                let (content, unkept) =
                    as_document(format, content.trim_start_matches('\u{feff}'))?;
                shared.with_store(|s| {
                    s.set_editing(
                        file,
                        &Editing {
                            base,
                            sha256: entry.sha256,
                            name: entry.name.clone(),
                            media_type: entry.media_type.clone(),
                        },
                    )
                })?;
                Ok(TextFileView {
                    file: file.to_string(),
                    version: base,
                    name: entry.name,
                    format,
                    content,
                    unkept,
                })
            })
            .await
    }

    /// Saves `content`, a document, as a new version of the text or Markdown file opened with
    /// [`Account::open_text_file`], written as Markdown or text. It is uploaded as soon as it
    /// can be, offline too; an edit of it still waiting is replaced. If someone else uploaded a
    /// version since this edit's, nothing is saved, and the answer names theirs.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if the file was not opened for editing on this device or
    /// the document breaks the format's limits.
    pub async fn save_text_file(&self, file: &str, content: Value) -> Result<TextSaved> {
        let file = parse_object(file)?;
        self.handle
            .call_async(move |shared| async move {
                let editing = shared
                    .with_store(|s| s.editing(file))?
                    .ok_or_else(|| not_text("open the file for editing first"))?;
                let format = text_format(&editing.name, &editing.media_type).ok_or_else(|| {
                    not_text(format!("{} is not a text or Markdown file", editing.name))
                })?;
                let bytes = as_file(format, &content)?;
                let sha256: [u8; 32] = Sha256::digest(&bytes).into();
                let pending = shared.with_store(|s| s.edits_of(file))?;
                // What is there already, or on its way, is not saved again.
                let latest = pending.last().map_or(editing.sha256, |u| u.sha256);
                if sha256 == latest {
                    return Ok(TextSaved { newer: None });
                }
                // With none of this device's edits on the way, a version past the one this
                // edit builds on is someone else's.
                if pending.is_empty()
                    && let Some(current) = current_version(&shared, file)?
                    && current > editing.base
                {
                    return Ok(TextSaved {
                        newer: Some(current),
                    });
                }
                let record = seal_edit(&shared, file, &editing.name, &editing.media_type, &bytes)?;
                let upload = LocalUpload {
                    id: Uuid::now_v7(),
                    begun: None,
                    source: std::path::PathBuf::new(),
                    source_at: Source {
                        size: record.size,
                        mtime: 0,
                    },
                    name: editing.name.clone(),
                    media_type: editing.media_type.clone(),
                    sha256,
                    target: Target::Edit(file),
                    sent: 0,
                    status: UploadStatus::Waiting,
                    error: None,
                };
                let replaced = shared.with_store(|s| {
                    let old = s.cache_entry(record.kind)?;
                    for earlier in &pending {
                        s.remove_upload(earlier.id)?;
                    }
                    s.put_cache_entry(&record)?;
                    s.add_upload(&upload)?;
                    Ok(old)
                })?;
                if let Some(old) = replaced {
                    remove_entry_file(&shared, &old.entry);
                }
                shared.wake_uploads();
                shared.changed(Change::Uploads {
                    account: shared.id().to_owned(),
                });
                // Edits replaced on their way are cancelled on the server, or lapse there.
                if let Ok(files) = shared.files_online() {
                    for (server, _) in pending.into_iter().filter_map(|u| u.begun) {
                        let mut request = files.cancel_upload_request();
                        request.get().set_id(server.as_bytes());
                        if let Err(error) = request.send().promise.await {
                            tracing::info!(%error, "cancelling a replaced edit; it lapses instead");
                        }
                    }
                }
                Ok(TextSaved { newer: None })
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_and_markdown_are_known_by_type_or_name() {
        assert_eq!(
            text_format("notes.md", "application/octet-stream"),
            Some(TextFormat::Markdown)
        );
        assert_eq!(
            text_format("README", "text/markdown; charset=utf-8"),
            Some(TextFormat::Markdown)
        );
        assert_eq!(
            text_format("Indigo Mktg.txt", "text/plain"),
            Some(TextFormat::Plain)
        );
        assert_eq!(text_format("data.csv", "text/csv"), None);
        assert_eq!(text_format("report.pdf", "application/pdf"), None);
    }
}
