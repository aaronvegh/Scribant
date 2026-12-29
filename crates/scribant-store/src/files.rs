//! What the file service keeps in PostgreSQL (spec 5.9, 6.5, decision 0031): org file keys,
//! uploads in progress, blobs, file versions and download tickets.
//!
//! The content itself is in object storage, sealed by `scribant-files`; this module never sees
//! a key in the clear. Every operation a person starts is checked here like any other: an
//! upload needs what creating a file there (or editing the file) needs, at the start and again
//! at the finish, and a download needs `view`, checked when the ticket is issued and again when
//! it is used. A ticket is a bearer secret, kept only as its hash.

use scribant_authz::CoreVerb;
use scribant_model::{DeviceId, Object, ObjectId, OrgId, PrincipalId, builtin};
use serde_json::{Map, Value, json};
use sqlx::postgres::PgRow;
use sqlx::{Postgres, Row, Transaction};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::Store;
use crate::access::Authz;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::jobs::{self, JobKind};
use crate::journal::{self, Change, Reach};
use crate::objects::{
    NewObject, decl_of, fetch, patched, record_history, require_live, version_param, write_fields,
};

/// The plaintext in each uploaded part but the last (spec 5.9).
pub const PART_BYTES: u64 = 8 * 1024 * 1024;

/// How long an upload may take before it is abandoned and removed.
pub const UPLOAD_LIFETIME: Duration = Duration::hours(24);

/// How long a download ticket is valid (spec 5.9).
pub const DOWNLOAD_LIFETIME: Duration = Duration::minutes(5);

/// The number of parts an upload of `size` bytes has: at least one.
#[must_use]
pub const fn parts_for(size: u64) -> u64 {
    if size == 0 {
        1
    } else {
        size.div_ceil(PART_BYTES)
    }
}

/// One org file key, sealed by the master key (spec 6.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SealedFileKey {
    /// Its version; rotation adds one.
    pub version: u32,
    /// The key, sealed.
    pub sealed: Vec<u8>,
}

/// What an upload makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadTarget {
    /// A new file in this container.
    NewFile {
        /// The container.
        parent: ObjectId,
        /// The id the client chose for the file, so that a message can name it before it
        /// arrives (decision 0076); one is made when the upload finishes if `None`.
        id: Option<ObjectId>,
    },
    /// A new version of this file.
    NewVersion {
        /// The file.
        file: ObjectId,
    },
}

/// An upload to begin. The file service generates its id, ticket and data key.
#[derive(Debug, Clone)]
pub struct NewUpload {
    /// Its id, which becomes its blob's id unless the content is already stored.
    pub id: Uuid,
    /// The SHA-256 of its ticket.
    pub ticket_hash: [u8; 32],
    /// The device that began it.
    pub device: DeviceId,
    /// What it makes.
    pub target: UploadTarget,
    /// The file's name.
    pub name: String,
    /// The declared media type, such as `image/png`.
    pub media_type: String,
    /// The declared size in bytes.
    pub size: u64,
    /// The declared SHA-256 of the content.
    pub sha256: [u8; 32],
    /// The blob's data key, wrapped by the org key.
    pub data_key: Vec<u8>,
    /// The org key version that wrapped it.
    pub key_version: u32,
}

/// An upload in progress.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upload {
    /// Its id.
    pub id: Uuid,
    /// Its org.
    pub org: OrgId,
    /// Who began it.
    pub created_by: PrincipalId,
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
    /// The data key, wrapped.
    pub data_key: Vec<u8>,
    /// The org key version that wrapped it.
    pub key_version: u32,
    /// When it is abandoned.
    pub expires_at: OffsetDateTime,
    /// The parts that have arrived, in order.
    pub parts: Vec<u32>,
}

/// A finished upload.
#[derive(Debug, Clone)]
pub struct Finished {
    /// The file, as the uploader sees it.
    pub file: Object,
    /// The blob its new version uses.
    pub blob: Uuid,
    /// Whether the content was already stored, so the upload's own parts are not needed.
    pub deduplicated: bool,
}

/// One stored blob, enough to read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobInfo {
    /// Its id.
    pub id: Uuid,
    /// Its plaintext size.
    pub size: u64,
    /// Its data key, wrapped.
    pub data_key: Vec<u8>,
    /// The org key version that wrapped it.
    pub key_version: u32,
    /// The SHA-256 of its content, for the client to check what it received.
    pub sha256: [u8; 32],
}

/// What a download serves: one version of a file, or its thumbnail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Content {
    /// The file.
    pub file: ObjectId,
    /// The version.
    pub version: u32,
    /// The file's name at that version.
    pub name: String,
    /// The media type of what is served.
    pub media_type: String,
    /// The blob that holds it.
    pub blob: BlobInfo,
}

/// A version a `thumbnail` job works on, and what it still needs (decisions 0110, 0114).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionWork {
    /// The version's content.
    pub content: Content,
    /// It has no thumbnail yet.
    pub wants_thumbnail: bool,
    /// Its text has not been read yet.
    pub wants_text: bool,
}

/// Which of a file version's blobs is served (decision 0110).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Rendition {
    /// What was uploaded.
    Content,
    /// Its thumbnail, a PNG or JPEG of at most 512 pixels a side.
    Thumbnail,
    /// Its preview, a PDF made of an Office file.
    Preview,
}

