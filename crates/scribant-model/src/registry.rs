//! The type registry: every type an org can use, by name and version (spec 4.4).
//!
//! Built-in types are registered in code. Types from plugins (and, in tests, types the tests
//! declare) are registered at run time under the namespace that owns them. Containment can be
//! declared from either side: a container lists the types it holds, and a type lists the
//! containers it can live in (decision 0007).

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::annotation::AnnotationKind;
use crate::builtin;
use crate::manifest::RoleDecl;
use crate::names::{Namespace, TypeName, TypeRef};
use crate::schema::{DeclError, TypeDecl};

/// Why a type could not be registered.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RegistryError {
    /// Only the platform registers types in the `scribant` namespace.
    #[error("`{0}` is in the reserved `scribant` namespace")]
    ReservedNamespace(TypeName),
    /// The type is outside the namespace registering it.
    #[error("`{name}` is not in the namespace `{owner}`")]
    WrongNamespace {
        /// The type.
        name: TypeName,
        /// The namespace that tried to register it.
        owner: Namespace,
    },
    /// The name belongs to another namespace's types.
    #[error("`{name}` is already registered by `{owner}`")]
    NameTaken {
        /// The type.
        name: TypeName,
        /// Its owner.
        owner: Namespace,
    },
    /// Versions only go up.
    #[error("`{new}` must have a higher version than the registered `{existing}`")]
    VersionNotNewer {
        /// The registered version.
        existing: TypeRef,
        /// The refused one.
        new: TypeRef,
    },
    /// A type may only name built-in containers, or containers in its own namespace, as parents.
    #[error(
        "`{name}` cannot name `{parent}` as a parent: only built-in types and types in `{owner}` are allowed"
    )]
    ForeignParent {
        /// The type.
        name: TypeName,
        /// The parent it named.
        parent: TypeName,
        /// The type's namespace.
        owner: Namespace,
    },
    /// A parent must be a container.
    #[error("`{name}` names `{parent}` as a parent, but `{parent}` is not a container")]
    ParentNotContainer {
        /// The type.
        name: TypeName,
        /// The parent it named.
        parent: TypeName,
    },
    /// A kind of annotation, once registered, can be registered again only unchanged
    /// (decision 0028).
    #[error("`{0}` is registered with a different declaration; a changed kind needs a new name")]
    KindChanged(TypeName),
    /// A kind names a type in `on` that is not registered.
    #[error("`{kind}` annotates `{type_name}`, which is not a registered type")]
    UnknownType {
        /// The kind.
        kind: TypeName,
        /// The type it named.
        type_name: TypeName,
    },
    /// A kind's verb is not one its types declare.
    #[error("`{kind}` needs the verb `{verb}`, which `{type_name}` does not declare")]
    VerbNotDeclared {
        /// The kind.
        kind: TypeName,
        /// The verb.
        verb: String,
        /// The type that lacks it.
        type_name: TypeName,
    },
    /// A kind for any type can only need a core verb.
    #[error("`{kind}` needs `{verb}`, a type's verb, so it must list its types in `on`")]
    VerbNeedsTypes {
        /// The kind.
        kind: TypeName,
        /// The verb.
        verb: String,
    },
}

#[derive(Debug, Clone)]
struct Entry {
    owner: Namespace,
    versions: BTreeMap<u32, Arc<TypeDecl>>,
}

/// The types available to one org.
#[derive(Debug, Clone)]
pub struct TypeRegistry {
    types: BTreeMap<TypeName, Entry>,
    kinds: BTreeMap<TypeName, (Namespace, Arc<AnnotationKind>)>,
    builtin_roles: Vec<RoleDecl>,
}

impl TypeRegistry {
    /// A registry holding the built-in types (spec 8.8, decision 0007). The built-in manifest
    /// is read once, the first time it is needed: every transaction the store opens begins
    /// with a registry, and reading the manifest each time, its patterns compiled again, held
    /// a database connection while it did (decision 0168).
    ///
    /// # Errors
    /// Only if a built-in declaration is invalid, which the crate's tests rule out.
    pub fn with_builtins() -> Result<Self, DeclError> {
        static BUILTINS: std::sync::LazyLock<Result<TypeRegistry, DeclError>> =
            std::sync::LazyLock::new(TypeRegistry::read_builtins);
        BUILTINS.clone()
    }

    /// Reads the built-in manifest into a registry.
    fn read_builtins() -> Result<Self, DeclError> {
        let manifest = builtin::manifest()?;
        let mut registry = Self {
            types: BTreeMap::new(),
            kinds: BTreeMap::new(),
            builtin_roles: manifest.roles,
        };
        for decl in manifest.types {
            registry.insert(Namespace::builtin(), decl);
        }
        for kind in manifest.annotations {
            registry
                .kinds
                .insert(kind.name.clone(), (Namespace::builtin(), Arc::new(kind)));
        }
        Ok(registry)
    }

