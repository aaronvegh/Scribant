//! Roles, grants, inheritance, access boundaries and `can()` evaluation (spec 4.9 to 4.14).
//!
//! Used by: Server; the client core only for display hints.
//!
//! This crate decides; it does not store. `scribant-store` keeps grants and the precomputed
//! entries at each access boundary (spec 4.14) and asks this crate, on every operation, what the
//! acting user may do. There are no deny rules, so the order of grants never matters.
//!
//! Implicit grants from fields (spec 4.12, decision 0030) are in [`implicit`]. Not yet here
//! (decision 0008): emergency access (with notifications and the admin console). Plugin scopes
//! are checked by the plugin host (decision 0029).

pub mod annotations;
pub mod decide;
pub mod implicit;
pub mod roles;
pub mod verbs;

pub use annotations::{AnnotationOp, kind_verb, may_see_annotation, may_write_annotation};
pub use decide::{
    Access, Entry, ExternalMail, GrantRefusal, OrgAction, OrgRole, SpaceCreation, Subject, Target,
    access, can, can_create, check_appoint, check_attach, check_grant, check_revoke, may_archive,
    may_decide_emergency, may_dismiss, may_send_external, may_transfer_owner, org_can,
};
pub use implicit::{
    FieldGrant, check_field_grants, field_grants, field_principals, sees_hidden, shown_hidden,
};
pub use roles::{Role, RoleCatalog, RoleError, RoleSource};
pub use verbs::{Action, CoreVerb};
