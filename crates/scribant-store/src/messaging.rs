//! What the SDK's `messaging` interface and app actions need from the store (decision 0053):
//! posting a message with the notifications it causes, a person's verbs on an object, and the
//! kept results of app actions.

use std::collections::BTreeSet;

use scribant_authz::CoreVerb;
use scribant_model::{MutationId, Object, ObjectId, PrincipalId};
use serde_json::Value;
use sqlx::Row;

use crate::Store;
use crate::access::Authz;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::field_grants;
use crate::notifications::{Reason, Trigger};
use crate::objects::{NewObject, decl_of, fetch};
use crate::write::Write;

/// The most people or groups one audience of a message may name.
pub const MAX_AUDIENCE: usize = 1000;

/// How long a claim on an action's id holds while the action runs. A claim older than this is
/// taken to be from a server that stopped, and the action may run again.
const CLAIM_MINUTES: i32 = 5;

/// People to tell about a new message, and why (decision 0053).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Audience {
    /// Why they are told.
    pub reason: Reason,
    /// People, or groups for their members.
    pub principals: Vec<PrincipalId>,
}

/// Where an app action's id stands (decision 0053).
#[derive(Debug, Clone, PartialEq)]
pub enum ActionClaim {
    /// The id is new, and now claimed for this run.
    Claimed,
    /// The action ran before; this is its result.
    Done(Value),
    /// The action is running now, for an earlier send.
    Running,
}

impl Store {
    /// Posts a message: creates `new`, then notifies each audience about it, in one
    /// transaction (decision 0053). The store notifies people and groups mentioned in the body
    /// as for any create, first; then each audience in order. Nobody is told twice.
    ///
    /// With `deliver`, a mail item is marked, in the same transaction, for each person it
    /// reaches who asked to be acted for (decision 0067).
    ///
    /// The message's id is required. If the actor already posted a message with it, in the
    /// same container and of the same type, that message is returned and nobody is notified
    /// again, so that a retried post is posted once.
    ///
    /// # Errors
    /// As [`Store::create`]; or if an audience names more than [`MAX_AUDIENCE`].
    #[tracing::instrument(skip(self, new, audiences), fields(org = %ctx.org(), r#type = %new.type_name, parent = %new.parent))]
    pub async fn post_message(
        &self,
        ctx: &PermissionContext,
        new: NewObject,
        audiences: &[Audience],
        deliver: bool,
    ) -> Result<Object> {
        if audiences.iter().any(|a| a.principals.len() > MAX_AUDIENCE) {
            return Err(StoreError::AnnotationRefused(format!(
                "an audience names at most {MAX_AUDIENCE} people or groups"
            )));
        }
        let id = new.id.ok_or(StoreError::MissingObjectId)?;
        let mut write = self.write(ctx).await?;
        if let Some(posted) = write.posted_before(id, &new).await? {
            return Ok(posted);
        }
        let object = write.create(new).await?;
        for audience in audiences {
            write
                .notify(
                    &object,
                    &audience.principals,
                    &Trigger::Message(audience.reason),
                )
                .await?;
        }
        if deliver {
            write.mail_delivery(&object).await?;
        }
        write.commit().await?;
        Ok(object)
    }

