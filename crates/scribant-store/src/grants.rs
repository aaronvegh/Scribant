//! Grants, inheritance, ownership and org roles of content (spec 4.9, 4.10, 4.12).

use std::collections::BTreeSet;

use scribant_authz::{
    Action, CoreVerb, GrantRefusal, OrgAction, check_appoint, check_grant, check_revoke,
    may_dismiss, may_transfer_owner, roles,
};
use scribant_model::{
    FieldName, GrantId, Object, ObjectId, PrincipalId, RoleName, TypeDecl, TypeName,
};
use serde_json::json;
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::access::{self, Authz, denied};
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::journal::{self, Change, Reach};
use crate::objects::{decl_of, fetch, record_history, require_live, version_param};
use crate::people::{kind_of, require_active_user};
use crate::write::Write;

/// The longest reason a grant may carry.
pub const MAX_REASON_CHARS: usize = 1000;

/// A grant: one principal, one role, one object (spec 4.10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    /// Its id.
    pub id: GrantId,
    /// The object it applies to.
    pub object: ObjectId,
    /// Who holds it.
    pub principal: PrincipalId,
    /// The role.
    pub role: RoleName,
    /// Who granted it.
    pub granted_by: PrincipalId,
    /// When.
    pub granted_at: OffsetDateTime,
    /// When it lapses, if it does.
    pub expires_at: Option<OffsetDateTime>,
    /// Why, if the granter said.
    pub reason: Option<String>,
    /// For an implicit grant, the field it comes from (spec 4.12, decision 0030). It changes
    /// only with the field, never by granting or revoking.
    pub field: Option<FieldName>,
    /// For a grant from an attachment, the object the file is attached to: everyone who can
    /// view it holds Viewer on the file (spec 4.5, decision 0031). It goes only with the
    /// attachment.
    pub via: Option<ObjectId>,
}

fn grant_row(row: &sqlx::postgres::PgRow) -> Result<Grant> {
    let role: String = row.try_get("role")?;
    Ok(Grant {
        id: GrantId::from_uuid(row.try_get("id")?),
        object: ObjectId::from_uuid(row.try_get("object_id")?),
        principal: PrincipalId::from_uuid(row.try_get("principal_id")?),
        role: role
            .parse()
            .map_err(|e| StoreError::Corrupt(format!("grant role: {e}")))?,
        granted_by: PrincipalId::from_uuid(row.try_get("granted_by")?),
        granted_at: row.try_get("granted_at")?,
        expires_at: row.try_get("expires_at")?,
        reason: row.try_get("reason")?,
        field: row
            .try_get::<Option<String>, _>("field")?
            .map(|f| f.parse())
            .transpose()
            .map_err(|e| StoreError::Corrupt(format!("grant field: {e}")))?,
        via: row
            .try_get::<Option<uuid::Uuid>, _>("via")?
            .map(ObjectId::from_uuid),
    })
}

/// The columns [`grant_row`] reads, as a macro so queries stay static strings.
macro_rules! grant_columns {
    () => {
        "id, object_id, principal_id, role, granted_by, granted_at, expires_at, reason, field, hidden, via"
    };
}

