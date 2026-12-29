//! Checking an object's body against its type (spec 4.2, 4.4).
//!
//! A body is a JSON object. Each field is checked against its declaration, defaults fill in
//! missing fields, values are put in canonical form, and unknown fields are refused. References
//! are collected so that the store can check that their targets exist, which needs the database.

use std::collections::BTreeSet;
use std::fmt;

use serde_json::{Map, Value};
use time::format_description::well_known::Rfc3339;
use time::macros::format_description;
use time::{Date, OffsetDateTime, UtcOffset};

use crate::decimal::Decimal;
use crate::ids::{ObjectId, PrincipalId};
use crate::names::TypeName;
use crate::schema::{FieldKind, Fields, TypeDecl};

/// The largest body accepted, as compact JSON.
pub const MAX_BODY_BYTES: usize = 1 << 20;

/// One problem with a body, at a path such as `title` or `steps[2].owner`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    /// Where the problem is.
    pub path: String,
    /// What is wrong.
    pub message: String,
}

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            f.write_str(&self.message)
        } else {
            write!(f, "{}: {}", self.path, self.message)
        }
    }
}

/// Every problem found in a body.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the body does not match its type: {}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
pub struct BodyErrors(pub Vec<FieldError>);

/// Something a body refers to, which the store must confirm exists in the same org.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reference {
    /// An object, optionally limited to some types.
    Object {
        /// Where in the body.
        path: String,
        /// The target.
        id: ObjectId,
        /// The types it may be; empty allows any.
        to: BTreeSet<TypeName>,
    },
    /// A file object.
    File {
        /// Where in the body.
        path: String,
        /// The target.
        id: ObjectId,
    },
    /// A principal.
    Principal {
        /// Where in the body.
        path: String,
        /// The target.
        id: PrincipalId,
        /// Whether the field may name an external contact (spec 4.8).
        contacts: bool,
    },
}

/// A body that matches its type, in canonical form, with the references it holds.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidBody {
    /// The body, with defaults filled in.
    pub body: Value,
    /// Every reference in it.
    pub references: Vec<Reference>,
    /// Every mention in its rich text, once each, in field order, for notifications (spec 8.6,
    /// decision 0033).
    pub mentions: Vec<crate::rich_text::Mentioned>,
}

/// Checks `body` against `decl`.
///
/// # Errors
/// Every problem found, each with its path.
pub fn validate_body(decl: &TypeDecl, body: &Value) -> Result<ValidBody, BodyErrors> {
    let mut errors = Vec::new();
    let mut references = Vec::new();
    let checked = if let Value::Object(map) = body {
        Value::Object(check_record(
            &decl.fields,
            map,
            "",
            &mut errors,
            &mut references,
        ))
    } else {
        errors.push(FieldError {
            path: String::new(),
            message: "a body must be a JSON object".into(),
        });
        Value::Null
    };
    if errors.is_empty() {
        check_granting_lists(decl, &checked, &mut errors);
    }
    if errors.is_empty() {
        let size = serde_json::to_vec(&checked).map_or(usize::MAX, |v| v.len());
        if size > MAX_BODY_BYTES {
            errors.push(FieldError {
                path: String::new(),
                message: format!("the body is {size} bytes; the limit is {MAX_BODY_BYTES}"),
            });
        }
    }
    if errors.is_empty() {
        let mut mentions = Vec::new();
        if let Value::Object(map) = &checked {
            mentions_in_record(&decl.fields, map, &mut mentions);
        }
        Ok(ValidBody {
            body: checked,
            references,
            mentions,
        })
    } else {
        Err(BodyErrors(errors))
    }
}

/// Collects the mentions in a valid record's rich text.
fn mentions_in_record(
    fields: &Fields,
    map: &Map<String, Value>,
    out: &mut Vec<crate::rich_text::Mentioned>,
) {
    for (name, field) in fields {
        if let Some(value) = map.get(name.as_str()) {
            mentions_in_value(&field.kind, value, out);
        }
    }
}

fn mentions_in_value(kind: &FieldKind, value: &Value, out: &mut Vec<crate::rich_text::Mentioned>) {
    match kind {
        FieldKind::RichText { .. } => {
            // Already valid: this only reads its summary.
            let (_, summary) =
                crate::rich_text::check(value, u64::MAX, "", &mut Vec::new(), &mut Vec::new());
            for mentioned in summary.mentions {
                if !out.contains(&mentioned) {
                    out.push(mentioned);
                }
            }
        }
        FieldKind::List { of, .. } => {
            for item in value.as_array().into_iter().flatten() {
                mentions_in_value(of, item, out);
            }
        }
        FieldKind::Record { fields } => {
            if let Value::Object(map) = value {
                mentions_in_record(fields, map, out);
            }
        }
        _ => {}
    }
}

