//! People: users, groups, org roles and the space-creation policy (spec 4.8, 4.11, 10.2,
//! 10.3).
//!
//! Inviting and enrolling people arrives at step 6. Until then an Owner or Admin adds a user
//! directly, which is what an accepted invitation will do.

use scribant_authz::{OrgAction, OrgRole, SpaceCreation};
use scribant_model::{OrgId, PrincipalId};
use serde_json::json;
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;

use crate::Store;
use crate::access::Authz;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::journal::{self, Change, Reach};

/// Groups nest at most this deep: a user in a group in a group, and so on (spec 4.8).
pub const MAX_GROUP_NESTING: usize = 8;

/// The longest name for a person or a group.
pub const MAX_NAME_CHARS: usize = 200;

pub(crate) fn check_name(name: &str) -> Result<&str> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_NAME_CHARS {
        return Err(StoreError::InvalidName(format!(
            "a name needs 1 to {MAX_NAME_CHARS} characters"
        )));
    }
    Ok(trimmed)
}

/// Checks a new group's name: a name, and not one shaped like a mailbox's audience, which
/// starts or ends with `@` (decision 0065).
fn check_group_name(name: &str) -> Result<&str> {
    let name = check_name(name)?;
    if name.starts_with('@') || name.ends_with('@') {
        return Err(StoreError::InvalidName(
            "a group's name cannot start or end with `@`; those are mailboxes'".into(),
        ));
    }
    Ok(name)
}

