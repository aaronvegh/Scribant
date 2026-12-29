//! The file service (spec 5.9, decision 0031): uploads in parts that resume, downloads by
//! ticket with ranges, thumbnails, and the org keys behind them.
//!
//! Permissions are the store's to decide, as everywhere: each step a person takes goes through
//! a store call with their permission context. This service adds what the store cannot do:
//! sealing content, reading it back to prove it matches, and serving it.

mod export;

use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use bytes::Bytes;
use futures::stream::BoxStream;
use scribant_converter::service::{CONVERT_TIMEOUT, Connection};
use scribant_converter::{Kind, Reply, Request};
use scribant_model::preview::{
    MAX_TEXT, PreviewKind, TextKind, preview_kind, previewable, text_kind,
};
use scribant_model::{DeviceId, ObjectId, OrgId};
use scribant_store::{
    Content, Finished, Job, JobKind, NewBlob, NewThumbnail, NewUpload, PermissionContext, Received,
    ReceivedFile, ReceivedMail, Rendition, SealedFileKey, Store, StoreError, Upload, UploadTarget,
};
use sha2::{Digest as _, Sha256};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::blobs::{BlobRef, Blobs, part_count};
use crate::crypto::{DataKey, OrgKey, PART_SIZE};
use crate::error::FilesError;
use crate::thumbnail::{NoThumbnail, Thumbnail, thumbnail};

/// Seals and opens org file keys with the instance's master key (spec 6.5). The server
/// implements it; the master key never comes here.
pub trait KeySealer: Send + Sync {
    /// Seals `key`, `org`'s file key of `version`, bound to both.
    ///
    /// # Errors
    /// If sealing fails.
    fn seal_file_key(
        &self,
        org: OrgId,
        version: u32,
        key: &[u8; 32],
    ) -> Result<Vec<u8>, FilesError>;

    /// Opens what [`KeySealer::seal_file_key`] sealed for the same org and version.
    ///
    /// # Errors
    /// If it does not open.
    fn open_file_key(
        &self,
        org: OrgId,
        version: u32,
        sealed: &[u8],
    ) -> Result<[u8; 32], FilesError>;
}

/// A ticket: a bearer secret, given to the client once and kept only as its hash.
#[derive(Clone, PartialEq, Eq)]
pub struct Ticket(Zeroizing<String>);

impl std::fmt::Debug for Ticket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Ticket(…)")
    }
}

const HEX: &[u8; 16] = b"0123456789abcdef";

/// How many objects one pass of the trash purge takes, about (spec 4.7).
const PURGE_OBJECTS: u64 = 2_000;
/// How many passes one run of the purge makes.
const PURGE_PASSES: u32 = 10;

impl Ticket {
    fn generate() -> Result<Self, FilesError> {
        let mut bytes = Zeroizing::new([0u8; 32]);
        getrandom::fill(bytes.as_mut()).map_err(|e| FilesError::Random(e.to_string()))?;
        let mut text = String::with_capacity(64);
        for b in bytes.iter() {
            text.push(char::from(HEX[usize::from(b >> 4)]));
            text.push(char::from(HEX[usize::from(b & 15)]));
        }
        Ok(Self(Zeroizing::new(text)))
    }

    /// The ticket as text, for a URL.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The hash a ticket is looked up by, from its text. Anything that is not 64 lowercase hex
    /// digits is no ticket.
    #[must_use]
    pub fn hash_of(text: &str) -> Option<[u8; 32]> {
        if text.len() != 64 || !text.bytes().all(|b| HEX.contains(&b)) {
            return None;
        }
        Some(Sha256::digest(text.as_bytes()).into())
    }

    fn hash(&self) -> [u8; 32] {
        Sha256::digest(self.0.as_bytes()).into()
    }
}

/// An upload begun: what the client keeps to send its parts and finish it.
#[derive(Debug, Clone)]
pub struct Begun {
    /// The upload.
    pub upload: Upload,
    /// Its ticket, for `PUT /files/upload/<ticket>/<part>`.
    pub ticket: Ticket,
}

/// A download ready to serve.
pub struct Download {
    /// What it is.
    pub content: Content,
    /// The bytes served.
    pub range: Range<u64>,
    /// Those bytes, part by part.
    pub body: BoxStream<'static, Result<Bytes, FilesError>>,
}

