//! Collaborative documents' content (spec 4.6, 5.8, decision 0107): a snapshot of Yjs state
//! beside each document object, and the updates editors have sent since.
//!
//! Reading the content needs `view` on the document, and adding an update needs `edit` on a
//! live one, checked in the transaction that stores it. Each stored update is announced on
//! [`DOCUMENTS_CHANNEL`], so every node's open sessions read it. A job merges the updates into
//! a new snapshot once editing pauses, and makes the document's next version, so that lists and
//! sync see when it was last edited and by whom.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use scribant_authz::CoreVerb;
use scribant_model::{Object, ObjectId, OrgId, PrincipalId};
use serde_json::json;
use sqlx::postgres::PgListener;
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::access::Authz;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::jobs::{self, JobKind};
use crate::journal::{self, Change, Reach};
use crate::objects::{decl_of, fetch, record_history, require_live, version_param};

type E = StoreError;

/// The channel each stored update is announced on, as `<org> <document> <n>`.
pub const DOCUMENTS_CHANNEL: &str = "scribant_documents";

/// How long after the first update since the last snapshot the next one is made: long enough
/// that a burst of typing is merged once, short enough that a document's last edit shows soon.
pub const COMPACT_AFTER: std::time::Duration = std::time::Duration::from_secs(30);

/// A document's content as stored: its snapshot and every update since.
#[derive(Debug, Clone)]
pub struct DocumentState {
    /// The snapshot, then each update after it, in order. Their merge is the document.
    pub parts: Vec<Vec<u8>>,
    /// The number of the last update included.
    pub upto: u64,
    /// Whether the actor may add updates: they have `edit`, and it is live.
    pub editable: bool,
    /// Whether the actor may add comments and suggest words, though not edit: they have
    /// `comment`, and it is live (decision 0108). Always so when [`Self::editable`] is.
    pub commentable: bool,
}

/// What the actor may do with a document's content.
#[derive(Debug, Clone, Copy)]
struct Allowed {
    editable: bool,
    commentable: bool,
}

/// One stored update.
#[derive(Debug, Clone)]
pub struct DocumentUpdate {
    /// Its number, in the order updates were stored.
    pub n: u64,
    /// The Yjs v1 update.
    pub bytes: Vec<u8>,
    /// The session that sent it.
    pub session: Uuid,
}

/// The updates after a number, as [`Store::document_updates`] finds them.
#[derive(Debug, Clone)]
pub enum DocumentUpdates {
    /// Every update after it, in order; none if there are none yet.
    Updates(Vec<DocumentUpdate>),
    /// Some have been merged into a snapshot since, so they can no longer be read one by one:
    /// read the whole state with [`Store::document_state`] instead.
    Compacted,
}

/// An announcement of a stored update, or of announcements missed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentWake {
    /// `document` in `org` stored update `n`.
    Stored {
        /// The org.
        org: OrgId,
        /// The document.
        document: ObjectId,
        /// The update's number.
        n: u64,
    },
    /// The connection was lost and is being reopened: announcements may have been missed, so
    /// every open session should look for new updates.
    All,
}

/// Announcements of stored updates, in every org.
pub struct DocumentListener(PgListener);

