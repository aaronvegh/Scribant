//! Emergency access (spec 4.11): an Owner or Admin, who holds nothing on the org's content,
//! asks to see one object or container and says why.
//!
//! - Access is Viewer, for a set time: 24 hours unless they ask otherwise, a week at most.
//!   It is a grant like any other, which lapses by itself, and shows in the object's sharing.
//! - By default it opens at once. Where the org asks for a second approver (spec 10.2), and
//!   there is another Owner or Admin to give it, the request waits for one of them.
//! - Whoever manages the object, and everyone else who runs the org, is told when it opens;
//!   those who could approve are told when one waits.
//! - The request, what became of it and its end are audited, and what the person changes
//!   under it is tagged with the request ([`crate::journal`]).
//!
//! It is the one way a person gives themselves access through an org role, which sharing
//! refuses (spec 4.11): so it is always said aloud.

use scribant_authz::{OrgAction, may_decide_emergency, roles};
use scribant_model::{GrantId, ObjectId, PrincipalId, builtin};
use serde_json::json;
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::Store;
use crate::access;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::journal::{Change, Reach};
use crate::notifications::{OrgNotice, Trigger};
use crate::objects::{fetch, require_live};
use crate::write::Write;

/// How long access lasts when the request does not say.
pub const EMERGENCY_HOURS: u32 = 24;
/// The longest it may last: a week.
pub const EMERGENCY_HOURS_MAX: u32 = 168;
/// The most characters a reason has.
pub const EMERGENCY_REASON_CHARS: usize = 500;

/// What became of a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmergencyState {
    /// It waits for a second Owner or Admin.
    Waiting,
    /// Access is open, until its time is up.
    Granted,
    /// A second Owner or Admin refused it.
    Refused,
    /// Its requester took it back before it was decided.
    Withdrawn,
    /// Access was open and is over: its time is up, or it was ended early.
    Ended,
}

impl EmergencyState {
    /// The word for it in storage and on the wire.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Granted => "granted",
            Self::Refused => "refused",
            Self::Withdrawn => "withdrawn",
            Self::Ended => "ended",
        }
    }
}

/// A request for emergency access, and what became of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmergencyRequest {
    /// Its id.
    pub id: Uuid,
    /// What access was asked to.
    pub object: ObjectId,
    /// The object's type.
    pub object_type: String,
    /// The object's name, if it is a space: what is known of a space is an Admin's to see
    /// (spec 4.11), and nothing else's name is.
    pub space_name: Option<String>,
    /// Who asked.
    pub requester: PrincipalId,
    /// Why, in their words.
    pub reason: String,
    /// How long access lasts once it opens.
    pub hours: u32,
    /// How it stands now.
    pub state: EmergencyState,
    /// When it was asked.
    pub requested_at: OffsetDateTime,
    /// Who approved or refused it, or ended it early.
    pub decided_by: Option<PrincipalId>,
    /// When they did.
    pub decided_at: Option<OffsetDateTime>,
    /// When access ends, or ended, if it opened.
    pub expires_at: Option<OffsetDateTime>,
}

const COLUMNS: &str = "e.id, e.object_id, o.type_name, o.body->>'name' AS name, e.requester, \
    e.reason, e.hours, e.state, e.requested_at, e.decided_by, e.decided_at, e.expires_at, \
    EXISTS (SELECT 1 FROM grants g WHERE g.id = e.grant_id) AS open";

fn request(row: &PgRow, now: OffsetDateTime) -> Result<EmergencyRequest> {
    let state: String = row.try_get("state")?;
    let expires_at: Option<OffsetDateTime> = row.try_get("expires_at")?;
    let open: bool = row.try_get("open")?;
    let state = match state.as_str() {
        "waiting" => EmergencyState::Waiting,
        // Over once its time is up, or once its grant is gone: a Manager may remove it.
        "granted" if open && expires_at.is_some_and(|at| at > now) => EmergencyState::Granted,
        "granted" | "ended" => EmergencyState::Ended,
        "refused" => EmergencyState::Refused,
        "withdrawn" => EmergencyState::Withdrawn,
        other => return Err(StoreError::Corrupt(format!("emergency state {other}"))),
    };
    let object_type: String = row.try_get("type_name")?;
    let hours: i32 = row.try_get("hours")?;
    Ok(EmergencyRequest {
        id: row.try_get("id")?,
        object: ObjectId::from_uuid(row.try_get("object_id")?),
        space_name: (object_type == builtin::space().as_str())
            .then(|| row.try_get::<Option<String>, _>("name"))
            .transpose()?
            .flatten(),
        object_type,
        requester: PrincipalId::from_uuid(row.try_get("requester")?),
        reason: row.try_get("reason")?,
        hours: u32::try_from(hours).map_err(|_| StoreError::Corrupt(format!("{hours} hours")))?,
        state,
        requested_at: row.try_get("requested_at")?,
        decided_by: row
            .try_get::<Option<Uuid>, _>("decided_by")?
            .map(PrincipalId::from_uuid),
        decided_at: row.try_get("decided_at")?,
        expires_at,
    })
}

