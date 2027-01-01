//! Property tests for `access()` and the sharing rules (CLAUDE.md: authz is checked with
//! property tests against a small, obviously correct reference model).
//!
//! The reference model is spec 4.9's role table written out as a grid of yes and no, plus the
//! two implicit grants of spec 4.12, and the cap at Commenter on entries inherited through an
//! announcement channel (decision 0052). It knows nothing about the catalog.

#![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

use std::collections::BTreeSet;

use proptest::prelude::*;
use scribant_authz::{
    Access, Action, CoreVerb, Entry, GrantRefusal, OrgAction, OrgRole, RoleCatalog, SpaceCreation,
    Subject, Target, access, can_create, check_appoint, check_attach, check_grant, may_archive,
    may_decide_emergency, may_dismiss, org_can,
};
use scribant_model::{Manifest, PrincipalId, RoleName, TypeDecl, TypeRegistry, builtin};
use time::{Duration, OffsetDateTime};

/// Spec 4.9, row by row: view, comment, edit, `create_child`, share, delete, manage.
const TABLE: [(&str, [bool; 7]); 6] = [
    (
        "coldline.viewer",
        [true, false, false, false, false, false, false],
    ),
    (
        "coldline.commenter",
        [true, true, false, false, false, false, false],
    ),
    (
        "coldline.contributor",
        [true, true, false, true, false, false, false],
    ),
    (
        "coldline.editor",
        [true, true, true, true, false, false, false],
    ),
    ("coldline.manager", [true; 7]),
    ("coldline.owner", [true; 7]),
];

const VERBS: [CoreVerb; 7] = [
    CoreVerb::View,
    CoreVerb::Comment,
    CoreVerb::Edit,
    CoreVerb::CreateChild,
    CoreVerb::Share,
    CoreVerb::Delete,
    CoreVerb::Manage,
];

fn decl(author_grant: bool) -> TypeDecl {
    Manifest::parse(&format!(
        "[type.\"acme.thing\"]\nversion = 1\nverbs = [\"thing.poke\"]\ncapabilities = {{ author_grant = {author_grant} }}\n"
    ))
    .unwrap()
    .types
    .remove(0)
}

/// A small world: four principals; the subject is principal 0 and belongs to some of 1 to 3.
fn principals() -> Vec<PrincipalId> {
    (0..4).map(|_| PrincipalId::generate()).collect()
}

/// One entry: principal, role, hours until it lapses, and whether it is capped.
type CaseEntry = (usize, usize, Option<i64>, bool);

#[derive(Debug, Clone)]
struct Case {
    entries: Vec<CaseEntry>,
    groups: BTreeSet<usize>,
    active: bool,
    owner: usize,
    creator: usize,
    author_grant: bool,
}

fn case() -> impl Strategy<Value = Case> {
    (
        prop::collection::vec(
            (
                0..4usize,
                0..6usize,
                prop::option::of(-3i64..3),
                prop::bool::weighted(0.3),
            ),
            0..8,
        ),
        prop::collection::btree_set(1..4usize, 0..3),
        prop::bool::weighted(0.9),
        0..4usize,
        0..4usize,
        any::<bool>(),
    )
        .prop_map(
            |(entries, groups, active, owner, creator, author_grant)| Case {
                entries,
                groups,
                active,
                owner,
                creator,
                author_grant,
            },
        )
}

struct Built {
    subject: Subject,
    entries: Vec<Entry>,
    decl: TypeDecl,
    ids: Vec<PrincipalId>,
    now: OffsetDateTime,
}

fn build(c: &Case) -> Built {
    let ids = principals();
    let now = OffsetDateTime::now_utc();
    let mut set: BTreeSet<_> = c.groups.iter().map(|&g| ids[g]).collect();
    set.insert(ids[0]);
    Built {
        subject: Subject {
            user: ids[0],
            active: c.active,
            principals: set,
            org_roles: BTreeSet::new(),
        },
        entries: c
            .entries
            .iter()
            .map(|&(p, r, hours, capped)| Entry {
                principal: ids[p],
                role: TABLE[r].0.parse().unwrap(),
                expires: hours.map(|h| now + Duration::hours(h) + Duration::seconds(1)),
                capped,
            })
            .collect(),
        decl: decl(c.author_grant),
        ids,
        now,
    }
}

