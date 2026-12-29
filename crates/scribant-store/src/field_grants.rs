//! Implicit grants from fields, as the store keeps them (spec 4.12, decision 0030).
//!
//! A granting field's principals each have a row in `grants`, naming the field, written in the
//! same transaction as the body. Boundaries, inheritance and listing then treat them as grants.
//! A hidden field (Bcc) is kept only in those rows, never in the stored body, so that no read
//! path can show it by mistake: the store puts it back, as far as the reader may see it, only
//! where it means to.
//!
//! An external contact (spec 4.8) holds no grant, so a contact in a granting field, such as an
//! outside address on a mail item's To line, has a row in `field_contacts` instead, with the
//! same place in its field and the same hiddenness. The field reads back whole, and a Bcc to a
//! contact stays hidden exactly as any Bcc does; but naming a contact gives nobody access, and
//! is not sharing.

use std::collections::{BTreeMap, BTreeSet};

use scribant_authz::{Access, FieldGrant, check_field_grants, field_grants, shown_hidden};
use scribant_model::{FieldName, GrantId, Object, ObjectId, PrincipalId, TypeDecl, TypeRegistry};
use serde_json::{Value, json};
use sqlx::{Postgres, Row as _, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::access::{self, Authz};
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};

/// One row: a field grant and its place in its field.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct FieldRow {
    pub(crate) grant: FieldGrant,
    pub(crate) position: i32,
}

/// A contact named in a granting field, which gives it nothing.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ContactRow {
    pub(crate) field: FieldName,
    pub(crate) contact: PrincipalId,
    pub(crate) hidden: bool,
    pub(crate) position: i32,
}

/// An object's granting fields as the store keeps them: the grants they give, and the
/// contacts they name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Split {
    pub(crate) grants: BTreeSet<FieldRow>,
    pub(crate) contacts: BTreeSet<ContactRow>,
}

/// What writing an object's granting fields changed: who gained or lost a role through a
/// field, and which contacts were named in a field or taken out of one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Changed {
    pub(crate) added: BTreeSet<FieldGrant>,
    pub(crate) removed: BTreeSet<FieldGrant>,
    pub(crate) contacts_added: BTreeSet<ContactRow>,
    pub(crate) contacts_removed: BTreeSet<ContactRow>,
}

impl Changed {
    /// Whether any grant changed, so that access may have.
    pub(crate) fn grants_changed(&self) -> bool {
        !self.added.is_empty() || !self.removed.is_empty()
    }

    /// The principals who gained or lost a role through a field: the only ones whose access it
    /// changed (decision 0168).
    pub(crate) fn grantees(&self) -> BTreeSet<PrincipalId> {
        self.added
            .iter()
            .chain(&self.removed)
            .map(|g| g.principal)
            .collect()
    }

    /// Records the change in an event's audit details: who gained or lost which role through
    /// which field, under `access`, and which contacts a field named or stopped naming, under
    /// `contacts`. The audit log records hidden ones too; it is for auditors.
    pub(crate) fn record(&self, details: &mut Value) {
        let grants = |set: &BTreeSet<FieldGrant>| {
            set.iter()
                .map(|g| json!({ "field": g.field, "principal": g.principal, "role": g.role }))
                .collect::<Vec<_>>()
        };
        let contacts = |set: &BTreeSet<ContactRow>| {
            set.iter()
                .map(|c| json!({ "field": c.field, "contact": c.contact }))
                .collect::<Vec<_>>()
        };
        if self.grants_changed() {
            details["access"] =
                json!({ "added": grants(&self.added), "removed": grants(&self.removed) });
        }
        if !self.contacts_added.is_empty() || !self.contacts_removed.is_empty() {
            details["contacts"] = json!({
                "added": contacts(&self.contacts_added),
                "removed": contacts(&self.contacts_removed),
            });
        }
    }
}

