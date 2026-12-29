//! Plugin manifests: the types and roles a plugin declares (spec 4.4, 4.9, 7.2).
//!
//! A manifest is TOML. Each `[type."name"]` table declares a type, as in spec 4.4's example.
//! Each `[role."name"]` table declares a role that the plugin supplies, such as a help desk
//! agent with the plugin's own verbs (decision 0008):
//!
//! ```toml
//! [role."acme.helpdesk.agent"]
//! verbs = ["view", "comment", "edit", "create_child", "ticket.assign", "ticket.resolve"]
//! types = ["acme.helpdesk.ticket", "acme.helpdesk.queue"]
//! ```
//!
//! This module checks only the shape of a role. Whether its verbs exist, and whether the plugin
//! may supply it, is decided by `scribant-authz`, which owns roles.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::annotation::{AnnotationKind, RawAnnotationKind};
use crate::names::{RoleName, TypeName};
use crate::schema::{DeclError, RawTypeDecl, TypeDecl};

/// The most verbs one role may list.
pub const MAX_ROLE_VERBS: usize = 64;
/// The most types one role may be limited to.
pub const MAX_ROLE_TYPES: usize = 64;

/// A role as written in a manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawRoleDecl {
    /// The verbs the role allows: core verbs such as `view`, and custom verbs such as
    /// `ticket.assign`.
    pub verbs: Vec<String>,
    /// The types the role applies to. When absent, it applies to every type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub types: Option<Vec<String>>,
}

/// A role declaration whose shape has been checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleDecl {
    /// The role's name.
    pub name: RoleName,
    /// The verbs it lists, each once, as written.
    pub verbs: BTreeSet<String>,
    /// The types it applies to; `None` for every type.
    pub types: Option<BTreeSet<TypeName>>,
}

fn invalid(path: impl Into<String>, message: impl Into<String>) -> DeclError {
    DeclError::Invalid {
        path: path.into(),
        message: message.into(),
    }
}

impl RoleDecl {
    /// Checks a role's shape.
    ///
    /// # Errors
    /// If the name is malformed, it lists no verbs, too many, or one twice, or a type name is
    /// malformed.
    pub fn from_raw(name: &str, raw: RawRoleDecl) -> Result<Self, DeclError> {
        let at = format!("role.\"{name}\"");
        let name: RoleName = name.parse().map_err(|source| DeclError::Name {
            path: at.clone(),
            source,
        })?;
        if raw.verbs.is_empty() {
            return Err(invalid(
                format!("{at}.verbs"),
                "a role needs at least one verb",
            ));
        }
        if raw.verbs.len() > MAX_ROLE_VERBS {
            return Err(invalid(
                format!("{at}.verbs"),
                format!("at most {MAX_ROLE_VERBS} verbs"),
            ));
        }
        let verbs: BTreeSet<String> = raw.verbs.iter().cloned().collect();
        if verbs.len() != raw.verbs.len() {
            return Err(invalid(format!("{at}.verbs"), "lists a verb twice"));
        }
        let types = raw
            .types
            .map(|types| {
                if types.is_empty() {
                    return Err(invalid(
                        format!("{at}.types"),
                        "leave `types` out to apply to every type",
                    ));
                }
                if types.len() > MAX_ROLE_TYPES {
                    return Err(invalid(
                        format!("{at}.types"),
                        format!("at most {MAX_ROLE_TYPES} types"),
                    ));
                }
                let set = types
                    .iter()
                    .enumerate()
                    .map(|(i, t)| {
                        t.parse::<TypeName>().map_err(|source| DeclError::Name {
                            path: format!("{at}.types[{i}]"),
                            source,
                        })
                    })
                    .collect::<Result<BTreeSet<_>, _>>()?;
                if set.len() == types.len() {
                    Ok(set)
                } else {
                    Err(invalid(format!("{at}.types"), "lists a type twice"))
                }
            })
            .transpose()?;
        Ok(Self { name, verbs, types })
    }
}

