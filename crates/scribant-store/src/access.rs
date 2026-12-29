//! Access inside the store: loading what `scribant-authz` needs to decide, asking it, and
//! keeping access boundaries current (spec 4.14).
//!
//! Every store operation loads an [`Authz`] for the acting user in its own transaction, so a
//! change to a grant or a group takes effect on the very next operation (spec 4.10).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use scribant_authz::{
    Access, CoreVerb, Entry, OrgAction, OrgRole, RoleCatalog, SpaceCreation, Subject, Target,
    access, org_can,
};
use scribant_model::{
    AnnotationKind, Namespace, Object, ObjectId, PrincipalId, RoleDecl, RoleName, TypeDecl,
    TypeName, TypeRegistry,
};
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::context::PermissionContext;
use crate::error::{Result, StoreError};

/// Everything a decision needs, for one user in one transaction.
pub(crate) struct Authz {
    pub(crate) catalog: RoleCatalog,
    pub(crate) subject: Subject,
    pub(crate) policy: SpaceCreation,
    pub(crate) now: OffsetDateTime,
    /// The app acting for the subject, if one is (decision 0052).
    pub(crate) app: Option<Namespace>,
    /// The org's archived spaces (spec 10.1): they and what is in them are read-only.
    pub(crate) archived: Arc<BTreeSet<ObjectId>>,
}

fn corrupt(what: &str, detail: impl std::fmt::Display) -> StoreError {
    StoreError::Corrupt(format!("{what}: {detail}"))
}

/// The built-in roles, and the plugin and org roles from the `roles` table, in definition order.
pub(crate) async fn load_catalog(
    tx: &mut Transaction<'_, Postgres>,
    registry: &TypeRegistry,
) -> Result<RoleCatalog> {
    let mut catalog = RoleCatalog::new(registry).map_err(|e| corrupt("built-in role", e))?;
    let rows = sqlx::query("SELECT name, source, owner, verbs, types FROM roles ORDER BY seq")
        .fetch_all(&mut **tx)
        .await?;
    for row in rows {
        let name: String = row.try_get("name")?;
        let name: RoleName = name.parse().map_err(|e| corrupt("role name", e))?;
        let source: String = row.try_get("source")?;
        let owner: Option<String> = row.try_get("owner")?;
        let verbs: BTreeSet<String> = row
            .try_get::<Vec<String>, _>("verbs")?
            .into_iter()
            .collect();
        let types: Option<BTreeSet<TypeName>> = row
            .try_get::<Option<Vec<String>>, _>("types")?
            .map(|t| {
                t.iter()
                    .map(|n| n.parse::<TypeName>())
                    .collect::<Result<_, _>>()
            })
            .transpose()
            .map_err(|e| corrupt("role types", e))?;
        match (source.as_str(), owner) {
            ("plugin", Some(owner)) => {
                let owner: Namespace = owner.parse().map_err(|e| corrupt("role owner", e))?;
                let decl = RoleDecl { name, verbs, types };
                catalog
                    .add_plugin_role(&owner, &decl, registry)
                    .map_err(|e| corrupt("plugin role", e))?;
            }
            ("org", None) => catalog
                .set_org_role(&name, &verbs, types.as_ref(), registry)
                .map_err(|e| corrupt("org role", e))?,
            _ => return Err(corrupt("role source", source)),
        }
    }
    Ok(catalog)
}

/// The acting user: whether they are active, their groups and their org roles.
pub(crate) async fn load_subject(
    tx: &mut Transaction<'_, Postgres>,
    actor: PrincipalId,
) -> Result<Subject> {
    let active: bool = sqlx::query("SELECT active FROM users WHERE id = $1")
        .bind(actor.as_uuid())
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(StoreError::UnknownActor(actor))?
        .try_get("active")?;
    let mut principals: BTreeSet<PrincipalId> =
        sqlx::query("SELECT group_id FROM principal_closure WHERE principal_id = $1")
            .bind(actor.as_uuid())
            .fetch_all(&mut **tx)
            .await?
            .iter()
            .map(|r| r.try_get("group_id").map(PrincipalId::from_uuid))
            .collect::<Result<_, _>>()?;
    principals.insert(actor);
    let org_roles = sqlx::query("SELECT role FROM org_role_assignments WHERE user_id = $1")
        .bind(actor.as_uuid())
        .fetch_all(&mut **tx)
        .await?
        .iter()
        .map(|r| {
            let role: String = r.try_get("role")?;
            OrgRole::parse(&role).ok_or_else(|| corrupt("org role", role))
        })
        .collect::<Result<_>>()?;
    Ok(Subject {
        user: actor,
        active,
        principals,
        org_roles,
    })
}

