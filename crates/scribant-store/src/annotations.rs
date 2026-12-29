//! Annotations: setting, clearing and reading them (spec 8.1, decision 0028).
//!
//! An annotation is stored beside its object, identified by (object, kind, holder, key).
//! `scribant-authz` decides who may see and change it, from the object's access. Every change is
//! an event on the object, tagged with the annotation; the event of a private annotation names
//! its holder, and the feed delivers it to nobody else (`feed.rs`).

use std::sync::Arc;

use scribant_authz::{Action, AnnotationOp, CoreVerb, may_see_annotation, may_write_annotation};
use scribant_model::{
    Annotation, AnnotationId, AnnotationKind, Namespace, Object, ObjectId, OrgId, Per, PrincipalId,
    TypeName, TypeRegistry,
};
use serde_json::{Value, json};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::Store;
use crate::access::denied;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::feed::{Reader, Scope};
use crate::journal::{AnnotationTag, Change, Reach};
use crate::objects::{decl_of, fetch, require_live};
use crate::rows::object_columns;
use crate::write::Write;

/// The columns of `annotations` as `a`, in the names [`annotation`] reads. A macro, so that
/// queries stay static strings.
macro_rules! annotation_columns {
    () => {
        "a.id AS a_id, a.object_id AS a_object, a.kind AS a_kind, a.holder AS a_holder, \
         a.key AS a_key, a.shared AS a_shared, a.value AS a_value, a.version AS a_version, \
         a.set_at AS a_set_at, a.set_by AS a_set_by"
    };
}
pub(crate) use annotation_columns;

fn corrupt(what: &str, detail: impl std::fmt::Display) -> StoreError {
    StoreError::Corrupt(format!("{what}: {detail}"))
}

/// Reads an annotation from a row with [`annotation_columns`].
pub(crate) fn annotation(row: &PgRow) -> Result<Annotation> {
    let kind: String = row.try_get("a_kind")?;
    let version: i64 = row.try_get("a_version")?;
    Ok(Annotation {
        id: AnnotationId::from_uuid(row.try_get("a_id")?),
        object: ObjectId::from_uuid(row.try_get("a_object")?),
        kind: kind.parse().map_err(|e| corrupt("annotation kind", e))?,
        holder: row
            .try_get::<Option<Uuid>, _>("a_holder")?
            .map(PrincipalId::from_uuid),
        key: row.try_get("a_key")?,
        shared: row.try_get("a_shared")?,
        value: row.try_get("a_value")?,
        version: u64::try_from(version).map_err(|e| corrupt("annotation version", e))?,
        set_at: row.try_get("a_set_at")?,
        set_by: PrincipalId::from_uuid(row.try_get("a_set_by")?),
    })
}

pub(crate) fn kind_of(registry: &TypeRegistry, name: &TypeName) -> Result<Arc<AnnotationKind>> {
    registry
        .kind(name)
        .cloned()
        .ok_or_else(|| StoreError::UnknownKind(name.to_string()))
}

/// The tag for an event about `kind`'s annotation `id`, held by `holder`.
fn tag(kind: &AnnotationKind, id: AnnotationId, holder: Option<PrincipalId>) -> AnnotationTag {
    AnnotationTag {
        id,
        private_to: if kind.shared { None } else { holder },
        holder,
    }
}