/// What an upload asks for.
#[derive(Debug, Clone)]
pub struct UploadRequest {
    /// What it makes.
    pub target: UploadTarget,
    /// The file's name.
    pub name: String,
    /// The declared media type.
    pub media_type: String,
    /// The declared size.
    pub size: u64,
    /// The declared SHA-256.
    pub sha256: [u8; 32],
}

/// The file service.
pub struct Files {
    store: Store,
    blobs: Blobs,
    sealer: Arc<dyn KeySealer>,
    keys: Mutex<HashMap<(OrgId, u32), Arc<OrgKey>>>,
    converter: Option<PathBuf>,
}

impl std::fmt::Debug for Files {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Files")
            .field("blobs", &self.blobs)
            .finish_non_exhaustive()
    }
}

fn store_err(error: StoreError) -> FilesError {
    match error {
        StoreError::NoSuchTicket => FilesError::NoTicket,
        other => FilesError::Store(other),
    }
}

impl Files {
    /// A file service over `store`, keeping content in `blobs`.
    #[must_use]
    pub fn new(store: Store, blobs: Blobs, sealer: Arc<dyn KeySealer>) -> Self {
        Self {
            store,
            blobs,
            sealer,
            keys: Mutex::new(HashMap::new()),
            converter: None,
        }
    }

    /// The service, making previews of PDFs, Office files and videos with the preview
    /// converter listening on `socket` (decision 0110). Without one, only images have them.
    #[must_use]
    pub fn with_converter(mut self, socket: PathBuf) -> Self {
        self.converter = Some(socket);
        self
    }