impl Rendition {
    /// The rendition from a ticket's two flags.
    const fn of(thumbnail: bool, preview: bool) -> Self {
        match (thumbnail, preview) {
            (true, _) => Self::Thumbnail,
            (false, true) => Self::Preview,
            (false, false) => Self::Content,
        }
    }

    /// The error for a version without it.
    const fn missing(self, file: ObjectId) -> StoreError {
        match self {
            Self::Content => StoreError::NotFound(file),
            Self::Thumbnail => StoreError::NoThumbnail(file),
            Self::Preview => StoreError::NoPreview(file),
        }
    }
}

/// A new blob to record, such as a thumbnail.
#[derive(Debug, Clone)]
pub struct NewBlob {
    /// Its id, under which its parts are stored.
    pub id: Uuid,
    /// The SHA-256 of its content.
    pub sha256: [u8; 32],
    /// Its size.
    pub size: u64,
    /// Its data key, wrapped.
    pub data_key: Vec<u8>,
    /// The org key version that wrapped it.
    pub key_version: u32,
}

/// A file version's thumbnail, made by the file service.
#[derive(Debug, Clone)]
pub struct NewThumbnail {
    /// Its blob.
    pub blob: NewBlob,
    /// `image/png` or `image/jpeg`.
    pub media_type: &'static str,
    /// The original image's width.
    pub width: u32,
    /// The original image's height.
    pub height: u32,
    /// A PDF of the file, for an Office file (decision 0110), recorded with the thumbnail.
    pub preview: Option<NewBlob>,
}

pub(crate) fn u32_of(value: i32, what: &str) -> Result<u32> {
    u32::try_from(value).map_err(|_| StoreError::Corrupt(format!("{what} out of range")))
}

fn u64_of(value: i64, what: &str) -> Result<u64> {
    u64::try_from(value).map_err(|_| StoreError::Corrupt(format!("{what} out of range")))
}

pub(crate) fn i64_of(value: u64) -> Result<i64> {
    i64::try_from(value).map_err(|_| StoreError::UploadRefused("too large".into()))
}

fn hash_of(bytes: &[u8]) -> Result<[u8; 32]> {
    bytes
        .try_into()
        .map_err(|_| StoreError::Corrupt("a hash of the wrong length".into()))
}

