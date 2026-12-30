//! The directory a member sees (spec 5.6, decision 0010): the org, its people and groups, the
//! member's own memberships and org roles, and the navigation tree.
//!
//! In Phase 0 the rule is simple: every active member sees every user and group of the org.
//! The navigation tree is every live container the member can view. A disabled user sees an
//! empty directory.

use scribant_authz::OrgRole;
use scribant_model::{ObjectId, OrgId, PrincipalId, TypeName};
use sqlx::Row;
use uuid::Uuid;

use crate::Store;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::feed::Reader;
use crate::rows::{self, object_columns};

/// What a member sees of the org's people and structure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Directory {
    /// The org.
    pub org: OrgId,
    /// The org's name.
    pub org_name: String,
    /// Every user of the org, by name.
    pub people: Vec<Person>,
    /// Every group of the org, by name.
    pub groups: Vec<GroupEntry>,
    /// The groups the member belongs to, directly or through other groups.
    pub my_groups: Vec<PrincipalId>,
    /// The member's org roles.
    pub my_org_roles: Vec<OrgRole>,
    /// The live containers the member can view, parents before children.
    pub navigation: Vec<NavEntry>,
    /// The org's home space and #home channel, once made (decision 0061).
    pub home: Option<crate::Home>,
    /// After how many days without connecting a device deletes what it holds of the org
    /// (spec 5.11, 10.2): none is never. Every device is told, as it acts on it offline.
    pub wipe_days: Option<u32>,
    /// The org's main address (spec 5.2, decision 0199), without a port: a device that uses
    /// another moves to it. Empty for someone who may no longer sign in.
    pub address: String,
}

/// A user, as the directory shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    /// Their id.
    pub id: PrincipalId,
    /// Their name.
    pub name: String,
    /// Whether they are active.
    pub active: bool,
}

/// A group, as the directory shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupEntry {
    /// Its id.
    pub id: PrincipalId,
    /// Its name.
    pub name: String,
    /// Whether it is All Members, which holds every user of the org (decision 0061).
    pub everyone: bool,
    /// The mailbox it is the audience of, if it is one: then it is an address, and group lists
    /// leave it out (decision 0065).
    pub mailbox: Option<crate::MailboxEntry>,
}

/// A container in the navigation tree: its name and type, not its content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavEntry {
    /// Its id.
    pub id: ObjectId,
    /// Its parent; `None` for the org root.
    pub parent: Option<ObjectId>,
    /// Its type.
    pub type_name: TypeName,
    /// Its `name` field, if it has one.
    pub name: Option<String>,
    /// Its `kind` field, if it has one: a channel's `open`, `private` or `announcement`, so
    /// that Chat can list the channels to join without their content (decision 0184).
    pub kind: Option<String>,
    /// Its lifecycle state, if its type has one: `archived` for an archived channel.
    pub lifecycle: Option<String>,
    /// Its version.
    pub version: u64,
}

impl Reader {
    /// The directory as the actor sees it at this moment.
    ///
    /// # Errors
    /// If the database fails or a row cannot be read.
    pub async fn directory(&mut self) -> Result<Directory> {
        let org = self.ctx.org();
        let root = sqlx::query("SELECT body->>'name' AS name FROM objects WHERE parent_id IS NULL")
            .fetch_optional(&mut *self.tx)
            .await?
            .ok_or_else(|| StoreError::Corrupt("the org has no root".into()))?;
        let org_name: Option<String> = root.try_get("name")?;
        let mut directory = Directory {
            org,
            org_name: org_name.unwrap_or_default(),
            people: Vec::new(),
            groups: Vec::new(),
            my_groups: Vec::new(),
            my_org_roles: Vec::new(),
            navigation: Vec::new(),
            home: None,
            wipe_days: None,
            address: String::new(),
        };
        if !self.active() {
            return Ok(directory);
        }
        let (people, groups) = self.people_and_groups().await?;
        directory.people = people;
        directory.groups = groups;
        let mut mine: Vec<PrincipalId> = self
            .authz
            .principal_uuids()
            .into_iter()
            .map(PrincipalId::from_uuid)
            .filter(|p| *p != self.ctx.actor())
            .collect();
        mine.sort();
        directory.my_groups = mine;
        directory.my_org_roles = self.authz.subject.org_roles.iter().copied().collect();
        directory.navigation = self.navigation().await?;
        directory.home = crate::home::made(&mut self.tx).await?;
        let wipe_days: Option<i32> = sqlx::query_scalar("SELECT wipe_days FROM orgs WHERE id = $1")
            .bind(org.as_uuid())
            .fetch_one(&mut *self.tx)
            .await?;
        directory.wipe_days = wipe_days.and_then(|days| u32::try_from(days).ok());
        directory.address =
            sqlx::query_scalar("SELECT host FROM org_hosts WHERE org_id = $1 AND main")
                .bind(org.as_uuid())
                .fetch_one(&mut *self.tx)
                .await?;
        Ok(directory)
    }