/// The reference model.
fn reference(c: &Case) -> BTreeSet<CoreVerb> {
    let mut allowed = BTreeSet::new();
    if !c.active {
        return allowed;
    }
    // Commenter's row: what a capped entry can give at most.
    let cap = TABLE[1].1;
    for &(p, r, hours, capped) in &c.entries {
        let mine = p == 0 || c.groups.contains(&p);
        let lapsed = hours.is_some_and(|h| h < 0);
        if mine && !lapsed {
            for (i, yes) in TABLE[r].1.iter().enumerate() {
                if *yes && (!capped || cap[i]) {
                    allowed.insert(VERBS[i]);
                }
            }
        }
    }
    if c.owner == 0 {
        allowed.extend(VERBS);
    }
    if c.creator == 0 && c.author_grant {
        allowed.insert(CoreVerb::Edit);
        allowed.insert(CoreVerb::Delete);
    }
    allowed
}

fn evaluate(b: &Built, c: &Case, entries: &[Entry]) -> Access {
    let target = Target {
        decl: &b.decl,
        is_root: false,
        owner: b.ids[c.owner],
        created_by: b.ids[c.creator],
        archived: false,
    };
    access(
        &RoleCatalog::with_builtins(),
        &b.subject,
        target,
        entries,
        b.now,
    )
}

fn core(a: &Access) -> BTreeSet<CoreVerb> {
    VERBS.into_iter().filter(|v| a.allows_core(*v)).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn agrees_with_the_reference(c in case()) {
        let b = build(&c);
        prop_assert_eq!(core(&evaluate(&b, &c, &b.entries)), reference(&c));
    }

    /// Manager and Owner, and only they, hold the type's own verb (decision 0008).
    #[test]
    fn custom_verbs_follow_manager_and_owner(c in case()) {
        let b = build(&c);
        let poke: Action = "thing.poke".parse().unwrap();
        let expected = c.active
            && (c.owner == 0
                || c.entries.iter().any(|&(p, r, hours, capped)| {
                    (p == 0 || c.groups.contains(&p))
                        && r >= 4
                        && !capped
                        && hours.is_none_or(|h| h >= 0)
                }));
        prop_assert_eq!(evaluate(&b, &c, &b.entries).allows(&poke), expected);
    }

    #[test]
    fn order_and_repetition_never_matter(c in case(), seed in any::<u64>()) {
        let b = build(&c);
        let expected = evaluate(&b, &c, &b.entries);
        let mut shuffled = b.entries.clone();
        shuffled.extend(b.entries.iter().cloned());
        let n = shuffled.len().max(1);
        shuffled.rotate_left(usize::try_from(seed).unwrap_or(0) % n);
        shuffled.reverse();
        prop_assert_eq!(evaluate(&b, &c, &shuffled), expected);
    }

    #[test]
    fn more_grants_never_take_access_away(c in case(), extra in case()) {
        let b = build(&c);
        let before = evaluate(&b, &c, &b.entries);
        let mut more = b.entries.clone();
        more.extend(build(&extra).entries.into_iter().map(|mut e| {
            e.principal = b.ids[usize::from(e.principal.as_uuid().as_bytes()[15]) % 4];
            e
        }));
        let after = evaluate(&b, &c, &more);
        prop_assert!(before.verbs().is_subset(after.verbs()));
    }

    /// No escalation (spec 4.9): whatever a sharer may grant, the grantee ends up with no verb
    /// the sharer lacks.
    #[test]
    fn sharing_never_escalates(c in case(), role in 0..6usize) {
        let b = build(&c);
        let granter = evaluate(&b, &c, &b.entries);
        let role: RoleName = TABLE[role].0.parse().unwrap();
        let grantee = PrincipalId::generate();
        let target = Target {
            decl: &b.decl,
            is_root: false,
            owner: b.ids[c.owner],
            created_by: b.ids[c.creator],
            archived: false,
        };
        let catalog = RoleCatalog::with_builtins();
        if check_grant(&catalog, &granter, target, &role).is_ok() {
            let subject = Subject {
                user: grantee,
                active: true,
                principals: [grantee].into(),
                org_roles: [OrgRole::Admin].into(),
            };
            let entry = Entry { principal: grantee, role, expires: None, capped: false };
            let got = access(&catalog, &subject, target, &[entry], b.now);
            prop_assert!(got.verbs().is_subset(granter.verbs()));
        }
    }

    /// Attaching (spec 4.5, decisions 0031 and 0077): allowed exactly when the reference
    /// model gives `share` on the file, or the file is passed on from an original the model
    /// lets the attacher view. Passing on never reaches a fixed container.
    #[test]
    fn attaching_needs_share_or_sight_of_what_passes_it_on(
        on_file in case(),
        on_original in case(),
        passed in any::<bool>(),
    ) {
        let file = build(&on_file);
        let attacher = evaluate(&file, &on_file, &file.entries);
        let original = build(&on_original);
        let original_access = evaluate(&original, &on_original, &original.entries);
        let target = Target {
            decl: &file.decl,
            is_root: false,
            owner: file.ids[on_file.owner],
            created_by: file.ids[on_file.creator],
            archived: false,
        };
        let catalog = RoleCatalog::with_builtins();
        let got = check_attach(&catalog, &attacher, target, passed.then_some(&original_access));
        let may_share = reference(&on_file).contains(&CoreVerb::Share);
        let may_pass = passed && reference(&on_original).contains(&CoreVerb::View);
        prop_assert_eq!(got.is_ok(), may_share || may_pass, "{:?}", got);
        if !may_pass {
            prop_assert_eq!(got, check_grant(&catalog, &attacher, target, &"coldline.viewer".parse().unwrap()));
        }
        let fixed = Target { is_root: true, ..target };
        prop_assert!(check_attach(&catalog, &attacher, fixed, passed.then_some(&original_access)).is_err());
    }

    /// The org root: every active member may view it, and nothing else, whatever is stored.
    #[test]
    fn the_root_is_view_only(c in case()) {
        let b = build(&c);
        let target = Target {
            decl: &b.decl,
            is_root: true,
            owner: b.ids[c.owner],
            created_by: b.ids[c.creator],
            archived: false,
        };
        let got = access(&RoleCatalog::with_builtins(), &b.subject, target, &b.entries, b.now);
        let expected: BTreeSet<Action> = if c.active {
            [Action::Core(CoreVerb::View)].into()
        } else {
            BTreeSet::new()
        };
        prop_assert_eq!(got.verbs(), &expected);
    }
}