/// A list that grants a role names each person or group once, so that each implicit grant has
/// one source in it (decision 0030).
fn check_granting_lists(decl: &TypeDecl, body: &Value, errors: &mut Vec<FieldError>) {
    for (name, _, _) in decl.granting_fields() {
        let Some(Value::Array(items)) = body.get(name.as_str()) else {
            continue;
        };
        let mut seen = std::collections::BTreeSet::new();
        for (i, item) in items.iter().enumerate() {
            if let Some(id) = item.as_str()
                && !seen.insert(id)
            {
                errors.push(FieldError {
                    path: format!("{name}[{i}]"),
                    message: "this person or group is already in the list".into(),
                });
            }
        }
    }
}

fn join(prefix: &str, key: &str) -> String {
    if prefix.is_empty() {
        key.to_owned()
    } else {
        format!("{prefix}.{key}")
    }
}

pub(crate) fn check_record(
    fields: &Fields,
    map: &Map<String, Value>,
    prefix: &str,
    errors: &mut Vec<FieldError>,
    refs: &mut Vec<Reference>,
) -> Map<String, Value> {
    let mut out = Map::new();
    for key in map.keys() {
        if !fields.keys().any(|f| f.as_str() == key) {
            errors.push(FieldError {
                path: join(prefix, key),
                message: "is not a field of this type".into(),
            });
        }
    }
    for (name, field) in fields {
        let path = join(prefix, name.as_str());
        let first = refs.len();
        match map.get(name.as_str()).filter(|v| !v.is_null()) {
            Some(value) => {
                out.insert(
                    name.as_str().to_owned(),
                    check_value(&field.kind, value, &path, errors, refs),
                );
            }
            None => match &field.default {
                Some(default) => {
                    // Defaults were checked when the type was registered; collect their references.
                    out.insert(
                        name.as_str().to_owned(),
                        check_value(&field.kind, default, &path, errors, refs),
                    );
                }
                None if field.required => errors.push(FieldError {
                    path,
                    message: "is required".into(),
                }),
                None => {}
            },
        }
        // The principals of a field that may name contacts may each be one (spec 4.8).
        if field.contacts {
            for reference in refs.iter_mut().skip(first) {
                if let Reference::Principal { contacts, .. } = reference {
                    *contacts = true;
                }
            }
        }
    }
    out
}

fn fail(path: &str, errors: &mut Vec<FieldError>, message: String) -> Value {
    errors.push(FieldError {
        path: path.to_owned(),
        message,
    });
    Value::Null
}

fn mismatch(path: &str, expected: &str, errors: &mut Vec<FieldError>) -> Value {
    errors.push(FieldError {
        path: path.to_owned(),
        message: format!("must be {expected}"),
    });
    Value::Null
}

fn parse_id(value: &Value, path: &str, errors: &mut Vec<FieldError>) -> Option<uuid::Uuid> {
    let parsed = value.as_str().and_then(|s| uuid::Uuid::parse_str(s).ok());
    if parsed.is_none() {
        mismatch(path, "an id (a UUID string)", errors);
    }
    parsed
}

