//! Annotations: small records attached to an object, with no permissions of their own (spec
//! 8.1, decision 0028).
//!
//! A manifest declares each kind of annotation beside its types:
//!
//! ```toml
//! [annotation."acme.reaction"]
//! shared = true            # seen by everyone who can view the object; false: by its holder only
//! per = "person"           # each person holds their own (the default); "object": one per object
//! keyed = true             # several per holder, or per object, told apart by a key such as an emoji
//! on = ["acme.message"]    # the types it may annotate; leave out for any type
//! verb = "comment"         # shared kinds: the verb needed on the object to set it
//! due = "at"               # an app's kind: the datetime field at which the app is called
//! audit = true             # the value goes in the audit log: only enums, booleans and datetimes
//!
//! [annotation."acme.reaction".fields]
//! note = { kind = "text", max = 100 }
//! ```
//!
//! An annotation is identified by its object, kind, holder (none for a kind with one per object)
//! and key. Setting it again replaces its value; clearing it removes it.
//!
//! A kind an app owns may name one of its datetime fields as `due` (decision 0056): when an
//! annotation of the kind falls due, the platform calls the app's `on-due` export, acting for
//! the annotation's holder, so that the app can act with nobody's device online, as Chat sends
//! a scheduled message.
//!
//! A kind may say `audit = true` when its value is a decision, not content, such as an approval
//! (decision 0066): the audit log then records the value with the change. Only a kind whose
//! fields are all enums, booleans or datetimes may, as the audit log never holds content
//! (decision 0009).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use time::OffsetDateTime;

use crate::ids::{AnnotationId, ObjectId, PrincipalId};
use crate::names::{FieldName, NameError, Namespace, TypeName};
use crate::schema::{
    DeclError, FieldKind, Fields, RawField, check_fields, invalid, name, owning_app,
};
use crate::validate::{BodyErrors, FieldError, Reference, check_record};

/// The largest annotation value accepted, as compact JSON. Large enough for a draft of a
/// message at its 40,000-character cap (spec 8.1).
pub const MAX_VALUE_BYTES: usize = 256 * 1024;

/// The most characters in a key.
pub const MAX_KEY_CHARS: usize = 64;

/// The most types a kind may name in `on`.
pub const MAX_ON_TYPES: usize = 64;

/// Who holds the annotations of a kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Per {
    /// Each person holds their own: a reaction, a read position, a saved item.
    Person,
    /// The object has at most one, or one for each key, whoever set it: a pin, or a ticket
    /// in each support mailbox (decision 0103).
    Object,
}

/// A kind as written in a manifest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawAnnotationKind {
    /// The kind's name. In a manifest it is the table key instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The app whose actions alone set or clear annotations of this kind, such as
    /// `coldline.chat` (decision 0052). The kind must be in its namespace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// Seen by everyone who can view the object (true), or by its holder only (false).
    pub shared: bool,
    /// `person` (the default) or `object`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per: Option<Per>,
    /// Several per holder, told apart by a key.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keyed: bool,
    /// The types it may annotate; empty for any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub on: Vec<String>,
    /// For a shared kind, the verb needed on the object to set or clear it; `comment` if left
    /// out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verb: Option<String>,
    /// The datetime field at which the owning app is called for an annotation (decision
    /// 0056). Only a kind with an `app`, held by each person, may name one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    /// Whether the audit log records the value with each change (decision 0066). Only a kind
    /// whose fields are all enums, booleans or datetimes may.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub audit: bool,
    /// The value's fields.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, RawField>,
}

/// A checked kind of annotation.
#[derive(Debug, Clone)]
pub struct AnnotationKind {
    /// Its name, namespaced like a type's: `coldline.chat.reaction`.
    pub name: TypeName,
    /// The app whose actions alone set or clear annotations of this kind (decision 0052).
    pub app: Option<Namespace>,
    /// Seen by everyone who can view the object, or by its holder only.
    pub shared: bool,
    /// Who holds them.
    pub per: Per,
    /// Several per holder, told apart by a key.
    pub keyed: bool,
    /// The types it may annotate; empty for any.
    pub on: BTreeSet<TypeName>,
    /// For a shared kind, the verb needed on the object to set or clear it: a core verb such
    /// as `comment`, or a verb that every type in `on` declares. `None` for a private kind,
    /// which needs only `view`.
    pub verb: Option<String>,
    /// The value's fields.
    pub fields: Fields,
    /// The datetime field at which the owning app is called, if any (decision 0056).
    pub due: Option<FieldName>,
    /// Whether the audit log records the value with each change (decision 0066).
    pub audit: bool,
    raw: RawAnnotationKind,
}