/// The rows a validated body gives, each principal at its place in its field.
pub(crate) fn rows_of(decl: &TypeDecl, body: &Value) -> Result<BTreeSet<FieldRow>> {
    let grants = field_grants(decl, body);
    let mut rows = BTreeSet::new();
    for grant in grants {
        let position = scribant_authz::field_principals(body, &grant.field)
            .iter()
            .position(|p| *p == grant.principal)
            .and_then(|i| i32::try_from(i).ok())
            .ok_or_else(|| StoreError::Corrupt("a field grant without its place".into()))?;
        rows.insert(FieldRow { grant, position });
    }
    Ok(rows)
}

/// Splits the rows a body gives into grants and contacts, with one query for every principal
/// they name.
pub(crate) async fn split(
    tx: &mut Transaction<'_, Postgres>,
    rows: BTreeSet<FieldRow>,
) -> Result<Split> {
    let named: Vec<Uuid> = rows
        .iter()
        .map(|r| r.grant.principal.as_uuid())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let contacts: BTreeSet<Uuid> = if named.is_empty() {
        BTreeSet::new()
    } else {
        sqlx::query_scalar("SELECT id FROM principals WHERE kind = 'contact' AND id = ANY($1)")
            .bind(&named)
            .fetch_all(&mut **tx)
            .await?
            .into_iter()
            .collect()
    };
    let mut out = Split::default();
    for row in rows {
        if contacts.contains(&row.grant.principal.as_uuid()) {
            out.contacts.insert(ContactRow {
                field: row.grant.field,
                contact: row.grant.principal,
                hidden: row.grant.hidden,
                position: row.position,
            });
        } else {
            out.grants.insert(row);
        }
    }
    Ok(out)
}

/// The body as stored: without its hidden fields, which live only in their rows.
pub(crate) fn stored_body(decl: &TypeDecl, body: &Value) -> Value {
    let mut body = body.clone();
    if let Value::Object(map) = &mut body {
        for (name, field) in &decl.fields {
            if field.is_hidden() {
                map.remove(name.as_str());
            }
        }
    }
    body
}

/// The grants a set of rows gives, without their places.
pub(crate) fn grants(rows: &BTreeSet<FieldRow>) -> BTreeSet<FieldGrant> {
    rows.iter().map(|r| r.grant.clone()).collect()
}

fn field_of(text: &str) -> Result<FieldName> {
    text.parse()
        .map_err(|e| StoreError::Corrupt(format!("grant field: {e}")))
}

/// The field grants and field contacts stored on `id`.
pub(crate) async fn stored(tx: &mut Transaction<'_, Postgres>, id: ObjectId) -> Result<Split> {
    let rows = sqlx::query(
        "SELECT field, principal_id, role, hidden, position FROM grants \
         WHERE object_id = $1 AND field IS NOT NULL",
    )
    .bind(id.as_uuid())
    .fetch_all(&mut **tx)
    .await?;
    let grants = rows
        .iter()
        .map(|r| {
            let role: String = r.try_get("role")?;
            Ok(FieldRow {
                grant: FieldGrant {
                    field: field_of(r.try_get("field")?)?,
                    principal: PrincipalId::from_uuid(r.try_get("principal_id")?),
                    role: role
                        .parse()
                        .map_err(|e| StoreError::Corrupt(format!("grant role: {e}")))?,
                    hidden: r.try_get("hidden")?,
                },
                position: r.try_get("position")?,
            })
        })
        .collect::<Result<_>>()?;
    let rows = sqlx::query(
        "SELECT field, contact_id, hidden, position FROM field_contacts WHERE object_id = $1",
    )
    .bind(id.as_uuid())
    .fetch_all(&mut **tx)
    .await?;
    let contacts = rows
        .iter()
        .map(|r| {
            Ok(ContactRow {
                field: field_of(r.try_get("field")?)?,
                contact: PrincipalId::from_uuid(r.try_get("contact_id")?),
                hidden: r.try_get("hidden")?,
                position: r.try_get("position")?,
            })
        })
        .collect::<Result<_>>()?;
    Ok(Split { grants, contacts })
}

