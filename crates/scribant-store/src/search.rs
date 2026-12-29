//! What search needs of the store (spec 4.15, 6.4, decision 0035).
//!
//! Two kinds of read:
//!
//! - **For the indexer**, the platform's own reads of an org, scoped to it by row-level
//!   security like every other: the events after its cursor, and objects as they are now,
//!   each with its access boundary and its searchable text. These carry content to the index
//!   and nowhere else.
//! - **For a query**, reads as the person searching: the boundaries where they hold an entry,
//!   which narrow the index's candidates, and then which candidates they can view now, decided
//!   by `scribant-authz`. The index is never trusted to decide access; it only narrows.

use std::collections::{BTreeMap, BTreeSet};

use scribant_model::search::{Searchable, searchable};
use scribant_model::{Object, ObjectId, OrgId, TypeRegistry, builtin, rich_text};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use crate::Store;
use crate::error::{Result, StoreError};
use crate::feed::Reader;
use crate::objects::decl_of;
use crate::rows::{self, object_columns};

/// An object as the index holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct IndexItem {
    /// The object as it is now.
    pub object: Object,
    /// The access boundary it falls under (spec 4.14).
    pub acl_root: ObjectId,
    /// Whether it has attachments (decision 0031).
    pub has_attachment: bool,
    /// Its title and searchable text.
    pub found: Searchable,
}

/// What changed in an org after the indexer's cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndexChanges {
    /// The events after the cursor are gone, dropped with their partition: the index must be
    /// built again.
    Behind,
    /// Events up to and including `up_to`.
    Changes {
        /// The last event read.
        up_to: u64,
        /// Objects changed.
        objects: BTreeSet<ObjectId>,
        /// Objects whose subtree may have changed its path or boundary: moves, grants,
        /// inheritance. Each must be read again whole.
        subtrees: BTreeSet<ObjectId>,
    },
}

/// What a person may find, for narrowing the index's candidates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchScope {
    /// The boundaries where one of the person's principals holds an entry that has not lapsed.
    pub boundaries: BTreeSet<ObjectId>,
    /// The person, who can view what they own.
    pub owner: scribant_model::PrincipalId,
}

/// A candidate the person can view now, as they may see it.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    /// The object.
    pub object: Object,
    /// Its title and searchable text, as it is now.
    pub found: Searchable,
    /// Whether it has attachments now.
    pub has_attachment: bool,
}

fn seq_param(value: u64) -> Result<i64> {
    i64::try_from(value).map_err(|_| StoreError::Corrupt("event sequence too large".into()))
}

fn seq_of(value: i64) -> Result<u64> {
    u64::try_from(value).map_err(|_| StoreError::Corrupt("event sequence".into()))
}

/// Reads `rows` of objects as index items.
async fn items(
    conn: &mut sqlx::PgConnection,
    registry: &TypeRegistry,
    rows: &[sqlx::postgres::PgRow],
) -> Result<Vec<IndexItem>> {
    let objects = rows.iter().map(rows::object).collect::<Result<Vec<_>>>()?;
    let more = more_text(conn, &objects.iter().collect::<Vec<_>>()).await?;
    let mut items = Vec::with_capacity(rows.len());
    for (row, object) in rows.iter().zip(objects) {
        let decl = decl_of(registry, &object.type_ref)?;
        let mut found = searchable(&decl, &object.body);
        add_text(&mut found, more.get(&object.id));
        items.push(IndexItem {
            acl_root: ObjectId::from_uuid(row.try_get("acl_root")?),
            has_attachment: row.try_get("has_attachment")?,
            found,
            object,
        });
    }
    Ok(items)
}