impl Authz {
    /// Loads everything for `ctx`'s actor. `now` is the transaction's time.
    pub(crate) async fn load(
        tx: &mut Transaction<'_, Postgres>,
        ctx: &PermissionContext,
        registry: &TypeRegistry,
        now: OffsetDateTime,
    ) -> Result<Self> {
        let catalog = load_catalog(tx, registry).await?;
        let subject = load_subject(tx, ctx.actor()).await?;
        let policy: String = sqlx::query("SELECT space_creation FROM orgs WHERE id = $1")
            .bind(ctx.org().as_uuid())
            .fetch_optional(&mut **tx)
            .await?
            .ok_or(StoreError::OrgNotFound)?
            .try_get("space_creation")?;
        let policy = SpaceCreation::parse(&policy).ok_or_else(|| corrupt("policy", &policy))?;
        Ok(Self {
            catalog,
            subject,
            policy,
            now,
            app: ctx.app().cloned(),
            archived: Arc::new(archived_spaces(tx).await?),
        })
    }

    /// What a decision is about, of `object`: its type, its owner and creator, and whether it
    /// is an archived space or in one. A space is the second of what holds an object, below
    /// the org root.
    pub(crate) fn target<'a>(&self, object: &Object, decl: &'a TypeDecl) -> Target<'a> {
        Target {
            decl,
            is_root: object.is_root(),
            owner: object.owner,
            created_by: object.created_by,
            archived: self.archived.contains(&object.id)
                || object
                    .path
                    .get(1)
                    .is_some_and(|space| self.archived.contains(space)),
        }
    }

    /// Refuses to write an object of a type an app owns, unless that app is acting
    /// (decision 0052).
    pub(crate) fn require_writer(&self, decl: &TypeDecl) -> Result<()> {
        require_app(
            self.app.as_ref(),
            decl.app.as_ref(),
            "type",
            decl.type_ref.name.as_str(),
        )
    }

    /// Refuses to set or clear an annotation of a kind an app owns, unless that app is acting
    /// (decision 0052).
    pub(crate) fn require_kind_writer(&self, kind: &AnnotationKind) -> Result<()> {
        require_app(
            self.app.as_ref(),
            kind.app.as_ref(),
            "annotation kind",
            kind.name.as_str(),
        )
    }

    fn principal_ids(&self) -> Vec<Uuid> {
        self.subject
            .principals
            .iter()
            .map(PrincipalId::as_uuid)
            .collect()
    }

    /// The entries at `id`'s access boundary that name one of the subject's principals.
    pub(crate) async fn entries(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        id: ObjectId,
    ) -> Result<Vec<Entry>> {
        let rows = sqlx::query(
            "SELECT e.principal_id, e.role, e.expires_at, e.capped FROM objects o \
             JOIN access_entries e ON e.boundary_id = o.acl_root \
             WHERE o.id = $1 AND e.principal_id = ANY($2)",
        )
        .bind(id.as_uuid())
        .bind(self.principal_ids())
        .fetch_all(&mut **tx)
        .await?;
        rows.iter().map(entry).collect()
    }

    /// The entries at the boundaries of every child of `parent`, by child, for the subject.
    pub(crate) async fn child_entries(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        parent: ObjectId,
    ) -> Result<BTreeMap<ObjectId, Vec<Entry>>> {
        let rows = sqlx::query(
            "SELECT o.id, e.principal_id, e.role, e.expires_at, e.capped FROM objects o \
             JOIN access_entries e ON e.boundary_id = o.acl_root \
             WHERE o.parent_id = $1 AND e.principal_id = ANY($2)",
        )
        .bind(parent.as_uuid())
        .bind(self.principal_ids())
        .fetch_all(&mut **tx)
        .await?;
        let mut by_child: BTreeMap<ObjectId, Vec<Entry>> = BTreeMap::new();
        for row in &rows {
            by_child
                .entry(ObjectId::from_uuid(row.try_get("id")?))
                .or_default()
                .push(entry(row)?);
        }
        Ok(by_child)
    }

    /// The entries at the boundaries of each of `ids`, by object, for the subject.
    pub(crate) async fn entries_for(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        ids: &[Uuid],
    ) -> Result<BTreeMap<ObjectId, Vec<Entry>>> {
        let rows = sqlx::query(
            "SELECT o.id, e.principal_id, e.role, e.expires_at, e.capped FROM objects o \
             JOIN access_entries e ON e.boundary_id = o.acl_root \
             WHERE o.id = ANY($1) AND e.principal_id = ANY($2)",
        )
        .bind(ids)
        .bind(self.principal_ids())
        .fetch_all(&mut **tx)
        .await?;
        let mut by_object: BTreeMap<ObjectId, Vec<Entry>> = BTreeMap::new();
        for row in &rows {
            by_object
                .entry(ObjectId::from_uuid(row.try_get("id")?))
                .or_default()
                .push(entry(row)?);
        }
        Ok(by_object)
    }

    /// The subject's principals, for queries.
    pub(crate) fn principal_uuids(&self) -> Vec<Uuid> {
        self.principal_ids()
    }

    /// What the subject may do on `object`, given its entries.
    pub(crate) fn decide(&self, object: &Object, decl: &TypeDecl, entries: &[Entry]) -> Access {
        access(
            &self.catalog,
            &self.subject,
            self.target(object, decl),
            entries,
            self.now,
        )
    }

    /// What the subject may do on `object`.
    pub(crate) async fn access_on(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        object: &Object,
        decl: &TypeDecl,
    ) -> Result<Access> {
        let entries = self.entries(tx, object.id).await?;
        Ok(self.decide(object, decl, &entries))
    }

    /// Requires `verb` on `object`. Someone who may not, and cannot see the object either, is
    /// told it does not exist, so that ids reveal nothing (decision 0008). Seeing is not needed
    /// to use a verb that is allowed: an author keeps `edit` and `delete` (spec 4.12) even
    /// where they can no longer see. Any verb but `view` is a write, so an object an app owns
    /// also needs that app to be acting (decision 0052).
    pub(crate) async fn require(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        object: &Object,
        decl: &TypeDecl,
        verb: CoreVerb,
    ) -> Result<Access> {
        let access = self.access_on(tx, object, decl).await?;
        require_verb(&access, object.id, verb)?;
        if verb != CoreVerb::View {
            self.require_writer(decl)?;
        }
        Ok(access)
    }

    /// Requires an org-level action (spec 4.11).
    pub(crate) fn require_org(&self, action: OrgAction) -> Result<()> {
        if org_can(&self.subject, action) {
            Ok(())
        } else {
            Err(StoreError::Forbidden {
                action: format!("{action:?}"),
                object: None,
            })
        }
    }
}