/// Each hidden field's principals on each of `ids`, in order: its grants' and its contacts',
/// each at its own place.
async fn hidden_of(
    tx: &mut Transaction<'_, Postgres>,
    ids: &[ObjectId],
) -> Result<BTreeMap<ObjectId, BTreeMap<FieldName, Vec<PrincipalId>>>> {
    let ids: Vec<Uuid> = ids.iter().map(ObjectId::as_uuid).collect();
    let rows = sqlx::query(
        "SELECT object_id, field, principal_id, position FROM grants \
         WHERE object_id = ANY($1) AND hidden AND field IS NOT NULL \
         UNION ALL \
         SELECT object_id, field, contact_id, position FROM field_contacts \
         WHERE object_id = ANY($1) AND hidden \
         ORDER BY object_id, field, position",
    )
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await?;
    let mut out: BTreeMap<ObjectId, BTreeMap<FieldName, Vec<PrincipalId>>> = BTreeMap::new();
    for r in &rows {
        out.entry(ObjectId::from_uuid(r.try_get("object_id")?))
            .or_default()
            .entry(field_of(r.try_get("field")?)?)
            .or_default()
            .push(PrincipalId::from_uuid(r.try_get("principal_id")?));
    }
    Ok(out)
}

/// Writes `principals` into `body` as the field's value: a list, or one principal.
fn put(decl: &TypeDecl, body: &mut Value, field: &FieldName, principals: &[PrincipalId]) {
    let Value::Object(map) = body else { return };
    let list = decl
        .fields
        .get(field)
        .is_some_and(|f| matches!(f.kind, scribant_model::schema::FieldKind::List { .. }));
    let ids = principals.iter().map(|p| json!(p.to_string()));
    if list {
        map.insert(field.to_string(), Value::Array(ids.collect()));
    } else if let Some(one) = ids.into_iter().next() {
        map.insert(field.to_string(), one);
    }
}

/// The whole body of `object`, hidden fields included, for writing it.
pub(crate) async fn whole_body(
    tx: &mut Transaction<'_, Postgres>,
    object: &Object,
    decl: &TypeDecl,
) -> Result<Value> {
    let mut body = object.body.clone();
    if decl.has_hidden_fields() {
        for (field, principals) in hidden_of(tx, &[object.id])
            .await?
            .remove(&object.id)
            .unwrap_or_default()
        {
            put(decl, &mut body, &field, &principals);
        }
    }
    Ok(body)
}

/// Puts back into each of `objects` what `subject` may see of its hidden fields: all of it for
/// the creator and owner, and otherwise only the entries naming the subject or their groups
/// (decision 0030). A contact is never the subject or one of their groups, so only the creator
/// and owner see a contact in a hidden field. Each object must be one the subject can view.
pub(crate) async fn show_hidden(
    tx: &mut Transaction<'_, Postgres>,
    registry: &TypeRegistry,
    authz: &Authz,
    objects: &mut [Object],
) -> Result<()> {
    let with_hidden: Vec<ObjectId> = objects
        .iter()
        .filter(|o| {
            registry
                .get(&o.type_ref)
                .is_some_and(|d| d.has_hidden_fields())
        })
        .map(|o| o.id)
        .collect();
    if with_hidden.is_empty() {
        return Ok(());
    }
    let mut hidden = hidden_of(tx, &with_hidden).await?;
    for object in objects.iter_mut() {
        let Some(fields) = hidden.remove(&object.id) else {
            continue;
        };
        let Some(decl) = registry.get(&object.type_ref) else {
            continue;
        };
        let target = authz.target(object, decl);
        for (field, principals) in fields {
            let shown = shown_hidden(&authz.subject, target, &principals);
            if !shown.is_empty() {
                put(decl, &mut object.body, &field, &shown);
            }
        }
    }
    Ok(())
}