impl Write {
    async fn emergency_request(&mut self, id: Uuid) -> Result<EmergencyRequest> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM emergency_requests e JOIN objects o ON o.id = e.object_id \
             WHERE e.id = $1 FOR UPDATE OF e"
        )))
        .bind(id)
        .fetch_optional(&mut *self.tx)
        .await?
        .ok_or(StoreError::NoSuchRequest(id))?;
        request(&row, self.now)
    }

    /// Opens the access a request asked for: the Viewer grant, its end, the audit row, and
    /// telling those who manage the object and the others who run the org.
    async fn open_emergency(&mut self, asked: &EmergencyRequest) -> Result<()> {
        let object = fetch(&mut self.tx, asked.object).await?;
        require_live(&object)?;
        let expires = self.now + Duration::hours(i64::from(asked.hours));
        let grant = GrantId::generate();
        let inserted = sqlx::query(
            "INSERT INTO grants (id, org_id, object_id, principal_id, role, granted_by, granted_at, expires_at, reason) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(grant.as_uuid())
        .bind(self.ctx.org().as_uuid())
        .bind(asked.object.as_uuid())
        .bind(asked.requester.as_uuid())
        .bind(roles::VIEWER)
        .bind(self.ctx.actor().as_uuid())
        .bind(self.now)
        .bind(expires)
        .bind(&asked.reason)
        .execute(&mut *self.tx)
        .await;
        if let Err(sqlx::Error::Database(e)) = &inserted
            && e.is_unique_violation()
        {
            return Err(StoreError::GrantExists);
        }
        inserted?;
        crate::jobs::enqueue(
            &mut self.tx,
            Some(self.ctx.org()),
            &crate::jobs::JobKind::LapseGrant(grant),
            expires,
        )
        .await?;
        sqlx::query(
            "UPDATE emergency_requests SET state = 'granted', grant_id = $2, expires_at = $3 WHERE id = $1",
        )
        .bind(asked.id)
        .bind(grant.as_uuid())
        .bind(expires)
        .execute(&mut *self.tx)
        .await?;
        access::refresh(&mut self.tx, asked.object).await?;
        // Who manages it, before the change is recorded: its Managers and Owners by grant,
        // and its owner.
        let mut managers: Vec<Uuid> = sqlx::query_scalar(
            "SELECT e.principal_id FROM objects o JOIN access_entries e ON e.boundary_id = o.acl_root \
             WHERE o.id = $1 AND e.role IN ($2, $3) AND NOT e.capped \
               AND (e.expires_at IS NULL OR e.expires_at > $4)",
        )
        .bind(asked.object.as_uuid())
        .bind(roles::MANAGER)
        .bind(roles::OWNER)
        .bind(self.now)
        .fetch_all(&mut *self.tx)
        .await?;
        managers.push(object.owner.as_uuid());
        let managers: Vec<PrincipalId> = managers.into_iter().map(PrincipalId::from_uuid).collect();
        self.record(Change {
            kind: "emergency_access",
            object: Some(&object),
            principal: Some(asked.requester),
            reach: Reach::Subtree,
            properties: None,
            details: json!({
                "request": asked.id,
                "grant": grant,
                "reason": asked.reason,
                "hours": asked.hours,
                "expires_at": expires.unix_timestamp(),
            }),
        })
        .await?;
        let opened = Trigger::Org {
            notice: OrgNotice::EmergencyAccess,
            about: asked.requester,
        };
        self.notify(&object, &managers, &opened).await?;
        self.tell_admins(OrgNotice::EmergencyAccess, asked.requester)
            .await?;
        Ok(())
    }
}

