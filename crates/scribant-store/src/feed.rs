//! Reading the event log for sync (spec 4.16, 5.6, 6.4; decision 0009).
//!
//! `scribant-events` follows each subscriber through a [`Reader`]: one read-only transaction
//! that sees a single moment of the org, so that the events it reads, the objects it returns
//! and the access decisions it makes all agree. Objects are returned only when the subscriber
//! can view them at that moment.

use std::collections::{BTreeMap, BTreeSet};

use scribant_authz::{Access, CoreVerb};
use scribant_model::{
    AnnotationChange, AnnotationId, Object, ObjectId, OrgId, PrincipalId, TypeRegistry,
};
use sqlx::postgres::{PgListener, PgRow};
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::access::Authz;
use crate::annotations::{annotation, annotation_columns};
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::journal::{EVENTS_CHANNEL, Reach};
use crate::objects::decl_of;
use crate::rows::{self, object_columns};

/// A part of the org a subscriber keeps up to date (spec 5.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    /// A container and everything below it.
    Container(ObjectId),
    /// One object.
    Object(ObjectId),
    /// Each object the user holds an annotation on, private or shared, wherever it is: their
    /// notifications, read marks, stars and memberships (decision 0184). Each object is held
    /// on its own, as in an object scope.
    Own,
}

impl Scope {
    /// The object the scope is about; the own scope has none.
    #[must_use]
    pub const fn root(self) -> Option<ObjectId> {
        match self {
            Self::Container(id) | Self::Object(id) => Some(id),
            Self::Own => None,
        }
    }

    /// Whether an object with this id and path (its ancestors) falls inside the scope by
    /// where it is. What is in the own scope depends on its annotations, which the
    /// subscriber follows, so this says no for it.
    #[must_use]
    pub fn contains(self, id: ObjectId, path: &[ObjectId]) -> bool {
        match self {
            Self::Container(root) => id == root || path.contains(&root),
            Self::Object(root) => id == root,
            Self::Own => false,
        }
    }
}

/// One event, as the subscriber's reader sees it.
#[derive(Debug, Clone)]
pub struct FeedEvent {
    /// Its sequence number in the org.
    pub seq: u64,
    /// When it was committed.
    pub at: OffsetDateTime,
    /// What happened, such as `create` or `grant`.
    pub kind: String,
    /// Who did it.
    pub actor: Option<PrincipalId>,
    /// Whether it may have changed who can see what.
    pub reach: Reach,
    /// The object it changed, if any.
    pub object_id: Option<ObjectId>,
    /// That object's ancestors now, or when the event was written if it no longer exists. For
    /// deciding which subscriptions the event concerns; never sent to a client.
    pub path: Vec<ObjectId>,
    /// The person or group changed, for directory events.
    pub principal: Option<PrincipalId>,
    /// For a change of subtree reach that altered only some principals' grants on the object,
    /// those principals: nobody else's access changed (decision 0168).
    pub grantees: Option<Vec<PrincipalId>>,
    /// Whether the object is a container in the navigation tree, which leaves out messages and
    /// the like (decision 0054).
    pub navigation: bool,
    /// Whether the object is a mailbox, which makes its audience an address in everyone's
    /// directory (decision 0065).
    pub mailbox: bool,
    /// The object as it is now, if the subscriber can view it and the event is theirs to see:
    /// an event about someone else's private annotation has none (decision 0028).
    pub object: Option<Object>,
    /// For an event about an annotation, the annotation as it is now, or that it is gone.
    /// Only when `object` is given.
    pub annotation: Option<AnnotationChange>,
    /// For an event about an annotation, its holder, private or shared (decision 0184).
    pub holder: Option<PrincipalId>,
}

/// What a reader may do in a container it can view, for presence (decision 0032).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Room {
    /// Whether the object is a container: containers and documents have presence.
    pub container: bool,
    /// Whether it is a collaborative document, which has presence with its cursors
    /// (decision 0108).
    pub document: bool,
    /// Whether the reader may create objects in it, so may be seen typing there.
    pub post: bool,
}

impl Room {
    /// Whether it has presence: a container, or a collaborative document.
    #[must_use]
    pub fn has_presence(&self) -> bool {
        self.container || self.document
    }
}

/// Whether a subscriber can catch up from its cursor by replaying events (spec 5.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CursorCheck {
    /// Replaying the events after the cursor brings the subscriber up to date.
    Replay,
    /// Access may have changed since the cursor, for this user, only at these objects and
    /// below them: replaying brings the subscriber up to date once it knows what its client
    /// holds there (decision 0183).
    Regions(Vec<ObjectId>),
    /// The cursor is 0, unknown or older than the event log, or access may have changed
    /// anywhere since: the subscriber needs a fresh snapshot of each scope.
    Resync,
}

