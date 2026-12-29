//! Type declarations: fields, capabilities, lifecycle and verbs (spec 4.4).
//!
//! A declaration is written in a plugin manifest as TOML, in the shape of spec 4.4's example,
//! and stored by the server as JSON in the same shape. Both go through [`TypeDecl::from_raw`],
//! so one set of checks applies to every declaration, built-in or not.

use std::collections::{BTreeMap, BTreeSet};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::decimal::Decimal;
use crate::names::{FieldName, NameError, Namespace, RoleName, TypeName, TypeRef, Verb};
use crate::rich_text::MAX_RICH_TEXT_CHARS;

/// The most fields a declaration may have, counting fields inside records.
pub const MAX_FIELDS: usize = 256;
/// How deeply lists and records may nest.
pub const MAX_NESTING: usize = 8;
/// The most options an enum or tags field may list.
pub const MAX_OPTIONS: usize = 1000;
/// The longest text value any field allows, in characters.
pub const MAX_TEXT_CHARS: u64 = 1_000_000;
/// The longest validation pattern.
pub const MAX_PATTERN_LEN: usize = 1024;
/// The most states a lifecycle may have.
pub const MAX_STATES: usize = 64;

/// Why a declaration was refused. `path` names the part at fault, such as `fields.title.max`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DeclError {
    /// The TOML or JSON could not be read, or has keys this format does not know.
    #[error("{0}")]
    Syntax(String),
    /// A name in the declaration is malformed.
    #[error("{path}: {source}")]
    Name {
        /// Where the bad name is.
        path: String,
        /// What is wrong with it.
        source: NameError,
    },
    /// The declaration is well-formed but not allowed.
    #[error("{path}: {message}")]
    Invalid {
        /// Where the problem is.
        path: String,
        /// What is wrong.
        message: String,
    },
}

pub(crate) fn invalid(path: impl Into<String>, message: impl Into<String>) -> DeclError {
    DeclError::Invalid {
        path: path.into(),
        message: message.into(),
    }
}

pub(crate) fn name<T: std::str::FromStr<Err = NameError>>(
    path: &str,
    s: &str,
) -> Result<T, DeclError> {
    s.parse().map_err(|source| DeclError::Name {
        path: path.to_owned(),
        source,
    })
}

// ---------------------------------------------------------------------------------------------
// The raw shape: what a manifest or the `types` table holds.

/// A type declaration as written: the TOML of a manifest, or the JSON the server stores.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawTypeDecl {
    /// The type's name. In a manifest it is the table key instead (`[type."acme.ticket"]`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The type's version, 1 or more.
    pub version: u32,
    /// The app whose actions alone write objects of this type, such as `coldline.chat`
    /// (decision 0052). The type must be in its namespace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// What the object can do.
    #[serde(default)]
    pub capabilities: RawCapabilities,
    /// Named states and allowed transitions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifecycle: Option<RawLifecycle>,
    /// Permission verbs the type adds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub verbs: Vec<String>,
    /// Containers this type can live in, besides those that list it (decision 0007).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parents: Vec<String>,
    /// The body's fields.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, RawField>,
}

/// Capabilities as written.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawCapabilities {
    /// Present for containers: the types it holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container: Option<Vec<String>>,
    /// `full`, `edits` or `none` (the default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub versioned: Option<String>,
    /// The body is CRDT state edited live.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub collaborative: bool,
    /// Can hold comment threads.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub commentable: bool,
    /// Whether creators keep `edit` and `delete` on what they create (spec 4.12). On when
    /// absent; `false` turns the author grant off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_grant: Option<bool>,
    /// For a container, the verb on it that creates a child of a given type, where it is not
    /// `create_child`: `comment`, for a reply (decision 0052), or `edit` (decision 0111).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub create: BTreeMap<String, String>,
    /// For a container, how many of its newest children a sync snapshot holds, each with
    /// everything below it; older ones are fetched a page at a time (spec 5.6, decision 0054).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<u32>,
    /// For a container, whether it is in the navigation tree; on when absent. A message, which
    /// holds its replies, is not (decision 0054).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub navigation: Option<bool>,
    /// A system integer field the store fills as it makes the object: one more than the
    /// highest among its siblings of the type, such as an issue's number (decision 0104).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numbered: Option<String>,
}

/// A lifecycle as written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawLifecycle {
    /// The states, in order.
    pub states: Vec<String>,
    /// The state a new object starts in.
    pub initial: String,
    /// Allowed `[from, to]` moves. When absent, any state can move to any other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transitions: Option<Vec<(String, String)>>,
}

/// A field as written, for example `{ kind = "text", required = true, max = 200 }`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "the field as written in a manifest, one flag per key"
)]
pub struct RawField {
    /// The field kind: `text`, `integer`, `enum`, `list` and so on.
    pub kind: String,
    /// The field must have a value.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
    /// The value used when none is given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    /// Included in search (spec 4.15).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub searchable: bool,
    /// Copied into an indexed column (spec 4.6).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub column: bool,
    /// Lower bound: characters for text, value for numbers and durations, items for lists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<Value>,
    /// Upper bound, in the same units as `min`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<Value>,
    /// A regular expression that a text value must match in full.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    /// The options of an enum or tags field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<String>>,
    /// The types a reference may point at: one name or a list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<OneOrMany>,
    /// The item of a list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<Box<RawField>>,
    /// The fields of an embedded record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<BTreeMap<String, RawField>>,
    /// The role that the people and groups in this field hold on the object, an implicit
    /// grant (spec 4.12, decision 0030). Only on a top-level principal field or list of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grants: Option<String>,
    /// Kept from everyone but the object's creator and owner; each person or group in it sees
    /// only their own entry, as with Bcc (spec 4.12, decision 0030). Only on a granting field.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Written only by the platform, never by a client or app: a file's size and hash
    /// (decision 0031). Only on a top-level field of a built-in type.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub system: bool,
    /// The object it names may pass on what it attaches: the writer may attach those files
    /// without `share` on them, as a forward carries what it forwards (decision 0077). Only on
    /// a top-level `ref` field.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub passes_attachments: bool,
    /// It may name external contacts as well as people and groups, as a mail item's
    /// addressing fields do (spec 4.8). Only on a principal field or list of them, of a type or
    /// an annotation kind, not inside a record;
    /// every other field refuses a contact.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub contacts: bool,
}

/// One string or a list of strings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OneOrMany {
    /// A single value.
    One(String),
    /// Several values.
    Many(Vec<String>),
}

