//! Deciding access: `can()` (spec 4.10 to 4.14).
//!
//! The store hands this module everything a decision needs: who is acting (their principal set
//! and org roles), the object's own fields, and the entries stored at the object's access
//! boundary. Nothing here reads the database, so the same rules can be tested exhaustively and
//! used by the client core for display hints.

use std::collections::BTreeSet;

use scribant_model::{CreateVerb, PrincipalId, RoleName, TypeDecl, TypeName, builtin};
use time::OffsetDateTime;

use crate::roles::{self, RoleCatalog};
use crate::verbs::{Action, CoreVerb};

/// An org role (spec 4.11). Org roles govern how the org is run and grant no access to content.
/// Every active user is a Member; these are held on top of that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OrgRole {
    /// Everything an Admin can do, plus appointing Owners, Admins and Auditors.
    Owner,
    /// Manages people, groups, roles, policies, spaces and plugins.
    Admin,
    /// Reads and exports the audit log (step 4).
    Auditor,
}

impl OrgRole {
    /// The role as stored.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Admin => "admin",
            Self::Auditor => "auditor",
        }
    }

    /// The role from its stored name.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        [Self::Owner, Self::Admin, Self::Auditor]
            .into_iter()
            .find(|r| r.as_str() == s)
    }
}

/// Something done to the org rather than to an object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrgAction {
    /// Register types and roles from a plugin manifest.
    RegisterTypes,
    /// Add users, disable and re-enable them.
    ManagePeople,
    /// Create groups and change their members.
    ManageGroups,
    /// Define, change and remove the org's own roles.
    ManageRoles,
    /// Change org policies (spec 10.2).
    ManagePolicies,
    /// Give or take away an org role, or disable an Owner.
    AssignOrgRoles,
    /// Change the org's name (spec 10.1), which everyone sees in every app.
    RenameOrg,
    /// Have the server upgraded to a new release from the console (spec 6.9): it interrupts
    /// everyone.
    UpgradeServer,
    /// See the org's background jobs that have failed too often, and run them again (spec 6.4,
    /// 10.1 "Health").
    ManageJobs,
    /// Add and check the org's mail domains, with their DKIM keys, and give people and role
    /// mailboxes external addresses on them (spec 6.8, 10.1 "Mail domains").
    ManageMail,
    /// See every space of the org by what is known about it, and never by what is in it: its
    /// name, who manages it, how many people it reaches, its size and when it last changed
    /// (spec 4.11, 10.1 "Spaces").
    ManageSpaces,
    /// Read, search and export the audit log, and check its chain (spec 4.11, 6.12): for
    /// Auditors too, who change nothing.
    ReadAudit,
    /// Ask for emergency access to an object, see the org's requests, and end one (spec
    /// 4.11). Deciding someone's request is [`may_decide_emergency`].
    EmergencyAccess,
}

/// Who is acting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subject {
    /// The user.
    pub user: PrincipalId,
    /// Disabled users can do nothing (spec 10.3).
    pub active: bool,
    /// The user and every group they belong to, directly or through nested groups.
    pub principals: BTreeSet<PrincipalId>,
    /// Their org roles.
    pub org_roles: BTreeSet<OrgRole>,
}

impl Subject {
    fn is_admin(&self) -> bool {
        self.org_roles.contains(&OrgRole::Owner) || self.org_roles.contains(&OrgRole::Admin)
    }
}

/// One stored (principal, role) pair at an access boundary, from one grant (spec 4.14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Who.
    pub principal: PrincipalId,
    /// Which role.
    pub role: RoleName,
    /// When the grant lapses, if it does.
    pub expires: Option<OffsetDateTime>,
    /// Inherited through a container whose inheritance is capped at Commenter (decision
    /// 0052): it gives only the verbs its role shares with Commenter, and holds no role.
    pub capped: bool,
}

impl Entry {
    fn live_at(&self, now: OffsetDateTime) -> bool {
        self.expires.is_none_or(|e| e > now)
    }
}

