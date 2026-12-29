//! The All Members group (spec 4.8, 8.2; decision 0061): one per org, whose members are every
//! user of the org, kept so here. It holds Contributor on every open space, so that anyone in
//! the org can read, join and post in an open space's open channels.
//!
//! It is a group like any other in grants and principal sets, so every check, query and index
//! that follows group membership follows it too. Only its membership is special: users are put
//! in it as they are added to the org, and nobody adds to it or removes from it. A disabled user
//! stays in it and, being disabled, can do nothing (spec 10.3).
//!
//! It is made the first time it is needed, under the org's write lock, so orgs made before it
//! get theirs the same way as new ones: with every user in it, and Contributor on every space
//! that inherits, which was what an open space meant before.

use scribant_authz::roles::CONTRIBUTOR;
use scribant_model::{GrantId, Object, ObjectId, OrgId, PrincipalId, RoleName, builtin};
use serde_json::json;
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::access;
use crate::error::{Result, StoreError};
use crate::journal::{self, Change, Reach};
use crate::objects::fetch;
use crate::people::rebuild_closure;
use crate::write::Write;

/// The group's name, in an org with no other group of that name.
pub const ALL_MEMBERS: &str = "All Members";

fn contributor() -> Result<RoleName> {
    CONTRIBUTOR
        .parse()
        .map_err(|_| StoreError::Corrupt(format!("the role {CONTRIBUTOR}")))
}

/// The org's All Members group, made now if it has none.
pub(crate) async fn all_members(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    now: OffsetDateTime,
) -> Result<PrincipalId> {
    if let Some(id) = find(tx).await? {
        return Ok(id);
    }
    let id = PrincipalId::generate();
    let name = free_name(tx).await?;
    sqlx::query(
        "INSERT INTO principals (id, org_id, kind, name, created_at, created_by, everyone) \
         VALUES ($1, $2, 'group', $3, $4, NULL, true)",
    )
    .bind(id.as_uuid())
    .bind(org.as_uuid())
    .bind(&name)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO group_members (org_id, group_id, member_id, added_at, added_by) \
         SELECT $1, $2, id, $3, NULL FROM users",
    )
    .bind(org.as_uuid())
    .bind(id.as_uuid())
    .bind(now)
    .execute(&mut **tx)
    .await?;
    rebuild_closure(tx, org).await?;
    journal::record(
        tx,
        org,
        None,
        Change {
            kind: "group_created",
            object: None,
            principal: Some(id),
            reach: Reach::Org,
            properties: None,
            details: json!({ "everyone": true }),
        },
    )
    .await?;
    // Open spaces made before the group: every space that inherits.
    let spaces: Vec<Uuid> = sqlx::query_scalar(
        "SELECT s.id FROM objects s JOIN orgs o ON o.root_id = s.parent_id \
         WHERE s.type_name = $1 AND s.inherits ORDER BY s.id",
    )
    .bind(builtin::space().as_str())
    .fetch_all(&mut **tx)
    .await?;
    for space in spaces {
        let space = fetch(tx, ObjectId::from_uuid(space)).await?;
        open(tx, org, now, id, &space, space.owner).await?;
    }
    Ok(id)
}

/// The org's All Members group, if it has been made.
pub(crate) async fn find(tx: &mut Transaction<'_, Postgres>) -> Result<Option<PrincipalId>> {
    Ok(
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM principals WHERE everyone")
            .fetch_optional(&mut **tx)
            .await?
            .map(PrincipalId::from_uuid),
    )
}

/// "All Members", or, if the org already has a group of that name, "All Members 2" and so on.
async fn free_name(tx: &mut Transaction<'_, Postgres>) -> Result<String> {
    for n in 1..=100 {
        let name = if n == 1 {
            ALL_MEMBERS.to_owned()
        } else {
            format!("{ALL_MEMBERS} {n}")
        };
        let taken = sqlx::query(
            "SELECT 1 AS x FROM principals WHERE kind = 'group' AND lower(name) = lower($1)",
        )
        .bind(&name)
        .fetch_optional(&mut **tx)
        .await?
        .is_some();
        if !taken {
            return Ok(name);
        }
    }
    Err(StoreError::InvalidName(format!(
        "every name for the {ALL_MEMBERS} group is taken"
    )))
}

/// Puts a user just added to the org in All Members.
pub(crate) async fn join(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    user: PrincipalId,
    now: OffsetDateTime,
) -> Result<()> {
    let group = all_members(tx, org, now).await?;
    // A group made just now already holds them.
    sqlx::query(
        "INSERT INTO group_members (org_id, group_id, member_id, added_at, added_by) \
         VALUES ($1, $2, $3, $4, NULL) ON CONFLICT DO NOTHING",
    )
    .bind(org.as_uuid())
    .bind(group.as_uuid())
    .bind(user.as_uuid())
    .bind(now)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO principal_closure (org_id, principal_id, group_id) VALUES ($1, $2, $3) \
         ON CONFLICT DO NOTHING",
    )
    .bind(org.as_uuid())
    .bind(user.as_uuid())
    .bind(group.as_uuid())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Whether `group` is the org's All Members group, whose members nobody changes.
pub(crate) async fn is_all_members(
    tx: &mut Transaction<'_, Postgres>,
    group: PrincipalId,
) -> Result<bool> {
    Ok(sqlx::query("SELECT everyone FROM principals WHERE id = $1")
        .bind(group.as_uuid())
        .fetch_optional(&mut **tx)
        .await?
        .map(|r| r.try_get::<bool, _>("everyone"))
        .transpose()?
        .unwrap_or(false))
}

/// Gives All Members Contributor on an open space, granted by `by`. It is not told to anyone as
/// a share: everyone in the org would be told of every new space.
async fn open(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    now: OffsetDateTime,
    group: PrincipalId,
    space: &Object,
    by: PrincipalId,
) -> Result<()> {
    let role = contributor()?;
    let id = GrantId::generate();
    let inserted = sqlx::query(
        "INSERT INTO grants (id, org_id, object_id, principal_id, role, granted_by, granted_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT DO NOTHING",
    )
    .bind(id.as_uuid())
    .bind(org.as_uuid())
    .bind(space.id.as_uuid())
    .bind(group.as_uuid())
    .bind(role.as_str())
    .bind(by.as_uuid())
    .bind(now)
    .execute(&mut **tx)
    .await?;
    if inserted.rows_affected() == 0 {
        return Ok(());
    }
    access::refresh(tx, space.id).await?;
    journal::record(
        tx,
        org,
        Some(by),
        Change {
            kind: "grant",
            object: Some(space),
            principal: Some(group),
            reach: Reach::Subtree,
            properties: None,
            details: json!({ "grant": id, "role": role.as_str(), "expires_at": null, "reason": null }),
        },
    )
    .await?;
    Ok(())
}

impl Write {
    /// Opens a space just made in the org root that inherits, which is what an open space is:
    /// All Members gets Contributor on it (spec 8.2, decision 0061).
    pub(crate) async fn open_space(&mut self, space: &Object) -> Result<()> {
        let group = all_members(&mut self.tx, self.ctx.org(), self.now).await?;
        open(
            &mut self.tx,
            self.ctx.org(),
            self.now,
            group,
            space,
            self.ctx.actor(),
        )
        .await
    }
}
