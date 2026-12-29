//! Roles: named sets of verbs (spec 4.9).
//!
//! Three kinds of role share one catalog, kept apart by namespace (decision 0008):
//!
//! - **Built-in** roles, `coldline.viewer` to `coldline.owner`, from spec 4.9's table, and those
//!   the built-in declarations add, such as `coldline.chat.poster` (decision 0052). They cannot
//!   be changed.
//! - **Plugin** roles, declared in a plugin's manifest under its namespace, such as
//!   `acme.helpdesk.agent`. They may list core verbs and the verbs of the plugin's own types.
//! - **Org** roles, defined by an org's Admins under `coldline.custom`, from any verbs.
//!
//! A role may be limited to some types. On any other type it allows nothing. A custom verb only
//! means something on a type that declares it, so on other types it is dropped. Manager and
//! Owner hold every custom verb of the object's type as well as the core verbs, so that they can
//! use them and grant the roles that carry them (decision 0008).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use scribant_model::{Namespace, RoleDecl, RoleName, TypeDecl, TypeName, TypeRegistry};

use crate::verbs::{Action, CoreVerb};

/// The namespace of roles an org defines.
pub const CUSTOM_NAMESPACE: &str = "coldline.custom";

/// `coldline.viewer`: view.
pub const VIEWER: &str = "coldline.viewer";
/// `coldline.commenter`: view and comment.
pub const COMMENTER: &str = "coldline.commenter";
/// `coldline.contributor`: view, comment and create children.
pub const CONTRIBUTOR: &str = "coldline.contributor";
/// `coldline.editor`: contributor plus edit.
pub const EDITOR: &str = "coldline.editor";
/// `coldline.manager`: every core verb.
pub const MANAGER: &str = "coldline.manager";
/// `coldline.owner`: every core verb; only an Owner transfers ownership or removes an Owner.
pub const OWNER: &str = "coldline.owner";
/// `coldline.chat.poster`: Contributor's verbs on channels and messages, for named posters in
/// announcement channels (spec 8.8, decision 0052).
pub const CHAT_POSTER: &str = "coldline.chat.poster";

/// The Owner role's name.
#[must_use]
pub fn owner() -> RoleName {
    RoleName::from_static(OWNER)
}

/// The Manager role's name.
#[must_use]
pub fn manager() -> RoleName {
    RoleName::from_static(MANAGER)
}

/// The Viewer role's name.
#[must_use]
pub fn viewer() -> RoleName {
    RoleName::from_static(VIEWER)
}

/// Where a role comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoleSource {
    /// Spec 4.9's table.
    Builtin,
    /// A plugin's manifest, under the plugin's namespace.
    Plugin(Namespace),
    /// Defined by the org's Admins.
    Org,
}

/// A role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Role {
    /// Its name.
    pub name: RoleName,
    /// The verbs it allows.
    pub verbs: BTreeSet<Action>,
    /// The types it applies to; `None` for every type.
    pub types: Option<BTreeSet<TypeName>>,
    /// Where it comes from.
    pub source: RoleSource,
    /// Also holds every custom verb of the object's type: Manager and Owner (decision 0008).
    pub all_type_verbs: bool,
}

/// Why a role was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RoleError {
    /// The name is outside the namespace allowed for this kind of role.
    #[error("role `{name}` must be in the namespace `{namespace}`")]
    WrongNamespace {
        /// The role.
        name: RoleName,
        /// Where it must be.
        namespace: String,
    },
    /// Another role has this name.
    #[error("role `{0}` already exists")]
    Taken(RoleName),
    /// A verb is neither a core verb nor declared by a type the role may use.
    #[error("role `{name}`: `{verb}` is not a core verb or a verb of {scope}")]
    UnknownVerb {
        /// The role.
        name: RoleName,
        /// The verb.
        verb: String,
        /// Where custom verbs may come from.
        scope: String,
    },
    /// A type the role is limited to is not registered, or not one the role may name.
    #[error("role `{name}`: cannot apply to `{type_name}`: {reason}")]
    BadType {
        /// The role.
        name: RoleName,
        /// The type.
        type_name: TypeName,
        /// Why.
        reason: &'static str,
    },
    /// Built-in roles cannot be changed or removed (spec 4.9).
    #[error("built-in role `{0}` cannot be changed")]
    Builtin(RoleName),
}