/// A post that may hold posts, replied to with `comment` (decision 0052), pages, added with
/// `edit` (decision 0111), and notes, made with `create_child`.
fn post_decl() -> TypeDecl {
    Manifest::parse(
        "[type.\"acme.post\"]\nversion = 1\n\
         capabilities = { container = [\"acme.post\", \"acme.note\", \"acme.page\"], create = { \"acme.post\" = \"comment\", \"acme.page\" = \"edit\" } }\n\
         [type.\"acme.note\"]\nversion = 1\n\
         [type.\"acme.page\"]\nversion = 1\n",
    )
    .unwrap()
    .types
    .into_iter()
    .find(|d| d.type_ref.name.as_str() == "acme.post")
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    /// A capped entry gives only what its role shares with Commenter, and holds no role, so it
    /// can never let anyone share or manage (decision 0052).
    #[test]
    fn capped_entries_give_at_most_comment(c in case()) {
        let mut c = c;
        for e in &mut c.entries {
            e.3 = true;
        }
        c.owner = 1;
        c.creator = 1;
        let b = build(&c);
        let got = evaluate(&b, &c, &b.entries);
        prop_assert!(core(&got).is_subset(&[CoreVerb::View, CoreVerb::Comment].into()));
        prop_assert!(TABLE.iter().all(|(r, _)| !got.holds(&r.parse().unwrap())));
        let role: RoleName = TABLE[0].0.parse().unwrap();
        let target = Target {
            decl: &b.decl,
            is_root: false,
            owner: b.ids[c.owner],
            created_by: b.ids[c.creator],
            archived: false,
        };
        prop_assert!(check_grant(&RoleCatalog::with_builtins(), &got, target, &role).is_err());
    }

    /// The fixed containers: every active member may view them, and start a direct
    /// conversation, send a mail item or upload a file to attach in them; nothing else is
    /// allowed on them whatever is stored, and nobody grants on them (decisions 0052, 0065 and
    /// 0076).
    #[test]
    fn the_fixed_containers_are_view_only(c in case()) {
        let registry = TypeRegistry::with_builtins().unwrap();
        let b = build(&c);
        let catalog = RoleCatalog::with_builtins();
        for (container, only) in [
            (builtin::direct_container(), builtin::chat_direct()),
            (builtin::mail_container(), builtin::mail_item()),
            (builtin::attachments_container(), builtin::file()),
        ] {
            let container = registry.latest(&container).unwrap();
            let target = Target {
                decl: container,
                is_root: false,
                owner: b.ids[c.owner],
                created_by: b.ids[c.creator],
                archived: false,
            };
            let got = access(&catalog, &b.subject, target, &b.entries, b.now);
            let expected: BTreeSet<Action> = if c.active {
                [Action::Core(CoreVerb::View)].into()
            } else {
                BTreeSet::new()
            };
            prop_assert_eq!(got.verbs(), &expected);
            let role: RoleName = TABLE[5].0.parse().unwrap();
            prop_assert_eq!(check_grant(&catalog, &got, target, &role), Err(GrantRefusal::Root));
            for child in [
                builtin::chat_direct(),
                builtin::mail_item(),
                builtin::mail_mailbox(),
                builtin::file(),
                builtin::chat_channel(),
                builtin::space(),
            ] {
                let allowed = c.active && child == only;
                let child = registry.latest(&child).unwrap();
                let made = can_create(
                    &catalog, &b.subject, target, &b.entries, child, SpaceCreation::Members, b.now,
                );
                prop_assert_eq!(made, allowed);
            }
        }
    }

    /// Creating a child takes the verb its parent's type names for it: `comment` for a reply,
    /// `edit` for a page, `create_child` for anything else (decisions 0052 and 0111).
    #[test]
    fn creating_takes_the_parents_create_verb(c in case()) {
        let b = build(&c);
        let post = post_decl();
        let note = Manifest::parse("[type.\"acme.note\"]\nversion = 1\n").unwrap().types.remove(0);
        let target = Target {
            decl: &post,
            is_root: false,
            owner: b.ids[c.owner],
            created_by: b.ids[c.creator],
            archived: false,
        };
        let mut model = c.clone();
        model.author_grant = true;
        let allowed = reference(&model);
        let catalog = RoleCatalog::with_builtins();
        let reply = can_create(&catalog, &b.subject, target, &b.entries, &post, SpaceCreation::Members, b.now);
        prop_assert_eq!(reply, allowed.contains(&CoreVerb::Comment));
        let child = can_create(&catalog, &b.subject, target, &b.entries, &note, SpaceCreation::Members, b.now);
        prop_assert_eq!(child, allowed.contains(&CoreVerb::CreateChild));
        let page = Manifest::parse("[type.\"acme.page\"]\nversion = 1\n").unwrap().types.remove(0);
        let added = can_create(&catalog, &b.subject, target, &b.entries, &page, SpaceCreation::Members, b.now);
        prop_assert_eq!(added, allowed.contains(&CoreVerb::Edit));
    }
}

