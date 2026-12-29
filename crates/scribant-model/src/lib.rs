//! The object envelope, the type registry, schema validation and migrations (spec 4.2 to 4.7).
//!
//! Used by: Server, client core, SDK.
//!
//! This crate has no I/O. It defines what an object is, what a type declares, and whether a
//! body matches its type. `scribant-store` keeps objects in PostgreSQL; the client core keeps
//! them locally.
//!
//! Not yet here: rich-text fields and collaborative types, which wait for Phase 0 Spike 3, and
//! schema migration functions, which arrive with the plugin runtime (decision 0007).

pub mod annotation;
pub mod builtin;
pub mod clock;
pub mod decimal;
pub mod device;
pub mod email;
pub mod enrolment;
pub mod enrolment_link;
pub mod envelope;
pub mod ids;
pub mod link;
pub mod manifest;
pub mod names;
pub mod plugin;
pub mod preview;
pub mod query;
pub mod registry;
pub mod rich_text;
pub mod schema;
pub mod search;
pub mod validate;

pub use annotation::{Annotation, AnnotationChange, AnnotationKind, Per};
pub use clock::{Clock, SetClock, SystemClock};
pub use device::{InvalidPublicKey, KeyKind, Platform, PublicKey, UnknownName};
pub use email::{AddressError, EmailAddress};
pub use enrolment::{EnrolmentCode, InvalidCode};
pub use enrolment_link::{EnrolmentLink, InvalidLink};
pub use envelope::{MAX_ANCESTORS, Object, State, Trash};
pub use ids::{AnnotationId, DeviceId, GrantId, MutationId, ObjectId, OrgId, PrincipalId};
pub use link::{Link, LinkType, UnknownLinkType};
pub use manifest::{Manifest, RawRoleDecl, RoleDecl};
pub use names::{FieldName, Namespace, RoleName, TypeName, TypeRef, Verb};
pub use plugin::{PluginManifest, ScopeAccess, Scopes, TypePattern};
pub use query::{Filter, Order, OrderBy, Query, QueryCursor, QueryPage};
pub use registry::{RegistryError, TypeRegistry};
pub use schema::{CreateVerb, DeclError, Granting, MAX_WINDOW, TypeDecl, Versioned};
pub use validate::{BodyErrors, FieldError, Reference, ValidBody, validate_body};
