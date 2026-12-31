//! Emptying the trash (spec 4.7, 10.2): what has been trashed for longer than the org's trash
//! period is purged, by an hourly job.
//!
//! What was trashed together is purged together, in one transaction: the object that was
//! trashed, and everything that went to the trash with it. Purging destroys, for each:
//!
//! - its body, but for the number of a numbered type, so that a number is never given twice
//!   (decision 0104); the copies of its fields kept for queries; and its outside addresses;
//! - every earlier version of it kept as history;
//! - a file's versions, with the text read from them, and the bytes no other file holds;
//! - a document's contents and every edit to it;
//! - every annotation on it: comments, reactions, marks, reminders and notifications;
//! - its links, and the files attached to it that nothing else still attaches.
//!
//! What is left is the tombstone: the row, with its id, type, place and dates, who trashed it,
//! and when it was purged. Its grants are left too, which hold no content: they are how each
//! device that held it is sent the tombstone, and so deletes its own copy.
//!
//! A legal hold on any of what was trashed together keeps all of it. Retention rules come in
//! Phase 8; until then the trash period alone decides. Each purge is audited.
//!
//! The bytes of the files are the file service's to delete from where they are kept: this
//! names the blobs, whose rows and keys are gone when it returns, so the bytes can no longer
//! be read whatever becomes of them.

use scribant_model::{ObjectId, OrgId, TypeName};
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::error::Result;
use crate::journal::{self, Change, Reach};
use crate::rows::{self, object_columns};

/// What one pass of the purge did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Purged {
    /// How many objects were purged.
    pub objects: u64,
    /// The blobs no file holds any longer, whose bytes are to be deleted from storage.
    pub blobs: Vec<Uuid>,
    /// Whether more is due than this pass took.
    pub more: bool,
}

/// How many things trashed together one pass looks at.
const ROOTS: i64 = 20;

impl Store {
    /// Purges what has been in `org`'s trash for longer than its trash period, oldest first,
    /// until about `budget` objects are purged or nothing more is due. Each set trashed
    /// together is its own transaction.
    ///
    /// # Errors
    /// If the database fails; what was purged before stays purged.
    #[tracing::instrument(skip(self))]
    pub async fn purge_trash(&self, org: OrgId, budget: u64) -> Result<Purged> {
        let mut purged = Purged::default();
        loop {
            let mut tx = self.begin(org).await?;
            let due: Vec<Uuid> = sqlx::query_scalar(
                "SELECT r.id FROM objects r JOIN orgs o ON o.id = r.org_id \
                 WHERE r.state = 'trashed' AND r.trash_root = r.id \
                   AND r.trashed_at <= coldline_now() - make_interval(days => o.trash_days) \
                   AND NOT EXISTS (SELECT 1 FROM objects h \
                                   WHERE h.trash_root = r.id AND h.state = 'trashed' AND h.legal_hold) \
                 ORDER BY r.trashed_at, r.id LIMIT $1",
            )
            .bind(ROOTS)
            .fetch_all(&mut *tx)
            .await?;
            tx.commit().await?;
            if due.is_empty() {
                return Ok(purged);
            }
            let found = due.len();
            for root in due {
                if purged.objects >= budget {
                    purged.more = true;
                    return Ok(purged);
                }
                let (objects, blobs) = self.purge_root(org, ObjectId::from_uuid(root)).await?;
                purged.objects += objects;
                purged.blobs.extend(blobs);
            }
            if i64::try_from(found).unwrap_or(ROOTS) < ROOTS {
                return Ok(purged);
            }
        }
    }