/// The most objects whose access changed since a cursor that a subscriber asks its client
/// about; past it, a snapshot is sent.
const MOST_REGIONS: usize = 1_000;

/// A read-only view of one moment of the org, for one subscriber.
pub struct Reader {
    pub(crate) tx: Transaction<'static, Postgres>,
    pub(crate) ctx: PermissionContext,
    pub(crate) registry: TypeRegistry,
    pub(crate) authz: Authz,
    head: u64,
}

fn seq_of(value: i64) -> Result<u64> {
    u64::try_from(value).map_err(|_| StoreError::Corrupt("event sequence".into()))
}

fn seq_param(value: u64) -> Result<i64> {
    i64::try_from(value).map_err(|_| StoreError::Corrupt("event sequence too large".into()))
}

fn object_ids(path: Vec<Uuid>) -> Vec<ObjectId> {
    path.into_iter().map(ObjectId::from_uuid).collect()
}

/// What the hub reads of one event, once for all the org's subscribers, so that each can tell
/// without a transaction of its own whether the event may concern it (decision 0168). Never
/// sent to a client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventHead {
    /// Its sequence number in the org.
    pub seq: u64,
    /// Whether it may have changed who can see what.
    pub reach: Reach,
    /// The object it changed, if any.
    pub object_id: Option<ObjectId>,
    /// That object's ancestors now, or when the event was written if it no longer exists.
    pub path: Vec<ObjectId>,
    /// The person or group changed, for directory events.
    pub principal: Option<PrincipalId>,
    /// For a change of subtree reach that altered only some principals' grants on the object,
    /// those principals: nobody else's access changed.
    pub grantees: Option<Vec<PrincipalId>>,
    /// The object's owner, who can view it whatever its grants (spec 4.12), if it still exists.
    pub owner: Option<PrincipalId>,
    /// Whether it set or cleared an annotation, which leaves its object as it was.
    pub annotation: bool,
    /// For an event about a private annotation, its holder, whose alone it is (decision 0028).
    pub private_to: Option<PrincipalId>,
    /// For an event about an annotation, its holder, private or shared, whose own scope it is
    /// in (decision 0184).
    pub holder: Option<PrincipalId>,
    /// Whether the object is a container in the navigation tree.
    pub navigation: bool,
    /// Whether the object is a mailbox, an address in everyone's directory.
    pub mailbox: bool,
}

/// An event's grantees, if it names them.
fn grantees(row: &PgRow) -> Result<Option<Vec<PrincipalId>>> {
    Ok(row
        .try_get::<Option<Vec<Uuid>>, _>("grantees")?
        .map(|ids| ids.into_iter().map(PrincipalId::from_uuid).collect()))
}

impl Store {
    /// The last sequence number `org` has committed.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn event_seq(&self, org: OrgId) -> Result<u64> {
        let mut tx = self.begin(org).await?;
        let seq: i64 = sqlx::query_scalar("SELECT event_seq FROM orgs WHERE id = $1")
            .bind(org.as_uuid())
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        seq_of(seq)
    }

    /// Up to `limit` of `org`'s events after `after`, in order, as [`EventHead`]s: read once
    /// for every subscriber of the org.
    ///
    /// # Errors
    /// If the database fails or a row cannot be read.
    pub async fn event_heads(&self, org: OrgId, after: u64, limit: u32) -> Result<Vec<EventHead>> {
        let mut tx = self.begin(org).await?;
        let registry = Self::load_registry(&mut tx).await?;
        let rows = sqlx::query(
            "SELECT e.seq, e.kind, e.object_id, e.access, coalesce(o.path, e.path) AS path, \
             e.principal_id, e.grantees, o.owner, e.private_to, e.holder, e.type_name FROM events e \
             LEFT JOIN objects o ON o.id = e.object_id \
             WHERE e.org_id = $1 AND e.seq > $2 ORDER BY e.seq LIMIT $3",
        )
        .bind(org.as_uuid())
        .bind(seq_param(after)?)
        .bind(i64::from(limit))
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        let mut heads = Vec::with_capacity(rows.len());
        for row in &rows {
            let type_name: Option<String> = row.try_get("type_name")?;
            let navigation = type_name
                .as_deref()
                .and_then(|name| name.parse().ok())
                .and_then(|name| registry.latest(&name))
                .is_some_and(|decl| decl.is_container() && decl.capabilities.navigation);
            let kind: String = row.try_get("kind")?;
            let access: Option<String> = row.try_get("access")?;
            heads.push(EventHead {
                seq: seq_of(row.try_get("seq")?)?,
                reach: Reach::from_column(access.as_deref())?,
                object_id: row
                    .try_get::<Option<Uuid>, _>("object_id")?
                    .map(ObjectId::from_uuid),
                path: object_ids(
                    row.try_get::<Option<Vec<Uuid>>, _>("path")?
                        .unwrap_or_default(),
                ),
                principal: row
                    .try_get::<Option<Uuid>, _>("principal_id")?
                    .map(PrincipalId::from_uuid),
                grantees: grantees(row)?,
                owner: row
                    .try_get::<Option<Uuid>, _>("owner")?
                    .map(PrincipalId::from_uuid),
                annotation: matches!(kind.as_str(), "annotation_set" | "annotation_cleared"),
                private_to: row
                    .try_get::<Option<Uuid>, _>("private_to")?
                    .map(PrincipalId::from_uuid),
                holder: row
                    .try_get::<Option<Uuid>, _>("holder")?
                    .map(PrincipalId::from_uuid),
                navigation,
                mailbox: type_name.as_deref() == Some("coldline.mail.mailbox"),
            });
        }
        Ok(heads)
    }
}

