//! What the admin console lists of the org's people and spaces (spec 10.1): everyone, and
//! every space, with what an Owner or Admin acts on, in one read each, where the directory only
//! names what the person can see. People's devices are [`Store::org_devices`].
//!
//! Each needs an Owner or Admin (spec 4.11) and shows no content: a person's name, roles,
//! groups and devices are what an Admin manages, and a space is told by what is known about
//! it (its name, who manages it, how many people it reaches, its size and when it last
//! changed), whether or not the Admin could open it.

use std::collections::HashMap;

use scribant_authz::roles::{self, MANAGER};
use scribant_authz::{OrgAction, OrgRole};
use scribant_model::{GrantId, ObjectId, PrincipalId, builtin};
use serde_json::json;
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::access::Authz;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::journal::{self, Change, Reach};

/// A person, as the console's People lists them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsolePerson {
    /// Their id.
    pub id: PrincipalId,
    /// Their name.
    pub name: String,
    /// Whether they may sign in. A disabled person has left; their work stays (spec 10.3).
    pub active: bool,
    /// When they were added to the org.
    pub added_at: OffsetDateTime,
    /// The org roles they hold (spec 4.11). None is a Member.
    pub roles: Vec<OrgRole>,
    /// The groups they were put in, not those reached through another group, and not All
    /// Members, which everyone is in.
    pub groups: Vec<PrincipalId>,
    /// How many of their devices may sign in.
    pub devices: u32,
    /// Whether a device of theirs has ever been able to sign in. Someone who has none yet is
    /// invited, also while a first device of theirs waits for approval.
    pub enrolled: bool,
    /// When any of their devices last signed in.
    pub last_seen_at: Option<OffsetDateTime>,
    /// The code an Owner or Admin issued for them that still works: their invitation, or a
    /// code to recover their account (spec 2.3, 10.3). A code they offered themselves for
    /// another device is theirs alone and is not shown.
    pub code: Option<PendingCode>,
}

/// An enrolment code that has not been used, withdrawn or left to expire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingCode {
    /// When it was issued.
    pub issued_at: OffsetDateTime,
    /// When it stops working.
    pub expires_at: OffsetDateTime,
}

/// A space, as the console's Spaces lists it: what is known about it, and nothing in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleSpace {
    /// Its id.
    pub id: ObjectId,
    /// Its name.
    pub name: String,
    /// What it is for, when someone has said.
    pub description: Option<String>,
    /// Whether every member is in it. A restricted space reaches only those it is shared with.
    pub open: bool,
    /// Whether it is the org's home, which is never trashed, moved, closed or archived
    /// (decision 0061).
    pub home: bool,
    /// Whether it is archived: it and everything in it can be read and not changed, until an
    /// Owner, an Admin or one of its Managers brings it back.
    pub archived: bool,
    /// When it was made.
    pub created_at: OffsetDateTime,
    /// The people and groups made Manager of it, by name.
    pub managers: Vec<PrincipalId>,
    /// How many people who may sign in it reaches: those it is shared with, themselves or
    /// through a group, and its owner.
    pub people: u32,
    /// How many things are in it that have not been trashed.
    pub items: u64,
    /// The bytes of the files in it, every version kept, the trashed ones too. Content that
    /// two files share is counted once.
    pub bytes: u64,
    /// When it, or anything in it, last changed.
    pub changed_at: OffsetDateTime,
}