/// The org roles the next properties draw from: none, Auditor, Admin, Owner. Only the last
/// two run the org.
const ONE_ORG_ROLE: [Option<OrgRole>; 4] = [
    None,
    Some(OrgRole::Auditor),
    Some(OrgRole::Admin),
    Some(OrgRole::Owner),
];

/// Whether the reference model has the subject hold Manager or Owner on the object: through
/// the owner field, or an entry of theirs that has not lapsed and is not capped.
fn manages(c: &Case) -> bool {
    c.active
        && (c.owner == 0
            || c.entries.iter().any(|&(p, r, hours, capped)| {
                (p == 0 || c.groups.contains(&p))
                    && r >= 4
                    && !capped
                    && hours.is_none_or(|h| h >= 0)
            }))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    /// An archived space, and anything in it (spec 10.1): whoever could view it still can,
    /// nobody does anything else, and nobody makes or shares anything there. The roles
    /// someone holds stay theirs.
    #[test]
    fn an_archived_space_is_read_only(c in case()) {
        let b = build(&c);
        let live = Target {
            decl: &b.decl,
            is_root: false,
            owner: b.ids[c.owner],
            created_by: b.ids[c.creator],
            archived: false,
        };
        let archived = Target { archived: true, ..live };
        let catalog = RoleCatalog::with_builtins();
        let before = access(&catalog, &b.subject, live, &b.entries, b.now);
        let got = access(&catalog, &b.subject, archived, &b.entries, b.now);
        let expected: BTreeSet<Action> = if reference(&c).contains(&CoreVerb::View) {
            [Action::Core(CoreVerb::View)].into()
        } else {
            BTreeSet::new()
        };
        prop_assert_eq!(got.verbs(), &expected);
        // Someone disabled is refused as anyone disabled is, before the space is looked at.
        prop_assert_eq!(got.archived(), c.active);
        prop_assert!(!before.archived());
        for (role, _) in TABLE {
            let role: RoleName = role.parse().unwrap();
            prop_assert_eq!(got.holds(&role), before.holds(&role));
            prop_assert!(check_grant(&catalog, &got, archived, &role).is_err());
        }
        let post = post_decl();
        let parent = Target { decl: &post, ..archived };
        for child in ["acme.post", "acme.note", "acme.page"] {
            let child = Manifest::parse(&format!("[type.\"{child}\"]\nversion = 1\n")).unwrap().types.remove(0);
            prop_assert!(!can_create(&catalog, &b.subject, parent, &b.entries, &child, SpaceCreation::Members, b.now));
        }
    }

    /// Archiving a space and bringing it back (spec 10.1): for an Owner or Admin of the org,
    /// and for whoever holds Manager or Owner on the space, archived or not.
    #[test]
    fn those_who_run_the_org_or_manage_a_space_archive_it(c in case(), org in 0..4usize, archived in any::<bool>()) {
        let mut b = build(&c);
        b.subject.org_roles = ONE_ORG_ROLE[org].into_iter().collect();
        let target = Target {
            decl: &b.decl,
            is_root: false,
            owner: b.ids[c.owner],
            created_by: b.ids[c.creator],
            archived,
        };
        let on_it = access(&RoleCatalog::with_builtins(), &b.subject, target, &b.entries, b.now);
        let expected = c.active && (org >= 2 || manages(&c));
        prop_assert_eq!(may_archive(&b.subject, &on_it), expected);
    }

    /// Appointing a Manager as one who runs the org (spec 4.11, 10.1): an active Owner or
    /// Admin, on a space that is not archived, the Manager role alone, and never themselves or
    /// a group they are in. Removing one is the same, whoever it is.
    #[test]
    fn those_who_run_the_org_appoint_managers_and_never_themselves(
        c in case(),
        org in 0..4usize,
        principal in 0..4usize,
        role in 0..6usize,
        space in any::<bool>(),
        archived in any::<bool>(),
        root in prop::bool::weighted(0.1),
    ) {
        let registry = TypeRegistry::with_builtins().unwrap();
        let mut b = build(&c);
        b.subject.org_roles = ONE_ORG_ROLE[org].into_iter().collect();
        let decl = if space { registry.latest(&builtin::space()).unwrap() } else { &b.decl };
        let target = Target {
            decl,
            is_root: root,
            owner: b.ids[c.owner],
            created_by: b.ids[c.creator],
            archived,
        };
        let role: RoleName = TABLE[role].0.parse().unwrap();
        let may = c.active && org >= 2 && space && !root && !archived && role.as_str() == "coldline.manager";
        let own = principal == 0 || c.groups.contains(&principal);
        prop_assert_eq!(may_dismiss(&b.subject, target, &role), may);
        let got = check_appoint(&b.subject, target, b.ids[principal], &role);
        prop_assert_eq!(got.is_ok(), may && !own, "{:?}", got);
        if may && own {
            prop_assert_eq!(got, Err(GrantRefusal::Yourself));
        }
    }
}

