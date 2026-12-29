//! The permission context every store operation takes (CLAUDE.md, spec 4.14).

use scribant_model::{Namespace, OrgId, PrincipalId};

/// Who is acting, in which org. Every store operation takes one.
///
/// The org scopes every query by row-level security. The actor must be an active user of the
/// org: each operation reads their groups, org roles and grants in its own transaction and asks
/// `scribant-authz` whether they may act (spec 4.14, decision 0008). Plugin scopes join the
/// context with the plugin runtime.
///
/// An app acting for the actor names itself: only then may the store write the types and
/// annotation kinds the app owns, such as Chat's (decision 0052).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionContext {
    org: OrgId,
    actor: PrincipalId,
    app: Option<Namespace>,
}

impl PermissionContext {
    /// A context for `actor` acting in `org`.
    #[must_use]
    pub fn new(org: OrgId, actor: PrincipalId) -> Self {
        Self {
            org,
            actor,
            app: None,
        }
    }

    /// A context for `app` acting for `actor` in `org` (decision 0052).
    #[must_use]
    pub fn for_app(org: OrgId, actor: PrincipalId, app: Namespace) -> Self {
        Self {
            org,
            actor,
            app: Some(app),
        }
    }

    /// The app acting for the actor, if one is.
    #[must_use]
    pub fn app(&self) -> Option<&Namespace> {
        self.app.as_ref()
    }

    /// The org.
    #[must_use]
    pub fn org(&self) -> OrgId {
        self.org
    }

    /// The acting principal.
    #[must_use]
    pub fn actor(&self) -> PrincipalId {
        self.actor
    }
}