fn require_app(
    acting: Option<&Namespace>,
    owner: Option<&Namespace>,
    what: &str,
    name: &str,
) -> Result<()> {
    match owner {
        Some(owner) if acting != Some(owner) => Err(StoreError::AppOwned {
            app: owner.clone(),
            what: format!("{what} `{name}`"),
        }),
        _ => Ok(()),
    }
}

/// Checks an already-decided `access` for `verb`.
pub(crate) fn require_verb(access: &Access, id: ObjectId, verb: CoreVerb) -> Result<()> {
    if access.allows_core(verb) {
        Ok(())
    } else {
        Err(denied(access, id, verb.as_str()))
    }
}

/// The error for an action that is not allowed: `NotFound` for someone who cannot see the
/// object, so that ids reveal nothing, otherwise `Forbidden` (decision 0008), or `Archived`
/// in an archived space, where nobody may (spec 10.1).
pub(crate) fn denied(access: &Access, id: ObjectId, action: &str) -> StoreError {
    if !access.allows_core(CoreVerb::View) {
        StoreError::NotFound(id)
    } else if access.archived() {
        StoreError::Archived(id)
    } else {
        StoreError::Forbidden {
            action: action.to_owned(),
            object: Some(id),
        }
    }
}

/// The org's archived spaces (spec 10.1), for [`Authz`].
pub(crate) async fn archived_spaces(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<BTreeSet<ObjectId>> {
    let rows: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM objects \
         WHERE type_name = 'coldline.space' AND lifecycle_state = 'archived' \
           AND org_id = coldline_current_org()",
    )
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows.into_iter().map(ObjectId::from_uuid).collect())
}

fn entry(row: &sqlx::postgres::PgRow) -> Result<Entry> {
    let role: String = row.try_get("role")?;
    Ok(Entry {
        principal: PrincipalId::from_uuid(row.try_get("principal_id")?),
        role: role.parse().map_err(|e| corrupt("entry role", e))?,
        expires: row.try_get("expires_at")?,
        capped: row.try_get("capped")?,
    })
}

/// The access boundary a new child of `parent` points at, unless it is a boundary itself.
pub(crate) async fn acl_root_of(
    tx: &mut Transaction<'_, Postgres>,
    id: ObjectId,
) -> Result<ObjectId> {
    let row = sqlx::query("SELECT acl_root FROM objects WHERE id = $1")
        .bind(id.as_uuid())
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(StoreError::NotFound(id))?;
    Ok(ObjectId::from_uuid(row.try_get("acl_root")?))
}