    /// The org's people and groups, each group with its mailbox if it is the audience of one,
    /// as the directory lists them. The caller has checked that the actor is active.
    async fn people_and_groups(&mut self) -> Result<(Vec<Person>, Vec<GroupEntry>)> {
        let mut people = Vec::new();
        let mut groups = Vec::new();
        // People and groups: external contacts are not in the directory (spec 4.8).
        let principals = sqlx::query(
            "SELECT p.id, p.kind, p.name, p.everyone, coalesce(u.active, true) AS active \
             FROM principals p LEFT JOIN users u ON u.id = p.id \
             WHERE p.kind IN ('user', 'group') ORDER BY lower(p.name), p.id",
        )
        .fetch_all(&mut *self.tx)
        .await?;
        let mut mailboxes: std::collections::HashMap<PrincipalId, crate::MailboxEntry> =
            crate::mail::entries(&mut self.tx)
                .await?
                .into_iter()
                .collect();
        // The user's own mailbox says who their delegates are; nobody else's does.
        let actor = self.ctx.actor();
        if let Some((audience, own)) = mailboxes.iter_mut().find(|(_, m)| m.user == Some(actor)) {
            own.delegates = sqlx::query_scalar::<_, Uuid>(
                "SELECT member_id FROM group_members WHERE group_id = $1 AND member_id <> $2 \
                 ORDER BY member_id",
            )
            .bind(audience.as_uuid())
            .bind(actor.as_uuid())
            .fetch_all(&mut *self.tx)
            .await?
            .into_iter()
            .map(PrincipalId::from_uuid)
            .collect();
        }
        for row in &principals {
            let id = PrincipalId::from_uuid(row.try_get("id")?);
            let name: String = row.try_get("name")?;
            match row.try_get::<&str, _>("kind")? {
                "group" => groups.push(GroupEntry {
                    id,
                    name,
                    everyone: row.try_get("everyone")?,
                    mailbox: mailboxes.remove(&id),
                }),
                "user" => people.push(Person {
                    id,
                    name,
                    active: row.try_get("active")?,
                }),
                other => {
                    return Err(StoreError::Corrupt(format!(
                        "a principal of kind `{other}` in the directory"
                    )));
                }
            }
        }
        Ok((people, groups))
    }

    /// The live containers the actor can view, parents before children, but for those whose
    /// type leaves the tree, such as messages (decision 0054). The Direct and Mail containers
    /// are in everyone's, as the root is (decisions 0052 and 0065): a device keeps them by the
    /// directory's ids (decision 0184).
    async fn navigation(&mut self) -> Result<Vec<NavEntry>> {
        let containers: Vec<String> = self
            .registry
            .iter()
            .filter(|decl| decl.is_container() && decl.capabilities.navigation)
            .map(|decl| decl.type_ref.name.as_str().to_owned())
            .collect();
        // The SQL only narrows the candidates: the decision is `scribant-authz`'s.
        let rows = sqlx::query(concat!(
            "SELECT ",
            object_columns!(),
            " FROM objects o WHERE state = 'live' AND type_name = ANY($1) ",
            "AND (parent_id IS NULL OR type_name IN ('coldline.direct', 'coldline.mail') OR owner = $2 OR EXISTS (SELECT 1 FROM access_entries e ",
            "WHERE e.boundary_id = o.acl_root AND e.principal_id = ANY($3) ",
            "AND (e.expires_at IS NULL OR e.expires_at > $4))) ",
            "ORDER BY cardinality(path), id"
        ))
        .bind(containers)
        .bind(self.ctx.actor().as_uuid())
        .bind(self.authz.principal_uuids())
        .bind(self.authz.now)
        .fetch_all(&mut *self.tx)
        .await?;
        let candidates = rows.iter().map(rows::object).collect::<Result<Vec<_>>>()?;
        let order: Vec<Uuid> = candidates.iter().map(|o| o.id.as_uuid()).collect();
        let mut viewable = self.viewable_among(candidates).await?;
        Ok(order
            .into_iter()
            .filter_map(|id| viewable.remove(&ObjectId::from_uuid(id)))
            .map(|object| NavEntry {
                id: object.id,
                parent: object.parent,
                type_name: object.type_ref.name.clone(),
                name: object
                    .body
                    .get("name")
                    .and_then(|n| n.as_str())
                    .map(str::to_owned),
                kind: object
                    .body
                    .get("kind")
                    .and_then(|n| n.as_str())
                    .map(str::to_owned),
                lifecycle: object.lifecycle_state.clone(),
                version: object.version,
            })
            .collect())
    }
}