pub(crate) fn hex(bytes: &[u8; 32]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Claims `id` for a new file an upload will make (decision 0076): a v7 id no object has, and no
/// other upload claims. The actor's own upload that has lapsed lets go of it, since the client
/// begins again with the same id; one still under way keeps it.
async fn claim_file_id(
    write: &mut crate::write::Write,
    ctx: &PermissionContext,
    id: ObjectId,
) -> Result<()> {
    if !id.is_v7() {
        return Err(StoreError::BadObjectId(id));
    }
    let taken = sqlx::query("SELECT 1 AS x FROM objects WHERE id = $1")
        .bind(id.as_uuid())
        .fetch_optional(&mut *write.tx)
        .await?
        .is_some();
    if taken {
        return Err(StoreError::BadObjectId(id));
    }
    let claim = sqlx::query(
        "SELECT id, created_by, expires_at <= $3 AS lapsed FROM uploads \
         WHERE org_id = $1 AND new_file_id = $2 FOR UPDATE",
    )
    .bind(ctx.org().as_uuid())
    .bind(id.as_uuid())
    .bind(write.now)
    .fetch_optional(&mut *write.tx)
    .await?;
    let Some(claim) = claim else {
        return Ok(());
    };
    let own = PrincipalId::from_uuid(claim.try_get("created_by")?) == ctx.actor();
    if !own {
        return Err(StoreError::BadObjectId(id));
    }
    if !claim.try_get::<bool, _>("lapsed")? {
        return Err(StoreError::UploadRefused(
            "an upload of this file is already under way".into(),
        ));
    }
    sqlx::query("UPDATE uploads SET new_file_id = NULL WHERE id = $1")
        .bind(claim.try_get::<Uuid, _>("id")?)
        .execute(&mut *write.tx)
        .await?;
    Ok(())
}

fn upload_row(row: &PgRow, org: OrgId) -> Result<Upload> {
    let parent: Option<Uuid> = row.try_get("parent_id")?;
    let file: Option<Uuid> = row.try_get("file_id")?;
    let new_file: Option<Uuid> = row.try_get("new_file_id")?;
    let target = match (parent, file) {
        (Some(parent), None) => UploadTarget::NewFile {
            parent: ObjectId::from_uuid(parent),
            id: new_file.map(ObjectId::from_uuid),
        },
        (None, Some(file)) => UploadTarget::NewVersion {
            file: ObjectId::from_uuid(file),
        },
        _ => return Err(StoreError::Corrupt("an upload with no target".into())),
    };
    let parts: Vec<i32> = row.try_get("parts")?;
    Ok(Upload {
        id: row.try_get("id")?,
        org,
        created_by: PrincipalId::from_uuid(row.try_get("created_by")?),
        target,
        name: row.try_get("name")?,
        media_type: row.try_get("media_type")?,
        size: u64_of(row.try_get("size")?, "upload size")?,
        sha256: hash_of(&row.try_get::<Vec<u8>, _>("sha256")?)?,
        data_key: row.try_get("data_key")?,
        key_version: u32_of(row.try_get("key_version")?, "key version")?,
        expires_at: row.try_get("expires_at")?,
        parts: parts
            .into_iter()
            .map(|p| u32_of(p, "part"))
            .collect::<Result<_>>()?,
    })
}

macro_rules! upload_columns {
    () => {
        "u.id, u.created_by, u.parent_id, u.file_id, u.new_file_id, u.name, u.media_type, u.size, \
         u.sha256, u.data_key, u.key_version, u.expires_at, \
         ARRAY(SELECT p.part FROM upload_parts p WHERE p.upload_id = u.id ORDER BY p.part) AS parts"
    };
}

/// An upload by id, locked for the rest of the transaction if `lock`.
async fn upload_by_id(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    id: Uuid,
    lock: bool,
) -> Result<Option<Upload>> {
    let query = if lock {
        sqlx::query(concat!(
            "SELECT ",
            upload_columns!(),
            " FROM uploads u WHERE u.id = $1 FOR UPDATE OF u"
        ))
    } else {
        sqlx::query(concat!(
            "SELECT ",
            upload_columns!(),
            " FROM uploads u WHERE u.id = $1"
        ))
    };
    query
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .map(|row| upload_row(&row, org))
        .transpose()
}

pub(crate) fn blob_row(row: &PgRow) -> Result<BlobInfo> {
    Ok(BlobInfo {
        id: row.try_get("blob_id")?,
        size: u64_of(row.try_get("blob_size")?, "blob size")?,
        data_key: row.try_get("data_key")?,
        key_version: u32_of(row.try_get("key_version")?, "key version")?,
        sha256: hash_of(&row.try_get::<Vec<u8>, _>("sha256")?)?,
    })
}

/// The body fields a file version sets, all of them system fields but the name.
fn version_fields(upload: &Upload, version: u32) -> Map<String, Value> {
    let mut fields = Map::new();
    fields.insert("name".into(), json!(upload.name));
    fields.insert("media_type".into(), json!(upload.media_type));
    fields.insert("size".into(), json!(upload.size));
    fields.insert("sha256".into(), json!(hex(&upload.sha256)));
    fields.insert("file_version".into(), json!(version));
    fields
}

/// Records an upload's content as the org's blob for `sha256`, or, if the org already holds the
/// same content, returns that blob instead (spec 5.9). Two uploads of the same content finishing
/// at once end with one blob.
async fn store_blob(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    upload: &Upload,
    sha256: &[u8; 32],
    now: OffsetDateTime,
) -> Result<Uuid> {
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO blobs (org_id, id, sha256, size, data_key, key_version, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) \
         ON CONFLICT (org_id, sha256) DO NOTHING RETURNING id",
    )
    .bind(org.as_uuid())
    .bind(upload.id)
    .bind(sha256.as_slice())
    .bind(i64_of(upload.size)?)
    .bind(&upload.data_key)
    .bind(i32::try_from(upload.key_version).map_err(|_| StoreError::Corrupt("key version".into()))?)
    .bind(now)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(id) = inserted {
        return Ok(id);
    }
    sqlx::query_scalar("SELECT id FROM blobs WHERE sha256 = $1 FOR SHARE")
        .bind(sha256.as_slice())
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| StoreError::Corrupt("a blob that conflicts but is not there".into()))
}

impl Store {
    /// `org`'s file key: the latest, or the one of `version`.
    ///
    /// # Errors
    /// If the store fails.
    #[tracing::instrument(skip(self))]
    pub async fn org_file_key(
        &self,
        org: OrgId,
        version: Option<u32>,
    ) -> Result<Option<SealedFileKey>> {
        let mut tx = self.begin(org).await?;
        let row = match version {
            Some(v) => {
                sqlx::query("SELECT version, sealed FROM org_file_keys WHERE version = $1")
                    .bind(i32::try_from(v).map_err(|_| StoreError::Corrupt("key version".into()))?)
                    .fetch_optional(&mut *tx)
                    .await?
            }
            None => {
                sqlx::query(
                    "SELECT version, sealed FROM org_file_keys ORDER BY version DESC LIMIT 1",
                )
                .fetch_optional(&mut *tx)
                .await?
            }
        };
        tx.commit().await?;
        row.map(|row| {
            Ok(SealedFileKey {
                version: u32_of(row.try_get("version")?, "key version")?,
                sealed: row.try_get("sealed")?,
            })
        })
        .transpose()
    }

    /// Stores a new org file key, unless one of that version already exists, as when two
    /// servers make the org's first key at once. Returns whether it was stored.
    ///
    /// # Errors
    /// If the store fails.
    #[tracing::instrument(skip(self, key), fields(version = key.version))]
    pub async fn add_org_file_key(&self, org: OrgId, key: &SealedFileKey) -> Result<bool> {
        let mut tx = self.begin(org).await?;
        let stored = sqlx::query(
            "INSERT INTO org_file_keys (org_id, version, sealed, created_at) VALUES ($1, $2, $3, coldline_now()) \
             ON CONFLICT DO NOTHING",
        )
        .bind(org.as_uuid())
        .bind(i32::try_from(key.version).map_err(|_| StoreError::Corrupt("key version".into()))?)
        .bind(&key.sealed)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            == 1;
        tx.commit().await?;
        Ok(stored)
    }

