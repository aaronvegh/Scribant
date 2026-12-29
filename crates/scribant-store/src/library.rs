//! Files kept as a library (spec 8.4, decision 0109): each member's My files, a file's versions
//! listed and restored, and the check-out lock.
//!
//! - **My files** is a container of its own type in the org root, one per user, made the first
//!   time they ask. It is owned by them and inherits nothing, so only they see it, and what is
//!   in it is shared one item at a time. It is never moved, trashed, shared as a whole or given
//!   another owner.
//! - **A restored version** is a new version whose content is an earlier one's: the history
//!   keeps everything, and the file keeps its current name.
//! - **Check-out** names who holds the file in its body, as system fields, so every client
//!   shows it. While someone holds it, nobody else adds a version, by upload or restore; renames
//!   and moves are not content, and stay open. The holder checks it in, or someone who may
//!   manage the file does for them.

use scribant_authz::CoreVerb;
use scribant_model::{Object, ObjectId, PrincipalId, State, builtin, validate_body};
use serde_json::{Map, Value, json};
use sqlx::Row;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::Store;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::files::{hex, u32_of};
use crate::jobs::{self, JobKind};
use crate::journal::Reach;
use crate::objects::{self, decl_of, fetch, record_history, require_live};
use crate::write::Write;

/// One version of a file, as its versions list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileVersion {
    /// Its number, from 1.
    pub version: u32,
    /// The file's name when it was made.
    pub name: String,
    /// Its media type.
    pub media_type: String,
    /// Its size in bytes.
    pub size: u64,
    /// The SHA-256 of its content.
    pub sha256: [u8; 32],
    /// Who made it: by uploading, or by restoring an earlier one.
    pub created_by: PrincipalId,
    /// When.
    pub created_at: OffsetDateTime,
    /// The version it restored, if it was made that way.
    pub restored_from: Option<u32>,
    /// Whether it has a thumbnail.
    pub thumbnail: bool,
}

/// Refuses the generic changes to someone's My files: moving, trashing, sharing it whole,
/// changing its inheritance or its owner (decision 0109).
pub(crate) fn refuse_if_my_files(object: &Object) -> Result<()> {
    if object.type_ref.name == builtin::my_files() {
        Err(StoreError::MyFiles)
    } else {
        Ok(())
    }
}

/// Who holds the file checked out, if anyone.
pub(crate) fn checked_out_by(file: &Object) -> Option<PrincipalId> {
    file.body
        .get("checked_out_by")
        .and_then(Value::as_str)
        .and_then(|p| p.parse().ok())
}

/// Refuses a new version of `file` from `actor` while someone else has it checked out.
pub(crate) fn refuse_if_checked_out(file: &Object, actor: PrincipalId) -> Result<()> {
    match checked_out_by(file) {
        Some(by) if by != actor => Err(StoreError::CheckedOut { by }),
        _ => Ok(()),
    }
}

/// The file `id` names, live, or a refusal.
async fn live_file(write: &mut Write, id: ObjectId) -> Result<Object> {
    let object = fetch(&mut write.tx, id).await?;
    let decl = decl_of(&write.registry, &object.type_ref)?;
    write
        .authz
        .require(&mut write.tx, &object, &decl, CoreVerb::View)
        .await?;
    if object.type_ref.name != builtin::file() {
        return Err(StoreError::NotFound(id));
    }
    Ok(object)
}

