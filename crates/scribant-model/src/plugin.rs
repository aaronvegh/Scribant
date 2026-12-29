//! A plugin's manifest: who it is, what it may reach, and what it declares (spec 7.2,
//! decision 0029).
//!
//! The built-in apps are plugins compiled into the server (spec 7.8), and use the same
//! manifest. Their types live in [`crate::builtin`], like the platform's, so their manifests
//! declare only identity and scopes.
//!
//! ```toml
//! [plugin]
//! id        = "acme.helpdesk"          # also the namespace for its types, roles and kinds
//! name      = "Help Desk"
//! version   = "1.4.0"
//! sdk       = "1"
//! publisher = "Acme IT"
//!
//! [scopes]
//! types     = { "acme.helpdesk.*" = ["read", "write"], "coldline.space" = ["read"] }
//! directory = "read"
//!
//! [type."acme.helpdesk.ticket"]
//! version = 1
//! ```
//!
//! Scopes limit what the plugin may do, whoever it acts for: a call it makes as a user is
//! allowed only if both the user's permissions and the plugin's scopes allow it (spec 7.4).
//! The `types` scope names types and kinds of annotation alike, exactly or as `namespace.*`.
//! `notify = true` lets it send notifications (decision 0033). The scopes for outbound HTTP
//! and custom verbs come with the features they govern; until then a manifest naming them is
//! refused.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::manifest::Manifest;
use crate::names::{Namespace, TypeName};
use crate::schema::{DeclError, invalid};

/// The SDK's major version, which a manifest's `sdk` must name (spec 7.7).
pub const SDK_MAJOR: &str = "1";

/// The longest name, version or publisher a manifest may give.
const MAX_LABEL: usize = 100;

/// What a scope allows on a type or kind of annotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScopeAccess {
    /// Reading objects of the type, or annotations of the kind.
    Read,
    /// Creating and changing them. Needs `read` too.
    Write,
}

/// Which types a scope covers: one type, or every type in a namespace.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TypePattern {
    /// Exactly this type or kind.
    Exact(TypeName),
    /// Every type or kind in this namespace, written `namespace.*`.
    Within(Namespace),
}

impl TypePattern {
    fn parse(text: &str, at: &str) -> Result<Self, DeclError> {
        let name_error = |source| DeclError::Name {
            path: at.to_owned(),
            source,
        };
        match text.strip_suffix(".*") {
            Some(namespace) => Ok(Self::Within(namespace.parse().map_err(name_error)?)),
            None => Ok(Self::Exact(text.parse().map_err(name_error)?)),
        }
    }

    /// Whether `name` is covered.
    #[must_use]
    pub fn covers(&self, name: &TypeName) -> bool {
        match self {
            Self::Exact(exact) => exact == name,
            Self::Within(namespace) => name.is_in(namespace),
        }
    }
}

/// What a plugin may reach, whoever it acts for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scopes {
    /// Types and kinds of annotation, with what is allowed on each.
    pub types: Vec<(TypePattern, Vec<ScopeAccess>)>,
    /// Whether it may look up people and groups.
    pub directory: bool,
    /// Whether it may send notifications (spec 7.3, decision 0033).
    pub notify: bool,
}

impl Scopes {
    /// Whether the plugin may do `access` on the type or kind `name`.
    #[must_use]
    pub fn allows(&self, name: &TypeName, access: ScopeAccess) -> bool {
        self.types
            .iter()
            .any(|(pattern, allowed)| pattern.covers(name) && allowed.contains(&access))
    }
}