pub(crate) async fn insert_user(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    id: PrincipalId,
    name: &str,
    now: OffsetDateTime,
    by: Option<PrincipalId>,
) -> Result<()> {
    sqlx::query("INSERT INTO principals (id, org_id, kind, name, created_at, created_by) VALUES ($1, $2, 'user', $3, $4, $5)")
        .bind(id.as_uuid())
        .bind(org.as_uuid())
        .bind(name)
        .bind(now)
        .bind(by.map(|p| p.as_uuid()))
        .execute(&mut **tx)
        .await?;
    sqlx::query("INSERT INTO users (org_id, id) VALUES ($1, $2)")
        .bind(org.as_uuid())
        .bind(id.as_uuid())
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(crate) async fn insert_org_role(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    user: PrincipalId,
    role: OrgRole,
    now: OffsetDateTime,
    by: Option<PrincipalId>,
) -> Result<()> {
    sqlx::query("INSERT INTO org_role_assignments (org_id, user_id, role, assigned_at, assigned_by) VALUES ($1, $2, $3, $4, $5) ON CONFLICT DO NOTHING")
        .bind(org.as_uuid())
        .bind(user.as_uuid())
        .bind(role.as_str())
        .bind(now)
        .bind(by.map(|p| p.as_uuid()))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// The kind of a principal in this org, if it exists.
pub(crate) async fn kind_of(
    tx: &mut Transaction<'_, Postgres>,
    id: PrincipalId,
) -> Result<Option<String>> {
    Ok(sqlx::query("SELECT kind FROM principals WHERE id = $1")
        .bind(id.as_uuid())
        .fetch_optional(&mut **tx)
        .await?
        .map(|r| r.try_get("kind"))
        .transpose()?)
}

/// Requires `id` to be an active user of this org.
pub(crate) async fn require_active_user(
    tx: &mut Transaction<'_, Postgres>,
    id: PrincipalId,
) -> Result<()> {
    let active: Option<bool> = sqlx::query("SELECT active FROM users WHERE id = $1")
        .bind(id.as_uuid())
        .fetch_optional(&mut **tx)
        .await?
        .map(|r| r.try_get("active"))
        .transpose()?;
    match active {
        Some(true) => Ok(()),
        Some(false) => Err(StoreError::Forbidden {
            action: "act for a disabled user".into(),
            object: None,
        }),
        None => match kind_of(tx, id).await? {
            Some(_) => Err(StoreError::NotAUser(id)),
            None => Err(StoreError::UnknownPrincipal(id)),
        },
    }
}

async fn active_owners(tx: &mut Transaction<'_, Postgres>) -> Result<i64> {
    Ok(sqlx::query(
        "SELECT count(*) AS n FROM org_role_assignments r JOIN users u ON u.id = r.user_id \
         WHERE r.role = 'owner' AND u.active",
    )
    .fetch_one(&mut **tx)
    .await?
    .try_get("n")?)
}

async fn holds_org_role(
    tx: &mut Transaction<'_, Postgres>,
    user: PrincipalId,
    role: OrgRole,
) -> Result<bool> {
    Ok(
        sqlx::query("SELECT 1 AS x FROM org_role_assignments WHERE user_id = $1 AND role = $2")
            .bind(user.as_uuid())
            .bind(role.as_str())
            .fetch_optional(&mut **tx)
            .await?
            .is_some(),
    )
}

/// Rebuilds the org's flattened group memberships (spec 6.3).
pub(crate) async fn rebuild_closure(tx: &mut Transaction<'_, Postgres>, org: OrgId) -> Result<()> {
    sqlx::query("DELETE FROM principal_closure WHERE org_id = $1")
        .bind(org.as_uuid())
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "INSERT INTO principal_closure (org_id, principal_id, group_id) \
         WITH RECURSIVE c (principal_id, group_id) AS ( \
             SELECT member_id, group_id FROM group_members WHERE org_id = $1 \
             UNION \
             SELECT c.principal_id, m.group_id FROM c JOIN group_members m ON m.member_id = c.group_id \
         ) SELECT $1, principal_id, group_id FROM c",
    )
    .bind(org.as_uuid())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// The longest chain of groups inside groups.
pub(crate) async fn deepest_nesting(tx: &mut Transaction<'_, Postgres>) -> Result<usize> {
    let depth: i32 = sqlx::query(
        "WITH RECURSIVE chain (group_id, depth) AS ( \
             SELECT id, 1 FROM principals WHERE kind = 'group' \
             UNION ALL \
             SELECT m.group_id, c.depth + 1 FROM chain c JOIN group_members m ON m.member_id = c.group_id \
         ) SELECT COALESCE(max(depth), 0) AS depth FROM chain",
    )
    .fetch_one(&mut **tx)
    .await?
    .try_get("depth")?;
    Ok(usize::try_from(depth).unwrap_or(usize::MAX))
}

impl Store {
    pub(crate) async fn org_write(
        &self,
        ctx: &PermissionContext,
        action: OrgAction,
    ) -> Result<(Transaction<'_, Postgres>, OffsetDateTime)> {
        let (mut tx, now) = self.begin_write(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        Authz::load(&mut tx, ctx, &registry, now)
            .await?
            .require_org(action)?;
        Ok((tx, now))
    }

    /// Adds a user to the org. Needs an Owner or Admin (spec 4.11).
    ///
    /// # Errors
    /// If the actor may not, or the name is not valid.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn create_user(&self, ctx: &PermissionContext, name: &str) -> Result<PrincipalId> {
        let name = check_name(name)?;
        let (mut tx, now) = self.org_write(ctx, OrgAction::ManagePeople).await?;
        let id = PrincipalId::generate();
        insert_user(&mut tx, ctx.org(), id, name, now, Some(ctx.actor())).await?;
        journal::record(
            &mut tx,
            ctx.org(),
            Some(ctx.actor()),
            Change {
                kind: "user_created",
                object: None,
                principal: Some(id),
                reach: Reach::None,
                properties: None,
                details: json!({}),
            },
        )
        .await?;
        // Every user is in All Members (decision 0061).
        crate::everyone::join(&mut tx, ctx.org(), id, now).await?;
        tx.commit().await?;
        Ok(id)
    }

    /// Disables or re-enables a user (spec 10.3). A disabled user can do nothing; their content
    /// stays. Needs an Owner or Admin, and an Owner to disable an Owner. The last active Owner
    /// cannot be disabled.
    ///
    /// # Errors
    /// If the actor may not, `user` is not a user, or it is the last active Owner.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn set_user_active(
        &self,
        ctx: &PermissionContext,
        user: PrincipalId,
        active: bool,
    ) -> Result<()> {
        let (mut tx, now) = self.begin_write(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, now).await?;
        authz.require_org(OrgAction::ManagePeople)?;
        if kind_of(&mut tx, user).await?.as_deref() != Some("user") {
            return Err(StoreError::NotAUser(user));
        }
        if holds_org_role(&mut tx, user, OrgRole::Owner).await? {
            authz.require_org(OrgAction::AssignOrgRoles)?;
        }
        sqlx::query("UPDATE users SET active = $2 WHERE id = $1")
            .bind(user.as_uuid())
            .bind(active)
            .execute(&mut *tx)
            .await?;
        if active_owners(&mut tx).await? == 0 {
            return Err(StoreError::LastOwner);
        }
        if !active {
            // Leaving: every device is revoked, and devices enrol again on return (spec 10.3).
            crate::devices::revoke_all(&mut tx, ctx.org(), Some(ctx.actor()), user, now).await?;
        }
        // Disabling a user takes away all they could see (spec 10.3).
        let kind = if active {
            "user_enabled"
        } else {
            "user_disabled"
        };
        journal::record(
            &mut tx,
            ctx.org(),
            Some(ctx.actor()),
            Change {
                kind,
                object: None,
                principal: Some(user),
                reach: Reach::Org,
                properties: None,
                details: json!({}),
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Gives `user` an org role. Only Owners appoint Owners, Admins and Auditors (spec 4.11).
    ///
    /// # Errors
    /// If the actor may not, or `user` is not a user.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn assign_org_role(
        &self,
        ctx: &PermissionContext,
        user: PrincipalId,
        role: OrgRole,
    ) -> Result<()> {
        let (mut tx, now) = self.org_write(ctx, OrgAction::AssignOrgRoles).await?;
        if kind_of(&mut tx, user).await?.as_deref() != Some("user") {
            return Err(StoreError::NotAUser(user));
        }
        insert_org_role(&mut tx, ctx.org(), user, role, now, Some(ctx.actor())).await?;
        // Org roles give no content access yet (decision 0008), so nobody's view changes.
        journal::record(
            &mut tx,
            ctx.org(),
            Some(ctx.actor()),
            Change {
                kind: "org_role_assigned",
                object: None,
                principal: Some(user),
                reach: Reach::None,
                properties: None,
                details: json!({ "role": role.as_str() }),
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Takes an org role away. The org keeps at least one active Owner.
    ///
    /// # Errors
    /// If the actor may not, or this would leave no active Owner.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn remove_org_role(
        &self,
        ctx: &PermissionContext,
        user: PrincipalId,
        role: OrgRole,
    ) -> Result<()> {
        let (mut tx, _) = self.org_write(ctx, OrgAction::AssignOrgRoles).await?;
        let removed =
            sqlx::query("DELETE FROM org_role_assignments WHERE user_id = $1 AND role = $2")
                .bind(user.as_uuid())
                .bind(role.as_str())
                .execute(&mut *tx)
                .await?;
        if active_owners(&mut tx).await? == 0 {
            return Err(StoreError::LastOwner);
        }
        if removed.rows_affected() > 0 {
            journal::record(
                &mut tx,
                ctx.org(),
                Some(ctx.actor()),
                Change {
                    kind: "org_role_removed",
                    object: None,
                    principal: Some(user),
                    reach: Reach::None,
                    properties: None,
                    details: json!({ "role": role.as_str() }),
                },
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Creates a group. Needs an Owner or Admin.
    ///
    /// # Errors
    /// If the actor may not, or the name is not valid or already used by a group.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn create_group(&self, ctx: &PermissionContext, name: &str) -> Result<PrincipalId> {
        let name = check_group_name(name)?;
        let (mut tx, now) = self.org_write(ctx, OrgAction::ManageGroups).await?;
        let id = PrincipalId::generate();
        let inserted = sqlx::query("INSERT INTO principals (id, org_id, kind, name, created_at, created_by) VALUES ($1, $2, 'group', $3, $4, $5)")
            .bind(id.as_uuid())
            .bind(ctx.org().as_uuid())
            .bind(name)
            .bind(now)
            .bind(ctx.actor().as_uuid())
            .execute(&mut *tx)
            .await;
        if let Err(sqlx::Error::Database(e)) = &inserted
            && e.is_unique_violation()
        {
            return Err(StoreError::InvalidName(format!(
                "a group named `{name}` already exists"
            )));
        }
        inserted?;
        journal::record(
            &mut tx,
            ctx.org(),
            Some(ctx.actor()),
            Change {
                kind: "group_created",
                object: None,
                principal: Some(id),
                reach: Reach::None,
                properties: None,
                details: json!({}),
            },
        )
        .await?;
        tx.commit().await?;
        Ok(id)
    }

    /// Adds a user or a group to a group. Groups nest at most [`MAX_GROUP_NESTING`] levels, and
    /// never inside themselves (spec 4.8). Takes effect at the next permission check.
    ///
    /// # Errors
    /// If the actor may not, `group` is not a group, `member` does not exist or is already a
    /// member, or the nesting would be circular or too deep.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn add_to_group(
        &self,
        ctx: &PermissionContext,
        group: PrincipalId,
        member: PrincipalId,
    ) -> Result<()> {
        let (mut tx, now) = self.org_write(ctx, OrgAction::ManageGroups).await?;
        if kind_of(&mut tx, group).await?.as_deref() != Some("group") {
            return Err(StoreError::NotAGroup(group));
        }
        if crate::everyone::is_all_members(&mut tx, group).await? {
            return Err(StoreError::AllMembers);
        }
        if crate::mail::mailbox_of(&mut tx, group).await?.is_some() {
            return Err(StoreError::MailboxMembers);
        }
        let Some(member_kind) = kind_of(&mut tx, member).await? else {
            return Err(StoreError::UnknownPrincipal(member));
        };
        // An external contact joins no group (spec 4.8).
        if member_kind == "contact" {
            return Err(StoreError::ExternalContact(member));
        }
        if member_kind == "group" {
            let circular = member == group
                || sqlx::query(
                    "SELECT 1 AS x FROM principal_closure WHERE principal_id = $1 AND group_id = $2",
                )
                .bind(group.as_uuid())
                .bind(member.as_uuid())
                .fetch_optional(&mut *tx)
                .await?
                .is_some();
            if circular {
                return Err(StoreError::GroupCycle);
            }
        }
        let inserted = sqlx::query("INSERT INTO group_members (org_id, group_id, member_id, added_at, added_by) VALUES ($1, $2, $3, $4, $5)")
            .bind(ctx.org().as_uuid())
            .bind(group.as_uuid())
            .bind(member.as_uuid())
            .bind(now)
            .bind(ctx.actor().as_uuid())
            .execute(&mut *tx)
            .await;
        if let Err(sqlx::Error::Database(e)) = &inserted
            && e.is_unique_violation()
        {
            return Err(StoreError::AlreadyMember);
        }
        inserted?;
        if deepest_nesting(&mut tx).await? > MAX_GROUP_NESTING {
            return Err(StoreError::GroupTooDeep(MAX_GROUP_NESTING));
        }
        rebuild_closure(&mut tx, ctx.org()).await?;
        journal::record(
            &mut tx,
            ctx.org(),
            Some(ctx.actor()),
            Change {
                kind: "member_added",
                object: None,
                principal: Some(member),
                reach: Reach::Org,
                properties: None,
                details: json!({ "group": group }),
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Removes a member from a group. Takes effect at the next permission check.
    ///
    /// # Errors
    /// If the actor may not, or `member` is not a direct member of `group`.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn remove_from_group(
        &self,
        ctx: &PermissionContext,
        group: PrincipalId,
        member: PrincipalId,
    ) -> Result<()> {
        let (mut tx, _) = self.org_write(ctx, OrgAction::ManageGroups).await?;
        if crate::everyone::is_all_members(&mut tx, group).await? {
            return Err(StoreError::AllMembers);
        }
        if crate::mail::mailbox_of(&mut tx, group).await?.is_some() {
            return Err(StoreError::MailboxMembers);
        }
        let removed =
            sqlx::query("DELETE FROM group_members WHERE group_id = $1 AND member_id = $2")
                .bind(group.as_uuid())
                .bind(member.as_uuid())
                .execute(&mut *tx)
                .await?;
        if removed.rows_affected() == 0 {
            return Err(StoreError::NotAMember);
        }
        rebuild_closure(&mut tx, ctx.org()).await?;
        journal::record(
            &mut tx,
            ctx.org(),
            Some(ctx.actor()),
            Change {
                kind: "member_removed",
                object: None,
                principal: Some(member),
                reach: Reach::Org,
                properties: None,
                details: json!({ "group": group }),
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// The org's longest-standing active Owner, if it has one: for the server to act as when it
    /// sets the org up at start, as the org's home is made (decision 0061). A client never
    /// reaches this; it learns who holds org roles from [`Store::org_roles`].
    ///
    /// # Errors
    /// If the database fails.
    #[tracing::instrument(skip(self))]
    pub async fn an_active_owner(&self, org: OrgId) -> Result<Option<PrincipalId>> {
        let mut tx = self.begin(org).await?;
        let owner: Option<uuid::Uuid> = sqlx::query_scalar(
            "SELECT a.user_id FROM org_role_assignments a JOIN users u ON u.id = a.user_id \
             WHERE a.role = 'owner' AND u.active ORDER BY a.assigned_at, a.user_id LIMIT 1",
        )
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(owner.map(PrincipalId::from_uuid))
    }

    /// Sets who may create spaces (spec 10.2). Needs an Owner or Admin.
    ///
    /// # Errors
    /// If the actor may not.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn set_space_creation(
        &self,
        ctx: &PermissionContext,
        policy: SpaceCreation,
    ) -> Result<()> {
        self.set_policy(ctx, crate::policies::Policy::SpaceCreation(policy))
            .await
    }
    /// Everyone who holds an org role, with the role, by user and then role (spec 4.11, 10.1).
    /// Needs an Owner or Admin.
    ///
    /// # Errors
    /// If the actor may not, or a row cannot be read.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn org_roles(&self, ctx: &PermissionContext) -> Result<Vec<(PrincipalId, OrgRole)>> {
        let mut tx = self.begin(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, self.now()).await?;
        authz.require_org(OrgAction::ManagePeople)?;
        let rows = sqlx::query(
            "SELECT user_id, role FROM org_role_assignments WHERE org_id = $1 ORDER BY user_id, role",
        )
        .bind(ctx.org().as_uuid())
        .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        rows.iter()
            .map(|r| {
                let role: String = r.try_get("role")?;
                let role = OrgRole::parse(&role)
                    .ok_or_else(|| StoreError::Corrupt(format!("org role {role:?}")))?;
                Ok((PrincipalId::from_uuid(r.try_get("user_id")?), role))
            })
            .collect()
    }
}
