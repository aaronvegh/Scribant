//! Reading objects from rows.

use scribant_model::{Object, ObjectId, OrgId, PrincipalId, State, Trash, TypeName};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::{Result, StoreError};

/// The columns of `objects`, in the order [`object`] reads them. A macro, so that queries can
/// be assembled with `concat!` and stay static strings (sqlx refuses SQL built at run time).
macro_rules! object_columns {
    () => {
        "id, org_id, type_name, type_version, parent_id, path, version, created_at, created_by, \
         modified_at, modified_by, owner, inherits, inherits_capped, retention_class, classification, state, trashed_at, trashed_by, \
         trash_root, lifecycle_state, legal_hold, body"
    };
}
pub(crate) use object_columns;

fn corrupt(what: &str, detail: impl std::fmt::Display) -> StoreError {
    StoreError::Corrupt(format!("{what}: {detail}"))
}

/// Reads one object row.
pub(crate) fn object(row: &PgRow) -> Result<Object> {
    let type_name: String = row.try_get("type_name")?;
    let type_name: TypeName = type_name.parse().map_err(|e| corrupt("type name", e))?;
    let type_version: i32 = row.try_get("type_version")?;
    let version: i64 = row.try_get("version")?;
    let state: String = row.try_get("state")?;
    let state = State::parse(&state).ok_or_else(|| corrupt("state", &state))?;
    let path: Vec<Uuid> = row.try_get("path")?;
    let trashed_at: Option<OffsetDateTime> = row.try_get("trashed_at")?;
    let trashed_by: Option<Uuid> = row.try_get("trashed_by")?;
    let trash_root: Option<Uuid> = row.try_get("trash_root")?;
    let trash = match (trashed_at, trashed_by, trash_root) {
        (Some(at), Some(by), Some(root)) => Some(Trash {
            at,
            by: PrincipalId::from_uuid(by),
            root: ObjectId::from_uuid(root),
        }),
        (None, None, None) => None,
        _ => return Err(corrupt("trash", "partly set")),
    };
    Ok(Object {
        id: ObjectId::from_uuid(row.try_get("id")?),
        org: OrgId::from_uuid(row.try_get("org_id")?),
        type_ref: type_name
            .at(u32::try_from(type_version).map_err(|e| corrupt("type version", e))?),
        parent: row
            .try_get::<Option<Uuid>, _>("parent_id")?
            .map(ObjectId::from_uuid),
        path: path.into_iter().map(ObjectId::from_uuid).collect(),
        version: u64::try_from(version).map_err(|e| corrupt("version", e))?,
        created_at: row.try_get("created_at")?,
        created_by: PrincipalId::from_uuid(row.try_get("created_by")?),
        modified_at: row.try_get("modified_at")?,
        modified_by: PrincipalId::from_uuid(row.try_get("modified_by")?),
        owner: PrincipalId::from_uuid(row.try_get("owner")?),
        inherits: row.try_get("inherits")?,
        inherits_capped: row.try_get("inherits_capped")?,
        retention_class: row.try_get("retention_class")?,
        classification: row.try_get("classification")?,
        state,
        trash,
        lifecycle_state: row.try_get("lifecycle_state")?,
        legal_hold: row.try_get("legal_hold")?,
        body: row.try_get("body")?,
    })
}
