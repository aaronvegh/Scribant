//! Type names, namespaces, field names and verbs (spec 4.2, 4.4).
//!
//! A type name is a dotted, lower-case name such as `coldline.chat.message`. With a version it
//! is written `coldline.chat.message@1`. The `scribant` namespace is reserved for built-in types;
//! each plugin gets its own namespace from its signed manifest.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The namespace reserved for built-in types (spec 4.2).
pub const BUILTIN_NAMESPACE: &str = "coldline";

/// The longest type name, namespace, field name or verb accepted.
pub const MAX_NAME_LEN: usize = 128;

/// Why a name was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    /// Empty, too long, or not made of lower-case segments.
    #[error(
        "`{0}` is not a valid {1}: use lower-case segments of letters, digits and `_`, separated by `.`"
    )]
    Malformed(String, &'static str),
    /// A type name needs a namespace and a name, so at least two segments.
    #[error("type name `{0}` needs a namespace, for example `acme.{0}`")]
    NoNamespace(String),
    /// A versioned type reference needs `@` and a version of at least 1.
    #[error("`{0}` is not a versioned type: write it as `name@version`, with version 1 or more")]
    BadVersion(String),
}

/// One segment: starts with a letter, then letters, digits or `_`.
fn is_segment(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some('a'..='z'))
        && chars.all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_'))
}

fn is_dotted(s: &str) -> bool {
    !s.is_empty() && s.len() <= MAX_NAME_LEN && s.split('.').all(is_segment)
}

macro_rules! string_name {
    ($name:ident) => {
        impl $name {
            /// The name as written.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(&self.0)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let s = String::deserialize(deserializer)?;
                s.parse().map_err(serde::de::Error::custom)
            }
        }
    };
}

/// A namespace: `scribant`, or a plugin's own, such as `acme.helpdesk`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Namespace(String);
string_name!(Namespace);

impl FromStr for Namespace {
    type Err = NameError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if is_dotted(s) {
            Ok(Self(s.to_owned()))
        } else {
            Err(NameError::Malformed(s.to_owned(), "namespace"))
        }
    }
}

impl Namespace {
    /// The built-in namespace, `scribant`.
    #[must_use]
    pub fn builtin() -> Self {
        Self(BUILTIN_NAMESPACE.to_owned())
    }

    /// Is this the reserved built-in namespace?
    #[must_use]
    pub fn is_builtin(&self) -> bool {
        self.0 == BUILTIN_NAMESPACE
    }
}

/// A type name without a version, such as `coldline.space`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TypeName(String);
string_name!(TypeName);

impl TypeName {
    /// A built-in name known to be valid. Only for constants in this crate.
    pub(crate) fn from_static(name: &'static str) -> Self {
        debug_assert!(
            name.parse::<Self>().is_ok(),
            "invalid built-in type name {name}"
        );
        Self(name.to_owned())
    }
}

impl FromStr for TypeName {
    type Err = NameError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if !is_dotted(s) {
            return Err(NameError::Malformed(s.to_owned(), "type name"));
        }
        if !s.contains('.') {
            return Err(NameError::NoNamespace(s.to_owned()));
        }
        Ok(Self(s.to_owned()))
    }
}

impl TypeName {
    /// Does this name live in `namespace`? `acme.helpdesk.ticket` is in `acme` and in
    /// `acme.helpdesk`, but not in `acme.help`.
    #[must_use]
    pub fn is_in(&self, namespace: &Namespace) -> bool {
        self.0
            .strip_prefix(namespace.as_str())
            .is_some_and(|rest| rest.starts_with('.'))
    }

    /// Is this a built-in type, in the `scribant` namespace?
    #[must_use]
    pub fn is_builtin(&self) -> bool {
        self.is_in(&Namespace::builtin())
    }

    /// This name at a version.
    #[must_use]
    pub fn at(&self, version: u32) -> TypeRef {
        TypeRef {
            name: self.clone(),
            version,
        }
    }
}

/// A type name with its version, written `name@version` (spec 4.2).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TypeRef {
    /// The type's name.
    pub name: TypeName,
    /// The type's version, 1 or more.
    pub version: u32,
}

impl fmt::Display for TypeRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}", self.name, self.version)
    }
}

impl FromStr for TypeRef {
    type Err = NameError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (name, version) = s
            .split_once('@')
            .ok_or_else(|| NameError::BadVersion(s.to_owned()))?;
        let version: u32 = version
            .parse()
            .ok()
            .filter(|v| *v >= 1 && !version.starts_with('0'))
            .ok_or_else(|| NameError::BadVersion(s.to_owned()))?;
        Ok(Self {
            name: name.parse()?,
            version,
        })
    }
}