impl DocumentListener {
    /// Waits for the next announcement.
    ///
    /// # Errors
    /// If the connection cannot be reopened.
    pub async fn recv(&mut self) -> Result<DocumentWake> {
        loop {
            let Some(notification) = self.0.try_recv().await? else {
                return Ok(DocumentWake::All);
            };
            let mut parts = notification.payload().split(' ');
            if let (Some(org), Some(document), Some(n), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
                && let (Ok(org), Ok(document), Ok(n)) = (org.parse(), document.parse(), n.parse())
            {
                return Ok(DocumentWake::Stored { org, document, n });
            }
            tracing::warn!(
                payload = notification.payload(),
                "unexpected document notification"
            );
        }
    }
}

fn count(n: i64) -> Result<u64> {
    u64::try_from(n).map_err(|_| E::Corrupt("a document update's number".into()))
}

/// Starts a new document's content, empty, when its object is made.
pub(crate) async fn begin(tx: &mut Transaction<'_, Postgres>, object: &Object) -> Result<()> {
    let empty = scribant_docs::Document::new()
        .encode()
        .map_err(|e| E::Corrupt(format!("an empty document: {e}")))?;
    sqlx::query("INSERT INTO documents (org_id, id, snapshot) VALUES ($1, $2, $3)")
        .bind(object.org.as_uuid())
        .bind(object.id.as_uuid())
        .bind(empty)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

impl Store {
    /// Reads `document` for `ctx`'s actor, requiring `view`, in a transaction that is not a
    /// write. Returns the transaction, the object and what they may do with its content.
    async fn open_document(
        &self,
        ctx: &PermissionContext,
        document: ObjectId,
    ) -> Result<(Transaction<'static, Postgres>, Object, Allowed)> {
        let mut tx = self.begin(ctx.org()).await?;
        let now = self.now();
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, now).await?;
        let object = fetch(&mut tx, document).await?;
        let decl = decl_of(&registry, &object.type_ref)?;
        let access = authz
            .require(&mut tx, &object, &decl, CoreVerb::View)
            .await?;
        if !decl.capabilities.collaborative {
            return Err(StoreError::DocumentRefused(format!(
                "{} is not a collaborative document",
                object.type_ref.name
            )));
        }
        let live = require_live(&object).is_ok();
        let editable =
            access.allows_core(CoreVerb::Edit) && authz.require_writer(&decl).is_ok() && live;
        let commentable = editable || (access.allows_core(CoreVerb::Comment) && live);
        Ok((
            tx,
            object,
            Allowed {
                editable,
                commentable,
            },
        ))
    }

    /// A document's content: its snapshot and every update since. Needs `view`.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] if there is no such document or the actor cannot see it;
    /// [`StoreError::DocumentRefused`] if it is not a collaborative document.
    pub async fn document_state(
        &self,
        ctx: &PermissionContext,
        document: ObjectId,
    ) -> Result<DocumentState> {
        let (mut tx, _, allowed) = self.open_document(ctx, document).await?;
        // Read in one statement, so that a snapshot made meanwhile cannot fall between them.
        let rows = sqlx::query(
            "SELECT 0::bigint AS n, d.snapshot AS bytes, d.snapshot_upto AS upto FROM documents d WHERE d.id = $1 \
             UNION ALL \
             SELECT u.n, u.bytes, d.snapshot_upto FROM documents d JOIN document_updates u \
             ON u.org_id = d.org_id AND u.document_id = d.id AND u.n > d.snapshot_upto WHERE d.id = $1 \
             ORDER BY n",
        )
        .bind(document.as_uuid())
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        let mut upto = None;
        let mut parts = Vec::with_capacity(rows.len());
        for row in &rows {
            let n = count(row.try_get("n")?)?;
            let snapshot = count(row.try_get("upto")?)?;
            upto = Some(upto.unwrap_or(snapshot).max(n));
            parts.push(row.try_get("bytes")?);
        }
        let upto = upto.ok_or_else(|| E::Corrupt(format!("document {document} has no content")))?;
        Ok(DocumentState {
            parts,
            upto,
            editable: allowed.editable,
            commentable: allowed.commentable,
        })
    }

    /// The updates to a document after update `after`. Needs `view`, checked again on every
    /// call, so that a session stops receiving once its user cannot see the document.
    ///
    /// # Errors
    /// As [`Self::document_state`].
    pub async fn document_updates(
        &self,
        ctx: &PermissionContext,
        document: ObjectId,
        after: u64,
    ) -> Result<DocumentUpdates> {
        let (mut tx, _, _) = self.open_document(ctx, document).await?;
        let upto: i64 = sqlx::query("SELECT snapshot_upto FROM documents WHERE id = $1")
            .bind(document.as_uuid())
            .fetch_one(&mut *tx)
            .await?
            .try_get("snapshot_upto")?;
        if count(upto)? > after {
            tx.commit().await?;
            return Ok(DocumentUpdates::Compacted);
        }
        let rows = sqlx::query(
            "SELECT n, bytes, session FROM document_updates WHERE document_id = $1 AND n > $2 ORDER BY n",
        )
        .bind(document.as_uuid())
        .bind(version_param(after)?)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        let mut updates = Vec::with_capacity(rows.len());
        for row in &rows {
            updates.push(DocumentUpdate {
                n: count(row.try_get("n")?)?,
                bytes: row.try_get("bytes")?,
                session: row.try_get("session")?,
            });
        }
        Ok(DocumentUpdates::Updates(updates))
    }

    /// Stores an update to a document from `session`, and returns its number. Needs `edit` on
    /// a live document, checked in the transaction that stores it. Announces it on
    /// [`DOCUMENTS_CHANNEL`], and makes sure a new snapshot is due.
    ///
    /// # Errors
    /// [`StoreError::DocumentRefused`] if it is not a Yjs update or is too large;
    /// [`StoreError::Forbidden`] for a viewer, [`StoreError::NotFound`] for someone who cannot
    /// see it, and [`StoreError::NotLive`] if it is in the trash.
    pub async fn add_document_update(
        &self,
        ctx: &PermissionContext,
        document: ObjectId,
        session: Uuid,
        update: &[u8],
    ) -> Result<u64> {
        scribant_docs::check_update(update)
            .map_err(|e| StoreError::DocumentRefused(e.to_string()))?;
        let mut tx = self.begin(ctx.org()).await?;
        let now = self.now();
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, now).await?;
        let object = fetch(&mut tx, document).await?;
        let decl = decl_of(&registry, &object.type_ref)?;
        let access = authz
            .require(&mut tx, &object, &decl, CoreVerb::View)
            .await?;
        // An editor sends anything; someone who may only comment sends a contribution, checked
        // once the document is locked (decision 0108).
        let editor = access.allows_core(CoreVerb::Edit) && authz.require_writer(&decl).is_ok();
        if !editor {
            authz
                .require(&mut tx, &object, &decl, CoreVerb::Comment)
                .await?;
        }
        require_live(&object)?;
        if !decl.capabilities.collaborative {
            return Err(StoreError::DocumentRefused(format!(
                "{} is not a collaborative document",
                object.type_ref.name
            )));
        }
        // The row lock orders this document's updates, and only its.
        let row = sqlx::query(
            "UPDATE documents SET next_update = next_update + 1 WHERE id = $1 \
             RETURNING next_update - 1 AS n, snapshot_upto",
        )
        .bind(document.as_uuid())
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| E::Corrupt(format!("document {document} has no content")))?;
        let n: i64 = row.try_get("n")?;
        let upto = count(row.try_get("snapshot_upto")?)?;
        if !editor {
            check_contribution(&mut tx, document, update, ctx.actor()).await?;
        }
        sqlx::query(
            "INSERT INTO document_updates (org_id, document_id, n, bytes, session, by_user, at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(ctx.org().as_uuid())
        .bind(document.as_uuid())
        .bind(n)
        .bind(update)
        .bind(session)
        .bind(ctx.actor().as_uuid())
        .bind(now)
        .execute(&mut *tx)
        .await?;
        // One job per snapshot: the first update after it queues the next, and the rest find it
        // queued. A job made while this one runs sees a newer snapshot, so queues anew.
        jobs::enqueue(
            &mut tx,
            Some(ctx.org()),
            &JobKind::CompactDocument {
                document,
                after: upto,
            },
            now + COMPACT_AFTER,
        )
        .await?;
        sqlx::query("SELECT pg_notify($1, $2)")
            .bind(DOCUMENTS_CHANNEL)
            .bind(format!("{} {document} {n}", ctx.org()))
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        count(n)
    }