impl Write {
    /// Loads an object and a kind for a change to one of its annotations, and checks the
    /// change is allowed. Someone who cannot view the object is told it does not exist.
    async fn annotation_target(
        &mut self,
        id: ObjectId,
        kind_name: &TypeName,
        holder: Option<PrincipalId>,
        op: AnnotationOp,
    ) -> Result<(Object, Arc<AnnotationKind>)> {
        let object = fetch(&mut self.tx, id).await?;
        let decl = decl_of(&self.registry, &object.type_ref)?;
        let access = self.authz.access_on(&mut self.tx, &object, &decl).await?;
        if !access.allows_core(CoreVerb::View) {
            return Err(StoreError::NotFound(id));
        }
        let kind = kind_of(&self.registry, kind_name)?;
        self.authz.require_kind_writer(&kind)?;
        if !kind.applies_to(&object.type_ref.name) {
            return Err(StoreError::AnnotationRefused(format!(
                "`{}` annotations cannot go on a `{}`",
                kind.name, object.type_ref.name
            )));
        }
        may_write_annotation(&access, &self.authz.subject, &kind, holder, op).map_err(
            |action| {
                // Missing `view` here means someone else's private annotation, which is not there
                // as far as the actor can tell.
                if action == Action::Core(CoreVerb::View) {
                    StoreError::NotFound(id)
                } else {
                    denied(&access, id, &action.to_string())
                }
            },
        )?;
        require_live(&object)?;
        Ok((object, kind))
    }

    /// Sets the actor's annotation of `kind` on `object` (or the object's own, for a kind with
    /// one per object) to `value`. See [`Store::annotate`].
    pub(crate) async fn annotate(
        &mut self,
        object: ObjectId,
        kind_name: &TypeName,
        key: &str,
        value: &Value,
    ) -> Result<(Object, Annotation)> {
        let registry_kind = kind_of(&self.registry, kind_name)?;
        let holder = match registry_kind.per {
            Per::Person => Some(self.ctx.actor()),
            Per::Object => None,
        };
        let (object, kind) = self
            .annotation_target(object, kind_name, holder, AnnotationOp::Set)
            .await?;
        kind.check_key(key).map_err(StoreError::AnnotationRefused)?;
        let (value, references) = kind.check_value(value)?;
        let existing = sqlx::query(concat!(
            "SELECT ",
            annotation_columns!(),
            " FROM annotations a WHERE a.object_id = $1 AND a.kind = $2 AND a.holder IS NOT DISTINCT FROM $3 AND a.key = $4 FOR UPDATE"
        ))
        .bind(object.id.as_uuid())
        .bind(kind.name.as_str())
        .bind(holder.map(|h| h.as_uuid()))
        .bind(key)
        .fetch_optional(&mut *self.tx)
        .await?
        .map(|row| annotation(&row))
        .transpose()?;
        crate::notifications::check_annotation(
            &self.registry,
            &object,
            &kind.name,
            existing.as_ref().map(|e| &e.value),
            &value,
        )?;
        if let Some(existing) = &existing
            && existing.value == value
        {
            // Nothing changes, so nothing is recorded.
            self.seq = None;
            return Ok((object, existing.clone()));
        }
        // References already in the value were checked when it was set (decision 0027).
        let kept = existing
            .as_ref()
            .and_then(|e| kind.check_value(&e.value).ok())
            .map(|(_, refs)| refs)
            .unwrap_or_default();
        self.verify_references(&references, &kept).await?;
        let row = sqlx::query(concat!(
            "INSERT INTO annotations AS a (org_id, id, object_id, kind, holder, key, shared, value, version, set_at, set_by) ",
            "VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 1, $9, $10) ",
            "ON CONFLICT ON CONSTRAINT annotations_identity DO UPDATE ",
            "SET value = EXCLUDED.value, version = a.version + 1, set_at = EXCLUDED.set_at, set_by = EXCLUDED.set_by ",
            "RETURNING ",
            annotation_columns!()
        ))
        .bind(self.ctx.org().as_uuid())
        .bind(AnnotationId::generate().as_uuid())
        .bind(object.id.as_uuid())
        .bind(kind.name.as_str())
        .bind(holder.map(|h| h.as_uuid()))
        .bind(key)
        .bind(kind.shared)
        .bind(&value)
        .bind(self.now)
        .bind(self.ctx.actor().as_uuid())
        .fetch_one(&mut *self.tx)
        .await?;
        let set = annotation(&row)?;
        if let Some(at) = kind.due_at(&set.value) {
            // The app is called then, for this version; a later one queues its own call
            // (decision 0056).
            crate::jobs::enqueue(
                &mut self.tx,
                Some(self.ctx.org()),
                &crate::jobs::JobKind::Due {
                    annotation: set.id,
                    version: set.version,
                },
                at.max(self.now),
            )
            .await?;
        }
        self.record_annotation(
            Change {
                kind: "annotation_set",
                object: Some(&object),
                principal: None,
                reach: Reach::None,
                properties: None,
                // Ids and the kind, never the key or value, which may be content (decision 0009);
                // the value only for a kind that holds a decision and no content (decision 0066).
                details: if kind.audit {
                    json!({ "annotation": set.id, "kind": kind.name, "holder": holder, "value": set.value })
                } else {
                    json!({ "annotation": set.id, "kind": kind.name, "holder": holder })
                },
            },
            tag(&kind, set.id, holder),
        )
        .await?;
        self.after_set(&object, &kind.name, key, existing.as_ref(), &set)
            .await?;
        Ok((object, set))
    }

