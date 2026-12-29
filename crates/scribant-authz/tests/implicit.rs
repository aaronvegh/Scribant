//! Property tests for the implicit grants of spec 4.12 (decision 0030), against a small,
//! obviously correct reference model (CLAUDE.md, rule 4).
//!
//! The reference model knows spec 4.9's role table as a grid of yes and no, and the four
//! fields of a test type by name: `to` gives Commenter, `members` Contributor, `holder`
//! Manager, and `bcc`, which is hidden, Commenter. It knows nothing of the catalog or of how
//! `scribant-authz` turns fields into grants.

#![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

use std::collections::BTreeSet;

use proptest::prelude::*;
use scribant_authz::{
    Access, CoreVerb, Entry, FieldGrant, RoleCatalog, Subject, Target, access, check_field_grants,
    field_grants, sees_hidden, shown_hidden,
};
use scribant_model::{Manifest, PrincipalId, TypeDecl};
use serde_json::{Value, json};
use time::OffsetDateTime;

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
const COMMENTER: usize = 1;
const CONTRIBUTOR: usize = 2;
const MANAGER: usize = 4;

const VERBS: [CoreVerb; 7] = [
    CoreVerb::View,
    CoreVerb::Comment,
    CoreVerb::Edit,
    CoreVerb::CreateChild,
    CoreVerb::Share,
    CoreVerb::Delete,
    CoreVerb::Manage,
];

/// The fields of the test type, each with the row of `TABLE` it grants.
const FIELDS: [(&str, usize); 4] = [
    ("to", COMMENTER),
    ("members", CONTRIBUTOR),
    ("holder", MANAGER),
    ("bcc", COMMENTER),
];

fn decl() -> TypeDecl {
    Manifest::parse(
        r#"
[type."acme.item"]
version = 1

[type."acme.item".fields]
to      = { kind = "list", of = { kind = "principal" }, grants = "coldline.commenter" }
members = { kind = "list", of = { kind = "principal" }, grants = "coldline.contributor" }
holder  = { kind = "principal", grants = "coldline.manager" }
bcc     = { kind = "list", of = { kind = "principal" }, grants = "coldline.commenter", hidden = true }
subject = { kind = "text" }
"#,
    )
    .unwrap()
    .types
    .remove(0)
}

/// Who is in each field, as indices into the world's five principals.
#[derive(Debug, Clone, Default)]
struct Fields {
    to: BTreeSet<usize>,
    members: BTreeSet<usize>,
    holder: Option<usize>,
    bcc: BTreeSet<usize>,
}

impl Fields {
    fn of(&self, field: &str) -> BTreeSet<usize> {
        match field {
            "to" => self.to.clone(),
            "members" => self.members.clone(),
            "holder" => self.holder.into_iter().collect(),
            "bcc" => self.bcc.clone(),
            _ => BTreeSet::new(),
        }
    }

    fn body(&self, ids: &[PrincipalId]) -> Value {
        let list = |s: &BTreeSet<usize>| s.iter().map(|&i| ids[i].to_string()).collect::<Vec<_>>();
        let mut body = json!({
            "to": list(&self.to),
            "members": list(&self.members),
            "bcc": list(&self.bcc),
            "subject": "hello",
        });
        if let Some(h) = self.holder {
            body["holder"] = json!(ids[h].to_string());
        }
        body
    }
}

fn fields() -> impl Strategy<Value = Fields> {
    let set = || prop::collection::btree_set(0..5usize, 0..4);
    (set(), set(), prop::option::of(0..5usize), set()).prop_map(|(to, members, holder, bcc)| {
        Fields {
            to,
            members,
            holder,
            bcc,
        }
    })
}

/// A world of five principals: the subject is principal 0, and belongs to some of 1 to 4.
#[derive(Debug, Clone)]
struct Case {
    /// Explicit grants: (principal, row of `TABLE`).
    entries: Vec<(usize, usize)>,
    groups: BTreeSet<usize>,
    active: bool,
    owner: usize,
    creator: usize,
    fields: Fields,
}

