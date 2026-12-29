//! Writing the journal: the event and its audit row, in the write's own transaction (spec 6.2).
//!
//! Every committed change takes the org's next sequence number, adds an event row, notifies
//! listeners (delivered by PostgreSQL only if the transaction commits), and appends a row to
//! the audit log with the same sequence number (decision 0009).

use std::collections::BTreeSet;

use scribant_model::{AnnotationId, Object, ObjectId, OrgId, PrincipalId};
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};

use crate::audit;
use crate::error::{Result, StoreError};

/// The channel listeners wait on. The payload is the org's id and the new sequence number,
/// separated by a space (spec 6.4).
pub const EVENTS_CHANNEL: &str = "scribant_events";

/// Whether a change may alter who can see what (spec 4.16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// It changes content only.
    None,
    /// It may change access to the object and everything below it.
    Subtree,
    /// It may change access anywhere: group membership, a disabled user, a role's verbs.
    Org,
}

impl Reach {
    pub(crate) const fn as_column(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Subtree => Some("subtree"),
            Self::Org => Some("org"),
        }
    }

    pub(crate) fn from_column(column: Option<&str>) -> Result<Self> {
        match column {
            None => Ok(Self::None),
            Some("subtree") => Ok(Self::Subtree),
            Some("org") => Ok(Self::Org),
            Some(other) => Err(StoreError::Corrupt(format!("event access `{other}`"))),
        }
    }
}

/// One change to record.
pub(crate) struct Change<'a> {
    /// What happened, such as `create`, `grant` or `member_added`.
    pub(crate) kind: &'a str,
    /// The object changed, for object events.
    pub(crate) object: Option<&'a Object>,
    /// The person or group changed, for directory events.
    pub(crate) principal: Option<PrincipalId>,
    /// Whether access may have changed.
    pub(crate) reach: Reach,
    /// For a change that made the object's new version, the properties it changed, such as
    /// `body.title`, `parent` or `state` (decision 0010).
    pub(crate) properties: Option<Vec<String>>,
    /// What the audit row records beyond the event.
    pub(crate) details: Value,
}

/// The annotation an event is about (decision 0028).
#[derive(Debug, Clone, Copy)]
pub(crate) struct AnnotationTag {
    /// The annotation.
    pub(crate) id: AnnotationId,
    /// For a private annotation, its holder: the only person the event is delivered to.
    pub(crate) private_to: Option<PrincipalId>,
    /// Its holder, private or shared, for the holder's own scope (decision 0184); none for
    /// a kind with one per object.
    pub(crate) holder: Option<PrincipalId>,
}

/// Records one change and returns its sequence number.
pub(crate) async fn record(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: Option<PrincipalId>,
    change: Change<'_>,
) -> Result<u64> {
    record_tagged(tx, org, actor, change, None).await
}

/// Records one change, about an annotation if `annotation` is given, and returns its sequence
/// number.
pub(crate) async fn record_tagged(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: Option<PrincipalId>,
    change: Change<'_>,
    annotation: Option<AnnotationTag>,
) -> Result<u64> {
    insert(tx, org, actor, change, annotation, None).await
}

/// Records a change that altered only the grants `grantees` hold on its object, and returns
/// its sequence number. Its reach is the object's subtree, but only for them: everyone else
/// can view there what they could before, so their subscribers need not work it out again
/// (decision 0168).
pub(crate) async fn record_granted(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: Option<PrincipalId>,
    change: Change<'_>,
    grantees: &BTreeSet<PrincipalId>,
) -> Result<u64> {
    if change.reach != Reach::Subtree || change.object.is_none() {
        return Err(StoreError::Corrupt(
            "a change to grants reaches its object's subtree".into(),
        ));
    }
    insert(tx, org, actor, change, None, Some(grantees)).await
}