/// The verb a shared kind needs when it names none.
pub const DEFAULT_VERB: &str = "comment";

impl AnnotationKind {
    /// Checks a kind as written, named `kind_name`.
    ///
    /// # Errors
    /// The first problem found, with its path in the manifest.
    pub fn from_raw(kind_name: &str, mut raw: RawAnnotationKind) -> Result<Self, DeclError> {
        let at = format!("annotation.\"{kind_name}\"");
        let kind: TypeName = kind_name
            .parse()
            .map_err(|source: NameError| DeclError::Name {
                path: at.clone(),
                source,
            })?;
        let app = raw
            .app
            .as_deref()
            .map(|a| owning_app(&format!("{at}.app"), a, kind.as_str()))
            .transpose()?;
        let per = raw.per.unwrap_or(Per::Person);
        if per == Per::Object && !raw.shared {
            return Err(invalid(
                format!("{at}.per"),
                "a kind with one annotation per object must be shared",
            ));
        }
        let verb = match (raw.shared, raw.verb.as_deref()) {
            (false, Some(_)) => {
                return Err(invalid(
                    format!("{at}.verb"),
                    "a private kind needs only `view`, so it names no verb",
                ));
            }
            (false, None) => None,
            (true, None) => Some(DEFAULT_VERB.to_owned()),
            (true, Some(verb)) => {
                let shaped = !verb.is_empty()
                    && verb.len() <= 128
                    && verb.split('.').all(|part| {
                        !part.is_empty()
                            && part
                                .bytes()
                                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                    });
                if !shaped {
                    return Err(invalid(
                        format!("{at}.verb"),
                        "must be a verb, such as `comment` or `ticket.assign`",
                    ));
                }
                Some(verb.to_owned())
            }
        };
        if raw.on.len() > MAX_ON_TYPES {
            return Err(invalid(
                format!("{at}.on"),
                format!("at most {MAX_ON_TYPES} types"),
            ));
        }
        let on = raw
            .on
            .iter()
            .enumerate()
            .map(|(i, t)| name::<TypeName>(&format!("{at}.on[{i}]"), t))
            .collect::<Result<BTreeSet<_>, _>>()?;
        if on.len() != raw.on.len() {
            return Err(invalid(format!("{at}.on"), "lists a type twice"));
        }
        let mut count = 0;
        let fields = check_fields(&format!("{at}.fields"), &raw.fields, 0, false, &mut count)?;
        let due = raw
            .due
            .as_deref()
            .map(|field| check_due(&at, field, app.as_ref(), per, &fields))
            .transpose()?;
        if raw.audit {
            check_audit(&at, &fields)?;
        }
        raw.name = Some(kind.as_str().to_owned());
        Ok(Self {
            name: kind,
            app,
            shared: raw.shared,
            per,
            keyed: raw.keyed,
            on,
            verb,
            fields,
            due,
            audit: raw.audit,
            raw,
        })
    }

    /// The kind as stored.
    #[must_use]
    pub fn to_json(&self) -> Value {
        serde_json::to_value(&self.raw).unwrap_or(Value::Null)
    }

    /// Reads a stored kind back.
    ///
    /// # Errors
    /// If it no longer checks.
    pub fn from_json(value: Value) -> Result<Self, DeclError> {
        let raw: RawAnnotationKind =
            serde_json::from_value(value).map_err(|e| DeclError::Syntax(e.to_string()))?;
        let name = raw.name.clone().ok_or_else(|| invalid("name", "missing"))?;
        Self::from_raw(&name, raw)
    }

    /// The kind as written, for comparing a registration with what is stored.
    #[must_use]
    pub const fn raw(&self) -> &RawAnnotationKind {
        &self.raw
    }

    /// Whether it may annotate an object of type `type_name`.
    #[must_use]
    pub fn applies_to(&self, type_name: &TypeName) -> bool {
        self.on.is_empty() || self.on.contains(type_name)
    }