impl Store {
    /// Asks for emergency access to `object` (spec 4.11): Viewer on it for `hours`, 24 if
    /// none is given and 168 at most, with the reason. Needs an Owner or Admin. It opens at
    /// once, unless the org asks for a second approver and there is another Owner or Admin
    /// to be one: then it waits, and they are told.
    ///
    /// # Errors
    /// If the actor may not; the object does not exist, is not live, or is one that takes no
    /// grants (the org root and its fixed containers, a mailbox, My files); the reason is
    /// empty or too long; the hours are out of range; or they hold Viewer on it already.
    #[tracing::instrument(skip(self, reason), fields(org = %ctx.org()))]
    pub async fn request_emergency_access(
        &self,
        ctx: &PermissionContext,
        object: ObjectId,
        reason: &str,
        hours: Option<u32>,
    ) -> Result<EmergencyRequest> {
        let reason = reason.trim();
        if reason.is_empty() || reason.chars().count() > EMERGENCY_REASON_CHARS {
            return Err(StoreError::InvalidName(format!(
                "a reason has 1 to {EMERGENCY_REASON_CHARS} characters"
            )));
        }
        let hours = hours.unwrap_or(EMERGENCY_HOURS);
        if !(1..=EMERGENCY_HOURS_MAX).contains(&hours) {
            return Err(StoreError::InvalidName(format!(
                "emergency access lasts 1 to {EMERGENCY_HOURS_MAX} hours"
            )));
        }
        let mut write = self.write(ctx).await?;
        write.authz.require_org(OrgAction::EmergencyAccess)?;
        let target = fetch(&mut write.tx, object).await?;
        let decl = crate::objects::decl_of(&write.registry, &target.type_ref)?;
        if target.is_root()
            || [
                builtin::direct_container(),
                builtin::mail_container(),
                builtin::attachments_container(),
            ]
            .contains(&decl.type_ref.name)
        {
            return Err(scribant_authz::GrantRefusal::Root.into());
        }
        crate::mail::refuse_if_mailbox(&target)?;
        crate::library::refuse_if_my_files(&target)?;
        require_live(&target)?;
        // A second approver, where the org asks for one and there is one to ask.
        let waits: bool = sqlx::query_scalar(
            "SELECT o.emergency_approval AND EXISTS ( \
               SELECT 1 FROM org_role_assignments r JOIN users u ON u.id = r.user_id \
               WHERE u.active AND r.role IN ('owner', 'admin') AND r.user_id <> $2) \
             FROM orgs o WHERE o.id = $1",
        )
        .bind(ctx.org().as_uuid())
        .bind(ctx.actor().as_uuid())
        .fetch_one(&mut *write.tx)
        .await?;
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO emergency_requests (org_id, id, object_id, requester, reason, hours, state, requested_at) \
             VALUES ($1, $2, $3, $4, $5, $6, 'waiting', $7)",
        )
        .bind(ctx.org().as_uuid())
        .bind(id)
        .bind(object.as_uuid())
        .bind(ctx.actor().as_uuid())
        .bind(reason)
        .bind(i32::try_from(hours).unwrap_or(i32::MAX))
        .bind(write.now)
        .execute(&mut *write.tx)
        .await?;
        let asked = write.emergency_request(id).await?;
        if waits {
            write
                .record(Change {
                    kind: "emergency_access_requested",
                    object: Some(&target),
                    principal: Some(ctx.actor()),
                    reach: Reach::None,
                    properties: None,
                    details: json!({ "request": id, "reason": reason, "hours": hours }),
                })
                .await?;
            write
                .tell_admins(OrgNotice::EmergencyRequest, ctx.actor())
                .await?;
        } else {
            write.open_emergency(&asked).await?;
        }
        let asked = write.emergency_request(id).await?;
        write.commit().await?;
        Ok(asked)
    }

    /// Approves or refuses a request that waits (spec 4.11, 10.2). Needs an Owner or Admin
    /// other than the one who asked. Approved, its access opens now, for the time it asked.
    ///
    /// # Errors
    /// If the actor may not; [`StoreError::NoSuchRequest`] if there is none; or
    /// [`StoreError::RequestDecided`] if it no longer waits.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn decide_emergency_access(
        &self,
        ctx: &PermissionContext,
        id: Uuid,
        approve: bool,
    ) -> Result<EmergencyRequest> {
        let mut write = self.write(ctx).await?;
        write.authz.require_org(OrgAction::EmergencyAccess)?;
        let asked = write.emergency_request(id).await?;
        if !may_decide_emergency(&write.authz.subject, asked.requester) {
            return Err(StoreError::Forbidden {
                action: "decide your own request".into(),
                object: None,
            });
        }
        if asked.state != EmergencyState::Waiting {
            return Err(StoreError::RequestDecided(id));
        }
        sqlx::query("UPDATE emergency_requests SET decided_by = $2, decided_at = $3 WHERE id = $1")
            .bind(id)
            .bind(ctx.actor().as_uuid())
            .bind(write.now)
            .execute(&mut *write.tx)
            .await?;
        if approve {
            write.open_emergency(&asked).await?;
        } else {
            sqlx::query("UPDATE emergency_requests SET state = 'refused' WHERE id = $1")
                .bind(id)
                .execute(&mut *write.tx)
                .await?;
            let object = fetch(&mut write.tx, asked.object).await?;
            write
                .record(Change {
                    kind: "emergency_access_refused",
                    object: Some(&object),
                    principal: Some(asked.requester),
                    reach: Reach::None,
                    properties: None,
                    details: json!({ "request": id }),
                })
                .await?;
        }
        let asked = write.emergency_request(id).await?;
        write.commit().await?;
        Ok(asked)
    }

    /// Ends a request (spec 4.11): one that waits is taken back, and open access is closed
    /// now. For whoever asked, and for any Owner or Admin.
    ///
    /// # Errors
    /// If the actor may not; [`StoreError::NoSuchRequest`] if there is none; or
    /// [`StoreError::RequestDecided`] if it is over already.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn end_emergency_access(
        &self,
        ctx: &PermissionContext,
        id: Uuid,
    ) -> Result<EmergencyRequest> {
        let mut write = self.write(ctx).await?;
        write.authz.require_org(OrgAction::EmergencyAccess)?;
        let asked = write.emergency_request(id).await?;
        let object = fetch(&mut write.tx, asked.object).await?;
        match asked.state {
            EmergencyState::Waiting => {
                sqlx::query("UPDATE emergency_requests SET state = 'withdrawn', decided_by = $2, decided_at = $3 WHERE id = $1")
                    .bind(id)
                    .bind(ctx.actor().as_uuid())
                    .bind(write.now)
                    .execute(&mut *write.tx)
                    .await?;
            }
            EmergencyState::Granted => {
                sqlx::query("DELETE FROM grants WHERE id = (SELECT grant_id FROM emergency_requests WHERE id = $1)")
                    .bind(id)
                    .execute(&mut *write.tx)
                    .await?;
                sqlx::query("UPDATE emergency_requests SET state = 'ended', decided_by = $2, decided_at = $3 WHERE id = $1")
                    .bind(id)
                    .bind(ctx.actor().as_uuid())
                    .bind(write.now)
                    .execute(&mut *write.tx)
                    .await?;
                access::refresh(&mut write.tx, asked.object).await?;
            }
            _ => return Err(StoreError::RequestDecided(id)),
        }
        let opened = asked.state == EmergencyState::Granted;
        write
            .record(Change {
                kind: "emergency_access_ended",
                object: Some(&object),
                principal: Some(asked.requester),
                reach: if opened { Reach::Subtree } else { Reach::None },
                properties: None,
                details: json!({ "request": id, "opened": opened }),
            })
            .await?;
        let asked = write.emergency_request(id).await?;
        write.commit().await?;
        Ok(asked)
    }

    /// The org's requests for emergency access, newest first, with what became of each (spec
    /// 10.1 "Emergency access"). Needs an Owner or Admin.
    ///
    /// # Errors
    /// If the actor may not, or a row cannot be read.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn emergency_requests(
        &self,
        ctx: &PermissionContext,
    ) -> Result<Vec<EmergencyRequest>> {
        let mut tx = self.begin(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        let now = self.now();
        access::Authz::load(&mut tx, ctx, &registry, now)
            .await?
            .require_org(OrgAction::EmergencyAccess)?;
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM emergency_requests e JOIN objects o ON o.id = e.object_id \
             ORDER BY e.requested_at DESC, e.id DESC LIMIT 500"
        )))
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        rows.iter().map(|row| request(row, now)).collect()
    }
}
