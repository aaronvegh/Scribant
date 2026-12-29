//! Who may see and change annotations (spec 8.1, decision 0028).
//!
//! Annotations have no permissions of their own: everything follows from the object they are
//! attached to.
//!
//! - **Seeing.** A shared annotation is seen by everyone who can view its object; a private one
//!   only by its holder, and only while they can view the object.
//! - **Setting.** Needs `view` on the object, and for a shared kind the kind's verb (by default
//!   `comment`). A person sets only their own annotations; a kind with one per object is set by
//!   anyone with its verb.
//! - **Clearing.** A person may always clear their own, with `view`. Someone else's shared
//!   annotation needs `manage` on the object, to moderate. A kind with one per object needs its
//!   verb.

use scribant_model::{AnnotationKind, Per, PrincipalId};

use crate::decide::{Access, Subject};
use crate::verbs::{Action, CoreVerb};

/// What is being done to an annotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotationOp {
    /// Setting it, or setting it again.
    Set,
    /// Removing it.
    Clear,
}

/// The verb a shared kind needs, or `None` for a private kind.
///
/// # Errors
/// If the kind names something that is not a verb.
pub fn kind_verb(kind: &AnnotationKind) -> Result<Option<Action>, String> {
    kind.verb
        .as_deref()
        .map(|verb| {
            verb.parse::<Action>()
                .map_err(|_| format!("`{}` needs `{verb}`, which is not a verb", kind.name))
        })
        .transpose()
}

/// May `subject`, with `access` on the object, see an annotation that is `shared` or not and
/// held by `holder`?
#[must_use]
pub fn may_see_annotation(
    access: &Access,
    subject: &Subject,
    shared: bool,
    holder: Option<PrincipalId>,
) -> bool {
    subject.active && access.allows_core(CoreVerb::View) && (shared || holder == Some(subject.user))
}

