//! Grants from attachments (spec 4.5, decision 0031).
//!
//! Attaching a file to a message or a mail item is an `attachment` link, and needs `share` on
//! the file: whoever attaches it gives everyone who can view the source Viewer on the file.
//! Those grants are rows in `grants` naming the source in `via`, so boundaries, listing and
//! checks treat them as any other. They follow the source's access as it changes: someone
//! added to a conversation sees its attachments, as they see its history (spec 4.12), and
//! someone removed loses them. Whenever access is worked out again at or above a source, its
//! attachments' grants are rewritten here; and whenever the source is trashed, restored or
//! changes owner.
//!
//! An object is never both a source and a target of attachments, and only objects that hold
//! nothing can be attached, so the rewriting never reaches a second level.

use std::collections::{BTreeMap, BTreeSet};

use scribant_authz::{Action, CoreVerb, RoleCatalog};
use scribant_model::{Object, ObjectId, PrincipalId, RoleName, State, TypeRegistry};
use serde_json::json;
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::access::{self, load_catalog};
use crate::error::{Result, StoreError};
use crate::journal::{self, Change, Reach};
use crate::objects::{decl_of, fetch};

/// The role an attachment gives.
const VIEWER: &str = scribant_authz::roles::VIEWER;

/// One principal's grant from an attachment: whether it is hidden, and when it lapses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Shape {
    hidden: bool,
    expires_at: Option<OffsetDateTime>,
}

impl Shape {
    /// Two ways to view the source make one grant: hidden only if both are, and lapsing only
    /// when both have.
    fn merge(self, other: Self) -> Self {
        Self {
            hidden: self.hidden && other.hidden,
            expires_at: match (self.expires_at, other.expires_at) {
                (Some(a), Some(b)) => Some(a.max(b)),
                _ => None,
            },
        }
    }
}

/// Who can view `source` through its grants and its owner, as attachment grants: each with a
/// role that allows `view` on the source's type. Nobody, if the source is not live.
async fn viewers(
    tx: &mut Transaction<'_, Postgres>,
    registry: &TypeRegistry,
    catalog: &RoleCatalog,
    source: &Object,
) -> Result<BTreeMap<PrincipalId, Shape>> {
    let mut viewers = BTreeMap::new();
    if source.state != State::Live {
        return Ok(viewers);
    }
    let decl = decl_of(registry, &source.type_ref)?;
    let rows = sqlx::query(
        "SELECT e.principal_id, e.role, e.expires_at, COALESCE(g.hidden, false) AS hidden \
         FROM objects s JOIN access_entries e ON e.boundary_id = s.acl_root \
         LEFT JOIN grants g ON g.id = e.grant_id WHERE s.id = $1",
    )
    .bind(source.id.as_uuid())
    .fetch_all(&mut **tx)
    .await?;
    for row in rows {
        let role: String = row.try_get("role")?;
        let role: RoleName = role
            .parse()
            .map_err(|e| StoreError::Corrupt(format!("entry role: {e}")))?;
        if !catalog
            .verbs_on(&role, &decl)
            .contains(&Action::Core(CoreVerb::View))
        {
            continue;
        }
        let shape = Shape {
            hidden: row.try_get("hidden")?,
            expires_at: row.try_get("expires_at")?,
        };
        let principal = PrincipalId::from_uuid(row.try_get("principal_id")?);
        let merged = viewers
            .get(&principal)
            .map_or(shape, |s: &Shape| s.merge(shape));
        viewers.insert(principal, merged);
    }
    // The owner views it, unless the owner is an external contact, as the sender of mail from
    // outside is (decision 0098): a contact holds no grants (spec 4.8).
    let owner_is_contact: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM principals WHERE id = $1 AND kind = 'contact')",
    )
    .bind(source.owner.as_uuid())
    .fetch_one(&mut **tx)
    .await?;
    if !owner_is_contact {
        viewers.insert(
            source.owner,
            Shape {
                hidden: false,
                expires_at: None,
            },
        );
    }
    Ok(viewers)
}