impl Store {
    /// Opens a [`Reader`] for `ctx`'s actor. It works for a disabled user too, who can view
    /// nothing, so that a subscriber learns they have lost access.
    ///
    /// # Errors
    /// If the org or the actor does not exist, or the database fails.
    pub async fn reader(&self, ctx: &PermissionContext) -> Result<Reader> {
        let mut tx = self.start_read_only().await?;
        sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
            .bind(ctx.org().to_string())
            .execute(&mut *tx)
            .await?;
        let head: i64 = sqlx::query("SELECT event_seq FROM orgs WHERE id = $1")
            .bind(ctx.org().as_uuid())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::OrgNotFound)?
            .try_get("event_seq")?;
        let now = self.now();
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, now).await?;
        Ok(Reader {
            tx,
            ctx: ctx.clone(),
            registry,
            authz,
            head: seq_of(head)?,
        })
    }

    /// The last sequence number committed in `ctx`'s org. Every write that finished before
    /// the call is at or below it: a done app action reports it, so the client knows when its
    /// copy holds what the action wrote (decision 0054).
    ///
    /// # Errors
    /// If the org does not exist, or the database fails.
    pub async fn head(&self, ctx: &PermissionContext) -> Result<u64> {
        let mut tx = self.begin(ctx.org()).await?;
        let head: i64 = sqlx::query("SELECT event_seq FROM orgs WHERE id = $1")
            .bind(ctx.org().as_uuid())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::OrgNotFound)?
            .try_get("event_seq")?;
        tx.commit().await?;
        seq_of(head)
    }

    /// Starts listening for committed events in every org (spec 6.4).
    ///
    /// # Errors
    /// If the listening connection cannot be opened.
    pub async fn listen(&self) -> Result<Listener> {
        let mut listener = PgListener::connect_with(&self.pool).await?;
        listener.listen(EVENTS_CHANNEL).await?;
        Ok(Listener(listener))
    }
}

/// What woke a [`Listener`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wake {
    /// An org committed the event with this sequence number.
    Org(scribant_model::OrgId, u64),
    /// The connection was lost and is being reopened: notifications may have been missed, so
    /// every subscriber should look for new events.
    All,
}

/// Notifications of committed events.
pub struct Listener(PgListener);

impl Listener {
    /// Waits for the next notification.
    ///
    /// # Errors
    /// If the connection cannot be reopened.
    pub async fn recv(&mut self) -> Result<Wake> {
        loop {
            let Some(notification) = self.0.try_recv().await? else {
                return Ok(Wake::All);
            };
            // The payload is written by `journal::record`; anything else on the channel is
            // not ours, and is ignored.
            let mut parts = notification.payload().split(' ');
            if let (Some(org), Some(seq), None) = (parts.next(), parts.next(), parts.next())
                && let (Ok(org), Ok(seq)) = (org.parse(), seq.parse())
            {
                return Ok(Wake::Org(org, seq));
            }
            tracing::warn!(
                payload = notification.payload(),
                "unexpected event notification"
            );
        }
    }
}