/// Searchable text an object's body does not hold (spec 6.4, decision 0114): a document's
/// words and its comments; a file's text, as read from its current version; an issue's key,
/// `BUG-142`; a ticket's key, `SUPPORT-318`, on the mail item it is on. Keyed by object;
/// objects with none are left out.
async fn more_text(
    conn: &mut sqlx::PgConnection,
    objects: &[&Object],
) -> Result<BTreeMap<ObjectId, String>> {
    let of = |name: &str| -> Vec<Uuid> {
        objects
            .iter()
            .filter(|o| o.type_ref.name.as_str() == name)
            .map(|o| o.id.as_uuid())
            .collect()
    };
    let mut more = More::new();
    let documents = of(builtin::document().as_str());
    if !documents.is_empty() {
        documents_words(conn, &documents, &mut more).await?;
        let rows = sqlx::query(
            "SELECT object_id AS id, value->>'text' AS text FROM annotations \
             WHERE object_id = ANY($1) AND kind = $2 AND shared ORDER BY object_id, set_at, id",
        )
        .bind(&documents)
        .bind(builtin::document_comment().as_str())
        .fetch_all(&mut *conn)
        .await?;
        for row in &rows {
            if let Some(text) = row.try_get::<Option<String>, _>("text")? {
                add(&mut more, row, text)?;
            }
        }
    }
    let files = of(builtin::file().as_str());
    if !files.is_empty() {
        let rows = sqlx::query(
            "SELECT o.id, v.text FROM objects o JOIN file_versions v ON v.org_id = o.org_id \
             AND v.file_id = o.id AND v.version = (o.body->>'file_version')::integer \
             WHERE o.id = ANY($1) AND v.text <> ''",
        )
        .bind(&files)
        .fetch_all(&mut *conn)
        .await?;
        for row in &rows {
            add(&mut more, row, row.try_get("text")?)?;
        }
    }
    let issues = of(builtin::issue().as_str());
    if !issues.is_empty() {
        let rows = sqlx::query(
            "SELECT i.id, l.body->>'key' AS key, (i.body->>'number')::bigint AS number \
             FROM objects i JOIN objects l ON l.org_id = i.org_id AND l.id = i.parent_id \
             WHERE i.id = ANY($1)",
        )
        .bind(&issues)
        .fetch_all(&mut *conn)
        .await?;
        add_keys(&mut more, &rows)?;
    }
    let mail = of(builtin::mail_item().as_str());
    if !mail.is_empty() {
        let rows = sqlx::query(
            "SELECT object_id AS id, value->>'key' AS key, (value->>'number')::bigint AS number \
             FROM annotations WHERE object_id = ANY($1) AND kind = $2 AND shared",
        )
        .bind(&mail)
        .bind(builtin::mail_ticket().as_str())
        .fetch_all(&mut *conn)
        .await?;
        add_keys(&mut more, &rows)?;
    }
    Ok(more
        .into_iter()
        .map(|(id, parts)| (id, parts.join("\n")))
        .collect())
}

/// Text found for objects, a part at a time.
type More = BTreeMap<ObjectId, Vec<String>>;

/// Adds `text` to the object in the row's `id`.
fn add(more: &mut More, row: &sqlx::postgres::PgRow, text: String) -> Result<()> {
    more.entry(ObjectId::from_uuid(row.try_get("id")?))
        .or_default()
        .push(text);
    Ok(())
}

/// Adds each row's `key` and `number` as a key: `BUG-142`.
fn add_keys(more: &mut More, rows: &[sqlx::postgres::PgRow]) -> Result<()> {
    for row in rows {
        let key: Option<String> = row.try_get("key")?;
        let number: Option<i64> = row.try_get("number")?;
        if let (Some(key), Some(number)) = (key, number) {
            add(more, row, format!("{key}-{number}"))?;
        }
    }
    Ok(())
}

/// Adds the words of each document: its snapshot merged with the updates after it.
async fn documents_words(
    conn: &mut sqlx::PgConnection,
    documents: &[Uuid],
    more: &mut More,
) -> Result<()> {
    let rows = sqlx::query(
        "SELECT d.id, 0::bigint AS n, d.snapshot AS bytes FROM documents d WHERE d.id = ANY($1) \
         UNION ALL \
         SELECT d.id, u.n, u.bytes FROM documents d JOIN document_updates u \
         ON u.org_id = d.org_id AND u.document_id = d.id AND u.n > d.snapshot_upto \
         WHERE d.id = ANY($1) ORDER BY id, n",
    )
    .bind(documents)
    .fetch_all(&mut *conn)
    .await?;
    let mut parts: BTreeMap<ObjectId, Vec<Vec<u8>>> = BTreeMap::new();
    for row in &rows {
        parts
            .entry(ObjectId::from_uuid(row.try_get("id")?))
            .or_default()
            .push(row.try_get("bytes")?);
    }
    for (id, parts) in parts {
        let Some((snapshot, rest)) = parts.split_first() else {
            continue;
        };
        // A document that cannot be read is found by its title alone, and said so.
        let words = scribant_docs::Document::merged(snapshot, rest.iter().map(Vec::as_slice))
            .and_then(|(doc, _)| doc.rich_text());
        match words {
            Ok(content) => more
                .entry(id)
                .or_default()
                .push(rich_text::plain_text(&content)),
            Err(e) => {
                tracing::warn!(document = %id, error = %e, "a document's words could not be read for search");
            }
        }
    }
    Ok(())
}