    /// Starts listening for stored document updates in every org.
    ///
    /// # Errors
    /// If the listening connection cannot be opened.
    pub async fn listen_documents(&self) -> Result<DocumentListener> {
        let mut listener = PgListener::connect_with(&self.pool).await?;
        listener.listen(DOCUMENTS_CHANNEL).await?;
        Ok(DocumentListener(listener))
    }

    /// Merges a document's updates since snapshot `after` into a new snapshot, removes them,
    /// and makes the document's next version, modified by its last editor when they edited
    /// (decision 0107). Does nothing if another snapshot has been made since `after`. Run by
    /// the job [`JobKind::CompactDocument`].
    pub(crate) async fn compact_document(
        &self,
        org: OrgId,
        document: ObjectId,
        after: u64,
    ) -> Result<()> {
        let (mut tx, now) = self.begin_write(org).await?;
        let Some(row) =
            sqlx::query("SELECT snapshot, snapshot_upto FROM documents WHERE id = $1 FOR UPDATE")
                .bind(document.as_uuid())
                .fetch_optional(&mut *tx)
                .await?
        else {
            // Purged since.
            return Ok(());
        };
        if count(row.try_get("snapshot_upto")?)? != after {
            return Ok(());
        }
        let snapshot: Vec<u8> = row.try_get("snapshot")?;
        let rows = sqlx::query(
            "SELECT n, bytes, by_user, at FROM document_updates WHERE document_id = $1 AND n > $2 ORDER BY n",
        )
        .bind(document.as_uuid())
        .bind(version_param(after)?)
        .fetch_all(&mut *tx)
        .await?;
        let Some(last) = rows.last() else {
            return Ok(());
        };
        let upto: i64 = last.try_get("n")?;
        let edited_by = PrincipalId::from_uuid(last.try_get("by_user")?);
        let edited_at: OffsetDateTime = last.try_get("at")?;
        let mut updates = Vec::with_capacity(rows.len());
        let mut editors = Vec::new();
        for row in &rows {
            updates.push(row.try_get::<Vec<u8>, _>("bytes")?);
            let by: Uuid = row.try_get("by_user")?;
            if !editors.contains(&by) {
                editors.push(by);
            }
        }
        let merged = merge(document, &snapshot, &updates)?;
        let before = mentions_in(document, &snapshot);
        sqlx::query("UPDATE documents SET snapshot = $2, snapshot_upto = $3 WHERE id = $1")
            .bind(document.as_uuid())
            .bind(&merged)
            .bind(upto)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM document_updates WHERE document_id = $1 AND n <= $2")
            .bind(document.as_uuid())
            .bind(upto)
            .execute(&mut *tx)
            .await?;

        let registry = Self::load_registry(&mut tx).await?;
        let mut object = fetch(&mut tx, document).await?;
        let decl = decl_of(&registry, &object.type_ref)?;
        object.version += 1;
        object.modified_at = edited_at;
        object.modified_by = edited_by;
        sqlx::query(
            "UPDATE objects SET version = $2, modified_at = $3, modified_by = $4 WHERE id = $1",
        )
        .bind(document.as_uuid())
        .bind(version_param(object.version)?)
        .bind(edited_at)
        .bind(edited_by.as_uuid())
        .execute(&mut *tx)
        .await?;
        let editors: Vec<String> = editors.iter().map(Uuid::to_string).collect();
        // The version's Yjs snapshot, to show, compare and restore it by (decision 0108).
        let snapshot = scribant_docs::Document::from_updates([merged.as_slice()])
            .and_then(|d| d.snapshot())
            .map_err(|e| E::Corrupt(format!("document {document}: {e}")))?;
        record_history(
            &mut tx,
            &decl,
            &object,
            "update",
            json!({ "content": { "editors": editors, "snapshot": BASE64.encode(snapshot) } }),
        )
        .await?;
        journal::record(
            &mut tx,
            org,
            None,
            Change {
                kind: "update",
                object: Some(&object),
                principal: None,
                reach: Reach::None,
                properties: Some(vec!["content".into()]),
                details: json!({ "content": true, "editors": editors, "updates": rows.len() }),
            },
        )
        .await?;
        // Those newly mentioned in its words are told, as by its last editor, after the
        // document's own event (decision 0114).
        let told = crate::objects::mentioned(&mentions_in(document, &merged), &before);
        let ctx = PermissionContext::new(org, edited_by);
        tell_mentioned(tx, ctx, now, registry, &object, &told).await?;
        tracing::debug!(%org, %document, updates = rows.len(), "document compacted");
        Ok(())
    }
}