/// The statement that finds what a subscriber may hold in its scopes, less its end: narrowed to
/// some subtrees or not, each statement is a literal.
///
/// What is below the scopes' roots comes from `object_ancestors`, by equality: under row-level
/// security the path's array operators cannot use an index, and each such test read every
/// object in the org (decision 0185). So `scoped` is gathered first, and every other part
/// looks only there.
macro_rules! visible_sql {
    () => {
        visible_sql!("", "", "", "")
    };
    ($within:literal, $win:literal, $noted:literal, $end:literal) => {
        concat!(
            // Below a fixed container, Direct, Mail or Attachments, is everyone's, and the
            // actor may view only their own share: what they own, and what is at or below a
            // boundary they have an entry on. That is found from their entries outwards, each
            // boundary by its id, never from all that is below the fixed containers, which
            // grows with the whole org's mail (decision 0185). What lies below a boundary may
            // sit behind another the actor has no entry on; the check below drops it.
            "WITH fixed AS MATERIALIZED (SELECT id FROM objects WHERE id = ANY($2) AND type_name = ANY($9)), ",
            // Each is looked up by its id in an array, which PostgreSQL does by the index: given
            // a join, it judged a scan of every object cheaper.
            "below AS MATERIALIZED (SELECT id FROM objects WHERE EXISTS (SELECT 1 FROM fixed) ",
            "AND id = ANY(ARRAY(SELECT e.boundary_id FROM access_entries e WHERE e.principal_id = ANY($4) ",
            "AND (e.expires_at IS NULL OR e.expires_at > $5))) ",
            "AND (id IN (SELECT id FROM fixed) OR path && ARRAY(SELECT id FROM fixed))), ",
            "scoped AS MATERIALIZED (SELECT unnest($2::uuid[]) AS id ",
            "UNION SELECT x.object_id FROM object_ancestors x ",
            "WHERE x.ancestor_id = ANY($2) AND x.ancestor_id NOT IN (SELECT id FROM fixed) ",
            "UNION SELECT id FROM below ",
            "UNION SELECT object_id FROM object_ancestors WHERE ancestor_id = ANY(ARRAY(SELECT id FROM below)) ",
            "UNION SELECT id FROM objects WHERE EXISTS (SELECT 1 FROM fixed) AND owner = $3 ",
            "AND path && ARRAY(SELECT id FROM fixed)), ",
            $within,
            "win AS MATERIALIZED (SELECT w.id AS container, ",
            "(SELECT c.id FROM objects c WHERE c.parent_id = w.id AND (c.owner = $3 OR EXISTS (SELECT 1 FROM access_entries ce ",
            "WHERE ce.boundary_id = c.acl_root AND ce.principal_id = ANY($4) ",
            "AND (ce.expires_at IS NULL OR ce.expires_at > $5))) ",
            "ORDER BY c.id DESC OFFSET n.size - 1 LIMIT 1) AS oldest ",
            "FROM objects w JOIN unnest($6::text[], $7::int[]) AS n(type_name, size) ON n.type_name = w.type_name ",
            "WHERE w.id IN (SELECT id FROM scoped)",
            $win,
            "), ",
            // What the actor has a notification on, saved or set a reminder on, and what is
            // pinned, in the scopes, with everything above each: none of it is cut.
            "noted AS MATERIALIZED (SELECT n.id, n.path FROM annotations a JOIN objects n ON n.id = a.object_id ",
            "WHERE cardinality($6::text[]) > 0 AND a.object_id IN (SELECT id FROM scoped) ",
            "AND a.kind = ANY($8) AND (a.holder = $3 OR a.holder IS NULL)",
            $noted,
            "), ",
            "kept AS MATERIALIZED (SELECT id FROM noted UNION SELECT unnest(path) FROM noted), ",
            "own AS MATERIALIZED (SELECT DISTINCT a.object_id AS id FROM annotations a WHERE $10 AND a.holder = $3) ",
            "SELECT ",
            object_columns!(),
            " FROM objects o WHERE id IN (SELECT id FROM scoped UNION SELECT unnest($1::uuid[]) UNION SELECT id FROM own) ",
            $end,
            "AND (parent_id IS NULL OR type_name = ANY($9) OR owner = $3 OR EXISTS (SELECT 1 FROM access_entries e ",
            "WHERE e.boundary_id = o.acl_root AND e.principal_id = ANY($4) ",
            "AND (e.expires_at IS NULL OR e.expires_at > $5))) ",
            "AND (id = ANY($1) OR id IN (SELECT id FROM own) OR id IN (SELECT id FROM kept) ",
            "OR NOT EXISTS (SELECT 1 FROM win WHERE win.oldest IS NOT NULL ",
            "AND win.container = ANY(o.path) ",
            "AND (o.path || o.id)[array_position(o.path, win.container) + 1] < win.oldest ",
            "AND NOT EXISTS (SELECT 1 FROM unnest($2::uuid[]) AS s(id) ",
            "WHERE array_position(o.path || o.id, s.id) > array_position(o.path, win.container)))) ",
        )
    };
}

impl Reader {
    /// The last sequence number committed at this moment.
    #[must_use]
    pub const fn head(&self) -> u64 {
        self.head
    }

    /// The actor and the groups they are in, whose grants give them access (spec 4.14).
    #[must_use]
    pub fn principals(&self) -> &BTreeSet<PrincipalId> {
        &self.authz.subject.principals
    }

    /// Whether the actor is an active user.
    #[must_use]
    pub const fn active(&self) -> bool {
        self.authz.subject.active
    }