/// Brings access boundaries up to date after something changed at `id`: a grant was added or
/// removed there, its inheritance was switched, or it moved (spec 4.14). In one transaction:
///
/// 1. Whether `id` is a boundary: the root, not inheriting, capping what it inherits
///    (decision 0052), or holding grants of its own.
/// 2. `acl_root` for `id` and every object below it that is not below a deeper boundary.
/// 3. The entries of every boundary at or below `id`, each its own grants plus those of each
///    boundary above it, up to and including the first that does not inherit. A grant made
///    above a capping container on the way down gives a capped entry.
///
/// Objects below a deeper boundary keep their `acl_root`, so most changes rewrite few rows.
pub(crate) async fn refresh(tx: &mut Transaction<'_, Postgres>, id: ObjectId) -> Result<()> {
    refresh_boundaries(tx, id).await?;
    // Attachments made from here or below follow the new access (decision 0031).
    crate::attachments::refresh_from(tx, id).await
}

/// The boundaries part of [`refresh`], without the attachments that follow.
pub(crate) async fn refresh_boundaries(
    tx: &mut Transaction<'_, Postgres>,
    id: ObjectId,
) -> Result<()> {
    let row = sqlx::query(
        "SELECT parent_id, (parent_id IS NULL OR NOT inherits OR inherits_capped OR EXISTS (SELECT 1 FROM grants g WHERE g.object_id = o.id)) AS boundary \
         FROM objects o WHERE id = $1",
    )
    .bind(id.as_uuid())
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(StoreError::NotFound(id))?;
    let boundary: bool = row.try_get("boundary")?;
    let parent: Option<Uuid> = row.try_get("parent_id")?;
    let new_root = match (boundary, parent) {
        (true, _) => id,
        (false, Some(parent)) => acl_root_of(tx, ObjectId::from_uuid(parent)).await?,
        (false, None) => return Err(StoreError::Corrupt("a root that is not a boundary".into())),
    };
    sqlx::query("UPDATE objects SET is_boundary = $2, acl_root = $3 WHERE id = $1")
        .bind(id.as_uuid())
        .bind(boundary)
        .bind(new_root.as_uuid())
        .execute(&mut **tx)
        .await?;
    // Below `id`: everything whose boundary is `id` or outside the subtree now points where
    // `id` does. Objects under a deeper boundary are left alone.
    sqlx::query(
        "UPDATE objects o SET acl_root = $2 \
         WHERE o.id IN (SELECT object_id FROM object_ancestors WHERE ancestor_id = $1) AND o.acl_root <> $2 AND NOT o.is_boundary \
         AND NOT EXISTS (SELECT 1 FROM objects b WHERE b.id = o.acl_root AND b.id IN (SELECT object_id FROM object_ancestors WHERE ancestor_id = $1))",
    )
    .bind(id.as_uuid())
    .bind(new_root.as_uuid())
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "DELETE FROM access_entries WHERE boundary_id IN \
         (SELECT id FROM objects WHERE id = $1 OR id IN (SELECT object_id FROM object_ancestors WHERE ancestor_id = $1))",
    )
    .bind(id.as_uuid())
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO access_entries (org_id, boundary_id, grant_id, principal_id, role, expires_at, capped) \
         SELECT b.org_id, b.id, g.id, g.principal_id, g.role, g.expires_at, \
             EXISTS (SELECT 1 FROM unnest(b.path || b.id) WITH ORDINALITY AS y (id, ord) \
                     JOIN objects z ON z.id = y.id WHERE z.inherits_capped AND y.ord > a.ord) \
         FROM objects b \
         CROSS JOIN LATERAL ( \
             SELECT COALESCE(max(a.ord), 1) AS cutoff \
             FROM unnest(b.path || b.id) WITH ORDINALITY AS a (id, ord) \
             JOIN objects x ON x.id = a.id \
             WHERE NOT x.inherits \
         ) c \
         CROSS JOIN LATERAL unnest(b.path || b.id) WITH ORDINALITY AS a (id, ord) \
         JOIN grants g ON g.object_id = a.id \
         WHERE b.is_boundary AND (b.id = $1 OR b.id IN (SELECT object_id FROM object_ancestors WHERE ancestor_id = $1)) AND a.ord >= c.cutoff",
    )
    .bind(id.as_uuid())
    .execute(&mut **tx)
    .await?;
    Ok(())
}
