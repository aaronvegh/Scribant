//! Docs' Shared with me, asked of the server (decision 0184): the objects the user can view
//! whose container they cannot, so that a device that holds only some scopes can list what was
//! shared with them alone.

use std::collections::BTreeSet;

use scribant_model::{Object, ObjectId, TypeName};
use uuid::Uuid;

use crate::Store;
use crate::context::PermissionContext;
use crate::error::Result;
use crate::feed::Reader;
use crate::rows::{self, object_columns};

/// The most a page of Shared with me holds.
pub const SHARED_PAGE: usize = 100;

impl Reader {
    /// A page of at most `limit` objects of `types` that the actor can view and whose parent
    /// they cannot, by id after `after`, and whether more follow.
    ///
    /// The SQL only narrows the candidates: objects that are their own access boundary with
    /// an entry for one of the actor's principals, and those the actor owns in a container
    /// someone else owns. An object that inherits has its parent's entries, so it is viewable
    /// through them only where its parent is too; the owner holds everything of their own.
    /// Each candidate and its parent are then decided by `scribant-authz`.
    async fn shared_page(
        &mut self,
        types: &[TypeName],
        after: Option<ObjectId>,
        limit: usize,
    ) -> Result<(Vec<Object>, bool)> {
        let types: Vec<&str> = types.iter().map(TypeName::as_str).collect();
        let principals = self.authz.principal_uuids();
        let actor = self.ctx.actor().as_uuid();
        let target = limit.saturating_add(1);
        // Read in pieces a little larger than the page, since some candidates are refused.
        let piece = i64::try_from(target).unwrap_or(i64::MAX).max(16);
        let mut cursor = after.map(|a| a.as_uuid());
        let mut found = Vec::new();
        loop {
            // Each branch is found by its own index: the actor's entries, and what they own.
            let rows = sqlx::query(concat!(
                "WITH c AS (",
                "SELECT e.boundary_id AS cid FROM access_entries e WHERE e.principal_id = ANY($3) ",
                "AND (e.expires_at IS NULL OR e.expires_at > $4) ",
                "UNION SELECT o.id FROM objects o WHERE o.owner = $5 AND o.type_name = ANY($1) ",
                "AND NOT EXISTS (SELECT 1 FROM objects p WHERE p.id = o.parent_id AND p.owner = $5)) ",
                "SELECT ",
                object_columns!(),
                " FROM objects o JOIN c ON c.cid = o.id WHERE o.state = 'live' AND o.type_name = ANY($1) ",
                "AND o.parent_id IS NOT NULL AND ($2::uuid IS NULL OR o.id > $2) ORDER BY o.id LIMIT $6"
            ))
            .bind(&types)
            .bind(cursor)
            .bind(&principals)
            .bind(self.authz.now)
            .bind(actor)
            .bind(piece)
            .fetch_all(&mut *self.tx)
            .await?;
            let exhausted = i64::try_from(rows.len()).unwrap_or(i64::MAX) < piece;
            let candidates = rows.iter().map(rows::object).collect::<Result<Vec<_>>>()?;
            if let Some(last) = candidates.last() {
                cursor = Some(last.id.as_uuid());
            }
            let order: Vec<ObjectId> = candidates.iter().map(|o| o.id).collect();
            let mut viewable = self.viewable_among(candidates).await?;
            let parents: BTreeSet<ObjectId> = viewable.values().filter_map(|o| o.parent).collect();
            let seen = self.viewable_ids(&parents).await?;
            for id in order {
                let Some(object) = viewable.remove(&id) else {
                    continue;
                };
                if object.parent.is_some_and(|p| !seen.contains(&p)) {
                    found.push(object);
                    if found.len() == target {
                        break;
                    }
                }
            }
            if exhausted || found.len() == target {
                break;
            }
        }
        let more = found.len() == target;
        if more {
            found.pop();
        }
        Ok((found, more))
    }

    /// Of `ids`, those the actor can view.
    async fn viewable_ids(&mut self, ids: &BTreeSet<ObjectId>) -> Result<BTreeSet<ObjectId>> {
        if ids.is_empty() {
            return Ok(BTreeSet::new());
        }
        let uuids: Vec<Uuid> = ids.iter().map(ObjectId::as_uuid).collect();
        let rows = sqlx::query(concat!(
            "SELECT ",
            object_columns!(),
            " FROM objects o WHERE o.id = ANY($1)"
        ))
        .bind(&uuids)
        .fetch_all(&mut *self.tx)
        .await?;
        let objects = rows.iter().map(rows::object).collect::<Result<Vec<_>>>()?;
        Ok(self.viewable_among(objects).await?.into_keys().collect())
    }
}

impl Store {
    /// Docs' Shared with me (decision 0184): a page of at most `limit` objects of `types`
    /// (up to [`SHARED_PAGE`]) that `ctx`'s actor can view but whose container they cannot,
    /// live ones only, by id after `after`, and whether more follow. Empty for someone who is
    /// no longer an active member, as the directory is.
    ///
    /// # Errors
    /// If the org or actor does not exist, or the database fails.
    #[tracing::instrument(skip(self, types), fields(org = %ctx.org()))]
    pub async fn shared_with_me(
        &self,
        ctx: &PermissionContext,
        types: &[TypeName],
        after: Option<ObjectId>,
        limit: usize,
    ) -> Result<(Vec<Object>, bool)> {
        let mut reader = self.reader(ctx).await?;
        let found = if reader.active() && !types.is_empty() {
            reader
                .shared_page(types, after, limit.clamp(1, SHARED_PAGE))
                .await?
        } else {
            (Vec::new(), false)
        };
        reader.finish().await?;
        Ok(found)
    }
}