impl OneOrMany {
    fn into_vec(self) -> Vec<String> {
        match self {
            Self::One(s) => vec![s],
            Self::Many(v) => v,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The checked shape.

/// A checked type declaration.
#[derive(Debug, Clone)]
pub struct TypeDecl {
    /// The type's name and version.
    pub type_ref: TypeRef,
    /// The app whose actions alone write objects of this type (decision 0052).
    pub app: Option<Namespace>,
    /// What the object can do.
    pub capabilities: Capabilities,
    /// Named states and allowed transitions.
    pub lifecycle: Option<Lifecycle>,
    /// Permission verbs the type adds.
    pub verbs: BTreeSet<Verb>,
    /// Containers this type can live in, besides those that list it.
    pub parents: BTreeSet<TypeName>,
    /// The body's fields.
    pub fields: Fields,
    raw: RawTypeDecl,
}

/// What an object can do (spec 4.4).
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is a capability a declaration turns on or off, as spec 4.4 lists them"
)]
pub struct Capabilities {
    /// For containers, the types it holds. `None` means it holds nothing.
    pub container: Option<BTreeSet<TypeName>>,
    /// How much history is kept.
    pub versioned: Versioned,
    /// The content is a collaborative document beside the body, edited live (spec 5.8,
    /// decision 0107).
    pub collaborative: bool,
    /// Can hold comment threads.
    pub commentable: bool,
    /// Creators keep `edit` and `delete` on what they create (spec 4.12).
    pub author_grant: bool,
    /// The verb on this container that creates a child of each listed type, where it is not
    /// `create_child` (decision 0052).
    pub create: BTreeMap<TypeName, CreateVerb>,
    /// For a container, how many of its newest children a sync snapshot holds (decision 0054).
    pub window: Option<u32>,
    /// Whether it is in the navigation tree: a container whose type does not turn it off.
    pub navigation: bool,
    /// The system integer field the store numbers each new object in, among its siblings of
    /// the type (decision 0104).
    pub numbered: Option<FieldName>,
}

/// The most children a container's sync window may hold.
pub const MAX_WINDOW: u32 = 10_000;

/// The verb on a container that creates a child in it (decision 0052).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreateVerb {
    /// `create_child`: the default.
    CreateChild,
    /// `comment`: a reply is a comment on what it answers.
    Comment,
    /// `edit`: what only those who may change the container may add, such as a space's
    /// templates (decision 0111).
    Edit,
}

/// How much history a type keeps (spec 4.4, 4.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Versioned {
    /// Every version, in full.
    Full,
    /// A log of what changed in each edit.
    Edits,
    /// No history.
    None,
}

/// Named states and allowed moves between them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lifecycle {
    /// The states, in declaration order.
    pub states: Vec<String>,
    /// The state a new object starts in.
    pub initial: String,
    /// Allowed moves; `None` allows any.
    pub transitions: Option<BTreeSet<(String, String)>>,
}

impl Lifecycle {
    /// May an object move from `from` to `to`?
    #[must_use]
    pub fn allows(&self, from: &str, to: &str) -> bool {
        from != to
            && self.states.iter().any(|s| s == to)
            && self
                .transitions
                .as_ref()
                .is_none_or(|t| t.contains(&(from.to_owned(), to.to_owned())))
    }
}

/// A set of named fields.
pub type Fields = BTreeMap<FieldName, Field>;

/// One field of a body.
#[derive(Debug, Clone)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent declarations, one per key of the field's TOML"
)]
pub struct Field {
    /// What values it holds.
    pub kind: FieldKind,
    /// It must have a value.
    pub required: bool,
    /// The value used when none is given. Already checked against `kind`.
    pub default: Option<Value>,
    /// Included in search.
    pub searchable: bool,
    /// Copied into an indexed column.
    pub column: bool,
    /// The role the principals in it hold on the object, if it grants one (spec 4.12,
    /// decision 0030).
    pub grants: Option<Granting>,
    /// Written only by the platform (decision 0031).
    pub system: bool,
    /// The writer may attach, without `share`, the files the object it names attaches
    /// (decision 0077).
    pub passes_attachments: bool,
    /// It may name external contacts (spec 4.8); no other field may.
    pub contacts: bool,
}

impl Field {
    /// Whether the field is hidden (decision 0030).
    #[must_use]
    pub fn is_hidden(&self) -> bool {
        self.grants.as_ref().is_some_and(|g| g.hidden)
    }
}

/// What a granting field gives (spec 4.12, decision 0030).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Granting {
    /// The role its principals hold on the object.
    pub role: RoleName,
    /// Whether the field is hidden: seen whole only by the object's creator and owner, and by
    /// each principal in it only as far as it names them (Bcc).
    pub hidden: bool,
}

/// The kinds of field in spec 4.4. Rich text arrives after Phase 0 Spike 3 (decision 0007).
#[derive(Debug, Clone)]
pub enum FieldKind {
    /// Plain text, with optional length limits (in characters) and a pattern.
    Text {
        /// Fewest characters.
        min: u64,
        /// Most characters.
        max: u64,
        /// Must match in full.
        pattern: Option<Pattern>,
    },
    /// Markdown text.
    Markdown {
        /// Most characters.
        max: u64,
    },
    /// A Scribant Rich Text document (spec 8.1, decision 0027).
    RichText {
        /// Most characters, counted as [`crate::rich_text`] counts them.
        max: u64,
    },
    /// A 64-bit integer, written as a JSON number.
    Integer {
        /// Smallest value.
        min: Option<i64>,
        /// Largest value.
        max: Option<i64>,
    },
    /// An exact decimal, written as a string such as `"12.50"`.
    Decimal {
        /// Smallest value.
        min: Option<Decimal>,
        /// Largest value.
        max: Option<Decimal>,
    },
    /// `true` or `false`.
    Boolean,
    /// A calendar date, `YYYY-MM-DD`.
    Date,
    /// A moment in time, RFC 3339 with an offset, such as `2026-11-12T09:30:00Z`.
    DateTime,
    /// A length of time in whole milliseconds, written as a JSON integer.
    Duration {
        /// Shortest, in milliseconds.
        min: u64,
        /// Longest, in milliseconds.
        max: Option<u64>,
    },
    /// One of a fixed set of options.
    Enum {
        /// The options.
        options: BTreeSet<String>,
    },
    /// A set of distinct tags, optionally from a fixed set.
    Tags {
        /// The allowed tags, if fixed.
        options: Option<BTreeSet<String>>,
        /// Most tags.
        max: Option<u64>,
    },
    /// A reference to another object, by id.
    Ref {
        /// The types it may point at; empty allows any.
        to: BTreeSet<TypeName>,
    },
    /// A reference to a principal, by id.
    Principal,
    /// A reference to a file object, by id.
    File,
    /// A list of values of one kind.
    List {
        /// The item's kind.
        of: Box<FieldKind>,
        /// Fewest items.
        min: u64,
        /// Most items.
        max: Option<u64>,
    },
    /// An embedded record: a group of fields.
    Record {
        /// The record's fields.
        fields: Fields,
    },
}

/// A compiled validation pattern. Matching uses the `regex` crate, which runs in linear time,
/// so a declared pattern cannot be used to slow the server down.
#[derive(Debug, Clone)]
pub struct Pattern {
    source: String,
    regex: Regex,
}

impl Pattern {
    /// The pattern as declared.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.source
    }

    /// Does `text` match the whole pattern?
    #[must_use]
    pub fn matches(&self, text: &str) -> bool {
        self.regex.is_match(text)
    }
}