/// Checks one value against a kind and returns it in canonical form.
#[allow(
    clippy::too_many_lines,
    reason = "one arm per field kind; splitting it would scatter the rules"
)]
pub(crate) fn check_value(
    kind: &FieldKind,
    value: &Value,
    path: &str,
    errors: &mut Vec<FieldError>,
    refs: &mut Vec<Reference>,
) -> Value {
    match kind {
        FieldKind::Text { min, max, pattern } => {
            let Some(text) = value.as_str() else {
                return mismatch(path, "text", errors);
            };
            let chars = text.chars().count() as u64;
            if chars < *min || chars > *max {
                return fail(
                    path,
                    errors,
                    format!("must be {min} to {max} characters long; it is {chars}"),
                );
            }
            if let Some(pattern) = pattern
                && !pattern.matches(text)
            {
                return fail(
                    path,
                    errors,
                    format!("must match the pattern `{}`", pattern.as_str()),
                );
            }
            value.clone()
        }
        FieldKind::Markdown { max } => {
            let Some(text) = value.as_str() else {
                return mismatch(path, "markdown text", errors);
            };
            let chars = text.chars().count() as u64;
            if chars > *max {
                return fail(
                    path,
                    errors,
                    format!("must be at most {max} characters long; it is {chars}"),
                );
            }
            value.clone()
        }
        FieldKind::RichText { max } => {
            let (doc, _) = crate::rich_text::check(value, *max, path, errors, refs);
            doc
        }
        FieldKind::Integer { min, max } => {
            let Some(n) = value.as_i64() else {
                return mismatch(path, "a whole number", errors);
            };
            if min.is_some_and(|m| n < m) || max.is_some_and(|m| n > m) {
                return fail(
                    path,
                    errors,
                    format!(
                        "must be between {} and {}",
                        show(min.as_ref()),
                        show(max.as_ref())
                    ),
                );
            }
            value.clone()
        }
        FieldKind::Decimal { min, max } => {
            let Some(d) = value.as_str().and_then(|s| s.parse::<Decimal>().ok()) else {
                return mismatch(
                    path,
                    "a decimal written as a string, such as \"12.50\"",
                    errors,
                );
            };
            if min.as_ref().is_some_and(|m| &d < m) || max.as_ref().is_some_and(|m| &d > m) {
                return fail(
                    path,
                    errors,
                    format!(
                        "must be between {} and {}",
                        show(min.as_ref()),
                        show(max.as_ref())
                    ),
                );
            }
            Value::String(d.to_string())
        }
        FieldKind::Boolean => {
            if value.is_boolean() {
                value.clone()
            } else {
                mismatch(path, "true or false", errors)
            }
        }
        FieldKind::Date => {
            let format = format_description!("[year]-[month]-[day]");
            match value.as_str().and_then(|s| Date::parse(s, format).ok()) {
                Some(_) => value.clone(),
                None => mismatch(path, "a date written YYYY-MM-DD", errors),
            }
        }
        FieldKind::DateTime => {
            match value
                .as_str()
                .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
            {
                // Canonical form: UTC, so stored values sort by time.
                Some(t) => t
                    .to_offset(UtcOffset::UTC)
                    .format(&Rfc3339)
                    .map_or(Value::Null, Value::String),
                None => mismatch(
                    path,
                    "a date and time in RFC 3339 form, such as 2026-11-12T09:30:00Z",
                    errors,
                ),
            }
        }
        FieldKind::Duration { min, max } => {
            let Some(ms) = value.as_u64() else {
                return mismatch(path, "a duration in whole milliseconds, 0 or more", errors);
            };
            if ms < *min || max.is_some_and(|m| ms > m) {
                return fail(
                    path,
                    errors,
                    format!(
                        "must be between {min} and {} milliseconds",
                        show(max.as_ref())
                    ),
                );
            }
            value.clone()
        }
        FieldKind::Enum { options } => match value.as_str() {
            Some(s) if options.contains(s) => value.clone(),
            _ => mismatch(path, &format!("one of {}", list(options)), errors),
        },
        FieldKind::Tags { options, max } => {
            let Some(items) = value.as_array() else {
                return mismatch(path, "a list of tags", errors);
            };
            let mut seen = BTreeSet::new();
            for (i, item) in items.iter().enumerate() {
                let item_path = format!("{path}[{i}]");
                match item.as_str() {
                    Some(tag) if tag.is_empty() || tag.chars().count() > 200 => {
                        errors.push(FieldError {
                            path: item_path,
                            message: "a tag must be 1 to 200 characters".into(),
                        });
                    }
                    Some(tag) if options.as_ref().is_some_and(|o| !o.contains(tag)) => {
                        errors.push(FieldError {
                            path: item_path,
                            message: format!(
                                "must be one of {}",
                                list(options.as_ref().unwrap_or(&BTreeSet::new()))
                            ),
                        });
                    }
                    Some(tag) => {
                        if !seen.insert(tag.to_owned()) {
                            errors.push(FieldError {
                                path: item_path,
                                message: format!("`{tag}` is listed twice"),
                            });
                        }
                    }
                    None => {
                        mismatch(&item_path, "text", errors);
                    }
                }
            }
            if max.is_some_and(|m| items.len() as u64 > m) {
                return fail(
                    path,
                    errors,
                    format!("may have at most {} tags", show(max.as_ref())),
                );
            }
            value.clone()
        }
        FieldKind::Ref { to } => {
            if let Some(id) = parse_id(value, path, errors) {
                refs.push(Reference::Object {
                    path: path.to_owned(),
                    id: ObjectId::from_uuid(id),
                    to: to.clone(),
                });
                Value::String(id.to_string())
            } else {
                Value::Null
            }
        }
        FieldKind::File => {
            if let Some(id) = parse_id(value, path, errors) {
                refs.push(Reference::File {
                    path: path.to_owned(),
                    id: ObjectId::from_uuid(id),
                });
                Value::String(id.to_string())
            } else {
                Value::Null
            }
        }
        FieldKind::Principal => {
            if let Some(id) = parse_id(value, path, errors) {
                refs.push(Reference::Principal {
                    path: path.to_owned(),
                    id: PrincipalId::from_uuid(id),
                    contacts: false,
                });
                Value::String(id.to_string())
            } else {
                Value::Null
            }
        }
        FieldKind::List { of, min, max } => {
            let Some(items) = value.as_array() else {
                return mismatch(path, "a list", errors);
            };
            let len = items.len() as u64;
            if len < *min || max.is_some_and(|m| len > m) {
                errors.push(FieldError {
                    path: path.to_owned(),
                    message: format!(
                        "must have {min} to {} items; it has {len}",
                        show(max.as_ref())
                    ),
                });
            }
            Value::Array(
                items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| check_value(of, item, &format!("{path}[{i}]"), errors, refs))
                    .collect(),
            )
        }
        FieldKind::Record { fields } => match value.as_object() {
            Some(map) => Value::Object(check_record(fields, map, path, errors, refs)),
            None => mismatch(path, "a record (a JSON object)", errors),
        },
    }
}

