//! Reading an action's JSON input (decision 0053). A field that is missing or malformed is
//! refused with [`Error::Refused`], naming the field, so every app words it the same way.

use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::{Error, ObjectId, PrincipalId, Result};

/// The refusal for a field that is missing or malformed.
#[must_use]
pub fn bad(field: &str) -> Error {
    Error::Refused(format!("`{field}` is missing or not valid"))
}

/// A required text field.
///
/// # Errors
/// If it is missing or not text.
pub fn text<'a>(input: &'a Value, field: &str) -> Result<&'a str> {
    input
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| bad(field))
}

/// An optional text field.
///
/// # Errors
/// If it is there and is not text.
pub fn optional_text<'a>(input: &'a Value, field: &str) -> Result<Option<&'a str>> {
    match input.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(bad(field)),
    }
}

/// An optional boolean field.
///
/// # Errors
/// If it is there and is not a boolean.
pub fn optional_bool(input: &Value, field: &str) -> Result<Option<bool>> {
    match input.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(bad(field)),
    }
}

/// A required object id.
///
/// # Errors
/// If it is missing or not an id.
pub fn id(input: &Value, field: &str) -> Result<ObjectId> {
    text(input, field)?.parse().map_err(|_| bad(field))
}

/// An optional object id.
///
/// # Errors
/// If it is there and is not an id.
pub fn optional_id(input: &Value, field: &str) -> Result<Option<ObjectId>> {
    optional_text(input, field)?
        .map(|t| t.parse().map_err(|_| bad(field)))
        .transpose()
}

/// A required principal id.
///
/// # Errors
/// If it is missing or not a principal id.
pub fn principal(input: &Value, field: &str) -> Result<PrincipalId> {
    text(input, field)?.parse().map_err(|_| bad(field))
}

/// An optional principal id.
///
/// # Errors
/// If it is there and is not a principal id.
pub fn optional_principal(input: &Value, field: &str) -> Result<Option<PrincipalId>> {
    optional_text(input, field)?
        .map(|t| t.parse().map_err(|_| bad(field)))
        .transpose()
}

/// A required list of principal ids.
///
/// # Errors
/// If it is missing or not a list of principal ids.
pub fn principals(input: &Value, field: &str) -> Result<Vec<PrincipalId>> {
    input
        .get(field)
        .and_then(Value::as_array)
        .ok_or_else(|| bad(field))?
        .iter()
        .map(|p| {
            p.as_str()
                .and_then(|t| t.parse().ok())
                .ok_or_else(|| bad(field))
        })
        .collect()
}

/// An optional list of principal ids, empty when it is absent.
///
/// # Errors
/// If it is there and is not a list of principal ids.
pub fn optional_principals(input: &Value, field: &str) -> Result<Vec<PrincipalId>> {
    match input.get(field) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(_) => principals(input, field),
    }
}

/// An optional time, written as RFC 3339.
///
/// # Errors
/// If it is there and is not such a time.
pub fn optional_time(input: &Value, field: &str) -> Result<Option<OffsetDateTime>> {
    optional_text(input, field)?
        .map(|t| OffsetDateTime::parse(t, &Rfc3339).map_err(|_| bad(field)))
        .transpose()
}

/// The version a change is based on, in `base`.
///
/// # Errors
/// If it is missing or not a version.
pub fn base(input: &Value) -> Result<u64> {
    input
        .get("base")
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("base"))
}

/// A required JSON value, not null.
///
/// # Errors
/// If it is missing or null.
pub fn value<'a>(input: &'a Value, field: &str) -> Result<&'a Value> {
    input
        .get(field)
        .filter(|v| !v.is_null())
        .ok_or_else(|| bad(field))
}

/// An optional list of object ids: `None` when it is absent, so that a change can tell "leave
/// it" from "make it empty".
///
/// # Errors
/// If it is there and is not a list of object ids.
pub fn optional_ids(input: &Value, field: &str) -> Result<Option<Vec<ObjectId>>> {
    match input.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => items
            .iter()
            .map(|p| {
                p.as_str()
                    .and_then(|t| t.parse().ok())
                    .ok_or_else(|| bad(field))
            })
            .collect::<Result<Vec<_>>>()
            .map(Some),
        Some(_) => Err(bad(field)),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use serde_json::json;

    use super::*;

    #[test]
    fn fields_are_read_or_refused_by_name() {
        let input = json!({
            "text": "hi",
            "people": ["0190f5c4-8a2b-7cc0-9b1e-2f6d4a1e9c01"],
            "when": "2026-11-20T10:00:00Z",
            "flag": true,
            "number": 3,
        });
        assert_eq!(text(&input, "text").unwrap(), "hi");
        assert_eq!(optional_principals(&input, "people").unwrap().len(), 1);
        assert!(optional_principals(&input, "nobody").unwrap().is_empty());
        assert!(optional_time(&input, "when").unwrap().is_some());
        assert_eq!(optional_bool(&input, "flag").unwrap(), Some(true));
        let refused = optional_time(&input, "text").unwrap_err();
        assert_eq!(refused, bad("text"));
        assert!(optional_principals(&input, "number").is_err());
        assert!(id(&input, "text").is_err());
        assert_eq!(optional_ids(&input, "nobody").unwrap(), None);
        assert_eq!(optional_ids(&input, "people").unwrap().unwrap().len(), 1);
        assert!(
            optional_ids(&json!({ "files": [] }), "files")
                .unwrap()
                .unwrap()
                .is_empty()
        );
        assert!(optional_ids(&input, "text").is_err());
        assert!(optional_ids(&json!({ "files": ["x"] }), "files").is_err());
    }
}
