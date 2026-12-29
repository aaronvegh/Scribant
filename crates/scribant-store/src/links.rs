//! Links between objects (spec 4.5, decision 0029).
//!
//! A link is a typed, directed edge between two objects of one org. It carries a relationship,
//! never access. Creating one needs `edit` on the source and `view` on the target; a target the
//! actor cannot view is refused as if it did not exist (decision 0008). Removing one needs the
//! same, so that the answer reveals nothing about hidden objects. A reader sees a link only if
//! they can view its far end; otherwise an attachment or a reply is shown as restricted, and
//! other types are left out. Each change is an event on the source.

use std::collections::BTreeMap;

use scribant_authz::CoreVerb;
use scribant_model::{Link, LinkType, Object, ObjectId, PrincipalId};
use serde_json::json;
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::access::require_verb;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::feed::Reader;
use crate::journal::{Change, Reach};
use crate::objects::{decl_of, fetch, require_live};
use crate::rows::object_columns;
use crate::write::Write;

/// A link with the object at its far end, if the reader can view it.
pub type LinkedObject = (Link, Option<Object>);

fn link_type(row: &PgRow) -> Result<LinkType> {
    let name: String = row.try_get("link_type")?;
    name.parse()
        .map_err(|e| StoreError::Corrupt(format!("link type: {e}")))
}

/// A link as stored.
struct Stored {
    source: ObjectId,
    target: ObjectId,
    link_type: LinkType,
    created_by: PrincipalId,
    created_at: OffsetDateTime,
}

fn read_row(row: &PgRow) -> Result<Stored> {
    Ok(Stored {
        source: ObjectId::from_uuid(row.try_get("source_id")?),
        target: ObjectId::from_uuid(row.try_get("target_id")?),
        link_type: link_type(row)?,
        created_by: PrincipalId::from_uuid(row.try_get("created_by")?),
        created_at: row.try_get("created_at")?,
    })
}

impl Write {
    /// Loads a link's two ends and checks the actor may change links from `source` to
    /// `target`: `edit` on a live source, `view` on the target.
    async fn link_ends(
        &mut self,
        source: ObjectId,
        target: ObjectId,
    ) -> Result<(Object, Object, scribant_authz::Access)> {
        if source == target {
            return Err(StoreError::LinkRefused(
                "an object cannot link to itself".into(),
            ));
        }
        let from = fetch(&mut self.tx, source).await?;
        let decl = decl_of(&self.registry, &from.type_ref)?;
        let access = self.authz.access_on(&mut self.tx, &from, &decl).await?;
        require_verb(&access, source, CoreVerb::Edit)?;
        self.authz.require_writer(&decl)?;
        require_live(&from)?;
        let to = fetch(&mut self.tx, target).await?;
        let decl = decl_of(&self.registry, &to.type_ref)?;
        let access = self.authz.access_on(&mut self.tx, &to, &decl).await?;
        if !access.allows_core(CoreVerb::View) {
            return Err(StoreError::NotFound(target));
        }
        Ok((from, to, access))
    }

    /// Links `source` to `target`. See [`Store::link`].
    pub(crate) async fn link(
        &mut self,
        source: ObjectId,
        target: ObjectId,
        link_type: LinkType,
    ) -> Result<Link> {
        self.link_passed(source, target, link_type, None).await
    }

    /// As [`Write::link`], for an attachment that may be passed on: `passed_from` is the
    /// actor's access on an original that attaches the target, which the source names in a
    /// field that passes attachments on (decision 0077). `scribant-authz` decides.
    pub(crate) async fn link_passed(
        &mut self,
        source: ObjectId,
        target: ObjectId,
        link_type: LinkType,
        passed_from: Option<&scribant_authz::Access>,
    ) -> Result<Link> {
        let (from, to, to_access) = self.link_ends(source, target).await?;
        let attachment = link_type == LinkType::Attachment;
        if attachment {
            // Attaching gives everyone who can view the source Viewer on the target, so it
            // needs what granting that needs; otherwise it is blocked (spec 4.5).
            crate::attachments::check_ends(&mut self.tx, &self.registry, &from, &to).await?;
            let to_decl = decl_of(&self.registry, &to.type_ref)?;
            scribant_authz::check_attach(
                &self.authz.catalog,
                &to_access,
                self.authz.target(&to, &to_decl),
                passed_from,
            )?;
        }
        self.insert_link(&from, target, link_type).await
    }