impl Store {
    /// Every space of the org, by name, as the console's Spaces lists them: also those the
    /// actor could not open. Needs an Owner or Admin.
    ///
    /// # Errors
    /// If the actor may not, or a row cannot be read.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn console_spaces(&self, ctx: &PermissionContext) -> Result<Vec<ConsoleSpace>> {
        let mut tx = self.begin(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        let now = self.now();
        Authz::load(&mut tx, ctx, &registry, now)
            .await?
            .require_org(OrgAction::ManageSpaces)?;

        let mut managers: HashMap<Uuid, Vec<PrincipalId>> = HashMap::new();
        for row in sqlx::query(
            "SELECT g.object_id, g.principal_id FROM grants g \
             JOIN objects s ON s.id = g.object_id \
             JOIN principals p ON p.id = g.principal_id \
             WHERE s.type_name = $1 AND s.parent_id = (SELECT root_id FROM orgs) \
               AND g.role = $2 AND g.field IS NULL AND g.via IS NULL \
               AND (g.expires_at IS NULL OR g.expires_at > $3) \
             ORDER BY g.object_id, lower(p.name), p.id",
        )
        .bind(builtin::space().as_str())
        .bind(MANAGER)
        .bind(now)
        .fetch_all(&mut *tx)
        .await?
        {
            managers
                .entry(row.try_get("object_id")?)
                .or_default()
                .push(PrincipalId::from_uuid(row.try_get("principal_id")?));
        }
        let rows = sqlx::query(
            "SELECT s.id, s.body->>'name' AS name, s.body->>'description' AS description, \
               s.inherits, s.created_at, (s.id = o.home_space) IS TRUE AS home, \
               s.lifecycle_state IS NOT DISTINCT FROM 'archived' AS archived, \
               (SELECT count(*) FROM users u WHERE u.active AND (u.id = s.owner OR EXISTS ( \
                  SELECT 1 FROM grants g \
                  WHERE g.object_id = s.id AND g.field IS NULL \
                    AND (g.expires_at IS NULL OR g.expires_at > $2) \
                    AND (g.principal_id = u.id OR EXISTS ( \
                      SELECT 1 FROM principal_closure c \
                      WHERE c.principal_id = u.id AND c.group_id = g.principal_id))))) AS people, \
               (SELECT count(*) FROM object_ancestors a JOIN objects i ON i.id = a.object_id \
                WHERE a.ancestor_id = s.id AND i.state = 'live') AS items, \
               (SELECT coalesce(sum(size), 0)::bigint FROM ( \
                  SELECT DISTINCT b.id, b.size FROM file_versions v \
                  JOIN blobs b ON b.id = v.blob_id \
                  WHERE v.file_id = s.id OR v.file_id IN ( \
                    SELECT a.object_id FROM object_ancestors a WHERE a.ancestor_id = s.id)) f) AS bytes, \
               greatest(s.modified_at, (SELECT max(i.modified_at) FROM object_ancestors a \
                  JOIN objects i ON i.id = a.object_id WHERE a.ancestor_id = s.id)) AS changed_at \
             FROM objects s, orgs o \
             WHERE s.type_name = $1 AND s.parent_id = o.root_id AND s.state = 'live' \
             ORDER BY lower(s.body->>'name'), s.id",
        )
        .bind(builtin::space().as_str())
        .bind(now)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;

        let count = |n: i64, what: &str| {
            u64::try_from(n).map_err(|_| StoreError::Corrupt(format!("{n} {what}")))
        };
        rows.iter()
            .map(|row| {
                let id: Uuid = row.try_get("id")?;
                let people = count(row.try_get("people")?, "people")?;
                Ok(ConsoleSpace {
                    id: ObjectId::from_uuid(id),
                    name: row
                        .try_get::<Option<String>, _>("name")?
                        .unwrap_or_default(),
                    description: row
                        .try_get::<Option<String>, _>("description")?
                        .filter(|d| !d.is_empty()),
                    open: row.try_get("inherits")?,
                    home: row.try_get("home")?,
                    archived: row.try_get("archived")?,
                    created_at: row.try_get("created_at")?,
                    managers: managers.remove(&id).unwrap_or_default(),
                    people: u32::try_from(people)
                        .map_err(|_| StoreError::Corrupt(format!("{people} people")))?,
                    items: count(row.try_get("items")?, "items")?,
                    bytes: count(row.try_get("bytes")?, "bytes")?,
                    changed_at: row.try_get("changed_at")?,
                })
            })
            .collect()
    }