/// Tells `told` of their mention in `document`'s words, as `ctx`'s actor, and commits.
async fn tell_mentioned(
    mut tx: sqlx::Transaction<'static, sqlx::Postgres>,
    ctx: PermissionContext,
    now: OffsetDateTime,
    registry: scribant_model::TypeRegistry,
    document: &scribant_model::Object,
    told: &[PrincipalId],
) -> Result<()> {
    if told.is_empty() {
        tx.commit().await?;
        return Ok(());
    }
    let authz = crate::access::Authz::load(&mut tx, &ctx, &registry, now).await?;
    let mut w = crate::write::Write {
        tx,
        ctx,
        now,
        registry,
        authz,
        seq: None,
        notified: std::collections::BTreeSet::new(),
    };
    w.notify(document, told, &crate::notifications::Trigger::Mention)
        .await?;
    w.commit().await
}

/// Who and what a document's words mention, for notifications; none if they cannot be read.
fn mentions_in(document: ObjectId, state: &[u8]) -> Vec<scribant_model::rich_text::Mentioned> {
    let read = scribant_docs::Document::from_updates([state])
        .and_then(|d| d.rich_text())
        .map_err(|e| e.to_string())
        .and_then(|content| {
            scribant_model::rich_text::validate_document(&content)
                .map(|(_, summary, _)| summary.mentions)
                .map_err(|errors| format!("{} problems", errors.len()))
        });
    read.unwrap_or_else(|e| {
        tracing::warn!(%document, error = %e, "a document's mentions could not be read");
        Vec::new()
    })
}