/// Rewrites the grants the attachment of `target` to `source` gives, if they changed, and
/// records the change on the target. Returns whether they changed.
pub(crate) async fn rewrite(
    tx: &mut Transaction<'_, Postgres>,
    registry: &TypeRegistry,
    catalog: &RoleCatalog,
    source: ObjectId,
    target: ObjectId,
) -> Result<bool> {
    let from = fetch(tx, source).await?;
    let linker: Option<Uuid> = sqlx::query_scalar(
        "SELECT created_by FROM links WHERE source_id = $1 AND target_id = $2 AND link_type = 'attachment'",
    )
    .bind(source.as_uuid())
    .bind(target.as_uuid())
    .fetch_optional(&mut **tx)
    .await?;
    // Without the link, nobody holds anything by it.
    let wanted = if linker.is_some() {
        viewers(tx, registry, catalog, &from).await?
    } else {
        BTreeMap::new()
    };
    let rows = sqlx::query(
        "SELECT principal_id, hidden, expires_at FROM grants WHERE object_id = $1 AND via = $2",
    )
    .bind(target.as_uuid())
    .bind(source.as_uuid())
    .fetch_all(&mut **tx)
    .await?;
    let mut held = BTreeMap::new();
    for row in rows {
        held.insert(
            PrincipalId::from_uuid(row.try_get("principal_id")?),
            Shape {
                hidden: row.try_get("hidden")?,
                expires_at: row.try_get("expires_at")?,
            },
        );
    }
    if held == wanted {
        return Ok(false);
    }
    // Only those whose grant by the attachment appeared, went, or changed can view anything
    // differently (decision 0168).
    let grantees: BTreeSet<PrincipalId> = held
        .keys()
        .chain(wanted.keys())
        .filter(|p| held.get(*p) != wanted.get(*p))
        .copied()
        .collect();
    sqlx::query("DELETE FROM grants WHERE object_id = $1 AND via = $2")
        .bind(target.as_uuid())
        .bind(source.as_uuid())
        .execute(&mut **tx)
        .await?;
    if let Some(linker) = linker {
        for (principal, shape) in &wanted {
            sqlx::query(
                "INSERT INTO grants (id, org_id, object_id, principal_id, role, granted_by, granted_at, expires_at, hidden, via) \
                 VALUES ($1, $2, $3, $4, $5, $6, coldline_now(), $7, $8, $9)",
            )
            .bind(Uuid::now_v7())
            .bind(from.org.as_uuid())
            .bind(target.as_uuid())
            .bind(principal.as_uuid())
            .bind(VIEWER)
            .bind(linker)
            .bind(shape.expires_at)
            .bind(shape.hidden)
            .bind(source.as_uuid())
            .execute(&mut **tx)
            .await?;
        }
    }
    access::refresh_boundaries(tx, target).await?;
    let file = fetch(tx, target).await?;
    // Who can view the file has changed; its viewers' clients work it out again. The audit
    // row counts the grants and never names them, since some may be hidden.
    journal::record_granted(
        tx,
        from.org,
        None,
        Change {
            kind: "attachment_access",
            object: Some(&file),
            principal: None,
            reach: Reach::Subtree,
            properties: None,
            details: json!({ "via": source, "viewers": wanted.len() }),
        },
        &grantees,
    )
    .await?;
    Ok(true)
}

/// Rewrites the grants of every attachment whose source is `id` or below it.
pub(crate) async fn refresh_from(tx: &mut Transaction<'_, Postgres>, id: ObjectId) -> Result<()> {
    let links: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT l.source_id, l.target_id FROM links l JOIN objects s ON s.id = l.source_id \
         WHERE l.link_type = 'attachment' AND (s.id = $1 OR s.id IN (SELECT object_id FROM object_ancestors WHERE ancestor_id = $1))",
    )
    .bind(id.as_uuid())
    .fetch_all(&mut **tx)
    .await?;
    if links.is_empty() {
        return Ok(());
    }
    let registry = Store::load_registry(tx).await?;
    let catalog = load_catalog(tx, &registry).await?;
    for (source, target) in links {
        rewrite(
            tx,
            &registry,
            &catalog,
            ObjectId::from_uuid(source),
            ObjectId::from_uuid(target),
        )
        .await?;
    }
    Ok(())
}