    /// Whether a subscriber whose client has applied everything up to `cursor` can catch up
    /// by replaying events.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn check_cursor(&mut self, cursor: u64) -> Result<CursorCheck> {
        if cursor == 0 || cursor > self.head {
            return Ok(CursorCheck::Resync);
        }
        let Some(row) = sqlx::query("SELECT at FROM events WHERE org_id = $1 AND seq = $2")
            .bind(self.ctx.org().as_uuid())
            .bind(seq_param(cursor)?)
            .fetch_optional(&mut *self.tx)
            .await?
        else {
            // Older than the event log keeps (spec 6.3).
            return Ok(CursorCheck::Resync);
        };
        let cursor_at: OffsetDateTime = row.try_get("at")?;
        // A grant of this user's that has lapsed since may have taken objects away that the
        // client still holds, anywhere: grants lapse without an event until the job queue
        // removes them (decision 0008).
        let principals = self.authz.principal_uuids();
        let lapsed: bool = sqlx::query(
            "SELECT EXISTS (SELECT 1 FROM access_entries WHERE principal_id = ANY($1) AND expires_at > $2 AND expires_at <= $3) AS lapsed",
        )
        .bind(&principals)
        .bind(cursor_at)
        .bind(self.authz.now)
        .fetch_one(&mut *self.tx)
        .await?
        .try_get("lapsed")?;
        if lapsed {
            return Ok(CursorCheck::Resync);
        }
        // So may a change of access since the cursor: one that may reach anywhere, everywhere;
        // one to a subtree, there; and one that names whose grants it changed, only if this
        // user is among them, as for a subscriber that stayed connected (decisions 0166, 0168).
        let rows = sqlx::query(
            "SELECT access, object_id, grantees FROM events \
             WHERE org_id = $1 AND seq > $2 AND access IS NOT NULL ORDER BY seq",
        )
        .bind(self.ctx.org().as_uuid())
        .bind(seq_param(cursor)?)
        .fetch_all(&mut *self.tx)
        .await?;
        let mut regions: Vec<ObjectId> = Vec::new();
        for row in &rows {
            let access: Option<String> = row.try_get("access")?;
            if Reach::from_column(access.as_deref())? == Reach::Org {
                return Ok(CursorCheck::Resync);
            }
            let Some(object) = row.try_get::<Option<Uuid>, _>("object_id")? else {
                return Ok(CursorCheck::Resync);
            };
            if grantees(row)?.is_some_and(|g| !g.iter().any(|p| principals.contains(&p.as_uuid())))
            {
                continue;
            }
            let object = ObjectId::from_uuid(object);
            if !regions.contains(&object) {
                regions.push(object);
            }
            if regions.len() > MOST_REGIONS {
                return Ok(CursorCheck::Resync);
            }
        }
        Ok(if regions.is_empty() {
            CursorCheck::Replay
        } else {
            CursorCheck::Regions(regions)
        })
    }

    /// Up to `limit` events after `after`, in order, each with its object if the actor can
    /// view it now (spec 4.16).
    ///
    /// # Errors
    /// If the database fails or a row cannot be read.
    pub async fn events_after(&mut self, after: u64, limit: u32) -> Result<Vec<FeedEvent>> {
        let rows = sqlx::query(concat!(
            "SELECT e.seq, e.at, e.kind, e.actor, e.object_id, e.access, e.path AS event_path, e.principal_id, e.grantees, e.type_name AS event_type, ",
            "o.id IS NOT NULL AS present, ",
            "o.id, o.org_id, o.type_name, o.type_version, o.parent_id, o.path, o.version, o.created_at, o.created_by, ",
            "o.modified_at, o.modified_by, o.owner, o.inherits, o.inherits_capped, o.retention_class, o.classification, o.state, ",
            "o.trashed_at, o.trashed_by, o.trash_root, o.lifecycle_state, o.legal_hold, o.body, ",
            "e.annotation_id, e.private_to, e.holder AS event_holder, a.id IS NOT NULL AS annotation_present, ",
            annotation_columns!(),
            " FROM events e LEFT JOIN objects o ON o.id = e.object_id ",
            "LEFT JOIN annotations a ON a.org_id = e.org_id AND a.id = e.annotation_id ",
            "WHERE e.org_id = $1 AND e.seq > $2 AND e.seq <= $3 ORDER BY e.seq LIMIT $4"
        ))
        .bind(self.ctx.org().as_uuid())
        .bind(seq_param(after)?)
        .bind(seq_param(self.head)?)
        .bind(i64::from(limit))
        .fetch_all(&mut *self.tx)
        .await?;
        let mut current = Vec::new();
        for row in &rows {
            if row.try_get::<bool, _>("present")? {
                current.push(rows::object(row)?);
            }
        }
        let viewable = self.viewable_among(current).await?;
        let mut events = Vec::with_capacity(rows.len());
        for row in &rows {
            events.push(self.event(row, &viewable)?);
        }
        Ok(events)
    }

    fn event(&self, row: &PgRow, viewable: &BTreeMap<ObjectId, Object>) -> Result<FeedEvent> {
        let event_type: Option<String> = row.try_get("event_type")?;
        let decl = event_type
            .as_deref()
            .and_then(|name| name.parse().ok())
            .and_then(|name| self.registry.latest(&name));
        let navigation =
            decl.is_some_and(|decl| decl.is_container() && decl.capabilities.navigation);
        let mailbox = event_type.as_deref() == Some("coldline.mail.mailbox");
        let object_id = row
            .try_get::<Option<Uuid>, _>("object_id")?
            .map(ObjectId::from_uuid);
        let path = if row.try_get::<bool, _>("present")? {
            object_ids(row.try_get("path")?)
        } else {
            object_ids(
                row.try_get::<Option<Vec<Uuid>>, _>("event_path")?
                    .unwrap_or_default(),
            )
        };
        let access: Option<String> = row.try_get("access")?;
        // An event about a private annotation is its holder's alone (decision 0028).
        let private_to = row
            .try_get::<Option<Uuid>, _>("private_to")?
            .map(PrincipalId::from_uuid);
        let theirs = private_to.is_none_or(|holder| holder == self.ctx.actor());
        let object = object_id
            .filter(|_| theirs)
            .and_then(|id| viewable.get(&id).cloned());
        let annotation = match (
            &object,
            row.try_get::<Option<Uuid>, _>("annotation_id")?
                .map(AnnotationId::from_uuid),
        ) {
            (Some(object), Some(id)) => Some(if row.try_get("annotation_present")? {
                AnnotationChange::Set(annotation(row)?)
            } else {
                AnnotationChange::Cleared {
                    id,
                    object: object.id,
                }
            }),
            _ => None,
        };
        Ok(FeedEvent {
            seq: seq_of(row.try_get("seq")?)?,
            at: row.try_get("at")?,
            kind: row.try_get("kind")?,
            actor: row
                .try_get::<Option<Uuid>, _>("actor")?
                .map(PrincipalId::from_uuid),
            reach: Reach::from_column(access.as_deref())?,
            principal: row
                .try_get::<Option<Uuid>, _>("principal_id")?
                .map(PrincipalId::from_uuid),
            grantees: grantees(row)?,
            navigation,
            mailbox,
            object_id,
            path,
            object,
            annotation,
            holder: row
                .try_get::<Option<Uuid>, _>("event_holder")?
                .map(PrincipalId::from_uuid),
        })
    }

    /// Every object in any of `scopes` that the actor can view now, live or in the trash, as
    /// a snapshot holds them.
    ///
    /// Below a container whose type has a window (decision 0054), only its newest children
    /// that the actor can view are in a container scope, each with everything below it; the
    /// rest are fetched a page at a time. Counting only what the actor can view gives each
    /// person their own newest, in a container such as Mail's that holds everyone's
    /// (decision 0068). A scope rooted below the window's container is not cut by it, and an object
    /// scope always holds its object.
    ///
    /// # Errors
    /// If the database fails or a row cannot be read.
    pub async fn visible(&mut self, scopes: &[Scope]) -> Result<Vec<Object>> {
        self.visible_in(scopes, true, None).await
    }

    /// Like [`Self::visible`], but only the objects among `within` or below one of them: what a
    /// change that reaches those subtrees may have changed, windowed as the whole scopes are.
    ///
    /// # Errors
    /// If the database fails or a row cannot be read.
    pub async fn visible_within(
        &mut self,
        scopes: &[Scope],
        within: &[ObjectId],
    ) -> Result<Vec<Object>> {
        self.visible_in(scopes, true, Some(within)).await
    }

    /// Like [`Self::visible`], with every object below a windowed container: what a client
    /// may hold, having read back past the window, and so what it must be told it has lost.
    ///
    /// # Errors
    /// If the database fails or a row cannot be read.
    pub async fn viewable_in(&mut self, scopes: &[Scope]) -> Result<Vec<Object>> {
        self.visible_in(scopes, false, None).await
    }

    /// Like [`Self::viewable_in`], but only the objects among `within` or below one of them.
    ///
    /// # Errors
    /// If the database fails or a row cannot be read.
    pub async fn viewable_within(
        &mut self,
        scopes: &[Scope],
        within: &[ObjectId],
    ) -> Result<Vec<Object>> {
        self.visible_in(scopes, false, Some(within)).await
    }

    async fn visible_in(
        &mut self,
        scopes: &[Scope],
        windowed: bool,
        within: Option<&[ObjectId]>,
    ) -> Result<Vec<Object>> {
        let (mut singles, mut containers, mut own) = (Vec::new(), Vec::new(), false);
        for scope in scopes {
            match scope {
                Scope::Container(id) => containers.push(id.as_uuid()),
                Scope::Object(id) => singles.push(id.as_uuid()),
                Scope::Own => own = true,
            }
        }
        let (windowed, sizes): (Vec<String>, Vec<i32>) = self
            .registry
            .iter()
            .filter(|_| windowed)
            .filter_map(|decl| {
                let size = i32::try_from(decl.capabilities.window?).ok()?;
                Some((decl.type_ref.name.as_str().to_owned(), size))
            })
            .unzip();
        // The SQL only narrows the candidates: the decision is `scribant-authz`'s. The root and
        // its fixed containers, Direct, Mail and Attachments, have no entries, and every member
        // may view them (decisions 0052, 0065 and 0076): named here, or only their owner, the
        // org's, would hold them, and a member's device could keep nothing on the Mail
        // container, such as a draft.
        // Both are MATERIALIZED (decision 0166): inlined, PostgreSQL worked each out again for
        // every candidate row, at a cost of the rows times the children of their container.
        // `win` is each windowed container in the scopes with the oldest child its window
        // holds, of those the actor may view by the same narrowing; an object is cut if the
        // child it is, or is below, is older than that. What the actor has a notification on,
        // has saved or set a reminder on, and what is pinned, is not cut, nor what is above it,
        // so that their inbox, their saved messages and a conversation's pins hold it however
        // old it is (decision 0054). Of those kinds, only a pin has no holder.
        let kept: Vec<String> = [
            scribant_model::builtin::notification(),
            scribant_model::builtin::chat_saved(),
            scribant_model::builtin::chat_reminder(),
            scribant_model::builtin::chat_pin(),
        ]
        .iter()
        .map(|name| name.as_str().to_owned())
        .collect();
        let fixed: Vec<String> = [
            scribant_model::builtin::direct_container(),
            scribant_model::builtin::mail_container(),
            scribant_model::builtin::attachments_container(),
        ]
        .iter()
        .map(|name| name.as_str().to_owned())
        .collect();
        // Narrowed, it is a separate statement, so that each keeps a plan of its own.
        let within: Option<Vec<Uuid>> =
            within.map(|ids| ids.iter().map(ObjectId::as_uuid).collect());
        let sql = if within.is_some() {
            // Narrowed to some subtrees, the windows and notifications that can matter are only
            // those there or above them: an object is cut by a window it is below, and kept for
            // a notification on it or below it. Working out the rest, for every container and
            // notification in the scopes, cost each subscriber as much as the org's history on
            // every change (decision 0168).
            concat!(
                visible_sql!(
                    "within AS MATERIALIZED (SELECT unnest($11::uuid[]) AS id \
                     UNION SELECT object_id FROM object_ancestors WHERE ancestor_id = ANY($11)), ",
                    " AND (w.id IN (SELECT id FROM within) OR w.id IN (SELECT unnest(r.path) FROM objects r WHERE r.id = ANY($11)))",
                    " AND n.id IN (SELECT id FROM within)",
                    "AND id IN (SELECT id FROM within) "
                ),
                "ORDER BY id"
            )
        } else {
            concat!(visible_sql!(), "ORDER BY id")
        };
        let query = sqlx::query(sql)
            .bind(singles)
            .bind(containers)
            .bind(self.ctx.actor().as_uuid())
            .bind(self.authz.principal_uuids())
            .bind(self.authz.now)
            .bind(windowed)
            .bind(sizes)
            .bind(kept)
            .bind(fixed)
            .bind(own);
        let query = match within {
            Some(within) => query.bind(within),
            None => query,
        };
        let rows = query.fetch_all(&mut *self.tx).await?;
        let candidates = rows.iter().map(rows::object).collect::<Result<Vec<_>>>()?;
        Ok(self
            .viewable_among(candidates)
            .await?
            .into_values()
            .collect())
    }

    /// Which of `ids` the actor holds an annotation on, private or shared: what of them is in
    /// their own scope, if they can view it (decision 0184).
    ///
    /// # Errors
    /// If the database fails.
    pub async fn held_by_actor(&mut self, ids: &[ObjectId]) -> Result<BTreeSet<ObjectId>> {
        let uuids: Vec<Uuid> = ids.iter().map(ObjectId::as_uuid).collect();
        let held: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT object_id FROM annotations WHERE object_id = ANY($1) AND holder = $2",
        )
        .bind(uuids)
        .bind(self.ctx.actor().as_uuid())
        .fetch_all(&mut *self.tx)
        .await?;
        Ok(held.into_iter().map(ObjectId::from_uuid).collect())
    }

    /// Which of `ids` the actor can view now.
    ///
    /// # Errors
    /// If the database fails or a row cannot be read.
    pub async fn viewable(&mut self, ids: &[ObjectId]) -> Result<BTreeSet<ObjectId>> {
        let uuids: Vec<Uuid> = ids.iter().map(ObjectId::as_uuid).collect();
        let rows = sqlx::query(concat!(
            "SELECT ",
            object_columns!(),
            " FROM objects WHERE id = ANY($1)"
        ))
        .bind(uuids)
        .fetch_all(&mut *self.tx)
        .await?;
        let objects = rows.iter().map(rows::object).collect::<Result<Vec<_>>>()?;
        Ok(self.viewable_among(objects).await?.into_keys().collect())
    }

    /// Of `ids`, those the actor can view now, each with whether it is a container and whether
    /// the actor may create objects in it, that is, post there. For presence (decision 0032):
    /// watching a conversation needs `view`, and typing in it `createChild`.
    ///
    /// # Errors
    /// If the database fails or a row cannot be read.
    pub async fn rooms(&mut self, ids: &[ObjectId]) -> Result<BTreeMap<ObjectId, Room>> {
        let uuids: Vec<Uuid> = ids.iter().map(ObjectId::as_uuid).collect();
        let rows = sqlx::query(concat!(
            "SELECT ",
            object_columns!(),
            " FROM objects WHERE id = ANY($1)"
        ))
        .bind(uuids)
        .fetch_all(&mut *self.tx)
        .await?;
        let objects = rows.iter().map(rows::object).collect::<Result<Vec<_>>>()?;
        let mut rooms = BTreeMap::new();
        for (id, (object, access)) in self.access_among(objects).await? {
            let decl = decl_of(&self.registry, &object.type_ref)?;
            rooms.insert(
                id,
                Room {
                    container: decl.is_container(),
                    document: decl.capabilities.collaborative,
                    post: access.allows_core(CoreVerb::CreateChild),
                },
            );
        }
        Ok(rooms)
    }

    /// The current ancestors of each of `ids` that exists. For deciding which subscriptions an
    /// event concerns; never sent to a client.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn paths(&mut self, ids: &[ObjectId]) -> Result<BTreeMap<ObjectId, Vec<ObjectId>>> {
        let uuids: Vec<Uuid> = ids.iter().map(ObjectId::as_uuid).collect();
        let rows = sqlx::query("SELECT id, path FROM objects WHERE id = ANY($1)")
            .bind(uuids)
            .fetch_all(&mut *self.tx)
            .await?;
        rows.iter()
            .map(|row| {
                Ok((
                    ObjectId::from_uuid(row.try_get("id")?),
                    object_ids(row.try_get("path")?),
                ))
            })
            .collect()
    }

    /// When the next of the actor's grants lapses, if any does: their view may shrink then
    /// without an event (decision 0008).
    ///
    /// # Errors
    /// If the database fails.
    pub async fn next_expiry(&mut self) -> Result<Option<OffsetDateTime>> {
        Ok(sqlx::query(
            "SELECT min(expires_at) AS next FROM access_entries WHERE principal_id = ANY($1) AND expires_at > $2",
        )
        .bind(self.authz.principal_uuids())
        .bind(self.authz.now)
        .fetch_one(&mut *self.tx)
        .await?
        .try_get("next")?)
    }

    /// Ends the read.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn finish(self) -> Result<()> {
        self.tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn viewable_among(
        &mut self,
        objects: Vec<Object>,
    ) -> Result<BTreeMap<ObjectId, Object>> {
        Ok(self
            .access_among(objects)
            .await?
            .into_iter()
            .map(|(id, (object, _))| (id, object))
            .collect())
    }

    /// Of `objects`, those the actor can view now, each with what the actor may do on it.
    pub(crate) async fn access_among(
        &mut self,
        objects: Vec<Object>,
    ) -> Result<BTreeMap<ObjectId, (Object, Access)>> {
        let uuids: Vec<Uuid> = objects.iter().map(|o| o.id.as_uuid()).collect();
        let entries = self.authz.entries_for(&mut self.tx, &uuids).await?;
        let mut shown = Vec::new();
        let mut accesses = Vec::new();
        for object in objects {
            let decl = decl_of(&self.registry, &object.type_ref)?;
            let mine = entries.get(&object.id).map_or(&[][..], Vec::as_slice);
            let access = self.authz.decide(&object, &decl, mine);
            if access.allows_core(CoreVerb::View) {
                shown.push(object);
                accesses.push(access);
            }
        }
        // Only now, for what the actor can view: what they may see of hidden fields.
        crate::field_grants::show_hidden(&mut self.tx, &self.registry, &self.authz, &mut shown)
            .await?;
        Ok(shown
            .into_iter()
            .zip(accesses)
            .map(|(object, access)| (object.id, (object, access)))
            .collect())
    }
}