/// The kinds of annotation the next property draws from: private, shared per person with a
/// core verb, and shared per object with a core verb (decision 0028).
#[derive(Debug, Clone, Copy)]
enum Shape {
    Private,
    PerPerson(usize),
    PerObject(usize),
}

fn shape() -> impl Strategy<Value = Shape> {
    prop_oneof![
        Just(Shape::Private),
        (0..VERBS.len()).prop_map(Shape::PerPerson),
        (0..VERBS.len()).prop_map(Shape::PerObject),
    ]
}

fn annotation_kind(shape: Shape) -> scribant_model::AnnotationKind {
    let text = match shape {
        Shape::Private => "[annotation.\"t.k\"]\nshared = false\n".to_owned(),
        Shape::PerPerson(v) => format!(
            "[annotation.\"t.k\"]\nshared = true\nverb = \"{}\"\n",
            VERBS[v].as_str()
        ),
        Shape::PerObject(v) => format!(
            "[annotation.\"t.k\"]\nshared = true\nper = \"object\"\nverb = \"{}\"\n",
            VERBS[v].as_str()
        ),
    };
    Manifest::parse(&text).unwrap().annotations.remove(0)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    /// Annotations follow their object's access, as decision 0028 lists the rules, written out
    /// here case by case over the reference model's verbs.
    #[test]
    fn annotations_follow_their_object(c in case(), shape in shape(), mine in any::<bool>(), clear in any::<bool>()) {
        use scribant_authz::{AnnotationOp, may_see_annotation, may_write_annotation};
        let b = build(&c);
        let access = evaluate(&b, &c, &b.entries);
        let allowed = reference(&c);
        let kind = annotation_kind(shape);
        let holder = match shape {
            Shape::PerObject(_) => None,
            _ if mine => Some(b.ids[0]),
            _ => Some(b.ids[1]),
        };
        let op = if clear { AnnotationOp::Clear } else { AnnotationOp::Set };
        let view = allowed.contains(&CoreVerb::View);
        let expected_see = view && (kind.shared || mine);
        let expected_write = view && match shape {
            Shape::Private => mine,
            Shape::PerObject(v) => allowed.contains(&VERBS[v]),
            Shape::PerPerson(_) if clear => mine || allowed.contains(&CoreVerb::Manage),
            Shape::PerPerson(v) => mine && allowed.contains(&VERBS[v]),
        };
        prop_assert_eq!(may_see_annotation(&access, &b.subject, kind.shared, holder), expected_see);
        prop_assert_eq!(may_write_annotation(&access, &b.subject, &kind, holder, op).is_ok(), expected_write);
    }
}