    /// Checks a key: empty for a kind without keys; otherwise 1 to [`MAX_KEY_CHARS`]
    /// characters, without control characters.
    ///
    /// # Errors
    /// What is wrong with it.
    pub fn check_key(&self, key: &str) -> Result<(), String> {
        if !self.keyed {
            return if key.is_empty() {
                Ok(())
            } else {
                Err(format!("`{}` annotations have no key", self.name))
            };
        }
        let chars = key.chars().count();
        if chars == 0 || chars > MAX_KEY_CHARS || key.chars().any(char::is_control) {
            return Err(format!(
                "a key must be 1 to {MAX_KEY_CHARS} characters, without control characters"
            ));
        }
        Ok(())
    }

    /// When an annotation with `value` falls due: its `due` field, if the kind names one and
    /// the value has it. The value must already be checked, so the time is in canonical form.
    #[must_use]
    pub fn due_at(&self, value: &Value) -> Option<OffsetDateTime> {
        let field = self.due.as_ref()?;
        let text = value.get(field.as_str())?.as_str()?;
        OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339).ok()
    }

    /// Checks a value against the kind's fields, and returns it in canonical form with the
    /// references it holds, which the store checks the writer can see (spec 4.5).
    ///
    /// # Errors
    /// Every problem found, each with its path.
    pub fn check_value(&self, value: &Value) -> Result<(Value, Vec<Reference>), BodyErrors> {
        let fail = |message: String| {
            BodyErrors(vec![FieldError {
                path: String::new(),
                message,
            }])
        };
        let size = serde_json::to_vec(value).map_or(usize::MAX, |v| v.len());
        if size > MAX_VALUE_BYTES {
            return Err(fail(format!(
                "an annotation's value is at most {MAX_VALUE_BYTES} bytes; this is {size}"
            )));
        }
        let Value::Object(map) = value else {
            return Err(fail("an annotation's value must be an object".to_owned()));
        };
        let (mut errors, mut refs) = (Vec::new(), Vec::new());
        let checked: Map<String, Value> =
            check_record(&self.fields, map, "", &mut errors, &mut refs);
        if errors.is_empty() {
            Ok((Value::Object(checked), refs))
        } else {
            Err(BodyErrors(errors))
        }
    }
}

/// Checks that an audited kind holds no content: its fields are all enums, booleans or
/// datetimes, since the audit log never records content (decisions 0009 and 0066).
fn check_audit(at: &str, fields: &Fields) -> Result<(), DeclError> {
    match fields.iter().find(|(_, f)| {
        !matches!(
            f.kind,
            FieldKind::Enum { .. } | FieldKind::Boolean | FieldKind::DateTime
        )
    }) {
        Some((field, _)) => Err(invalid(
            format!("{at}.audit"),
            format!(
                "`{field}` may hold content, which the audit log never records: only enums, booleans and datetimes may be audited"
            ),
        )),
        None => Ok(()),
    }
}

/// Checks a kind's `due` field: the kind belongs to an app, which is called; each person holds
/// their own, for whom it acts; and the field is a datetime.
fn check_due(
    at: &str,
    field: &str,
    app: Option<&Namespace>,
    per: Per,
    fields: &Fields,
) -> Result<FieldName, DeclError> {
    let path = format!("{at}.due");
    if app.is_none() {
        return Err(invalid(
            path,
            "only a kind that belongs to an app may fall due, as the app is called",
        ));
    }
    if per != Per::Person {
        return Err(invalid(
            path,
            "only a kind each person holds may fall due, as the app acts for its holder",
        ));
    }
    let name: FieldName = field
        .parse()
        .map_err(|_| invalid(path.clone(), "not a field name"))?;
    match fields.get(&name) {
        Some(f) if matches!(f.kind, FieldKind::DateTime) => Ok(name),
        Some(_) => Err(invalid(path, format!("`{field}` is not a datetime field"))),
        None => Err(invalid(path, format!("the kind has no field `{field}`"))),
    }
}