/// The object a decision is about: the envelope fields that implicit grants come from.
#[derive(Debug, Clone, Copy)]
pub struct Target<'a> {
    /// The object's type.
    pub decl: &'a TypeDecl,
    /// Whether it is the org root, which follows its own rules (decision 0008).
    pub is_root: bool,
    /// The owner field.
    pub owner: PrincipalId,
    /// Who created it.
    pub created_by: PrincipalId,
    /// Whether it is an archived space, or anything in one (spec 10.1): it can be read as
    /// before, and nobody changes it until the space is brought back.
    pub archived: bool,
}

/// What an entry inherited through a capped container can give at most: Commenter's verbs
/// (decision 0052).
const CAP: [CoreVerb; 2] = [CoreVerb::View, CoreVerb::Comment];

impl Target<'_> {
    /// The org root and its fixed containers, Direct, Mail and Attachments, which grants never
    /// reach (decisions 0052, 0065 and 0076).
    fn is_fixed(&self) -> bool {
        self.is_root || self.fixed_child().is_some()
    }

    /// For the fixed containers, the one type anyone may create in them: a direct
    /// conversation, whose access comes from its participants; a mail item, whose access
    /// comes from its addressing; or a file to attach, which is its uploader's until attaching
    /// it gives a message's readers Viewer. Mailboxes are made only by the platform (decisions
    /// 0065 and 0076).
    fn fixed_child(&self) -> Option<TypeName> {
        let name = &self.decl.type_ref.name;
        if *name == builtin::direct_container() {
            Some(builtin::chat_direct())
        } else if *name == builtin::mail_container() {
            Some(builtin::mail_item())
        } else if *name == builtin::attachments_container() {
            Some(builtin::file())
        } else {
            None
        }
    }
}

/// What a subject may do on one object.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Access {
    verbs: BTreeSet<Action>,
    roles: BTreeSet<RoleName>,
    archived: bool,
}

impl Access {
    /// Is `action` allowed?
    #[must_use]
    pub fn allows(&self, action: &Action) -> bool {
        self.verbs.contains(action)
    }

    /// Is the core verb allowed?
    #[must_use]
    pub fn allows_core(&self, verb: CoreVerb) -> bool {
        self.verbs.contains(&Action::Core(verb))
    }

    /// Every allowed action.
    #[must_use]
    pub fn verbs(&self) -> &BTreeSet<Action> {
        &self.verbs
    }

    /// Does the subject hold `role` here, through a grant or implicitly?
    #[must_use]
    pub fn holds(&self, role: &RoleName) -> bool {
        self.roles.contains(role)
    }

    /// Whether the object is in an archived space, so that only `view` is left of what the
    /// subject would otherwise be allowed: a refusal can then say why.
    #[must_use]
    pub fn archived(&self) -> bool {
        self.archived
    }
}

/// What `subject` may do on `target`, given the entries at its access boundary (spec 4.14):
///
/// 1. Entries whose principal is in the subject's principal set and which have not lapsed.
/// 2. Implicit grants from the object's fields (spec 4.12): the owner holds Owner, and the
///    creator keeps `edit` and `delete` unless the type turns that off.
/// 3. Each role's verbs as they apply to the object's type.
///
/// An entry inherited through a capped container gives at most `view` and `comment`, and holds
/// no role, so it never lets anyone share or manage (decision 0052).
///
/// In an archived space (spec 10.1) only `view` is left of all that, for everyone: the roles
/// someone holds are still theirs, so that a Manager can bring the space back
/// ([`may_archive`]).
///
/// The org root and the Direct container are the exception (decisions 0008 and 0052): every
/// active member may view them, and nothing else is allowed on them through grants or their
/// owner field.
#[must_use]
pub fn access(
    catalog: &RoleCatalog,
    subject: &Subject,
    target: Target<'_>,
    entries: &[Entry],
    now: OffsetDateTime,
) -> Access {
    let mut access = Access::default();
    if !subject.active {
        return access;
    }
    if target.is_fixed() {
        access.verbs.insert(Action::Core(CoreVerb::View));
        return access;
    }
    for entry in entries
        .iter()
        .filter(|e| subject.principals.contains(&e.principal) && e.live_at(now))
    {
        if entry.capped {
            access.verbs.extend(
                catalog
                    .verbs_on(&entry.role, target.decl)
                    .into_iter()
                    .filter(|a| CAP.iter().any(|c| *a == Action::Core(*c))),
            );
        } else {
            access.roles.insert(entry.role.clone());
        }
    }
    if target.owner == subject.user {
        access.roles.insert(roles::owner());
    }
    for role in &access.roles {
        access.verbs.extend(catalog.verbs_on(role, target.decl));
    }
    if target.created_by == subject.user && target.decl.capabilities.author_grant {
        access.verbs.insert(Action::Core(CoreVerb::Edit));
        access.verbs.insert(Action::Core(CoreVerb::Delete));
    }
    if target.archived {
        access.archived = true;
        access
            .verbs
            .retain(|action| *action == Action::Core(CoreVerb::View));
    }
    access
}