    /// The roles the built-in declarations add to spec 4.9's six, such as Channel poster
    /// (decision 0052).
    #[must_use]
    pub fn builtin_roles(&self) -> &[RoleDecl] {
        &self.builtin_roles
    }

    fn insert(&mut self, owner: Namespace, decl: TypeDecl) {
        let entry = self
            .types
            .entry(decl.type_ref.name.clone())
            .or_insert_with(|| Entry {
                owner,
                versions: BTreeMap::new(),
            });
        entry.versions.insert(decl.type_ref.version, Arc::new(decl));
    }

    /// Registers a type owned by `owner`, which is a plugin's namespace.
    ///
    /// # Errors
    /// If the type is outside `owner`, in the reserved namespace, owned by someone else, not
    /// newer than the registered version, or names a parent it may not.
    pub fn register(&mut self, owner: &Namespace, decl: TypeDecl) -> Result<(), RegistryError> {
        let name = decl.type_ref.name.clone();
        if name.is_builtin() || owner.is_builtin() {
            return Err(RegistryError::ReservedNamespace(name));
        }
        if !name.is_in(owner) {
            return Err(RegistryError::WrongNamespace {
                name,
                owner: owner.clone(),
            });
        }
        if let Some(entry) = self.types.get(&name) {
            if &entry.owner != owner {
                return Err(RegistryError::NameTaken {
                    name,
                    owner: entry.owner.clone(),
                });
            }
            if let Some(latest) = entry.versions.values().next_back()
                && latest.type_ref.version >= decl.type_ref.version
            {
                return Err(RegistryError::VersionNotNewer {
                    existing: latest.type_ref.clone(),
                    new: decl.type_ref.clone(),
                });
            }
        }
        for parent in &decl.parents {
            if !parent.is_builtin() && !parent.is_in(owner) {
                return Err(RegistryError::ForeignParent {
                    name,
                    parent: parent.clone(),
                    owner: owner.clone(),
                });
            }
            let known_non_container = if parent == &name {
                !decl.is_container()
            } else {
                self.latest(parent).is_some_and(|p| !p.is_container())
            };
            if known_non_container {
                return Err(RegistryError::ParentNotContainer {
                    name,
                    parent: parent.clone(),
                });
            }
        }
        self.insert(owner.clone(), decl);
        Ok(())
    }

    /// A type at a version.
    #[must_use]
    pub fn get(&self, type_ref: &TypeRef) -> Option<&Arc<TypeDecl>> {
        self.types
            .get(&type_ref.name)?
            .versions
            .get(&type_ref.version)
    }

    /// The newest version of a type: the one new objects are created with.
    #[must_use]
    pub fn latest(&self, name: &TypeName) -> Option<&Arc<TypeDecl>> {
        self.types.get(name)?.versions.values().next_back()
    }

    /// The namespace that owns a type.
    #[must_use]
    pub fn owner(&self, name: &TypeName) -> Option<&Namespace> {
        self.types.get(name).map(|e| &e.owner)
    }

    /// Registers a kind of annotation owned by `owner` (decision 0028). Registering an
    /// unchanged kind again does nothing.
    ///
    /// # Errors
    /// If the kind is outside `owner`, in the reserved namespace, owned by someone else,
    /// changed, names a type that is not registered, or needs a type's verb that one of its
    /// types does not declare.
    pub fn register_kind(
        &mut self,
        owner: &Namespace,
        kind: AnnotationKind,
    ) -> Result<(), RegistryError> {
        let name = kind.name.clone();
        if name.is_builtin() || owner.is_builtin() {
            return Err(RegistryError::ReservedNamespace(name));
        }
        if !name.is_in(owner) {
            return Err(RegistryError::WrongNamespace {
                name,
                owner: owner.clone(),
            });
        }
        if let Some((existing_owner, existing)) = self.kinds.get(&name) {
            if existing_owner != owner {
                return Err(RegistryError::NameTaken {
                    name,
                    owner: existing_owner.clone(),
                });
            }
            return if existing.raw() == kind.raw() {
                Ok(())
            } else {
                Err(RegistryError::KindChanged(name))
            };
        }
        for type_name in &kind.on {
            let Some(decl) = self.latest(type_name) else {
                return Err(RegistryError::UnknownType {
                    kind: name,
                    type_name: type_name.clone(),
                });
            };
            if let Some(verb) = kind.verb.as_deref().filter(|v| v.contains('.'))
                && !decl.verbs.iter().any(|v| v.as_str() == verb)
            {
                return Err(RegistryError::VerbNotDeclared {
                    kind: name,
                    verb: verb.to_owned(),
                    type_name: type_name.clone(),
                });
            }
        }
        if kind.on.is_empty()
            && let Some(verb) = kind.verb.as_deref().filter(|v| v.contains('.'))
        {
            return Err(RegistryError::VerbNeedsTypes {
                kind: name,
                verb: verb.to_owned(),
            });
        }
        self.kinds.insert(name, (owner.clone(), Arc::new(kind)));
        Ok(())
    }

