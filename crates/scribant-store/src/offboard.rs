//! Offboarding (spec 10.3): what an Owner or Admin does when someone leaves.
//!
//! - Their account is disabled at once, and every device of theirs revoked. Their content
//!   stays.
//! - A successor, if one is named, becomes the owner of what the leaver owned in the org's
//!   spaces: the spaces, channels, folders, files, documents, issue lists and issues. What
//!   the leaver said stays theirs: a message or a comment is a record of who wrote it.
//! - Their duties in role mailboxes pass on: mail they had claimed and not finished goes to
//!   the successor where the successor reads that mailbox, and back to the mailbox's group
//!   otherwise.
//! - Their personal mailbox and My files are theirs alone, so nobody changes them once they
//!   are disabled. They can be handed to the successor, who then reads the mailbox, without
//!   sending from it (the Mail app refuses that), and views My files.
//!
//! All of it is an org's business, not content's: the Owner or Admin who does it needs
//! nothing on what changes hands, and gains nothing on it. Each step is audited. Doing it
//! again finishes what was left, and changes nothing that was done.

use scribant_authz::{OrgAction, roles};
use scribant_model::{AnnotationId, GrantId, ObjectId, PrincipalId, builtin};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::Store;
use crate::access;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::journal::{AnnotationTag, Change, Reach};
use crate::notifications::Trigger;
use crate::objects::{decl_of, fetch, record_history};
use crate::rows::{self, object_columns};
use crate::write::Write;

/// What offboarding someone did, this time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Offboarded {
    /// How many objects the successor now owns in the leaver's place.
    pub reowned: u64,
    /// How many of the leaver's claims in role mailboxes went to the successor.
    pub claims_handed: u64,
    /// How many went back to their mailbox's group.
    pub claims_released: u64,
    /// Whether the leaver's personal mailbox and My files were handed to the successor.
    pub handed_over: bool,
}

impl Store {
    /// Offboards `leaver` (spec 10.3): disables them, and with a `successor` passes on what
    /// they owned in the org's spaces and their duties in role mailboxes; with `hand_over`
    /// too, lets the successor read their personal mailbox and view their My files. Needs
    /// an Owner or Admin, and an Owner to offboard an Owner.
    ///
    /// # Errors
    /// If the actor may not; `leaver` is not a user, or is the last active Owner; the
    /// successor is not an active user, or is the leaver; or `hand_over` names no successor.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn offboard(
        &self,
        ctx: &PermissionContext,
        leaver: PrincipalId,
        successor: Option<PrincipalId>,
        hand_over: bool,
    ) -> Result<Offboarded> {
        if successor == Some(leaver) {
            return Err(StoreError::InvalidName(
                "someone who leaves is not their own successor".into(),
            ));
        }
        if hand_over && successor.is_none() {
            return Err(StoreError::InvalidName(
                "a mailbox and My files are handed to a successor".into(),
            ));
        }
        // Asked of the right person, with a successor who can take over, before anything is
        // done.
        let mut tx = self.begin(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        access::Authz::load(&mut tx, ctx, &registry, self.now())
            .await?
            .require_org(OrgAction::ManagePeople)?;
        if let Some(successor) = successor {
            crate::people::require_active_user(&mut tx, successor).await?;
        }
        let active: Option<bool> = sqlx::query_scalar("SELECT active FROM users WHERE id = $1")
            .bind(leaver.as_uuid())
            .fetch_optional(&mut *tx)
            .await?;
        tx.commit().await?;
        // Disabled at once, as `set_user_active` does it, with its rules for Owners and for
        // who is not a user at all. Someone already disabled stays so.
        if active != Some(false) {
            self.set_user_active(ctx, leaver, false).await?;
        }
        let Some(successor) = successor else {
            return Ok(Offboarded::default());
        };
        let mut write = self.write(ctx).await?;
        write.authz.require_org(OrgAction::ManagePeople)?;
        crate::people::require_active_user(&mut write.tx, successor).await?;
        let mut done = Offboarded {
            reowned: write.reown(leaver, successor).await?,
            ..Offboarded::default()
        };
        (done.claims_handed, done.claims_released) = write.pass_claims(leaver, successor).await?;
        if hand_over {
            write.hand_over(leaver, successor).await?;
            done.handed_over = true;
        }
        write
            .record(Change {
                kind: "user_offboarded",
                object: None,
                principal: Some(leaver),
                reach: Reach::None,
                properties: None,
                details: json!({
                    "successor": successor,
                    "reowned": done.reowned,
                    "claims_handed": done.claims_handed,
                    "claims_released": done.claims_released,
                    "handed_over": done.handed_over,
                }),
            })
            .await?;
        write.commit().await?;
        Ok(done)
    }
}