/// Shorthand: is `action` allowed?
#[must_use]
pub fn can(
    catalog: &RoleCatalog,
    subject: &Subject,
    target: Target<'_>,
    entries: &[Entry],
    now: OffsetDateTime,
    action: &Action,
) -> bool {
    access(catalog, subject, target, entries, now).allows(action)
}

/// Who may create spaces (spec 10.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpaceCreation {
    /// Every active member. The default.
    Members,
    /// Only Owners and Admins.
    Admins,
}

impl SpaceCreation {
    /// The policy as stored.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Members => "members",
            Self::Admins => "admins",
        }
    }

    /// The policy from its stored name.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        [Self::Members, Self::Admins]
            .into_iter()
            .find(|p| p.as_str() == s)
    }
}

/// Who may send mail to addresses outside the org (spec 10.2), of those who hold
/// `mail.send_external` on the mailbox it is sent from. The policy only ever narrows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalMail {
    /// Each mailbox's people. The default.
    Members,
    /// Only Owners and Admins, from the mailboxes that let them.
    Admins,
    /// Nobody: the org's mail stays inside it.
    Nobody,
}

impl ExternalMail {
    /// Every value.
    pub const ALL: [Self; 3] = [Self::Members, Self::Admins, Self::Nobody];

    /// The policy as stored.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Members => "members",
            Self::Admins => "admins",
            Self::Nobody => "nobody",
        }
    }

    /// The policy from its stored name.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_str() == s)
    }
}

/// May `subject` send mail outside the org under `policy`? This is asked of someone who
/// already holds `mail.send_external` on the mailbox; it gives nobody the verb.
#[must_use]
pub fn may_send_external(subject: &Subject, policy: ExternalMail) -> bool {
    subject.active
        && match policy {
            ExternalMail::Members => true,
            ExternalMail::Admins => subject.is_admin(),
            ExternalMail::Nobody => false,
        }
}

/// May `subject` create an object of type `child` in `parent`? In the org root only spaces can
/// be created, by whoever the space-creation policy allows. In the Direct container every
/// active member may start a direct conversation, whose access comes from its participants
/// (decision 0052), in the Mail container send a mail item, whose access comes from its
/// addressing (decision 0065), and in the Attachments container upload a file (decision 0076). Anywhere else it takes the verb the parent's type names for that child:
/// `create_child`, or `comment` for a reply.
#[must_use]
pub fn can_create(
    catalog: &RoleCatalog,
    subject: &Subject,
    parent: Target<'_>,
    parent_entries: &[Entry],
    child: &TypeDecl,
    policy: SpaceCreation,
    now: OffsetDateTime,
) -> bool {
    if parent.is_root {
        return subject.active
            && child.type_ref.name == builtin::space()
            && (policy == SpaceCreation::Members || subject.is_admin());
    }
    if let Some(allowed) = parent.fixed_child() {
        return subject.active && child.type_ref.name == allowed;
    }
    let verb = match parent.decl.create_verb(&child.type_ref.name) {
        CreateVerb::CreateChild => CoreVerb::CreateChild,
        CreateVerb::Comment => CoreVerb::Comment,
        CreateVerb::Edit => CoreVerb::Edit,
    };
    access(catalog, subject, parent, parent_entries, now).allows_core(verb)
}