    /// A kind of annotation.
    #[must_use]
    pub fn kind(&self, name: &TypeName) -> Option<&Arc<AnnotationKind>> {
        self.kinds.get(name).map(|(_, kind)| kind)
    }

    /// Every kind of annotation, in name order.
    pub fn kinds(&self) -> impl Iterator<Item = &Arc<AnnotationKind>> {
        self.kinds.values().map(|(_, kind)| kind)
    }

    /// Every registered type, all versions, in name and version order.
    pub fn iter(&self) -> impl Iterator<Item = &Arc<TypeDecl>> {
        self.types.values().flat_map(|e| e.versions.values())
    }

    /// May an object of type `child` live directly in a `parent`? True when the parent is a
    /// container and either it lists the child's type or the child lists the parent's.
    #[must_use]
    pub fn can_contain(parent: &TypeDecl, child: &TypeDecl) -> bool {
        parent.capabilities.container.as_ref().is_some_and(|holds| {
            holds.contains(&child.type_ref.name) || child.parents.contains(&parent.type_ref.name)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decl(name: &str, version: u32, extra: &str) -> TypeDecl {
        crate::Manifest::parse(&format!(
            "[type.\"{name}\"]\nversion = {version}\n{extra}\n"
        ))
        .unwrap()
        .types
        .remove(0)
    }

    fn ns(s: &str) -> Namespace {
        s.parse().unwrap()
    }

    fn kind(text: &str) -> AnnotationKind {
        crate::Manifest::parse(text).unwrap().annotations.remove(0)
    }

    #[test]
    fn kinds_are_registered_once_in_their_namespace() {
        let mut registry = TypeRegistry::with_builtins().unwrap();
        let builtin = registry.kinds().count();
        registry
            .register(
                &ns("acme"),
                decl("acme.ticket", 1, "verbs = [\"ticket.assign\"]"),
            )
            .unwrap();
        let flag = "[annotation.\"acme.flag\"]\nshared = true\non = [\"acme.ticket\"]\nverb = \"ticket.assign\"\n";
        registry.register_kind(&ns("acme"), kind(flag)).unwrap();
        // Again, unchanged: nothing happens.
        registry.register_kind(&ns("acme"), kind(flag)).unwrap();
        assert!(registry.kind(&"acme.flag".parse().unwrap()).is_some());
        assert_eq!(registry.kinds().count(), builtin + 1);
        let cases = [
            (
                "acme",
                "[annotation.\"acme.flag\"]\nshared = false\n",
                "KindChanged",
            ),
            (
                "other",
                "[annotation.\"acme.x\"]\nshared = true\n",
                "WrongNamespace",
            ),
            (
                "acme",
                "[annotation.\"coldline.x\"]\nshared = true\n",
                "ReservedNamespace",
            ),
            (
                "acme",
                "[annotation.\"acme.x\"]\nshared = true\non = [\"acme.nothing\"]\n",
                "UnknownType",
            ),
            (
                "acme",
                "[annotation.\"acme.x\"]\nshared = true\non = [\"acme.ticket\"]\nverb = \"ticket.close\"\n",
                "VerbNotDeclared",
            ),
            (
                "acme",
                "[annotation.\"acme.x\"]\nshared = true\nverb = \"ticket.assign\"\n",
                "VerbNeedsTypes",
            ),
        ];
        for (owner, text, expected) in cases {
            let error = registry.register_kind(&ns(owner), kind(text)).unwrap_err();
            assert!(
                format!("{error:?}").starts_with(expected),
                "{text}: {error:?}"
            );
        }
        // A kind may annotate another namespace's types, which grant it nothing (decision 0028).
        registry
            .register_kind(
                &ns("other"),
                kind("[annotation.\"other.star\"]\nshared = false\non = [\"acme.ticket\"]\n"),
            )
            .unwrap();
    }

    #[test]
    fn builtins_are_present() {
        let registry = TypeRegistry::with_builtins().unwrap();
        let org = registry.latest(&builtin::org()).unwrap();
        let space = registry.latest(&builtin::space()).unwrap();
        assert!(TypeRegistry::can_contain(org, space));
        assert!(!TypeRegistry::can_contain(space, org));
        assert!(!TypeRegistry::can_contain(space, space));
    }

    #[test]
    fn namespaces_are_enforced() {
        let mut registry = TypeRegistry::with_builtins().unwrap();
        assert!(matches!(
            registry.register(&ns("acme"), decl("coldline.evil", 1, "")),
            Err(RegistryError::ReservedNamespace(_))
        ));
        assert!(matches!(
            registry.register(&ns("coldline"), decl("coldline.evil", 1, "")),
            Err(RegistryError::ReservedNamespace(_))
        ));
        assert!(matches!(
            registry.register(&ns("acme"), decl("other.thing", 1, "")),
            Err(RegistryError::WrongNamespace { .. })
        ));
        registry
            .register(&ns("acme"), decl("acme.thing", 1, ""))
            .unwrap();
        assert!(matches!(
            registry.register(&ns("acme.sub"), decl("acme.sub.x", 1, "")),
            Ok(())
        ));
        assert!(matches!(
            registry.register(&ns("acme.thing"), decl("acme.thing", 2, "")),
            Err(RegistryError::WrongNamespace { .. })
        ));
    }

    #[test]
    fn versions_only_go_up() {
        let mut registry = TypeRegistry::with_builtins().unwrap();
        registry
            .register(&ns("acme"), decl("acme.thing", 2, ""))
            .unwrap();
        assert!(matches!(
            registry.register(&ns("acme"), decl("acme.thing", 2, "")),
            Err(RegistryError::VersionNotNewer { .. })
        ));
        assert!(matches!(
            registry.register(&ns("acme"), decl("acme.thing", 1, "")),
            Err(RegistryError::VersionNotNewer { .. })
        ));
        registry
            .register(&ns("acme"), decl("acme.thing", 3, ""))
            .unwrap();
        assert_eq!(
            registry
                .latest(&"acme.thing".parse().unwrap())
                .unwrap()
                .type_ref
                .version,
            3
        );
        assert!(registry.get(&"acme.thing@2".parse().unwrap()).is_some());
        assert!(registry.get(&"acme.thing@1".parse().unwrap()).is_none());
    }

    #[test]
    fn a_type_can_place_itself_in_a_space() {
        let mut registry = TypeRegistry::with_builtins().unwrap();
        registry
            .register(&ns("acme"), decl("acme.queue", 1, "parents = [\"coldline.space\"]\ncapabilities = { container = [\"acme.ticket\"] }"))
            .unwrap();
        registry
            .register(&ns("acme"), decl("acme.ticket", 1, ""))
            .unwrap();
        let space = registry.latest(&builtin::space()).unwrap();
        let queue = registry.latest(&"acme.queue".parse().unwrap()).unwrap();
        let ticket = registry.latest(&"acme.ticket".parse().unwrap()).unwrap();
        assert!(TypeRegistry::can_contain(space, queue));
        assert!(TypeRegistry::can_contain(queue, ticket));
        assert!(!TypeRegistry::can_contain(space, ticket));
    }

    #[test]
    fn parents_are_limited() {
        let mut registry = TypeRegistry::with_builtins().unwrap();
        registry
            .register(
                &ns("acme"),
                decl("acme.queue", 1, "capabilities = { container = [] }"),
            )
            .unwrap();
        registry
            .register(&ns("acme"), decl("acme.ticket", 1, ""))
            .unwrap();
        // Another plugin cannot put its types inside acme's.
        assert!(matches!(
            registry.register(
                &ns("evil"),
                decl("evil.thing", 1, "parents = [\"acme.queue\"]")
            ),
            Err(RegistryError::ForeignParent { .. })
        ));
        assert!(matches!(
            registry.register(
                &ns("acme"),
                decl("acme.note", 1, "parents = [\"acme.ticket\"]")
            ),
            Err(RegistryError::ParentNotContainer { .. })
        ));
        // A folder-like type may nest in itself.
        registry.register(&ns("acme"), decl("acme.box", 1, "parents = [\"acme.box\", \"coldline.space\"]\ncapabilities = { container = [] }")).unwrap();
        let boxed = registry.latest(&"acme.box".parse().unwrap()).unwrap();
        assert!(TypeRegistry::can_contain(boxed, boxed));
    }

    #[test]
    fn another_namespace_cannot_take_over_a_name() {
        // `acme.sub.x` lies in both `acme` and `acme.sub`. Whoever registers it first owns it.
        let mut registry = TypeRegistry::with_builtins().unwrap();
        registry
            .register(&ns("acme.sub"), decl("acme.sub.x", 1, ""))
            .unwrap();
        assert!(matches!(
            registry.register(&ns("acme"), decl("acme.sub.x", 2, "")),
            Err(RegistryError::NameTaken { .. })
        ));
        registry
            .register(&ns("acme.sub"), decl("acme.sub.x", 2, ""))
            .unwrap();
        assert_eq!(
            registry.owner(&"acme.sub.x".parse().unwrap()),
            Some(&ns("acme.sub"))
        );
    }
}
