//! Files on this device (spec 5.9, 5.11, decision 0031): uploads that survive a dropped
//! connection or a restart, and downloads into the encrypted cache.
//!
//! **Uploads.** Choosing a file hashes it and records the upload in the local database. While
//! signed in, the engine sends uploads one at a time: it begins each with the server, which
//! issues a ticket, kept in the encrypted database; sends the parts the server does not have
//! yet, each over HTTPS; and finishes it, which makes the file or its new version, which then
//! arrives by sync. After a drop it asks the server which parts arrived and sends the rest. A
//! ticket that has lapsed is replaced by beginning again. The source file is read in place: if
//! it changes before the upload finishes, the upload stops and says so.
//!
//! **Downloads.** Opening a file's content fetches it with a download ticket into the cache
//! ([`crate::cache`]), resuming after the whole segments a cut-off download left, and checks
//! its SHA-256 against the server's before it is used. The cache holds at most
//! [`CACHE_LIMIT`] bytes; the entries used least recently go first.

use std::collections::{HashMap, HashSet};
use std::io::{Read as _, Seek as _, SeekFrom};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, UNIX_EPOCH};

use http_body_util::BodyExt as _;
use hyper::body::Bytes;
use rusqlite::{OptionalExtension as _, params};
use scribant_model::{Object, ObjectId, builtin};
use scribant_proto::convert;
use scribant_proto::range::{Requested, requested};
use scribant_proto::scribant_capnp::files as files_capnp;
use scribant_proto::scribant_capnp::upload as upload_capnp;
use sha2::{Digest as _, Sha256};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::cache::{self, CacheKey, EntryKind, Rendition, Writer};
use crate::client::Account;
use crate::connection::Endpoint;
use crate::engine::Shared;
use crate::error::{ClientError, Result};
use crate::store::{LocalStore, id_bytes, id_from, int, storage, uint};
use crate::transfer::{self, Got, Put};
use crate::view::{Change, FileContentView, UploadStatus, UploadView};

mod text;

pub use text::{MAX_TEXT_BYTES, text_format};
use text::{edit_sent, forget_edit};

/// The most the cache holds before it removes what was used least recently.
pub const CACHE_LIMIT: u64 = 2 * 1024 * 1024 * 1024;

/// A cut-off download not resumed for this long is removed.
const STALE_PARTIAL: Duration = Duration::from_hours(24);

/// The most a `scribant-blob://` answer holds; larger content is served in ranges.
pub const MAX_ANSWER: u64 = 8 * 1024 * 1024;

/// The folder inside an account's folder that holds the cache.
const CACHE_FOLDER: &str = "cache";

/// How long to wait before trying an upload again after the network failed.
const UPLOAD_RETRY: Duration = Duration::from_secs(5);

fn now_micros() -> i64 {
    convert::micros(time::OffsetDateTime::now_utc())
}

/// What an upload makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    NewFile(ObjectId),
    NewVersion(ObjectId),
    /// A new file with the id the client chose for it, so that what names it may do so
    /// before it arrives: one to attach, in the org's Attachments container, which the server
    /// names when the upload begins (decision 0076), or one in `parent`, as an image of a
    /// document imported (decision 0111). Its content is copied into the cache first.
    Chosen {
        parent: Option<ObjectId>,
        file: ObjectId,
    },
    /// A new version of a text file edited in Docs (decision 0115): its content, written on
    /// this device, waits in the cache as version [`EDITED`] until it is sent.
    Edit(ObjectId),
}

/// A new file's first version, as the server numbers it.
const FIRST_VERSION: u32 = 1;

/// Where the cache holds an edit of a file waiting to be uploaded: a number the server never
/// gives a version.
pub(crate) const EDITED: u32 = 0;

/// The source file as it was when chosen: if it changes, the upload stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Source {
    size: u64,
    mtime: i64,
}

fn source_of(path: &Path) -> Result<Source> {
    let meta = std::fs::metadata(path)
        .map_err(|e| ClientError::NotAllowed(format!("{} cannot be read: {e}", path.display())))?;
    if !meta.is_file() {
        return Err(ClientError::NotAllowed(format!(
            "{} is not a file",
            path.display()
        )));
    }
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_nanos()).ok())
        .unwrap_or(0);
    Ok(Source {
        size: meta.len(),
        mtime,
    })
}

/// An upload as this device keeps it.
#[derive(Clone)]
struct LocalUpload {
    id: Uuid,
    /// The server's upload and its ticket, once begun.
    begun: Option<(Uuid, Zeroizing<String>)>,
    source: PathBuf,
    source_at: Source,
    name: String,
    media_type: String,
    sha256: [u8; 32],
    target: Target,
    sent: u64,
    status: UploadStatus,
    error: Option<String>,
}

impl LocalUpload {
    fn view(&self) -> UploadView {
        UploadView {
            id: self.id.to_string(),
            name: self.name.clone(),
            media_type: self.media_type.clone(),
            size: self.source_at.size,
            sent: self.sent,
            parent: match self.target {
                Target::NewFile(p)
                | Target::Chosen {
                    parent: Some(p), ..
                } => Some(p.to_string()),
                Target::NewVersion(_) | Target::Edit(_) | Target::Chosen { parent: None, .. } => {
                    None
                }
            },
            file: match self.target {
                Target::NewVersion(f) | Target::Edit(f) => Some(f.to_string()),
                Target::NewFile(_) | Target::Chosen { .. } => None,
            },
            attachment: match self.target {
                Target::Chosen { file: f, .. } => Some(f.to_string()),
                Target::NewFile(_) | Target::NewVersion(_) | Target::Edit(_) => None,
            },
            status: self.status,
            error: self.error.clone(),
        }
    }
}

fn status_from(name: &str) -> Result<UploadStatus> {
    match name {
        "waiting" => Ok(UploadStatus::Waiting),
        "sending" => Ok(UploadStatus::Sending),
        "failed" => Ok(UploadStatus::Failed),
        other => Err(storage(format!("an upload in state {other:?}"))),
    }
}

const UPLOAD_COLUMNS: &str = "id, upload, ticket, source, source_size, source_mtime, name, \
                              media_type, sha256, parent, file, sent, state, error, new_file, edit";

fn upload_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<LocalUpload> {
    let bad = |e: ClientError| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Blob, Box::new(e))
    };
    let id: Vec<u8> = row.get(0)?;
    let upload: Option<Vec<u8>> = row.get(1)?;
    let ticket: Option<String> = row.get(2)?;
    let parent: Option<Vec<u8>> = row.get(9)?;
    let file: Option<Vec<u8>> = row.get(10)?;
    let sha256: Vec<u8> = row.get(8)?;
    let status: String = row.get(12)?;
    let new_file: Option<Vec<u8>> = row.get(14)?;
    let edit: bool = row.get(15)?;
    let uuid = |b: &[u8]| Uuid::from_slice(b).map_err(|e| bad(storage(e)));
    Ok(LocalUpload {
        id: uuid(&id)?,
        begun: match (upload, ticket) {
            (Some(u), Some(t)) => Some((uuid(&u)?, Zeroizing::new(t))),
            _ => None,
        },
        source: PathBuf::from(row.get::<_, String>(3)?),
        source_at: Source {
            size: uint(row.get(4)?).map_err(bad)?,
            mtime: row.get(5)?,
        },
        name: row.get(6)?,
        media_type: row.get(7)?,
        sha256: sha256
            .try_into()
            .map_err(|_| bad(storage("a SHA-256 that is not 32 bytes")))?,
        target: match (parent, file, new_file) {
            (Some(p), None, None) => Target::NewFile(id_from(&p).map_err(bad)?),
            (None, Some(f), None) if edit => Target::Edit(id_from(&f).map_err(bad)?),
            (None, Some(f), None) => Target::NewVersion(id_from(&f).map_err(bad)?),
            (parent, None, Some(n)) => Target::Chosen {
                parent: parent.map(|p| id_from(&p)).transpose().map_err(bad)?,
                file: id_from(&n).map_err(bad)?,
            },
            _ => return Err(bad(storage("an upload with no one target"))),
        },
        sent: uint(row.get(11)?).map_err(bad)?,
        status: status_from(&status).map_err(bad)?,
        error: row.get(13)?,
    })
}

/// One cache entry, as the database indexes it.
#[derive(Debug, Clone)]
struct CacheEntry {
    kind: EntryKind,
    entry: String,
    name: String,
    media_type: String,
    size: u64,
    sha256: [u8; 32],
    complete: bool,
}

impl CacheEntry {
    fn view(&self) -> FileContentView {
        FileContentView {
            file: self.kind.file.to_string(),
            version: self.kind.version,
            thumbnail: self.kind.rendition == Rendition::Thumbnail,
            name: self.name.clone(),
            media_type: self.media_type.clone(),
            size: self.size,
        }
    }
}