/// Why a grant may not be added or removed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GrantRefusal {
    /// Grants on the org root would reach every space (decision 0008).
    #[error(
        "grants cannot be added to the org root or its Direct, Mail and Attachments containers"
    )]
    Root,
    /// Sharing takes `share` on the object.
    #[error("sharing needs the `share` verb on this object")]
    NoShare,
    /// No such role.
    #[error("no role `{0}`")]
    UnknownRole(RoleName),
    /// The role allows nothing on this type.
    #[error("role `{0}` allows nothing on this type")]
    Inapplicable(RoleName),
    /// No escalation: the role allows verbs the sharer does not hold here (spec 4.9).
    #[error("role `{role}` allows `{verb}`, which you do not hold here")]
    Escalation {
        /// The role.
        role: RoleName,
        /// One verb the sharer lacks.
        verb: Action,
    },
    /// Only an Owner grants or removes the Owner role (spec 4.9, decision 0008).
    #[error("only an Owner can grant or remove the Owner role")]
    OwnerOnly,
    /// Someone whose only route to a space is running the org gives nobody but others a place
    /// in it (spec 4.11).
    #[error(
        "you cannot make yourself, or a group you are in, a Manager of a space you have no access to"
    )]
    Yourself,
}

/// May someone attach `file` to an object, so that everyone who can view the object views the
/// file (spec 4.5, decisions 0031 and 0077)? Attaching grants Viewer, so it needs what granting
/// Viewer needs: `share` on the file. Or the file is passed on: `passed_from` is the attacher's
/// access on an original that attaches it, which the new object names in a field that passes
/// attachments on, as a forward names what it forwards. What they may view there, they may
/// pass on.
///
/// # Errors
/// The rule the attachment breaks, as for granting Viewer.
pub fn check_attach(
    catalog: &RoleCatalog,
    attacher: &Access,
    file: Target<'_>,
    passed_from: Option<&Access>,
) -> Result<(), GrantRefusal> {
    if passed_from.is_some_and(|original| original.allows_core(CoreVerb::View)) && !file.is_fixed()
    {
        return Ok(());
    }
    check_grant(catalog, attacher, file, &roles::viewer())
}

/// May someone with `granter` access on `target` grant `role` there?
///
/// # Errors
/// The rule the grant breaks.
pub fn check_grant(
    catalog: &RoleCatalog,
    granter: &Access,
    target: Target<'_>,
    role: &RoleName,
) -> Result<(), GrantRefusal> {
    if target.is_fixed() {
        return Err(GrantRefusal::Root);
    }
    if !granter.allows_core(CoreVerb::Share) {
        return Err(GrantRefusal::NoShare);
    }
    if catalog.get(role).is_none() {
        return Err(GrantRefusal::UnknownRole(role.clone()));
    }
    let verbs = catalog.verbs_on(role, target.decl);
    if verbs.is_empty() {
        return Err(GrantRefusal::Inapplicable(role.clone()));
    }
    if let Some(verb) = verbs.iter().find(|v| !granter.allows(v)) {
        return Err(GrantRefusal::Escalation {
            role: role.clone(),
            verb: verb.clone(),
        });
    }
    if *role == roles::owner() && !granter.holds(role) {
        return Err(GrantRefusal::OwnerOnly);
    }
    Ok(())
}

