//! The org's fixed containers, beside the spaces in the root: the Direct container, holding
//! direct conversations (spec 8.2, decision 0052), the Mail container, holding mailboxes and
//! mail items (spec 8.3, decision 0065), and the Attachments container, holding files uploaded
//! to be attached (spec 4.5, decision 0076). Grants never reach them, and every active member
//! may view them and start a conversation, send mail or upload a file in them
//! (`scribant-authz`). Each is made the
//! first time it is asked for, under the org's write lock, so orgs made before Chat or Mail get
//! theirs the same way as new ones.

use scribant_model::{Object, ObjectId, State, TypeName, builtin, validate_body};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::Store;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::journal::Reach;
use crate::objects::{self, fetch, record_history};
use crate::write::Write;

impl Store {
    /// The org's Direct container, made now if the org has none yet. Any active member may ask.
    ///
    /// # Errors
    /// If the actor is not an active user of the org, or the database fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn direct_container(&self, ctx: &PermissionContext) -> Result<Object> {
        let mut write = self.write(ctx).await?;
        let object = write.direct_container().await?;
        write.commit().await?;
        Ok(object)
    }

    /// The org's Attachments container, made now if the org has none yet. Any active member
    /// may ask.
    ///
    /// # Errors
    /// If the actor is not an active user of the org, or the database fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn attachments_container(&self, ctx: &PermissionContext) -> Result<Object> {
        let mut write = self.write(ctx).await?;
        let object = write.fixed_container(Fixed::Attachments).await?;
        write.commit().await?;
        Ok(object)
    }
}

/// One of the org's fixed containers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fixed {
    /// The Direct container (decision 0052).
    Direct,
    /// The Mail container (decision 0065).
    Mail,
    /// The Attachments container (decision 0076).
    Attachments,
}

impl Fixed {
    fn type_name(self) -> TypeName {
        match self {
            Self::Direct => builtin::direct_container(),
            Self::Mail => builtin::mail_container(),
            Self::Attachments => builtin::attachments_container(),
        }
    }

    fn select(self) -> &'static str {
        match self {
            Self::Direct => "SELECT root_id, direct_id AS fixed_id FROM orgs WHERE id = $1",
            Self::Mail => "SELECT root_id, mail_id AS fixed_id FROM orgs WHERE id = $1",
            Self::Attachments => {
                "SELECT root_id, attachments_id AS fixed_id FROM orgs WHERE id = $1"
            }
        }
    }

    fn record(self) -> &'static str {
        match self {
            Self::Direct => "UPDATE orgs SET direct_id = $2 WHERE id = $1",
            Self::Mail => "UPDATE orgs SET mail_id = $2 WHERE id = $1",
            Self::Attachments => "UPDATE orgs SET attachments_id = $2 WHERE id = $1",
        }
    }
}

impl Write {
    /// The Direct container. See [`Store::direct_container`].
    pub(crate) async fn direct_container(&mut self) -> Result<Object> {
        self.fixed_container(Fixed::Direct).await
    }

    /// One of the org's fixed containers, made now if the org has none yet.
    pub(crate) async fn fixed_container(&mut self, which: Fixed) -> Result<Object> {
        if !self.authz.subject.active {
            return Err(StoreError::Forbidden {
                action: "use the org".into(),
                object: None,
            });
        }
        self.fixed_container_as_platform(which).await
    }

    /// One of the org's fixed containers, made now if the org has none yet, for the
    /// platform's own writes, such as mail coming in (decision 0098), whatever the actor.
    pub(crate) async fn fixed_container_as_platform(&mut self, which: Fixed) -> Result<Object> {
        let row = sqlx::query(which.select())
            .bind(self.ctx.org().as_uuid())
            .fetch_optional(&mut *self.tx)
            .await?
            .ok_or(StoreError::OrgNotFound)?;
        if let Some(id) = row.try_get::<Option<Uuid>, _>("fixed_id")? {
            return fetch(&mut self.tx, ObjectId::from_uuid(id)).await;
        }
        let root = fetch(&mut self.tx, ObjectId::from_uuid(row.try_get("root_id")?)).await?;
        let decl = self
            .registry
            .latest(&which.type_name())
            .cloned()
            .ok_or_else(|| StoreError::UnknownType(which.type_name().to_string()))?;
        let body = validate_body(&decl, &json!({}))?.body;
        let id = ObjectId::generate();
        // It stops inheritance and has no grants, so it is its own boundary with no entries.
        let object = Object {
            id,
            org: self.ctx.org(),
            type_ref: decl.type_ref.clone(),
            parent: Some(root.id),
            path: vec![root.id],
            version: 1,
            created_at: self.now,
            created_by: self.ctx.actor(),
            modified_at: self.now,
            modified_by: self.ctx.actor(),
            owner: root.owner,
            inherits: false,
            inherits_capped: false,
            retention_class: None,
            classification: None,
            state: State::Live,
            trash: None,
            lifecycle_state: None,
            legal_hold: false,
            body,
        };
        objects::insert(&mut self.tx, &object, id).await?;
        objects::write_fields(&mut self.tx, &decl, &object).await?;
        record_history(
            &mut self.tx,
            &decl,
            &object,
            "create",
            json!({ "body": { "new": object.body } }),
        )
        .await?;
        sqlx::query(which.record())
            .bind(self.ctx.org().as_uuid())
            .bind(id.as_uuid())
            .execute(&mut *self.tx)
            .await?;
        self.object_change(
            "create",
            &object,
            Reach::None,
            Vec::new(),
            json!({ "type": object.type_ref, "parent": root.id }),
        )
        .await?;
        tracing::info!(org = %self.ctx.org(), container = ?which, "fixed container created");
        Ok(object)
    }
}
