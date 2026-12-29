//! An open write: one transaction holding the org's write lock, with the actor's access loaded
//! (spec 6.2, 6.3). A single store operation uses one, and so does a whole batch of mutations,
//! so that a batch applies all or nothing (spec 5.7).

use scribant_model::{Object, TypeRegistry};
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;

use crate::Store;
use crate::access::Authz;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::journal::{self, Change, Reach};
use crate::objects::version_param;

/// An open write transaction.
pub(crate) struct Write {
    pub(crate) tx: Transaction<'static, Postgres>,
    pub(crate) ctx: PermissionContext,
    /// The transaction's time, used for every timestamp the write sets.
    pub(crate) now: OffsetDateTime,
    pub(crate) registry: TypeRegistry,
    pub(crate) authz: Authz,
    /// The sequence number of the last event recorded.
    pub(crate) seq: Option<u64>,
    /// Who has been notified about which object in this write, so that a person is told
    /// about a change once (decision 0053).
    pub(crate) notified:
        std::collections::BTreeSet<(scribant_model::ObjectId, scribant_model::PrincipalId)>,
}

impl Store {
    /// Opens a write for `ctx`'s actor.
    pub(crate) async fn write(&self, ctx: &PermissionContext) -> Result<Write> {
        let (mut tx, now) = self.begin_write(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, now).await?;
        Ok(Write {
            tx,
            ctx: ctx.clone(),
            now,
            registry,
            authz,
            seq: None,
            notified: std::collections::BTreeSet::new(),
        })
    }
}

impl Write {
    pub(crate) async fn commit(self) -> Result<()> {
        self.tx.commit().await?;
        Ok(())
    }

    /// Records a change about an annotation, and remembers its sequence number.
    pub(crate) async fn record_annotation(
        &mut self,
        change: Change<'_>,
        tag: journal::AnnotationTag,
    ) -> Result<u64> {
        let seq = journal::record_tagged(
            &mut self.tx,
            self.ctx.org(),
            Some(self.ctx.actor()),
            change,
            Some(tag),
        )
        .await?;
        self.seq = Some(seq);
        Ok(seq)
    }

    /// Records a change, and remembers its sequence number.
    pub(crate) async fn record(&mut self, change: Change<'_>) -> Result<u64> {
        let seq =
            journal::record(&mut self.tx, self.ctx.org(), Some(self.ctx.actor()), change).await?;
        self.seq = Some(seq);
        Ok(seq)
    }

    /// Records a change to one object that made its new version and may have changed the
    /// grants its granting fields give (spec 4.12). If it did, its reach is the object's subtree
    /// for the principals whose grants changed alone (decision 0168).
    pub(crate) async fn object_change_granting(
        &mut self,
        kind: &str,
        object: &Object,
        changed: &crate::field_grants::Changed,
        properties: Vec<String>,
        details: Value,
    ) -> Result<u64> {
        if !changed.grants_changed() {
            return self
                .object_change(kind, object, Reach::None, properties, details)
                .await;
        }
        let seq = journal::record_granted(
            &mut self.tx,
            self.ctx.org(),
            Some(self.ctx.actor()),
            Change {
                kind,
                object: Some(object),
                principal: None,
                reach: Reach::Subtree,
                properties: Some(properties),
                details,
            },
            &changed.grantees(),
        )
        .await?;
        self.seq = Some(seq);
        Ok(seq)
    }

    /// Records a change to one object that made its new version, naming the properties it
    /// changed (decision 0010).
    pub(crate) async fn object_change(
        &mut self,
        kind: &str,
        object: &Object,
        reach: Reach,
        properties: Vec<String>,
        details: Value,
    ) -> Result<u64> {
        self.record(Change {
            kind,
            object: Some(object),
            principal: None,
            reach,
            properties: Some(properties),
            details,
        })
        .await
    }

    /// Refuses a change based on `base`, an earlier version of `object`, if any of `changes`
    /// has changed since (spec 5.7, decision 0010). Changes to other properties merge. The
    /// refusal carries the current object only if the actor can view it.
    pub(crate) async fn check_base(
        &mut self,
        object: &Object,
        base: u64,
        changes: &[String],
        can_view: bool,
    ) -> Result<()> {
        if base == object.version {
            return Ok(());
        }
        if !self.changed_since(object, base, changes).await? {
            return Ok(());
        }
        // The current object, as the actor may see it, hidden fields included.
        let current = if can_view {
            Some(Box::new(self.shown(object.clone()).await?))
        } else {
            None
        };
        Err(StoreError::Conflict {
            id: object.id,
            current,
        })
    }

    /// Whether any of `changes` has changed on `object` since version `base`, or there is no
    /// knowing.
    async fn changed_since(
        &mut self,
        object: &Object,
        base: u64,
        changes: &[String],
    ) -> Result<bool> {
        if base == 0 || base > object.version {
            return Ok(true);
        }
        let rows = sqlx::query(
            "SELECT DISTINCT ON (version) version, properties FROM events \
             WHERE org_id = $1 AND object_id = $2 AND version > $3 AND properties IS NOT NULL \
             ORDER BY version",
        )
        .bind(self.ctx.org().as_uuid())
        .bind(object.id.as_uuid())
        .bind(version_param(base)?)
        .fetch_all(&mut *self.tx)
        .await?;
        // Without a record of every version since `base` (the event log keeps 30 days), there
        // is no knowing what changed, so the change conflicts.
        let known = u64::try_from(rows.len()).unwrap_or(u64::MAX);
        if known != object.version - base {
            return Ok(true);
        }
        for row in &rows {
            let since: Vec<String> = row.try_get("properties")?;
            if since.iter().any(|p| changes.contains(p)) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// The property name of a body field, as events record it.
pub(crate) fn body_property(field: &str) -> String {
    format!("body.{field}")
}