    fn cached(&self, org: OrgId, version: u32) -> Option<Arc<OrgKey>> {
        self.keys
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(org, version))
            .cloned()
    }

    fn open_key(&self, org: OrgId, stored: &SealedFileKey) -> Result<Arc<OrgKey>, FilesError> {
        if let Some(key) = self.cached(org, stored.version) {
            return Ok(key);
        }
        let bytes = self
            .sealer
            .open_file_key(org, stored.version, &stored.sealed)?;
        let key = Arc::new(OrgKey::from_bytes(bytes, stored.version));
        self.keys
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((org, stored.version), Arc::clone(&key));
        Ok(key)
    }

    /// `org`'s current file key, made the first time it is needed.
    async fn current_key(&self, org: OrgId) -> Result<Arc<OrgKey>, FilesError> {
        if let Some(stored) = self.store.org_file_key(org, None).await? {
            return self.open_key(org, &stored);
        }
        let key = OrgKey::generate(1)?;
        let sealed = SealedFileKey {
            version: 1,
            sealed: self.sealer.seal_file_key(org, 1, key.bytes())?,
        };
        // Two servers may make the first key at once; whichever is stored is the key.
        self.store.add_org_file_key(org, &sealed).await?;
        let stored = self
            .store
            .org_file_key(org, None)
            .await?
            .ok_or_else(|| FilesError::Key("the org's first file key is gone".into()))?;
        self.open_key(org, &stored)
    }

    /// The org key of `version`.
    async fn key_of(&self, org: OrgId, version: u32) -> Result<Arc<OrgKey>, FilesError> {
        if let Some(key) = self.cached(org, version) {
            return Ok(key);
        }
        let stored = self
            .store
            .org_file_key(org, Some(version))
            .await?
            .ok_or_else(|| FilesError::Key(format!("no file key of version {version}")))?;
        self.open_key(org, &stored)
    }

    /// Seals `secret`, which `org` keeps for `purpose`, bound to `bound`, under the org's
    /// current key, made now if it has none (spec 6.5). Returns the key's version, to store
    /// beside the sealed secret, and the sealed secret.
    ///
    /// # Errors
    /// If the org key cannot be had, or the secret cannot be sealed.
    pub async fn seal_secret(
        &self,
        org: OrgId,
        purpose: &str,
        bound: Uuid,
        secret: &[u8],
    ) -> Result<(u32, Vec<u8>), FilesError> {
        let key = self.current_key(org).await?;
        let sealed = key.seal_secret(org.as_uuid(), purpose, bound, secret)?;
        Ok((key.version(), sealed))
    }

    /// Opens a secret [`Files::seal_secret`] sealed under `org`'s key of `version`, for the
    /// same purpose and thing. It is cleared from memory when dropped.
    ///
    /// # Errors
    /// If there is no such key, or the secret does not open with it.
    pub async fn open_secret(
        &self,
        org: OrgId,
        version: u32,
        purpose: &str,
        bound: Uuid,
        sealed: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, FilesError> {
        self.key_of(org, version)
            .await?
            .open_secret(org.as_uuid(), purpose, bound, sealed)
    }

    /// The name, media type and content of `file`, for sending `item` outside (decision
    /// 0099): only a file the item names, and none larger than `max` bytes. `None` if the item
    /// does not name it, or it is gone.
    ///
    /// # Errors
    /// [`FilesError::Invalid`] if it is larger than `max`; or if it cannot be read.
    pub async fn outgoing_file(
        &self,
        org: OrgId,
        item: ObjectId,
        file: ObjectId,
        max: u64,
    ) -> Result<Option<(String, String, Vec<u8>)>, FilesError> {
        let Some(content) = self.store.outgoing_file(org, item, file).await? else {
            return Ok(None);
        };
        if content.blob.size > max {
            return Err(FilesError::Invalid(format!(
                "{} is {} bytes, more than mail going out may carry",
                content.name, content.blob.size
            )));
        }
        let key = self
            .data_key(
                org,
                content.blob.id,
                content.blob.key_version,
                &content.blob.data_key,
            )
            .await?;
        let blob = BlobRef {
            org: org.as_uuid(),
            id: content.blob.id,
            key: &key,
            size: content.blob.size,
        };
        let mut bytes = Vec::with_capacity(usize::try_from(content.blob.size).unwrap_or(0));
        for part in 0..part_count(content.blob.size) {
            bytes.extend_from_slice(&self.blobs.part(&blob, part).await?);
        }
        Ok(Some((content.name, content.media_type, bytes)))
    }

    async fn data_key(
        &self,
        org: OrgId,
        blob: Uuid,
        version: u32,
        wrapped: &[u8],
    ) -> Result<DataKey, FilesError> {
        self.key_of(org, version)
            .await?
            .unwrap(org.as_uuid(), blob, wrapped)
    }

    /// Begins an upload for `ctx`'s actor on `device` (spec 5.9).
    ///
    /// # Errors
    /// If the store refuses it.
    pub async fn begin_upload(
        &self,
        ctx: &PermissionContext,
        device: DeviceId,
        request: UploadRequest,
    ) -> Result<Begun, FilesError> {
        let org = ctx.org();
        let key = self.current_key(org).await?;
        let id = Uuid::now_v7();
        let data_key = DataKey::generate()?;
        let ticket = Ticket::generate()?;
        let upload = self
            .store
            .begin_upload(
                ctx,
                NewUpload {
                    id,
                    ticket_hash: ticket.hash(),
                    device,
                    target: request.target,
                    name: request.name,
                    media_type: request.media_type,
                    size: request.size,
                    sha256: request.sha256,
                    data_key: key.wrap(org.as_uuid(), id, &data_key)?,
                    key_version: key.version(),
                },
            )
            .await?;
        Ok(Begun { upload, ticket })
    }

    /// Stores part `part` of the upload a ticket is for. Sending a part again replaces it,
    /// so a part cut off halfway is simply sent again.
    ///
    /// # Errors
    /// [`FilesError::NoTicket`] if the ticket may not be used, [`FilesError::Invalid`] if the
    /// part is out of range or the wrong size.
    pub async fn put_part(
        &self,
        org: OrgId,
        ticket: &str,
        part: u32,
        body: &[u8],
    ) -> Result<(), FilesError> {
        let hash = Ticket::hash_of(ticket).ok_or(FilesError::NoTicket)?;
        let upload = self
            .store
            .upload_for_ticket(org, &hash)
            .await
            .map_err(store_err)?;
        if part >= part_count(upload.size) {
            return Err(FilesError::Invalid(format!(
                "this upload has no part {part}"
            )));
        }
        let key = self
            .data_key(org, upload.id, upload.key_version, &upload.data_key)
            .await?;
        let blob = BlobRef {
            org: org.as_uuid(),
            id: upload.id,
            key: &key,
            size: upload.size,
        };
        self.blobs.put_part(&blob, part, body).await?;
        self.store.record_part(org, upload.id, part).await?;
        Ok(())
    }

    /// One of the actor's uploads, with the parts that have arrived, for resuming it.
    ///
    /// # Errors
    /// If the actor has no such upload.
    pub async fn upload(&self, ctx: &PermissionContext, id: Uuid) -> Result<Upload, FilesError> {
        Ok(self.store.upload(ctx, id).await?)
    }

    /// Finishes one of the actor's uploads: reads every part back, checks the content is the
    /// one declared, and makes the file or its new version. Content the org already holds is
    /// stored once (spec 5.9). Content that does not match ends the upload.
    ///
    /// # Errors
    /// If parts are missing, the content does not match, or the store refuses.
    pub async fn finish_upload(
        &self,
        ctx: &PermissionContext,
        id: Uuid,
    ) -> Result<Finished, FilesError> {
        let org = ctx.org();
        let upload = self.store.upload(ctx, id).await?;
        let expected = part_count(upload.size);
        let missing = (0..expected)
            .filter(|p| upload.parts.binary_search(p).is_err())
            .count();
        if missing > 0 {
            return Err(FilesError::Incomplete(missing));
        }
        let key = self
            .data_key(org, upload.id, upload.key_version, &upload.data_key)
            .await?;
        let blob = BlobRef {
            org: org.as_uuid(),
            id: upload.id,
            key: &key,
            size: upload.size,
        };
        let sha256 = self.blobs.sha256(&blob).await?;
        if sha256 != upload.sha256 {
            self.store.cancel_upload(ctx, id).await?;
            self.blobs.delete(org.as_uuid(), id).await?;
            return Err(FilesError::Mismatch("SHA-256"));
        }
        let finished = self.store.finish_upload(ctx, id, &sha256).await?;
        if finished.deduplicated {
            self.blobs.delete(org.as_uuid(), id).await?;
        }
        Ok(finished)
    }

    /// Seals and stores one file of a message from outside, under the org's current key, for
    /// [`Files::receive_mail`] to record (decision 0098). Nothing refers to it until then.
    ///
    /// # Errors
    /// If the org key cannot be had, or the blob cannot be written.
    pub async fn seal_received(
        &self,
        org: OrgId,
        name: &str,
        media_type: &str,
        content: &[u8],
    ) -> Result<ReceivedFile, FilesError> {
        let org_key = self.current_key(org).await?;
        let id = Uuid::now_v7();
        let key = DataKey::generate()?;
        let size = content.len() as u64;
        let blob = BlobRef {
            org: org.as_uuid(),
            id,
            key: &key,
            size,
        };
        for part in 0..part_count(size) {
            let start = part as usize * PART_SIZE;
            let end = (start + PART_SIZE).min(content.len());
            self.blobs
                .put_part(&blob, part, &content[start..end])
                .await?;
        }
        Ok(ReceivedFile {
            blob: NewBlob {
                id,
                sha256: Sha256::digest(content).into(),
                size,
                data_key: org_key.wrap(org.as_uuid(), id, &key)?,
                key_version: org_key.version(),
            },
            name: name.to_owned(),
            media_type: media_type.to_owned(),
        })
    }

    /// Stores a message from outside whose files [`Files::seal_received`] sealed (decision
    /// 0098). Blobs the org already held the same content of are removed; if the store
    /// refuses, every blob of the message is.
    ///
    /// # Errors
    /// As [`Store::receive_mail`]; or if a blob cannot be removed.
    pub async fn receive_mail(
        &self,
        org: OrgId,
        mail: ReceivedMail,
    ) -> Result<Received, FilesError> {
        let blobs: Vec<Uuid> = std::iter::once(&mail.original)
            .chain(&mail.html)
            .chain(&mail.attachments)
            .map(|f| f.blob.id)
            .collect();
        match self.store.receive_mail(org, mail).await {
            Ok(received) => {
                for blob in &received.duplicates {
                    self.blobs.delete(org.as_uuid(), *blob).await?;
                }
                Ok(received)
            }
            Err(refused) => {
                for blob in blobs {
                    self.blobs.delete(org.as_uuid(), blob).await?;
                }
                Err(refused.into())
            }
        }
    }

    /// Cancels one of the actor's uploads and removes what arrived.
    ///
    /// # Errors
    /// If the actor has no such upload.
    pub async fn cancel_upload(&self, ctx: &PermissionContext, id: Uuid) -> Result<(), FilesError> {
        let upload = self.store.cancel_upload(ctx, id).await?;
        self.blobs.delete(ctx.org().as_uuid(), upload.id).await?;
        Ok(())
    }

    /// Issues a download ticket for a version of a file, or its thumbnail or preview, bound to
    /// the session that asks.
    ///
    /// # Errors
    /// If the actor cannot view it.
    #[allow(
        clippy::too_many_arguments,
        reason = "a ticket's binding: who, where and what"
    )]
    pub async fn download_ticket(
        &self,
        ctx: &PermissionContext,
        device: DeviceId,
        session: Uuid,
        file: ObjectId,
        version: Option<u32>,
        rendition: Rendition,
    ) -> Result<(Ticket, Content, time::OffsetDateTime), FilesError> {
        let ticket = Ticket::generate()?;
        let (content, expires) = self
            .store
            .issue_download_ticket(
                ctx,
                device,
                session,
                &ticket.hash(),
                file,
                version,
                rendition,
            )
            .await?;
        Ok((ticket, content, expires))
    }

    /// Opens a download by its ticket, for the bytes `range` picks given the content's size:
    /// none means none of it can be served.
    ///
    /// # Errors
    /// [`FilesError::NoTicket`] if the ticket may not be used, [`FilesError::Unsatisfiable`] if
    /// `range` picks nothing.
    pub async fn open_download(
        &self,
        org: OrgId,
        ticket: &str,
        range: impl FnOnce(u64) -> Option<Range<u64>>,
    ) -> Result<Download, FilesError> {
        let hash = Ticket::hash_of(ticket).ok_or(FilesError::NoTicket)?;
        let content = self
            .store
            .download_for_ticket(org, &hash)
            .await
            .map_err(store_err)?;
        let key = Arc::new(
            self.data_key(
                org,
                content.blob.id,
                content.blob.key_version,
                &content.blob.data_key,
            )
            .await?,
        );
        let range = range(content.blob.size)
            .filter(|r| r.start <= r.end && r.end <= content.blob.size)
            .ok_or(FilesError::Unsatisfiable(content.blob.size))?;
        let body = self.blobs.read(
            org.as_uuid(),
            content.blob.id,
            key,
            content.blob.size,
            range.clone(),
        )?;
        Ok(Download {
            content,
            range,
            body,
        })
    }

    /// Ends a session's download tickets.
    ///
    /// # Errors
    /// If the store fails.
    pub async fn end_session(&self, org: OrgId, session: Uuid) -> Result<(), FilesError> {
        Ok(self.store.end_download_session(org, session).await?)
    }

    /// Runs a job that is the file service's (see [`JobKind::is_for_files`]).
    ///
    /// # Errors
    /// If the job fails and should be tried again.
    pub async fn run_job(&self, job: &Job) -> Result<(), FilesError> {
        let org = job
            .org
            .ok_or_else(|| FilesError::Invalid("a file job without an org".into()))?;
        match &job.kind {
            JobKind::ExpireUpload(upload) => {
                if self.store.expire_upload(org, *upload).await?.is_some() {
                    self.blobs.delete(org.as_uuid(), *upload).await?;
                }
                Ok(())
            }
            JobKind::Thumbnail { file, version } => self.make_thumbnail(org, *file, *version).await,
            JobKind::PurgeTrash => {
                // What the store purged, it names the blobs of: their rows and keys are gone,
                // and their bytes go from storage here (spec 4.7). In passes, so that one run
                // never holds the job too long; the next hour takes what is left.
                for _ in 0..PURGE_PASSES {
                    let purged = self.store.purge_trash(org, PURGE_OBJECTS).await?;
                    for blob in purged.blobs {
                        self.blobs.delete(org.as_uuid(), blob).await?;
                    }
                    if !purged.more {
                        break;
                    }
                }
                Ok(())
            }
            other => Err(FilesError::Invalid(format!(
                "`{}` is not a file service job",
                other.name()
            ))),
        }
    }

    /// Makes and stores a version's thumbnail, and an Office file's PDF preview (decision
    /// 0110): an image this service decodes itself; a PDF, Office file or video the preview
    /// converter opens, in its sandbox. A file nothing can be made of has none. Reads its text
    /// too, to search by (decision 0114): plain text here, a PDF's or Office file's in the
    /// converter, in the same run. What the version already has is left as it is.
    async fn make_thumbnail(
        &self,
        org: OrgId,
        file: ObjectId,
        version: u32,
    ) -> Result<(), FilesError> {
        let Some(work) = self.store.thumbnail_source(org, file, version).await? else {
            return Ok(());
        };
        let source = &work.content;
        let wants_thumbnail =
            work.wants_thumbnail && previewable(&source.media_type, source.blob.size);
        let reads = if work.wants_text {
            text_kind(&source.media_type, source.blob.size)
        } else {
            None
        };
        let mut made = None;
        let mut text = None;
        match preview_kind(&source.media_type) {
            Some(PreviewKind::Image) if wants_thumbnail => {
                let content = self.read_all(org, source).await?;
                made = decode(content).await?.map(|t| (t, None));
            }
            Some(kind @ (PreviewKind::Pdf | PreviewKind::Office | PreviewKind::Video))
                if wants_thumbnail || reads == Some(TextKind::Converted) =>
            {
                if let Some(socket) = &self.converter
                    && let Some(converted) = self.convert(org, source, kind, socket).await?
                {
                    made = converted.picture.map(|p| (p, converted.pdf));
                    text = (reads == Some(TextKind::Converted)).then_some(converted.text);
                }
            }
            _ => {}
        }
        if reads == Some(TextKind::Plain) {
            let start = self.read_start(org, source, MAX_TEXT).await?;
            text = Some(String::from_utf8_lossy(&start).into_owned());
        }
        if wants_thumbnail && let Some((made, pdf)) = made {
            self.record_thumbnail(org, file, version, &made, pdf.as_deref())
                .await?;
        }
        if let Some(text) = text {
            self.store.set_file_text(org, file, version, &text).await?;
        }
        Ok(())
    }

    /// Stores a thumbnail, and its preview if it has one, and records them on the version.
    async fn record_thumbnail(
        &self,
        org: OrgId,
        file: ObjectId,
        version: u32,
        made: &Thumbnail,
        pdf: Option<&[u8]>,
    ) -> Result<(), FilesError> {
        let org_key = self.current_key(org).await?;
        let blob = self.put_blob(org, &org_key, &made.bytes).await?;
        let preview = match pdf {
            Some(pdf) => Some(self.put_blob(org, &org_key, pdf).await?),
            None => None,
        };
        let unused = self
            .store
            .set_thumbnail(
                org,
                file,
                version,
                &NewThumbnail {
                    blob,
                    media_type: made.media_type,
                    width: made.width,
                    height: made.height,
                    preview,
                },
            )
            .await?;
        for id in unused {
            self.blobs.delete(org.as_uuid(), id).await?;
        }
        Ok(())
    }

    /// At most the first `most` bytes of a stored blob, opened a part at a time.
    async fn read_start(
        &self,
        org: OrgId,
        source: &Content,
        most: usize,
    ) -> Result<Vec<u8>, FilesError> {
        let key = self
            .data_key(
                org,
                source.blob.id,
                source.blob.key_version,
                &source.blob.data_key,
            )
            .await?;
        let blob = BlobRef {
            org: org.as_uuid(),
            id: source.blob.id,
            key: &key,
            size: source.blob.size,
        };
        let mut start = Vec::new();
        for part in 0..part_count(source.blob.size) {
            if start.len() >= most {
                break;
            }
            start.extend_from_slice(&self.blobs.part(&blob, part).await?);
        }
        start.truncate(most);
        Ok(start)
    }

    /// The whole of a stored blob, opened.
    async fn read_all(&self, org: OrgId, source: &Content) -> Result<Vec<u8>, FilesError> {
        let key = self
            .data_key(
                org,
                source.blob.id,
                source.blob.key_version,
                &source.blob.data_key,
            )
            .await?;
        let blob = BlobRef {
            org: org.as_uuid(),
            id: source.blob.id,
            key: &key,
            size: source.blob.size,
        };
        let mut content = Vec::with_capacity(usize::try_from(source.blob.size).unwrap_or(0));
        for part in 0..part_count(source.blob.size) {
            content.extend_from_slice(&self.blobs.part(&blob, part).await?);
        }
        Ok(content)
    }

    /// Sends a stored blob to the converter, a part at a time, and checks what comes back as
    /// the hostile thing it may be: the picture is decoded again here into the thumbnail, and
    /// a PDF is kept only for an Office file, and only if it is one. `None` if there is no
    /// converter to send it to; a file the converter could not open has no picture and no
    /// text.
    async fn convert(
        &self,
        org: OrgId,
        source: &Content,
        kind: PreviewKind,
        socket: &std::path::Path,
    ) -> Result<Option<Converted>, FilesError> {
        let Some(extension) = scribant_model::preview::extension(&source.media_type) else {
            return Ok(None);
        };
        let request = Request {
            kind: match kind {
                PreviewKind::Pdf | PreviewKind::Image => Kind::Pdf,
                PreviewKind::Office => Kind::Office,
                PreviewKind::Video => Kind::Video,
            },
            extension: extension.to_owned(),
            size: source.blob.size,
        };
        let key = self
            .data_key(
                org,
                source.blob.id,
                source.blob.key_version,
                &source.blob.data_key,
            )
            .await?;
        let blob = BlobRef {
            org: org.as_uuid(),
            id: source.blob.id,
            key: &key,
            size: source.blob.size,
        };
        let converted = tokio::time::timeout(CONVERT_TIMEOUT, async {
            let connection = match Connection::open(socket, &request).await {
                Ok(connection) => connection,
                // No folder for the socket: this install has no converter, as one from
                // before previews, so the file has none. A folder without a listening
                // socket is a converter starting or stopped, and the job is tried again.
                Err(scribant_converter::ProtocolError::Io(e))
                    if e.kind() == std::io::ErrorKind::NotFound
                        && socket.parent().is_some_and(|dir| !dir.exists()) =>
                {
                    return Ok(None);
                }
                Err(e) => return Err(FilesError::Converter(e.to_string())),
            };
            let mut connection = connection;
            for part in 0..part_count(source.blob.size) {
                let bytes = self.blobs.part(&blob, part).await?;
                connection
                    .send(&bytes)
                    .await
                    .map_err(|e| FilesError::Converter(e.to_string()))?;
            }
            connection
                .finish()
                .await
                .map(Some)
                .map_err(|e| FilesError::Converter(e.to_string()))
        })
        .await
        .map_err(|_| FilesError::Converter("it took too long".into()))??;
        let (picture, pdf, text) = match converted {
            None => return Ok(None),
            Some(Reply::Made { picture, pdf, text }) => (picture, pdf, text),
            Some(Reply::NotMade(why)) => {
                tracing::info!(%why, media_type = %source.media_type, "no preview of a file");
                return Ok(Some(Converted::default()));
            }
        };
        let made = decode(picture).await?;
        if made.is_none() {
            tracing::warn!("the preview converter sent a picture that does not decode");
        }
        let pdf = (kind == PreviewKind::Office && pdf.starts_with(b"%PDF-")).then_some(pdf);
        Ok(Some(Converted {
            picture: made,
            pdf,
            text,
        }))
    }

    /// Seals and stores `bytes` as a new blob of `org`'s, to be recorded.
    async fn put_blob(
        &self,
        org: OrgId,
        org_key: &OrgKey,
        bytes: &[u8],
    ) -> Result<NewBlob, FilesError> {
        let id = Uuid::now_v7();
        let key = DataKey::generate()?;
        let size = bytes.len() as u64;
        let blob = BlobRef {
            org: org.as_uuid(),
            id,
            key: &key,
            size,
        };
        for part in 0..part_count(size) {
            let start = part as usize * PART_SIZE;
            let end = (start + PART_SIZE).min(bytes.len());
            self.blobs.put_part(&blob, part, &bytes[start..end]).await?;
        }
        Ok(NewBlob {
            id,
            sha256: Sha256::digest(bytes).into(),
            size,
            data_key: org_key.wrap(org.as_uuid(), id, &key)?,
            key_version: org_key.version(),
        })
    }
}

/// What the converter made of a file, as checked here.
#[derive(Default)]
struct Converted {
    /// The thumbnail, if its picture decoded.
    picture: Option<Thumbnail>,
    /// An Office file's PDF.
    pdf: Option<Vec<u8>>,
    /// The text of its pages; empty if it has none, or could not be opened.
    text: String,
}

/// A thumbnail of an image, decoded off the async threads, as decoding is slow and the image
/// untrusted; `None` if it is not one this service decodes.
async fn decode(content: Vec<u8>) -> Result<Option<Thumbnail>, FilesError> {
    let made = tokio::task::spawn_blocking(move || thumbnail(&content))
        .await
        .map_err(|e| FilesError::Invalid(format!("the thumbnail task failed: {e}")))?;
    match made {
        Ok(made) => Ok(Some(made)),
        Err(NoThumbnail::Unsupported | NoThumbnail::Undecodable(_)) => Ok(None),
    }
}