    /// The actor's verbs on an object, by name: core verbs and the type's own (spec 4.9).
    ///
    /// # Errors
    /// If there is no such object, or the actor cannot view it.
    pub async fn verbs_on(
        &self,
        ctx: &PermissionContext,
        id: ObjectId,
    ) -> Result<BTreeSet<String>> {
        let mut tx = self.begin(ctx.org()).await?;
        let now = self.now();
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, now).await?;
        let object = fetch(&mut tx, id).await?;
        let decl = decl_of(&registry, &object.type_ref)?;
        let access = authz.access_on(&mut tx, &object, &decl).await?;
        tx.commit().await?;
        if !access.allows_core(CoreVerb::View) {
            return Err(StoreError::NotFound(id));
        }
        Ok(access.verbs().iter().map(ToString::to_string).collect())
    }

    /// Claims an app action's id for the actor before it runs, or gives the result it had
    /// (decision 0053). An id another person used is refused.
    ///
    /// # Errors
    /// [`StoreError::ActionIdUsed`] if the id is another person's; or if the store fails.
    pub async fn claim_action(
        &self,
        ctx: &PermissionContext,
        id: MutationId,
    ) -> Result<ActionClaim> {
        let mut tx = self.begin(ctx.org()).await?;
        let inserted = sqlx::query(
            "INSERT INTO action_results (org_id, action_id, actor, at, result) \
             VALUES ($1, $2, $3, $4, NULL) ON CONFLICT (org_id, action_id) DO NOTHING",
        )
        .bind(ctx.org().as_uuid())
        .bind(id.as_uuid())
        .bind(ctx.actor().as_uuid())
        .bind(self.now())
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if inserted == 1 {
            tx.commit().await?;
            return Ok(ActionClaim::Claimed);
        }
        let row = sqlx::query(
            "SELECT actor, result, at > $3 - make_interval(mins => $2) AS fresh \
             FROM action_results WHERE action_id = $1 FOR UPDATE",
        )
        .bind(id.as_uuid())
        .bind(CLAIM_MINUTES)
        .bind(self.now())
        .fetch_one(&mut *tx)
        .await?;
        if PrincipalId::from_uuid(row.try_get("actor")?) != ctx.actor() {
            return Err(StoreError::ActionIdUsed);
        }
        let claim = match row.try_get::<Option<Value>, _>("result")? {
            Some(result) => ActionClaim::Done(result),
            None if row.try_get::<bool, _>("fresh")? => ActionClaim::Running,
            None => {
                sqlx::query("UPDATE action_results SET at = $2 WHERE action_id = $1")
                    .bind(id.as_uuid())
                    .bind(self.now())
                    .execute(&mut *tx)
                    .await?;
                ActionClaim::Claimed
            }
        };
        tx.commit().await?;
        Ok(claim)
    }

    /// Ends the actor's claim on an action's id: keeps `result` for sends of it again, or,
    /// with none, lets it run again.
    ///
    /// # Errors
    /// If the store fails.
    pub async fn finish_action(
        &self,
        ctx: &PermissionContext,
        id: MutationId,
        result: Option<&Value>,
    ) -> Result<()> {
        let mut tx = self.begin(ctx.org()).await?;
        let query = match result {
            Some(result) => sqlx::query(
                "UPDATE action_results SET result = $3, at = $4 WHERE action_id = $1 AND actor = $2",
            )
            .bind(id.as_uuid())
            .bind(ctx.actor().as_uuid())
            .bind(result)
            .bind(self.now()),
            None => sqlx::query(
                "DELETE FROM action_results WHERE action_id = $1 AND actor = $2 AND result IS NULL",
            )
            .bind(id.as_uuid())
            .bind(ctx.actor().as_uuid()),
        };
        query.execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
}

impl Write {
    /// The message `new` would make, if the actor already posted it: same id, container and
    /// type, and still visible to them.
    async fn posted_before(&mut self, id: ObjectId, new: &NewObject) -> Result<Option<Object>> {
        let existing = match fetch(&mut self.tx, id).await {
            Ok(existing) => existing,
            Err(StoreError::NotFound(_)) => return Ok(None),
            Err(other) => return Err(other),
        };
        if existing.created_by != self.ctx.actor()
            || existing.parent != Some(new.parent)
            || existing.type_ref.name != new.type_name
        {
            return Err(StoreError::BadObjectId(id));
        }
        let decl = decl_of(&self.registry, &existing.type_ref)?;
        self.authz
            .require(&mut self.tx, &existing, &decl, CoreVerb::View)
            .await?;
        let mut one = [existing];
        field_grants::show_hidden(&mut self.tx, &self.registry, &self.authz, &mut one).await?;
        let [existing] = one;
        Ok(Some(existing))
    }
}