fn cache_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CacheEntry> {
    let bad = |e: ClientError| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Blob, Box::new(e))
    };
    let file: Vec<u8> = row.get(0)?;
    let sha256: Vec<u8> = row.get(7)?;
    Ok(CacheEntry {
        kind: EntryKind {
            file: id_from(&file).map_err(bad)?,
            version: row.get(1)?,
            rendition: Rendition::from_code(row.get(2)?)
                .ok_or_else(|| bad(storage("a cache entry of no rendition")))?,
        },
        entry: row.get(3)?,
        name: row.get(4)?,
        media_type: row.get(5)?,
        size: uint(row.get(6)?).map_err(bad)?,
        sha256: sha256
            .try_into()
            .map_err(|_| bad(storage("a SHA-256 that is not 32 bytes")))?,
        complete: row.get(8)?,
    })
}

/// The cache's columns. `thumbnail` holds the entry's [`Rendition`] as its code: 0 and 1 are
/// the content and thumbnail it held as a flag, and 2 the preview (decision 0110).
const CACHE_COLUMNS: &str =
    "file, version, thumbnail, entry, name, media_type, size, sha256, complete";

impl LocalStore {
    // -- Uploads ------------------------------------------------------------------------

    fn add_upload(&self, upload: &LocalUpload) -> Result<()> {
        let (parent, file, new_file) = match upload.target {
            Target::NewFile(p) => (Some(id_bytes(p)), None, None),
            Target::NewVersion(f) | Target::Edit(f) => (None, Some(id_bytes(f)), None),
            Target::Chosen { parent, file } => (parent.map(id_bytes), None, Some(id_bytes(file))),
        };
        let edit = matches!(upload.target, Target::Edit(_));
        self.conn
            .execute(
                "INSERT INTO uploads (id, upload, ticket, expires_at, source, source_size, \
                 source_mtime, name, media_type, sha256, parent, file, new_file, sent, state, \
                 error, created_at, edit) \
                 VALUES (?1, NULL, NULL, NULL, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?11, 0, 'waiting', \
                 NULL, ?10, ?12)",
                params![
                    upload.id.as_bytes(),
                    upload.source.to_string_lossy(),
                    int(upload.source_at.size)?,
                    upload.source_at.mtime,
                    upload.name,
                    upload.media_type,
                    upload.sha256.as_slice(),
                    parent.as_ref().map(<[u8; 16]>::as_slice),
                    file.as_ref().map(<[u8; 16]>::as_slice),
                    now_micros(),
                    new_file.as_ref().map(<[u8; 16]>::as_slice),
                    edit,
                ],
            )
            .map_err(storage)?;
        Ok(())
    }

    fn uploads(&self) -> Result<Vec<LocalUpload>> {
        let mut statement = self
            .conn
            .prepare(&format!(
                "SELECT {UPLOAD_COLUMNS} FROM uploads ORDER BY created_at, id"
            ))
            .map_err(storage)?;
        statement
            .query_map([], upload_row)
            .map_err(storage)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(storage)
    }

    /// The uploads not yet finished, oldest first.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn uploads_view(&self) -> Result<Vec<UploadView>> {
        Ok(self.uploads()?.iter().map(LocalUpload::view).collect())
    }

    fn upload(&self, id: Uuid) -> Result<Option<LocalUpload>> {
        self.conn
            .query_row(
                &format!("SELECT {UPLOAD_COLUMNS} FROM uploads WHERE id = ?1"),
                [id.as_bytes()],
                upload_row,
            )
            .optional()
            .map_err(storage)
    }

    /// The oldest upload that may go. One into a place made on this device waits until the
    /// server has answered the place's creation: sent first, it would be refused, as the
    /// server knows no such place.
    fn next_upload(&self) -> Result<Option<LocalUpload>> {
        self.conn
            .query_row(
                &format!(
                    "SELECT {UPLOAD_COLUMNS} FROM uploads WHERE state <> 'failed' \
                     AND NOT EXISTS (SELECT 1 FROM outbox o WHERE o.object = uploads.parent \
                     AND o.outcome IS NULL AND json_extract(o.mutation, '$.op.kind') = 'create') \
                     ORDER BY created_at, id LIMIT 1"
                ),
                [],
                upload_row,
            )
            .optional()
            .map_err(storage)
    }

    fn upload_begun(&self, id: Uuid, upload: Uuid, ticket: &str, expires_at: i64) -> Result<()> {
        self.conn
            .execute(
                "UPDATE uploads SET upload = ?2, ticket = ?3, expires_at = ?4, sent = 0, \
                 state = 'sending', error = NULL WHERE id = ?1",
                params![id.as_bytes(), upload.as_bytes(), ticket, expires_at],
            )
            .map_err(storage)?;
        Ok(())
    }

    fn upload_sent(&self, id: Uuid, sent: u64) -> Result<()> {
        self.conn
            .execute(
                "UPDATE uploads SET sent = ?2 WHERE id = ?1",
                params![id.as_bytes(), int(sent)?],
            )
            .map_err(storage)?;
        Ok(())
    }

    /// Forgets an upload's ticket, to begin it again.
    fn upload_restart(&self, id: Uuid) -> Result<()> {
        self.conn
            .execute(
                "UPDATE uploads SET upload = NULL, ticket = NULL, expires_at = NULL, sent = 0, \
                 state = 'waiting', error = NULL WHERE id = ?1",
                [id.as_bytes()],
            )
            .map_err(storage)?;
        Ok(())
    }

    fn upload_failed(&self, id: Uuid, reason: &str) -> Result<()> {
        self.conn
            .execute(
                "UPDATE uploads SET upload = NULL, ticket = NULL, expires_at = NULL, \
                 state = 'failed', error = ?2 WHERE id = ?1",
                params![id.as_bytes(), reason],
            )
            .map_err(storage)?;
        Ok(())
    }

    /// Whether this device is still uploading `file` to attach it.
    fn attaching(&self, file: ObjectId) -> Result<bool> {
        self.conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM uploads WHERE new_file = ?1)",
                [id_bytes(file).as_slice()],
                |r| r.get(0),
            )
            .map_err(storage)
    }

    /// The uploads of files to attach, by the id each file will have.
    pub(crate) fn attachment_uploads(&self) -> Result<HashMap<ObjectId, UploadView>> {
        Ok(self
            .uploads()?
            .into_iter()
            .filter_map(|u| match u.target {
                Target::Chosen { file, .. } => Some((file, u.view())),
                Target::NewFile(_) | Target::NewVersion(_) | Target::Edit(_) => None,
            })
            .collect())
    }

    fn remove_upload(&self, id: Uuid) -> Result<bool> {
        let removed = self
            .conn
            .execute("DELETE FROM uploads WHERE id = ?1", [id.as_bytes()])
            .map_err(storage)?;
        Ok(removed > 0)
    }

    // -- The cache ----------------------------------------------------------------------

    /// The account's cache key, made the first time it is needed.
    fn cache_key(&self) -> Result<CacheKey> {
        let stored: Option<Vec<u8>> = self
            .conn
            .query_row("SELECT key FROM cache_key WHERE id = 1", [], |r| r.get(0))
            .optional()
            .map_err(storage)?;
        if let Some(bytes) = stored {
            let bytes = Zeroizing::new(bytes);
            return CacheKey::from_slice(&bytes);
        }
        let key = CacheKey::generate()?;
        self.conn
            .execute(
                "INSERT INTO cache_key (id, key) VALUES (1, ?1)",
                [key.bytes().as_slice()],
            )
            .map_err(storage)?;
        Ok(key)
    }

    fn cache_entry(&self, kind: EntryKind) -> Result<Option<CacheEntry>> {
        self.conn
            .query_row(
                &format!(
                    "SELECT {CACHE_COLUMNS} FROM cache_entries \
                     WHERE file = ?1 AND version = ?2 AND thumbnail = ?3"
                ),
                params![
                    id_bytes(kind.file).as_slice(),
                    kind.version,
                    kind.rendition.code()
                ],
                cache_row,
            )
            .optional()
            .map_err(storage)
    }

    fn put_cache_entry(&self, entry: &CacheEntry) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO cache_entries (file, version, thumbnail, entry, name, media_type, \
                 size, sha256, complete, used_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) \
                 ON CONFLICT (file, version, thumbnail) DO UPDATE SET entry = excluded.entry, \
                 name = excluded.name, media_type = excluded.media_type, size = excluded.size, \
                 sha256 = excluded.sha256, complete = excluded.complete, used_at = excluded.used_at",
                params![
                    id_bytes(entry.kind.file).as_slice(),
                    entry.kind.version,
                    entry.kind.rendition.code(),
                    entry.entry,
                    entry.name,
                    entry.media_type,
                    int(entry.size)?,
                    entry.sha256.as_slice(),
                    entry.complete,
                    now_micros(),
                ],
            )
            .map_err(storage)?;
        Ok(())
    }

    fn touch_cache_entry(&self, kind: EntryKind) -> Result<()> {
        self.conn
            .execute(
                "UPDATE cache_entries SET used_at = ?4 \
                 WHERE file = ?1 AND version = ?2 AND thumbnail = ?3",
                params![
                    id_bytes(kind.file).as_slice(),
                    kind.version,
                    kind.rendition.code(),
                    now_micros()
                ],
            )
            .map_err(storage)?;
        Ok(())
    }

    /// The cache's files left on the disk for files this device no longer holds, to remove.
    pub(crate) fn cache_gone(&self) -> Result<Vec<String>> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT entry FROM cache_gone")
            .map_err(storage)?;
        statement
            .query_map([], |row| row.get(0))
            .map_err(storage)?
            .collect::<rusqlite::Result<Vec<String>>>()
            .map_err(storage)
    }

    /// Forgets a cache file that has been removed from the disk.
    pub(crate) fn cache_gone_removed(&self, entry: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM cache_gone WHERE entry = ?1", [entry])
            .map_err(storage)?;
        Ok(())
    }

    fn remove_cache_entry(&self, kind: EntryKind) -> Result<()> {
        self.conn
            .execute(
                "DELETE FROM cache_entries WHERE file = ?1 AND version = ?2 AND thumbnail = ?3",
                params![
                    id_bytes(kind.file).as_slice(),
                    kind.version,
                    kind.rendition.code()
                ],
            )
            .map_err(storage)?;
        Ok(())
    }

    /// The entries to remove so that the cache holds at most `limit` bytes, keeping `keep`:
    /// complete ones used least recently first, and cut-off downloads left too long.
    fn cache_to_evict(&self, limit: u64, keep: EntryKind) -> Result<Vec<CacheEntry>> {
        let stale = now_micros() - i64::try_from(STALE_PARTIAL.as_micros()).map_err(storage)?;
        let mut statement = self
            .conn
            .prepare(&format!(
                "SELECT {CACHE_COLUMNS}, used_at FROM cache_entries ORDER BY used_at DESC"
            ))
            .map_err(storage)?;
        let rows = statement
            .query_map([], |row| Ok((cache_row(row)?, row.get::<_, i64>(9)?)))
            .map_err(storage)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(storage)?;
        // A file to attach, or an edit, is held until it is uploaded: its upload reads it from
        // here.
        let mut attaching: HashSet<ObjectId> = HashSet::new();
        let mut edited: HashSet<ObjectId> = HashSet::new();
        for upload in self.uploads()? {
            match upload.target {
                Target::Chosen { file, .. } => {
                    attaching.insert(file);
                }
                Target::Edit(file) => {
                    edited.insert(file);
                }
                Target::NewFile(_) | Target::NewVersion(_) => {}
            }
        }
        let mut held = 0u64;
        let mut evict = Vec::new();
        for (entry, used_at) in rows {
            let uploading = attaching.contains(&entry.kind.file)
                || (entry.kind.version == EDITED && edited.contains(&entry.kind.file));
            if uploading || entry.kind == keep {
                held = held.saturating_add(entry.size);
            } else if !entry.complete {
                if used_at < stale {
                    evict.push(entry);
                }
            } else if held.saturating_add(entry.size) > limit {
                evict.push(entry);
            } else {
                held += entry.size;
            }
        }
        Ok(evict)
    }
}