impl Serialize for TypeRef {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for TypeRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// A field name in a type's body: one lower-case segment, such as `title` or `due_date`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FieldName(String);
string_name!(FieldName);

/// The longest field name accepted.
pub const MAX_FIELD_NAME_LEN: usize = 64;

impl FromStr for FieldName {
    type Err = NameError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.len() <= MAX_FIELD_NAME_LEN && is_segment(s) {
            Ok(Self(s.to_owned()))
        } else {
            Err(NameError::Malformed(s.to_owned(), "field name"))
        }
    }
}

/// A permission verb that a type adds, such as `ticket.assign` (spec 4.4, 4.9).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Verb(String);
string_name!(Verb);

impl FromStr for Verb {
    type Err = NameError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if is_dotted(s) && s.contains('.') {
            Ok(Self(s.to_owned()))
        } else {
            Err(NameError::Malformed(
                s.to_owned(),
                "verb (for example `ticket.assign`)",
            ))
        }
    }
}

/// A role's name, namespaced like a type name: `coldline.editor` for a built-in role,
/// `acme.helpdesk.agent` for one a plugin supplies, `coldline.custom.reviewer` for one an org
/// defines (spec 4.9, decision 0008).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RoleName(String);
string_name!(RoleName);

impl FromStr for RoleName {
    type Err = NameError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if !is_dotted(s) {
            return Err(NameError::Malformed(s.to_owned(), "role name"));
        }
        if !s.contains('.') {
            return Err(NameError::NoNamespace(s.to_owned()));
        }
        Ok(Self(s.to_owned()))
    }
}

impl RoleName {
    /// A built-in name known to be valid. Only for constants.
    #[must_use]
    pub fn from_static(name: &'static str) -> Self {
        debug_assert!(
            name.parse::<Self>().is_ok(),
            "invalid built-in role name {name}"
        );
        Self(name.to_owned())
    }

    /// Does this name live in `namespace`?
    #[must_use]
    pub fn is_in(&self, namespace: &Namespace) -> bool {
        self.0
            .strip_prefix(namespace.as_str())
            .is_some_and(|rest| rest.starts_with('.'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_names() {
        assert!("coldline.chat.message".parse::<TypeName>().is_ok());
        assert!("acme.helpdesk.ticket".parse::<TypeName>().is_ok());
        assert_eq!(
            "ticket".parse::<TypeName>(),
            Err(NameError::NoNamespace("ticket".into()))
        );
        for bad in [
            "",
            "Acme.ticket",
            "acme..ticket",
            "acme.ticket.",
            "acme.1ticket",
            "acme.tick-et",
            ".acme",
        ] {
            assert!(
                bad.parse::<TypeName>().is_err(),
                "{bad:?} should be refused"
            );
        }
        assert!("a.b".repeat(100).parse::<TypeName>().is_err(), "too long");
    }

    #[test]
    fn namespaces_match_whole_segments() {
        let ticket: TypeName = "acme.helpdesk.ticket".parse().unwrap();
        assert!(ticket.is_in(&"acme".parse().unwrap()));
        assert!(ticket.is_in(&"acme.helpdesk".parse().unwrap()));
        assert!(!ticket.is_in(&"acme.help".parse().unwrap()));
        assert!(!ticket.is_in(&"acme.helpdesk.ticket".parse().unwrap()));
        assert!(!ticket.is_builtin());
        assert!("coldline.space".parse::<TypeName>().unwrap().is_builtin());
        assert!(!"scribantx.space".parse::<TypeName>().unwrap().is_builtin());
    }

    #[test]
    fn type_refs() {
        let r: TypeRef = "coldline.docs.document@2".parse().unwrap();
        assert_eq!(r.version, 2);
        assert_eq!(r.to_string(), "coldline.docs.document@2");
        for bad in [
            "coldline.space",
            "coldline.space@0",
            "coldline.space@",
            "coldline.space@01",
            "coldline.space@x",
            "space@1",
        ] {
            assert!(bad.parse::<TypeRef>().is_err(), "{bad:?} should be refused");
        }
        let json = serde_json::to_string(&r).unwrap();
        assert_eq!(json, "\"coldline.docs.document@2\"");
        assert_eq!(serde_json::from_str::<TypeRef>(&json).unwrap(), r);
    }

    #[test]
    fn field_names_and_verbs() {
        assert!("due_date".parse::<FieldName>().is_ok());
        assert!("due.date".parse::<FieldName>().is_err());
        assert!("Due".parse::<FieldName>().is_err());
        assert!("ticket.assign".parse::<Verb>().is_ok());
        assert!("assign".parse::<Verb>().is_err());
    }
}