/// Checks an object may take part in an attachment from `source` to `target`: the target
/// holds nothing, is not itself the source of attachments, and the source is not attached
/// anywhere (decision 0031).
pub(crate) async fn check_ends(
    tx: &mut Transaction<'_, Postgres>,
    registry: &TypeRegistry,
    source: &Object,
    target: &Object,
) -> Result<()> {
    let target_decl = decl_of(registry, &target.type_ref)?;
    if target_decl.is_container() {
        return Err(StoreError::LinkRefused(
            "only something that holds nothing, such as a file, can be attached".into(),
        ));
    }
    let (target_attaches, source_attached): (bool, bool) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM links WHERE source_id = $1 AND link_type = 'attachment'), \
                EXISTS (SELECT 1 FROM links WHERE target_id = $2 AND link_type = 'attachment')",
    )
    .bind(target.id.as_uuid())
    .bind(source.id.as_uuid())
    .fetch_one(&mut **tx)
    .await?;
    if target_attaches || source_attached {
        return Err(StoreError::LinkRefused(
            "something attached cannot have attachments of its own".into(),
        ));
    }
    Ok(())
}

/// The files a body names, in file fields and as images in rich text: what the object attaches
/// (decision 0076).
pub(crate) fn body_files(
    references: &[scribant_model::Reference],
) -> std::collections::BTreeSet<ObjectId> {
    references
        .iter()
        .filter_map(|r| match r {
            scribant_model::Reference::File { id, .. } => Some(*id),
            _ => None,
        })
        .collect()
}

impl crate::write::Write {
    /// Keeps `source`'s attachments in step with the files its body names (decision 0076):
    /// links each it names now and did not before, and unlinks each it no longer names, in the
    /// write's transaction, so a body is never stored naming a file its readers cannot open.
    /// Attachments to files the body never named are left alone.
    ///
    /// # Errors
    /// [`StoreError::NotShareable`] for a file the actor may not share; or as for any link.
    pub(crate) async fn attach_body_files(
        &mut self,
        source: ObjectId,
        decl: &scribant_model::TypeDecl,
        body: &serde_json::Value,
        before: &std::collections::BTreeSet<ObjectId>,
        after: &std::collections::BTreeSet<ObjectId>,
    ) -> Result<()> {
        let added: Vec<ObjectId> = after.difference(before).copied().collect();
        let passed = if added.is_empty() {
            BTreeMap::new()
        } else {
            self.passed_on(decl, body).await?
        };
        for file in added {
            match self
                .link_passed(
                    source,
                    file,
                    scribant_model::LinkType::Attachment,
                    passed.get(&file),
                )
                .await
            {
                Ok(_) => {}
                Err(StoreError::Grant(scribant_authz::GrantRefusal::NoShare)) => {
                    let target = fetch(&mut self.tx, file).await?;
                    let name = target
                        .body
                        .get("name")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    return Err(StoreError::NotShareable { file, name });
                }
                Err(other) => return Err(other),
            }
        }
        for &file in before.difference(after) {
            self.unlink(source, file, scribant_model::LinkType::Attachment)
                .await?;
        }
        Ok(())
    }

    /// The files that may be passed on: each attached to a live object the body names in a
    /// field that passes attachments on, such as the item a forward forwards, with the
    /// writer's access there, for `scribant-authz` to decide by (decision 0077).
    async fn passed_on(
        &mut self,
        decl: &scribant_model::TypeDecl,
        body: &serde_json::Value,
    ) -> Result<BTreeMap<ObjectId, scribant_authz::Access>> {
        let mut passed = BTreeMap::new();
        for (name, field) in &decl.fields {
            if !field.passes_attachments {
                continue;
            }
            let Some(named) = body
                .get(name.as_str())
                .and_then(serde_json::Value::as_str)
                .and_then(|t| t.parse::<ObjectId>().ok())
            else {
                continue;
            };
            let original = match fetch(&mut self.tx, named).await {
                Ok(original) => original,
                Err(StoreError::NotFound(_)) => continue,
                Err(other) => return Err(other),
            };
            if original.state != scribant_model::State::Live {
                continue;
            }
            let original_decl = decl_of(&self.registry, &original.type_ref)?;
            let access = self
                .authz
                .access_on(&mut self.tx, &original, &original_decl)
                .await?;
            let rows: Vec<uuid::Uuid> = sqlx::query_scalar(
                "SELECT target_id FROM links WHERE source_id = $1 AND link_type = 'attachment'",
            )
            .bind(original.id.as_uuid())
            .fetch_all(&mut *self.tx)
            .await?;
            passed.extend(
                rows.into_iter()
                    .map(|file| (ObjectId::from_uuid(file), access.clone())),
            );
        }
        Ok(passed)
    }
}