/// Every role an org can grant.
#[derive(Debug, Clone)]
pub struct RoleCatalog {
    roles: BTreeMap<RoleName, Arc<Role>>,
}

fn core(verbs: &[CoreVerb]) -> BTreeSet<Action> {
    verbs.iter().copied().map(Action::Core).collect()
}

impl RoleCatalog {
    /// The six built-in roles of spec 4.9.
    #[must_use]
    pub fn with_builtins() -> Self {
        use CoreVerb::{Comment, CreateChild, Edit, View};
        let table: [(&'static str, &[CoreVerb]); 6] = [
            (VIEWER, &[View]),
            (COMMENTER, &[View, Comment]),
            (CONTRIBUTOR, &[View, Comment, CreateChild]),
            (EDITOR, &[View, Comment, Edit, CreateChild]),
            (MANAGER, &CoreVerb::ALL),
            (OWNER, &CoreVerb::ALL),
        ];
        let roles = table
            .into_iter()
            .map(|(name, verbs)| {
                let name = RoleName::from_static(name);
                let role = Role {
                    all_type_verbs: name.as_str() == MANAGER || name.as_str() == OWNER,
                    name: name.clone(),
                    verbs: core(verbs),
                    types: None,
                    source: RoleSource::Builtin,
                };
                (name, Arc::new(role))
            })
            .collect();
        Self { roles }
    }

    /// Spec 4.9's six roles and the roles the built-in declarations add, such as Channel
    /// poster (decision 0052): the catalog every org starts from.
    ///
    /// # Errors
    /// If a built-in role names a verb or type the built-in declarations do not have, which the
    /// crate's tests rule out.
    pub fn new(registry: &TypeRegistry) -> Result<Self, RoleError> {
        let mut catalog = Self::with_builtins();
        let builtin = Namespace::builtin();
        let own_verbs: BTreeSet<_> = registry
            .iter()
            .filter(|t| registry.owner(&t.type_ref.name) == Some(&builtin))
            .flat_map(|t| t.verbs.iter().cloned())
            .collect();
        for decl in registry.builtin_roles() {
            let name = &decl.name;
            if !name.is_in(&builtin) {
                return Err(RoleError::WrongNamespace {
                    name: name.clone(),
                    namespace: builtin.to_string(),
                });
            }
            if catalog.roles.contains_key(name) {
                return Err(RoleError::Taken(name.clone()));
            }
            let verbs = parse_verbs(name, &decl.verbs, &own_verbs, "the built-in types")?;
            if let Some(types) = &decl.types {
                for t in types {
                    if !t.is_builtin() || registry.latest(t).is_none() {
                        return Err(bad_type(name, t, "no such built-in type"));
                    }
                }
            }
            catalog.roles.insert(
                name.clone(),
                Arc::new(Role {
                    name: name.clone(),
                    verbs,
                    types: decl.types.clone(),
                    source: RoleSource::Builtin,
                    all_type_verbs: false,
                }),
            );
        }
        Ok(catalog)
    }

    /// A role by name.
    #[must_use]
    pub fn get(&self, name: &RoleName) -> Option<&Arc<Role>> {
        self.roles.get(name)
    }

    /// Every role, in name order.
    pub fn iter(&self) -> impl Iterator<Item = &Arc<Role>> {
        self.roles.values()
    }

    /// What `role` allows on an object of type `decl`: nothing if the role is limited to other
    /// types, and only the custom verbs that `decl` declares.
    #[must_use]
    pub fn verbs_on(&self, role: &RoleName, decl: &TypeDecl) -> BTreeSet<Action> {
        let Some(role) = self.roles.get(role) else {
            return BTreeSet::new();
        };
        if role
            .types
            .as_ref()
            .is_some_and(|t| !t.contains(&decl.type_ref.name))
        {
            return BTreeSet::new();
        }
        let mut verbs: BTreeSet<Action> = role
            .verbs
            .iter()
            .filter(|a| match a {
                Action::Core(_) => true,
                Action::Custom(v) => decl.verbs.contains(v),
            })
            .cloned()
            .collect();
        if role.all_type_verbs {
            verbs.extend(decl.verbs.iter().cloned().map(Action::Custom));
        }
        verbs
    }

    /// Adds a role from `owner`'s manifest. Its name must be in `owner`; its custom verbs must
    /// be declared by `owner`'s types; it may be limited to built-in types and `owner`'s types.
    /// A role the same plugin declared before is replaced, as when the plugin is upgraded.
    ///
    /// # Errors
    /// If any of those rules is broken, or another source has the name.
    pub fn add_plugin_role(
        &mut self,
        owner: &Namespace,
        decl: &RoleDecl,
        registry: &TypeRegistry,
    ) -> Result<(), RoleError> {
        let name = &decl.name;
        if owner.is_builtin() || !name.is_in(owner) {
            return Err(RoleError::WrongNamespace {
                name: name.clone(),
                namespace: owner.to_string(),
            });
        }
        if let Some(existing) = self.roles.get(name)
            && existing.source != RoleSource::Plugin(owner.clone())
        {
            return Err(RoleError::Taken(name.clone()));
        }
        let own_verbs: BTreeSet<_> = registry
            .iter()
            .filter(|t| registry.owner(&t.type_ref.name) == Some(owner))
            .flat_map(|t| t.verbs.iter().cloned())
            .collect();
        let verbs = parse_verbs(name, &decl.verbs, &own_verbs, &format!("`{owner}`'s types"))?;
        if let Some(types) = &decl.types {
            for t in types {
                if !(t.is_builtin() || t.is_in(owner)) {
                    return Err(bad_type(
                        name,
                        t,
                        "a plugin role may only name built-in types and its own",
                    ));
                }
                if registry.latest(t).is_none() {
                    return Err(bad_type(name, t, "no such type"));
                }
            }
        }
        self.roles.insert(
            name.clone(),
            Arc::new(Role {
                name: name.clone(),
                verbs,
                types: decl.types.clone(),
                source: RoleSource::Plugin(owner.clone()),
                all_type_verbs: false,
            }),
        );
        Ok(())
    }

    /// Adds or replaces a role the org defines, under `coldline.custom`, from any verbs that the
    /// org's types declare (spec 4.9).
    ///
    /// # Errors
    /// If the name is outside `coldline.custom`, a verb is unknown, or a type is not registered.
    pub fn set_org_role(
        &mut self,
        name: &RoleName,
        verbs: &BTreeSet<String>,
        types: Option<&BTreeSet<TypeName>>,
        registry: &TypeRegistry,
    ) -> Result<(), RoleError> {
        let in_custom = name
            .as_str()
            .strip_prefix(CUSTOM_NAMESPACE)
            .is_some_and(|rest| rest.starts_with('.'));
        if !in_custom {
            return Err(RoleError::WrongNamespace {
                name: name.clone(),
                namespace: CUSTOM_NAMESPACE.to_owned(),
            });
        }
        let all_verbs: BTreeSet<_> = registry
            .iter()
            .flat_map(|t| t.verbs.iter().cloned())
            .collect();
        let parsed = parse_verbs(name, verbs, &all_verbs, "any registered type")?;
        if let Some(types) = types {
            for t in types {
                if registry.latest(t).is_none() {
                    return Err(bad_type(name, t, "no such type"));
                }
            }
        }
        self.roles.insert(
            name.clone(),
            Arc::new(Role {
                name: name.clone(),
                verbs: parsed,
                types: types.cloned(),
                source: RoleSource::Org,
                all_type_verbs: false,
            }),
        );
        Ok(())
    }
}

fn bad_type(name: &RoleName, t: &TypeName, reason: &'static str) -> RoleError {
    RoleError::BadType {
        name: name.clone(),
        type_name: t.clone(),
        reason,
    }
}

fn parse_verbs(
    name: &RoleName,
    verbs: &BTreeSet<String>,
    allowed_custom: &BTreeSet<scribant_model::Verb>,
    scope: &str,
) -> Result<BTreeSet<Action>, RoleError> {
    verbs
        .iter()
        .map(|v| match v.parse::<Action>() {
            Ok(Action::Core(c)) => Ok(Action::Core(c)),
            Ok(Action::Custom(c)) if allowed_custom.contains(&c) => Ok(Action::Custom(c)),
            _ => Err(RoleError::UnknownVerb {
                name: name.clone(),
                verb: v.clone(),
                scope: scope.to_owned(),
            }),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use scribant_model::Manifest;

    use super::*;

    const PLUGIN: &str = r#"
[type."acme.ticket"]
version = 1
verbs = ["ticket.assign"]

[type."acme.queue"]
version = 1
capabilities = { container = ["acme.ticket"] }
parents = ["coldline.space"]

[role."acme.agent"]
verbs = ["view", "edit", "ticket.assign"]
types = ["acme.ticket", "acme.queue"]
"#;

    fn setup() -> (TypeRegistry, RoleCatalog, Manifest) {
        let mut registry = TypeRegistry::with_builtins().unwrap();
        let manifest = Manifest::parse(PLUGIN).unwrap();
        let acme: Namespace = "acme".parse().unwrap();
        for t in &manifest.types {
            registry.register(&acme, t.clone()).unwrap();
        }
        (registry, RoleCatalog::with_builtins(), manifest)
    }

    #[test]
    fn builtins_follow_the_table() {
        let catalog = RoleCatalog::with_builtins();
        let registry = TypeRegistry::with_builtins().unwrap();
        let space = registry.latest(&scribant_model::builtin::space()).unwrap();
        let verbs = |r: &str| -> Vec<String> {
            catalog
                .verbs_on(&r.parse().unwrap(), space)
                .iter()
                .map(ToString::to_string)
                .collect()
        };
        assert_eq!(verbs(VIEWER), ["view"]);
        assert_eq!(verbs(COMMENTER), ["view", "comment"]);
        assert_eq!(verbs(CONTRIBUTOR), ["view", "comment", "create_child"]);
        assert_eq!(verbs(EDITOR), ["view", "comment", "edit", "create_child"]);
        assert_eq!(verbs(MANAGER).len(), 7);
        assert_eq!(verbs(OWNER).len(), 7);
    }

    #[test]
    fn the_catalog_holds_channel_poster() {
        let registry = TypeRegistry::with_builtins().unwrap();
        let catalog = RoleCatalog::new(&registry).unwrap();
        assert_eq!(catalog.iter().count(), 8);
        let poster = catalog.get(&RoleName::from_static(CHAT_POSTER)).unwrap();
        assert_eq!(poster.source, RoleSource::Builtin);
        assert_eq!(
            poster.verbs,
            core(&[CoreVerb::View, CoreVerb::Comment, CoreVerb::CreateChild])
        );
        let channel = registry
            .latest(&scribant_model::builtin::chat_channel())
            .unwrap();
        let space = registry.latest(&scribant_model::builtin::space()).unwrap();
        assert_eq!(catalog.verbs_on(&poster.name, channel).len(), 3);
        assert!(catalog.verbs_on(&poster.name, space).is_empty());
        let mut changed = catalog.clone();
        let verbs = BTreeSet::from(["view".to_owned()]);
        assert!(matches!(
            changed.set_org_role(&poster.name, &verbs, None, &registry),
            Err(RoleError::WrongNamespace { .. })
        ));
    }

    #[test]
    fn an_issues_assignee_may_view_comment_and_edit_it_and_nothing_else() {
        let registry = TypeRegistry::with_builtins().unwrap();
        let catalog = RoleCatalog::new(&registry).unwrap();
        let assignee = RoleName::from_static("coldline.issues.assignee");
        assert_eq!(catalog.get(&assignee).unwrap().source, RoleSource::Builtin);
        let issue = registry.latest(&scribant_model::builtin::issue()).unwrap();
        assert_eq!(
            catalog.verbs_on(&assignee, issue),
            core(&[CoreVerb::View, CoreVerb::Comment, CoreVerb::Edit])
        );
        // Only on the issue: not its list, nor the space.
        let list = registry
            .latest(&scribant_model::builtin::issue_list())
            .unwrap();
        let space = registry.latest(&scribant_model::builtin::space()).unwrap();
        assert!(catalog.verbs_on(&assignee, list).is_empty());
        assert!(catalog.verbs_on(&assignee, space).is_empty());
    }

    #[test]
    fn plugin_roles() {
        let (registry, mut catalog, manifest) = setup();
        let acme: Namespace = "acme".parse().unwrap();
        catalog
            .add_plugin_role(&acme, &manifest.roles[0], &registry)
            .unwrap();
        let agent: RoleName = "acme.agent".parse().unwrap();
        let ticket = registry.latest(&"acme.ticket".parse().unwrap()).unwrap();
        let queue = registry.latest(&"acme.queue".parse().unwrap()).unwrap();
        let space = registry.latest(&scribant_model::builtin::space()).unwrap();
        assert_eq!(catalog.verbs_on(&agent, ticket).len(), 3);
        // Manager and Owner hold the ticket's own verb; Editor does not.
        let assign: Action = "ticket.assign".parse().unwrap();
        assert!(
            catalog
                .verbs_on(&MANAGER.parse().unwrap(), ticket)
                .contains(&assign)
        );
        assert!(
            catalog
                .verbs_on(&OWNER.parse().unwrap(), ticket)
                .contains(&assign)
        );
        assert!(
            !catalog
                .verbs_on(&EDITOR.parse().unwrap(), ticket)
                .contains(&assign)
        );
        assert_eq!(catalog.verbs_on(&MANAGER.parse().unwrap(), space).len(), 7);
        // The queue does not declare `ticket.assign`, so the role does not carry it there.
        assert_eq!(catalog.verbs_on(&agent, queue).len(), 2);
        assert!(catalog.verbs_on(&agent, space).is_empty());

        // Re-declaring from the same plugin replaces; another plugin cannot take the name.
        catalog
            .add_plugin_role(&acme, &manifest.roles[0], &registry)
            .unwrap();
        let other: Namespace = "other".parse().unwrap();
        assert!(
            catalog
                .add_plugin_role(&other, &manifest.roles[0], &registry)
                .is_err()
        );
    }

    #[test]
    fn plugin_role_rules() {
        let (registry, mut catalog, _) = setup();
        let acme: Namespace = "acme".parse().unwrap();
        let role = |text: &str| Manifest::parse(text).unwrap().roles.remove(0);
        for (text, why) in [
            (
                "[role.\"other.agent\"]\nverbs = [\"view\"]\n",
                "foreign name",
            ),
            (
                "[role.\"acme.agent\"]\nverbs = [\"fly\"]\n",
                "unknown core verb",
            ),
            (
                "[role.\"acme.agent\"]\nverbs = [\"chat.mention_all\"]\n",
                "verb of no acme type",
            ),
            (
                "[role.\"acme.agent\"]\nverbs = [\"view\"]\ntypes = [\"acme.nothing\"]\n",
                "unregistered type",
            ),
            (
                "[role.\"acme.agent\"]\nverbs = [\"view\"]\ntypes = [\"other.thing\"]\n",
                "foreign type",
            ),
        ] {
            assert!(
                catalog
                    .add_plugin_role(&acme, &role(text), &registry)
                    .is_err(),
                "{why}"
            );
        }
        assert!(
            catalog
                .add_plugin_role(
                    &Namespace::builtin(),
                    &role("[role.\"coldline.x\"]\nverbs = [\"view\"]\n"),
                    &registry
                )
                .is_err()
        );
    }

    #[test]
    fn org_roles() {
        let (registry, mut catalog, _) = setup();
        let verbs: BTreeSet<String> = ["view", "ticket.assign"].map(String::from).into();
        let name: RoleName = "coldline.custom.triage".parse().unwrap();
        catalog
            .set_org_role(&name, &verbs, None, &registry)
            .unwrap();
        assert_eq!(catalog.get(&name).unwrap().verbs.len(), 2);
        let bad: RoleName = "coldline.triage".parse().unwrap();
        assert!(catalog.set_org_role(&bad, &verbs, None, &registry).is_err());
        let unknown: BTreeSet<String> = ["x.y".to_owned()].into();
        assert!(
            catalog
                .set_org_role(&name, &unknown, None, &registry)
                .is_err()
        );
    }
}