    /// What follows from setting some kinds of annotation, in the same transaction.
    async fn after_set(
        &mut self,
        object: &Object,
        kind: &TypeName,
        key: &str,
        existing: Option<&Annotation>,
        set: &Annotation,
    ) -> Result<()> {
        if *kind == scribant_model::builtin::mail_ticket() {
            // The issues it reports hold its report (decision 0106).
            self.follow_reports(object, key, existing.map(|e| &e.value), Some(&set.value))
                .await?;
        }
        if *kind == scribant_model::builtin::mail_released() {
            // Delivered now, as if it had just arrived (decision 0098).
            self.deliver_released(object).await?;
        }
        if *kind == scribant_model::builtin::mail_discarded() {
            // Deleted now, for everyone it reached (decision 0100).
            self.discard_held(object).await?;
        }
        Ok(())
    }

    /// Clears an annotation of `kind` on `object`: the actor's own when `holder` is `None`
    /// (or the object's, for a kind with one per object), or `holder`'s. See
    /// [`Store::clear_annotation`].
    pub(crate) async fn clear_annotation(
        &mut self,
        object: ObjectId,
        kind_name: &TypeName,
        key: &str,
        holder: Option<PrincipalId>,
    ) -> Result<(Object, Option<AnnotationId>)> {
        let registry_kind = kind_of(&self.registry, kind_name)?;
        let holder = match (registry_kind.per, holder) {
            (Per::Person, None) => Some(self.ctx.actor()),
            (Per::Person, Some(h)) => Some(h),
            (Per::Object, None) => None,
            (Per::Object, Some(_)) => {
                return Err(StoreError::AnnotationRefused(format!(
                    "`{}` annotations belong to the object, not to a person",
                    registry_kind.name
                )));
            }
        };
        let (object, kind) = self
            .annotation_target(object, kind_name, holder, AnnotationOp::Clear)
            .await?;
        if kind.name == scribant_model::builtin::mail_released() {
            return Err(StoreError::AnnotationRefused(
                "a release cannot be undone; delete the mail instead".into(),
            ));
        }
        if kind.name == scribant_model::builtin::mail_discarded() {
            return Err(StoreError::AnnotationRefused(
                "deleted mail cannot be brought back".into(),
            ));
        }
        if kind.name == scribant_model::builtin::mail_outgoing() {
            return Err(StoreError::AnnotationRefused(
                "what happened to mail sent outside is recorded by Scribant".into(),
            ));
        }
        if kind.name == scribant_model::builtin::mail_report() {
            return Err(StoreError::AnnotationRefused(
                "which tickets report an issue is kept by Scribant".into(),
            ));
        }
        kind.check_key(key).map_err(StoreError::AnnotationRefused)?;
        let cleared: Option<(Uuid, Value)> = sqlx::query(
            "DELETE FROM annotations WHERE object_id = $1 AND kind = $2 AND holder IS NOT DISTINCT FROM $3 AND key = $4 RETURNING id, value",
        )
        .bind(object.id.as_uuid())
        .bind(kind.name.as_str())
        .bind(holder.map(|h| h.as_uuid()))
        .bind(key)
        .fetch_optional(&mut *self.tx)
        .await?
        .map(|row| Ok::<_, StoreError>((row.try_get("id")?, row.try_get("value")?)))
        .transpose()?;
        let Some((id, value)) = cleared else {
            self.seq = None;
            return Ok((object, None));
        };
        let id = AnnotationId::from_uuid(id);
        self.record_annotation(
            Change {
                kind: "annotation_cleared",
                object: Some(&object),
                principal: None,
                reach: Reach::None,
                properties: None,
                details: json!({ "annotation": id, "kind": kind.name, "holder": holder }),
            },
            tag(&kind, id, holder),
        )
        .await?;
        if kind.name == scribant_model::builtin::mail_ticket() {
            self.follow_reports(&object, key, Some(&value), None)
                .await?;
        }
        Ok((object, Some(id)))
    }
}