    /// Attaches `file` to `source` for the platform, with no writer's check: for mail coming in,
    /// whose files are new and its own (decision 0098). The ends are checked as for any
    /// attachment.
    pub(crate) async fn attach_as_platform(
        &mut self,
        source: &Object,
        file: ObjectId,
    ) -> Result<Link> {
        let to = crate::objects::fetch(&mut self.tx, file).await?;
        crate::attachments::check_ends(&mut self.tx, &self.registry, source, &to).await?;
        self.insert_link(source, file, LinkType::Attachment).await
    }

    /// Inserts a link whose ends are checked, and records it; an attachment's grants follow.
    async fn insert_link(
        &mut self,
        from: &Object,
        target: ObjectId,
        link_type: LinkType,
    ) -> Result<Link> {
        let source = from.id;
        let attachment = link_type == LinkType::Attachment;
        let inserted = sqlx::query(
            "INSERT INTO links (org_id, source_id, target_id, link_type, created_at, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT DO NOTHING",
        )
        .bind(self.ctx.org().as_uuid())
        .bind(source.as_uuid())
        .bind(target.as_uuid())
        .bind(link_type.as_str())
        .bind(self.now)
        .bind(self.ctx.actor().as_uuid())
        .execute(&mut *self.tx)
        .await?
        .rows_affected()
            == 1;
        let row = sqlx::query(
            "SELECT source_id, target_id, link_type, created_at, created_by FROM links \
             WHERE source_id = $1 AND target_id = $2 AND link_type = $3",
        )
        .bind(source.as_uuid())
        .bind(target.as_uuid())
        .bind(link_type.as_str())
        .fetch_one(&mut *self.tx)
        .await?;
        let row = read_row(&row)?;
        if inserted && attachment {
            crate::attachments::rewrite(
                &mut self.tx,
                &self.registry,
                &self.authz.catalog,
                source,
                target,
            )
            .await?;
        }
        if inserted {
            self.record(Change {
                kind: "link_created",
                object: Some(from),
                principal: None,
                reach: Reach::None,
                properties: None,
                details: json!({ "target": target, "link_type": link_type }),
            })
            .await?;
        }
        Ok(Link {
            source: row.source,
            target: Some(row.target),
            link_type: row.link_type,
            created_by: row.created_by,
            created_at: row.created_at,
        })
    }

    /// Removes a link. See [`Store::unlink`].
    pub(crate) async fn unlink(
        &mut self,
        source: ObjectId,
        target: ObjectId,
        link_type: LinkType,
    ) -> Result<bool> {
        let (from, _, _) = self.link_ends(source, target).await?;
        let removed = sqlx::query(
            "DELETE FROM links WHERE source_id = $1 AND target_id = $2 AND link_type = $3",
        )
        .bind(source.as_uuid())
        .bind(target.as_uuid())
        .bind(link_type.as_str())
        .execute(&mut *self.tx)
        .await?
        .rows_affected()
            == 1;
        if removed && link_type == LinkType::Attachment {
            // The link's grants go with it.
            crate::attachments::rewrite(
                &mut self.tx,
                &self.registry,
                &self.authz.catalog,
                source,
                target,
            )
            .await?;
        }
        if removed {
            self.record(Change {
                kind: "link_removed",
                object: Some(&from),
                principal: None,
                reach: Reach::None,
                properties: None,
                details: json!({ "target": target, "link_type": link_type }),
            })
            .await?;
        }
        Ok(removed)
    }
}

