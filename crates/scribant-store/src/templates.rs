//! A space's templates (spec 8.4, decision 0111): a container of its own type in each space,
//! made the first time someone who can see the space asks for it, holding the documents
//! offered under New from template and the files they show.
//!
//! It inherits the space's access, so everyone in the space sees its templates; adding one
//! takes `edit` on it, which its type names as the verb that creates in it, so only those who
//! may change the space add or change templates. It is owned by the space's owner, and its
//! type gives no rights to whoever caused it to be made. It goes with its space, and is never
//! moved or trashed on its own.

use scribant_authz::CoreVerb;
use scribant_model::{Object, ObjectId, State, builtin, validate_body};
use serde_json::json;
use uuid::Uuid;

use crate::Store;
use crate::access;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::journal::Reach;
use crate::objects::{self, decl_of, fetch, record_history, require_live};
use crate::write::Write;

/// Refuses moving or trashing a space's templates on their own (decision 0111).
pub(crate) fn refuse_if_templates(object: &Object) -> Result<()> {
    if object.type_ref.name == builtin::templates() {
        Err(StoreError::Templates)
    } else {
        Ok(())
    }
}

impl Store {
    /// `space`'s templates, made now if it has none. Needs `view` on the space.
    ///
    /// # Errors
    /// If `space` is not a space the actor can see, or is not live, or the database fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn templates(&self, ctx: &PermissionContext, space: ObjectId) -> Result<Object> {
        let mut write = self.write(ctx).await?;
        let object = write.templates(space).await?;
        write.commit().await?;
        Ok(object)
    }
}

impl Write {
    /// See [`Store::templates`].
    pub(crate) async fn templates(&mut self, space: ObjectId) -> Result<Object> {
        if !self.authz.subject.active {
            return Err(StoreError::Forbidden {
                action: "use the org".into(),
                object: None,
            });
        }
        let object = fetch(&mut self.tx, space).await?;
        let decl = decl_of(&self.registry, &object.type_ref)?;
        self.authz
            .require(&mut self.tx, &object, &decl, CoreVerb::View)
            .await?;
        if object.type_ref.name != builtin::space() {
            return Err(StoreError::NotFound(space));
        }
        require_live(&object)?;
        // The space's row is locked, so two requests at once make one.
        sqlx::query("SELECT 1 FROM objects WHERE id = $1 FOR UPDATE")
            .bind(space.as_uuid())
            .execute(&mut *self.tx)
            .await?;
        let kept: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM objects WHERE parent_id = $1 AND type_name = $2 \
             AND state <> 'purged' ORDER BY id LIMIT 1",
        )
        .bind(space.as_uuid())
        .bind(builtin::templates().as_str())
        .fetch_optional(&mut *self.tx)
        .await?;
        if let Some(id) = kept {
            return fetch(&mut self.tx, ObjectId::from_uuid(id)).await;
        }
        let kind = self
            .registry
            .latest(&builtin::templates())
            .cloned()
            .ok_or_else(|| StoreError::UnknownType(builtin::templates().to_string()))?;
        let body = validate_body(&kind, &json!({ "space": space.to_string() }))?.body;
        let id = ObjectId::generate();
        let mut path = object.path.clone();
        path.push(space);
        let acl_root = access::acl_root_of(&mut self.tx, space).await?;
        let templates = Object {
            id,
            org: self.ctx.org(),
            type_ref: kind.type_ref.clone(),
            parent: Some(space),
            path,
            version: 1,
            created_at: self.now,
            created_by: self.ctx.actor(),
            modified_at: self.now,
            modified_by: self.ctx.actor(),
            owner: object.owner,
            inherits: true,
            inherits_capped: false,
            retention_class: None,
            classification: None,
            state: State::Live,
            trash: None,
            lifecycle_state: None,
            legal_hold: false,
            body,
        };
        objects::insert(&mut self.tx, &templates, acl_root).await?;
        objects::write_fields(&mut self.tx, &kind, &templates).await?;
        record_history(
            &mut self.tx,
            &kind,
            &templates,
            "create",
            json!({ "body": { "new": templates.body } }),
        )
        .await?;
        self.object_change(
            "create",
            &templates,
            Reach::None,
            Vec::new(),
            json!({ "type": templates.type_ref, "parent": space }),
        )
        .await?;
        tracing::info!(org = %self.ctx.org(), %space, "templates made");
        Ok(templates)
    }
}