/// A media type from a file name's extension, for files the caller does not name one for.
#[must_use]
pub fn media_type_for(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "txt" => "text/plain",
        "md" => "text/markdown",
        "csv" => "text/csv",
        "json" => "application/json",
        "zip" => "application/zip",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "application/octet-stream",
    }
}

/// Hashes the file at `path`, off the caller's thread.
async fn hash_file(path: PathBuf) -> Result<[u8; 32]> {
    tokio::task::spawn_blocking(move || {
        let mut file = std::fs::File::open(&path).map_err(|e| {
            ClientError::NotAllowed(format!("{} cannot be read: {e}", path.display()))
        })?;
        let mut hash = Sha256::new();
        let mut buffer = vec![0u8; 1024 * 1024];
        loop {
            let n = file.read(&mut buffer).map_err(storage)?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
        }
        Ok(hash.finalize().into())
    })
    .await
    .map_err(|e| storage(format!("hashing a file: {e}")))?
}

/// Reads part `part` of `size` bytes from `path`, in parts of `part_size`.
async fn read_part(path: PathBuf, part: u32, part_size: u64, size: u64) -> Result<Bytes> {
    tokio::task::spawn_blocking(move || {
        let start = u64::from(part) * part_size;
        let len = usize::try_from(part_size.min(size.saturating_sub(start))).map_err(storage)?;
        let mut file = std::fs::File::open(&path).map_err(storage)?;
        file.seek(SeekFrom::Start(start)).map_err(storage)?;
        let mut buffer = vec![0u8; len];
        file.read_exact(&mut buffer).map_err(storage)?;
        Ok(Bytes::from(buffer))
    })
    .await
    .map_err(|e| storage(format!("reading a part: {e}")))?
}

/// Reads part `part` of an upload's content: from the cache for a file to attach, which holds
/// it as it was attached, or for an edit; otherwise from its source.
async fn read_source_part(
    shared: &Shared,
    upload: &LocalUpload,
    part: u32,
    part_size: u64,
) -> Result<Bytes> {
    let size = upload.source_at.size;
    let (file, version) = match upload.target {
        Target::Chosen { file, .. } => (file, FIRST_VERSION),
        Target::Edit(file) => (file, EDITED),
        Target::NewFile(_) | Target::NewVersion(_) => {
            return read_part(upload.source.clone(), part, part_size, size).await;
        }
    };
    let kind = EntryKind {
        file,
        version,
        rendition: Rendition::Content,
    };
    let (key, entry) = shared.with_store(|s| Ok((s.cache_key()?, s.cache_entry(kind)?)))?;
    let entry = entry
        .filter(|e| e.complete)
        .ok_or_else(|| ClientError::NotAllowed(format!("{} is no longer held", upload.name)))?;
    let path = entry_path(shared, &entry.entry);
    let start = u64::from(part) * part_size;
    let range = start..part_size.saturating_add(start).min(size);
    tokio::task::spawn_blocking(move || {
        cache::read(&path, &key, kind, size, range).map(Bytes::from)
    })
    .await
    .map_err(|e| storage(format!("reading a part: {e}")))?
}

/// How one step of an upload ended.
enum Step {
    /// Done: the file or its version exists, as the server now has it.
    Finished(Option<Box<Object>>),
    /// Go round again: the upload was begun again, or more parts are needed.
    Again,
    /// It cannot go on: tell the user.
    Failed(String),
    /// The network failed: try again later.
    Retry(String),
}

fn step_error(error: ClientError) -> Step {
    match error {
        ClientError::Refused(reason) | ClientError::NotAllowed(reason) => Step::Failed(reason),
        // Trying again does not help until the server is updated; the person can try again then.
        unsupported @ ClientError::Unsupported(_) => Step::Failed(unsupported.to_string()),
        other => Step::Retry(other.to_string()),
    }
}

/// The part size and arrived parts of an upload, as the server says.
struct ServerUpload {
    part_size: u64,
    parts: Vec<u32>,
    expires_at: i64,
}

fn read_server_upload(r: upload_capnp::Reader<'_>) -> Result<(Uuid, ServerUpload)> {
    let id = convert::uuid(r.get_id()?).map_err(|e| ClientError::Protocol(e.to_string()))?;
    let part_size = r.get_part_size();
    if part_size == 0 {
        return Err(ClientError::Protocol("an upload with no part size".into()));
    }
    Ok((
        id,
        ServerUpload {
            part_size,
            parts: r.get_parts()?.iter().collect(),
            expires_at: r.get_expires_at(),
        },
    ))
}

/// The org's Attachments container, which the server makes the first time it is asked for
/// (decision 0076).
pub(crate) async fn attachments_container(files: &files_capnp::Client) -> Result<ObjectId> {
    let response = files.attachments_request().send().promise.await?;
    convert::uuid(response.get()?.get_container()?.get_id()?)
        .map(ObjectId::from_uuid)
        .map_err(|e| ClientError::Protocol(e.to_string()))
}

async fn begin(
    files: &files_capnp::Client,
    upload: &LocalUpload,
) -> Result<(Uuid, String, ServerUpload)> {
    let container = match upload.target {
        Target::Chosen { parent: None, .. } => attachments_container(files).await?,
        Target::Chosen {
            parent: Some(parent),
            ..
        }
        | Target::NewFile(parent) => parent,
        Target::NewVersion(file) | Target::Edit(file) => file,
    };
    let mut request = files.begin_upload_request();
    {
        let mut r = request.get();
        match upload.target {
            Target::NewFile(parent) => r.set_parent(parent.as_uuid().as_bytes()),
            Target::NewVersion(file) | Target::Edit(file) => r.set_file(file.as_uuid().as_bytes()),
            Target::Chosen { file, .. } => {
                r.set_parent(container.as_uuid().as_bytes());
                r.set_new_file(file.as_uuid().as_bytes());
            }
        }
        r.set_name(&upload.name);
        r.set_media_type(&upload.media_type);
        r.set_size(upload.source_at.size);
        r.set_sha256(&upload.sha256);
    }
    let response = request.send().promise.await?;
    let r = response.get()?;
    let ticket = r
        .get_ticket()?
        .to_str()
        .map_err(|e| ClientError::Protocol(e.to_string()))?
        .to_owned();
    let (id, server) = read_server_upload(r.get_upload()?)?;
    Ok((id, ticket, server))
}

