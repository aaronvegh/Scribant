//! Objects in the containment tree: create, read, update, move, trash and restore (spec 4.2 to
//! 4.7).

use std::collections::BTreeSet;
use std::sync::Arc;

use scribant_authz::{CoreVerb, can_create};
use scribant_model::schema::FieldKind;
use scribant_model::{
    MAX_ANCESTORS, Object, ObjectId, PrincipalId, Reference, State, TypeDecl, TypeName, TypeRef,
    TypeRegistry, Versioned, builtin, validate_body,
};
use serde_json::{Map, Value, json};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use crate::Store;
use crate::access::{self, Authz};
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::field_grants;
use crate::journal::Reach;
use crate::notifications::Trigger;
use crate::rows::{self, object_columns};
use crate::write::{Write, body_property};

/// The type of file objects. File references must point at one; the type arrives with the Files
/// app.
const FILE_TYPE: &str = "coldline.files.file";

/// One change in an object's history: its version, who made it and when, and what changed.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryEntry {
    /// The version it made.
    pub version: u64,
    /// When.
    pub at: time::OffsetDateTime,
    /// Who.
    pub by: PrincipalId,
    /// What kind of change: `create`, `update`, `transition`, `trash` and so on.
    pub change: String,
    /// What it changed, as JSON.
    pub changes: Value,
}

/// What a caller supplies to create an object. The server sets everything else (spec 4.2).
#[derive(Debug, Clone)]
pub struct NewObject {
    /// The type, created at its latest version.
    pub type_name: TypeName,
    /// The container it goes in.
    pub parent: ObjectId,
    /// Its id, chosen by the client so that offline creates work (spec 5.7, decision 0010);
    /// generated here when `None`.
    pub id: Option<ObjectId>,
    /// The content.
    pub body: Value,
    /// The accountable person; the creator when `None`.
    pub owner: Option<PrincipalId>,
    /// Whether grants flow down from the parent. Only containers may set this to false.
    pub inherits: bool,
    /// Whether what flows down is capped at Commenter (decision 0052). Only an inheriting
    /// container may be capped.
    pub inherits_capped: bool,
    /// A label such as Internal or Confidential.
    pub classification: Option<String>,
    /// A retention policy set on the object itself.
    pub retention_class: Option<String>,
}

impl NewObject {
    /// A new object of `type_name` in `parent`, with the defaults for everything else.
    #[must_use]
    pub fn new(type_name: TypeName, parent: ObjectId, body: Value) -> Self {
        Self {
            type_name,
            parent,
            id: None,
            body,
            owner: None,
            inherits: true,
            inherits_capped: false,
            classification: None,
            retention_class: None,
        }
    }
}

/// Only a container may stop or cap what it inherits, and only an inheriting one caps it
/// (spec 4.2, decision 0052).
fn check_inheritance(new: &NewObject, decl: &TypeDecl) -> Result<()> {
    if (!new.inherits || new.inherits_capped) && !decl.is_container() {
        return Err(StoreError::InheritsOnNonContainer);
    }
    if new.inherits_capped && !new.inherits {
        return Err(StoreError::CappedWithoutInheriting);
    }
    Ok(())
}

/// The entries a new object has from its parent's boundary: none if it stops inheriting, all
/// of them capped if it caps what it inherits (decision 0052).
fn inherited(
    new: &NewObject,
    parent_entries: Vec<scribant_authz::Entry>,
) -> Vec<scribant_authz::Entry> {
    if !new.inherits {
        return Vec::new();
    }
    parent_entries
        .into_iter()
        .map(|mut e| {
            e.capped |= new.inherits_capped;
            e
        })
        .collect()
}

pub(crate) fn version_param(version: u64) -> Result<i64> {
    i64::try_from(version).map_err(|_| StoreError::Corrupt("version out of range".into()))
}