/// May someone with `granter` access on an object remove a grant of `role` from it? It needs
/// `share`, and a Manager cannot remove an Owner's grant (spec 4.9). With `own`, the grant is
/// held by the remover themselves, not through a group: anyone who can still view the object
/// may give up their own place, as in leaving a private channel, except an Owner's, which passes
/// only by transfer (decision 0062). A disabled user views nothing, so gives up nothing.
///
/// # Errors
/// The rule the removal breaks.
pub fn check_revoke(granter: &Access, role: &RoleName, own: bool) -> Result<(), GrantRefusal> {
    if own && *role != roles::owner() && granter.allows_core(CoreVerb::View) {
        return Ok(());
    }
    if !granter.allows_core(CoreVerb::Share) {
        return Err(GrantRefusal::NoShare);
    }
    if *role == roles::owner() && !granter.holds(role) {
        return Err(GrantRefusal::OwnerOnly);
    }
    Ok(())
}

/// May `subject`, who runs the org, make `principal` a Manager of the space `target` without
/// holding anything on it themselves (spec 4.11, 10.1 "Spaces")? It is how a space whose
/// Managers have all gone gets one again.
///
/// - Only an Owner or Admin may, only on a space, and only the Manager role.
/// - Never themselves, nor a group they are in: an org role gives no access to content, and
///   this must not be a way to take it.
/// - Not while the space is archived, when nothing in it changes.
///
/// # Errors
/// The rule the appointment breaks.
pub fn check_appoint(
    subject: &Subject,
    target: Target<'_>,
    principal: PrincipalId,
    role: &RoleName,
) -> Result<(), GrantRefusal> {
    may_dismiss(subject, target, role)
        .then_some(())
        .ok_or(GrantRefusal::NoShare)?;
    if subject.principals.contains(&principal) {
        return Err(GrantRefusal::Yourself);
    }
    Ok(())
}

/// May `subject`, who runs the org, remove a Manager of the space `target` without holding
/// anything on it themselves (spec 4.11, 10.1 "Spaces")? As [`check_appoint`], but anyone's
/// place may be taken away: that gives nobody access.
#[must_use]
pub fn may_dismiss(subject: &Subject, target: Target<'_>, role: &RoleName) -> bool {
    org_can(subject, OrgAction::ManageSpaces)
        && target.decl.type_ref.name == builtin::space()
        && !target.is_fixed()
        && !target.archived
        && *role == roles::manager()
}

/// May `subject`, with `access` on a space, archive it or bring it back (spec 10.1)? Those
/// who run the org may, and whoever holds the Manager or Owner role on the space, which
/// archiving does not take from them.
#[must_use]
pub fn may_archive(subject: &Subject, access: &Access) -> bool {
    org_can(subject, OrgAction::ManageSpaces)
        || (subject.active && (access.holds(&roles::manager()) || access.holds(&roles::owner())))
}

/// May `subject` approve or refuse `requester`'s request for emergency access, where the org
/// asks for a second Owner or Admin (spec 4.11, 10.2)? Anyone who runs the org but the one who
/// asked: nobody approves their own.
#[must_use]
pub fn may_decide_emergency(subject: &Subject, requester: PrincipalId) -> bool {
    org_can(subject, OrgAction::EmergencyAccess) && subject.user != requester
}

/// May someone with `access` transfer ownership? Only an Owner can (spec 4.9).
#[must_use]
pub fn may_transfer_owner(access: &Access) -> bool {
    access.holds(&roles::owner())
}