async fn server_upload(files: &files_capnp::Client, id: Uuid) -> Result<ServerUpload> {
    let mut request = files.upload_request();
    request.get().set_id(id.as_bytes());
    let response = request.send().promise.await?;
    Ok(read_server_upload(response.get()?.get_upload()?)?.1)
}

/// Takes one upload one step further.
async fn advance(
    shared: &Rc<Shared>,
    endpoint: &Endpoint,
    files: &files_capnp::Client,
    upload: &LocalUpload,
) -> Step {
    // A file to attach, or an edit, is read from the cache, where it was put; any other is read
    // in place, and stops if it changed.
    let unchanged = matches!(upload.target, Target::Chosen { .. } | Target::Edit(_))
        || match source_of(&upload.source) {
            Ok(now) => now == upload.source_at,
            Err(_) => false,
        };
    if !unchanged {
        return Step::Failed(format!(
            "{} has changed or gone since it was chosen",
            upload.source.display()
        ));
    }
    let (server_id, ticket, server) = match &upload.begun {
        None => match begin(files, upload).await {
            Ok((id, ticket, server)) => {
                if let Err(error) =
                    shared.with_store(|s| s.upload_begun(upload.id, id, &ticket, server.expires_at))
                {
                    return Step::Retry(error.to_string());
                }
                shared.changed(Change::Uploads {
                    account: shared.id().to_owned(),
                });
                (id, Zeroizing::new(ticket), server)
            }
            Err(error) => return step_error(error),
        },
        Some((id, ticket)) => match server_upload(files, *id).await {
            Ok(server) => (*id, ticket.clone(), server),
            // The server no longer has it for this user: it lapsed, or was cancelled
            // elsewhere. Beginning again checks everything again.
            Err(ClientError::Refused(_)) => {
                return match shared.with_store(|s| s.upload_restart(upload.id)) {
                    Ok(()) => Step::Again,
                    Err(error) => Step::Retry(error.to_string()),
                };
            }
            Err(error) => return Step::Retry(error.to_string()),
        },
    };
    let size = upload.source_at.size;
    let count = u32::try_from(size.div_ceil(server.part_size).max(1)).unwrap_or(u32::MAX);
    let mut arrived = server.parts.clone();
    let sent_of = |arrived: &[u32]| {
        arrived
            .iter()
            .map(|p| {
                server
                    .part_size
                    .min(size.saturating_sub(u64::from(*p) * server.part_size))
            })
            .sum::<u64>()
    };
    for part in (0..count).filter(|p| !server.parts.contains(p)) {
        let body = match read_source_part(shared, upload, part, server.part_size).await {
            Ok(body) => body,
            Err(error) => return Step::Failed(error.to_string()),
        };
        match transfer::put_part(endpoint, &ticket, part, body).await {
            Ok(Put::Stored) => {
                arrived.push(part);
                let sent = sent_of(&arrived);
                if let Err(error) = shared.with_store(|s| s.upload_sent(upload.id, sent)) {
                    return Step::Retry(error.to_string());
                }
                shared.changed(Change::Uploads {
                    account: shared.id().to_owned(),
                });
            }
            Ok(Put::TicketGone) => {
                return match shared.with_store(|s| s.upload_restart(upload.id)) {
                    Ok(()) => Step::Again,
                    Err(error) => Step::Retry(error.to_string()),
                };
            }
            Ok(Put::Refused(reason)) => return Step::Failed(reason),
            Err(error) => return Step::Retry(error.to_string()),
        }
    }
    let mut request = files.finish_upload_request();
    request.get().set_id(server_id.as_bytes());
    match request.send().promise.await {
        Ok(response) => {
            // The file as it is now, so that an edit knows the version it made.
            let made = shared.record().ok().and_then(|record| {
                let r = response.get().ok()?;
                convert::read_object(record.org, r.get_file().ok()?)
                    .ok()
                    .map(Box::new)
            });
            Step::Finished(made)
        }
        Err(error) => match ClientError::from(error) {
            // Parts may have gone missing, if the upload was begun again on the server's side.
            ClientError::Refused(reason) if reason.contains("missing") => Step::Again,
            other => step_error(other),
        },
    }
}

/// Lets go of a finished upload. The file as the server now has it is held first: until it
/// came with the next sync, neither the upload nor the file would say what was attached, and
/// it would be shown as one the reader may not see.
fn upload_sent(store: &mut LocalStore, upload: &LocalUpload, made: Option<&Object>) -> Result<()> {
    if let Target::Edit(file) = upload.target {
        edit_sent(store, file, upload.sha256, made)?;
    }
    if let Some(object) = made {
        store.apply_objects(std::slice::from_ref(object), &[])?;
    }
    store.remove_upload(upload.id)?;
    Ok(())
}

/// Sends uploads, one at a time, while signed in. Runs until the session ends.
pub(crate) async fn send_uploads(
    shared: Rc<Shared>,
    endpoint: Endpoint,
    files: files_capnp::Client,
) {
    loop {
        let next = match shared.with_store(|s| s.next_upload()) {
            Ok(next) => next,
            Err(error) => {
                tracing::warn!(%error, "reading the uploads");
                tokio::time::sleep(UPLOAD_RETRY).await;
                continue;
            }
        };
        let Some(upload) = next else {
            shared.uploads_woken().await;
            continue;
        };
        let step = advance(&shared, &endpoint, &files, &upload).await;
        let recorded = match &step {
            Step::Finished(made) => {
                tracing::info!(upload = %upload.id, "upload finished");
                let removed = shared.with_store(|s| upload_sent(s, &upload, made.as_deref()));
                if made.is_some() {
                    shared.changed(Change::Objects {
                        account: shared.id().to_owned(),
                    });
                }
                if let Target::Edit(file) = upload.target {
                    forget_edit(shared.as_ref(), file);
                }
                // What named the file may go now (decision 0076).
                if matches!(upload.target, Target::Chosen { .. }) {
                    shared.wake_outbox();
                }
                removed
            }
            Step::Failed(reason) => {
                tracing::warn!(upload = %upload.id, %reason, "upload stopped");
                shared.with_store(|s| s.upload_failed(upload.id, reason))
            }
            Step::Again | Step::Retry(_) => Ok(()),
        };
        if let Err(error) = recorded {
            tracing::warn!(%error, "recording an upload");
        }
        shared.changed(Change::Uploads {
            account: shared.id().to_owned(),
        });
        if let Step::Retry(reason) = step {
            tracing::info!(upload = %upload.id, %reason, "upload interrupted; trying again");
            tokio::time::sleep(UPLOAD_RETRY).await;
        }
    }
}

// -- Downloads ------------------------------------------------------------------------

fn cache_folder(shared: &Shared) -> PathBuf {
    shared.folder().join(CACHE_FOLDER)
}

/// A file's current content, from the cache or downloaded into it, if it is at most `max`
/// bytes: `None` if it is larger. For an image a document shows, when it is exported
/// (decision 0111).
///
/// # Errors
/// As [`Account::open_file`].
pub(crate) async fn content_within(
    shared: &Rc<Shared>,
    file: ObjectId,
    max: u64,
) -> Result<Option<Vec<u8>>> {
    let entry = open(shared, file, None, Rendition::Content).await?;
    if entry.size > max {
        return Ok(None);
    }
    let key = shared.with_store(|s| s.cache_key())?;
    cache::read(
        &entry_path(shared, &entry.entry),
        &key,
        entry.kind,
        entry.size,
        0..entry.size,
    )
    .map(Some)
}

fn entry_path(shared: &Shared, entry: &str) -> PathBuf {
    cache_folder(shared).join(entry)
}

fn remove_entry_file(shared: &Shared, entry: &str) {
    match std::fs::remove_file(entry_path(shared, entry)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => tracing::warn!(%error, "removing a cache entry"),
    }
}

/// The version of `file` this device last saw, if it holds the file.
fn current_version(shared: &Shared, file: ObjectId) -> Result<Option<u32>> {
    shared.with_store(|s| {
        Ok(s.object(file)?.and_then(|o| {
            (o.type_ref.name == builtin::file())
                .then(|| {
                    o.body
                        .get("file_version")
                        .and_then(serde_json::Value::as_u64)
                })
                .flatten()
                .and_then(|v| u32::try_from(v).ok())
        }))
    })
}

/// What a download ticket is for.
struct Issued {
    ticket: Zeroizing<String>,
    kind: EntryKind,
    name: String,
    media_type: String,
    size: u64,
    sha256: [u8; 32],
}