fn case() -> impl Strategy<Value = Case> {
    (
        prop::collection::vec((0..5usize, 0..5usize), 0..4),
        prop::collection::btree_set(1..5usize, 0..3),
        prop::bool::weighted(0.9),
        0..5usize,
        0..5usize,
        fields(),
    )
        .prop_map(|(entries, groups, active, owner, creator, fields)| Case {
            entries,
            groups,
            active,
            owner,
            creator,
            fields,
        })
}

struct World {
    ids: Vec<PrincipalId>,
    decl: TypeDecl,
    subject: Subject,
    now: OffsetDateTime,
}

impl World {
    fn new(c: &Case) -> Self {
        let ids: Vec<PrincipalId> = (0..5).map(|_| PrincipalId::generate()).collect();
        let mut principals: BTreeSet<_> = c.groups.iter().map(|&g| ids[g]).collect();
        principals.insert(ids[0]);
        Self {
            subject: Subject {
                user: ids[0],
                active: c.active,
                principals,
                org_roles: BTreeSet::new(),
            },
            decl: decl(),
            ids,
            now: OffsetDateTime::now_utc(),
        }
    }

    fn target(&self, c: &Case) -> Target<'_> {
        Target {
            decl: &self.decl,
            is_root: false,
            owner: self.ids[c.owner],
            created_by: self.ids[c.creator],
            archived: false,
        }
    }

    fn grants(&self, f: &Fields) -> BTreeSet<FieldGrant> {
        field_grants(&self.decl, &f.body(&self.ids))
    }

    /// What the store keeps at the object's boundary: explicit grants and the fields' grants.
    fn entries(&self, c: &Case, f: &Fields) -> Vec<Entry> {
        c.entries
            .iter()
            .map(|&(p, r)| Entry {
                principal: self.ids[p],
                role: TABLE[r].0.parse().unwrap(),
                expires: None,
                capped: false,
            })
            .chain(self.grants(f).into_iter().map(|g| Entry {
                principal: g.principal,
                role: g.role,
                expires: None,
                capped: false,
            }))
            .collect()
    }

    fn access(&self, c: &Case, f: &Fields) -> Access {
        access(
            &RoleCatalog::with_builtins(),
            &self.subject,
            self.target(c),
            &self.entries(c, f),
            self.now,
        )
    }
}

fn rows(row: usize) -> impl Iterator<Item = CoreVerb> {
    TABLE[row]
        .1
        .iter()
        .enumerate()
        .filter(|(_, yes)| **yes)
        .map(|(i, _)| VERBS[i])
}

/// The reference model: what principal 0 may do, from grants, fields, owner and author.
fn reference(c: &Case, f: &Fields) -> BTreeSet<CoreVerb> {
    let mut allowed = BTreeSet::new();
    if !c.active {
        return allowed;
    }
    let mine = |p: usize| p == 0 || c.groups.contains(&p);
    for &(p, r) in &c.entries {
        if mine(p) {
            allowed.extend(rows(r));
        }
    }
    for (field, row) in FIELDS {
        if f.of(field).into_iter().any(mine) {
            allowed.extend(rows(row));
        }
    }
    if c.owner == 0 {
        allowed.extend(VERBS);
    }
    if c.creator == 0 {
        allowed.insert(CoreVerb::Edit);
        allowed.insert(CoreVerb::Delete);
    }
    allowed
}