/// Spec 4.11 and 10.1, as a table: which org roles may do each org action. Nobody else may,
/// and a disabled user may do none.
const ORG_TABLE: [(OrgAction, &[OrgRole]); 13] = [
    (OrgAction::RegisterTypes, &[OrgRole::Owner, OrgRole::Admin]),
    (OrgAction::ManagePeople, &[OrgRole::Owner, OrgRole::Admin]),
    (OrgAction::ManageGroups, &[OrgRole::Owner, OrgRole::Admin]),
    (OrgAction::ManageRoles, &[OrgRole::Owner, OrgRole::Admin]),
    (OrgAction::ManagePolicies, &[OrgRole::Owner, OrgRole::Admin]),
    (OrgAction::AssignOrgRoles, &[OrgRole::Owner]),
    (OrgAction::RenameOrg, &[OrgRole::Owner]),
    (OrgAction::UpgradeServer, &[OrgRole::Owner]),
    (OrgAction::ManageJobs, &[OrgRole::Owner, OrgRole::Admin]),
    (OrgAction::ManageMail, &[OrgRole::Owner, OrgRole::Admin]),
    (OrgAction::ManageSpaces, &[OrgRole::Owner, OrgRole::Admin]),
    (
        OrgAction::ReadAudit,
        &[OrgRole::Owner, OrgRole::Admin, OrgRole::Auditor],
    ),
    (
        OrgAction::EmergencyAccess,
        &[OrgRole::Owner, OrgRole::Admin],
    ),
];

const ORG_ROLES: [OrgRole; 3] = [OrgRole::Owner, OrgRole::Admin, OrgRole::Auditor];

proptest! {
    /// Org actions agree with the table, whatever mix of org roles a person holds.
    #[test]
    fn org_actions_agree_with_the_table(
        held in proptest::collection::btree_set(0..ORG_ROLES.len(), 0..=ORG_ROLES.len()),
        active in any::<bool>(),
        action in 0..ORG_TABLE.len(),
    ) {
        let user = PrincipalId::generate();
        let subject = Subject {
            user,
            active,
            principals: [user].into(),
            org_roles: held.iter().map(|&i| ORG_ROLES[i]).collect(),
        };
        let (action, allowed) = ORG_TABLE[action];
        let expected = active && subject.org_roles.iter().any(|r| allowed.contains(r));
        prop_assert_eq!(org_can(&subject, action), expected, "{:?}", action);
        // Emergency access that waits is decided by anyone who runs the org but who asked
        // (spec 4.11).
        let runs = active && (held.contains(&0) || held.contains(&1));
        prop_assert_eq!(may_decide_emergency(&subject, PrincipalId::generate()), runs);
        prop_assert!(!may_decide_emergency(&subject, user));
    }
}