fn show<T: fmt::Display>(bound: Option<&T>) -> String {
    bound.map_or_else(|| "any".to_owned(), ToString::to_string)
}

fn list(options: &BTreeSet<String>) -> String {
    options
        .iter()
        .map(|o| format!("`{o}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use serde_json::json;

    use super::*;

    fn decl(fields: &str) -> TypeDecl {
        crate::Manifest::parse(&format!(
            "[type.\"acme.thing\"]\nversion = 1\n[type.\"acme.thing\".fields]\n{fields}"
        ))
        .unwrap()
        .types
        .remove(0)
    }

    fn paths(result: Result<ValidBody, BodyErrors>) -> Vec<String> {
        result.unwrap_err().0.into_iter().map(|e| e.path).collect()
    }

    #[test]
    fn fills_defaults_and_requires_required() {
        let d = decl(
            "title = { kind = \"text\", required = true }\npriority = { kind = \"enum\", options = [\"low\", \"high\"], default = \"low\" }\nnote = { kind = \"text\" }\n",
        );
        let ok = validate_body(&d, &json!({ "title": "Hello" })).unwrap();
        assert_eq!(ok.body, json!({ "title": "Hello", "priority": "low" }));
        assert_eq!(paths(validate_body(&d, &json!({}))), ["title"]);
        assert_eq!(
            paths(validate_body(&d, &json!({ "title": null }))),
            ["title"],
            "null counts as missing"
        );
        assert_eq!(
            validate_body(&d, &json!({ "title": "x", "note": null }))
                .unwrap()
                .body,
            json!({ "title": "x", "priority": "low" })
        );
    }

    #[test]
    fn a_granting_list_names_each_principal_once() {
        let d = decl(
            "to = { kind = \"list\", of = { kind = \"principal\" }, grants = \"coldline.commenter\" }\n\
             cc = { kind = \"list\", of = { kind = \"principal\" } }\n",
        );
        let a = "0190f1f4-6b1c-7cc4-a1d2-3e4f5a6b7c8d";
        let b = "0190f1f4-6b1c-7cc4-a1d2-3e4f5a6b7c8e";
        assert!(validate_body(&d, &json!({ "to": [a, b], "cc": [a, a] })).is_ok());
        // The same id written in capitals is the same principal.
        assert_eq!(
            paths(validate_body(
                &d,
                &json!({ "to": [a, b, a.to_uppercase()] })
            )),
            ["to[2]"]
        );
    }

    #[test]
    fn refuses_unknown_fields_and_non_objects() {
        let d = decl("title = { kind = \"text\" }\n");
        assert_eq!(
            paths(validate_body(&d, &json!({ "title": "x", "colour": "red" }))),
            ["colour"]
        );
        assert_eq!(paths(validate_body(&d, &json!(["title"]))), [""]);
    }

    #[test]
    fn checks_every_kind() {
        let d = decl(
            r#"
t = { kind = "text", min = 2, max = 4, pattern = "[a-z]+" }
m = { kind = "markdown", max = 3 }
i = { kind = "integer", min = -5, max = 5 }
n = { kind = "decimal", min = "0", max = "9.99" }
b = { kind = "boolean" }
d = { kind = "date" }
dt = { kind = "datetime" }
du = { kind = "duration", max = 1000 }
e = { kind = "enum", options = ["x", "y"] }
g = { kind = "tags", options = ["p", "q"], max = 2 }
r = { kind = "ref", to = "acme.other" }
p = { kind = "principal" }
f = { kind = "file" }
l = { kind = "list", of = { kind = "integer" }, max = 2 }
rec = { kind = "record", fields = { owner = { kind = "principal", required = true } } }
"#,
        );
        let id = "0190f1f4-6b1c-7cc4-a1d2-3e4f5a6b7c8d";
        let good = json!({
            "t": "abc", "m": "**", "i": -5, "n": "009.900", "b": true, "d": "2026-02-28",
            "dt": "2026-11-12T09:30:00+02:00", "du": 1000, "e": "y", "g": ["q", "p"],
            "r": id, "p": id, "f": id, "l": [1, 2], "rec": { "owner": id }
        });
        let ok = validate_body(&d, &good).unwrap();
        assert_eq!(ok.body["n"], json!("9.9"), "decimals are canonical");
        assert_eq!(
            ok.body["dt"],
            json!("2026-11-12T07:30:00Z"),
            "datetimes are stored in UTC"
        );
        assert_eq!(ok.references.len(), 4, "r, p, f and rec.owner");

        let bad = json!({
            "t": "ABC", "m": "****", "i": 6, "n": "10", "b": "yes", "d": "2026-02-30",
            "dt": "yesterday", "du": -1, "e": "z", "g": ["p", "p", "r"],
            "r": "nope", "p": 5, "f": "", "l": [1, 2, "3"], "rec": {}
        });
        let mut found = paths(validate_body(&d, &bad));
        found.sort();
        let mut expected = vec![
            "b",
            "d",
            "dt",
            "du",
            "e",
            "f",
            "g",
            "g[1]",
            "g[2]",
            "i",
            "l",
            "l[2]",
            "m",
            "n",
            "p",
            "r",
            "rec.owner",
            "t",
        ];
        expected.sort_unstable();
        assert_eq!(found, expected);
    }

    #[test]
    fn limits_body_size() {
        let d = decl("l = { kind = \"list\", of = { kind = \"text\" } }\n");
        let big = json!({ "l": vec!["x".repeat(1000); 1100] });
        let error = validate_body(&d, &big).unwrap_err();
        assert!(error.to_string().contains("limit"));
    }

    proptest! {
        /// An integer field accepts exactly the values within its bounds.
        #[test]
        fn integer_bounds(min in -100i64..100, span in 0i64..100, value in -300i64..300) {
            let d = decl(&format!("n = {{ kind = \"integer\", min = {min}, max = {} }}\n", min + span));
            let ok = validate_body(&d, &json!({ "n": value })).is_ok();
            prop_assert_eq!(ok, value >= min && value <= min + span);
        }

        /// A text field accepts exactly the lengths within its bounds, counting characters.
        #[test]
        fn text_lengths(min in 0u64..10, span in 0u64..10, text in "\\PC{0,25}") {
            let d = decl(&format!("t = {{ kind = \"text\", min = {min}, max = {} }}\n", min + span));
            let len = text.chars().count() as u64;
            prop_assert_eq!(validate_body(&d, &json!({ "t": text })).is_ok(), len >= min && len <= min + span);
        }

        /// Arbitrary JSON never panics the validator, and anything it accepts validates again
        /// unchanged.
        #[test]
        fn arbitrary_bodies(body in arb_json()) {
            let d = decl("a = { kind = \"text\" }\nb = { kind = \"list\", of = { kind = \"integer\" } }\nc = { kind = \"record\", fields = { x = { kind = \"boolean\" } } }\n");
            if let Ok(ok) = validate_body(&d, &body) {
                prop_assert_eq!(validate_body(&d, &ok.body).unwrap(), ok);
            }
        }
    }

    fn arb_json() -> impl Strategy<Value = Value> {
        let leaf = prop_oneof![
            Just(Value::Null),
            any::<bool>().prop_map(Value::Bool),
            any::<i64>().prop_map(|n| json!(n)),
            "[a-c]{0,3}".prop_map(Value::String),
        ];
        leaf.prop_recursive(4, 32, 4, |inner| {
            prop_oneof![
                prop::collection::vec(inner.clone(), 0..4).prop_map(Value::Array),
                prop::collection::btree_map("[a-c]", inner, 0..4)
                    .prop_map(|m| Value::Object(m.into_iter().collect())),
            ]
        })
    }
}