impl Store {
    /// The directory as `ctx`'s actor sees it now.
    ///
    /// # Errors
    /// If the org or actor does not exist, or the database fails.
    pub async fn directory(&self, ctx: &PermissionContext) -> Result<Directory> {
        let mut reader = self.reader(ctx).await?;
        let directory = reader.directory().await?;
        reader.finish().await?;
        Ok(directory)
    }

    /// The org's people and groups as the directory lists them, without the rest of it: for
    /// an app, which asks for these alone (decision 0168). Empty for someone who is no longer
    /// an active member, as the directory is.
    ///
    /// # Errors
    /// If the org or actor does not exist, or the database fails.
    pub async fn people_and_groups(
        &self,
        ctx: &PermissionContext,
    ) -> Result<(Vec<Person>, Vec<GroupEntry>)> {
        let mut reader = self.reader(ctx).await?;
        let found = if reader.active() {
            reader.people_and_groups().await?
        } else {
            (Vec::new(), Vec::new())
        };
        reader.finish().await?;
        Ok(found)
    }

    /// The org's home space and #home, as the directory gives them, without the rest of it.
    /// `None` for someone who is no longer an active member, as the directory gives.
    ///
    /// # Errors
    /// If the org or actor does not exist, or the database fails.
    pub async fn home(&self, ctx: &PermissionContext) -> Result<Option<crate::Home>> {
        let mut reader = self.reader(ctx).await?;
        let home = if reader.active() {
            crate::home::made(&mut reader.tx).await?
        } else {
            None
        };
        reader.finish().await?;
        Ok(home)
    }

    /// The org roles `ctx`'s actor holds now, as [`Directory::my_org_roles`] lists them: none
    /// for someone who is no longer an active member. Without reading the rest of the
    /// directory, which an app's every call needs only this of (decision 0168).
    ///
    /// # Errors
    /// If the org or actor does not exist, or the database fails.
    pub async fn my_org_roles(&self, ctx: &PermissionContext) -> Result<Vec<OrgRole>> {
        let reader = self.reader(ctx).await?;
        let roles = if reader.active() {
            reader.authz.subject.org_roles.iter().copied().collect()
        } else {
            Vec::new()
        };
        reader.finish().await?;
        Ok(roles)
    }

    /// The direct members of `group`, people and groups, in id order. Any active member of the
    /// org may see a group's members, as they see the group (decision 0029).
    ///
    /// # Errors
    /// [`StoreError::UnknownPrincipal`] if `group` is not a group of the org; or if the actor
    /// is not an active member.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn group_members(
        &self,
        ctx: &PermissionContext,
        group: PrincipalId,
    ) -> Result<Vec<PrincipalId>> {
        let mut tx = self.begin(ctx.org()).await?;
        Self::require_member(&mut tx, ctx).await?;
        require_group(&mut tx, group).await?;
        let rows = sqlx::query(
            "SELECT member_id FROM group_members WHERE group_id = $1 ORDER BY member_id",
        )
        .bind(group.as_uuid())
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        rows.iter()
            .map(|r| Ok(PrincipalId::from_uuid(r.try_get("member_id")?)))
            .collect()
    }

    /// Whether `principal` belongs to `group`, directly or through nested groups.
    ///
    /// # Errors
    /// As [`Store::group_members`].
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn is_member(
        &self,
        ctx: &PermissionContext,
        principal: PrincipalId,
        group: PrincipalId,
    ) -> Result<bool> {
        let mut tx = self.begin(ctx.org()).await?;
        Self::require_member(&mut tx, ctx).await?;
        require_group(&mut tx, group).await?;
        let member: bool = sqlx::query(
            "SELECT EXISTS (SELECT 1 FROM principal_closure WHERE principal_id = $1 AND group_id = $2) AS member",
        )
        .bind(principal.as_uuid())
        .bind(group.as_uuid())
        .fetch_one(&mut *tx)
        .await?
        .try_get("member")?;
        tx.commit().await?;
        Ok(member && principal != group)
    }
}

/// Checks `group` is a group of the org.
async fn require_group(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    group: PrincipalId,
) -> Result<()> {
    let found = sqlx::query("SELECT 1 AS one FROM principals WHERE id = $1 AND kind = 'group'")
        .bind(group.as_uuid())
        .fetch_optional(&mut **tx)
        .await?;
    found.map(|_| ()).ok_or(StoreError::UnknownPrincipal(group))
}
