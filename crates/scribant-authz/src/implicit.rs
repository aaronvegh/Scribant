//! Implicit grants from an object's fields (spec 4.12, decision 0030).
//!
//! A type marks a principal field, or a list of them, with the role its people and groups hold
//! on the object: a conversation's participants are Contributors, a mail item's recipients
//! Commenters, a mailbox's holder its Manager. The store keeps these grants beside the explicit
//! ones and rewrites them from the field in the same transaction, so they reach boundaries,
//! inheritance and listing exactly as grants do. This module decides which grants a body
//! gives, whether a writer may change them, and who sees a hidden field (Bcc).

use std::collections::BTreeSet;

use scribant_model::{FieldName, PrincipalId, RoleName, TypeDecl};
use serde_json::Value;

use crate::decide::{Access, GrantRefusal, Subject, Target, check_grant, check_revoke};
use crate::roles::RoleCatalog;

/// One implicit grant: `principal` holds `role` because it is in `field`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FieldGrant {
    /// The field it comes from.
    pub field: FieldName,
    /// Who holds it.
    pub principal: PrincipalId,
    /// The role the field gives.
    pub role: RoleName,
    /// Whether the field is hidden, so the grant is too.
    pub hidden: bool,
}

/// The principals in a field's value, in order: one for a principal field, each item for a
/// list. Anything that is not a principal id is skipped; the body has been validated already.
fn principals_in(value: Option<&Value>) -> Vec<PrincipalId> {
    let parse = |v: &Value| v.as_str().and_then(|s| s.parse().ok());
    match value {
        Some(Value::Array(items)) => items.iter().filter_map(parse).collect(),
        Some(v) => parse(v).into_iter().collect(),
        None => Vec::new(),
    }
}

/// The implicit grants `body` gives on an object of `decl` (spec 4.12).
#[must_use]
pub fn field_grants(decl: &TypeDecl, body: &Value) -> BTreeSet<FieldGrant> {
    decl.granting_fields()
        .flat_map(|(name, _, granting)| {
            principals_in(body.get(name.as_str()))
                .into_iter()
                .map(move |principal| FieldGrant {
                    field: name.clone(),
                    principal,
                    role: granting.role.clone(),
                    hidden: granting.hidden,
                })
        })
        .collect()
}

/// The principals of one field, in the order the body lists them.
#[must_use]
pub fn field_principals(body: &Value, field: &FieldName) -> Vec<PrincipalId> {
    principals_in(body.get(field.as_str()))
}

/// May someone with `writer` access on `target` change its implicit grants from `before` to
/// `after`? Putting someone in a granting field is granting them its role, and taking them out
/// is revoking it, so the rules of sharing apply (spec 4.9, 4.10): `share` on the object, no
/// role allowing more than the writer holds, and Owner never.
///
/// # Errors
/// The rule the first such change breaks.
pub fn check_field_grants(
    catalog: &RoleCatalog,
    writer: &Access,
    target: Target<'_>,
    before: &BTreeSet<FieldGrant>,
    after: &BTreeSet<FieldGrant>,
) -> Result<(), GrantRefusal> {
    for added in after.difference(before) {
        check_grant(catalog, writer, target, &added.role)?;
    }
    for removed in before.difference(after) {
        // A field's grant goes with the field's value, never as someone giving up their own.
        check_revoke(writer, &removed.role, false)?;
    }
    Ok(())
}

/// Does `subject` see `target`'s hidden fields whole? Its creator and its owner do, as the
/// sender of a mail item sees its Bcc line (decision 0030).
#[must_use]
pub fn sees_hidden(subject: &Subject, target: Target<'_>) -> bool {
    subject.active && (target.created_by == subject.user || target.owner == subject.user)
}

/// Which entries of a hidden field `subject` sees, given that they can view the object: all of
/// them if they see hidden fields whole, and otherwise only those naming them or one of their
/// groups, so a Bcc recipient sees themselves and nobody else (decision 0030).
#[must_use]
pub fn shown_hidden(
    subject: &Subject,
    target: Target<'_>,
    entries: &[PrincipalId],
) -> Vec<PrincipalId> {
    if sees_hidden(subject, target) {
        return entries.to_vec();
    }
    entries
        .iter()
        .copied()
        .filter(|p| subject.active && subject.principals.contains(p))
        .collect()
}