async fn issue(
    files: &files_capnp::Client,
    file: ObjectId,
    version: Option<u32>,
    rendition: Rendition,
) -> Result<Issued> {
    let mut request = files.download_request();
    {
        let mut r = request.get();
        r.set_file(file.as_uuid().as_bytes());
        r.set_version(version.unwrap_or(0));
        r.set_thumbnail(rendition == Rendition::Thumbnail);
        r.set_preview(rendition == Rendition::Preview);
    }
    let response = request.send().promise.await?;
    let r = response.get()?;
    let content = r.get_content()?;
    let text = |t: capnp::text::Reader<'_>| {
        t.to_str()
            .map(str::to_owned)
            .map_err(|e| ClientError::Protocol(e.to_string()))
    };
    let answered = convert::uuid(content.get_file()?)
        .map(ObjectId::from_uuid)
        .map_err(|e| ClientError::Protocol(e.to_string()))?;
    if answered != file {
        return Err(ClientError::Protocol("a ticket for another file".into()));
    }
    Ok(Issued {
        ticket: Zeroizing::new(text(r.get_ticket()?)?),
        kind: EntryKind {
            file,
            version: content.get_version(),
            rendition,
        },
        name: text(content.get_name()?)?,
        media_type: text(content.get_media_type()?)?,
        size: content.get_size(),
        sha256: content
            .get_sha256()?
            .try_into()
            .map_err(|_| ClientError::Protocol("a SHA-256 that is not 32 bytes".into()))?,
    })
}

/// Fetches what `issued` is for into the cache, resuming a cut-off download of the same
/// content, and checks it. `None` if the ticket has lapsed, which it does a few minutes after
/// it was issued: a fresh one is asked for.
async fn fetch(
    shared: &Rc<Shared>,
    endpoint: &Endpoint,
    issued: &Issued,
) -> Result<Option<CacheEntry>> {
    let (key, existing) =
        shared.with_store(|s| Ok((s.cache_key()?, s.cache_entry(issued.kind)?)))?;
    let entry = match existing {
        Some(e) if e.sha256 == issued.sha256 && e.size == issued.size => e.entry,
        Some(e) => {
            remove_entry_file(shared, &e.entry);
            Uuid::now_v7().to_string()
        }
        None => Uuid::now_v7().to_string(),
    };
    let mut record = CacheEntry {
        kind: issued.kind,
        entry,
        name: issued.name.clone(),
        media_type: issued.media_type.clone(),
        size: issued.size,
        sha256: issued.sha256,
        complete: false,
    };
    shared.with_store(|s| s.put_cache_entry(&record))?;
    std::fs::create_dir_all(cache_folder(shared)).map_err(storage)?;
    let path = entry_path(shared, &record.entry);
    let mut writer = Writer::open(&path, &key, issued.kind, issued.size)?;
    if writer.offset() < issued.size || issued.size == 0 {
        let from = writer.offset();
        let mut body = match transfer::get(endpoint, &issued.ticket, from).await? {
            Got::Body(body) => body,
            Got::TicketGone => return Ok(None),
        };
        while let Some(frame) = body.frame().await {
            let frame = frame.map_err(|e| ClientError::Network(e.to_string()))?;
            if let Ok(data) = frame.into_data() {
                writer.write(&data)?;
            }
        }
    }
    let hash = writer.finish()?;
    if hash != issued.sha256 {
        remove_entry_file(shared, &record.entry);
        shared.with_store(|s| s.remove_cache_entry(issued.kind))?;
        return Err(ClientError::Protocol(
            "a download does not match its SHA-256".into(),
        ));
    }
    record.complete = true;
    shared.with_store(|s| s.put_cache_entry(&record))?;
    evict(shared, issued.kind);
    Ok(Some(record))
}

/// Removes from the disk what was cached of files this device no longer holds (spec 5.11):
/// purged from the trash, or no longer the person's to view. The store drops each one's row
/// with the file's object; the sealed bytes go here, and are named until they have.
pub(crate) fn sweep_gone(shared: &Shared) {
    let gone = match shared.with_store(|s| s.cache_gone()) {
        Ok(gone) => gone,
        Err(error) => {
            tracing::warn!(%error, "finding what the cache no longer holds");
            return;
        }
    };
    for entry in gone {
        remove_entry_file(shared, &entry);
        if let Err(error) = shared.with_store(|s| s.cache_gone_removed(&entry)) {
            tracing::warn!(%error, "forgetting a removed cache file");
        }
    }
}

/// Keeps the cache within [`CACHE_LIMIT`].
fn evict(shared: &Shared, keep: EntryKind) {
    sweep_gone(shared);
    let removed = shared.with_store(|s| {
        let entries = s.cache_to_evict(CACHE_LIMIT, keep)?;
        for entry in &entries {
            s.remove_cache_entry(entry.kind)?;
        }
        Ok(entries)
    });
    match removed {
        Ok(entries) => {
            for entry in entries {
                remove_entry_file(shared, &entry.entry);
            }
        }
        Err(error) => tracing::warn!(%error, "keeping the cache in bounds"),
    }
}

/// The cached content of a version of `file`, or its thumbnail or preview, fetching it first if this
/// device does not hold it. Without a version, the latest this device knows of, or else the
/// server's.
async fn open(
    shared: &Rc<Shared>,
    file: ObjectId,
    version: Option<u32>,
    rendition: Rendition,
) -> Result<CacheEntry> {
    let version = match version {
        Some(v) => Some(v),
        None => current_version(shared, file)?,
    };
    // A file this device is attaching, which the server may not have yet: its content, as
    // copied when attached, stands for its thumbnail too until the server makes one.
    let first = EntryKind {
        file,
        version: FIRST_VERSION,
        rendition: Rendition::Content,
    };
    if version.is_none_or(|v| v == FIRST_VERSION)
        && let Some(entry) = shared.with_store(|s| s.cache_entry(first))?
        && entry.complete
        && match rendition {
            Rendition::Content => true,
            Rendition::Thumbnail => shared.with_store(|s| s.attaching(file))?,
            // A preview is the server's to make: it stands for nothing.
            Rendition::Preview => false,
        }
    {
        shared.with_store(|s| s.touch_cache_entry(first))?;
        return Ok(entry);
    }
    if let Some(version) = version {
        let kind = EntryKind {
            file,
            version,
            rendition,
        };
        if let Some(entry) = shared.with_store(|s| s.cache_entry(kind))?
            && entry.complete
        {
            shared.with_store(|s| s.touch_cache_entry(kind))?;
            return Ok(entry);
        }
    }
    let files = shared.files_online()?;
    let endpoint = shared.endpoint()?;
    let mut issued = issue(&files, file, version, rendition).await?;
    // One download of each entry at a time; a second waits and then finds it cached.
    let lock = shared.download_lock(issued.kind);
    let _held = lock.lock().await;
    if let Some(entry) = shared.with_store(|s| s.cache_entry(issued.kind))?
        && entry.complete
        && entry.sha256 == issued.sha256
    {
        return Ok(entry);
    }
    // A ticket lapses minutes after it is issued: waiting for another download of the same
    // entry, or a device asleep in between, can outlast it. A fresh one is asked for once.
    if let Some(entry) = fetch(shared, &endpoint, &issued).await? {
        return Ok(entry);
    }
    issued = issue(&files, file, version, rendition).await?;
    fetch(shared, &endpoint, &issued)
        .await?
        .ok_or_else(|| ClientError::Refused("the file can no longer be downloaded".into()))
}

/// A `scribant-blob://` answer: what the app's web view is given for a file's content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Served {
    /// The HTTP status.
    pub status: u16,
    /// The headers.
    pub headers: Vec<(&'static str, String)>,
    /// The bytes.
    pub body: Vec<u8>,
}

fn serve(shared: &Shared, entry: &CacheEntry, range: Option<&str>) -> Result<Served> {
    let size = entry.size;
    let (status, bytes) = match requested(range, size) {
        Requested::Whole if size <= MAX_ANSWER => (200, 0..size),
        // Too large to answer at once: the first part, as a range, which media players take.
        Requested::Whole => (206, 0..MAX_ANSWER),
        Requested::Part(r) => (206, r.start..r.end.min(r.start.saturating_add(MAX_ANSWER))),
        Requested::Unsatisfiable => {
            return Ok(Served {
                status: 416,
                headers: vec![("Content-Range", format!("bytes */{size}"))],
                body: Vec::new(),
            });
        }
    };
    let key = shared.with_store(|s| s.cache_key())?;
    let body = cache::read(
        &entry_path(shared, &entry.entry),
        &key,
        entry.kind,
        size,
        bytes.clone(),
    )?;
    let mut headers = vec![
        ("Content-Type", entry.media_type.clone()),
        ("Content-Length", body.len().to_string()),
        ("Accept-Ranges", "bytes".to_owned()),
        ("Cache-Control", "no-store".to_owned()),
        ("X-Content-Type-Options", "nosniff".to_owned()),
        (
            "Content-Security-Policy",
            "sandbox; default-src 'none'".to_owned(),
        ),
    ];
    if status == 206 {
        headers.push((
            "Content-Range",
            format!(
                "bytes {}-{}/{size}",
                bytes.start,
                bytes.end.saturating_sub(1)
            ),
        ));
    }
    Ok(Served {
        status,
        headers,
        body,
    })
}