impl FieldKind {
    fn label(&self) -> &'static str {
        match self {
            Self::Text { .. } => "text",
            Self::Markdown { .. } => "markdown",
            Self::RichText { .. } => "rich_text",
            Self::Integer { .. } => "integer",
            Self::Decimal { .. } => "decimal",
            Self::Boolean => "boolean",
            Self::Date => "date",
            Self::DateTime => "datetime",
            Self::Duration { .. } => "duration",
            Self::Enum { .. } => "enum",
            Self::Tags { .. } => "tags",
            Self::Ref { .. } => "ref",
            Self::Principal => "principal",
            Self::File => "file",
            Self::List { .. } => "list",
            Self::Record { .. } => "record",
        }
    }

    /// Is it a principal, or a list of them?
    fn holds_principals(&self) -> bool {
        match self {
            Self::Principal => true,
            Self::List { of, .. } => matches!(**of, Self::Principal),
            _ => false,
        }
    }

    /// Can a value of this kind be copied into an indexed column?
    fn columnable(&self) -> bool {
        !matches!(
            self,
            Self::Markdown { .. }
                | Self::RichText { .. }
                | Self::Tags { .. }
                | Self::List { .. }
                | Self::Record { .. }
        )
    }

    /// Does a value of this kind carry text worth searching?
    fn searchable(&self) -> bool {
        match self {
            Self::Text { .. }
            | Self::Markdown { .. }
            | Self::RichText { .. }
            | Self::Enum { .. }
            | Self::Tags { .. } => true,
            Self::List { of, .. } => of.searchable(),
            _ => false,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Checking.

impl TypeDecl {
    /// Reads a declaration stored as JSON.
    ///
    /// # Errors
    /// If the JSON is malformed or the declaration is not allowed.
    pub fn from_json(value: Value) -> Result<Self, DeclError> {
        let raw: RawTypeDecl =
            serde_json::from_value(value).map_err(|e| DeclError::Syntax(e.to_string()))?;
        Self::from_raw(raw)
    }

    /// The declaration as JSON, in the raw shape, for storage.
    #[must_use]
    pub fn to_json(&self) -> Value {
        // A RawTypeDecl is plain data; serialising it cannot fail.
        serde_json::to_value(&self.raw).unwrap_or(Value::Null)
    }

    /// The declaration as written.
    #[must_use]
    pub fn raw(&self) -> &RawTypeDecl {
        &self.raw
    }

    /// Checks a raw declaration.
    ///
    /// # Errors
    /// The first problem found, with the path of the part at fault.
    pub fn from_raw(raw: RawTypeDecl) -> Result<Self, DeclError> {
        let type_name: TypeName = name(
            "name",
            raw.name
                .as_deref()
                .ok_or_else(|| invalid("name", "missing"))?,
        )?;
        if raw.version == 0 {
            return Err(invalid("version", "must be 1 or more"));
        }

        let caps = &raw.capabilities;
        if caps.collaborative && !type_name.is_builtin() {
            // A collaborative body follows Tiptap's schema, which only Scribant's own editor
            // knows until plugins can declare one (decision 0107).
            return Err(invalid(
                "capabilities.collaborative",
                "only Scribant's own types are collaborative (decision 0107)",
            ));
        }
        if caps.collaborative && caps.container.is_some() {
            return Err(invalid(
                "capabilities.collaborative",
                "a collaborative type is not a container: what it holds is in its document",
            ));
        }
        let container = caps
            .container
            .as_ref()
            .map(|names| {
                names
                    .iter()
                    .enumerate()
                    .map(|(i, n)| name::<TypeName>(&format!("capabilities.container[{i}]"), n))
                    .collect::<Result<BTreeSet<_>, _>>()
            })
            .transpose()?;
        let versioned = match caps.versioned.as_deref() {
            None | Some("none") => Versioned::None,
            Some("edits") => Versioned::Edits,
            Some("full") => Versioned::Full,
            Some(other) => {
                return Err(invalid(
                    "capabilities.versioned",
                    format!("`{other}` is not one of `full`, `edits`, `none`"),
                ));
            }
        };

        let lifecycle = raw.lifecycle.as_ref().map(check_lifecycle).transpose()?;

        let app = raw
            .app
            .as_deref()
            .map(|a| owning_app("app", a, type_name.as_str()))
            .transpose()?;

        let create = check_create(&caps.create, container.as_ref(), &type_name)?;
        let (window, navigation) = check_listing(caps, container.is_some())?;

        let verbs = raw
            .verbs
            .iter()
            .enumerate()
            .map(|(i, v)| name::<Verb>(&format!("verbs[{i}]"), v))
            .collect::<Result<BTreeSet<_>, _>>()?;
        if verbs.len() != raw.verbs.len() {
            return Err(invalid("verbs", "lists a verb twice"));
        }

        let parents = raw
            .parents
            .iter()
            .enumerate()
            .map(|(i, p)| name::<TypeName>(&format!("parents[{i}]"), p))
            .collect::<Result<BTreeSet<_>, _>>()?;
        if parents.contains(&type_name) && container.is_none() {
            return Err(invalid(
                "parents",
                "a type can only be its own parent if it is a container",
            ));
        }

        let mut count = 0;
        let fields = check_fields("fields", &raw.fields, 0, true, &mut count)?;
        check_field_rules(&type_name, container.is_some(), &fields)?;
        let numbered = check_numbered(caps.numbered.as_deref(), &fields)?;

        Ok(Self {
            type_ref: type_name.at(raw.version),
            capabilities: Capabilities {
                container,
                versioned,
                collaborative: caps.collaborative,
                commentable: caps.commentable,
                author_grant: caps.author_grant.unwrap_or(true),
                create,
                window,
                navigation,
                numbered,
            },
            app,
            lifecycle,
            verbs,
            parents,
            fields,
            raw,
        })
    }

    /// The verb on this container that creates a child of type `child`.
    #[must_use]
    pub fn create_verb(&self, child: &TypeName) -> CreateVerb {
        self.capabilities
            .create
            .get(child)
            .copied()
            .unwrap_or(CreateVerb::CreateChild)
    }

    /// Is this type a container?
    #[must_use]
    pub fn is_container(&self) -> bool {
        self.capabilities.container.is_some()
    }

    /// The fields that grant a role (spec 4.12, decision 0030), with the role each grants.
    pub fn granting_fields(&self) -> impl Iterator<Item = (&FieldName, &Field, &Granting)> {
        self.fields
            .iter()
            .filter_map(|(name, field)| field.grants.as_ref().map(|g| (name, field, g)))
    }

    /// The first system field `body` sets, if any: a client or app may not set one
    /// (decision 0031).
    #[must_use]
    pub fn system_field_in(&self, body: &serde_json::Map<String, Value>) -> Option<&FieldName> {
        self.fields
            .iter()
            .find(|(name, field)| field.system && body.contains_key(name.as_str()))
            .map(|(name, _)| name)
    }

    /// Whether any field is hidden (decision 0030).
    #[must_use]
    pub fn has_hidden_fields(&self) -> bool {
        self.fields.values().any(Field::is_hidden)
    }
}

/// What fields a type may have, beyond each field's own checks: system fields only on the
/// platform's types (decision 0031), and hidden fields only on leaves (decision 0030).
fn check_field_rules(
    type_name: &TypeName,
    container: bool,
    fields: &Fields,
) -> Result<(), DeclError> {
    if !type_name.is_builtin()
        && let Some((name, _)) = fields.iter().find(|(_, f)| f.system)
    {
        return Err(invalid(
            format!("fields.{name}.system"),
            "only built-in types have system fields",
        ));
    }
    // Stopping inheritance below a container can copy what it holds into explicit grants,
    // which its managers see; a hidden field's people must never become visible that way, so
    // only leaf types, such as a mail item, may hide one.
    if container && let Some((name, _)) = fields.iter().find(|(_, f)| f.is_hidden()) {
        return Err(invalid(
            format!("fields.{name}.hidden"),
            "a container cannot have a hidden field",
        ));
    }
    Ok(())
}

/// A container's sync window and whether it is in the navigation tree (decision 0054). Both
/// are for containers only, and a window holds 1 to [`MAX_WINDOW`] children.
fn check_listing(
    caps: &RawCapabilities,
    container: bool,
) -> Result<(Option<u32>, bool), DeclError> {
    if !container {
        if caps.window.is_some() {
            return Err(invalid(
                "capabilities.window",
                "only a container has a window",
            ));
        }
        if caps.navigation.is_some() {
            return Err(invalid(
                "capabilities.navigation",
                "only a container is in the navigation tree",
            ));
        }
        return Ok((None, false));
    }
    if let Some(window) = caps.window
        && !(1..=MAX_WINDOW).contains(&window)
    {
        return Err(invalid(
            "capabilities.window",
            format!("must be 1 to {MAX_WINDOW}"),
        ));
    }
    Ok((caps.window, caps.navigation.unwrap_or(true)))
}

/// The verbs a container names for creating its children (decision 0052): each child must be
/// a type it holds, and each verb `comment`, `create_child` or `edit` (decision 0111).
fn check_create(
    raw: &BTreeMap<String, String>,
    container: Option<&BTreeSet<TypeName>>,
    type_name: &TypeName,
) -> Result<BTreeMap<TypeName, CreateVerb>, DeclError> {
    let mut create = BTreeMap::new();
    for (child, verb) in raw {
        let path = format!("capabilities.create.\"{child}\"");
        let child: TypeName = name(&path, child)?;
        let held = container.is_some_and(|c| c.contains(&child))
            || child == *type_name && container.is_some();
        if !held {
            return Err(invalid(path, "names a type this container does not hold"));
        }
        let verb = match verb.as_str() {
            "comment" => CreateVerb::Comment,
            "create_child" => CreateVerb::CreateChild,
            "edit" => CreateVerb::Edit,
            other => {
                return Err(invalid(
                    path,
                    format!("`{other}` is not `comment`, `create_child` or `edit`"),
                ));
            }
        };
        create.insert(child, verb);
    }
    Ok(create)
}

/// The app named by a type or kind's `app`: a namespace that holds `item` (decision 0052).
pub(crate) fn owning_app(path: &str, app: &str, item: &str) -> Result<Namespace, DeclError> {
    let app: Namespace = name(path, app)?;
    if !item
        .strip_prefix(app.as_str())
        .is_some_and(|rest| rest.starts_with('.'))
    {
        return Err(invalid(
            path,
            format!("`{item}` is not in the app's namespace"),
        ));
    }
    Ok(app)
}

/// The field a type is numbered in: an integer that only the platform writes, which the store
/// fills (decision 0104).
fn check_numbered(numbered: Option<&str>, fields: &Fields) -> Result<Option<FieldName>, DeclError> {
    let Some(numbered) = numbered else {
        return Ok(None);
    };
    let field_name = name::<FieldName>("capabilities.numbered", numbered)?;
    match fields.get(&field_name) {
        Some(field) if matches!(field.kind, FieldKind::Integer { .. }) && field.system => {
            Ok(Some(field_name))
        }
        Some(_) => Err(invalid(
            "capabilities.numbered",
            format!("`{numbered}` must be a system integer field"),
        )),
        None => Err(invalid(
            "capabilities.numbered",
            format!("`{numbered}` is not a field of the type"),
        )),
    }
}

fn check_lifecycle(raw: &RawLifecycle) -> Result<Lifecycle, DeclError> {
    if raw.states.is_empty() || raw.states.len() > MAX_STATES {
        return Err(invalid(
            "lifecycle.states",
            format!("needs between 1 and {MAX_STATES} states"),
        ));
    }
    let mut seen = BTreeSet::new();
    for (i, state) in raw.states.iter().enumerate() {
        name::<FieldName>(&format!("lifecycle.states[{i}]"), state)?;
        if !seen.insert(state.as_str()) {
            return Err(invalid(
                format!("lifecycle.states[{i}]"),
                format!("`{state}` is listed twice"),
            ));
        }
    }
    if !seen.contains(raw.initial.as_str()) {
        return Err(invalid(
            "lifecycle.initial",
            format!("`{}` is not one of the states", raw.initial),
        ));
    }
    let transitions = raw
        .transitions
        .as_ref()
        .map(|list| {
            list.iter()
                .enumerate()
                .map(|(i, (from, to))| {
                    for s in [from, to] {
                        if !seen.contains(s.as_str()) {
                            return Err(invalid(
                                format!("lifecycle.transitions[{i}]"),
                                format!("`{s}` is not one of the states"),
                            ));
                        }
                    }
                    if from == to {
                        return Err(invalid(
                            format!("lifecycle.transitions[{i}]"),
                            "a state cannot move to itself",
                        ));
                    }
                    Ok((from.clone(), to.clone()))
                })
                .collect::<Result<BTreeSet<_>, _>>()
        })
        .transpose()?;
    Ok(Lifecycle {
        states: raw.states.clone(),
        initial: raw.initial.clone(),
        transitions,
    })
}

pub(crate) fn check_fields(
    path: &str,
    raw: &BTreeMap<String, RawField>,
    depth: usize,
    top_level: bool,
    count: &mut usize,
) -> Result<Fields, DeclError> {
    let mut fields = Fields::new();
    for (key, raw_field) in raw {
        let field_path = format!("{path}.{key}");
        let field_name: FieldName = name(&field_path, key)?;
        *count += 1;
        if *count > MAX_FIELDS {
            return Err(invalid(
                field_path,
                format!(
                    "a type may have at most {MAX_FIELDS} fields, counting fields inside records"
                ),
            ));
        }
        fields.insert(
            field_name,
            check_field(&field_path, raw_field, depth, top_level, count)?,
        );
    }
    Ok(fields)
}

fn check_field(
    path: &str,
    raw: &RawField,
    depth: usize,
    top_level: bool,
    count: &mut usize,
) -> Result<Field, DeclError> {
    let kind = check_kind(path, raw, depth, count)?;
    if raw.column && !top_level {
        return Err(invalid(
            format!("{path}.column"),
            "only top-level fields can be columns",
        ));
    }
    if raw.column && !kind.columnable() {
        return Err(invalid(
            format!("{path}.column"),
            format!("a {} field cannot be a column", kind.label()),
        ));
    }
    if raw.searchable && !kind.searchable() {
        return Err(invalid(
            format!("{path}.searchable"),
            format!("a {} field has no text to search", kind.label()),
        ));
    }
    let default = match &raw.default {
        None => None,
        Some(value) => {
            let mut errors = Vec::new();
            let mut refs = Vec::new();
            let value = crate::validate::check_value(
                &kind,
                value,
                &format!("{path}.default"),
                &mut errors,
                &mut refs,
            );
            if let Some(first) = errors.into_iter().next() {
                return Err(invalid(format!("{path}.default"), first.message));
            }
            Some(value)
        }
    };
    let grants = check_granting(path, raw, &kind, top_level)?;
    if raw.system && (!top_level || raw.default.is_some() || grants.is_some()) {
        return Err(invalid(
            format!("{path}.system"),
            "only a top-level field with no default and no grant can be a system field",
        ));
    }
    if raw.passes_attachments && !(top_level && matches!(kind, FieldKind::Ref { .. })) {
        return Err(invalid(
            format!("{path}.passes_attachments"),
            "only a top-level ref field can pass on what the object it names attaches",
        ));
    }
    // A type's or an annotation kind's own field: depth 0, not inside a record.
    if raw.contacts && !(depth == 0 && kind.holds_principals()) {
        return Err(invalid(
            format!("{path}.contacts"),
            "only a principal field, or a list of them, outside a record, can name external contacts",
        ));
    }
    Ok(Field {
        kind,
        required: raw.required,
        default,
        searchable: raw.searchable,
        column: raw.column,
        grants,
        system: raw.system,
        passes_attachments: raw.passes_attachments,
        contacts: raw.contacts,
    })
}

/// Checks `grants` and `hidden` (spec 4.12, decision 0030): a granting field is a top-level
/// principal field or list of them, with no default, naming a role other than Owner, which
/// comes only from the owner field. A hidden field grants, and is never a column.
fn check_granting(
    path: &str,
    raw: &RawField,
    kind: &FieldKind,
    top_level: bool,
) -> Result<Option<Granting>, DeclError> {
    let Some(role) = &raw.grants else {
        if raw.hidden {
            return Err(invalid(
                format!("{path}.hidden"),
                "only a field that grants a role can be hidden",
            ));
        }
        return Ok(None);
    };
    let at = format!("{path}.grants");
    if !top_level {
        return Err(invalid(at, "only top-level fields can grant a role"));
    }
    if !kind.holds_principals() {
        return Err(invalid(
            at,
            "only a principal field, or a list of them, can grant a role",
        ));
    }
    if raw.default.is_some() {
        return Err(invalid(
            format!("{path}.default"),
            "a field that grants a role has no default, so nobody gains access unasked",
        ));
    }
    let role: RoleName = name(&at, role)?;
    if role.as_str() == OWNER_ROLE {
        return Err(invalid(
            at,
            "the Owner role comes only from the owner field (spec 4.12)",
        ));
    }
    if raw.hidden && raw.column {
        return Err(invalid(
            format!("{path}.column"),
            "a hidden field cannot be a column, which queries could read",
        ));
    }
    Ok(Some(Granting {
        role,
        hidden: raw.hidden,
    }))
}

/// The Owner role, which only the owner field gives (spec 4.12).
const OWNER_ROLE: &str = "coldline.owner";

/// Which bound and option keys each kind accepts, so a stray key is an error, not ignored.
fn allow_keys(path: &str, raw: &RawField, kind: &str, allowed: &[&str]) -> Result<(), DeclError> {
    let present = [
        ("min", raw.min.is_some()),
        ("max", raw.max.is_some()),
        ("pattern", raw.pattern.is_some()),
        ("options", raw.options.is_some()),
        ("to", raw.to.is_some()),
        ("of", raw.of.is_some()),
        ("fields", raw.fields.is_some()),
    ];
    for (key, is_present) in present {
        if is_present && !allowed.contains(&key) {
            return Err(invalid(
                format!("{path}.{key}"),
                format!("a {kind} field does not take `{key}`"),
            ));
        }
    }
    Ok(())
}

fn as_u64(path: &str, key: &str, value: Option<&Value>) -> Result<Option<u64>, DeclError> {
    value
        .map(|v| {
            v.as_u64().ok_or_else(|| {
                invalid(format!("{path}.{key}"), "must be a whole number, 0 or more")
            })
        })
        .transpose()
}

fn as_i64(path: &str, key: &str, value: Option<&Value>) -> Result<Option<i64>, DeclError> {
    value
        .map(|v| {
            v.as_i64()
                .ok_or_else(|| invalid(format!("{path}.{key}"), "must be a whole number"))
        })
        .transpose()
}

fn as_decimal(path: &str, key: &str, value: Option<&Value>) -> Result<Option<Decimal>, DeclError> {
    value
        .map(|v| {
            let text = match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            };
            text.parse::<Decimal>()
                .map_err(|e| invalid(format!("{path}.{key}"), e.to_string()))
        })
        .transpose()
}

fn ordered<T: PartialOrd>(path: &str, min: Option<&T>, max: Option<&T>) -> Result<(), DeclError> {
    match (min, max) {
        (Some(min), Some(max)) if min > max => {
            Err(invalid(format!("{path}.min"), "is greater than `max`"))
        }
        _ => Ok(()),
    }
}

fn check_options(path: &str, options: &[String]) -> Result<BTreeSet<String>, DeclError> {
    if options.is_empty() || options.len() > MAX_OPTIONS {
        return Err(invalid(
            format!("{path}.options"),
            format!("needs between 1 and {MAX_OPTIONS} options"),
        ));
    }
    let mut set = BTreeSet::new();
    for (i, option) in options.iter().enumerate() {
        if option.is_empty() || option.chars().count() > 200 {
            return Err(invalid(
                format!("{path}.options[{i}]"),
                "options must be 1 to 200 characters",
            ));
        }
        if !set.insert(option.clone()) {
            return Err(invalid(
                format!("{path}.options[{i}]"),
                format!("`{option}` is listed twice"),
            ));
        }
    }
    Ok(set)
}

#[allow(
    clippy::too_many_lines,
    reason = "one arm per field kind; splitting it would scatter the rules"
)]
fn check_kind(
    path: &str,
    raw: &RawField,
    depth: usize,
    count: &mut usize,
) -> Result<FieldKind, DeclError> {
    let kind = raw.kind.as_str();
    let kind_path = format!("{path}.kind");
    Ok(match kind {
        "text" => {
            allow_keys(path, raw, kind, &["min", "max", "pattern"])?;
            let min = as_u64(path, "min", raw.min.as_ref())?.unwrap_or(0);
            let max = as_u64(path, "max", raw.max.as_ref())?.unwrap_or(MAX_TEXT_CHARS);
            if max > MAX_TEXT_CHARS {
                return Err(invalid(
                    format!("{path}.max"),
                    format!("at most {MAX_TEXT_CHARS} characters"),
                ));
            }
            ordered(path, Some(&min), Some(&max))?;
            let pattern = raw
                .pattern
                .as_ref()
                .map(|source| {
                    if source.len() > MAX_PATTERN_LEN {
                        return Err(invalid(
                            format!("{path}.pattern"),
                            format!("at most {MAX_PATTERN_LEN} bytes"),
                        ));
                    }
                    let regex = regex::RegexBuilder::new(&format!("^(?:{source})$"))
                        .size_limit(1 << 20)
                        .build()
                        .map_err(|e| {
                            invalid(
                                format!("{path}.pattern"),
                                format!("not a valid pattern: {e}"),
                            )
                        })?;
                    Ok(Pattern {
                        source: source.clone(),
                        regex,
                    })
                })
                .transpose()?;
            FieldKind::Text { min, max, pattern }
        }
        "markdown" => {
            allow_keys(path, raw, kind, &["max"])?;
            let max = as_u64(path, "max", raw.max.as_ref())?.unwrap_or(MAX_TEXT_CHARS);
            if max > MAX_TEXT_CHARS {
                return Err(invalid(
                    format!("{path}.max"),
                    format!("at most {MAX_TEXT_CHARS} characters"),
                ));
            }
            FieldKind::Markdown { max }
        }
        "integer" => {
            allow_keys(path, raw, kind, &["min", "max"])?;
            let (min, max) = (
                as_i64(path, "min", raw.min.as_ref())?,
                as_i64(path, "max", raw.max.as_ref())?,
            );
            ordered(path, min.as_ref(), max.as_ref())?;
            FieldKind::Integer { min, max }
        }
        "decimal" => {
            allow_keys(path, raw, kind, &["min", "max"])?;
            let (min, max) = (
                as_decimal(path, "min", raw.min.as_ref())?,
                as_decimal(path, "max", raw.max.as_ref())?,
            );
            ordered(path, min.as_ref(), max.as_ref())?;
            FieldKind::Decimal { min, max }
        }
        "boolean" | "date" | "datetime" | "principal" | "file" => {
            allow_keys(path, raw, kind, &[])?;
            match kind {
                "boolean" => FieldKind::Boolean,
                "date" => FieldKind::Date,
                "datetime" => FieldKind::DateTime,
                "principal" => FieldKind::Principal,
                _ => FieldKind::File,
            }
        }
        "duration" => {
            allow_keys(path, raw, kind, &["min", "max"])?;
            let min = as_u64(path, "min", raw.min.as_ref())?.unwrap_or(0);
            let max = as_u64(path, "max", raw.max.as_ref())?;
            ordered(path, Some(&min), max.as_ref())?;
            FieldKind::Duration { min, max }
        }
        "enum" => {
            allow_keys(path, raw, kind, &["options"])?;
            let options = raw
                .options
                .as_deref()
                .ok_or_else(|| invalid(format!("{path}.options"), "an enum needs options"))?;
            FieldKind::Enum {
                options: check_options(path, options)?,
            }
        }
        "tags" => {
            allow_keys(path, raw, kind, &["options", "max"])?;
            let options = raw
                .options
                .as_deref()
                .map(|o| check_options(path, o))
                .transpose()?;
            FieldKind::Tags {
                options,
                max: as_u64(path, "max", raw.max.as_ref())?,
            }
        }
        "ref" => {
            allow_keys(path, raw, kind, &["to"])?;
            let to = raw
                .to
                .clone()
                .map(OneOrMany::into_vec)
                .unwrap_or_default()
                .iter()
                .enumerate()
                .map(|(i, t)| name::<TypeName>(&format!("{path}.to[{i}]"), t))
                .collect::<Result<BTreeSet<_>, _>>()?;
            FieldKind::Ref { to }
        }
        "list" => {
            allow_keys(path, raw, kind, &["of", "min", "max"])?;
            if depth + 1 > MAX_NESTING {
                return Err(invalid(
                    path,
                    format!("lists and records nest at most {MAX_NESTING} deep"),
                ));
            }
            let of = raw.of.as_deref().ok_or_else(|| {
                invalid(
                    format!("{path}.of"),
                    "a list needs `of`, the kind of its items",
                )
            })?;
            let of_path = format!("{path}.of");
            for (key, set) in [
                ("required", of.required),
                ("searchable", of.searchable),
                ("column", of.column),
                ("grants", of.grants.is_some()),
                ("hidden", of.hidden),
                ("passes_attachments", of.passes_attachments),
                ("contacts", of.contacts),
            ] {
                if set {
                    return Err(invalid(
                        format!("{of_path}.{key}"),
                        "set this on the list, not on its items",
                    ));
                }
            }
            if of.default.is_some() {
                return Err(invalid(
                    format!("{of_path}.default"),
                    "list items have no default",
                ));
            }
            let of_kind = check_kind(&of_path, of, depth + 1, count)?;
            let min = as_u64(path, "min", raw.min.as_ref())?.unwrap_or(0);
            let max = as_u64(path, "max", raw.max.as_ref())?;
            ordered(path, Some(&min), max.as_ref())?;
            FieldKind::List {
                of: Box::new(of_kind),
                min,
                max,
            }
        }
        "record" => {
            allow_keys(path, raw, kind, &["fields"])?;
            if depth + 1 > MAX_NESTING {
                return Err(invalid(
                    path,
                    format!("lists and records nest at most {MAX_NESTING} deep"),
                ));
            }
            let raw_fields = raw
                .fields
                .as_ref()
                .filter(|f| !f.is_empty())
                .ok_or_else(|| invalid(format!("{path}.fields"), "a record needs fields"))?;
            FieldKind::Record {
                fields: check_fields(
                    &format!("{path}.fields"),
                    raw_fields,
                    depth + 1,
                    false,
                    count,
                )?,
            }
        }
        "rich_text" => {
            allow_keys(path, raw, kind, &["max"])?;
            let max = as_u64(path, "max", raw.max.as_ref())?.unwrap_or(MAX_RICH_TEXT_CHARS);
            if max == 0 || max > MAX_RICH_TEXT_CHARS {
                return Err(invalid(
                    format!("{path}.max"),
                    format!(
                        "1 to {MAX_RICH_TEXT_CHARS} characters; longer content belongs in a document"
                    ),
                ));
            }
            FieldKind::RichText { max }
        }
        other => {
            return Err(invalid(
                kind_path,
                format!(
                    "`{other}` is not a field kind; use one of text, markdown, rich_text, integer, decimal, boolean, date, datetime, duration, enum, tags, ref, principal, file, list, record"
                ),
            ));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICKET: &str = r#"
[type."acme.helpdesk.ticket"]
version = 3
capabilities = { commentable = true, versioned = "edits" }
lifecycle = { states = ["open", "in_progress", "resolved"], initial = "open" }
verbs = ["ticket.assign", "ticket.resolve"]

[type."acme.helpdesk.ticket".fields]
title    = { kind = "text", required = true, max = 200, searchable = true, column = true }
detail   = { kind = "rich_text", searchable = true }
priority = { kind = "enum", options = ["low", "normal", "high", "urgent"], default = "normal", column = true }
assignee = { kind = "principal", column = true }
thread   = { kind = "ref", to = "coldline.chat.message" }
"#;

    fn one(toml_text: &str) -> Result<TypeDecl, DeclError> {
        crate::Manifest::parse(toml_text).map(|mut m| m.types.remove(0))
    }

    fn with_field(field: &str) -> Result<TypeDecl, DeclError> {
        one(&format!(
            "[type.\"acme.thing\"]\nversion = 1\n[type.\"acme.thing\".fields]\nf = {field}\n"
        ))
    }

    fn message(result: Result<TypeDecl, DeclError>) -> String {
        result.unwrap_err().to_string()
    }

    #[test]
    fn parses_the_spec_example() {
        // Spec 4.4's example.
        let decl = one(TICKET).unwrap();
        assert_eq!(decl.type_ref.to_string(), "acme.helpdesk.ticket@3");
        assert_eq!(decl.capabilities.versioned, Versioned::Edits);
        assert!(decl.capabilities.commentable);
        assert!(!decl.is_container());
        assert_eq!(decl.verbs.len(), 2);
        assert_eq!(decl.fields.len(), 5);
        let lifecycle = decl.lifecycle.as_ref().unwrap();
        assert!(lifecycle.allows("open", "resolved"));
        assert!(!lifecycle.allows("open", "open"));
        assert!(!lifecycle.allows("open", "closed"));
        let priority = &decl.fields[&"priority".parse().unwrap()];
        assert_eq!(priority.default, Some(Value::String("normal".into())));
    }

    #[test]
    fn round_trips_through_stored_json() {
        let decl = one(TICKET).unwrap();
        let again = TypeDecl::from_json(decl.to_json()).unwrap();
        assert_eq!(again.raw(), decl.raw());
        assert_eq!(again.type_ref, decl.type_ref);
    }

    #[test]
    fn parses_rich_text_fields_up_to_the_cap() {
        let decl = with_field(r#"{ kind = "rich_text", searchable = true }"#).unwrap();
        let field = &decl.fields[&"f".parse().unwrap()];
        assert!(matches!(
            field.kind,
            FieldKind::RichText {
                max: MAX_RICH_TEXT_CHARS
            }
        ));
        assert!(field.searchable);
        let short = with_field(r#"{ kind = "rich_text", max = 500 }"#).unwrap();
        assert!(matches!(
            short.fields[&"f".parse().unwrap()].kind,
            FieldKind::RichText { max: 500 }
        ));
        for bad in ["max = 40001", "max = 0"] {
            let text = format!("{{ kind = \"rich_text\", {bad} }}");
            assert!(message(with_field(&text)).contains("fields.f.max"), "{bad}");
        }
        assert!(message(with_field(r#"{ kind = "rich_text", column = true }"#)).contains("column"));
    }

    #[test]
    fn a_type_names_its_app_in_its_namespace() {
        let owned = one("[type.\"acme.chat.room\"]\nversion = 1\napp = \"acme.chat\"\n").unwrap();
        assert_eq!(
            owned.app.map(|a| a.as_str().to_owned()).as_deref(),
            Some("acme.chat")
        );
        for app in ["acme.mail", "acme.cha", "acme.chat.room"] {
            let text = format!("[type.\"acme.chat.room\"]\nversion = 1\napp = \"{app}\"\n");
            assert!(message(one(&text)).contains("app"), "{app}");
        }
    }

    #[test]
    fn a_container_may_have_a_window_and_leave_the_navigation_tree() {
        let decl = one("[type.\"acme.room\"]\nversion = 1\n\
             capabilities = { container = [\"acme.post\"], window = 50 }\n")
        .unwrap();
        assert_eq!(decl.capabilities.window, Some(50));
        assert!(decl.capabilities.navigation);
        let post = one("[type.\"acme.post\"]\nversion = 1\n\
             capabilities = { container = [\"acme.post\"], navigation = false }\n")
        .unwrap();
        assert_eq!(post.capabilities.window, None);
        assert!(!post.capabilities.navigation);
        let leaf = one("[type.\"acme.note\"]\nversion = 1\n").unwrap();
        assert!(!leaf.capabilities.navigation);
        let cases = [
            ("window = 5", "only a container"),
            ("navigation = true", "only a container"),
            ("container = [], window = 0", "must be 1"),
            ("container = [], window = 10001", "must be 1"),
        ];
        for (caps, want) in cases {
            let text = format!("[type.\"acme.post\"]\nversion = 1\ncapabilities = {{ {caps} }}\n");
            assert!(message(one(&text)).contains(want), "{caps}");
        }
    }

    #[test]
    fn a_type_may_be_numbered_in_a_system_integer_field() {
        let numbered = |caps: &str, field: &str| {
            one(&format!(
                "[type.\"coldline.test.bug\"]\nversion = 1\ncapabilities = {{ {caps} }}\n\
                 [type.\"coldline.test.bug\".fields]\nnumber = {field}\n"
            ))
        };
        let decl = numbered(
            "numbered = \"number\"",
            "{ kind = \"integer\", system = true }",
        )
        .unwrap();
        assert_eq!(
            decl.capabilities.numbered.as_ref().map(FieldName::as_str),
            Some("number")
        );
        assert_eq!(
            one("[type.\"acme.note\"]\nversion = 1\n")
                .unwrap()
                .capabilities
                .numbered,
            None
        );
        let cases = [
            (
                "numbered = \"number\"",
                "{ kind = \"integer\" }",
                "system integer",
            ),
            (
                "numbered = \"number\"",
                "{ kind = \"text\", system = true }",
                "system integer",
            ),
            (
                "numbered = \"count\"",
                "{ kind = \"integer\", system = true }",
                "not a field",
            ),
        ];
        for (caps, field, want) in cases {
            assert!(
                message(numbered(caps, field)).contains(want),
                "{caps} {field}"
            );
        }
    }

    #[test]
    fn a_container_may_name_the_verb_that_creates_a_child() {
        let decl = one(
            "[type.\"acme.post\"]\nversion = 1\n\
             capabilities = { container = [\"acme.post\"], create = { \"acme.post\" = \"comment\" } }\n",
        )
        .unwrap();
        assert_eq!(
            decl.create_verb(&"acme.post".parse().unwrap()),
            CreateVerb::Comment
        );
        assert_eq!(
            decl.create_verb(&"acme.other".parse().unwrap()),
            CreateVerb::CreateChild
        );
        let cases = [
            (
                "container = [\"acme.post\"], create = { \"acme.note\" = \"comment\" }",
                "does not hold",
            ),
            ("create = { \"acme.post\" = \"comment\" }", "does not hold"),
            (
                "container = [\"acme.post\"], create = { \"acme.post\" = \"delete\" }",
                "is not",
            ),
        ];
        for (caps, want) in cases {
            let text = format!("[type.\"acme.post\"]\nversion = 1\ncapabilities = {{ {caps} }}\n");
            assert!(message(one(&text)).contains(want), "{caps}");
        }
    }

    #[test]
    fn only_scribant_types_are_collaborative() {
        let theirs = "[type.\"acme.doc\"]\nversion = 1\ncapabilities = { collaborative = true }\n";
        assert!(message(one(theirs)).contains("only Scribant's own types"));
        let container = "[type.\"coldline.x.doc\"]\nversion = 1\ncapabilities = { collaborative = true, container = [] }\n";
        assert!(message(one(container)).contains("not a container"));
        let ours =
            "[type.\"coldline.x.doc\"]\nversion = 1\ncapabilities = { collaborative = true }\n";
        assert!(one(ours).unwrap().capabilities.collaborative);
    }

    #[test]
    fn refuses_bad_fields_with_a_path() {
        let cases = [
            (r#"{ kind = "colour" }"#, "fields.f.kind"),
            (r#"{ kind = "text", options = ["a"] }"#, "fields.f.options"),
            (r#"{ kind = "text", min = 5, max = 2 }"#, "fields.f.min"),
            (r#"{ kind = "text", max = 2000000 }"#, "fields.f.max"),
            (r#"{ kind = "text", pattern = "(" }"#, "fields.f.pattern"),
            (r#"{ kind = "enum" }"#, "fields.f.options"),
            (
                r#"{ kind = "enum", options = ["a", "a"] }"#,
                "fields.f.options[1]",
            ),
            (
                r#"{ kind = "enum", options = ["a"], default = "b" }"#,
                "fields.f.default",
            ),
            (r#"{ kind = "markdown", column = true }"#, "fields.f.column"),
            (
                r#"{ kind = "integer", searchable = true }"#,
                "fields.f.searchable",
            ),
            (r#"{ kind = "list" }"#, "fields.f.of"),
            (
                r#"{ kind = "list", of = { kind = "text", required = true } }"#,
                "fields.f.of.required",
            ),
            (
                r#"{ kind = "record", fields = { g = { kind = "text", column = true } } }"#,
                "fields.f.fields.g.column",
            ),
            (r#"{ kind = "record" }"#, "fields.f.fields"),
            (r#"{ kind = "ref", to = "nonamespace" }"#, "fields.f.to[0]"),
            (r#"{ kind = "decimal", min = "x" }"#, "fields.f.min"),
            (r#"{ kind = "text", colour = "red" }"#, "colour"),
            (
                r#"{ kind = "text", grants = "coldline.viewer" }"#,
                "fields.f.grants",
            ),
            (
                r#"{ kind = "list", of = { kind = "text" }, grants = "coldline.viewer" }"#,
                "fields.f.grants",
            ),
            (
                r#"{ kind = "principal", grants = "coldline.owner" }"#,
                "fields.f.grants",
            ),
            (
                r#"{ kind = "principal", grants = "nonamespace" }"#,
                "fields.f.grants",
            ),
            (
                r#"{ kind = "principal", hidden = true }"#,
                "fields.f.hidden",
            ),
            (
                r#"{ kind = "text", passes_attachments = true }"#,
                "fields.f.passes_attachments",
            ),
            (
                r#"{ kind = "list", of = { kind = "ref", passes_attachments = true } }"#,
                "fields.f.of.passes_attachments",
            ),
            (
                r#"{ kind = "record", fields = { r = { kind = "ref", passes_attachments = true } } }"#,
                "fields.f.fields.r.passes_attachments",
            ),
            (
                r#"{ kind = "principal", grants = "coldline.viewer", hidden = true, column = true }"#,
                "fields.f.column",
            ),
            (
                r#"{ kind = "list", of = { kind = "principal", grants = "coldline.viewer" } }"#,
                "fields.f.of.grants",
            ),
            (
                r#"{ kind = "record", fields = { p = { kind = "principal", grants = "coldline.viewer" } } }"#,
                "fields.f.fields.p.grants",
            ),
            (r#"{ kind = "text", contacts = true }"#, "fields.f.contacts"),
            (
                r#"{ kind = "list", of = { kind = "principal", contacts = true } }"#,
                "fields.f.of.contacts",
            ),
            (
                r#"{ kind = "record", fields = { p = { kind = "principal", contacts = true } } }"#,
                "fields.f.fields.p.contacts",
            ),
            (r#"{ kind = "integer", system = true }"#, "fields.f.system"),
            (
                r#"{ kind = "record", fields = { p = { kind = "integer", system = true } } }"#,
                "fields.f.fields.p.system",
            ),
        ];
        for (field, expected) in cases {
            let error = message(with_field(field));
            assert!(
                error.contains(expected),
                "{field}: expected `{expected}` in `{error}`"
            );
        }
    }

    #[test]
    fn only_a_field_that_declares_contacts_marks_its_principals_so() {
        let decl = one(
            "[type.\"acme.mail\"]\nversion = 1\n[type.\"acme.mail\".fields]\n\
             to = { kind = \"list\", of = { kind = \"principal\" }, grants = \"coldline.viewer\", contacts = true }\n\
             from = { kind = \"principal\", contacts = true }\n\
             members = { kind = \"list\", of = { kind = \"principal\" } }\n",
        )
        .unwrap();
        let [a, b, c] = [
            crate::PrincipalId::generate(),
            crate::PrincipalId::generate(),
            crate::PrincipalId::generate(),
        ];
        let body = serde_json::json!({ "to": [a], "from": b, "members": [c] });
        let valid = crate::validate_body(&decl, &body).unwrap();
        let mut marked: Vec<(String, bool)> = valid
            .references
            .iter()
            .map(|r| match r {
                crate::Reference::Principal { path, contacts, .. } => (path.clone(), *contacts),
                other => panic!("{other:?}"),
            })
            .collect();
        marked.sort();
        assert_eq!(
            marked,
            [
                ("from".to_owned(), true),
                ("members[0]".to_owned(), false),
                ("to[0]".to_owned(), true),
            ]
        );
        let reread = TypeDecl::from_json(decl.to_json()).unwrap();
        assert_eq!(reread.raw(), decl.raw());
    }

    #[test]
    fn granting_fields_name_their_role() {
        let decl = one(
            "[type.\"acme.chat\"]\nversion = 1\n[type.\"acme.chat\".fields]\n\
             members = { kind = \"list\", of = { kind = \"principal\" }, grants = \"coldline.contributor\" }\n\
             bcc = { kind = \"list\", of = { kind = \"principal\" }, grants = \"coldline.commenter\", hidden = true }\n\
             holder = { kind = \"principal\", grants = \"coldline.manager\", column = true }\n\
             title = { kind = \"text\" }\n",
        )
        .unwrap();
        let granting: Vec<(&str, &str, bool)> = decl
            .granting_fields()
            .map(|(n, _, g)| (n.as_str(), g.role.as_str(), g.hidden))
            .collect();
        assert_eq!(
            granting,
            [
                ("bcc", "coldline.commenter", true),
                ("holder", "coldline.manager", false),
                ("members", "coldline.contributor", false),
            ]
        );
        assert!(decl.has_hidden_fields());

        // A container cannot hide one: copying inherited grants would show it.
        let error = one(
            "[type.\"acme.folder\"]\nversion = 1\ncapabilities = { container = [] }\n\
             [type.\"acme.folder\".fields]\n\
             bcc = { kind = \"list\", of = { kind = \"principal\" }, grants = \"coldline.viewer\", hidden = true }\n",
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("fields.bcc.hidden"), "{error}");
        let reread = TypeDecl::from_json(decl.to_json()).unwrap();
        assert_eq!(reread.raw(), decl.raw());
    }

    #[test]
    fn refuses_bad_declarations() {
        assert!(message(one("[type.\"acme.x\"]\nversion = 0\n")).contains("version"));
        assert!(message(one("[type.\"x\"]\nversion = 1\n")).contains("namespace"));
        assert!(
            message(one(
                "[type.\"acme.x\"]\nversion = 1\ncapabilities = { versioned = \"some\" }\n"
            ))
            .contains("capabilities.versioned")
        );
        assert!(
            message(one(
                "[type.\"acme.x\"]\nversion = 1\nverbs = [\"x.a\", \"x.a\"]\n"
            ))
            .contains("twice")
        );
        assert!(message(one("[type.\"acme.x\"]\nversion = 1\nlifecycle = { states = [\"a\"], initial = \"b\" }\n")).contains("lifecycle.initial"));
        assert!(message(one("[type.\"acme.x\"]\nversion = 1\nlifecycle = { states = [\"a\", \"b\"], initial = \"a\", transitions = [[\"a\", \"c\"]] }\n")).contains("transitions[0]"));
        assert!(
            message(one(
                "[type.\"acme.x\"]\nversion = 1\nparents = [\"acme.x\"]\n"
            ))
            .contains("container")
        );
    }

    #[test]
    fn limits_nesting_and_field_count() {
        use std::fmt::Write;
        let mut field = r#"{ kind = "text" }"#.to_owned();
        for _ in 0..=MAX_NESTING {
            field = format!(r#"{{ kind = "list", of = {field} }}"#);
        }
        assert!(message(with_field(&field)).contains("nest"));

        let mut text = "[type.\"acme.x\"]\nversion = 1\n[type.\"acme.x\".fields]\n".to_owned();
        for i in 0..=MAX_FIELDS {
            writeln!(text, "f{i} = {{ kind = \"boolean\" }}").unwrap();
        }
        assert!(message(one(&text)).contains("at most"));
    }

    #[test]
    fn transitions_restrict_moves() {
        let decl = one("[type.\"acme.x\"]\nversion = 1\nlifecycle = { states = [\"a\", \"b\", \"c\"], initial = \"a\", transitions = [[\"a\", \"b\"], [\"b\", \"c\"]] }\n").unwrap();
        let lifecycle = decl.lifecycle.unwrap();
        assert!(lifecycle.allows("a", "b"));
        assert!(!lifecycle.allows("a", "c"));
    }
}