/// Everything a manifest declares.
#[derive(Debug, Clone)]
pub struct Manifest {
    /// The types, in name order.
    pub types: Vec<TypeDecl>,
    /// The roles, in name order.
    pub roles: Vec<RoleDecl>,
    /// The kinds of annotation, in name order (decision 0028).
    pub annotations: Vec<AnnotationKind>,
}

impl Manifest {
    /// Parses a manifest's `[type."name"]`, `[role."name"]` and `[annotation."name"]` tables.
    ///
    /// # Errors
    /// The first declaration that is malformed or not allowed.
    pub fn parse(toml_text: &str) -> Result<Self, DeclError> {
        let table: toml::Table =
            toml::from_str(toml_text).map_err(|e| DeclError::Syntax(e.to_string()))?;
        Self::from_table(table)
    }

    /// As [`Manifest::parse`], from TOML already read: a plugin's manifest, without its
    /// `[plugin]` and `[scopes]` tables.
    ///
    /// # Errors
    /// The first declaration that is malformed or not allowed.
    pub fn from_table(table: toml::Table) -> Result<Self, DeclError> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            #[serde(rename = "type", default)]
            types: BTreeMap<String, RawTypeDecl>,
            #[serde(rename = "role", default)]
            roles: BTreeMap<String, RawRoleDecl>,
            #[serde(rename = "annotation", default)]
            annotations: BTreeMap<String, RawAnnotationKind>,
        }
        let raw: Raw = toml::Value::Table(table)
            .try_into()
            .map_err(|e: toml::de::Error| DeclError::Syntax(e.to_string()))?;
        let types = raw
            .types
            .into_iter()
            .map(|(type_name, mut decl)| {
                if decl.name.is_some() {
                    return Err(invalid(
                        format!("type.\"{type_name}\".name"),
                        "the name is the table key; do not repeat it",
                    ));
                }
                decl.name = Some(type_name);
                TypeDecl::from_raw(decl)
            })
            .collect::<Result<_, _>>()?;
        let roles = raw
            .roles
            .into_iter()
            .map(|(name, decl)| RoleDecl::from_raw(&name, decl))
            .collect::<Result<_, _>>()?;
        let annotations = raw
            .annotations
            .into_iter()
            .map(|(name, kind)| {
                if kind.name.is_some() {
                    return Err(invalid(
                        format!("annotation.\"{name}\".name"),
                        "the name is the table key; do not repeat it",
                    ));
                }
                AnnotationKind::from_raw(&name, kind)
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            types,
            roles,
            annotations,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_and_roles() {
        let m = Manifest::parse(
            r#"
[type."acme.ticket"]
version = 1
verbs = ["ticket.assign"]

[role."acme.agent"]
verbs = ["view", "edit", "ticket.assign"]
types = ["acme.ticket"]
"#,
        )
        .unwrap();
        assert_eq!(m.types.len(), 1);
        assert_eq!(m.roles.len(), 1);
        assert_eq!(m.roles[0].name.as_str(), "acme.agent");
        assert_eq!(m.roles[0].verbs.len(), 3);
    }

    #[test]
    fn refused_roles() {
        for (text, why) in [
            ("[role.\"agent\"]\nverbs = [\"view\"]\n", "no namespace"),
            ("[role.\"acme.agent\"]\nverbs = []\n", "no verbs"),
            (
                "[role.\"acme.agent\"]\nverbs = [\"view\", \"view\"]\n",
                "twice",
            ),
            (
                "[role.\"acme.agent\"]\nverbs = [\"view\"]\ntypes = []\n",
                "empty types",
            ),
            (
                "[role.\"acme.agent\"]\nverbs = [\"view\"]\nlabel = \"x\"\n",
                "unknown key",
            ),
            (
                "[role.\"acme.agent\"]\nverbs = [\"view\"]\ntypes = [\"Bad\"]\n",
                "bad type",
            ),
        ] {
            assert!(Manifest::parse(text).is_err(), "{why}");
        }
    }
}