    /// Begins an upload (spec 5.9). Needs what creating the file in its container needs, or
    /// `edit` on the file for a new version. The name and type must be what a file may hold,
    /// and the size within the org's limit.
    ///
    /// # Errors
    /// If the actor may not, or anything about the upload is refused.
    #[tracing::instrument(skip(self, new), fields(org = %ctx.org(), size = new.size))]
    pub async fn begin_upload(&self, ctx: &PermissionContext, new: NewUpload) -> Result<Upload> {
        let mut write = self.write(ctx).await?;
        let limit: i64 = sqlx::query_scalar("SELECT max_file_bytes FROM orgs WHERE id = $1")
            .bind(ctx.org().as_uuid())
            .fetch_one(&mut *write.tx)
            .await?;
        if i64_of(new.size)? > limit {
            return Err(StoreError::UploadRefused(format!(
                "files in this org hold at most {limit} bytes"
            )));
        }
        let decl = decl_of(&write.registry, &builtin::file().at(1))?;
        // The body the upload would make, checked now so a bad name or type fails at once.
        let candidate = Value::Object({
            let mut fields = Map::new();
            fields.insert("name".into(), json!(new.name));
            fields.insert("media_type".into(), json!(new.media_type));
            fields.insert("size".into(), json!(new.size));
            fields.insert("sha256".into(), json!(hex(&new.sha256)));
            fields.insert("file_version".into(), json!(1));
            fields
        });
        scribant_model::validate_body(&decl, &candidate)?;
        let (parent, file, new_file) = match new.target {
            UploadTarget::NewFile { parent, id } => {
                write
                    .check_creatable(&NewObject::new(builtin::file(), parent, candidate), &decl)
                    .await?;
                if let Some(id) = id {
                    claim_file_id(&mut write, ctx, id).await?;
                }
                (Some(parent), None, id)
            }
            UploadTarget::NewVersion { file } => {
                let object = fetch(&mut write.tx, file).await?;
                if object.type_ref.name != builtin::file() {
                    return Err(StoreError::UploadRefused("only a file has versions".into()));
                }
                let object_decl = decl_of(&write.registry, &object.type_ref)?;
                write
                    .authz
                    .require(&mut write.tx, &object, &object_decl, CoreVerb::Edit)
                    .await?;
                require_live(&object)?;
                crate::library::refuse_if_checked_out(&object, ctx.actor())?;
                (None, Some(file), None)
            }
        };
        let expires_at = write.now + UPLOAD_LIFETIME;
        sqlx::query(
            "INSERT INTO uploads (org_id, id, ticket_hash, created_by, device_id, parent_id, file_id, name, \
             media_type, size, sha256, data_key, key_version, created_at, expires_at, new_file_id) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)",
        )
        .bind(ctx.org().as_uuid())
        .bind(new.id)
        .bind(new.ticket_hash.as_slice())
        .bind(ctx.actor().as_uuid())
        .bind(new.device.as_uuid())
        .bind(parent.map(|p: ObjectId| p.as_uuid()))
        .bind(file.map(|f: ObjectId| f.as_uuid()))
        .bind(&new.name)
        .bind(&new.media_type)
        .bind(i64_of(new.size)?)
        .bind(new.sha256.as_slice())
        .bind(&new.data_key)
        .bind(i32::try_from(new.key_version).map_err(|_| StoreError::Corrupt("key version".into()))?)
        .bind(write.now)
        .bind(expires_at)
        .bind(new_file.map(|f: ObjectId| f.as_uuid()))
        .execute(&mut *write.tx)
        .await?;
        jobs::enqueue(
            &mut write.tx,
            Some(ctx.org()),
            &JobKind::ExpireUpload(new.id),
            expires_at,
        )
        .await?;
        let upload = upload_by_id(&mut write.tx, ctx.org(), new.id, false)
            .await?
            .ok_or_else(|| StoreError::Corrupt("an upload just made is gone".into()))?;
        write.commit().await?;
        Ok(upload)
    }

    /// The upload a ticket is for, if the ticket may still be used: the upload has not
    /// expired, and its device and user are still active. Used before each part is stored.
    ///
    /// # Errors
    /// [`StoreError::NoSuchTicket`] if not, or if the store fails.
    #[tracing::instrument(skip(self, ticket_hash))]
    pub async fn upload_for_ticket(&self, org: OrgId, ticket_hash: &[u8; 32]) -> Result<Upload> {
        let mut tx = self.begin(org).await?;
        let row = sqlx::query(concat!(
            "SELECT ",
            upload_columns!(),
            " FROM uploads u \
             JOIN devices d ON d.id = u.device_id AND d.state = 'active' \
             JOIN users usr ON usr.id = u.created_by AND usr.active \
             WHERE u.ticket_hash = $1 AND u.expires_at > coldline_now()"
        ))
        .bind(ticket_hash.as_slice())
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        row.map(|row| upload_row(&row, org))
            .transpose()?
            .ok_or(StoreError::NoSuchTicket)
    }