/// Adds `more` to an object's searchable text.
fn add_text(found: &mut Searchable, more: Option<&String>) {
    if let Some(more) = more.filter(|m| !m.is_empty()) {
        if !found.text.is_empty() {
            found.text.push('\n');
        }
        found.text.push_str(more);
    }
}

/// The columns of an index item.
macro_rules! item_columns {
    () => {
        concat!(
            object_columns!(),
            ", acl_root, EXISTS (SELECT 1 FROM links l WHERE l.source_id = objects.id AND l.link_type = 'attachment') AS has_attachment"
        )
    };
}

impl Store {
    /// The orgs this instance serves: those with a host name (spec 6.9). For starting their
    /// indexers.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn served_orgs(&self) -> Result<Vec<OrgId>> {
        let orgs: Vec<Uuid> =
            sqlx::query_scalar("SELECT DISTINCT org_id FROM org_hosts ORDER BY org_id")
                .fetch_all(&self.pool)
                .await?;
        Ok(orgs.into_iter().map(OrgId::from_uuid).collect())
    }

    /// A read-only transaction scoped to `org`, at one moment.
    async fn begin_index_read(&self, org: OrgId) -> Result<Transaction<'static, Postgres>> {
        let mut tx = self.start_read_only().await?;
        sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
            .bind(org.to_string())
            .execute(&mut *tx)
            .await?;
        Ok(tx)
    }

    /// The sequence number of `org`'s latest event: where an index built now starts following.
    ///
    /// # Errors
    /// [`StoreError::OrgNotFound`], or if the database fails.
    pub async fn index_head(&self, org: OrgId) -> Result<u64> {
        let mut tx = self.begin_index_read(org).await?;
        let head: i64 = sqlx::query_scalar("SELECT event_seq FROM orgs WHERE id = $1")
            .bind(org.as_uuid())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::OrgNotFound)?;
        tx.commit().await?;
        seq_of(head)
    }

    /// What changed in `org` in at most `limit` events after `after`. For the indexer.
    ///
    /// # Errors
    /// [`StoreError::OrgNotFound`], or if the database fails.
    pub async fn index_changes(&self, org: OrgId, after: u64, limit: u32) -> Result<IndexChanges> {
        let mut tx = self.begin_index_read(org).await?;
        let head: i64 = sqlx::query_scalar("SELECT event_seq FROM orgs WHERE id = $1")
            .bind(org.as_uuid())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::OrgNotFound)?;
        let head = seq_of(head)?;
        if after >= head {
            tx.commit().await?;
            return Ok(IndexChanges::Changes {
                up_to: after,
                objects: BTreeSet::new(),
                subtrees: BTreeSet::new(),
            });
        }
        let rows = sqlx::query(
            "SELECT seq, object_id, access FROM events WHERE org_id = $1 AND seq > $2 \
             ORDER BY seq LIMIT $3",
        )
        .bind(org.as_uuid())
        .bind(seq_param(after)?)
        .bind(i64::from(limit.max(1)))
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        // Sequence numbers have no gaps (journal), so a missing next one was dropped.
        let first = rows
            .first()
            .map(|r| r.try_get::<i64, _>("seq"))
            .transpose()?
            .map(seq_of)
            .transpose()?;
        if first != Some(after + 1) {
            return Ok(IndexChanges::Behind);
        }
        let mut up_to = after;
        let mut objects = BTreeSet::new();
        let mut subtrees = BTreeSet::new();
        for row in &rows {
            up_to = seq_of(row.try_get("seq")?)?;
            if let Some(id) = row.try_get::<Option<Uuid>, _>("object_id")? {
                let id = ObjectId::from_uuid(id);
                objects.insert(id);
                if row.try_get::<Option<String>, _>("access")?.as_deref() == Some("subtree") {
                    subtrees.insert(id);
                }
            }
        }
        Ok(IndexChanges::Changes {
            up_to,
            objects,
            subtrees,
        })
    }

    /// Of `ids`, the objects that exist in `org`, as the index holds them. For the indexer.
    ///
    /// # Errors
    /// If the database fails or a row cannot be read.
    pub async fn index_items(&self, org: OrgId, ids: &[ObjectId]) -> Result<Vec<IndexItem>> {
        let mut tx = self.begin_index_read(org).await?;
        let registry = Self::load_registry(&mut tx).await?;
        let uuids: Vec<Uuid> = ids.iter().map(ObjectId::as_uuid).collect();
        let rows = sqlx::query(concat!(
            "SELECT ",
            item_columns!(),
            " FROM objects WHERE id = ANY($1) ORDER BY id"
        ))
        .bind(uuids)
        .fetch_all(&mut *tx)
        .await?;
        let found = items(&mut tx, &registry, &rows).await?;
        tx.commit().await?;
        Ok(found)
    }

    /// A page of `org`'s objects in id order after `after`: every object, or with `below`,
    /// those below it. For the indexer, to build an index or read a subtree again.
    ///
    /// # Errors
    /// If the database fails or a row cannot be read.
    pub async fn index_page(
        &self,
        org: OrgId,
        below: Option<ObjectId>,
        after: Option<ObjectId>,
        limit: u32,
    ) -> Result<Vec<IndexItem>> {
        let mut tx = self.begin_index_read(org).await?;
        let registry = Self::load_registry(&mut tx).await?;
        let rows = sqlx::query(concat!(
            "SELECT ",
            item_columns!(),
            " FROM objects WHERE ($1::uuid IS NULL OR id IN (SELECT object_id FROM object_ancestors WHERE ancestor_id = $1)) ",
            "AND ($2::uuid IS NULL OR id > $2) ORDER BY id LIMIT $3"
        ))
        .bind(below.map(|b| b.as_uuid()))
        .bind(after.map(|a| a.as_uuid()))
        .bind(i64::from(limit.max(1)))
        .fetch_all(&mut *tx)
        .await?;
        let found = items(&mut tx, &registry, &rows).await?;
        tx.commit().await?;
        Ok(found)
    }
}