impl Write {
    /// Makes `successor` the owner of what `leaver` owns in the org's spaces, but for what
    /// they said: messages and comments stay their author's.
    async fn reown(&mut self, leaver: PrincipalId, successor: PrincipalId) -> Result<u64> {
        let said = [
            builtin::chat_message().to_string(),
            builtin::issue_comment().to_string(),
        ];
        let rows = sqlx::query(concat!(
            "UPDATE objects o SET owner = $2, version = o.version + 1, modified_at = $3, modified_by = $4 \
             WHERE o.owner = $1 AND o.state <> 'purged' AND NOT (o.type_name = ANY($5)) \
               AND (o.type_name = $6 OR EXISTS (SELECT 1 FROM objects s \
                    WHERE s.id = o.path[2] AND s.type_name = $6)) \
             RETURNING ",
            object_columns!()
        ))
        .bind(leaver.as_uuid())
        .bind(successor.as_uuid())
        .bind(self.now)
        .bind(self.ctx.actor().as_uuid())
        .bind(&said[..])
        .bind(builtin::space().as_str())
        .fetch_all(&mut *self.tx)
        .await?;
        for row in &rows {
            let object = rows::object(row)?;
            let decl = decl_of(&self.registry, &object.type_ref)?;
            // An owner sees the attachments they hold (decision 0031).
            crate::attachments::refresh_from(&mut self.tx, object.id).await?;
            record_history(
                &mut self.tx,
                &decl,
                &object,
                "owner",
                json!({ "owner": { "old": leaver, "new": successor } }),
            )
            .await?;
            self.record(Change {
                kind: "owner",
                object: Some(&object),
                principal: Some(successor),
                reach: Reach::Subtree,
                properties: Some(vec!["owner".to_owned()]),
                details: json!({ "from": leaver, "to": successor, "offboarding": true }),
            })
            .await?;
        }
        Ok(u64::try_from(rows.len()).unwrap_or(u64::MAX))
    }