async fn insert_grant(
    tx: &mut Transaction<'_, Postgres>,
    ctx: &PermissionContext,
    g: &Grant,
) -> Result<()> {
    let inserted = sqlx::query(
        "INSERT INTO grants (id, org_id, object_id, principal_id, role, granted_by, granted_at, expires_at, reason) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(g.id.as_uuid())
    .bind(ctx.org().as_uuid())
    .bind(g.object.as_uuid())
    .bind(g.principal.as_uuid())
    .bind(g.role.as_str())
    .bind(g.granted_by.as_uuid())
    .bind(g.granted_at)
    .bind(g.expires_at)
    .bind(&g.reason)
    .execute(&mut **tx)
    .await;
    if let Err(sqlx::Error::Database(e)) = &inserted
        && e.is_unique_violation()
    {
        return Err(StoreError::GrantExists);
    }
    inserted?;
    if let Some(expires) = g.expires_at {
        crate::jobs::enqueue(
            tx,
            Some(ctx.org()),
            &crate::jobs::JobKind::LapseGrant(g.id),
            expires,
        )
        .await?;
    }
    Ok(())
}

impl Store {
    /// What the actor may do on an object: every action allowed, through grants on it and its
    /// ancestors, their groups, and implicit grants (spec 4.14).
    ///
    /// # Errors
    /// If the object does not exist, or the actor may neither see it nor do `action`.
    pub async fn can(
        &self,
        ctx: &PermissionContext,
        id: ObjectId,
        action: &Action,
    ) -> Result<bool> {
        let mut tx = self.begin(ctx.org()).await?;
        let now = self.now();
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, now).await?;
        let object = fetch(&mut tx, id).await?;
        let decl = decl_of(&registry, &object.type_ref)?;
        let access = authz.access_on(&mut tx, &object, &decl).await?;
        tx.commit().await?;
        if access.allows(action) {
            Ok(true)
        } else if access.allows_core(CoreVerb::View) {
            Ok(false)
        } else {
            Err(StoreError::NotFound(id))
        }
    }

    /// The grants made on an object itself, oldest first: explicit ones, and the implicit ones
    /// its fields give (spec 4.12), each naming its field. A hidden field's grants are listed
    /// whole for the object's creator and owner, and otherwise only those naming the actor or
    /// their groups, as the field itself is shown (decision 0030). Needs `view`.
    ///
    /// # Errors
    /// If the object does not exist or the actor cannot see it.
    pub async fn grants_on(&self, ctx: &PermissionContext, id: ObjectId) -> Result<Vec<Grant>> {
        let mut tx = self.begin(ctx.org()).await?;
        let now = self.now();
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, now).await?;
        let object = fetch(&mut tx, id).await?;
        let decl = decl_of(&registry, &object.type_ref)?;
        authz
            .require(&mut tx, &object, &decl, CoreVerb::View)
            .await?;
        let rows = sqlx::query(concat!(
            "SELECT ",
            grant_columns!(),
            " FROM grants WHERE object_id = $1 ORDER BY granted_at, id"
        ))
        .bind(id.as_uuid())
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        let target = authz.target(&object, &decl);
        let whole = scribant_authz::sees_hidden(&authz.subject, target);
        let mut grants = Vec::with_capacity(rows.len());
        for row in &rows {
            let grant = grant_row(row)?;
            let hidden: bool = row.try_get("hidden")?;
            if !hidden || whole || authz.subject.principals.contains(&grant.principal) {
                grants.push(grant);
            }
        }
        Ok(grants)
    }

    /// Everyone with access to an object through a grant, for the sharing dialog (spec 4.10,
    /// decision 0109): the grants on it and on each container it inherits from, up to and
    /// including the first that does not inherit, those on the object itself last. Each names
    /// the object it is on, so the dialog says where access comes from; `capped` marks a grant
    /// that a container capping what it inherits holds to `view` and `comment`. The owner holds
    /// everything as well, and is on the object. A hidden field's grants are listed as
    /// [`Store::grants_on`] lists them; lapsed grants are left out. Needs `view`.
    ///
    /// # Errors
    /// If the object does not exist or the actor cannot see it.
    pub async fn who_has_access(
        &self,
        ctx: &PermissionContext,
        id: ObjectId,
    ) -> Result<Vec<(Grant, bool)>> {
        let mut tx = self.begin(ctx.org()).await?;
        let now = self.now();
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, now).await?;
        let object = fetch(&mut tx, id).await?;
        let decl = decl_of(&registry, &object.type_ref)?;
        authz
            .require(&mut tx, &object, &decl, CoreVerb::View)
            .await?;
        let rows = sqlx::query(
            "SELECT g.id, g.object_id, g.principal_id, g.role, g.granted_by, g.granted_at,              g.expires_at, g.reason, g.field, g.hidden, g.via, e.capped              FROM objects o JOIN access_entries e ON e.boundary_id = o.acl_root              JOIN grants g ON g.id = e.grant_id              WHERE o.id = $1 AND (g.expires_at IS NULL OR g.expires_at > $2)              ORDER BY array_position(o.path || o.id, g.object_id), g.granted_at, g.id",
        )
        .bind(id.as_uuid())
        .bind(now)
        .fetch_all(&mut *tx)
        .await?;
        let mut grants = Vec::with_capacity(rows.len());
        for row in &rows {
            let grant = grant_row(row)?;
            let hidden: bool = row.try_get("hidden")?;
            if hidden && !authz.subject.principals.contains(&grant.principal) {
                // Seen whole only by those who see the field it comes from whole.
                let on = fetch(&mut tx, grant.object).await?;
                let on_decl = decl_of(&registry, &on.type_ref)?;
                if !scribant_authz::sees_hidden(&authz.subject, authz.target(&on, &on_decl)) {
                    continue;
                }
            }
            grants.push((grant, row.try_get("capped")?));
        }
        tx.commit().await?;
        Ok(grants)
    }

    /// Grants `role` on an object to a user or group (spec 4.10). Needs `share`, and only roles
    /// whose verbs the actor already holds there; only an Owner grants Owner (spec 4.9). The
    /// org root takes no grants (decision 0008).
    ///
    /// # Errors
    /// If the actor may not, the object is not live, the principal or role does not exist, the
    /// expiry has passed, or the same grant exists.
    #[tracing::instrument(skip(self, reason), fields(org = %ctx.org()))]
    pub async fn grant(
        &self,
        ctx: &PermissionContext,
        id: ObjectId,
        principal: PrincipalId,
        role: &RoleName,
        expires_at: Option<OffsetDateTime>,
        reason: Option<&str>,
    ) -> Result<Grant> {
        let mut write = self.write(ctx).await?;
        let grant = write.grant(id, principal, role, expires_at, reason).await?;
        write.commit().await?;
        Ok(grant)
    }

    /// Removes a grant. Needs `share` on its object; only an Owner removes an Owner's grant
    /// (spec 4.9).
    ///
    /// # Errors
    /// If there is no such grant the actor can see, or the actor may not remove it.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn revoke(&self, ctx: &PermissionContext, grant: GrantId) -> Result<()> {
        let mut write = self.write(ctx).await?;
        write.revoke(grant).await?;
        write.commit().await
    }

    /// Switches whether a container inherits grants from its parent (spec 4.10). Needs
    /// `manage`. When stopping inheritance with `copy_inherited`, the grants it inherited become
    /// its own, so nobody loses access by surprise; the manager then removes what should go.
    /// Turning inheritance back on keeps its own grants and adds the inherited ones again.
    /// Conflicts if inheritance has been switched since `base` (decision 0010).
    ///
    /// # Errors
    /// If the actor may not, the object is the root, not live or not a container, or the change
    /// conflicts.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn set_inherits(
        &self,
        ctx: &PermissionContext,
        id: ObjectId,
        base: u64,
        inherits: bool,
        copy_inherited: bool,
    ) -> Result<Object> {
        self.set_inheritance(ctx, id, base, inherits, false, copy_inherited)
            .await
    }

    /// Switches whether a container inherits grants from its parent, and whether what it
    /// inherits is capped at Commenter, as in an announcement channel (spec 4.10, decision
    /// 0052). Otherwise as [`Store::set_inherits`]: needs `manage`, and only an inheriting
    /// container can be capped. A container that stops inheriting with `copy_inherited`
    /// copies what it was capped to, never more.
    ///
    /// # Errors
    /// As [`Store::set_inherits`], and if it would be capped without inheriting.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn set_inheritance(
        &self,
        ctx: &PermissionContext,
        id: ObjectId,
        base: u64,
        inherits: bool,
        capped: bool,
        copy_inherited: bool,
    ) -> Result<Object> {
        let mut write = self.write(ctx).await?;
        let object = write
            .set_inherits(id, base, inherits, capped, copy_inherited)
            .await?;
        write.commit().await?;
        Ok(object)
    }

    /// Transfers ownership to another active user. Only an Owner can (spec 4.9). Conflicts if
    /// ownership has changed since `base` (decision 0010).
    ///
    /// # Errors
    /// If the actor may not, the object is the root, the change conflicts, or `new_owner` is not
    /// an active user.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn transfer_owner(
        &self,
        ctx: &PermissionContext,
        id: ObjectId,
        base: u64,
        new_owner: PrincipalId,
    ) -> Result<Object> {
        let mut write = self.write(ctx).await?;
        let object = write.transfer_owner(id, base, new_owner).await?;
        write.commit().await?;
        Ok(object)
    }

    /// Defines or changes one of the org's own roles, `coldline.custom.<name>`, from any verbs
    /// its types declare (spec 4.9). Needs an Owner or Admin.
    ///
    /// # Errors
    /// If the actor may not, or the name, a verb or a type is refused.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn define_role(
        &self,
        ctx: &PermissionContext,
        name: &str,
        verbs: &BTreeSet<String>,
        types: Option<&BTreeSet<TypeName>>,
    ) -> Result<RoleName> {
        let full = format!("{}.{name}", scribant_authz::roles::CUSTOM_NAMESPACE);
        let role: RoleName = full
            .parse()
            .map_err(|e| StoreError::InvalidName(format!("{e}")))?;
        let (mut tx, now) = self.begin_write(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        let mut authz = Authz::load(&mut tx, ctx, &registry, now).await?;
        authz.require_org(OrgAction::ManageRoles)?;
        authz.catalog.set_org_role(&role, verbs, types, &registry)?;
        let verbs: Vec<&str> = verbs.iter().map(String::as_str).collect();
        let types: Option<Vec<&str>> = types.map(|t| t.iter().map(TypeName::as_str).collect());
        sqlx::query(
            "INSERT INTO roles (org_id, name, source, verbs, types, created_at, created_by) \
             VALUES ($1, $2, 'org', $3, $4, $5, $6) \
             ON CONFLICT (org_id, name) DO UPDATE SET verbs = EXCLUDED.verbs, types = EXCLUDED.types",
        )
        .bind(ctx.org().as_uuid())
        .bind(role.as_str())
        .bind(&verbs)
        .bind(&types)
        .bind(now)
        .bind(ctx.actor().as_uuid())
        .execute(&mut *tx)
        .await?;
        journal::record(
            &mut tx,
            ctx.org(),
            Some(ctx.actor()),
            Change {
                kind: "role_defined",
                object: None,
                principal: None,
                reach: Reach::Org,
                properties: None,
                details: json!({ "role": role.as_str(), "verbs": verbs, "types": types }),
            },
        )
        .await?;
        tx.commit().await?;
        Ok(role)
    }

    /// Removes one of the org's own roles, if nothing grants it. Built-in and plugin roles
    /// cannot be removed this way.
    ///
    /// # Errors
    /// If the actor may not, the role is not the org's own, or it is still granted.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn delete_role(&self, ctx: &PermissionContext, role: &RoleName) -> Result<()> {
        let (mut tx, now) = self.begin_write(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, now).await?;
        authz.require_org(OrgAction::ManageRoles)?;
        match authz.catalog.get(role).map(|r| r.source.clone()) {
            None => return Err(StoreError::UnknownRole(role.clone())),
            Some(scribant_authz::RoleSource::Org) => {}
            Some(_) => return Err(scribant_authz::RoleError::Builtin(role.clone()).into()),
        }
        let used = sqlx::query("SELECT 1 AS x FROM grants WHERE role = $1 LIMIT 1")
            .bind(role.as_str())
            .fetch_optional(&mut *tx)
            .await?
            .is_some();
        if used {
            return Err(StoreError::RoleInUse(role.clone()));
        }
        sqlx::query("DELETE FROM roles WHERE name = $1 AND source = 'org'")
            .bind(role.as_str())
            .execute(&mut *tx)
            .await?;
        journal::record(
            &mut tx,
            ctx.org(),
            Some(ctx.actor()),
            Change {
                kind: "role_deleted",
                object: None,
                principal: None,
                reach: Reach::None,
                properties: None,
                details: json!({ "role": role.as_str() }),
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
}

impl Write {
    /// Adds a grant. See [`Store::grant`].
    pub(crate) async fn grant(
        &mut self,
        id: ObjectId,
        principal: PrincipalId,
        role: &RoleName,
        expires_at: Option<OffsetDateTime>,
        reason: Option<&str>,
    ) -> Result<Grant> {
        if reason.is_some_and(|r| r.chars().count() > MAX_REASON_CHARS) {
            return Err(StoreError::InvalidName(format!(
                "a reason has at most {MAX_REASON_CHARS} characters"
            )));
        }
        let object = fetch(&mut self.tx, id).await?;
        let decl = decl_of(&self.registry, &object.type_ref)?;
        let access = self.authz.access_on(&mut self.tx, &object, &decl).await?;
        // Someone who sees an object an app owns is told so; anyone else is refused below as
        // for any object (decision 0052).
        if access.allows_core(CoreVerb::View) {
            self.authz.require_writer(&decl)?;
            crate::mail::refuse_if_mailbox(&object)?;
            crate::library::refuse_if_my_files(&object)?;
        }
        let target = self.authz.target(&object, &decl);
        // Someone who runs the org makes another a space's Manager with nothing on the space
        // themselves, and never themselves (spec 4.11, 10.1).
        let mut appointed = false;
        if let Err(refusal) = check_grant(&self.authz.catalog, &access, target, role) {
            match check_appoint(&self.authz.subject, target, principal, role) {
                Ok(()) => {
                    self.authz.require_writer(&decl)?;
                    appointed = true;
                }
                Err(GrantRefusal::Yourself) => return Err(GrantRefusal::Yourself.into()),
                Err(_) if !access.allows_core(CoreVerb::View) => {
                    return Err(StoreError::NotFound(id));
                }
                Err(_) if access.archived() => return Err(StoreError::Archived(id)),
                Err(_) => return Err(refusal.into()),
            }
        }
        require_live(&object)?;
        match kind_of(&mut self.tx, principal).await?.as_deref() {
            None => return Err(StoreError::UnknownPrincipal(principal)),
            // An external contact only receives mail it is addressed in (spec 4.8).
            Some("contact") => return Err(StoreError::ExternalContact(principal)),
            Some(_) => {}
        }
        if expires_at.is_some_and(|e| e <= self.now) {
            return Err(StoreError::ExpiryPassed);
        }
        let grant = Grant {
            id: GrantId::generate(),
            object: id,
            principal,
            role: role.clone(),
            granted_by: self.ctx.actor(),
            granted_at: self.now,
            expires_at,
            reason: reason.map(str::to_owned),
            field: None,
            via: None,
        };
        insert_grant(&mut self.tx, &self.ctx, &grant).await?;
        access::refresh(&mut self.tx, id).await?;
        self.record(Change {
            kind: "grant",
            object: Some(&object),
            principal: Some(principal),
            reach: Reach::Subtree,
            properties: None,
            details: json!({
                "grant": grant.id,
                "role": grant.role.as_str(),
                "expires_at": grant.expires_at.map(OffsetDateTime::unix_timestamp),
                "reason": grant.reason,
                // Given by someone who runs the org and holds nothing on the space.
                "appointed": appointed,
            }),
        })
        .await?;
        // Something shared with them (spec 8.6, decision 0033).
        self.notify(&object, &[principal], &crate::notifications::Trigger::Share)
            .await?;
        Ok(grant)
    }

    /// Removes a grant, and returns its object. See [`Store::revoke`].
    pub(crate) async fn revoke(&mut self, grant: GrantId) -> Result<Object> {
        let row = sqlx::query(concat!(
            "SELECT ",
            grant_columns!(),
            " FROM grants WHERE id = $1"
        ))
        .bind(grant.as_uuid())
        .fetch_optional(&mut *self.tx)
        .await?
        .ok_or(StoreError::NoSuchGrant(grant))?;
        let existing = grant_row(&row)?;
        let object = fetch(&mut self.tx, existing.object).await?;
        let decl = decl_of(&self.registry, &object.type_ref)?;
        let access = self.authz.access_on(&mut self.tx, &object, &decl).await?;
        // Someone who sees an object an app owns is told so; anyone else is refused below as
        // for any object (decision 0052).
        if access.allows_core(CoreVerb::View) {
            self.authz.require_writer(&decl)?;
        }
        if existing.field.is_some() || existing.via.is_some() {
            // An implicit grant goes when its field changes or its attachment is removed, and
            // only then (spec 4.5, 4.12). A hidden one is not found by anyone who may not see
            // it.
            let hidden: bool = row.try_get("hidden")?;
            let shown = !hidden
                || scribant_authz::sees_hidden(
                    &self.authz.subject,
                    self.authz.target(&object, &decl),
                )
                || self.authz.subject.principals.contains(&existing.principal);
            return Err(if !(access.allows_core(CoreVerb::View) && shown) {
                StoreError::NoSuchGrant(grant)
            } else if let Some(field) = existing.field {
                StoreError::FieldGrant(field)
            } else {
                StoreError::LinkGrant(existing.via.unwrap_or(existing.object))
            });
        }
        // Someone giving up a grant they hold themselves, not through a group (decision 0062).
        let own = existing.principal == self.authz.subject.user;
        // Someone who runs the org removes a space's Manager with nothing on the space
        // themselves (spec 4.11, 10.1).
        let mut dismissed = false;
        if let Err(refusal) = check_revoke(&access, &existing.role, own) {
            let target = self.authz.target(&object, &decl);
            if may_dismiss(&self.authz.subject, target, &existing.role) {
                self.authz.require_writer(&decl)?;
                dismissed = true;
            } else if !access.allows_core(CoreVerb::View) {
                return Err(StoreError::NoSuchGrant(grant));
            } else if access.archived() {
                return Err(StoreError::Archived(existing.object));
            } else {
                return Err(refusal.into());
            }
        }
        sqlx::query("DELETE FROM grants WHERE id = $1")
            .bind(grant.as_uuid())
            .execute(&mut *self.tx)
            .await?;
        access::refresh(&mut self.tx, existing.object).await?;
        self.record(Change {
            kind: "revoke",
            object: Some(&object),
            principal: Some(existing.principal),
            reach: Reach::Subtree,
            properties: None,
            details: json!({
                "grant": existing.id,
                "role": existing.role.as_str(),
                "appointed": dismissed,
            }),
        })
        .await?;
        Ok(object)
    }

    /// Switches inheritance. See [`Store::set_inherits`].
    pub(crate) async fn set_inherits(
        &mut self,
        id: ObjectId,
        base: u64,
        inherits: bool,
        capped: bool,
        copy_inherited: bool,
    ) -> Result<Object> {
        let mut object = fetch(&mut self.tx, id).await?;
        let decl = decl_of(&self.registry, &object.type_ref)?;
        self.authz.require_writer(&decl)?;
        let access = self
            .authz
            .require(&mut self.tx, &object, &decl, CoreVerb::Manage)
            .await?;
        crate::home::refuse_if_home(&mut self.tx, id).await?;
        crate::mail::refuse_if_mailbox(&object)?;
        crate::library::refuse_if_my_files(&object)?;
        let parent = object.parent.ok_or(StoreError::Root)?;
        require_live(&object)?;
        self.check_base(
            &object,
            base,
            &["inherits".to_owned(), "inherits_capped".to_owned()],
            access.allows_core(CoreVerb::View),
        )
        .await?;
        if !decl.is_container() {
            return Err(StoreError::InheritsOnNonContainer);
        }
        if capped && !inherits {
            return Err(StoreError::CappedWithoutInheriting);
        }
        if object.inherits == inherits && object.inherits_capped == capped {
            return Ok(object);
        }
        let copied = object.inherits && !inherits && copy_inherited;
        if copied {
            self.copy_inherited(id, &decl, parent, object.inherits_capped)
                .await?;
        }
        let old = (object.inherits, object.inherits_capped);
        object.inherits = inherits;
        object.inherits_capped = capped;
        object.version += 1;
        object.modified_at = self.now;
        object.modified_by = self.ctx.actor();
        // A container that stops or caps what it inherits is a boundary at once (the table
        // checks this); `refresh` then settles everything else.
        sqlx::query(
            "UPDATE objects SET inherits = $2, inherits_capped = $6, version = $3, modified_at = $4, modified_by = $5, \
             is_boundary = is_boundary OR NOT $2 OR $6, acl_root = CASE WHEN $2 AND NOT $6 THEN acl_root ELSE id END \
             WHERE id = $1",
        )
        .bind(id.as_uuid())
        .bind(inherits)
        .bind(version_param(object.version)?)
        .bind(self.now)
        .bind(self.ctx.actor().as_uuid())
        .bind(capped)
        .execute(&mut *self.tx)
        .await?;
        access::refresh(&mut self.tx, id).await?;
        record_history(
            &mut self.tx,
            &decl,
            &object,
            "inherits",
            json!({
                "inherits": { "old": old.0, "new": inherits },
                "inherits_capped": { "old": old.1, "new": capped },
            }),
        )
        .await?;
        self.object_change(
            "inherits",
            &object,
            Reach::Subtree,
            vec!["inherits".to_owned(), "inherits_capped".to_owned()],
            json!({ "inherits": inherits, "inherits_capped": capped, "copied": copied }),
        )
        .await?;
        Ok(object)
    }

    /// Copies what `id` inherits from `parent` into grants of its own, as it stops inheriting
    /// (spec 4.10). The entries at the parent's boundary are exactly what it inherits, except
    /// that an entry capped above, or everything if `id` itself was capped, gives only what its
    /// role shares with Commenter, so it is copied as Commenter or Viewer (decision 0052).
    async fn copy_inherited(
        &mut self,
        id: ObjectId,
        decl: &TypeDecl,
        parent: ObjectId,
        was_capped: bool,
    ) -> Result<()> {
        let rows = sqlx::query(
            "SELECT e.principal_id, e.role, e.capped, \
             CASE WHEN bool_or(e.expires_at IS NULL) THEN NULL ELSE max(e.expires_at) END AS expires_at \
             FROM access_entries e JOIN objects p ON p.acl_root = e.boundary_id \
             WHERE p.id = $1 AND (e.expires_at IS NULL OR e.expires_at > $2) \
             GROUP BY e.principal_id, e.role, e.capped",
        )
        .bind(parent.as_uuid())
        .bind(self.now)
        .fetch_all(&mut *self.tx)
        .await?;
        let (mut principals, mut roles, mut expiries) = (Vec::new(), Vec::new(), Vec::new());
        for row in rows {
            let role: String = row.try_get("role")?;
            let role: RoleName = role
                .parse()
                .map_err(|e| StoreError::Corrupt(format!("entry role: {e}")))?;
            let role = if was_capped || row.try_get::<bool, _>("capped")? {
                let verbs = self.authz.catalog.verbs_on(&role, decl);
                if verbs.contains(&Action::Core(CoreVerb::Comment)) {
                    RoleName::from_static(roles::COMMENTER)
                } else if verbs.contains(&Action::Core(CoreVerb::View)) {
                    RoleName::from_static(roles::VIEWER)
                } else {
                    continue;
                }
            } else {
                role
            };
            principals.push(row.try_get::<Uuid, _>("principal_id")?);
            roles.push(role.as_str().to_owned());
            expiries.push(row.try_get::<Option<OffsetDateTime>, _>("expires_at")?);
        }
        sqlx::query(
            "INSERT INTO grants (id, org_id, object_id, principal_id, role, granted_by, granted_at, expires_at, reason) \
             SELECT gen_random_uuid(), $2, $1, c.principal_id, c.role, $3, $4, \
             CASE WHEN bool_or(c.expires_at IS NULL) THEN NULL ELSE max(c.expires_at) END, \
             'copied when inheritance was stopped' \
             FROM unnest($5::uuid[], $6::text[], $7::timestamptz[]) AS c (principal_id, role, expires_at) \
             GROUP BY c.principal_id, c.role \
             ON CONFLICT (org_id, object_id, principal_id, role) WHERE field IS NULL AND via IS NULL DO NOTHING",
        )
        .bind(id.as_uuid())
        .bind(self.ctx.org().as_uuid())
        .bind(self.ctx.actor().as_uuid())
        .bind(self.now)
        .bind(principals)
        .bind(roles)
        .bind(expiries)
        .execute(&mut *self.tx)
        .await?;
        Ok(())
    }

    /// Transfers ownership. See [`Store::transfer_owner`].
    pub(crate) async fn transfer_owner(
        &mut self,
        id: ObjectId,
        base: u64,
        new_owner: PrincipalId,
    ) -> Result<Object> {
        let mut object = fetch(&mut self.tx, id).await?;
        let decl = decl_of(&self.registry, &object.type_ref)?;
        let access = self.authz.access_on(&mut self.tx, &object, &decl).await?;
        // Someone who sees an object an app owns is told so; anyone else is refused below as
        // for any object (decision 0052).
        if access.allows_core(CoreVerb::View) {
            self.authz.require_writer(&decl)?;
            crate::library::refuse_if_my_files(&object)?;
        }
        if !may_transfer_owner(&access) {
            return Err(denied(&access, id, "transfer ownership"));
        }
        if object.is_root() {
            return Err(StoreError::Root);
        }
        self.check_base(
            &object,
            base,
            &["owner".to_owned()],
            access.allows_core(CoreVerb::View),
        )
        .await?;
        require_active_user(&mut self.tx, new_owner).await?;
        if object.owner == new_owner {
            return Ok(object);
        }
        let old = object.owner;
        object.owner = new_owner;
        object.version += 1;
        object.modified_at = self.now;
        object.modified_by = self.ctx.actor();
        sqlx::query("UPDATE objects SET owner = $2, version = $3, modified_at = $4, modified_by = $5 WHERE id = $1")
            .bind(id.as_uuid())
            .bind(new_owner.as_uuid())
            .bind(version_param(object.version)?)
            .bind(self.now)
            .bind(self.ctx.actor().as_uuid())
            .execute(&mut *self.tx)
            .await?;
        // An owner sees the attachments they hold (decision 0031).
        crate::attachments::refresh_from(&mut self.tx, id).await?;
        record_history(
            &mut self.tx,
            &decl,
            &object,
            "owner",
            json!({ "owner": { "old": old, "new": new_owner } }),
        )
        .await?;
        self.record(Change {
            kind: "owner",
            object: Some(&object),
            principal: Some(new_owner),
            reach: Reach::Subtree,
            properties: Some(vec!["owner".to_owned()]),
            details: json!({ "from": old, "to": new_owner }),
        })
        .await?;
        Ok(object)
    }
}