/// The merge of a snapshot and the updates after it, as one update. An update that `yrs`
/// cannot apply, though it passed [`scribant_docs::check_update`] when it was stored, is left
/// out and logged.
fn merge(document: ObjectId, snapshot: &[u8], updates: &[Vec<u8>]) -> Result<Vec<u8>> {
    let corrupt = |e: scribant_docs::DocError| E::Corrupt(format!("document {document}: {e}"));
    let (merged, left_out) =
        scribant_docs::Document::merged(snapshot, updates.iter().map(Vec::as_slice))
            .map_err(corrupt)?;
    if left_out > 0 {
        tracing::warn!(%document, left_out, "stored updates could not be applied; left out of the snapshot");
    }
    merged.encode().map_err(corrupt)
}

/// Checks a contribution from `by`, who may comment but not edit, against the document as
/// stored: it may only add comments and suggest words of their own (decision 0108). Called with
/// the document's row locked, so nothing is stored meanwhile.
async fn check_contribution(
    tx: &mut Transaction<'static, Postgres>,
    document: ObjectId,
    update: &[u8],
    by: PrincipalId,
) -> Result<()> {
    let rows = sqlx::query(
        "SELECT 0::bigint AS n, d.snapshot AS bytes FROM documents d WHERE d.id = $1 \
         UNION ALL \
         SELECT u.n, u.bytes FROM documents d JOIN document_updates u \
         ON u.org_id = d.org_id AND u.document_id = d.id AND u.n > d.snapshot_upto WHERE d.id = $1 \
         ORDER BY n",
    )
    .bind(document.as_uuid())
    .fetch_all(&mut **tx)
    .await?;
    let parts: Vec<Vec<u8>> = rows
        .iter()
        .map(|r| r.try_get("bytes"))
        .collect::<std::result::Result<_, _>>()?;
    let (snapshot, rest) = parts
        .split_first()
        .ok_or_else(|| E::Corrupt(format!("document {document} has no content")))?;
    let (held, _) = scribant_docs::Document::merged(snapshot, rest.iter().map(Vec::as_slice))
        .map_err(|e| E::Corrupt(format!("document {document}: {e}")))?;
    held.check_contribution(update, &by.to_string())
        .map_err(|e| StoreError::DocumentRefused(e.to_string()))
}