    /// Passes on the mail `leaver` had claimed in role mailboxes and not finished: to
    /// `successor` where they read that mailbox and have not claimed the item themselves, and
    /// back to the mailbox's group otherwise. Returns how many went each way.
    async fn pass_claims(
        &mut self,
        leaver: PrincipalId,
        successor: PrincipalId,
    ) -> Result<(u64, u64)> {
        let claim = builtin::mail_claim();
        let claims = sqlx::query(
            "SELECT a.id, a.object_id, \
               EXISTS (SELECT 1 FROM objects m JOIN principal_closure c \
                         ON c.group_id = (m.body->>'audience')::uuid \
                       WHERE m.id::text = a.key AND m.type_name = $3 AND c.principal_id = $2) \
               AND NOT EXISTS (SELECT 1 FROM annotations theirs \
                       WHERE theirs.object_id = a.object_id AND theirs.kind = a.kind \
                         AND theirs.key = a.key AND theirs.holder = $2) AS reads \
             FROM annotations a \
             WHERE a.kind = $4 AND a.holder = $1 AND coalesce(a.value->>'done', 'false') <> 'true' \
             ORDER BY a.id FOR UPDATE OF a",
        )
        .bind(leaver.as_uuid())
        .bind(successor.as_uuid())
        .bind(builtin::mail_mailbox().as_str())
        .bind(claim.as_str())
        .fetch_all(&mut *self.tx)
        .await?;
        let (mut handed, mut released) = (0, 0);
        for row in &claims {
            let id = AnnotationId::from_uuid(row.try_get("id")?);
            let item = fetch(&mut self.tx, ObjectId::from_uuid(row.try_get("object_id")?)).await?;
            let reads: bool = row.try_get("reads")?;
            let (kind, holder) = if reads {
                sqlx::query(
                    "UPDATE annotations SET holder = $2, version = version + 1, set_at = $3, set_by = $4 WHERE id = $1",
                )
                .bind(id.as_uuid())
                .bind(successor.as_uuid())
                .bind(self.now)
                .bind(self.ctx.actor().as_uuid())
                .execute(&mut *self.tx)
                .await?;
                handed += 1;
                ("annotation_set", successor)
            } else {
                sqlx::query("DELETE FROM annotations WHERE id = $1")
                    .bind(id.as_uuid())
                    .execute(&mut *self.tx)
                    .await?;
                released += 1;
                ("annotation_cleared", leaver)
            };
            self.record_annotation(
                Change {
                    kind,
                    object: Some(&item),
                    principal: None,
                    reach: Reach::None,
                    properties: None,
                    details: json!({
                        "annotation": id,
                        "kind": claim,
                        "holder": holder,
                        "offboarding": leaver,
                    }),
                },
                AnnotationTag {
                    id,
                    private_to: None,
                    holder: Some(holder),
                },
            )
            .await?;
        }
        Ok((handed, released))
    }

    /// Lets `successor` read `leaver`'s personal mailbox, as a delegate of it, and view their
    /// My files. Neither can be changed by anyone: the leaver is disabled, the Mail app sends
    /// nothing from the mailbox of someone who has left, and a Viewer changes nothing.
    async fn hand_over(&mut self, leaver: PrincipalId, successor: PrincipalId) -> Result<()> {
        let mailbox: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM objects WHERE type_name = $1 AND body->>'kind' = 'personal' \
               AND body->>'user' = $2 AND state = 'live'",
        )
        .bind(builtin::mail_mailbox().as_str())
        .bind(leaver.to_string())
        .fetch_optional(&mut *self.tx)
        .await?;
        if let Some(mailbox) = mailbox {
            self.add_delegate(ObjectId::from_uuid(mailbox), successor)
                .await?;
        }
        let my_files: Option<Uuid> = sqlx::query_scalar("SELECT my_files FROM users WHERE id = $1")
            .bind(leaver.as_uuid())
            .fetch_optional(&mut *self.tx)
            .await?
            .flatten();
        let Some(my_files) = my_files else {
            return Ok(());
        };
        let object = fetch(&mut self.tx, ObjectId::from_uuid(my_files)).await?;
        let grant = GrantId::generate();
        let inserted = sqlx::query(
            "INSERT INTO grants (id, org_id, object_id, principal_id, role, granted_by, granted_at, reason) \
             SELECT $1, $2, $3, $4, $5, $6, $7, 'Handed over when its person left' \
             WHERE NOT EXISTS (SELECT 1 FROM grants g WHERE g.object_id = $3 \
               AND g.principal_id = $4 AND g.role = $5 AND g.field IS NULL AND g.via IS NULL)",
        )
        .bind(grant.as_uuid())
        .bind(self.ctx.org().as_uuid())
        .bind(object.id.as_uuid())
        .bind(successor.as_uuid())
        .bind(roles::VIEWER)
        .bind(self.ctx.actor().as_uuid())
        .bind(self.now)
        .execute(&mut *self.tx)
        .await?
        .rows_affected();
        if inserted == 0 {
            return Ok(());
        }
        access::refresh(&mut self.tx, object.id).await?;
        self.record(Change {
            kind: "grant",
            object: Some(&object),
            principal: Some(successor),
            reach: Reach::Subtree,
            properties: None,
            details: json!({
                "grant": grant,
                "role": roles::VIEWER,
                "offboarding": leaver,
            }),
        })
        .await?;
        self.notify(&object, &[successor], &Trigger::Share).await?;
        Ok(())
    }
}