/// One annotation, as stored and as synced (spec 8.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Annotation {
    /// Its id.
    pub id: AnnotationId,
    /// The object it is attached to.
    pub object: ObjectId,
    /// Its kind.
    pub kind: TypeName,
    /// The person it belongs to, or none for a kind with one per object.
    pub holder: Option<PrincipalId>,
    /// Tells apart several of one kind held by one holder; empty for a kind without keys.
    pub key: String,
    /// Seen by everyone who can view the object, or by its holder only.
    pub shared: bool,
    /// Its value, valid against its kind.
    pub value: Value,
    /// 1 when first set, and one more each time it is set again.
    pub version: u64,
    /// When it was last set.
    #[serde(with = "time::serde::rfc3339")]
    pub set_at: OffsetDateTime,
    /// Who last set it.
    pub set_by: PrincipalId,
}

/// A change to an annotation, as delivered to a client that may see it (decision 0028).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnnotationChange {
    /// It is now this. Applying it is idempotent by its id and version.
    Set(Annotation),
    /// It no longer exists.
    Cleared {
        /// The annotation.
        id: AnnotationId,
        /// The object it was attached to.
        object: ObjectId,
    },
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::Manifest;

    fn kind(toml_text: &str) -> Result<AnnotationKind, DeclError> {
        Manifest::parse(toml_text).map(|mut m| m.annotations.remove(0))
    }

    fn message(toml_text: &str) -> String {
        kind(toml_text).unwrap_err().to_string()
    }

    const REACTION: &str = r#"
[annotation."acme.reaction"]
shared = true
keyed = true
on = ["acme.message"]