/// May `subject`, with `access` on the object, do `op` to an annotation of `kind` held by
/// `holder` (for a kind with one per object, `None`)?
///
/// # Errors
/// The action that is missing. The caller reports a missing `view` as "not found", so that ids
/// reveal nothing (decision 0008).
pub fn may_write_annotation(
    access: &Access,
    subject: &Subject,
    kind: &AnnotationKind,
    holder: Option<PrincipalId>,
    op: AnnotationOp,
) -> Result<(), Action> {
    let view = Action::Core(CoreVerb::View);
    if !subject.active || !access.allows(&view) {
        return Err(view);
    }
    // A private annotation is someone else's business only: it is not there to be cleared.
    if !kind.shared && holder != Some(subject.user) {
        return Err(view);
    }
    let verb = kind_verb(kind).map_err(|_| view.clone())?;
    let need = match (kind.per, op) {
        (Per::Person, AnnotationOp::Set) => {
            if holder != Some(subject.user) {
                return Err(Action::Core(CoreVerb::Manage));
            }
            verb
        }
        (Per::Person, AnnotationOp::Clear) if holder == Some(subject.user) => None,
        (Per::Person, AnnotationOp::Clear) => Some(Action::Core(CoreVerb::Manage)),
        (Per::Object, _) => verb,
    };
    match need {
        Some(action) if !access.allows(&action) => Err(action),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use scribant_model::{Manifest, TypeName};

    use super::*;
    use crate::decide::{Entry, Target, access};
    use crate::roles::RoleCatalog;

    fn kind(text: &str) -> AnnotationKind {
        Manifest::parse(text).unwrap().annotations.remove(0)
    }

    fn reaction() -> AnnotationKind {
        kind("[annotation.\"t.reaction\"]\nshared = true\nkeyed = true\n")
    }

    fn saved() -> AnnotationKind {
        kind("[annotation.\"t.saved\"]\nshared = false\n")
    }

    fn pin() -> AnnotationKind {
        kind("[annotation.\"t.pin\"]\nshared = true\nper = \"object\"\nverb = \"edit\"\n")
    }

    fn subject(user: PrincipalId) -> Subject {
        Subject {
            user,
            active: true,
            principals: BTreeSet::from([user]),
            org_roles: BTreeSet::new(),
        }
    }

    /// What `who` may do on a space owned by someone else, holding `role`, if any.
    fn with_role(who: &Subject, role: Option<&str>) -> Access {
        let registry = scribant_model::TypeRegistry::with_builtins().unwrap();
        let space: TypeName = "coldline.space".parse().unwrap();
        let decl = registry.latest(&space).unwrap();
        let other = PrincipalId::generate();
        let entries: Vec<Entry> = role
            .map(|r| Entry {
                principal: who.user,
                role: r.parse().unwrap(),
                expires: None,
                capped: false,
            })
            .into_iter()
            .collect();
        access(
            &RoleCatalog::with_builtins(),
            who,
            Target {
                decl,
                is_root: false,
                owner: other,
                created_by: other,
                archived: false,
            },
            &entries,
            time::OffsetDateTime::now_utc(),
        )
    }

    #[test]
    fn seeing_follows_view_and_privacy() {
        let ada = subject(PrincipalId::generate());
        let ben = PrincipalId::generate();
        let viewer = with_role(&ada, Some("coldline.viewer"));
        let nothing = with_role(&ada, None);
        assert!(may_see_annotation(&viewer, &ada, true, Some(ben)));
        assert!(may_see_annotation(&viewer, &ada, true, None));
        assert!(may_see_annotation(&viewer, &ada, false, Some(ada.user)));
        assert!(!may_see_annotation(&viewer, &ada, false, Some(ben)));
        assert!(!may_see_annotation(&nothing, &ada, true, Some(ben)));
        assert!(!may_see_annotation(&nothing, &ada, false, Some(ada.user)));
        let mut disabled = ada.clone();
        disabled.active = false;
        assert!(!may_see_annotation(
            &viewer,
            &disabled,
            false,
            Some(ada.user)
        ));
    }

    #[test]
    fn writing_needs_the_kinds_verb() {
        let ada = subject(PrincipalId::generate());
        let me = Some(ada.user);
        let ben = Some(PrincipalId::generate());
        let view = Action::Core(CoreVerb::View);
        let comment = Action::Core(CoreVerb::Comment);
        let edit = Action::Core(CoreVerb::Edit);
        let manage = Action::Core(CoreVerb::Manage);
        let (set, clear) = (AnnotationOp::Set, AnnotationOp::Clear);
        let viewer = with_role(&ada, Some("coldline.viewer"));
        let commenter = with_role(&ada, Some("coldline.commenter"));
        let editor = with_role(&ada, Some("coldline.editor"));
        let manager = with_role(&ada, Some("coldline.manager"));
        let nothing = with_role(&ada, None);

        // Private: view, and only one's own.
        assert_eq!(
            may_write_annotation(&viewer, &ada, &saved(), me, set),
            Ok(())
        );
        assert_eq!(
            may_write_annotation(&viewer, &ada, &saved(), me, clear),
            Ok(())
        );
        assert_eq!(
            may_write_annotation(&nothing, &ada, &saved(), me, set),
            Err(view.clone())
        );
        assert_eq!(
            may_write_annotation(&manager, &ada, &saved(), ben, clear),
            Err(view.clone())
        );

        // Shared, per person: the kind's verb to set; one's own may always be cleared.
        assert_eq!(
            may_write_annotation(&viewer, &ada, &reaction(), me, set),
            Err(comment.clone())
        );
        assert_eq!(
            may_write_annotation(&commenter, &ada, &reaction(), me, set),
            Ok(())
        );
        assert_eq!(
            may_write_annotation(&viewer, &ada, &reaction(), me, clear),
            Ok(())
        );
        assert_eq!(
            may_write_annotation(&commenter, &ada, &reaction(), ben, set),
            Err(manage.clone())
        );
        assert_eq!(
            may_write_annotation(&editor, &ada, &reaction(), ben, clear),
            Err(manage.clone())
        );
        assert_eq!(
            may_write_annotation(&manager, &ada, &reaction(), ben, clear),
            Ok(())
        );
        assert_eq!(
            may_write_annotation(&nothing, &ada, &reaction(), me, clear),
            Err(view.clone())
        );

        // One per object: its verb, both ways.
        assert_eq!(
            may_write_annotation(&commenter, &ada, &pin(), None, set),
            Err(edit.clone())
        );
        assert_eq!(
            may_write_annotation(&commenter, &ada, &pin(), None, clear),
            Err(edit)
        );
        assert_eq!(
            may_write_annotation(&editor, &ada, &pin(), None, set),
            Ok(())
        );
        assert_eq!(
            may_write_annotation(&editor, &ada, &pin(), None, clear),
            Ok(())
        );

        let mut disabled = ada.clone();
        disabled.active = false;
        assert_eq!(
            may_write_annotation(&manager, &disabled, &saved(), me, set),
            Err(view)
        );
    }

    #[test]
    fn a_kinds_verb_must_be_a_verb() {
        assert_eq!(kind_verb(&saved()), Ok(None));
        assert_eq!(kind_verb(&pin()), Ok(Some(Action::Core(CoreVerb::Edit))));
        let odd = kind("[annotation.\"t.odd\"]\nshared = true\nverb = \"approve\"\n");
        assert!(kind_verb(&odd).is_err());
    }
}