/// A plugin's manifest, checked.
#[derive(Debug, Clone)]
pub struct PluginManifest {
    /// Its id, which is also the namespace of everything it declares.
    pub id: Namespace,
    /// Its name, as admins see it.
    pub name: String,
    /// Its version, as the publisher numbers it.
    pub version: String,
    /// Who publishes it, if stated.
    pub publisher: Option<String>,
    /// What it may reach.
    pub scopes: Scopes,
    /// The types, roles and kinds of annotation it declares.
    pub declarations: Manifest,
    /// The same declarations as manifest TOML, without `[plugin]` and `[scopes]`, for
    /// registering them.
    pub declarations_text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPlugin {
    id: String,
    name: String,
    version: String,
    sdk: String,
    #[serde(default)]
    publisher: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawScopes {
    #[serde(default)]
    types: BTreeMap<String, Vec<ScopeAccess>>,
    #[serde(default)]
    directory: Option<String>,
    #[serde(default)]
    notify: bool,
}

fn label(value: String, at: &str) -> Result<String, DeclError> {
    let chars = value.chars().count();
    if chars == 0 || chars > MAX_LABEL || value.chars().any(char::is_control) {
        return Err(invalid(
            at,
            format!("must be 1 to {MAX_LABEL} characters, without control characters"),
        ));
    }
    Ok(value)
}

impl PluginManifest {
    /// Parses and checks a manifest.
    ///
    /// # Errors
    /// The first part that is malformed or not allowed: a missing `[plugin]`, an SDK version
    /// other than [`SDK_MAJOR`], a scope that is malformed or unknown, or a declaration outside
    /// the plugin's namespace.
    pub fn parse(toml_text: &str) -> Result<Self, DeclError> {
        let mut table: toml::Table =
            toml::from_str(toml_text).map_err(|e| DeclError::Syntax(e.to_string()))?;
        let plugin: RawPlugin = table
            .remove("plugin")
            .ok_or_else(|| invalid("plugin", "a manifest needs a [plugin] table"))?
            .try_into()
            .map_err(|e: toml::de::Error| DeclError::Syntax(format!("plugin: {e}")))?;
        let scopes: RawScopes = table
            .remove("scopes")
            .map(|s| {
                s.try_into()
                    .map_err(|e: toml::de::Error| DeclError::Syntax(format!("scopes: {e}")))
            })
            .transpose()?
            .unwrap_or_default();
        let id: Namespace = plugin.id.parse().map_err(|source| DeclError::Name {
            path: "plugin.id".into(),
            source,
        })?;
        if plugin.sdk != SDK_MAJOR {
            return Err(invalid(
                "plugin.sdk",
                format!("this server runs SDK {SDK_MAJOR}, not {:?}", plugin.sdk),
            ));
        }
        let name = label(plugin.name, "plugin.name")?;
        let version = label(plugin.version, "plugin.version")?;
        let publisher = plugin
            .publisher
            .map(|p| label(p, "plugin.publisher"))
            .transpose()?;
        let scopes = Self::scopes(scopes)?;
        let declarations_text =
            toml::to_string(&table).map_err(|e| DeclError::Syntax(e.to_string()))?;
        let declarations = Manifest::from_table(table)?;
        let outside = declarations
            .types
            .iter()
            .map(|t| (format!("type.\"{}\"", t.type_ref.name), &t.type_ref.name))
            .chain(
                declarations
                    .annotations
                    .iter()
                    .map(|k| (format!("annotation.\"{}\"", k.name), &k.name)),
            )
            .find(|(_, name)| !name.is_in(&id));
        if let Some((at, _)) = outside {
            return Err(invalid(
                at,
                format!("must be in the plugin's namespace, {id}"),
            ));
        }
        if let Some(role) = declarations
            .roles
            .iter()
            .find(|r| !r.name.as_str().starts_with(&format!("{id}.")))
        {
            return Err(invalid(
                format!("role.\"{}\"", role.name),
                format!("must be in the plugin's namespace, {id}"),
            ));
        }
        Ok(Self {
            id,
            name,
            version,
            publisher,
            scopes,
            declarations,
            declarations_text,
        })
    }

    fn scopes(raw: RawScopes) -> Result<Scopes, DeclError> {
        let mut types = Vec::new();
        for (pattern, mut allowed) in raw.types {
            let at = format!("scopes.types.\"{pattern}\"");
            let parsed = TypePattern::parse(&pattern, &at)?;
            allowed.sort();
            allowed.dedup();
            if allowed.is_empty() {
                return Err(invalid(at, "list `read`, or `read` and `write`"));
            }
            if allowed.contains(&ScopeAccess::Write) && !allowed.contains(&ScopeAccess::Read) {
                return Err(invalid(at, "`write` needs `read` too"));
            }
            types.push((parsed, allowed));
        }
        let directory = match raw.directory.as_deref() {
            None => false,
            Some("read") => true,
            Some(other) => {
                return Err(invalid(
                    "scopes.directory",
                    format!("the only directory scope is \"read\", not {other:?}"),
                ));
            }
        };
        Ok(Scopes {
            types,
            directory,
            notify: raw.notify,
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    const HELPDESK: &str = r#"
[plugin]
id = "acme.helpdesk"
name = "Help Desk"
version = "1.4.0"
sdk = "1"
publisher = "Acme IT"

[scopes]
types = { "acme.helpdesk.*" = ["read", "write"], "coldline.space" = ["read"] }
directory = "read"
notify = true

[type."acme.helpdesk.ticket"]
version = 1

[role."acme.helpdesk.agent"]
verbs = ["view", "edit"]

[annotation."acme.helpdesk.watching"]
shared = false
"#;

    fn name(text: &str) -> TypeName {
        text.parse().unwrap()
    }

    #[test]
    fn a_manifest_declares_identity_scopes_and_types() {
        let m = PluginManifest::parse(HELPDESK).unwrap();
        assert_eq!(m.id.as_str(), "acme.helpdesk");
        assert_eq!(m.publisher.as_deref(), Some("Acme IT"));
        assert_eq!(m.declarations.types.len(), 1);
        assert_eq!(m.declarations.roles.len(), 1);
        assert_eq!(m.declarations.annotations.len(), 1);
        // The declarations alone parse as a manifest of their own.
        let again = Manifest::parse(&m.declarations_text).unwrap();
        assert_eq!(again.types.len(), 1);
        assert_eq!(again.roles.len(), 1);
        assert!(m.scopes.directory);
        assert!(m.scopes.notify);
        let s = &m.scopes;
        assert!(s.allows(&name("acme.helpdesk.ticket"), ScopeAccess::Write));
        assert!(s.allows(&name("acme.helpdesk.watching"), ScopeAccess::Read));
        assert!(s.allows(&name("coldline.space"), ScopeAccess::Read));
        assert!(!s.allows(&name("coldline.space"), ScopeAccess::Write));
        assert!(!s.allows(&name("acme.helpdeskish.x"), ScopeAccess::Read));
        assert!(!s.allows(&name("coldline.org"), ScopeAccess::Read));
    }

    #[test]
    fn refused_manifests() {
        let head = "[plugin]\nid = \"acme.x\"\nname = \"X\"\nversion = \"1\"\nsdk = \"1\"\n";
        for (text, why) in [
            (String::new(), "no [plugin]"),
            (head.replace("sdk = \"1\"", "sdk = \"2\""), "another SDK"),
            (head.replace("name = \"X\"", "name = \"\""), "an empty name"),
            (head.replace("acme.x", "acme..x"), "a malformed id"),
            (
                format!("{head}[scopes]\nhttp = [\"a.example\"]\n"),
                "an unknown scope",
            ),
            (
                format!("{head}[hooks]\n"),
                "hooks, which come with the WebAssembly host",
            ),
            (
                format!("{head}[scopes]\ntypes = {{ \"acme.x.*\" = [\"write\"] }}\n"),
                "write without read",
            ),
            (
                format!("{head}[scopes]\ntypes = {{ \"acme.x.*\" = [] }}\n"),
                "no access",
            ),
            (
                format!("{head}[scopes]\ntypes = {{ \"acme.x.*\" = [\"delete\"] }}\n"),
                "an unknown access",
            ),
            (
                format!("{head}[scopes]\ndirectory = \"write\"\n"),
                "a directory scope other than read",
            ),
            (
                format!("{head}[type.\"acme.other.t\"]\nversion = 1\n"),
                "a type outside its namespace",
            ),
            (
                format!("{head}[role.\"acme.agent\"]\nverbs = [\"view\"]\n"),
                "a role outside its namespace",
            ),
            (
                format!("{head}[annotation.\"acme.flag\"]\nshared = false\n"),
                "a kind outside its namespace",
            ),
        ] {
            assert!(PluginManifest::parse(&text).is_err(), "accepted {why}");
        }
        assert!(PluginManifest::parse(head).is_ok());
    }
}