impl Reader {
    /// The objects among `ids` the actor can view, by id.
    async fn viewable_by_id(&mut self, ids: Vec<Uuid>) -> Result<BTreeMap<ObjectId, Object>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            object_columns!(),
            " FROM objects WHERE id = ANY($1)"
        ))
        .bind(ids)
        .fetch_all(&mut *self.tx)
        .await?;
        let candidates = rows
            .iter()
            .map(crate::rows::object)
            .collect::<Result<Vec<_>>>()?;
        Ok(self
            .access_among(candidates)
            .await?
            .into_iter()
            .map(|(id, (object, _))| (id, object))
            .collect())
    }

    /// Checks the actor can view `id`, or answers that it does not exist.
    async fn require_view(&mut self, id: ObjectId) -> Result<()> {
        let object = fetch(&mut self.tx, id).await?;
        let decl = decl_of(&self.registry, &object.type_ref)?;
        let access = self.authz.access_on(&mut self.tx, &object, &decl).await?;
        if access.allows_core(CoreVerb::View) {
            Ok(())
        } else {
            Err(StoreError::NotFound(id))
        }
    }

    /// The links from `source`, as the actor sees them. See [`Store::links_from`].
    pub(crate) async fn links_from(&mut self, source: ObjectId) -> Result<Vec<LinkedObject>> {
        self.require_view(source).await?;
        let rows = sqlx::query(
            "SELECT source_id, target_id, link_type, created_at, created_by FROM links \
             WHERE source_id = $1 ORDER BY created_at, target_id, link_type",
        )
        .bind(source.as_uuid())
        .fetch_all(&mut *self.tx)
        .await?;
        let rows = rows.iter().map(read_row).collect::<Result<Vec<_>>>()?;
        let seen = self
            .viewable_by_id(rows.iter().map(|r| r.target.as_uuid()).collect())
            .await?;
        let mut out = Vec::new();
        for r in rows {
            let far = seen.get(&r.target).cloned();
            if far.is_none() && !r.link_type.shows_restricted() {
                continue;
            }
            out.push((
                Link {
                    source: r.source,
                    target: far.as_ref().map(|o| o.id),
                    link_type: r.link_type,
                    created_by: r.created_by,
                    created_at: r.created_at,
                },
                far,
            ));
        }
        Ok(out)
    }

    /// The links to `target` from objects the actor can view. See [`Store::links_to`].
    pub(crate) async fn links_to(&mut self, target: ObjectId) -> Result<Vec<LinkedObject>> {
        self.require_view(target).await?;
        let rows = sqlx::query(
            "SELECT source_id, target_id, link_type, created_at, created_by FROM links \
             WHERE target_id = $1 ORDER BY created_at, source_id, link_type",
        )
        .bind(target.as_uuid())
        .fetch_all(&mut *self.tx)
        .await?;
        let rows = rows.iter().map(read_row).collect::<Result<Vec<_>>>()?;
        let seen = self
            .viewable_by_id(rows.iter().map(|r| r.source.as_uuid()).collect())
            .await?;
        Ok(rows
            .into_iter()
            .filter_map(|r| {
                let far = seen.get(&r.source)?.clone();
                Some((
                    Link {
                        source: r.source,
                        target: Some(r.target),
                        link_type: r.link_type,
                        created_by: r.created_by,
                        created_at: r.created_at,
                    },
                    Some(far),
                ))
            })
            .collect())
    }
}

impl Store {
    /// Links `source` to `target` with `link_type` (spec 4.5). Needs `edit` on a live source
    /// and `view` on the target. Linking again changes nothing and returns the link as it is.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] if either end does not exist or the actor cannot view it;
    /// [`StoreError::Forbidden`] without `edit` on the source; [`StoreError::LinkRefused`] for
    /// a link from an object to itself.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn link(
        &self,
        ctx: &PermissionContext,
        source: ObjectId,
        target: ObjectId,
        link_type: LinkType,
    ) -> Result<Link> {
        let mut write = self.write(ctx).await?;
        let link = write.link(source, target, link_type).await?;
        write.commit().await?;
        Ok(link)
    }

    /// Removes the link from `source` to `target` of `link_type`, needing what creating it
    /// needs. Returns whether there was one.
    ///
    /// # Errors
    /// As [`Store::link`].
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn unlink(
        &self,
        ctx: &PermissionContext,
        source: ObjectId,
        target: ObjectId,
        link_type: LinkType,
    ) -> Result<bool> {
        let mut write = self.write(ctx).await?;
        let removed = write.unlink(source, target, link_type).await?;
        write.commit().await?;
        Ok(removed)
    }

    /// The links from `source`, oldest first, each with its target if the actor can view it.
    /// A link to a target they cannot view is shown without it if its type shows restricted
    /// items (attachments and replies), and left out otherwise. Needs `view` on `source`.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] if `source` does not exist or the actor cannot view it.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn links_from(
        &self,
        ctx: &PermissionContext,
        source: ObjectId,
    ) -> Result<Vec<LinkedObject>> {
        let mut reader = self.reader(ctx).await?;
        let links = reader.links_from(source).await?;
        reader.finish().await?;
        Ok(links)
    }

    /// Backlinks: the links to `target` from objects the actor can view, oldest first, each
    /// with its source. Needs `view` on `target`.
    ///
    /// # Errors
    /// [`StoreError::NotFound`] if `target` does not exist or the actor cannot view it.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn links_to(
        &self,
        ctx: &PermissionContext,
        target: ObjectId,
    ) -> Result<Vec<LinkedObject>> {
        let mut reader = self.reader(ctx).await?;
        let links = reader.links_to(target).await?;
        reader.finish().await?;
        Ok(links)
    }
}