    /// Records that part `part` of an upload is stored.
    ///
    /// # Errors
    /// If the part is out of range, or the store fails.
    #[tracing::instrument(skip(self))]
    pub async fn record_part(&self, org: OrgId, upload: Uuid, part: u32) -> Result<()> {
        let mut tx = self.begin(org).await?;
        sqlx::query(
            "INSERT INTO upload_parts (org_id, upload_id, part, stored_at) VALUES ($1, $2, $3, coldline_now()) \
             ON CONFLICT (org_id, upload_id, part) DO UPDATE SET stored_at = EXCLUDED.stored_at",
        )
        .bind(org.as_uuid())
        .bind(upload)
        .bind(i32::try_from(part).map_err(|_| StoreError::UploadRefused("no such part".into()))?)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// One of the actor's own uploads, with the parts that have arrived, for resuming it.
    ///
    /// # Errors
    /// [`StoreError::NoSuchUpload`] if the actor has no such upload, or if the store fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn upload(&self, ctx: &PermissionContext, id: Uuid) -> Result<Upload> {
        let mut tx = self.begin(ctx.org()).await?;
        Self::require_member(&mut tx, ctx).await?;
        let upload = upload_by_id(&mut tx, ctx.org(), id, false).await?;
        tx.commit().await?;
        upload
            .filter(|u| u.created_by == ctx.actor())
            .ok_or(StoreError::NoSuchUpload(id))
    }

    /// Cancels one of the actor's own uploads. Returns it, so its parts can be removed.
    ///
    /// # Errors
    /// [`StoreError::NoSuchUpload`] if the actor has no such upload, or if the store fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn cancel_upload(&self, ctx: &PermissionContext, id: Uuid) -> Result<Upload> {
        let mut tx = self.begin(ctx.org()).await?;
        let upload = upload_by_id(&mut tx, ctx.org(), id, true)
            .await?
            .filter(|u| u.created_by == ctx.actor())
            .ok_or(StoreError::NoSuchUpload(id))?;
        sqlx::query("DELETE FROM uploads WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(upload)
    }