impl Reader {
    /// The annotations on `objects` that the actor may see now: shared ones on objects they
    /// can view, and their own private ones there.
    ///
    /// # Errors
    /// If the database fails or a row cannot be read.
    pub async fn annotations_on(&mut self, objects: &[ObjectId]) -> Result<Vec<Annotation>> {
        if objects.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(concat!(
            "SELECT ",
            object_columns!(),
            " FROM objects WHERE id = ANY($1)"
        ))
        .bind(objects.iter().map(ObjectId::as_uuid).collect::<Vec<_>>())
        .fetch_all(&mut *self.tx)
        .await?;
        let candidates = rows
            .iter()
            .map(crate::rows::object)
            .collect::<Result<Vec<_>>>()?;
        let access = self.access_among(candidates).await?;
        let ids: Vec<Uuid> = access.keys().map(ObjectId::as_uuid).collect();
        let rows = sqlx::query(concat!(
            "SELECT ",
            annotation_columns!(),
            " FROM annotations a WHERE a.object_id = ANY($1) AND (a.shared OR a.holder = $2) ORDER BY a.object_id, a.id"
        ))
        .bind(ids)
        .bind(self.ctx.actor().as_uuid())
        .fetch_all(&mut *self.tx)
        .await?;
        let mut out = Vec::with_capacity(rows.len());
        for row in &rows {
            let found = annotation(row)?;
            let seen = access.get(&found.object).is_some_and(|(_, a)| {
                may_see_annotation(a, &self.authz.subject, found.shared, found.holder)
            });
            if seen {
                out.push(found);
            }
        }
        Ok(out)
    }
}

/// An annotation that has fallen due, and the app to call for it (decision 0056).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueAnnotation {
    /// The annotation, as it is now.
    pub annotation: Annotation,
    /// Its holder, for whom the app acts.
    pub holder: PrincipalId,
    /// The app that owns its kind.
    pub app: Namespace,
}

impl Store {
    /// The annotation a due job was queued for, if it is still as it was: the same version,
    /// of a kind its app still calls at a due time that has come. `None` if it has since
    /// been changed or cleared, which leaves nothing to do. Read as the platform, for the
    /// job; the app then acts for the holder, whose access the store checks as always.
    ///
    /// # Errors
    /// [`StoreError::JobNotDue`] if its time has not come; otherwise if the database fails.
    pub async fn due_annotation(
        &self,
        org: OrgId,
        id: AnnotationId,
        version: u64,
    ) -> Result<Option<DueAnnotation>> {
        let mut tx = self.begin(org).await?;
        let now = self.now();
        let registry = Self::load_registry(&mut tx).await?;
        let row = sqlx::query(concat!(
            "SELECT ",
            annotation_columns!(),
            " FROM annotations a WHERE a.id = $1"
        ))
        .bind(id.as_uuid())
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        let Some(annotation) = row.map(|r| annotation(&r)).transpose()? else {
            return Ok(None);
        };
        if annotation.version != version {
            return Ok(None);
        }
        let Some(kind) = registry.kind(&annotation.kind) else {
            return Ok(None);
        };
        let (Some(app), Some(holder), Some(at)) = (
            kind.app.clone(),
            annotation.holder,
            kind.due_at(&annotation.value),
        ) else {
            return Ok(None);
        };
        if at > now {
            return Err(StoreError::JobNotDue);
        }
        Ok(Some(DueAnnotation {
            annotation,
            holder,
            app,
        }))
    }