impl Store {
    /// The actor's My files, made now if they have none (decision 0109).
    ///
    /// # Errors
    /// If the actor is not an active user of the org, or the database fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn my_files(&self, ctx: &PermissionContext) -> Result<Object> {
        let mut write = self.write(ctx).await?;
        let object = write.my_files().await?;
        write.commit().await?;
        Ok(object)
    }

    /// A file's versions, newest first. Needs `view`.
    ///
    /// # Errors
    /// If the file does not exist, is not a file, or the actor cannot see it.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn file_versions(
        &self,
        ctx: &PermissionContext,
        file: ObjectId,
    ) -> Result<Vec<FileVersion>> {
        let mut write = self.write(ctx).await?;
        live_file(&mut write, file).await?;
        let rows = sqlx::query(
            "SELECT v.version, v.name, v.media_type, b.size, b.sha256, v.created_by, v.created_at, \
             v.restored_from, v.thumbnail_id IS NOT NULL AS thumbnail \
             FROM file_versions v JOIN blobs b ON b.id = v.blob_id \
             WHERE v.file_id = $1 ORDER BY v.version DESC",
        )
        .bind(file.as_uuid())
        .fetch_all(&mut *write.tx)
        .await?;
        write.tx.commit().await?;
        rows.iter()
            .map(|row| {
                let sha256: Vec<u8> = row.try_get("sha256")?;
                let sha256: [u8; 32] = sha256
                    .try_into()
                    .map_err(|_| StoreError::Corrupt("a hash of the wrong length".into()))?;
                let size: i64 = row.try_get("size")?;
                Ok(FileVersion {
                    version: u32_of(row.try_get("version")?, "file version")?,
                    name: row.try_get("name")?,
                    media_type: row.try_get("media_type")?,
                    size: u64::try_from(size)
                        .map_err(|_| StoreError::Corrupt("blob size out of range".into()))?,
                    sha256,
                    created_by: PrincipalId::from_uuid(row.try_get("created_by")?),
                    created_at: row.try_get("created_at")?,
                    restored_from: row
                        .try_get::<Option<i32>, _>("restored_from")?
                        .map(|v| u32_of(v, "restored version"))
                        .transpose()?,
                    thumbnail: row.try_get("thumbnail")?,
                })
            })
            .collect()
    }

    /// Restores one of a file's earlier versions: a new version with its content, keeping the
    /// file's current name. Needs `edit` on a live file that nobody else has checked out.
    ///
    /// # Errors
    /// If the actor may not, the file has no such version or that version is the current one,
    /// or someone else has it checked out ([`StoreError::CheckedOut`]).
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn restore_file_version(
        &self,
        ctx: &PermissionContext,
        file: ObjectId,
        version: u32,
    ) -> Result<Object> {
        let mut write = self.write(ctx).await?;
        let object = write.restore_file_version(file, version).await?;
        write.commit().await?;
        Ok(object)
    }

    /// Checks a file out to the actor, so that only they add versions until they check it in.
    /// Needs `edit` on a live file. Checking out a file the actor already holds changes
    /// nothing.
    ///
    /// # Errors
    /// If the actor may not, or someone else has it ([`StoreError::CheckedOut`]).
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn check_out_file(&self, ctx: &PermissionContext, file: ObjectId) -> Result<Object> {
        let mut write = self.write(ctx).await?;
        let object = write.check_out_file(file).await?;
        write.commit().await?;
        Ok(object)
    }

    /// Checks a file in, so anyone who may edit it adds versions again. Its holder may; so may
    /// anyone who may manage it, for a holder who is away. Checking in a file nobody holds
    /// changes nothing.
    ///
    /// # Errors
    /// If the actor may not.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn check_in_file(&self, ctx: &PermissionContext, file: ObjectId) -> Result<Object> {
        let mut write = self.write(ctx).await?;
        let object = write.check_in_file(file).await?;
        write.commit().await?;
        Ok(object)
    }
}