fn parse_upload(id: &str) -> Result<Uuid> {
    Uuid::parse_str(id).map_err(|_| ClientError::NotAllowed(format!("{id:?} is not an upload id")))
}

fn parse_object(id: &str) -> Result<ObjectId> {
    id.parse()
        .map_err(|_| ClientError::NotAllowed(format!("{id:?} is not an object id")))
}

/// What the user attaches: a file on disk, or bytes they pasted.
pub(crate) enum Attached {
    Path(PathBuf),
    Bytes(Vec<u8>),
}

/// Copies what the user attaches into the cache, sealed, as the first version of `file`, and
/// returns its SHA-256. Its upload reads it from there, so the source may change or go once
/// it is attached, and pasted bytes never sit on disk in the clear (spec 5.11).
fn copy_in(
    path: &Path,
    key: &[u8; 32],
    file: ObjectId,
    what: &Attached,
) -> Result<(u64, [u8; 32])> {
    let key = CacheKey::from_slice(key)?;
    let kind = EntryKind {
        file,
        version: FIRST_VERSION,
        rendition: Rendition::Content,
    };
    match what {
        Attached::Bytes(bytes) => {
            let size = u64::try_from(bytes.len()).map_err(storage)?;
            let mut writer = Writer::open(path, &key, kind, size)?;
            writer.write(bytes)?;
            Ok((size, writer.finish()?))
        }
        Attached::Path(source) => copy_file(path, &key, kind, source, |_| {}),
    }
}

/// How many times a file that changes while it is copied is copied again before it is
/// refused: a file being saved settles, and one that never does is not half taken.
const COPY_ATTEMPTS: u32 = 3;

/// The size and modification time of the file open as `file`.
fn source_of_open(file: &std::fs::File, source: &Path) -> Result<Source> {
    let meta = file.metadata().map_err(|e| {
        ClientError::NotAllowed(format!("{} cannot be read: {e}", source.display()))
    })?;
    if !meta.is_file() {
        return Err(ClientError::NotAllowed(format!(
            "{} is not a file",
            source.display()
        )));
    }
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_nanos()).ok())
        .unwrap_or(0);
    Ok(Source {
        size: meta.len(),
        mtime,
    })
}

/// Copies the file at `source` into the cache entry at `path`. What was read is checked
/// against the file it was read from, as it was opened, not against its path: a folder kept
/// by a file provider, such as iCloud Drive's Documents, may touch a path while it is read,
/// though its content does not change. A file that did change is copied again, from the
/// start; `read_some` is told each attempt as its first part is read, for tests.
fn copy_file(
    path: &Path,
    key: &CacheKey,
    kind: EntryKind,
    source: &Path,
    mut read_some: impl FnMut(u32),
) -> Result<(u64, [u8; 32])> {
    for attempt in 0..COPY_ATTEMPTS {
        let mut reader = std::fs::File::open(source).map_err(|e| {
            ClientError::NotAllowed(format!("{} cannot be read: {e}", source.display()))
        })?;
        let at = source_of_open(&reader, source)?;
        // A copy cut short is resumed by the writer; one of a file that changed starts over.
        match std::fs::remove_file(path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(storage(e)),
        }
        let mut writer = Writer::open(path, key, kind, at.size)?;
        let mut buffer = vec![0u8; 1024 * 1024];
        let mut read = 0u64;
        loop {
            let n = reader.read(&mut buffer).map_err(storage)?;
            if n == 0 {
                break;
            }
            if read == 0 {
                read_some(attempt);
            }
            read += u64::try_from(n).map_err(storage)?;
            if read > at.size {
                break;
            }
            writer.write(&buffer[..n])?;
        }
        let now = source_of_open(&reader, source)?;
        if read == at.size && now == at {
            return Ok((at.size, writer.finish()?));
        }
        tracing::info!(
            attempt,
            size = at.size,
            read,
            now_size = now.size,
            changed = now.mtime != at.mtime,
            "a file being attached changed while it was copied"
        );
    }
    Err(ClientError::NotAllowed(format!(
        "{} kept changing while it was copied; attach it again once it is saved",
        source.display()
    )))
}

impl Account {
    async fn queue_attachment(
        &self,
        name: String,
        media_type: String,
        what: Attached,
    ) -> Result<UploadView> {
        self.queue_chosen(None, ObjectId::generate(), name, media_type, what)
            .await
    }

    /// Copies `what` into the cache as the first version of `file`, an id chosen now, and
    /// queues its upload: to `parent`, or to the org's Attachments container.
    pub(crate) async fn queue_chosen(
        &self,
        parent: Option<ObjectId>,
        file: ObjectId,
        name: String,
        media_type: String,
        what: Attached,
    ) -> Result<UploadView> {
        if name.is_empty() || name.contains(['/', '\\', '\0']) {
            return Err(ClientError::NotAllowed(format!(
                "{name:?} is not a file name"
            )));
        }
        let entry = Uuid::now_v7().to_string();
        let (key, folder) = self
            .handle
            .call(|shared| {
                let key = shared.with_store(|s| s.cache_key())?;
                let folder = cache_folder(shared);
                std::fs::create_dir_all(&folder).map_err(storage)?;
                Ok((Zeroizing::new(*key.bytes()), folder))
            })
            .await?;
        let path = folder.join(&entry);
        let source = match &what {
            Attached::Path(source) => source.clone(),
            Attached::Bytes(_) => PathBuf::new(),
        };
        let copied = {
            let path = path.clone();
            tokio::task::spawn_blocking(move || copy_in(&path, &key, file, &what))
                .await
                .map_err(|e| storage(format!("copying a file in: {e}")))?
        };
        let (size, sha256) = match copied {
            Ok(copied) => copied,
            Err(error) => {
                let _ = std::fs::remove_file(&path);
                return Err(error);
            }
        };
        let upload = LocalUpload {
            id: Uuid::now_v7(),
            begun: None,
            source,
            source_at: Source { size, mtime: 0 },
            name: name.clone(),
            media_type: media_type.clone(),
            sha256,
            target: Target::Chosen { parent, file },
            sent: 0,
            status: UploadStatus::Waiting,
            error: None,
        };
        let view = upload.view();
        let record = CacheEntry {
            kind: EntryKind {
                file,
                version: FIRST_VERSION,
                rendition: Rendition::Content,
            },
            entry,
            name,
            media_type,
            size,
            sha256,
            complete: true,
        };
        self.handle
            .call(move |shared| {
                shared.with_store(|s| {
                    s.put_cache_entry(&record)?;
                    s.add_upload(&upload)
                })?;
                shared.wake_uploads();
                shared.changed(Change::Uploads {
                    account: shared.id().to_owned(),
                });
                Ok(())
            })
            .await?;
        Ok(view)
    }