    /// Removes an expired upload, for its job. Returns it if it was still there, so its parts
    /// can be removed; `None` if it had been finished or cancelled.
    ///
    /// # Errors
    /// [`StoreError::JobNotDue`] if it has not expired, or if the store fails.
    #[tracing::instrument(skip(self))]
    pub async fn expire_upload(&self, org: OrgId, id: Uuid) -> Result<Option<Upload>> {
        let mut tx = self.begin(org).await?;
        let Some(upload) = upload_by_id(&mut tx, org, id, true).await? else {
            tx.commit().await?;
            return Ok(None);
        };
        if upload.expires_at > self.now() {
            return Err(StoreError::JobNotDue);
        }
        sqlx::query("DELETE FROM uploads WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(Some(upload))
    }

    /// Finishes one of the actor's uploads, whose content the file service has read back and
    /// hashed as `sha256` (spec 5.9). Checks every part has arrived and the hash is the one
    /// declared; then, in one transaction, stores the blob (or uses the org's copy of the same
    /// content), creates the file or its new version with the same checks as any create or
    /// update, and queues its thumbnail.
    ///
    /// # Errors
    /// If the upload is not the actor's, is incomplete or does not match, or the actor may no
    /// longer create or edit the file.
    #[tracing::instrument(skip(self, sha256), fields(org = %ctx.org()))]
    pub async fn finish_upload(
        &self,
        ctx: &PermissionContext,
        id: Uuid,
        sha256: &[u8; 32],
    ) -> Result<Finished> {
        let mut write = self.write(ctx).await?;
        let upload = upload_by_id(&mut write.tx, ctx.org(), id, true)
            .await?
            .filter(|u| u.created_by == ctx.actor())
            .ok_or(StoreError::NoSuchUpload(id))?;
        let expected = parts_for(upload.size);
        let missing = (0..expected)
            .filter(|p| u32::try_from(*p).is_ok_and(|p| upload.parts.binary_search(&p).is_err()))
            .count();
        if missing > 0 {
            return Err(StoreError::UploadIncomplete(missing));
        }
        if *sha256 != upload.sha256 {
            return Err(StoreError::UploadMismatch);
        }
        let blob = store_blob(&mut write.tx, ctx.org(), &upload, sha256, write.now).await?;
        let (file, version) = match upload.target {
            UploadTarget::NewFile { parent, id } => {
                let body = Value::Object(version_fields(&upload, 1));
                let mut new = NewObject::new(builtin::file(), parent, body);
                new.id = id;
                let file = write.create_as_platform(new).await?;
                (file, 1)
            }
            UploadTarget::NewVersion { file } => {
                let current = fetch(&mut write.tx, file).await?;
                // Someone may have checked it out since the upload began (decision 0109).
                crate::library::refuse_if_checked_out(&current, ctx.actor())?;
                let version = current
                    .body
                    .get("file_version")
                    .and_then(Value::as_u64)
                    .and_then(|v| u32::try_from(v).ok())
                    .ok_or_else(|| StoreError::Corrupt("a file with no version".into()))?
                    + 1;
                let mut patch = version_fields(&upload, version);
                for gone in ["width", "height", "thumbnail"] {
                    patch.insert(gone.into(), Value::Null);
                }
                let file = write
                    .update_as_platform(file, current.version, &patch)
                    .await?;
                (file, version)
            }
        };
        sqlx::query(
            "INSERT INTO file_versions (org_id, file_id, version, blob_id, name, media_type, created_by, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(ctx.org().as_uuid())
        .bind(file.id.as_uuid())
        .bind(i32::try_from(version).map_err(|_| StoreError::Corrupt("file version".into()))?)
        .bind(blob)
        .bind(&upload.name)
        .bind(&upload.media_type)
        .bind(ctx.actor().as_uuid())
        .bind(write.now)
        .execute(&mut *write.tx)
        .await?;
        sqlx::query("DELETE FROM uploads WHERE id = $1")
            .bind(id)
            .execute(&mut *write.tx)
            .await?;
        if scribant_model::preview::worked_on(&upload.media_type, upload.size) {
            jobs::enqueue(
                &mut write.tx,
                Some(ctx.org()),
                &JobKind::Thumbnail {
                    file: file.id,
                    version,
                },
                write.now,
            )
            .await?;
        }
        write.commit().await?;
        Ok(Finished {
            file,
            blob,
            deduplicated: blob != upload.id,
        })
    }

    /// What one version of a file holds, or its thumbnail or preview, for someone who can view
    /// it; the latest version when `version` is `None`.
    async fn content_in(
        tx: &mut Transaction<'_, Postgres>,
        authz: &Authz,
        registry: &scribant_model::TypeRegistry,
        file: ObjectId,
        version: Option<u32>,
        rendition: Rendition,
    ) -> Result<Content> {
        let object = fetch(tx, file).await?;
        let decl = decl_of(registry, &object.type_ref)?;
        authz.require(tx, &object, &decl, CoreVerb::View).await?;
        if object.type_ref.name != builtin::file() {
            return Err(StoreError::NotFound(file));
        }
        let version = match version {
            Some(v) => i32::try_from(v).map_err(|_| StoreError::NotFound(file))?,
            None => sqlx::query_scalar("SELECT max(version) FROM file_versions WHERE file_id = $1")
                .bind(file.as_uuid())
                .fetch_one(&mut **tx)
                .await
                .map(|v: Option<i32>| v.unwrap_or(0))?,
        };
        let which: i16 = match rendition {
            Rendition::Content => 0,
            Rendition::Thumbnail => 1,
            Rendition::Preview => 2,
        };
        let row = sqlx::query(
            "SELECT v.version, v.name, \
             CASE $3 WHEN 1 THEN v.thumbnail_type WHEN 2 THEN v.preview_type ELSE v.media_type END AS media_type, \
             b.id AS blob_id, b.size AS blob_size, b.data_key, b.key_version, b.sha256 \
             FROM file_versions v JOIN blobs b ON b.id = \
             CASE $3 WHEN 1 THEN v.thumbnail_id WHEN 2 THEN v.preview_id ELSE v.blob_id END \
             WHERE v.file_id = $1 AND v.version = $2",
        )
        .bind(file.as_uuid())
        .bind(version)
        .bind(which)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(rendition.missing(file))?;
        Ok(Content {
            file,
            version: u32_of(row.try_get("version")?, "file version")?,
            name: row.try_get("name")?,
            media_type: row.try_get("media_type")?,
            blob: blob_row(&row)?,
        })
    }

    /// Issues a download ticket for one version of a file, or its thumbnail or preview (spec
    /// 5.9, decision 0110). Needs
    /// `view`. The ticket lasts five minutes, and only while the session that asked for it
    /// does: the session's end removes it.
    ///
    /// # Errors
    /// If the actor cannot view the file, or there is no such version or thumbnail.
    #[allow(
        clippy::too_many_arguments,
        reason = "a ticket's binding: who, where and what"
    )]
    #[tracing::instrument(skip(self, ticket_hash), fields(org = %ctx.org()))]
    pub async fn issue_download_ticket(
        &self,
        ctx: &PermissionContext,
        device: DeviceId,
        session: Uuid,
        ticket_hash: &[u8; 32],
        file: ObjectId,
        version: Option<u32>,
        rendition: Rendition,
    ) -> Result<(Content, OffsetDateTime)> {
        let mut tx = self.begin(ctx.org()).await?;
        let now = self.now();
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, now).await?;
        let content =
            Self::content_in(&mut tx, &authz, &registry, file, version, rendition).await?;
        let expires_at = now + DOWNLOAD_LIFETIME;
        sqlx::query(
            "INSERT INTO download_tickets (org_id, ticket_hash, file_id, version, thumbnail, preview, user_id, device_id, session_id, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $10, $6, $7, $8, $9)",
        )
        .bind(ctx.org().as_uuid())
        .bind(ticket_hash.as_slice())
        .bind(file.as_uuid())
        .bind(i32::try_from(content.version).map_err(|_| StoreError::Corrupt("file version".into()))?)
        .bind(rendition == Rendition::Thumbnail)
        .bind(ctx.actor().as_uuid())
        .bind(device.as_uuid())
        .bind(session)
        .bind(expires_at)
        .bind(rendition == Rendition::Preview)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok((content, expires_at))
    }

    /// What a download ticket serves, if it may still be used: unexpired, its device and user
    /// still active, and the user still able to view the file.
    ///
    /// # Errors
    /// [`StoreError::NoSuchTicket`] if not, or if the store fails.
    #[tracing::instrument(skip(self, ticket_hash))]
    pub async fn download_for_ticket(&self, org: OrgId, ticket_hash: &[u8; 32]) -> Result<Content> {
        let mut tx = self.begin(org).await?;
        let row = sqlx::query(
            "SELECT t.file_id, t.version, t.thumbnail, t.preview, t.user_id FROM download_tickets t \
             JOIN devices d ON d.id = t.device_id AND d.state = 'active' \
             JOIN users usr ON usr.id = t.user_id AND usr.active \
             WHERE t.ticket_hash = $1 AND t.expires_at > coldline_now()",
        )
        .bind(ticket_hash.as_slice())
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(StoreError::NoSuchTicket)?;
        let ctx = PermissionContext::new(org, PrincipalId::from_uuid(row.try_get("user_id")?));
        let file = ObjectId::from_uuid(row.try_get("file_id")?);
        let version = u32_of(row.try_get("version")?, "file version")?;
        let rendition = Rendition::of(row.try_get("thumbnail")?, row.try_get("preview")?);
        let now = self.now();
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, &ctx, &registry, now).await?;
        let content = Self::content_in(&mut tx, &authz, &registry, file, Some(version), rendition)
            .await
            .map_err(|e| match e {
                StoreError::NotFound(_)
                | StoreError::Forbidden { .. }
                | StoreError::NoThumbnail(_)
                | StoreError::NoPreview(_) => StoreError::NoSuchTicket,
                other => other,
            })?;
        tx.commit().await?;
        Ok(content)
    }

    /// The current version of a file, to read as the actor, such as an image a document shows
    /// when it is exported (decision 0111). Needs `view`.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] if it is not a file the actor can see; or if the store fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn file_content(&self, ctx: &PermissionContext, file: ObjectId) -> Result<Content> {
        let mut tx = self.begin(ctx.org()).await?;
        let now = self.now();
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, now).await?;
        let content =
            Self::content_in(&mut tx, &authz, &registry, file, None, Rendition::Content).await?;
        tx.commit().await?;
        Ok(content)
    }

    /// Removes the download tickets a session issued, when it ends.
    ///
    /// # Errors
    /// If the store fails.
    #[tracing::instrument(skip(self))]
    pub async fn end_download_session(&self, org: OrgId, session: Uuid) -> Result<()> {
        let mut tx = self.begin(org).await?;
        sqlx::query(
            "DELETE FROM download_tickets WHERE session_id = $1 OR expires_at <= coldline_now()",
        )
        .bind(session)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// The content a thumbnail job reads: the version, if it is still there and has no
    /// thumbnail yet or its text has not been read, with which it lacks. For the job, with no
    /// actor.
    ///
    /// # Errors
    /// If the store fails.
    #[tracing::instrument(skip(self))]
    pub async fn thumbnail_source(
        &self,
        org: OrgId,
        file: ObjectId,
        version: u32,
    ) -> Result<Option<VersionWork>> {
        let mut tx = self.begin(org).await?;
        let row = sqlx::query(
            "SELECT v.version, v.name, v.media_type, b.id AS blob_id, b.size AS blob_size, b.data_key, b.key_version, b.sha256, \
             v.thumbnail_id IS NULL AS wants_thumbnail, v.text IS NULL AS wants_text \
             FROM file_versions v JOIN blobs b ON b.id = v.blob_id \
             WHERE v.file_id = $1 AND v.version = $2 AND (v.thumbnail_id IS NULL OR v.text IS NULL)",
        )
        .bind(file.as_uuid())
        .bind(i32::try_from(version).map_err(|_| StoreError::Corrupt("file version".into()))?)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        row.map(|row| {
            Ok(VersionWork {
                content: Content {
                    file,
                    version,
                    name: row.try_get("name")?,
                    media_type: row.try_get("media_type")?,
                    blob: blob_row(&row)?,
                },
                wants_thumbnail: row.try_get("wants_thumbnail")?,
                wants_text: row.try_get("wants_text")?,
            })
        })
        .transpose()
    }

    /// Records the text read from a version, to search by (decision 0114): empty for a file
    /// with none, and at most [`scribant_model::preview::MAX_TEXT`] bytes, cut at a character.
    /// The first reading stands. If it is the file's current version, the change is recorded
    /// on the file, with no actor, for the index to read it again; the file itself, and its
    /// version, are unchanged.
    ///
    /// # Errors
    /// If the store fails.
    #[tracing::instrument(skip(self, text), fields(bytes = text.len()))]
    pub async fn set_file_text(
        &self,
        org: OrgId,
        file: ObjectId,
        version: u32,
        text: &str,
    ) -> Result<()> {
        let (mut tx, _) = self.begin_write(org).await?;
        let version_i =
            i32::try_from(version).map_err(|_| StoreError::Corrupt("file version".into()))?;
        // PostgreSQL's text holds no NUL.
        let text = scribant_model::preview::text_start(text).replace('\0', "");
        let updated = sqlx::query(
            "UPDATE file_versions SET text = $3 WHERE file_id = $1 AND version = $2 AND text IS NULL",
        )
        .bind(file.as_uuid())
        .bind(version_i)
        .bind(&text)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if updated == 1 {
            let object = fetch(&mut tx, file).await?;
            let current = object.body.get("file_version").and_then(Value::as_u64);
            if current == Some(u64::from(version)) && !text.is_empty() {
                journal::record(
                    &mut tx,
                    org,
                    None,
                    Change {
                        kind: "text_read",
                        object: Some(&object),
                        principal: None,
                        reach: Reach::None,
                        properties: None,
                        details: json!({ "file_version": version }),
                    },
                )
                .await?;
            }
        }
        tx.commit().await?;
        Ok(())
    }

    /// Records a version's thumbnail, and its preview if it has one, together; and, if it is
    /// the file's current version, puts the image's size in the file's body for clients to lay
    /// it out. Returns, of the thumbnail's blob and the preview's, those whose new parts are
    /// not needed: their content was already stored, or the version already had a thumbnail.
    /// For the job, with no actor; the change is recorded with none.
    ///
    /// # Errors
    /// If the store fails.
    #[tracing::instrument(skip(self, thumbnail))]
    pub async fn set_thumbnail(
        &self,
        org: OrgId,
        file: ObjectId,
        version: u32,
        thumbnail: &NewThumbnail,
    ) -> Result<Vec<Uuid>> {
        let (mut tx, now) = self.begin_write(org).await?;
        let version_i =
            i32::try_from(version).map_err(|_| StoreError::Corrupt("file version".into()))?;
        let new_ids = || {
            std::iter::once(thumbnail.blob.id)
                .chain(thumbnail.preview.as_ref().map(|p| p.id))
                .collect()
        };
        // The version first, locked: if it is gone or already has its thumbnail, nothing new is
        // recorded, so no blob is left whose parts the caller removes.
        let wanted: Option<bool> = sqlx::query_scalar(
            "SELECT thumbnail_id IS NULL FROM file_versions WHERE file_id = $1 AND version = $2 FOR UPDATE",
        )
        .bind(file.as_uuid())
        .bind(version_i)
        .fetch_optional(&mut *tx)
        .await?;
        if wanted != Some(true) {
            tx.commit().await?;
            return Ok(new_ids());
        }
        let blob = record_blob(&mut tx, org, &thumbnail.blob, now).await?;
        let preview = match &thumbnail.preview {
            Some(preview) => Some(record_blob(&mut tx, org, preview, now).await?),
            None => None,
        };
        let updated = sqlx::query(
            "UPDATE file_versions SET thumbnail_id = $3, thumbnail_type = $4, width = $5, height = $6, \
             preview_id = $7, preview_type = CASE WHEN $7::uuid IS NULL THEN NULL ELSE 'application/pdf' END \
             WHERE file_id = $1 AND version = $2 AND thumbnail_id IS NULL",
        )
        .bind(file.as_uuid())
        .bind(version_i)
        .bind(blob)
        .bind(thumbnail.media_type)
        .bind(i32::try_from(thumbnail.width).map_err(|_| StoreError::Corrupt("width".into()))?)
        .bind(i32::try_from(thumbnail.height).map_err(|_| StoreError::Corrupt("height".into()))?)
        .bind(preview)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if updated != 1 {
            return Err(StoreError::Corrupt(
                "a locked file version did not update".into(),
            ));
        }
        {
            let mut object = fetch(&mut tx, file).await?;
            let current = object.body.get("file_version").and_then(Value::as_u64);
            if current == Some(u64::from(version)) {
                let registry = Self::load_registry(&mut tx).await?;
                let decl = decl_of(&registry, &object.type_ref)?;
                let mut patch = Map::new();
                patch.insert("thumbnail".into(), json!(true));
                patch.insert("width".into(), json!(thumbnail.width));
                patch.insert("height".into(), json!(thumbnail.height));
                let body =
                    scribant_model::validate_body(&decl, &patched(&object.body, &patch))?.body;
                let changes = crate::objects::diff(&object.body, &body);
                object.body = body;
                object.version += 1;
                sqlx::query("UPDATE objects SET body = $2, version = $3 WHERE id = $1")
                    .bind(file.as_uuid())
                    .bind(&object.body)
                    .bind(version_param(object.version)?)
                    .execute(&mut *tx)
                    .await?;
                write_fields(&mut tx, &decl, &object).await?;
                record_history(&mut tx, &decl, &object, "update", changes).await?;
                journal::record(
                    &mut tx,
                    org,
                    None,
                    Change {
                        kind: "update",
                        object: Some(&object),
                        principal: None,
                        reach: Reach::None,
                        properties: Some(vec![
                            "body.thumbnail".into(),
                            "body.width".into(),
                            "body.height".into(),
                        ]),
                        details: json!({ "fields": ["thumbnail", "width", "height"], "file_version": version }),
                    },
                )
                .await?;
            }
        }
        tx.commit().await?;
        let mut unused = Vec::new();
        if blob != thumbnail.blob.id {
            unused.push(thumbnail.blob.id);
        }
        if let (Some(new), Some(stored)) = (&thumbnail.preview, preview)
            && stored != new.id
        {
            unused.push(new.id);
        }
        Ok(unused)
    }
}

/// Records a blob, or finds the org's copy of the same content. Returns the blob's id. Two
/// writers recording the same content at once end with one blob.
pub(crate) async fn record_blob(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    blob: &NewBlob,
    now: OffsetDateTime,
) -> Result<Uuid> {
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO blobs (org_id, id, sha256, size, data_key, key_version, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) \
         ON CONFLICT (org_id, sha256) DO NOTHING RETURNING id",
    )
    .bind(org.as_uuid())
    .bind(blob.id)
    .bind(blob.sha256.as_slice())
    .bind(i64_of(blob.size)?)
    .bind(&blob.data_key)
    .bind(i32::try_from(blob.key_version).map_err(|_| StoreError::Corrupt("key version".into()))?)
    .bind(now)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(id) = inserted {
        return Ok(id);
    }
    sqlx::query_scalar("SELECT id FROM blobs WHERE sha256 = $1 FOR SHARE")
        .bind(blob.sha256.as_slice())
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| StoreError::Corrupt("a blob that conflicts but is not there".into()))
}