    /// Sets the actor's annotation of `kind` on `object` to `value`; for a kind with one per
    /// object, the object's annotation (spec 8.1, decision 0028). Setting it again replaces
    /// the value; setting the same value changes nothing.
    ///
    /// # Errors
    /// If the object does not exist or the actor cannot see it (`NotFound`), may not
    /// (`Forbidden`), the object is not live, or the kind, key or value is refused.
    #[tracing::instrument(skip(self, value), fields(org = %ctx.org()))]
    pub async fn annotate(
        &self,
        ctx: &PermissionContext,
        object: ObjectId,
        kind: &TypeName,
        key: &str,
        value: &Value,
    ) -> Result<Annotation> {
        let mut write = self.write(ctx).await?;
        let (_, annotation) = write.annotate(object, kind, key, value).await?;
        write.commit().await?;
        Ok(annotation)
    }

    /// Clears an annotation: the actor's own when `holder` is `None` (or the object's, for a
    /// kind with one per object), or someone else's shared one, which needs `manage`. Clearing
    /// one that does not exist changes nothing. Returns the cleared annotation's id.
    ///
    /// # Errors
    /// As [`Store::annotate`].
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn clear_annotation(
        &self,
        ctx: &PermissionContext,
        object: ObjectId,
        kind: &TypeName,
        key: &str,
        holder: Option<PrincipalId>,
    ) -> Result<Option<AnnotationId>> {
        let mut write = self.write(ctx).await?;
        let (_, cleared) = write.clear_annotation(object, kind, key, holder).await?;
        write.commit().await?;
        Ok(cleared)
    }

    /// The annotations on each of `objects` the actor may see: shared ones, and their own
    /// private ones. Objects they cannot view are passed over, saying nothing of them. For a
    /// page of objects fetched at once, such as older messages (decision 0054).
    ///
    /// # Errors
    /// If the database fails.
    pub async fn annotations_on_all(
        &self,
        ctx: &PermissionContext,
        objects: &[ObjectId],
    ) -> Result<Vec<Annotation>> {
        let mut reader = self.reader(ctx).await?;
        let viewable: Vec<ObjectId> = reader.viewable(objects).await?.into_iter().collect();
        let found = reader.annotations_on(&viewable).await?;
        reader.finish().await?;
        Ok(found)
    }

    /// Everything below each of `containers` that the actor can view, live or in the trash,
    /// at any depth: a page of messages read back with their replies (decision 0054).
    ///
    /// # Errors
    /// If the database fails.
    pub async fn below_all(
        &self,
        ctx: &PermissionContext,
        containers: &[ObjectId],
    ) -> Result<Vec<Object>> {
        let scopes: Vec<Scope> = containers.iter().copied().map(Scope::Container).collect();
        let mut reader = self.reader(ctx).await?;
        let mut found = reader.viewable_in(&scopes).await?;
        reader.finish().await?;
        found.retain(|o| !containers.contains(&o.id));
        Ok(found)
    }

    /// The annotations on `object` the actor may see: shared ones, and their own private ones.
    ///
    /// # Errors
    /// If the object does not exist or the actor cannot see it.
    pub async fn annotations(
        &self,
        ctx: &PermissionContext,
        object: ObjectId,
    ) -> Result<Vec<Annotation>> {
        let mut reader = self.reader(ctx).await?;
        if !reader.viewable(&[object]).await?.contains(&object) {
            return Err(StoreError::NotFound(object));
        }
        let found = reader.annotations_on(&[object]).await?;
        reader.finish().await?;
        Ok(found)
    }
}