impl Reader {
    /// What the actor may find: the boundaries where they hold an entry now. A disabled user
    /// may find nothing, and gets no boundaries.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn search_scope(&mut self) -> Result<SearchScope> {
        if !self.active() {
            return Ok(SearchScope {
                boundaries: BTreeSet::new(),
                owner: self.ctx.actor(),
            });
        }
        let boundaries: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT boundary_id FROM access_entries WHERE principal_id = ANY($1) \
             AND (expires_at IS NULL OR expires_at > $2)",
        )
        .bind(self.authz.principal_uuids())
        .bind(self.authz.now)
        .fetch_all(&mut *self.tx)
        .await?;
        Ok(SearchScope {
            boundaries: boundaries.into_iter().map(ObjectId::from_uuid).collect(),
            owner: self.ctx.actor(),
        })
    }

    /// Of `ids`, those the actor can view now, as they may see them, with their searchable
    /// text and attachments as they are now. `scribant-authz` decides, as for every read.
    ///
    /// # Errors
    /// If the database fails or a row cannot be read.
    pub async fn search_hits(&mut self, ids: &[ObjectId]) -> Result<BTreeMap<ObjectId, SearchHit>> {
        let uuids: Vec<Uuid> = ids.iter().map(ObjectId::as_uuid).collect();
        let rows = sqlx::query(concat!(
            "SELECT ",
            item_columns!(),
            " FROM objects WHERE id = ANY($1)"
        ))
        .bind(uuids)
        .fetch_all(&mut *self.tx)
        .await?;
        let mut objects = Vec::with_capacity(rows.len());
        let mut attached = BTreeSet::new();
        for row in &rows {
            let object = rows::object(row)?;
            if row.try_get::<bool, _>("has_attachment")? {
                attached.insert(object.id);
            }
            objects.push(object);
        }
        let viewable = self.viewable_among(objects).await?;
        let more = more_text(&mut self.tx, &viewable.values().collect::<Vec<_>>()).await?;
        let mut hits = BTreeMap::new();
        for (id, object) in viewable {
            let decl = decl_of(&self.registry, &object.type_ref)?;
            let mut found = searchable(&decl, &object.body);
            add_text(&mut found, more.get(&id));
            hits.insert(
                id,
                SearchHit {
                    object,
                    found,
                    has_attachment: attached.contains(&id),
                },
            );
        }
        Ok(hits)
    }
}