[annotation."acme.reaction".fields]
note = { kind = "text", max = 10 }
"#;

    #[test]
    fn parses_a_kind_with_its_defaults() {
        let reaction = kind(REACTION).unwrap();
        assert_eq!(reaction.name.as_str(), "acme.reaction");
        assert!(reaction.shared && reaction.keyed);
        assert_eq!(reaction.per, Per::Person);
        assert_eq!(reaction.verb.as_deref(), Some("comment"));
        assert!(reaction.applies_to(&"acme.message".parse().unwrap()));
        assert!(!reaction.applies_to(&"acme.other".parse().unwrap()));
        let saved = kind("[annotation.\"acme.saved\"]\nshared = false\n").unwrap();
        assert!(!saved.shared && !saved.keyed);
        assert_eq!(saved.verb, None);
        assert!(saved.applies_to(&"acme.anything".parse().unwrap()));
        let pin =
            kind("[annotation.\"acme.pin\"]\nshared = true\nper = \"object\"\nverb = \"edit\"\n")
                .unwrap();
        assert_eq!(pin.per, Per::Object);
        assert_eq!(pin.verb.as_deref(), Some("edit"));
    }

    #[test]
    fn only_a_kind_without_content_is_audited() {
        let decision = |field: &str| {
            format!(
                "[annotation.\"acme.decision\"]\nshared = true\naudit = true\n\n[annotation.\"acme.decision\".fields]\n{field}\n"
            )
        };
        let audited = kind(&decision(
            "decision = { kind = \"enum\", options = [\"yes\", \"no\"], required = true }\nfinal = { kind = \"boolean\" }\nat = { kind = \"datetime\" }",
        ))
        .unwrap();
        assert!(audited.audit);
        assert!(!kind(REACTION).unwrap().audit);
        assert!(message(&decision("note = { kind = \"text\", max = 10 }")).contains("audit"));
    }

    #[test]
    fn an_apps_kind_may_fall_due_at_one_of_its_datetime_fields() {
        let remind = |due: &str, extra: &str| {
            format!(
                "[annotation.\"acme.remind\"]\napp = \"acme\"\nshared = false\ndue = \"{due}\"\n{extra}\n[annotation.\"acme.remind\".fields]\nat = {{ kind = \"datetime\", required = true }}\nnote = {{ kind = \"text\" }}\n"
            )
        };
        let kind = kind(&remind("at", "")).unwrap();
        assert_eq!(kind.due.as_ref().map(FieldName::as_str), Some("at"));
        let (value, _) = kind
            .check_value(&json!({ "at": "2026-11-20T10:00:00+01:00" }))
            .unwrap();
        assert_eq!(
            kind.due_at(&value),
            Some(time::macros::datetime!(2026-11-20 09:00 UTC))
        );
        assert_eq!(kind.due_at(&json!({})), None);
        assert!(message(&remind("note", "")).contains("not a datetime"));
        assert!(message(&remind("when", "")).contains("no field `when`"));
        assert!(
            message(&remind("at", "").replace("app = \"acme\"\n", ""))
                .contains("belongs to an app")
        );
        assert!(
            message(&remind("at", "per = \"object\"").replace("shared = false", "shared = true"))
                .contains("each person holds")
        );
        let again = AnnotationKind::from_json(kind.to_json()).unwrap();
        assert_eq!(again.due, kind.due);
    }

    #[test]
    fn round_trips_through_stored_json() {
        let reaction = kind(REACTION).unwrap();
        let again = AnnotationKind::from_json(reaction.to_json()).unwrap();
        assert_eq!(again.raw(), reaction.raw());
    }

    #[test]
    fn refuses_bad_kinds_with_a_path() {
        let cases = [
            (
                "[annotation.\"reaction\"]\nshared = true\n",
                "annotation.\"reaction\"",
            ),
            ("[annotation.\"acme.r\"]\n", "shared"),
            (
                "[annotation.\"acme.r\"]\nshared = false\nper = \"object\"\n",
                "must be shared",
            ),
            (
                "[annotation.\"acme.r\"]\nshared = false\nverb = \"view\"\n",
                "names no verb",
            ),
            (
                "[annotation.\"acme.r\"]\nshared = true\nverb = \"Bad Verb\"\n",
                "must be a verb",
            ),
            (
                "[annotation.\"acme.r\"]\nshared = true\non = [\"x\"]\n",
                "on[0]",
            ),
            (
                "[annotation.\"acme.r\"]\nshared = true\non = [\"a.b\", \"a.b\"]\n",
                "twice",
            ),
            (
                "[annotation.\"acme.r\"]\nshared = true\ncolour = 1\n",
                "colour",
            ),
            (
                "[annotation.\"acme.r\"]\nshared = true\nper = \"team\"\n",
                "team",
            ),
            (
                "[annotation.\"acme.r\"]\nshared = true\n[annotation.\"acme.r\".fields]\nf = { kind = \"text\", column = true }\n",
                "fields.f.column",
            ),
        ];
        for (text, needle) in cases {
            let error = message(text);
            assert!(error.contains(needle), "{text}: {error}");
        }
    }

    #[test]
    fn checks_keys() {
        let reaction = kind(REACTION).unwrap();
        assert!(reaction.check_key("👍").is_ok());
        assert!(reaction.check_key(&"x".repeat(MAX_KEY_CHARS)).is_ok());
        for bad in ["", "a\nb", &"x".repeat(MAX_KEY_CHARS + 1)] {
            assert!(reaction.check_key(bad).is_err(), "{bad:?}");
        }
        let saved = kind("[annotation.\"acme.saved\"]\nshared = false\n").unwrap();
        assert!(saved.check_key("").is_ok());
        assert!(saved.check_key("x").is_err());
    }

    #[test]
    fn checks_values() {
        let reaction = kind(REACTION).unwrap();
        assert_eq!(reaction.check_value(&json!({})).unwrap().0, json!({}));
        assert_eq!(
            reaction.check_value(&json!({ "note": "nice" })).unwrap().0,
            json!({ "note": "nice" })
        );
        for bad in [
            json!("x"),
            json!(null),
            json!({ "note": "far too long" }),
            json!({ "other": 1 }),
        ] {
            assert!(reaction.check_value(&bad).is_err(), "{bad}");
        }
        let draft = kind("[annotation.\"acme.draft\"]\nshared = false\n[annotation.\"acme.draft\".fields]\nbody = { kind = \"markdown\" }\n").unwrap();
        let big = json!({ "body": "x".repeat(MAX_VALUE_BYTES) });
        let error = draft.check_value(&big).unwrap_err().to_string();
        assert!(error.contains("at most"), "{error}");
    }

    #[test]
    fn values_report_their_references() {
        let reminder = kind("[annotation.\"acme.reminder\"]\nshared = false\n[annotation.\"acme.reminder\".fields]\nabout = { kind = \"ref\" }\n").unwrap();
        let id = ObjectId::generate();
        let (_, refs) = reminder.check_value(&json!({ "about": id })).unwrap();
        assert!(matches!(&refs[..], [Reference::Object { id: found, .. }] if *found == id));
    }
}