/// Inserts a new object. `acl_root` is its nearest access boundary: itself for the root and
/// for a container that does not inherit, otherwise its parent's (spec 4.14).
pub(crate) async fn insert(
    tx: &mut Transaction<'_, Postgres>,
    o: &Object,
    acl_root: ObjectId,
) -> Result<()> {
    let path: Vec<Uuid> = o.path.iter().map(ObjectId::as_uuid).collect();
    sqlx::query(
        "INSERT INTO objects (id, org_id, type_name, type_version, parent_id, path, version, created_at, created_by, modified_at, \
         modified_by, owner, inherits, inherits_capped, retention_class, classification, state, lifecycle_state, legal_hold, body, is_boundary, acl_root) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22)",
    )
    .bind(o.id.as_uuid())
    .bind(o.org.as_uuid())
    .bind(o.type_ref.name.as_str())
    .bind(i32::try_from(o.type_ref.version).map_err(|_| StoreError::Corrupt("type version out of range".into()))?)
    .bind(o.parent.map(|p| p.as_uuid()))
    .bind(path)
    .bind(version_param(o.version)?)
    .bind(o.created_at)
    .bind(o.created_by.as_uuid())
    .bind(o.modified_at)
    .bind(o.modified_by.as_uuid())
    .bind(o.owner.as_uuid())
    .bind(o.inherits)
    .bind(o.inherits_capped)
    .bind(&o.retention_class)
    .bind(&o.classification)
    .bind(o.state.as_str())
    .bind(&o.lifecycle_state)
    .bind(o.legal_hold)
    .bind(&o.body)
    .bind(acl_root == o.id)
    .bind(acl_root.as_uuid())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(crate) async fn fetch(tx: &mut Transaction<'_, Postgres>, id: ObjectId) -> Result<Object> {
    let row = sqlx::query(concat!(
        "SELECT ",
        object_columns!(),
        " FROM objects WHERE id = $1"
    ))
    .bind(id.as_uuid())
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(StoreError::NotFound(id))?;
    rows::object(&row)
}

/// Which way a page of children runs from its cursor.
#[derive(Debug, Clone, Copy)]
enum Towards {
    /// Newer than the id, oldest first; from the oldest if none.
    Newer(Option<ObjectId>),
    /// Older than the id, newest first; from the newest if none.
    Older(Option<ObjectId>),
}

/// The ancestors `object` would have below `target`, if its deepest descendant, which keeps
/// its distance below the moved object, would stay within the depth limit (spec 4.3).
async fn path_after_move(
    tx: &mut Transaction<'_, Postgres>,
    object: &Object,
    target: &Object,
) -> Result<Vec<ObjectId>> {
    let deepest: i32 = sqlx::query("SELECT COALESCE(max(cardinality(path)), 0) AS deepest FROM objects WHERE id IN (SELECT object_id FROM object_ancestors WHERE ancestor_id = $1)")
        .bind(object.id.as_uuid())
        .fetch_one(&mut **tx)
        .await?
        .try_get("deepest")?;
    let below = usize::try_from(deepest)
        .unwrap_or(0)
        .saturating_sub(object.depth());
    let mut new_path = target.path.clone();
    new_path.push(target.id);
    if new_path.len() + below > MAX_ANCESTORS {
        return Err(StoreError::TooDeep {
            depth: new_path.len() + below,
            limit: MAX_ANCESTORS,
        });
    }
    Ok(new_path)
}

pub(crate) fn decl_of(registry: &TypeRegistry, type_ref: &TypeRef) -> Result<Arc<TypeDecl>> {
    registry
        .get(type_ref)
        .cloned()
        .ok_or_else(|| StoreError::Corrupt(format!("object of unregistered type {type_ref}")))
}

pub(crate) fn require_live(o: &Object) -> Result<()> {
    if o.state == State::Live {
        Ok(())
    } else {
        Err(StoreError::NotLive {
            id: o.id,
            state: o.state,
        })
    }
}

/// Copies the fields declared `column = true` into `object_fields` (spec 4.6, 6.3).
pub(crate) async fn write_fields(
    tx: &mut Transaction<'_, Postgres>,
    decl: &TypeDecl,
    o: &Object,
) -> Result<()> {
    sqlx::query("DELETE FROM object_fields WHERE object_id = $1")
        .bind(o.id.as_uuid())
        .execute(&mut **tx)
        .await?;
    for (name, field) in decl.fields.iter().filter(|(_, f)| f.column) {
        let Some(value) = o.body.get(name.as_str()).filter(|v| !v.is_null()) else {
            continue;
        };
        let as_text = || value.as_str().map(str::to_owned);
        let (mut text, mut number, mut boolean, mut date, mut time, mut reference) =
            (None, None, None, None, None, None);
        match &field.kind {
            FieldKind::Text { .. } | FieldKind::Enum { .. } => text = as_text(),
            FieldKind::Integer { .. } | FieldKind::Duration { .. } => {
                number = Some(value.to_string());
            }
            FieldKind::Decimal { .. } => number = as_text(),
            FieldKind::Boolean => boolean = value.as_bool(),
            FieldKind::Date => date = as_text(),
            FieldKind::DateTime => time = as_text(),
            FieldKind::Ref { .. } | FieldKind::Principal | FieldKind::File => reference = as_text(),
            FieldKind::Markdown { .. }
            | FieldKind::RichText { .. }
            | FieldKind::Tags { .. }
            | FieldKind::List { .. }
            | FieldKind::Record { .. } => {
                return Err(StoreError::Corrupt(format!(
                    "field `{name}` cannot be a column"
                )));
            }
        }
        sqlx::query(
            "INSERT INTO object_fields (org_id, object_id, field, text_value, number, bool_value, date_value, time_value, ref_value) \
             VALUES ($1, $2, $3, $4, $5::numeric, $6, $7::date, $8::timestamptz, $9::uuid)",
        )
        .bind(o.org.as_uuid())
        .bind(o.id.as_uuid())
        .bind(name.as_str())
        .bind(text)
        .bind(number)
        .bind(boolean)
        .bind(date)
        .bind(time)
        .bind(reference)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// Adds a history entry, as the type's `versioned` capability asks (spec 4.4, 4.6).
/// For a numbered type, sets its next number among its siblings in `body`, such as an
/// issue's (decision 0104).
async fn number(
    tx: &mut Transaction<'static, Postgres>,
    decl: &TypeDecl,
    parent: ObjectId,
    body: &mut serde_json::Value,
) -> Result<()> {
    if let Some(field) = &decl.capabilities.numbered {
        let next = next_number(tx, parent, &decl.type_ref.name, field).await?;
        if let Some(body) = body.as_object_mut() {
            body.insert(field.to_string(), json!(next));
        }
    }
    Ok(())
}

/// One more than the highest `field` among `parent`'s children of `type_name`, trashed ones
/// included, so a number is never given twice (decision 0104). The lock on the parent holds
/// until the transaction ends, so two makers never take the same one.
async fn next_number(
    tx: &mut Transaction<'static, Postgres>,
    parent: ObjectId,
    type_name: &TypeName,
    field: &scribant_model::FieldName,
) -> Result<i64> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("number:{parent}"))
        .execute(&mut **tx)
        .await?;
    let highest: Option<i64> = sqlx::query_scalar(
        "SELECT max((body->>$3)::bigint) FROM objects WHERE parent_id = $1 AND type_name = $2",
    )
    .bind(parent.as_uuid())
    .bind(type_name.as_str())
    .bind(field.as_str())
    .fetch_one(&mut **tx)
    .await?;
    Ok(highest.unwrap_or(0).saturating_add(1))
}

pub(crate) async fn record_history(
    tx: &mut Transaction<'_, Postgres>,
    decl: &TypeDecl,
    o: &Object,
    change: &str,
    changes: Value,
) -> Result<()> {
    let snapshot = match decl.capabilities.versioned {
        Versioned::None => return Ok(()),
        Versioned::Edits => None,
        Versioned::Full => {
            Some(serde_json::to_value(o).map_err(|e| StoreError::Corrupt(e.to_string()))?)
        }
    };
    sqlx::query("INSERT INTO object_versions (org_id, object_id, version, at, by, change, changes, snapshot) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)")
        .bind(o.org.as_uuid())
        .bind(o.id.as_uuid())
        .bind(version_param(o.version)?)
        .bind(o.modified_at)
        .bind(o.modified_by.as_uuid())
        .bind(change)
        .bind(changes)
        .bind(snapshot)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// The top-level fields that differ, as `{"field": {"old": ..., "new": ...}}`.
pub(crate) fn diff(old: &Value, new: &Value) -> Value {
    let empty = Map::new();
    let (old, new) = (
        old.as_object().unwrap_or(&empty),
        new.as_object().unwrap_or(&empty),
    );
    let keys: BTreeSet<&String> = old.keys().chain(new.keys()).collect();
    let changes: Map<String, Value> = keys
        .into_iter()
        .filter(|k| old.get(*k) != new.get(*k))
        .map(|k| (k.clone(), json!({ "old": old.get(k), "new": new.get(k) })))
        .collect();
    Value::Object(changes)
}

/// Applies a patch to a body: each field in `patch` is set, or removed when it is null
/// (spec 5.7).
/// Refuses a body or patch that sets a system field: only the platform writes those
/// (decision 0031).
fn refuse_system_fields(decl: &TypeDecl, body: &Map<String, Value>) -> Result<()> {
    match decl.system_field_in(body) {
        Some(field) => Err(StoreError::Body(scribant_model::BodyErrors(vec![
            scribant_model::FieldError {
                path: field.to_string(),
                message: "is set by the platform, not by clients".into(),
            },
        ]))),
        None => Ok(()),
    }
}

pub(crate) fn patched(body: &Value, patch: &Map<String, Value>) -> Value {
    let mut fields = body.as_object().cloned().unwrap_or_default();
    for (name, value) in patch {
        if value.is_null() {
            fields.remove(name);
        } else {
            fields.insert(name.clone(), value.clone());
        }
    }
    Value::Object(fields)
}

/// The people and groups mentioned in `now` and not in `before`. `@here` and `@channel` are
/// notified by the apps whose conversations they name (decision 0033).
pub(crate) fn mentioned(
    now: &[scribant_model::rich_text::Mentioned],
    before: &[scribant_model::rich_text::Mentioned],
) -> Vec<PrincipalId> {
    now.iter()
        .filter(|m| !before.contains(m))
        .filter_map(|m| match m {
            scribant_model::rich_text::Mentioned::Principal(id) => Some(*id),
            _ => None,
        })
        .collect()
}

impl Write {
    /// Checks that each reference in a body points at something suitable in this org, which
    /// the actor may see (spec 4.5). A reference to an object the actor cannot see is refused
    /// exactly as one to an object that does not exist, without naming its type, so that ids
    /// reveal nothing (spec 4.14, decision 0027).
    ///
    /// References in `kept`, the body before an edit, were checked when written. They must
    /// still exist and be of a suitable type, but the actor need not still see them: someone
    /// who lost sight of a linked object can still edit the rest of the body.
    pub(crate) async fn verify_references(
        &mut self,
        references: &[Reference],
        kept: &[Reference],
    ) -> Result<()> {
        for reference in references {
            let (path, id, allowed): (&str, ObjectId, Option<&BTreeSet<TypeName>>) = match reference
            {
                Reference::Object { path, id, to } => (path, *id, Some(to)),
                Reference::File { path, id } => (path, *id, None),
                Reference::Principal { path, id, contacts } => {
                    let message = match crate::people::kind_of(&mut self.tx, *id).await?.as_deref()
                    {
                        None => format!("no principal {id} in this org"),
                        // An external contact only receives mail it is addressed in, so only a
                        // field that declares `contacts` may name one (spec 4.8).
                        Some("contact") if !contacts => format!(
                            "{id} is an external contact, which this field cannot name; only \
                             people and groups"
                        ),
                        Some(_) => continue,
                    };
                    return Err(StoreError::Reference {
                        path: path.clone(),
                        message,
                    });
                }
            };
            let missing = || StoreError::Reference {
                path: path.to_owned(),
                message: format!("no object {id} in this org"),
            };
            let target = match fetch(&mut self.tx, id).await {
                Ok(target) => target,
                Err(StoreError::NotFound(_)) => return Err(missing()),
                Err(other) => return Err(other),
            };
            let already = kept.iter().any(|k| match (k, reference) {
                (Reference::Object { id: a, .. }, Reference::Object { .. })
                | (Reference::File { id: a, .. }, Reference::File { .. }) => *a == id,
                _ => false,
            });
            if !already {
                let decl = decl_of(&self.registry, &target.type_ref)?;
                let access = self.authz.access_on(&mut self.tx, &target, &decl).await?;
                if !access.allows_core(CoreVerb::View) {
                    return Err(missing());
                }
            }
            let found = target.type_ref.name.as_str();
            let ok = match allowed {
                Some(to) => to.is_empty() || to.iter().any(|t| t.as_str() == found),
                None => found == FILE_TYPE,
            };
            if !ok {
                let expected = allowed.map_or_else(
                    || format!("`{FILE_TYPE}`"),
                    |to| {
                        to.iter()
                            .map(|t| format!("`{t}`"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    },
                );
                return Err(StoreError::Reference {
                    path: path.to_owned(),
                    message: format!("points at a `{found}`; it must be one of {expected}"),
                });
            }
        }
        Ok(())
    }
}

impl Write {
    /// The id for a new object: the client's, if it is a `UUIDv7` not yet used in the org
    /// (decision 0010), or else a new one. Only this org's objects are visible here, so an id
    /// another org uses is neither refused nor revealed.
    async fn choose_id(&mut self, wanted: Option<ObjectId>) -> Result<ObjectId> {
        let Some(id) = wanted else {
            return Ok(ObjectId::generate());
        };
        if !id.is_v7() {
            return Err(StoreError::BadObjectId(id));
        }
        let taken = sqlx::query("SELECT 1 AS x FROM objects WHERE id = $1")
            .bind(id.as_uuid())
            .fetch_optional(&mut *self.tx)
            .await?
            .is_some();
        if taken {
            return Err(StoreError::BadObjectId(id));
        }
        Ok(id)
    }

    /// The parent of a new object of `decl`, if the actor may create it there: the parent, and
    /// the entries at its boundary that name the actor.
    async fn creatable_in(
        &mut self,
        new: &NewObject,
        decl: &TypeDecl,
    ) -> Result<(Object, Vec<scribant_authz::Entry>)> {
        self.authz.require_writer(decl)?;
        let parent = fetch(&mut self.tx, new.parent).await?;
        let parent_decl = decl_of(&self.registry, &parent.type_ref)?;
        let parent_entries = self.authz.entries(&mut self.tx, parent.id).await?;
        if !can_create(
            &self.authz.catalog,
            &self.authz.subject,
            self.authz.target(&parent, &parent_decl),
            &parent_entries,
            decl,
            self.authz.policy,
            self.now,
        ) {
            let parent_access = self.authz.decide(&parent, &parent_decl, &parent_entries);
            return Err(access::denied(
                &parent_access,
                parent.id,
                &format!("create a `{}` here", new.type_name),
            ));
        }
        require_live(&parent)?;
        if !TypeRegistry::can_contain(&parent_decl, decl) {
            return Err(StoreError::ParentRefused {
                parent: parent.type_ref,
                child: new.type_name.clone(),
            });
        }
        Ok((parent, parent_entries))
    }

    /// Checks the actor may create `new` where it says, without creating it.
    pub(crate) async fn check_creatable(&mut self, new: &NewObject, decl: &TypeDecl) -> Result<()> {
        self.creatable_in(new, decl).await.map(|_| ())
    }

    /// Creates an object. See [`Store::create`]. A client or app may not set system fields,
    /// so a type with a required one, such as a file, is never created this way (decision
    /// 0031).
    pub(crate) async fn create(&mut self, new: NewObject) -> Result<Object> {
        let decl = self
            .registry
            .latest(&new.type_name)
            .cloned()
            .ok_or_else(|| StoreError::UnknownType(new.type_name.to_string()))?;
        if let Some(body) = new.body.as_object() {
            refuse_system_fields(&decl, body)?;
        }
        self.create_as_platform(new).await
    }

    /// Creates an object, system fields included, after the same checks as any other create.
    /// For the platform's own services, such as the file service (decision 0031).
    pub(crate) async fn create_as_platform(&mut self, mut new: NewObject) -> Result<Object> {
        let decl = self
            .registry
            .latest(&new.type_name)
            .cloned()
            .ok_or_else(|| StoreError::UnknownType(new.type_name.to_string()))?;
        let (parent, parent_entries) = self.creatable_in(&new, &decl).await?;
        number(&mut self.tx, &decl, parent.id, &mut new.body).await?;
        let mut path = parent.path.clone();
        path.push(parent.id);
        if path.len() > MAX_ANCESTORS {
            return Err(StoreError::TooDeep {
                depth: path.len(),
                limit: MAX_ANCESTORS,
            });
        }
        check_inheritance(&new, &decl)?;
        let parent_entries = inherited(&new, parent_entries);
        let owner = new.owner.unwrap_or(self.ctx.actor());
        crate::people::require_active_user(&mut self.tx, owner).await?;
        let valid = validate_body(&decl, &new.body)?;
        self.verify_references(&valid.references, &[]).await?;
        let field_rows =
            field_grants::split(&mut self.tx, field_grants::rows_of(&decl, &valid.body)?).await?;
        let files = crate::attachments::body_files(&valid.references);

        let id = self.choose_id(new.id).await?;
        // A container that stops or caps what it inherits is a boundary of its own.
        let acl_root = if new.inherits && !new.inherits_capped {
            access::acl_root_of(&mut self.tx, parent.id).await?
        } else {
            id
        };
        let object = Object {
            id,
            org: self.ctx.org(),
            type_ref: decl.type_ref.clone(),
            parent: Some(parent.id),
            path,
            version: 1,
            created_at: self.now,
            created_by: self.ctx.actor(),
            modified_at: self.now,
            modified_by: self.ctx.actor(),
            owner,
            inherits: new.inherits,
            inherits_capped: new.inherits_capped,
            retention_class: new.retention_class,
            classification: new.classification,
            state: State::Live,
            trash: None,
            lifecycle_state: decl.lifecycle.as_ref().map(|l| l.initial.clone()),
            legal_hold: false,
            body: field_grants::stored_body(&decl, &valid.body),
        };
        insert(&mut self.tx, &object, acl_root).await?;
        self.after_insert(&decl, &object).await?;
        write_fields(&mut self.tx, &decl, &object).await?;
        // The people the body names in granting fields are granted their roles by the
        // creator, who needs to be allowed to (spec 4.12, decision 0030).
        let writer = self.authz.decide(&object, &decl, &parent_entries);
        let changed = field_grants::apply(
            &mut self.tx,
            &self.ctx,
            self.now,
            &self.authz,
            &writer,
            &object,
            &decl,
            &field_grants::Split::default(),
            &field_rows,
        )
        .await?;
        // The files its body names are attached to it, so its readers can open them
        // (decision 0076).
        self.attach_body_files(id, &decl, &valid.body, &BTreeSet::new(), &files)
            .await?;
        record_history(
            &mut self.tx,
            &decl,
            &object,
            "create",
            json!({ "body": { "new": object.body } }),
        )
        .await?;
        let mut details = json!({ "type": object.type_ref, "parent": parent.id });
        changed.record(&mut details);
        self.object_change_granting("create", &object, &changed, Vec::new(), details)
            .await?;
        // An open space: one in the root that inherits (decision 0061).
        if object.type_ref.name == builtin::space() && parent.parent.is_none() && object.inherits {
            self.open_space(&object).await?;
        }
        // Mail to outside addresses is checked and queued with the item (decision 0099).
        self.send_outside(&object, &valid.body).await?;
        // After the object's own event, so that it reaches its readers first (decision 0033).
        self.notify(&object, &mentioned(&valid.mentions, &[]), &Trigger::Mention)
            .await?;
        self.shown(object).await
    }

    /// What a new object needs beside its row: the entries of a capped container, and the
    /// empty content of a collaborative document (decision 0107).
    async fn after_insert(&mut self, decl: &TypeDecl, object: &Object) -> Result<()> {
        if object.inherits_capped {
            // Its entries: what it inherits, capped (decision 0052).
            access::refresh_boundaries(&mut self.tx, object.id).await?;
        }
        if decl.capabilities.collaborative {
            crate::documents::begin(&mut self.tx, object).await?;
        }
        Ok(())
    }

    /// `object` as the actor may see it: with what they may see of its hidden fields.
    pub(crate) async fn shown(&mut self, object: Object) -> Result<Object> {
        let mut one = [object];
        field_grants::show_hidden(&mut self.tx, &self.registry, &self.authz, &mut one).await?;
        let [object] = one;
        Ok(object)
    }

    /// Updates fields of an object's body. See [`Store::update`]. A client or app may not
    /// change system fields (decision 0031).
    pub(crate) async fn update(
        &mut self,
        id: ObjectId,
        base: u64,
        patch: &Map<String, Value>,
    ) -> Result<Object> {
        let object = fetch(&mut self.tx, id).await?;
        let decl = decl_of(&self.registry, &object.type_ref)?;
        refuse_system_fields(&decl, patch)?;
        self.update_as_platform(id, base, patch).await
    }

    /// Updates fields of an object's body, system fields included, after the same checks as
    /// any other update. For the platform's own services (decision 0031).
    pub(crate) async fn update_as_platform(
        &mut self,
        id: ObjectId,
        base: u64,
        patch: &Map<String, Value>,
    ) -> Result<Object> {
        let mut object = fetch(&mut self.tx, id).await?;
        let decl = decl_of(&self.registry, &object.type_ref)?;
        let access = self
            .authz
            .require(&mut self.tx, &object, &decl, CoreVerb::Edit)
            .await?;
        crate::mail::refuse_if_mailbox(&object)?;
        crate::library::refuse_if_my_files(&object)?;
        require_live(&object)?;
        let touched: Vec<String> = patch.keys().map(|f| body_property(f)).collect();
        self.check_base(&object, base, &touched, access.allows_core(CoreVerb::View))
            .await?;
        // Only someone who sees a hidden field whole may change it, so nobody replaces what
        // they cannot see (decision 0030).
        if let Some(hidden) = patch.keys().find(|f| {
            decl.fields
                .iter()
                .any(|(name, field)| field.is_hidden() && name.as_str() == f.as_str())
        }) && !field_grants::may_change_hidden(&self.authz, &object, &decl)
        {
            return Err(StoreError::Forbidden {
                action: format!("change `{hidden}`"),
                object: Some(id),
            });
        }
        let whole = field_grants::whole_body(&mut self.tx, &object, &decl).await?;
        let valid = validate_body(&decl, &patched(&whole, patch))?;
        // A body stored under an older version of its type may no longer validate; then every
        // reference counts as new.
        let (kept, mentioned_before) = validate_body(&decl, &whole)
            .map(|before| (before.references, before.mentions))
            .unwrap_or_default();
        self.verify_references(&valid.references, &kept).await?;
        let before_rows = field_grants::stored(&mut self.tx, id).await?;
        let after_rows =
            field_grants::split(&mut self.tx, field_grants::rows_of(&decl, &valid.body)?).await?;
        let new_body = field_grants::stored_body(&decl, &valid.body);
        let changes = diff(&object.body, &new_body);
        let mut fields: Vec<String> = changes
            .as_object()
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        // A hidden field changed only in its rows; it still counts as changed, by name.
        for (name, field) in &decl.fields {
            let name = name.to_string();
            if field.is_hidden() && whole.get(&name) != valid.body.get(&name) {
                fields.push(name);
            }
        }
        if fields.is_empty() && before_rows == after_rows {
            return self.shown(object).await;
        }
        // Events and the audit log name the fields that changed, never their content
        // (decision 0009).
        let granted = field_grants::apply(
            &mut self.tx,
            &self.ctx,
            self.now,
            &self.authz,
            &access,
            &object,
            &decl,
            &before_rows,
            &after_rows,
        )
        .await?;
        object.body = new_body;
        object.version += 1;
        object.modified_at = self.now;
        object.modified_by = self.ctx.actor();
        sqlx::query("UPDATE objects SET body = $2, version = $3, modified_at = $4, modified_by = $5 WHERE id = $1")
            .bind(id.as_uuid())
            .bind(&object.body)
            .bind(version_param(object.version)?)
            .bind(self.now)
            .bind(self.ctx.actor().as_uuid())
            .execute(&mut *self.tx)
            .await?;
        write_fields(&mut self.tx, &decl, &object).await?;
        // What it attaches follows the files its body names (decision 0076).
        self.attach_body_files(
            id,
            &decl,
            &object.body,
            &crate::attachments::body_files(&kept),
            &crate::attachments::body_files(&valid.references),
        )
        .await?;
        record_history(&mut self.tx, &decl, &object, "update", changes).await?;
        let properties = fields.iter().map(|f| body_property(f)).collect();
        let mut details = json!({ "fields": fields });
        granted.record(&mut details);
        self.object_change_granting("update", &object, &granted, properties, details)
            .await?;
        // Only those mentioned anew are notified (decision 0033).
        self.notify(
            &object,
            &mentioned(&valid.mentions, &mentioned_before),
            &Trigger::Mention,
        )
        .await?;
        self.shown(object).await
    }

    /// Gives an object that only the platform names, the org root or its home's space, a new
    /// name. The caller has checked that the actor may: no grant reaches the org root
    /// (decision 0008).
    pub(crate) async fn rename_as_platform(
        &mut self,
        mut object: Object,
        name: &str,
    ) -> Result<()> {
        let decl = decl_of(&self.registry, &object.type_ref)?;
        let mut patch = Map::new();
        patch.insert("name".to_owned(), json!(name));
        let body = validate_body(&decl, &patched(&object.body, &patch))?.body;
        let changes = diff(&object.body, &body);
        object.body = body;
        object.version += 1;
        object.modified_at = self.now;
        object.modified_by = self.ctx.actor();
        sqlx::query("UPDATE objects SET body = $2, version = $3, modified_at = $4, modified_by = $5 WHERE id = $1")
            .bind(object.id.as_uuid())
            .bind(&object.body)
            .bind(version_param(object.version)?)
            .bind(self.now)
            .bind(self.ctx.actor().as_uuid())
            .execute(&mut *self.tx)
            .await?;
        write_fields(&mut self.tx, &decl, &object).await?;
        record_history(&mut self.tx, &decl, &object, "update", changes).await?;
        self.object_change(
            "update",
            &object,
            crate::journal::Reach::None,
            vec![body_property("name")],
            json!({ "fields": ["name"] }),
        )
        .await?;
        Ok(())
    }

    /// Moves an object and its subtree. See [`Store::move_object`].
    pub(crate) async fn move_object(
        &mut self,
        id: ObjectId,
        base: u64,
        new_parent: ObjectId,
    ) -> Result<Object> {
        let mut object = fetch(&mut self.tx, id).await?;
        let decl = decl_of(&self.registry, &object.type_ref)?;
        let access = self
            .authz
            .require(&mut self.tx, &object, &decl, CoreVerb::Delete)
            .await?;
        crate::home::refuse_if_home(&mut self.tx, id).await?;
        crate::mail::refuse_if_mailbox(&object)?;
        crate::library::refuse_if_my_files(&object)?;
        crate::templates::refuse_if_templates(&object)?;
        let old_parent = object.parent.ok_or(StoreError::Root)?;
        require_live(&object)?;
        self.check_base(
            &object,
            base,
            &["parent".to_owned()],
            access.allows_core(CoreVerb::View),
        )
        .await?;
        if old_parent == new_parent {
            return Ok(object);
        }
        let target = fetch(&mut self.tx, new_parent).await?;
        let target_decl = decl_of(&self.registry, &target.type_ref)?;
        let target_entries = self.authz.entries(&mut self.tx, target.id).await?;
        if !can_create(
            &self.authz.catalog,
            &self.authz.subject,
            self.authz.target(&target, &target_decl),
            &target_entries,
            &decl,
            self.authz.policy,
            self.now,
        ) {
            let target_access = self.authz.decide(&target, &target_decl, &target_entries);
            return Err(access::denied(
                &target_access,
                target.id,
                CoreVerb::CreateChild.as_str(),
            ));
        }
        if target.id == id || target.path.contains(&id) {
            return Err(StoreError::Cycle(id));
        }
        require_live(&target)?;
        if !TypeRegistry::can_contain(&target_decl, &decl) {
            return Err(StoreError::ParentRefused {
                parent: target.type_ref,
                child: object.type_ref.name,
            });
        }

        let new_path = path_after_move(&mut self.tx, &object, &target).await?;
        let old_depth = object.depth();
        object.parent = Some(new_parent);
        object.path.clone_from(&new_path);
        object.version += 1;
        object.modified_at = self.now;
        object.modified_by = self.ctx.actor();
        let new_path_ids: Vec<Uuid> = new_path.iter().map(ObjectId::as_uuid).collect();
        sqlx::query("UPDATE objects SET parent_id = $2, path = $3, version = $4, modified_at = $5, modified_by = $6 WHERE id = $1")
            .bind(id.as_uuid())
            .bind(new_parent.as_uuid())
            .bind(&new_path_ids)
            .bind(version_param(object.version)?)
            .bind(self.now)
            .bind(self.ctx.actor().as_uuid())
            .execute(&mut *self.tx)
            .await?;
        // Descendants keep everything below the moved object and take its new ancestors.
        let mut prefix = new_path_ids;
        prefix.push(id.as_uuid());
        sqlx::query("UPDATE objects SET path = $2 || path[$3:] WHERE id IN (SELECT object_id FROM object_ancestors WHERE ancestor_id = $1)")
            .bind(id.as_uuid())
            .bind(&prefix)
            .bind(i32::try_from(old_depth + 2).map_err(|_| StoreError::Corrupt("depth".into()))?)
            .execute(&mut *self.tx)
            .await?;
        access::refresh(&mut self.tx, id).await?;
        record_history(
            &mut self.tx,
            &decl,
            &object,
            "move",
            json!({ "parent": { "old": old_parent, "new": new_parent } }),
        )
        .await?;
        self.object_change(
            "move",
            &object,
            Reach::Subtree,
            vec!["parent".to_owned()],
            json!({ "from": old_parent, "to": new_parent }),
        )
        .await?;
        Ok(object)
    }

    /// Trashes an object and its live subtree. See [`Store::trash`].
    pub(crate) async fn trash(&mut self, id: ObjectId, base: u64) -> Result<Object> {
        let object = fetch(&mut self.tx, id).await?;
        let decl = decl_of(&self.registry, &object.type_ref)?;
        let access = self
            .authz
            .require(&mut self.tx, &object, &decl, CoreVerb::Delete)
            .await?;
        crate::home::refuse_if_home(&mut self.tx, id).await?;
        crate::mail::refuse_if_mailbox(&object)?;
        crate::library::refuse_if_my_files(&object)?;
        crate::templates::refuse_if_templates(&object)?;
        if object.is_root() {
            return Err(StoreError::Root);
        }
        require_live(&object)?;
        self.check_base(
            &object,
            base,
            &["state".to_owned()],
            access.allows_core(CoreVerb::View),
        )
        .await?;
        let rows = sqlx::query(concat!(
            "UPDATE objects SET state = 'trashed', trashed_at = $2, trashed_by = $3, trash_root = $1, version = version + 1, ",
            "modified_at = $2, modified_by = $3 WHERE (id = $1 OR id IN (SELECT object_id FROM object_ancestors WHERE ancestor_id = $1)) AND state = 'live' RETURNING ",
            object_columns!()
        ))
        .bind(id.as_uuid())
        .bind(self.now)
        .bind(self.ctx.actor().as_uuid())
        .fetch_all(&mut *self.tx)
        .await?;
        // Attachments of what is trashed are no longer seen through it (decision 0031).
        crate::attachments::refresh_from(&mut self.tx, id).await?;
        let trashed = self
            .record_each(
                id,
                &rows,
                "trash",
                json!({ "state": { "old": "live", "new": "trashed" } }),
            )
            .await?;
        trashed
            .into_iter()
            .find(|o| o.id == id)
            .ok_or(StoreError::NotFound(id))
    }

    /// Restores a trashed object and what was trashed with it. See [`Store::restore`].
    pub(crate) async fn restore(&mut self, id: ObjectId, base: u64) -> Result<Object> {
        let object = fetch(&mut self.tx, id).await?;
        let decl = decl_of(&self.registry, &object.type_ref)?;
        let access = self
            .authz
            .require(&mut self.tx, &object, &decl, CoreVerb::Delete)
            .await?;
        let trash = object.trash.as_ref().ok_or(StoreError::NotTrashed(id))?;
        if trash.root != id {
            return Err(StoreError::NotTrashRoot {
                id,
                root: trash.root,
            });
        }
        self.check_base(
            &object,
            base,
            &["state".to_owned()],
            access.allows_core(CoreVerb::View),
        )
        .await?;
        let parent = fetch(&mut self.tx, object.parent.ok_or(StoreError::Root)?).await?;
        require_live(&parent)?;
        let rows = sqlx::query(concat!(
            "UPDATE objects SET state = 'live', trashed_at = NULL, trashed_by = NULL, trash_root = NULL, version = version + 1, ",
            "modified_at = $2, modified_by = $3 WHERE trash_root = $1 AND state = 'trashed' RETURNING ",
            object_columns!()
        ))
        .bind(id.as_uuid())
        .bind(self.now)
        .bind(self.ctx.actor().as_uuid())
        .fetch_all(&mut *self.tx)
        .await?;
        crate::attachments::refresh_from(&mut self.tx, id).await?;
        let restored = self
            .record_each(
                id,
                &rows,
                "restore",
                json!({ "state": { "old": "trashed", "new": "live" } }),
            )
            .await?;
        restored
            .into_iter()
            .find(|o| o.id == id)
            .ok_or(StoreError::NotFound(id))
    }

    /// Moves an object to another lifecycle state. See [`Store::transition`].
    pub(crate) async fn transition(&mut self, id: ObjectId, base: u64, to: &str) -> Result<Object> {
        let mut object = fetch(&mut self.tx, id).await?;
        let decl = decl_of(&self.registry, &object.type_ref)?;
        let access = if object.type_ref.name == builtin::space() {
            // Archiving a space, or bringing it back (spec 10.1): for those who run the org,
            // who may not see it, and its Managers; it is not an edit.
            let access = self.authz.access_on(&mut self.tx, &object, &decl).await?;
            if !scribant_authz::may_archive(&self.authz.subject, &access) {
                return Err(access::denied(&access, id, "archive"));
            }
            self.authz.require_writer(&decl)?;
            access
        } else {
            self.authz
                .require(&mut self.tx, &object, &decl, CoreVerb::Edit)
                .await?
        };
        crate::home::refuse_if_home(&mut self.tx, id).await?;
        crate::mail::refuse_if_mailbox(&object)?;
        crate::library::refuse_if_my_files(&object)?;
        require_live(&object)?;
        self.check_base(
            &object,
            base,
            &["lifecycle_state".to_owned()],
            access.allows_core(CoreVerb::View),
        )
        .await?;
        let lifecycle = decl.lifecycle.as_ref().ok_or_else(|| {
            StoreError::Lifecycle(format!("`{}` has no lifecycle", object.type_ref))
        })?;
        let from = object
            .lifecycle_state
            .clone()
            .ok_or_else(|| StoreError::Corrupt("lifecycle state missing".into()))?;
        if !lifecycle.allows(&from, to) {
            return Err(StoreError::Lifecycle(format!(
                "`{}` cannot move from `{from}` to `{to}`",
                object.type_ref
            )));
        }
        object.lifecycle_state = Some(to.to_owned());
        object.version += 1;
        object.modified_at = self.now;
        object.modified_by = self.ctx.actor();
        sqlx::query("UPDATE objects SET lifecycle_state = $2, version = $3, modified_at = $4, modified_by = $5 WHERE id = $1")
            .bind(id.as_uuid())
            .bind(to)
            .bind(version_param(object.version)?)
            .bind(self.now)
            .bind(self.ctx.actor().as_uuid())
            .execute(&mut *self.tx)
            .await?;
        record_history(
            &mut self.tx,
            &decl,
            &object,
            "transition",
            json!({ "lifecycle_state": { "old": from, "new": to } }),
        )
        .await?;
        self.object_change(
            "transition",
            &object,
            Reach::None,
            vec!["lifecycle_state".to_owned()],
            json!({ "from": from, "to": to }),
        )
        .await?;
        Ok(object)
    }

    /// Records history and an event for each object a trash or restore changed. Each names the
    /// object that was trashed or restored, `root`.
    async fn record_each(
        &mut self,
        root: ObjectId,
        updated: &[sqlx::postgres::PgRow],
        change: &str,
        changes: Value,
    ) -> Result<Vec<Object>> {
        let mut objects = Vec::with_capacity(updated.len());
        for row in updated {
            let object = rows::object(row)?;
            let decl = decl_of(&self.registry, &object.type_ref)?;
            record_history(&mut self.tx, &decl, &object, change, changes.clone()).await?;
            self.object_change(
                change,
                &object,
                Reach::None,
                vec!["state".to_owned()],
                json!({ "with": root }),
            )
            .await?;
            objects.push(object);
        }
        Ok(objects)
    }
}

impl Store {
    /// Creates an object in a live container that can hold its type (spec 4.3). Needs
    /// `create_child` on the parent; in the org root, only spaces, by whoever the
    /// space-creation policy allows (decision 0008). The owner is the creator unless another
    /// active user is named (decision 0008). A client may choose the id, which must be a
    /// `UUIDv7` not yet used in the org (decision 0010).
    ///
    /// # Errors
    /// If the actor may not, the type is unknown, the parent cannot hold it or is not live, the
    /// tree would be too deep, the owner is not an active user, the id is refused, or the body
    /// or a reference in it is invalid.
    #[tracing::instrument(skip(self, new), fields(org = %ctx.org(), r#type = %new.type_name, parent = %new.parent))]
    pub async fn create(&self, ctx: &PermissionContext, new: NewObject) -> Result<Object> {
        let mut write = self.write(ctx).await?;
        let object = write.create(new).await?;
        write.commit().await?;
        Ok(object)
    }

    /// An object, in any state. Needs `view`.
    ///
    /// # Errors
    /// If there is no such object in the org, or the actor cannot see it.
    pub async fn get(&self, ctx: &PermissionContext, id: ObjectId) -> Result<Object> {
        let mut tx = self.begin(ctx.org()).await?;
        let now = self.now();
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, now).await?;
        let object = fetch(&mut tx, id).await?;
        let decl = decl_of(&registry, &object.type_ref)?;
        authz
            .require(&mut tx, &object, &decl, CoreVerb::View)
            .await?;
        let mut one = [object];
        field_grants::show_hidden(&mut tx, &registry, &authz, &mut one).await?;
        tx.commit().await?;
        let [object] = one;
        Ok(object)
    }

    /// The objects directly inside `parent` that the actor can see, oldest first. Trashed ones
    /// only when asked for. Needs `view` on `parent`.
    ///
    /// # Errors
    /// If `parent` does not exist or the actor cannot see it.
    pub async fn children(
        &self,
        ctx: &PermissionContext,
        parent: ObjectId,
        include_trashed: bool,
    ) -> Result<Vec<Object>> {
        Ok(self
            .children_page(ctx, parent, include_trashed, None, None)
            .await?
            .0)
    }

    /// Like [`Store::children`], one page at a time: at most `limit` children after `after`,
    /// and whether there are more (spec 5.6: "fetched page by page with `objects.list`").
    ///
    /// The query keeps only children whose boundary names one of the actor's principals or that
    /// the actor owns, so that a large container is filtered in SQL (spec 4.14); each of those is
    /// then decided by `scribant-authz`, like any other check.
    ///
    /// # Errors
    /// If `parent` does not exist or the actor cannot see it.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn children_page(
        &self,
        ctx: &PermissionContext,
        parent: ObjectId,
        include_trashed: bool,
        after: Option<ObjectId>,
        limit: Option<u32>,
    ) -> Result<(Vec<Object>, bool)> {
        self.page_of_children(ctx, parent, include_trashed, Towards::Newer(after), limit)
            .await
    }

    /// The page of at most `limit` children just older than `before`, or the newest if none,
    /// oldest first, and whether older ones remain: for reading back through a conversation
    /// past its sync window (spec 5.6, decision 0054).
    ///
    /// # Errors
    /// If `parent` does not exist or the actor cannot see it.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn children_before(
        &self,
        ctx: &PermissionContext,
        parent: ObjectId,
        include_trashed: bool,
        before: Option<ObjectId>,
        limit: u32,
    ) -> Result<(Vec<Object>, bool)> {
        let (mut page, more) = self
            .page_of_children(
                ctx,
                parent,
                include_trashed,
                Towards::Older(before),
                Some(limit),
            )
            .await?;
        page.reverse();
        Ok((page, more))
    }

    async fn page_of_children(
        &self,
        ctx: &PermissionContext,
        parent: ObjectId,
        include_trashed: bool,
        towards: Towards,
        limit: Option<u32>,
    ) -> Result<(Vec<Object>, bool)> {
        let mut tx = self.begin(ctx.org()).await?;
        let now = self.now();
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, now).await?;
        let container = fetch(&mut tx, parent).await?;
        let container_decl = decl_of(&registry, &container.type_ref)?;
        authz
            .require(&mut tx, &container, &container_decl, CoreVerb::View)
            .await?;
        let principals: Vec<Uuid> = authz
            .subject
            .principals
            .iter()
            .map(scribant_model::PrincipalId::as_uuid)
            .collect();
        let entries = authz.child_entries(&mut tx, parent).await?;
        // One more than the page, to know whether more follow.
        let target = limit.map(|l| usize::try_from(l).unwrap_or(usize::MAX).saturating_add(1));
        // Read in pieces a little larger than the page, since some candidates may be refused.
        let piece = limit.map_or(i64::MAX, |l| i64::from(l).saturating_add(1).max(16));
        let mut visible = Vec::new();
        let (older, mut cursor) = match towards {
            Towards::Newer(after) => (false, after.map(|a| a.as_uuid())),
            Towards::Older(before) => (true, before.map(|b| b.as_uuid())),
        };
        loop {
            let sql = if older {
                concat!(
                    "SELECT ",
                    object_columns!(),
                    " FROM objects o WHERE parent_id = $1 AND (state = 'live' OR ($2 AND state = 'trashed')) ",
                    "AND ($6::uuid IS NULL OR id < $6) ",
                    "AND (owner = $3 OR EXISTS (SELECT 1 FROM access_entries e WHERE e.boundary_id = o.acl_root ",
                    "AND e.principal_id = ANY($4) AND (e.expires_at IS NULL OR e.expires_at > $5))) ORDER BY id DESC LIMIT $7"
                )
            } else {
                concat!(
                    "SELECT ",
                    object_columns!(),
                    " FROM objects o WHERE parent_id = $1 AND (state = 'live' OR ($2 AND state = 'trashed')) ",
                    "AND ($6::uuid IS NULL OR id > $6) ",
                    "AND (owner = $3 OR EXISTS (SELECT 1 FROM access_entries e WHERE e.boundary_id = o.acl_root ",
                    "AND e.principal_id = ANY($4) AND (e.expires_at IS NULL OR e.expires_at > $5))) ORDER BY id LIMIT $7"
                )
            };
            let rows = sqlx::query(sql)
                .bind(parent.as_uuid())
                .bind(include_trashed)
                .bind(ctx.actor().as_uuid())
                .bind(&principals)
                .bind(now)
                .bind(cursor)
                .bind(piece)
                .fetch_all(&mut *tx)
                .await?;
            let exhausted = i64::try_from(rows.len()).unwrap_or(i64::MAX) < piece;
            for row in &rows {
                let child = rows::object(row)?;
                cursor = Some(child.id.as_uuid());
                let decl = decl_of(&registry, &child.type_ref)?;
                let mine = entries.get(&child.id).map_or(&[][..], Vec::as_slice);
                if authz
                    .decide(&child, &decl, mine)
                    .allows_core(CoreVerb::View)
                {
                    visible.push(child);
                    if target.is_some_and(|t| visible.len() == t) {
                        break;
                    }
                }
            }
            if exhausted || target.is_some_and(|t| visible.len() == t) {
                break;
            }
        }
        let more = target.is_some_and(|t| visible.len() == t);
        if more {
            visible.pop();
        }
        field_grants::show_hidden(&mut tx, &registry, &authz, &mut visible).await?;
        tx.commit().await?;
        Ok((visible, more))
    }

    /// An object's history, oldest first: each version's change and what it changed. Needs
    /// `view`.
    ///
    /// # Errors
    /// If there is no such object in the org, or the actor cannot see it.
    pub async fn history(
        &self,
        ctx: &PermissionContext,
        id: ObjectId,
    ) -> Result<Vec<(u64, String, Value)>> {
        Ok(self
            .history_entries(ctx, id)
            .await?
            .into_iter()
            .map(|e| (e.version, e.change, e.changes))
            .collect())
    }

    /// An object's history, oldest first, with who made each change and when: what an issue's
    /// history shows (decision 0104). Needs `view`.
    ///
    /// # Errors
    /// If there is no such object in the org, or the actor cannot see it.
    pub async fn history_entries(
        &self,
        ctx: &PermissionContext,
        id: ObjectId,
    ) -> Result<Vec<HistoryEntry>> {
        let mut tx = self.begin(ctx.org()).await?;
        let now = self.now();
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, now).await?;
        let object = fetch(&mut tx, id).await?;
        let decl = decl_of(&registry, &object.type_ref)?;
        authz
            .require(&mut tx, &object, &decl, CoreVerb::View)
            .await?;
        let rows = sqlx::query("SELECT version, at, by, change, changes FROM object_versions WHERE object_id = $1 ORDER BY version")
            .bind(id.as_uuid())
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        rows.iter()
            .map(|row| {
                let version: i64 = row.try_get("version")?;
                let by: Uuid = row.try_get("by")?;
                Ok(HistoryEntry {
                    version: u64::try_from(version)
                        .map_err(|_| StoreError::Corrupt("version".into()))?,
                    at: row.try_get("at")?,
                    by: PrincipalId::from_uuid(by),
                    change: row.try_get("change")?,
                    changes: row.try_get("changes")?,
                })
            })
            .collect()
    }

    /// Changes fields of an object's body (spec 4.6, 5.7). `patch` names each field to set, or
    /// to remove when its value is null. Based on version `base`: if another change has since
    /// changed one of the same fields, it conflicts; changes to other fields merge (decision
    /// 0010). Needs `edit`.
    ///
    /// # Errors
    /// If the actor may not, the object is not live, the change conflicts, `patch` is not a JSON
    /// object, or the new body is invalid.
    #[tracing::instrument(skip(self, patch), fields(org = %ctx.org()))]
    pub async fn update(
        &self,
        ctx: &PermissionContext,
        id: ObjectId,
        base: u64,
        patch: Value,
    ) -> Result<Object> {
        let Value::Object(patch) = patch else {
            return Err(StoreError::BadPatch);
        };
        let mut write = self.write(ctx).await?;
        let object = write.update(id, base, &patch).await?;
        write.commit().await?;
        Ok(object)
    }

    /// Moves an object, with its whole subtree, into another container (spec 4.3). Needs
    /// `delete` on the object and `create_child` on the new parent (decision 0008). Inherited
    /// access is recomputed; grants on the object stay. Conflicts if the object has been moved
    /// since `base` (decision 0010).
    ///
    /// # Errors
    /// If the actor may not; the object is the root or not live; the move conflicts; or the
    /// new parent is not live, cannot hold it, is inside it, or would make the tree too deep.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn move_object(
        &self,
        ctx: &PermissionContext,
        id: ObjectId,
        base: u64,
        new_parent: ObjectId,
    ) -> Result<Object> {
        let mut write = self.write(ctx).await?;
        let object = write.move_object(id, base, new_parent).await?;
        let object = write.shown(object).await?;
        write.commit().await?;
        Ok(object)
    }

    /// Moves an object and its live subtree to the trash together (spec 4.3, 4.7). Parts of the
    /// subtree already in the trash stay with the trashing that put them there.
    ///
    /// Needs `delete` on the object. Conflicts if its state has changed since `base`.
    ///
    /// # Errors
    /// If the actor may not, the object is the root or not live, or the change conflicts.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn trash(&self, ctx: &PermissionContext, id: ObjectId, base: u64) -> Result<Object> {
        let mut write = self.write(ctx).await?;
        let object = write.trash(id, base).await?;
        let object = write.shown(object).await?;
        write.commit().await?;
        Ok(object)
    }

    /// Restores a trashed object, and everything trashed with it, to its original parent
    /// (spec 4.7). The parent must be live.
    ///
    /// Needs `delete` on the object. Conflicts if its state has changed since `base`.
    ///
    /// # Errors
    /// If the actor may not, the object is not in the trash, was trashed as part of an
    /// ancestor, the change conflicts, or its parent is not live.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn restore(
        &self,
        ctx: &PermissionContext,
        id: ObjectId,
        base: u64,
    ) -> Result<Object> {
        let mut write = self.write(ctx).await?;
        let object = write.restore(id, base).await?;
        let object = write.shown(object).await?;
        write.commit().await?;
        Ok(object)
    }

    /// Moves an object to another state of its type's lifecycle (spec 4.4). Needs `edit`
    /// (decision 0008). Conflicts if its lifecycle state has changed since `base`.
    ///
    /// A space is archived and brought back this way (spec 10.1), by an Owner or Admin of the
    /// org or a Manager of the space: while it is archived, it and everything in it can be
    /// read and not changed.
    ///
    /// # Errors
    /// If the actor may not, the object is not live, the change conflicts, its type has no
    /// lifecycle, or the lifecycle does not allow the move.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn transition(
        &self,
        ctx: &PermissionContext,
        id: ObjectId,
        base: u64,
        to: &str,
    ) -> Result<Object> {
        let mut write = self.write(ctx).await?;
        let object = write.transition(id, base, to).await?;
        let object = write.shown(object).await?;
        write.commit().await?;
        Ok(object)
    }
}