    /// Makes `principal`, a person or a group, a Manager of a space (spec 10.1). Someone who
    /// may share the space does it as any sharing; an Owner or Admin of the org with nothing
    /// on the space may too, for anyone but themselves and the groups they are in (spec 4.11).
    ///
    /// # Errors
    /// If the actor may not, it is not a live space, there is no such principal, they are
    /// its Manager already, or the space is archived.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn appoint_manager(
        &self,
        ctx: &PermissionContext,
        space: ObjectId,
        principal: PrincipalId,
    ) -> Result<()> {
        let mut write = self.write(ctx).await?;
        let object = crate::objects::fetch(&mut write.tx, space).await?;
        if object.type_ref.name != builtin::space() {
            return Err(StoreError::NotFound(space));
        }
        write
            .grant(space, principal, &roles::manager(), None, None)
            .await?;
        write.commit().await
    }

    /// Takes the Manager role on a space from `principal` (spec 10.1), as
    /// [`Store::appoint_manager`] gives it. Nothing else they hold there changes.
    ///
    /// # Errors
    /// If the actor may not, it is not a space, they are not a Manager of it by a grant of
    /// their own, or the space is archived.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn dismiss_manager(
        &self,
        ctx: &PermissionContext,
        space: ObjectId,
        principal: PrincipalId,
    ) -> Result<()> {
        let mut write = self.write(ctx).await?;
        let grant: Option<Uuid> = sqlx::query_scalar(
            "SELECT g.id FROM grants g JOIN objects s ON s.id = g.object_id \
             WHERE g.object_id = $1 AND g.principal_id = $2 AND g.role = $3 \
               AND g.field IS NULL AND g.via IS NULL AND s.type_name = $4",
        )
        .bind(space.as_uuid())
        .bind(principal.as_uuid())
        .bind(MANAGER)
        .bind(builtin::space().as_str())
        .fetch_optional(&mut *write.tx)
        .await?;
        // Someone who can neither see the space nor runs the org is told nothing of it.
        let grant = grant.ok_or(StoreError::NotFound(space))?;
        match write.revoke(GrantId::from_uuid(grant)).await {
            Ok(_) => write.commit().await,
            Err(StoreError::NoSuchGrant(_)) => Err(StoreError::NotFound(space)),
            Err(other) => Err(other),
        }
    }

    /// Archives a space, or brings it back (spec 10.1): archived, it and everything in it
    /// can be read as before and not changed, by anyone. For an Owner or Admin of the org, who
    /// need not be able to open it, and for its Managers. Nothing happens if it is so already.
    ///
    /// # Errors
    /// If the actor may not, it is not a live space, or it is the org's home.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn archive_space(
        &self,
        ctx: &PermissionContext,
        space: ObjectId,
        archived: bool,
    ) -> Result<()> {
        let mut write = self.write(ctx).await?;
        let object = crate::objects::fetch(&mut write.tx, space).await?;
        if object.type_ref.name != builtin::space() {
            return Err(StoreError::NotFound(space));
        }
        let to = if archived { "archived" } else { "active" };
        if object.lifecycle_state.as_deref() == Some(to) {
            // Still only for those who may: nobody else learns how it stands.
            let decl = crate::objects::decl_of(&write.registry, &object.type_ref)?;
            let access = write.authz.access_on(&mut write.tx, &object, &decl).await?;
            return if scribant_authz::may_archive(&write.authz.subject, &access) {
                Ok(())
            } else {
                Err(crate::access::denied(&access, space, "archive"))
            };
        }
        write.transition(space, object.version, to).await?;
        write.commit().await
    }

    /// Everyone in the org, by name, as the console's People lists them. Needs an Owner or
    /// Admin.
    ///
    /// # Errors
    /// If the actor may not, or a row cannot be read.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn console_people(&self, ctx: &PermissionContext) -> Result<Vec<ConsolePerson>> {
        let mut tx = self.begin(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        let now = self.now();
        Authz::load(&mut tx, ctx, &registry, now)
            .await?
            .require_org(OrgAction::ManagePeople)?;

        let mut roles: HashMap<Uuid, Vec<OrgRole>> = HashMap::new();
        for row in
            sqlx::query("SELECT user_id, role FROM org_role_assignments ORDER BY user_id, role")
                .fetch_all(&mut *tx)
                .await?
        {
            let role: String = row.try_get("role")?;
            let role = OrgRole::parse(&role)
                .ok_or_else(|| StoreError::Corrupt(format!("org role {role:?}")))?;
            roles.entry(row.try_get("user_id")?).or_default().push(role);
        }
        // Without All Members, and without a mailbox's audience, which the platform keeps
        // and no group list shows (spec 8.3).
        let mut groups: HashMap<Uuid, Vec<PrincipalId>> = HashMap::new();
        for row in sqlx::query(
            "SELECT m.member_id, m.group_id FROM group_members m \
             JOIN principals g ON g.id = m.group_id \
             WHERE NOT g.everyone AND g.mailbox IS NULL ORDER BY m.member_id, lower(g.name), g.id",
        )
        .fetch_all(&mut *tx)
        .await?
        {
            groups
                .entry(row.try_get("member_id")?)
                .or_default()
                .push(PrincipalId::from_uuid(row.try_get("group_id")?));
        }
        let rows = sqlx::query(
            "SELECT p.id, p.name, p.created_at, u.active, \
               (SELECT count(*) FROM devices d WHERE d.user_id = p.id AND d.state = 'active') AS devices, \
               EXISTS (SELECT 1 FROM devices d WHERE d.user_id = p.id \
                       AND (d.state = 'active' OR d.last_seen_at IS NOT NULL)) AS enrolled, \
               (SELECT max(d.last_seen_at) FROM devices d WHERE d.user_id = p.id) AS last_seen_at, \
               c.issued_at AS code_issued_at, c.expires_at AS code_expires_at \
             FROM users u JOIN principals p ON p.id = u.id \
             LEFT JOIN LATERAL ( \
               SELECT c.issued_at, c.expires_at FROM enrolment_codes c \
               WHERE c.user_id = p.id AND c.used_at IS NULL AND c.withdrawn_at IS NULL \
                 AND c.offered_by IS NULL AND c.expires_at > $1 \
               ORDER BY c.issued_at DESC LIMIT 1 \
             ) c ON true \
             ORDER BY lower(p.name), p.id",
        )
        .bind(now)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;

        rows.iter()
            .map(|row| {
                let id: Uuid = row.try_get("id")?;
                let devices: i64 = row.try_get("devices")?;
                let issued_at: Option<OffsetDateTime> = row.try_get("code_issued_at")?;
                let expires_at: Option<OffsetDateTime> = row.try_get("code_expires_at")?;
                Ok(ConsolePerson {
                    id: PrincipalId::from_uuid(id),
                    name: row.try_get("name")?,
                    active: row.try_get("active")?,
                    added_at: row.try_get("created_at")?,
                    roles: roles.remove(&id).unwrap_or_default(),
                    groups: groups.remove(&id).unwrap_or_default(),
                    devices: u32::try_from(devices)
                        .map_err(|_| StoreError::Corrupt(format!("{devices} devices")))?,
                    enrolled: row.try_get("enrolled")?,
                    last_seen_at: row.try_get("last_seen_at")?,
                    code: issued_at
                        .zip(expires_at)
                        .map(|(issued_at, expires_at)| PendingCode {
                            issued_at,
                            expires_at,
                        }),
                })
            })
            .collect()
    }

    /// Withdraws the unused enrolment codes of `user`, so that an invitation sent to the wrong
    /// place, or a recovery code no longer wanted, stops working (spec 10.3). Says whether there
    /// was one. Needs an Owner or Admin.
    ///
    /// # Errors
    /// If the actor may not.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn withdraw_enrolment_codes(
        &self,
        ctx: &PermissionContext,
        user: PrincipalId,
    ) -> Result<bool> {
        let (mut tx, now) = self.org_write(ctx, OrgAction::ManagePeople).await?;
        let withdrawn = sqlx::query(
            "UPDATE enrolment_codes SET withdrawn_at = $2 \
             WHERE user_id = $1 AND used_at IS NULL AND withdrawn_at IS NULL AND expires_at > $2",
        )
        .bind(user.as_uuid())
        .bind(now)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if withdrawn > 0 {
            journal::record(
                &mut tx,
                ctx.org(),
                Some(ctx.actor()),
                Change {
                    kind: "enrolment_code_withdrawn",
                    object: None,
                    principal: Some(user),
                    reach: Reach::None,
                    properties: None,
                    details: json!({}),
                },
            )
            .await?;
        }
        tx.commit().await?;
        Ok(withdrawn > 0)
    }
}