/// May `subject` do `action` to the org (spec 4.11)?
#[must_use]
pub fn org_can(subject: &Subject, action: OrgAction) -> bool {
    if !subject.active {
        return false;
    }
    match action {
        OrgAction::AssignOrgRoles | OrgAction::RenameOrg | OrgAction::UpgradeServer => {
            subject.org_roles.contains(&OrgRole::Owner)
        }
        OrgAction::RegisterTypes
        | OrgAction::ManagePeople
        | OrgAction::ManageGroups
        | OrgAction::ManageRoles
        | OrgAction::ManagePolicies
        | OrgAction::ManageJobs
        | OrgAction::ManageMail
        | OrgAction::ManageSpaces
        | OrgAction::EmergencyAccess => subject.is_admin(),
        OrgAction::ReadAudit => subject.is_admin() || subject.org_roles.contains(&OrgRole::Auditor),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subject(roles: &[OrgRole], active: bool) -> Subject {
        let user = PrincipalId::generate();
        Subject {
            user,
            active,
            principals: [user].into(),
            org_roles: roles.iter().copied().collect(),
        }
    }

    const ADMIN_ACTIONS: [OrgAction; 9] = [
        OrgAction::RegisterTypes,
        OrgAction::ManagePeople,
        OrgAction::ManageGroups,
        OrgAction::ManageRoles,
        OrgAction::ManagePolicies,
        OrgAction::ManageJobs,
        OrgAction::ManageMail,
        OrgAction::ManageSpaces,
        OrgAction::EmergencyAccess,
    ];

    /// Spec 10.2: the external mail policy lets everyone, only Owners and Admins, or nobody
    /// send outside the org, and never anyone disabled.
    #[test]
    fn the_external_mail_policy_only_narrows() {
        let member = subject(&[], true);
        let auditor = subject(&[OrgRole::Auditor], true);
        let admin = subject(&[OrgRole::Admin], true);
        let owner = subject(&[OrgRole::Owner], true);
        for who in [&member, &auditor, &admin, &owner] {
            assert!(may_send_external(who, ExternalMail::Members));
            assert!(!may_send_external(who, ExternalMail::Nobody));
        }
        assert!(!may_send_external(&member, ExternalMail::Admins));
        assert!(!may_send_external(&auditor, ExternalMail::Admins));
        assert!(may_send_external(&admin, ExternalMail::Admins));
        assert!(may_send_external(&owner, ExternalMail::Admins));
        for policy in ExternalMail::ALL {
            assert!(!may_send_external(
                &subject(&[OrgRole::Owner], false),
                policy
            ));
            assert_eq!(ExternalMail::parse(policy.as_str()), Some(policy));
        }
    }

    /// Spec 4.11: Owners and Admins run the org; only Owners assign org roles; Auditors and
    /// members change nothing; a disabled user can do nothing.
    #[test]
    fn org_actions_follow_org_roles() {
        for action in ADMIN_ACTIONS {
            assert!(
                org_can(&subject(&[OrgRole::Owner], true), action),
                "{action:?}"
            );
            assert!(
                org_can(&subject(&[OrgRole::Admin], true), action),
                "{action:?}"
            );
            assert!(
                !org_can(&subject(&[OrgRole::Auditor], true), action),
                "{action:?}"
            );
            assert!(!org_can(&subject(&[], true), action), "{action:?}");
            assert!(
                !org_can(&subject(&[OrgRole::Owner], false), action),
                "{action:?}"
            );
        }
        let assign = OrgAction::AssignOrgRoles;
        assert!(org_can(&subject(&[OrgRole::Owner], true), assign));
        assert!(!org_can(&subject(&[OrgRole::Admin], true), assign));
        assert!(!org_can(&subject(&[OrgRole::Auditor], true), assign));
        assert!(!org_can(&subject(&[OrgRole::Owner], false), assign));
    }

    /// Decision 0062: anyone who can view an object may give up a grant they hold themselves,
    /// even without `share`, except an Owner's; someone else's grant still needs `share`; and
    /// someone who views nothing, as a disabled user, gives up nothing.
    #[test]
    fn people_give_up_their_own_grants_but_not_ownership() {
        let none = Access::default();
        let viewer = Access {
            verbs: [Action::Core(CoreVerb::View)].into(),
            roles: BTreeSet::new(),
            archived: false,
        };
        for role in [roles::CONTRIBUTOR, roles::MANAGER, roles::CHAT_POSTER] {
            let role: RoleName = role.parse().unwrap();
            assert_eq!(check_revoke(&viewer, &role, true), Ok(()), "{role}");
            assert_eq!(
                check_revoke(&viewer, &role, false),
                Err(GrantRefusal::NoShare),
                "{role}"
            );
            assert_eq!(
                check_revoke(&none, &role, true),
                Err(GrantRefusal::NoShare),
                "{role}"
            );
        }
        assert_eq!(
            check_revoke(&viewer, &roles::owner(), true),
            Err(GrantRefusal::NoShare)
        );
    }
}