impl Write {
    /// The actor's My files. See [`Store::my_files`].
    pub(crate) async fn my_files(&mut self) -> Result<Object> {
        if !self.authz.subject.active {
            return Err(StoreError::Forbidden {
                action: "use the org".into(),
                object: None,
            });
        }
        let user = self.ctx.actor();
        // The user's row is locked, so two requests at once make one.
        let kept: Option<Uuid> =
            sqlx::query_scalar("SELECT my_files FROM users WHERE id = $1 FOR UPDATE")
                .bind(user.as_uuid())
                .fetch_optional(&mut *self.tx)
                .await?
                .ok_or(StoreError::UnknownActor(user))?;
        if let Some(id) = kept {
            return fetch(&mut self.tx, ObjectId::from_uuid(id)).await;
        }
        let root_id: Uuid = sqlx::query_scalar("SELECT root_id FROM orgs WHERE id = $1")
            .bind(self.ctx.org().as_uuid())
            .fetch_one(&mut *self.tx)
            .await?;
        let root = fetch(&mut self.tx, ObjectId::from_uuid(root_id)).await?;
        let decl = self
            .registry
            .latest(&builtin::my_files())
            .cloned()
            .ok_or_else(|| StoreError::UnknownType(builtin::my_files().to_string()))?;
        let body = validate_body(&decl, &json!({ "user": user.to_string() }))?.body;
        let id = ObjectId::generate();
        // It stops inheritance and has no grants, so it is its own boundary with no entries:
        // its owner sees it, and nobody else.
        let object = Object {
            id,
            org: self.ctx.org(),
            type_ref: decl.type_ref.clone(),
            parent: Some(root.id),
            path: vec![root.id],
            version: 1,
            created_at: self.now,
            created_by: user,
            modified_at: self.now,
            modified_by: user,
            owner: user,
            inherits: false,
            inherits_capped: false,
            retention_class: None,
            classification: None,
            state: State::Live,
            trash: None,
            lifecycle_state: None,
            legal_hold: false,
            body,
        };
        objects::insert(&mut self.tx, &object, id).await?;
        objects::write_fields(&mut self.tx, &decl, &object).await?;
        record_history(
            &mut self.tx,
            &decl,
            &object,
            "create",
            json!({ "body": { "new": object.body } }),
        )
        .await?;
        sqlx::query("UPDATE users SET my_files = $2 WHERE id = $1")
            .bind(user.as_uuid())
            .bind(id.as_uuid())
            .execute(&mut *self.tx)
            .await?;
        self.object_change(
            "create",
            &object,
            Reach::None,
            Vec::new(),
            json!({ "type": object.type_ref, "parent": root.id }),
        )
        .await?;
        tracing::info!(org = %self.ctx.org(), "My files made");
        Ok(object)
    }