fn core(a: &Access) -> BTreeSet<CoreVerb> {
    VERBS.into_iter().filter(|v| a.allows_core(*v)).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    /// Each person or group in a granting field holds its role, and nobody else does.
    #[test]
    fn fields_give_exactly_their_roles(c in case()) {
        let w = World::new(&c);
        let got: BTreeSet<(String, PrincipalId, String, bool)> = w
            .grants(&c.fields)
            .into_iter()
            .map(|g| (g.field.to_string(), g.principal, g.role.to_string(), g.hidden))
            .collect();
        let expected: BTreeSet<(String, PrincipalId, String, bool)> = FIELDS
            .iter()
            .flat_map(|&(field, row)| {
                c.fields.of(field).into_iter().map(move |p| (field, p, row))
            })
            .map(|(field, p, row)| {
                (field.to_owned(), w.ids[p], TABLE[row].0.to_owned(), field == "bcc")
            })
            .collect();
        prop_assert_eq!(got, expected);
    }

    /// With the fields' grants at its boundary, access agrees with the reference model.
    #[test]
    fn access_with_field_grants_agrees_with_the_reference(c in case()) {
        let w = World::new(&c);
        prop_assert_eq!(core(&w.access(&c, &c.fields)), reference(&c, &c.fields));
    }

    /// Changing who is in a granting field follows the rules of sharing (spec 4.9, 4.10):
    /// adding someone needs `share` and every verb of the field's role; removing someone
    /// needs `share`. The writer's access is what they hold before the change.
    #[test]
    fn changing_a_granting_field_is_sharing(c in case(), after in fields()) {
        let w = World::new(&c);
        let writer = w.access(&c, &c.fields);
        let got = check_field_grants(
            &RoleCatalog::with_builtins(),
            &writer,
            w.target(&c),
            &w.grants(&c.fields),
            &w.grants(&after),
        );
        let held = reference(&c, &c.fields);
        let share = held.contains(&CoreVerb::Share);
        let mut added = false;
        let mut removed = false;
        let mut escalates = false;
        for (field, row) in FIELDS {
            let (old, new) = (c.fields.of(field), after.of(field));
            if new.difference(&old).next().is_some() {
                added = true;
                escalates |= rows(row).any(|v| !held.contains(&v));
            }
            removed |= old.difference(&new).next().is_some();
        }
        let expected = !((added || removed) && !share) && !escalates;
        prop_assert_eq!(got.is_ok(), expected, "{:?}", got);
    }

    /// Whatever a writer may put in a field, nobody it adds gains a verb the writer lacks.
    #[test]
    fn granting_fields_never_escalate(c in case(), after in fields()) {
        let w = World::new(&c);
        let catalog = RoleCatalog::with_builtins();
        let writer = w.access(&c, &c.fields);
        let (before, after_grants) = (w.grants(&c.fields), w.grants(&after));
        if check_field_grants(&catalog, &writer, w.target(&c), &before, &after_grants).is_ok() {
            for g in after_grants.difference(&before) {
                let subject = Subject {
                    user: g.principal,
                    active: true,
                    principals: [g.principal].into(),
                    org_roles: BTreeSet::new(),
                };
                let target = Target {
                    owner: PrincipalId::generate(),
                    created_by: PrincipalId::generate(),
                    archived: false,
                    ..w.target(&c)
                };
                let entry = Entry { principal: g.principal, role: g.role.clone(), expires: None, capped: false };
                let got = access(&catalog, &subject, target, &[entry], w.now);
                prop_assert!(got.verbs().is_subset(writer.verbs()));
            }
        }
    }

    /// A hidden field is seen whole by the object's creator and owner; anyone else sees only
    /// the entries naming them or their groups.
    #[test]
    fn a_hidden_field_shows_each_reader_only_themselves(c in case()) {
        let w = World::new(&c);
        let bcc: Vec<PrincipalId> = c.fields.bcc.iter().map(|&i| w.ids[i]).collect();
        let whole = c.active && (c.creator == 0 || c.owner == 0);
        prop_assert_eq!(sees_hidden(&w.subject, w.target(&c)), whole);
        let expected: Vec<PrincipalId> = c
            .fields
            .bcc
            .iter()
            .filter(|&&i| whole || (c.active && (i == 0 || c.groups.contains(&i))))
            .map(|&i| w.ids[i])
            .collect();
        prop_assert_eq!(shown_hidden(&w.subject, w.target(&c), &bcc), expected);
    }
}