    /// Purges `root` and everything trashed with it, if it is still due.
    async fn purge_root(&self, org: OrgId, root: ObjectId) -> Result<(u64, Vec<Uuid>)> {
        let (mut tx, now) = self.begin_write(org).await?;
        // Still trashed, still due and still not held: it may have been restored since.
        let trashed_by: Option<Uuid> = sqlx::query_scalar(
            "SELECT r.trashed_by FROM objects r JOIN orgs o ON o.id = r.org_id \
             WHERE r.id = $1 AND r.state = 'trashed' AND r.trash_root = r.id \
               AND r.trashed_at <= $2 - make_interval(days => o.trash_days) \
               AND NOT EXISTS (SELECT 1 FROM objects h \
                               WHERE h.trash_root = r.id AND h.state = 'trashed' AND h.legal_hold) \
             FOR UPDATE OF r",
        )
        .bind(root.as_uuid())
        .bind(now)
        .fetch_optional(&mut *tx)
        .await?
        .flatten();
        let Some(trashed_by) = trashed_by else {
            tx.commit().await?;
            return Ok((0, Vec::new()));
        };
        let mut set: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM objects WHERE trash_root = $1 AND state = 'trashed' FOR UPDATE",
        )
        .bind(root.as_uuid())
        .fetch_all(&mut *tx)
        .await?;
        // A file a message or a mail item carried is not in the trash with it: it sits in the
        // org's Attachments container (decision 0076). It goes with the last thing that
        // attaches it, and stays while anything not purged still does.
        let carried: Vec<Uuid> = sqlx::query_scalar(
            "UPDATE objects f SET state = 'trashed', trashed_at = $3, trashed_by = $4, trash_root = $2 \
             WHERE f.state = 'live' AND f.parent_id = (SELECT attachments_id FROM orgs) \
               AND EXISTS (SELECT 1 FROM links l WHERE l.target_id = f.id \
                           AND l.link_type = 'attachment' AND l.source_id = ANY($1)) \
               AND NOT f.legal_hold \
               AND NOT EXISTS (SELECT 1 FROM links l JOIN objects s ON s.id = l.source_id \
                               WHERE l.target_id = f.id AND l.link_type = 'attachment' \
                                 AND s.state <> 'purged' AND NOT (s.id = ANY($1))) \
             RETURNING f.id",
        )
        .bind(&set)
        .bind(root.as_uuid())
        .bind(now)
        .bind(trashed_by)
        .fetch_all(&mut *tx)
        .await?;
        set.extend(carried);

        let blobs = destroy_files(&mut tx, &set).await?;
        destroy_content(&mut tx, org, &set).await?;
        let objects = leave_tombstones(&mut tx, org, root, &set, now).await?;
        tx.commit().await?;
        tracing::info!(%org, %root, objects, blobs = blobs.len(), "purged from the trash");
        Ok((objects, blobs))
    }
}

/// Empties each object's row down to its tombstone, and records the purge of each.
async fn leave_tombstones(
    tx: &mut Transaction<'static, Postgres>,
    org: OrgId,
    root: ObjectId,
    set: &[Uuid],
    now: OffsetDateTime,
) -> Result<u64> {
    // A numbered type keeps its number.
    let registry = Store::load_registry(tx).await?;
    let types: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT type_name FROM objects WHERE id = ANY($1)")
            .bind(set)
            .fetch_all(&mut **tx)
            .await?;
    let mut numbered = Map::new();
    for name in types {
        let field = name
            .parse::<TypeName>()
            .ok()
            .and_then(|n| registry.latest(&n).cloned())
            .and_then(|decl| decl.capabilities.numbered.clone());
        if let Some(field) = field {
            numbered.insert(name, json!(field.as_str()));
        }
    }
    let rows = sqlx::query(concat!(
        "UPDATE objects SET state = 'purged', purged_at = $2, version = version + 1, \
           body = CASE WHEN $3::jsonb ? type_name AND body ? ($3::jsonb->>type_name) \
                       THEN jsonb_build_object($3::jsonb->>type_name, body->($3::jsonb->>type_name)) \
                       ELSE '{}'::jsonb END \
         WHERE id = ANY($1) AND state = 'trashed' RETURNING ",
        object_columns!()
    ))
    .bind(set)
    .bind(now)
    .bind(Value::Object(numbered))
    .fetch_all(&mut **tx)
    .await?;
    for row in &rows {
        let object = rows::object(row)?;
        journal::record(
            tx,
            org,
            None,
            Change {
                kind: "purge",
                object: Some(&object),
                principal: None,
                reach: Reach::None,
                properties: Some(vec!["state".to_owned(), "body".to_owned()]),
                details: json!({ "with": root, "reason": "trash_period" }),
            },
        )
        .await?;
    }
    Ok(u64::try_from(rows.len()).unwrap_or(u64::MAX))
}