    /// See [`Store::restore_file_version`].
    async fn restore_file_version(&mut self, file: ObjectId, version: u32) -> Result<Object> {
        let current = live_file(self, file).await?;
        require_live(&current)?;
        refuse_if_checked_out(&current, self.ctx.actor())?;
        let latest = current
            .body
            .get("file_version")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| StoreError::Corrupt("a file with no version".into()))?;
        if version == latest {
            return Err(StoreError::UploadRefused(
                "that version is the current one".into(),
            ));
        }
        let version_i = i32::try_from(version).map_err(|_| StoreError::NotFound(file))?;
        let row = sqlx::query(
            "SELECT v.blob_id, v.media_type, v.thumbnail_id, v.thumbnail_type, v.width, v.height, \
             v.text IS NULL AS no_text, b.size, b.sha256 FROM file_versions v JOIN blobs b ON b.id = v.blob_id \
             WHERE v.file_id = $1 AND v.version = $2",
        )
        .bind(file.as_uuid())
        .bind(version_i)
        .fetch_optional(&mut *self.tx)
        .await?
        .ok_or_else(|| StoreError::UploadRefused(format!("the file has no version {version}")))?;
        let next = latest + 1;
        let sha256: Vec<u8> = row.try_get("sha256")?;
        let sha256: [u8; 32] = sha256
            .try_into()
            .map_err(|_| StoreError::Corrupt("a hash of the wrong length".into()))?;
        let media_type: String = row.try_get("media_type")?;
        let size: i64 = row.try_get("size")?;
        let thumbnail: Option<Uuid> = row.try_get("thumbnail_id")?;
        let no_text: bool = row.try_get("no_text")?;
        let width: Option<i32> = row.try_get("width")?;
        let height: Option<i32> = row.try_get("height")?;
        let mut patch = Map::new();
        patch.insert("media_type".into(), json!(media_type));
        patch.insert("size".into(), json!(size));
        patch.insert("sha256".into(), json!(hex(&sha256)));
        patch.insert("file_version".into(), json!(next));
        patch.insert(
            "thumbnail".into(),
            if thumbnail.is_some() {
                json!(true)
            } else {
                Value::Null
            },
        );
        patch.insert("width".into(), width.map_or(Value::Null, |w| json!(w)));
        patch.insert("height".into(), height.map_or(Value::Null, |h| json!(h)));
        // `update_as_platform` checks `edit`.
        let restored = self
            .update_as_platform(file, current.version, &patch)
            .await?;
        let name = restored
            .body
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        sqlx::query(
            "INSERT INTO file_versions (org_id, file_id, version, blob_id, name, media_type, created_by, \
             created_at, thumbnail_id, thumbnail_type, width, height, preview_id, preview_type, text, restored_from) \
             SELECT org_id, file_id, $3, blob_id, $4, media_type, $5, $6, thumbnail_id, thumbnail_type, \
             width, height, preview_id, preview_type, text, version FROM file_versions WHERE file_id = $1 AND version = $2",
        )
        .bind(file.as_uuid())
        .bind(version_i)
        .bind(i32::try_from(next).map_err(|_| StoreError::Corrupt("file version".into()))?)
        .bind(&name)
        .bind(self.ctx.actor().as_uuid())
        .bind(self.now)
        .execute(&mut *self.tx)
        .await?;
        // A version restored without its thumbnail or text, made before there were any of its
        // kind, gets them now; with the thumbnail, its preview (decisions 0110, 0114).
        let size = u64::try_from(size).map_err(|_| StoreError::Corrupt("a file's size".into()))?;
        if (thumbnail.is_none() && scribant_model::preview::previewable(&media_type, size))
            || (no_text && scribant_model::preview::text_kind(&media_type, size).is_some())
        {
            jobs::enqueue(
                &mut self.tx,
                Some(self.ctx.org()),
                &JobKind::Thumbnail {
                    file,
                    version: next,
                },
                self.now,
            )
            .await?;
        }
        tracing::info!(org = %self.ctx.org(), %file, version, "file version restored");
        Ok(restored)
    }

    /// See [`Store::check_out_file`].
    async fn check_out_file(&mut self, file: ObjectId) -> Result<Object> {
        let current = live_file(self, file).await?;
        let actor = self.ctx.actor();
        refuse_if_checked_out(&current, actor)?;
        if checked_out_by(&current) == Some(actor) {
            return self.shown(current).await;
        }
        let at = self
            .now
            .format(&Rfc3339)
            .map_err(|e| StoreError::Corrupt(format!("a time: {e}")))?;
        let mut patch = Map::new();
        patch.insert("checked_out_by".into(), json!(actor.to_string()));
        patch.insert("checked_out_at".into(), json!(at));
        // `update_as_platform` checks `edit` and that the file is live.
        self.update_as_platform(file, current.version, &patch).await
    }

    /// See [`Store::check_in_file`].
    async fn check_in_file(&mut self, file: ObjectId) -> Result<Object> {
        let current = live_file(self, file).await?;
        let Some(holder) = checked_out_by(&current) else {
            return self.shown(current).await;
        };
        if holder != self.ctx.actor() {
            let decl = decl_of(&self.registry, &current.type_ref)?;
            self.authz
                .require(&mut self.tx, &current, &decl, CoreVerb::Manage)
                .await?;
        }
        let mut patch = Map::new();
        patch.insert("checked_out_by".into(), Value::Null);
        patch.insert("checked_out_at".into(), Value::Null);
        self.update_as_platform(file, current.version, &patch).await
    }
}