/// Makes the stored field grants and contacts of `object` those `after` gives, after checking
/// that the writer, with `writer` access, may (spec 4.9, 4.10). Naming a contact grants
/// nothing, so only the grants are checked. Returns what changed, for the event and audit
/// details.
#[allow(
    clippy::too_many_arguments,
    reason = "one write's transaction, actor, time, catalog and the change"
)]
pub(crate) async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    ctx: &PermissionContext,
    now: OffsetDateTime,
    authz: &Authz,
    writer: &Access,
    object: &Object,
    decl: &TypeDecl,
    before: &Split,
    after: &Split,
) -> Result<Changed> {
    check_field_grants(
        &authz.catalog,
        writer,
        authz.target(object, decl),
        &grants(&before.grants),
        &grants(&after.grants),
    )?;
    write(tx, ctx, now, object, before, after).await
}

/// Makes the stored field grants and contacts of `object` those `after` gives, unchecked: for
/// the platform's own objects, such as a mailbox, whose grants nobody gives (decision 0065).
/// Returns what changed.
pub(crate) async fn write(
    tx: &mut Transaction<'_, Postgres>,
    ctx: &PermissionContext,
    now: OffsetDateTime,
    object: &Object,
    before: &Split,
    after: &Split,
) -> Result<Changed> {
    for row in before.grants.difference(&after.grants) {
        sqlx::query("DELETE FROM grants WHERE object_id = $1 AND field = $2 AND principal_id = $3")
            .bind(object.id.as_uuid())
            .bind(row.grant.field.as_str())
            .bind(row.grant.principal.as_uuid())
            .execute(&mut **tx)
            .await?;
    }
    for row in before.contacts.difference(&after.contacts) {
        sqlx::query(
            "DELETE FROM field_contacts WHERE object_id = $1 AND field = $2 AND contact_id = $3",
        )
        .bind(object.id.as_uuid())
        .bind(row.field.as_str())
        .bind(row.contact.as_uuid())
        .execute(&mut **tx)
        .await?;
    }
    for row in after.grants.difference(&before.grants) {
        sqlx::query(
            "INSERT INTO grants (id, org_id, object_id, principal_id, role, granted_by, granted_at, field, hidden, position) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(GrantId::generate().as_uuid())
        .bind(ctx.org().as_uuid())
        .bind(object.id.as_uuid())
        .bind(row.grant.principal.as_uuid())
        .bind(row.grant.role.as_str())
        .bind(ctx.actor().as_uuid())
        .bind(now)
        .bind(row.grant.field.as_str())
        .bind(row.grant.hidden)
        .bind(row.position)
        .execute(&mut **tx)
        .await?;
    }
    for row in after.contacts.difference(&before.contacts) {
        sqlx::query(
            "INSERT INTO field_contacts (org_id, object_id, field, contact_id, hidden, position) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(ctx.org().as_uuid())
        .bind(object.id.as_uuid())
        .bind(row.field.as_str())
        .bind(row.contact.as_uuid())
        .bind(row.hidden)
        .bind(row.position)
        .execute(&mut **tx)
        .await?;
    }
    let (old, new) = (grants(&before.grants), grants(&after.grants));
    let changed = Changed {
        added: new.difference(&old).cloned().collect(),
        removed: old.difference(&new).cloned().collect(),
        contacts_added: after
            .contacts
            .difference(&before.contacts)
            .cloned()
            .collect(),
        contacts_removed: before
            .contacts
            .difference(&after.contacts)
            .cloned()
            .collect(),
    };
    if before.grants != after.grants {
        access::refresh(tx, object.id).await?;
    }
    Ok(changed)
}

/// May `subject` change the hidden fields of `object`? Only someone who sees them whole may,
/// so that nobody replaces what they cannot see (decision 0030).
pub(crate) fn may_change_hidden(authz: &Authz, object: &Object, decl: &TypeDecl) -> bool {
    scribant_authz::sees_hidden(&authz.subject, authz.target(object, decl))
}