    /// Attaches the file at `path`: copies it, sealed, into the cache, and uploads it to the
    /// org's Attachments container as a new file whose id is chosen now (decision 0076). The
    /// id is the view's `attachment`: a message or mail names it in its `attachments`, or as
    /// an image, at once, and waits in the outbox until the upload finishes. The content
    /// shows from the cache meanwhile, offline too.
    ///
    /// # Errors
    /// If the file cannot be read, or changes while it is copied.
    pub async fn attach_file(&self, path: &str, media_type: Option<&str>) -> Result<UploadView> {
        let source = PathBuf::from(path);
        let name = source
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_owned)
            .ok_or_else(|| ClientError::NotAllowed(format!("{path:?} names no file")))?;
        let media_type =
            media_type.map_or_else(|| media_type_for(&source).to_owned(), str::to_owned);
        self.queue_attachment(name, media_type, Attached::Path(source))
            .await
    }

    /// Attaches bytes the user pasted, named `name`, as [`Account::attach_file`] does. They
    /// go into the encrypted cache and nowhere else on this device.
    ///
    /// # Errors
    /// If `name` is not a file name, or the cache cannot be written.
    pub async fn attach_data(
        &self,
        name: &str,
        media_type: &str,
        bytes: Vec<u8>,
    ) -> Result<UploadView> {
        self.queue_attachment(
            name.to_owned(),
            media_type.to_owned(),
            Attached::Bytes(bytes),
        )
        .await
    }

    async fn queue_upload(
        &self,
        target: Target,
        path: &str,
        media_type: Option<&str>,
    ) -> Result<String> {
        let source = PathBuf::from(path);
        let source_at = source_of(&source)?;
        let name = source
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_owned)
            .ok_or_else(|| ClientError::NotAllowed(format!("{path:?} names no file")))?;
        let media_type =
            media_type.map_or_else(|| media_type_for(&source).to_owned(), str::to_owned);
        let sha256 = hash_file(source.clone()).await?;
        // A file that changed while it was hashed is hashed again when it settles.
        if source_of(&source)? != source_at {
            return Err(ClientError::NotAllowed(format!(
                "{path} changed while it was read; try again"
            )));
        }
        let upload = LocalUpload {
            id: Uuid::now_v7(),
            begun: None,
            source,
            source_at,
            name,
            media_type,
            sha256,
            target,
            sent: 0,
            status: UploadStatus::Waiting,
            error: None,
        };
        let id = upload.id.to_string();
        self.handle
            .call(move |shared| {
                shared.with_store(|s| s.add_upload(&upload))?;
                shared.wake_uploads();
                shared.changed(Change::Uploads {
                    account: shared.id().to_owned(),
                });
                Ok(())
            })
            .await?;
        Ok(id)
    }

    /// Uploads the file at `path` into the container `parent`, as a new file (spec 5.9). It is
    /// sent while the device is online, and resumes after a drop or a restart. Returns the
    /// upload's id; the file arrives by sync once it finishes.
    ///
    /// # Errors
    /// If `parent` is not an id, or the file cannot be read.
    pub async fn upload_file(
        &self,
        parent: &str,
        path: &str,
        media_type: Option<&str>,
    ) -> Result<String> {
        let parent = parse_object(parent)?;
        self.queue_upload(Target::NewFile(parent), path, media_type)
            .await
    }

    /// Uploads a copy of the file at `path` into the container `parent`, as a new file, as
    /// [`Account::upload_file`] does, but from the cache: the file is copied in, sealed, before
    /// this returns, so the source may go at once. On iOS what the photo picker, the camera
    /// and Files give is a copy in a temporary folder, which the system may empty before the
    /// upload is sent (decision 0150). Returns the upload's id.
    ///
    /// # Errors
    /// If `parent` is not an id, or the file cannot be read or copied.
    pub async fn upload_copy(
        &self,
        parent: &str,
        path: &str,
        media_type: Option<&str>,
    ) -> Result<String> {
        let parent = parse_object(parent)?;
        let source = PathBuf::from(path);
        let name = source
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_owned)
            .ok_or_else(|| ClientError::NotAllowed(format!("{path:?} names no file")))?;
        let media_type =
            media_type.map_or_else(|| media_type_for(&source).to_owned(), str::to_owned);
        let view = self
            .queue_chosen(
                Some(parent),
                ObjectId::generate(),
                name,
                media_type,
                Attached::Path(source),
            )
            .await?;
        Ok(view.id)
    }

    /// Uploads a copy of the file at `path` into the container `parent` as a new file whose
    /// id is chosen now, and returns that id: the file's own, not the upload's. A document
    /// names a picture by it at once, and the picture shows from the cache while it uploads
    /// (decisions 0111, 0112).
    ///
    /// # Errors
    /// If `parent` is not an id, or the file cannot be read or copied.
    pub async fn upload_named(
        &self,
        parent: &str,
        path: &str,
        media_type: Option<&str>,
    ) -> Result<String> {
        let parent = parse_object(parent)?;
        let source = PathBuf::from(path);
        let name = source
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_owned)
            .ok_or_else(|| ClientError::NotAllowed(format!("{path:?} names no file")))?;
        let media_type =
            media_type.map_or_else(|| media_type_for(&source).to_owned(), str::to_owned);
        let file = ObjectId::generate();
        self.queue_chosen(Some(parent), file, name, media_type, Attached::Path(source))
            .await?;
        Ok(file.to_string())
    }

    /// Uploads the file at `path` as a new version of `file`.
    ///
    /// # Errors
    /// If `file` is not an id, or the file cannot be read.
    pub async fn upload_version(
        &self,
        file: &str,
        path: &str,
        media_type: Option<&str>,
    ) -> Result<String> {
        let file = parse_object(file)?;
        self.queue_upload(Target::NewVersion(file), path, media_type)
            .await
    }

    /// The uploads not yet finished.
    ///
    /// # Errors
    /// If the store cannot be read, or the account is gone.
    pub async fn uploads(&self) -> Result<Vec<UploadView>> {
        self.handle
            .call(|shared| shared.with_store(|s| s.uploads_view()))
            .await
    }

    /// Stops attaching `file`, a file this device is uploading to attach, if it still is: the
    /// user took it out before sending, or discarded what named it.
    ///
    /// # Errors
    /// As [`Account::cancel_upload`].
    pub async fn cancel_attachment(&self, file: &str) -> Result<()> {
        let file = parse_object(file)?;
        let upload = self
            .handle
            .call(move |shared| {
                shared.with_store(|s| {
                    Ok(s.uploads()?
                        .into_iter()
                        .find(|u| matches!(u.target, Target::Chosen { file: f, .. } if f == file))
                        .map(|u| u.id))
                })
            })
            .await?;
        match upload {
            Some(upload) => self.cancel_upload(&upload.to_string()).await,
            None => Ok(()),
        }
    }

    /// Cancels an upload. What the server holds of it is removed, now if the device is online,
    /// or when its ticket lapses. A file to attach that a change waiting to be sent names
    /// cannot be cancelled: the change is discarded instead, or the file taken out of it.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if there is no such upload, or a change waits for it.
    pub async fn cancel_upload(&self, id: &str) -> Result<()> {
        let id = parse_upload(id)?;
        self.handle
            .call_async(move |shared| async move {
                let upload = shared
                    .with_store(|s| s.upload(id))?
                    .ok_or_else(|| ClientError::NotAllowed("there is no such upload".into()))?;
                if let Target::Chosen { file, .. } = upload.target
                    && shared.with_store(|s| s.files_named())?.contains(&file.to_string())
                {
                    return Err(ClientError::NotAllowed(format!(
                        "{} is waiting to be sent with a message; discard the message, or take \
                         the file out of it",
                        upload.name
                    )));
                }
                shared.with_store(|s| s.remove_upload(id))?;
                shared.changed(Change::Uploads {
                    account: shared.id().to_owned(),
                });
                if let (Some((server, _)), Ok(files)) = (upload.begun, shared.files_online()) {
                    let mut request = files.cancel_upload_request();
                    request.get().set_id(server.as_bytes());
                    if let Err(error) = request.send().promise.await {
                        tracing::info!(%error, "cancelling an upload on the server; it lapses instead");
                    }
                }
                Ok(())
            })
            .await
    }

    /// Tries a stopped upload again, from the start.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if there is no such upload, or it has not stopped.
    pub async fn retry_upload(&self, id: &str) -> Result<()> {
        let id = parse_upload(id)?;
        self.handle
            .call(move |shared| {
                let upload = shared
                    .with_store(|s| s.upload(id))?
                    .ok_or_else(|| ClientError::NotAllowed("there is no such upload".into()))?;
                if upload.status != UploadStatus::Failed {
                    return Err(ClientError::NotAllowed("the upload has not stopped".into()));
                }
                shared.with_store(|s| s.upload_restart(id))?;
                shared.wake_uploads();
                shared.changed(Change::Uploads {
                    account: shared.id().to_owned(),
                });
                Ok(())
            })
            .await
    }

    /// Makes a version of a file's content, or its thumbnail or preview, available on this device: from
    /// the cache, or downloaded into it. Without a version, the latest.
    ///
    /// # Errors
    /// [`ClientError::Network`] if it is not cached and the device is offline;
    /// [`ClientError::Refused`] if the user cannot view it.
    pub async fn open_file(
        &self,
        file: &str,
        version: Option<u32>,
        rendition: Rendition,
    ) -> Result<FileContentView> {
        let file = parse_object(file)?;
        self.handle
            .call_async(move |shared| async move {
                Ok(open(&shared, file, version, rendition).await?.view())
            })
            .await
    }

    /// Reads `range` of a version of a file's content, or its thumbnail or preview, opening it
    /// first.
    ///
    /// # Errors
    /// As [`Account::open_file`], or if the range is outside the content.
    pub async fn read_file(
        &self,
        file: &str,
        version: Option<u32>,
        rendition: Rendition,
        range: Range<u64>,
    ) -> Result<Vec<u8>> {
        let file = parse_object(file)?;
        self.handle
            .call_async(move |shared| async move {
                let entry = open(&shared, file, version, rendition).await?;
                let key = shared.with_store(|s| s.cache_key())?;
                cache::read(
                    &entry_path(&shared, &entry.entry),
                    &key,
                    entry.kind,
                    entry.size,
                    range,
                )
            })
            .await
    }

    /// Writes a plain copy of a version of a file's content to `dest`, opening it first: for
    /// the user to open it in another app, or keep it where they chose (decision 0076). This is
    /// the one way content leaves the encrypted cache in the clear, and only when asked. The
    /// copy is written beside `dest` and moved into place once whole, so a cut-off copy never
    /// passes for the file. Returns the file's name and media type.
    ///
    /// # Errors
    /// As [`Account::open_file`], or if `dest` cannot be written.
    pub async fn export_file(
        &self,
        file: &str,
        version: Option<u32>,
        dest: &Path,
    ) -> Result<FileContentView> {
        let file = parse_object(file)?;
        let dest = dest.to_owned();
        self.handle
            .call_async(move |shared| async move {
                let entry = open(&shared, file, version, Rendition::Content).await?;
                let key = Zeroizing::new(*shared.with_store(|s| s.cache_key())?.bytes());
                let source = entry_path(&shared, &entry.entry);
                let (kind, size) = (entry.kind, entry.size);
                tokio::task::spawn_blocking(move || write_plain(&source, &key, kind, size, &dest))
                    .await
                    .map_err(|e| storage(format!("copying a file out: {e}")))??;
                Ok(entry.view())
            })
            .await
    }

    /// Answers a `scribant-blob://` request from the app's web view for a version of a file's
    /// content, or its thumbnail or preview, with the `Range` header it sent, if any.
    ///
    /// # Errors
    /// As [`Account::open_file`].
    pub async fn serve_file(
        &self,
        file: &str,
        version: Option<u32>,
        rendition: Rendition,
        range: Option<String>,
    ) -> Result<Served> {
        let file = parse_object(file)?;
        self.handle
            .call_async(move |shared| async move {
                let entry = open(&shared, file, version, rendition).await?;
                serve(&shared, &entry, range.as_deref())
            })
            .await
    }
}