async fn insert(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: Option<PrincipalId>,
    change: Change<'_>,
    annotation: Option<AnnotationTag>,
    grantees: Option<&BTreeSet<PrincipalId>>,
) -> Result<u64> {
    let seq: i64 =
        sqlx::query("UPDATE orgs SET event_seq = event_seq + 1 WHERE id = $1 RETURNING event_seq")
            .bind(org.as_uuid())
            .fetch_optional(&mut **tx)
            .await?
            .ok_or(StoreError::OrgNotFound)?
            .try_get("event_seq")?;
    let reach = change.reach.as_column();
    let object_id = change.object.map(|o| o.id.as_uuid());
    let version = change
        .object
        .map(|o| i64::try_from(o.version))
        .transpose()
        .map_err(|_| StoreError::Corrupt("version out of range".into()))?;
    sqlx::query(
        "INSERT INTO events (org_id, seq, at, kind, actor, object_id, type_name, version, acl_root, path, principal_id, access, properties, annotation_id, private_to, grantees, holder) \
         VALUES ($1, $2, coldline_now(), $3, $4, $5, $6, $7, (SELECT acl_root FROM objects WHERE id = $5), $8, $9, $10, $11, $12, $13, $14, $15)",
    )
    .bind(org.as_uuid())
    .bind(seq)
    .bind(change.kind)
    .bind(actor.map(|a| a.as_uuid()))
    .bind(object_id)
    .bind(change.object.map(|o| o.type_ref.name.as_str().to_owned()))
    .bind(version)
    .bind(change.object.map(|o| o.path.iter().map(ObjectId::as_uuid).collect::<Vec<_>>()))
    .bind(change.principal.map(|p| p.as_uuid()))
    .bind(reach)
    .bind(&change.properties)
    .bind(annotation.map(|a| a.id.as_uuid()))
    .bind(annotation.and_then(|a| a.private_to).map(|p| p.as_uuid()))
    .bind(grantees.map(|g| g.iter().map(PrincipalId::as_uuid).collect::<Vec<_>>()))
    .bind(annotation.and_then(|a| a.holder).map(|p| p.as_uuid()))
    .execute(&mut **tx)
    .await?;
    sqlx::query("SELECT pg_notify($1, $2)")
        .bind(EVENTS_CHANNEL)
        .bind(format!("{org} {seq}"))
        .execute(&mut **tx)
        .await?;
    let seq = u64::try_from(seq).map_err(|_| StoreError::Corrupt("sequence".into()))?;
    let mut details = change.details;
    if let (Value::Object(map), Some(p)) = (&mut details, change.principal) {
        map.entry("principal")
            .or_insert_with(|| Value::String(p.to_string()));
    }
    // What someone does to an object while emergency access of theirs reaches it is tagged
    // with its request (spec 4.11). Not what is set for someone else in their name, as a
    // notification to whoever manages it is: that is not theirs to have done.
    let theirs = annotation
        .as_ref()
        .is_none_or(|a| a.holder.is_none() || a.holder == actor);
    if let (Value::Object(map), Some(actor), Some(object)) = (&mut details, actor, change.object)
        && theirs
        && !map.contains_key("request")
    {
        let mut reached: Vec<uuid::Uuid> = object.path.iter().map(ObjectId::as_uuid).collect();
        reached.push(object.id.as_uuid());
        let request: Option<uuid::Uuid> = sqlx::query_scalar(
            "SELECT e.id FROM emergency_requests e \
             WHERE e.requester = $1 AND e.state = 'granted' AND e.expires_at > coldline_now() \
               AND e.object_id = ANY($2) \
             ORDER BY e.requested_at DESC LIMIT 1",
        )
        .bind(actor.as_uuid())
        .bind(reached)
        .fetch_optional(&mut **tx)
        .await?;
        if let Some(request) = request {
            map.insert("emergency".into(), Value::String(request.to_string()));
        }
    }
    audit::append(
        tx,
        audit::Record {
            org,
            actor,
            action: change.kind,
            object: change.object.map(|o| o.id),
            details,
            event_seq: Some(seq),
        },
    )
    .await?;
    Ok(seq)
}