/// Deletes the versions of the files among `set`, and the blobs nothing holds any longer:
/// identical content is kept once, so a blob another file still has stays. Returns the blobs
/// deleted.
async fn destroy_files(tx: &mut Transaction<'static, Postgres>, set: &[Uuid]) -> Result<Vec<Uuid>> {
    let held: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT b FROM file_versions v, \
           unnest(ARRAY[v.blob_id, v.thumbnail_id, v.preview_id]) AS b \
         WHERE v.file_id = ANY($1) AND b IS NOT NULL",
    )
    .bind(set)
    .fetch_all(&mut **tx)
    .await?;
    sqlx::query("DELETE FROM file_versions WHERE file_id = ANY($1)")
        .bind(set)
        .execute(&mut **tx)
        .await?;
    let gone = sqlx::query(
        "DELETE FROM blobs b WHERE b.id = ANY($1) AND NOT EXISTS ( \
           SELECT 1 FROM file_versions v \
           WHERE v.blob_id = b.id OR v.thumbnail_id = b.id OR v.preview_id = b.id) \
         RETURNING b.id",
    )
    .bind(&held)
    .fetch_all(&mut **tx)
    .await?;
    gone.iter().map(|row| Ok(row.try_get("id")?)).collect()
}

/// Deletes everything of `set` that holds content but for the objects' own rows: documents,
/// annotations, links, history, and the copies of fields.
async fn destroy_content(
    tx: &mut Transaction<'static, Postgres>,
    org: OrgId,
    set: &[Uuid],
) -> Result<()> {
    for sql in [
        "DELETE FROM documents WHERE id = ANY($1)",
        "DELETE FROM annotations WHERE object_id = ANY($1)",
        "DELETE FROM object_versions WHERE object_id = ANY($1)",
        "DELETE FROM object_fields WHERE object_id = ANY($1)",
        "DELETE FROM field_contacts WHERE object_id = ANY($1)",
        "DELETE FROM mail_sent_from WHERE item_id = ANY($1)",
    ] {
        sqlx::query(sql).bind(set).execute(&mut **tx).await?;
    }
    // A link from something that stays is told to whoever holds that thing, as when a link is
    // removed by hand; one from what is purged goes with it.
    let pointing = sqlx::query(concat!(
        "DELETE FROM links l USING objects s \
         WHERE s.id = l.source_id AND l.target_id = ANY($1) AND NOT (l.source_id = ANY($1)) \
         RETURNING l.target_id, l.link_type, ",
        "s.id, s.org_id, s.type_name, s.type_version, s.parent_id, s.path, s.version, \
         s.created_at, s.created_by, s.modified_at, s.modified_by, s.owner, s.inherits, \
         s.inherits_capped, s.retention_class, s.classification, s.state, s.trashed_at, \
         s.trashed_by, s.trash_root, s.lifecycle_state, s.legal_hold, s.body"
    ))
    .bind(set)
    .fetch_all(&mut **tx)
    .await?;
    for row in &pointing {
        let source = rows::object(row)?;
        let target: Uuid = row.try_get("target_id")?;
        let link_type: String = row.try_get("link_type")?;
        journal::record(
            tx,
            org,
            None,
            Change {
                kind: "link_removed",
                object: Some(&source),
                principal: None,
                reach: Reach::None,
                properties: None,
                details: json!({ "target": target, "link_type": link_type, "purged": true }),
            },
        )
        .await?;
    }
    sqlx::query("DELETE FROM links WHERE source_id = ANY($1)")
        .bind(set)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