/// Decrypts a cache entry into `dest`, through a file beside it that is moved into place.
fn write_plain(
    source: &Path,
    key: &[u8; 32],
    kind: EntryKind,
    size: u64,
    dest: &Path,
) -> Result<()> {
    use std::io::Write as _;
    let key = CacheKey::from_slice(key)?;
    let partial = dest.with_file_name(format!(".{}.part", Uuid::now_v7()));
    let written = (|| {
        let mut out = std::fs::File::create(&partial).map_err(|e| {
            ClientError::NotAllowed(format!("{} cannot be written: {e}", dest.display()))
        })?;
        let mut at = 0;
        while at < size {
            let end = size.min(at + MAX_ANSWER);
            out.write_all(&cache::read(source, &key, kind, size, at..end)?)
                .map_err(storage)?;
            at = end;
        }
        out.sync_all().map_err(storage)?;
        std::fs::rename(&partial, dest).map_err(|e| {
            ClientError::NotAllowed(format!("{} cannot be written: {e}", dest.display()))
        })
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    written
}

/// The per-entry download locks an account holds.
pub(crate) type DownloadLocks = HashMap<EntryKind, Rc<tokio::sync::Mutex<()>>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_types_come_from_extensions() {
        assert_eq!(media_type_for(Path::new("a/Photo.JPG")), "image/jpeg");
        assert_eq!(media_type_for(Path::new("notes.md")), "text/markdown");
        assert_eq!(
            media_type_for(Path::new("noext")),
            "application/octet-stream"
        );
    }

    #[test]
    fn an_upload_waits_for_the_place_it_goes_into_to_be_made() {
        let mut store = LocalStore::open(
            &crate::store::tests::temp_folder(),
            &crate::secrets::Secret::random().unwrap(),
        )
        .unwrap();
        let (root, folder, held) = (
            ObjectId::generate(),
            ObjectId::generate(),
            ObjectId::generate(),
        );
        let made = store
            .enqueue(crate::mutation::Op::Create {
                object: folder,
                type_name: builtin::space().as_str().to_owned(),
                parent: root,
                body: serde_json::json!({ "name": "Plans" }),
                owner: None,
                inherits: true,
                classification: None,
                retention_class: None,
            })
            .unwrap();
        let queued = |parent| LocalUpload {
            id: Uuid::now_v7(),
            begun: None,
            source: PathBuf::from("plan.pdf"),
            source_at: Source { size: 1, mtime: 0 },
            name: "plan.pdf".into(),
            media_type: "application/pdf".into(),
            sha256: [0; 32],
            target: Target::NewFile(parent),
            sent: 0,
            status: UploadStatus::Waiting,
            error: None,
        };
        let next = |store: &LocalStore| store.next_upload().unwrap().map(|u| u.id);
        let waits = queued(folder);
        store.add_upload(&waits).unwrap();
        assert_eq!(next(&store), None, "the server has no such folder yet");
        // Another place's upload does not wait behind it.
        let goes = queued(held);
        store.add_upload(&goes).unwrap();
        assert_eq!(next(&store), Some(goes.id));
        store.remove_upload(goes.id).unwrap();

        // Once the server has made the folder, it goes, before the change is final.
        store
            .record_outcome(
                made,
                &crate::mutation::Outcome::Committed {
                    version: 1,
                    seq: 10,
                    grant: None,
                    annotation: None,
                },
            )
            .unwrap();
        assert_eq!(next(&store), Some(waits.id));
    }

    #[test]
    fn an_attached_file_keeps_its_name_as_its_upload_finishes() {
        let mut store = LocalStore::open(
            &crate::store::tests::temp_folder(),
            &crate::secrets::Secret::random().unwrap(),
        )
        .unwrap();
        let (attachments, file) = (ObjectId::generate(), ObjectId::generate());
        let upload = LocalUpload {
            id: Uuid::now_v7(),
            begun: None,
            source: PathBuf::from("notes.txt"),
            source_at: Source { size: 6, mtime: 0 },
            name: "notes.txt".into(),
            media_type: "text/plain".into(),
            sha256: [0; 32],
            target: Target::Chosen { parent: None, file },
            sent: 0,
            status: UploadStatus::Waiting,
            error: None,
        };
        store.add_upload(&upload).unwrap();
        let shown = |store: &LocalStore| {
            let mut shown = store.attachments_view(&[file.to_string()]).unwrap();
            shown.remove(0)
        };
        assert_eq!(shown(&store).name.as_deref(), Some("notes.txt"));

        // The server has it, and no sync has brought it yet.
        let mut made = crate::store::tests::object(file, &[attachments], 1);
        made.type_ref.name = builtin::file();
        made.body = serde_json::json!({
            "name": "notes.txt", "media_type": "text/plain", "size": 6, "file_version": 1,
        });
        upload_sent(&mut store, &upload, Some(&made)).unwrap();
        let after = shown(&store);
        assert_eq!(after.name.as_deref(), Some("notes.txt"));
        assert!(!after.restricted && after.upload.is_none());
    }

    fn changing_file(dir: &Path) -> (PathBuf, impl Fn(u8)) {
        let source = dir.join("Planner.pdf");
        std::fs::write(&source, vec![1u8; 3 * 1024 * 1024]).unwrap();
        let again = source.clone();
        // Saved again: new content, the same size, a later time.
        let save = move |byte: u8| {
            std::fs::write(&again, vec![byte; 3 * 1024 * 1024]).unwrap();
            let file = std::fs::File::options().write(true).open(&again).unwrap();
            file.set_modified(std::time::SystemTime::now() + Duration::from_secs(u64::from(byte)))
                .unwrap();
        };
        (source, save)
    }

    fn entry_kind() -> EntryKind {
        EntryKind {
            file: ObjectId::generate(),
            version: FIRST_VERSION,
            rendition: Rendition::Content,
        }
    }

    #[test]
    fn a_file_that_changes_while_it_is_copied_is_copied_again_whole() {
        let dir = tempfile::tempdir().unwrap();
        let (source, save) = changing_file(dir.path());
        let key = CacheKey::from_slice(&[7u8; 32]).unwrap();
        let entry = dir.path().join("entry");
        let (size, sha256) = copy_file(&entry, &key, entry_kind(), &source, |attempt| {
            if attempt == 0 {
                save(2);
            }
        })
        .unwrap();
        assert_eq!(size, 3 * 1024 * 1024);
        let expected: [u8; 32] = Sha256::digest(vec![2u8; 3 * 1024 * 1024]).into();
        assert_eq!(
            sha256, expected,
            "the copy is of the file as it was saved, not a mix"
        );
    }

    #[test]
    fn a_file_that_keeps_changing_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let (source, save) = changing_file(dir.path());
        let key = CacheKey::from_slice(&[7u8; 32]).unwrap();
        let attempts = std::cell::Cell::new(0u8);
        let refused = copy_file(
            &dir.path().join("entry"),
            &key,
            entry_kind(),
            &source,
            |_| {
                attempts.set(attempts.get() + 1);
                save(attempts.get() + 1);
            },
        )
        .unwrap_err();
        assert!(
            matches!(refused, ClientError::NotAllowed(ref m) if m.contains("kept changing")),
            "{refused:?}"
        );
        assert_eq!(u32::from(attempts.get()), COPY_ATTEMPTS);
    }

    #[test]
    fn an_upload_a_server_cannot_take_stops_and_says_so() {
        // A server older than attachments has no `attachments` call (decision 0076).
        let error = ClientError::from(capnp::Error::unimplemented("attachments".into()));
        assert!(matches!(error, ClientError::Unsupported(_)), "{error:?}");
        match step_error(error) {
            Step::Failed(reason) => assert!(reason.contains("needs updating"), "{reason}"),
            _ => panic!("an upload the server cannot take must stop, not wait forever"),
        }
        // A dropped connection is still tried again.
        assert!(matches!(
            step_error(ClientError::Network("gone".into())),
            Step::Retry(_)
        ));
    }
}
