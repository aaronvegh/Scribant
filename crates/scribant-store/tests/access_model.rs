//! Phase 0 step 3's test: random trees, grants, moves, inheritance switches (stopping it, or
//! capping it at Commenter as in an announcement channel, decision 0052), group changes and
//! ownership transfers, run against the real store and against a small, obviously correct
//! reference model (CLAUDE.md, rule 4). The model knows nothing of access boundaries: it walks
//! up the tree, collecting grants, exactly as spec 4.10 describes.
//!
//! Every operation is done by a randomly chosen user, and the store and the model must agree on
//! its outcome: done, refused (`Forbidden`), hidden (`NotFound`), or failed for another reason.
//! At the end they must agree on every verb, for every user, on every object, and on what each
//! user sees in every container.
//!
//! Some containers are teams, whose `members` field grants each member Contributor (spec 4.12,
//! decision 0030). The model treats a member exactly as a grant on the team, and changing the
//! field exactly as sharing.
//!
//! Notes can be attached to containers (spec 4.5, decision 0031). Attaching needs `edit` on the
//! container and `share` on the note, and gives everyone whose grants reach the container, and
//! its owner, Viewer on the note while the container is live.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::cognitive_complexity,
    reason = "integration tests"
)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use scribant_authz::{Action, CoreVerb};
use scribant_model::{ObjectId, PrincipalId, RoleName, State};
use scribant_store::{NewObject, PermissionContext, StoreError};
use serde_json::json;

/// Spec 4.9's table: view, comment, edit, `create_child`, share, delete, manage.
const ROLES: [(&str, [bool; 7]); 6] = [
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
const OWNER_ROLE: usize = 5;
const MANAGER_ROLE: usize = 4;
/// The role a team's `members` field gives.
const MEMBER_ROLE: usize = 2;
/// The role an attachment gives.
const VIEWER_ROLE: usize = 0;
/// Commenter: the most a grant can give through a capped container (decision 0052).
const COMMENTER_ROLE: usize = 1;
const VERBS: [CoreVerb; 7] = [
    CoreVerb::View,
    CoreVerb::Comment,
    CoreVerb::Edit,
    CoreVerb::CreateChild,
    CoreVerb::Share,
    CoreVerb::Delete,
    CoreVerb::Manage,
];

/// People: 0 is Ada, the org's Owner, who owns the space; 1 to 3 are members. 4 and 5 are groups.
/// 6 is All Members, which holds every user and whose members nobody changes (decision 0061).
const USERS: usize = 4;
const PRINCIPALS: usize = 7;
const ALL_MEMBERS: usize = 6;
const GROUPS: [usize; 3] = [4, 5, ALL_MEMBERS];

/// A team type, registered for this test: a container whose members are its Contributors.
const TEAM_TYPE: &str = r#"
[type."test.team"]
version = 1
parents = ["coldline.space", "test.box", "test.team"]
capabilities = { container = [] }

[type."test.team".fields]
name    = { kind = "text", required = true, max = 100 }
members = { kind = "list", of = { kind = "principal" }, grants = "coldline.contributor" }
"#;

/// The principals a bit set names, in order.
fn members_of(bits: u8) -> Vec<usize> {
    (0..PRINCIPALS).filter(|p| bits & (1 << p) != 0).collect()
}

#[derive(Debug, Clone, Copy)]
enum Op {
    Create {
        actor: usize,
        parent: usize,
        /// `Some(members)` creates a team with those members, as bits; `None` a box.
        team: Option<u8>,
    },
    SetMembers {
        actor: usize,
        item: usize,
        members: u8,
    },
    RevokeMember {
        actor: usize,
        which: usize,
    },
    CreateNote {
        actor: usize,
        parent: usize,
    },
    Attach {
        actor: usize,
        source: usize,
        note: usize,
    },
    Detach {
        actor: usize,
        which: usize,
    },
    Move {
        actor: usize,
        item: usize,
        to: usize,
    },
    Trash {
        actor: usize,
        item: usize,
    },
    Restore {
        actor: usize,
        item: usize,
    },
    Grant {
        actor: usize,
        item: usize,
        principal: usize,
        role: usize,
    },
    Revoke {
        actor: usize,
        which: usize,
    },
    Inherit {
        actor: usize,
        item: usize,
        inherits: bool,
        capped: bool,
        copy: bool,
    },
    Join {
        group: usize,
        member: usize,
    },
    Leave {
        group: usize,
        member: usize,
    },
    Transfer {
        actor: usize,
        item: usize,
        to: usize,
    },
}

/// The acting user: Ada, who owns the space, half the time, so that enough operations succeed
/// to build interesting trees; otherwise any member.
fn actor() -> impl Strategy<Value = usize> {
    prop_oneof![1 => Just(0usize), 1 => 0..USERS]
}

fn op() -> impl Strategy<Value = Op> {
    let a = actor;
    let i = any::<usize>;
    prop_oneof![
        4 => (a(), i(), prop::option::of(0..64u8))
            .prop_map(|(actor, parent, team)| Op::Create { actor, parent, team }),
        3 => (a(), i(), 0..128u8).prop_map(|(actor, item, members)| Op::SetMembers { actor, item, members }),
        1 => (a(), i()).prop_map(|(actor, which)| Op::RevokeMember { actor, which }),
        2 => (a(), i()).prop_map(|(actor, parent)| Op::CreateNote { actor, parent }),
        3 => (a(), i(), i()).prop_map(|(actor, source, note)| Op::Attach { actor, source, note }),
        1 => (a(), i()).prop_map(|(actor, which)| Op::Detach { actor, which }),
        2 => (a(), i(), i()).prop_map(|(actor, item, to)| Op::Move { actor, item, to }),
        1 => (a(), i()).prop_map(|(actor, item)| Op::Trash { actor, item }),
        1 => (a(), i()).prop_map(|(actor, item)| Op::Restore { actor, item }),
        5 => (a(), i(), 0..PRINCIPALS, 0..ROLES.len())
            .prop_map(|(actor, item, principal, role)| Op::Grant { actor, item, principal, role }),
        2 => (a(), i()).prop_map(|(actor, which)| Op::Revoke { actor, which }),
        3 => (a(), i(), any::<bool>(), any::<bool>(), any::<bool>())
            .prop_map(|(actor, item, inherits, capped, copy)| Op::Inherit { actor, item, inherits, capped, copy }),
        3 => (0..GROUPS.len(), 0..PRINCIPALS).prop_map(|(g, member)| Op::Join { group: GROUPS[g], member }),
        2 => (0..GROUPS.len(), 0..PRINCIPALS).prop_map(|(g, member)| Op::Leave { group: GROUPS[g], member }),
        1 => (a(), i(), 0..USERS).prop_map(|(actor, item, to)| Op::Transfer { actor, item, to }),
    ]
}

/// How an operation ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Done,
    Refused,
    Hidden,
    Failed,
}

fn outcome<T>(result: &Result<T, StoreError>) -> Outcome {
    match result {
        Ok(_) => Outcome::Done,
        Err(StoreError::Forbidden { .. } | StoreError::Grant(_)) => Outcome::Refused,
        Err(StoreError::NotFound(_) | StoreError::NoSuchGrant(_)) => Outcome::Hidden,
        Err(_) => Outcome::Failed,
    }
}

#[derive(Debug, Clone)]
struct Node {
    parent: ObjectId,
    inherits: bool,
    /// What it inherits is capped at Commenter.
    capped: bool,
    owner: usize,
    creator: usize,
    state: State,
    trash_root: Option<ObjectId>,
    version: u64,
    grants: BTreeSet<(usize, usize)>,
    /// For a team, its members, in order; `None` for a box.
    members: Option<Vec<usize>>,
}

/// The reference model.
struct Model {
    root: ObjectId,
    /// The one space, which the others are in.
    space: ObjectId,
    nodes: BTreeMap<ObjectId, Node>,
    /// (group, member) pairs, direct only.
    members: BTreeSet<(usize, usize)>,
    /// Attachments: (source, note).
    attached: BTreeSet<(ObjectId, ObjectId)>,
}

impl Model {
    /// The user and every group they are in, following nested groups.
    fn principals(&self, user: usize) -> BTreeSet<usize> {
        let mut found = BTreeSet::from([user]);
        loop {
            let more: Vec<usize> = self
                .members
                .iter()
                .filter(|(g, m)| found.contains(m) && !found.contains(g))
                .map(|(g, _)| *g)
                .collect();
            if more.is_empty() {
                return found;
            }
            found.extend(more);
        }
    }

    /// Whether `user`, as one who runs the org, gives or takes away the Manager role on a
    /// space whatever they hold on it (spec 4.11, 10.1). The first user is the org's Owner,
    /// and nobody else has an org role.
    fn appoints(&self, user: usize, id: ObjectId, role: usize) -> bool {
        user == 0 && id == self.space && role == MANAGER_ROLE
    }

    /// The roles that reach `id` by grants: its own, then each ancestor's, up to and including
    /// the first that does not inherit (spec 4.10). Each is capped if it comes from above a
    /// container that caps what it inherits (decision 0052).
    fn granted(&self, id: ObjectId) -> BTreeSet<(usize, usize, bool)> {
        let mut grants = BTreeSet::new();
        let mut current = id;
        let mut capped = false;
        while let Some(node) = self.nodes.get(&current) {
            grants.extend(node.grants.iter().map(|&(p, r)| (p, r, capped)));
            for &member in node.members.iter().flatten() {
                grants.insert((member, MEMBER_ROLE, capped));
            }
            // Whoever can view a live source through its grants, or owns it, views what is
            // attached to it. Sources are containers, never attached themselves.
            for (source, _) in self.attached.iter().filter(|(_, n)| *n == current) {
                if self.nodes[source].state == State::Live {
                    grants.extend(
                        self.granted(*source)
                            .into_iter()
                            .map(|(p, _, _)| (p, VIEWER_ROLE, capped)),
                    );
                    grants.insert((self.nodes[source].owner, VIEWER_ROLE, capped));
                }
            }
            if !node.inherits {
                break;
            }
            capped |= node.capped;
            current = node.parent;
        }
        grants
    }

    /// The roles `user` holds on `id`: an uncapped grant, or ownership.
    fn roles(&self, user: usize, id: ObjectId) -> BTreeSet<usize> {
        let mine = self.principals(user);
        let mut roles: BTreeSet<usize> = self
            .granted(id)
            .into_iter()
            .filter(|&(p, _, capped)| mine.contains(&p) && !capped)
            .map(|(_, r, _)| r)
            .collect();
        if self.nodes[&id].owner == user {
            roles.insert(OWNER_ROLE);
        }
        roles
    }

    fn verbs(&self, user: usize, id: ObjectId) -> BTreeSet<CoreVerb> {
        if id == self.root {
            return [CoreVerb::View].into();
        }
        let mut verbs = BTreeSet::new();
        for role in self.roles(user, id) {
            for (i, yes) in ROLES[role].1.iter().enumerate() {
                if *yes {
                    verbs.insert(VERBS[i]);
                }
            }
        }
        // A capped grant gives only what its role shares with Commenter.
        let mine = self.principals(user);
        for (_, role, _) in self
            .granted(id)
            .into_iter()
            .filter(|&(p, _, c)| c && mine.contains(&p))
        {
            for (i, yes) in ROLES[role].1.iter().enumerate() {
                if *yes && ROLES[COMMENTER_ROLE].1[i] {
                    verbs.insert(VERBS[i]);
                }
            }
        }
        if self.nodes[&id].creator == user {
            verbs.insert(CoreVerb::Edit);
            verbs.insert(CoreVerb::Delete);
        }
        verbs
    }

    fn can(&self, user: usize, verb: CoreVerb, id: ObjectId) -> bool {
        self.verbs(user, id).contains(&verb)
    }

    fn holds_owner(&self, user: usize, id: ObjectId) -> bool {
        self.roles(user, id).contains(&OWNER_ROLE)
    }

    /// The outcome of something not allowed: hidden from those who cannot see.
    fn denied(&self, user: usize, id: ObjectId) -> Outcome {
        if self.can(user, CoreVerb::View, id) {
            Outcome::Refused
        } else {
            Outcome::Hidden
        }
    }

    fn live(&self, id: ObjectId) -> bool {
        id == self.root || self.nodes[&id].state == State::Live
    }

    fn is_below(&self, id: ObjectId, ancestor: ObjectId) -> bool {
        let mut current = id;
        while let Some(node) = self.nodes.get(&current) {
            if node.parent == ancestor {
                return true;
            }
            current = node.parent;
        }
        false
    }

    /// The number of ancestors, the root included.
    fn depth(&self, id: ObjectId) -> usize {
        let mut depth = 0;
        let mut current = id;
        while let Some(node) = self.nodes.get(&current) {
            depth += 1;
            current = node.parent;
        }
        depth
    }

    /// How far the deepest object below `id` is below it.
    fn height(&self, id: ObjectId) -> usize {
        self.nodes
            .iter()
            .filter(|(child, n)| n.parent == id && **child != id)
            .map(|(child, _)| 1 + self.height(*child))
            .max()
            .unwrap_or(0)
    }
}

fn pick(choices: &[ObjectId], i: usize) -> ObjectId {
    choices[i % choices.len()]
}

#[test]
fn store_agrees_with_the_reference_model() {
    let cases = std::env::var("SCRIBANT_ACCESS_CASES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(32);
    let mut runner = TestRunner::new(Config {
        cases,
        ..Config::default()
    });
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runner
        .run(&prop::collection::vec(op(), 1..60), |ops| {
            runtime.block_on(run(ops));
            Ok(())
        })
        .unwrap();
}

async fn run(ops: Vec<Op>) {
    let w = common::world().await;
    let ada = w.ctx.actor();
    let mut ids: Vec<PrincipalId> = vec![ada];
    for name in ["Ben", "Cy", "Di"] {
        ids.push(w.store.create_user(&w.ctx, name).await.unwrap());
    }
    for name in ["Planning", "HR"] {
        ids.push(w.store.create_group(&w.ctx, name).await.unwrap());
    }
    let directory = w.store.directory(&w.ctx).await.unwrap();
    ids.push(
        directory
            .groups
            .iter()
            .find(|g| g.everyone)
            .expect("All Members")
            .id,
    );
    let ctx = |user: usize| PermissionContext::new(w.ctx.org(), ids[user]);
    w.store
        .register_types(&w.ctx, &"test".parse().unwrap(), TEAM_TYPE)
        .await
        .unwrap();
    let body_of = |members: &[usize], name: &str| {
        let members: Vec<String> = members.iter().map(|&m| ids[m].to_string()).collect();
        json!({ "name": name, "members": members })
    };
    let roles: Vec<RoleName> = ROLES.iter().map(|(r, _)| r.parse().unwrap()).collect();

    let mut model = Model {
        root: w.root,
        space: w.space,
        nodes: BTreeMap::new(),
        members: (0..USERS).map(|u| (ALL_MEMBERS, u)).collect(),
        attached: BTreeSet::new(),
    };
    model.nodes.insert(
        w.space,
        Node {
            parent: w.root,
            // The test world's space is restricted (decision 0061).
            inherits: false,
            capped: false,
            owner: 0,
            creator: 0,
            state: State::Live,
            trash_root: None,
            version: 1,
            grants: BTreeSet::new(),
            members: None,
        },
    );
    // Every object created, boxes and teams; and the teams among them.
    let mut boxes: Vec<ObjectId> = Vec::new();
    let mut teams: Vec<ObjectId> = Vec::new();
    let mut notes: Vec<ObjectId> = Vec::new();

    for op in ops {
        let mut containers = vec![w.space];
        containers.extend(&boxes);
        // A box holds anything; a team holds only teams.
        let box_parents: Vec<ObjectId> = containers
            .iter()
            .copied()
            .filter(|c| !teams.contains(c))
            .collect();
        match op {
            Op::Create {
                actor,
                parent,
                team,
            } => {
                let parent = if team.is_some() {
                    pick(&containers, parent)
                } else {
                    pick(&box_parents, parent)
                };
                let expected = if !model.can(actor, CoreVerb::CreateChild, parent) {
                    model.denied(actor, parent)
                } else if !model.live(parent) || model.depth(parent) + 1 > 32 {
                    Outcome::Failed
                } else {
                    Outcome::Done
                };
                // A creator owns what they create, so they may always name its members.
                let members = team.map(members_of);
                let new = match &members {
                    Some(m) => {
                        NewObject::new("test.team".parse().unwrap(), parent, body_of(m, "t"))
                    }
                    None => {
                        NewObject::new("test.box".parse().unwrap(), parent, json!({ "name": "b" }))
                    }
                };
                let result = w.store.create(&ctx(actor), new).await;
                assert_eq!(outcome(&result), expected, "{op:?}: {result:?}");
                if let Ok(created) = result {
                    model.nodes.insert(
                        created.id,
                        Node {
                            parent,
                            inherits: true,
                            capped: false,
                            owner: actor,
                            creator: actor,
                            state: State::Live,
                            trash_root: None,
                            version: 1,
                            grants: BTreeSet::new(),
                            members: members.clone(),
                        },
                    );
                    boxes.push(created.id);
                    if members.is_some() {
                        teams.push(created.id);
                    }
                }
            }
            Op::Move { actor, item, to } if !boxes.is_empty() => {
                let item = pick(&boxes, item);
                let to = if teams.contains(&item) {
                    pick(&containers, to)
                } else {
                    pick(&box_parents, to)
                };
                let node = model.nodes[&item].clone();
                let expected = if !model.can(actor, CoreVerb::Delete, item) {
                    model.denied(actor, item)
                } else if !model.live(item) {
                    Outcome::Failed
                } else if node.parent == to {
                    Outcome::Done
                } else if !model.can(actor, CoreVerb::CreateChild, to) {
                    model.denied(actor, to)
                } else if to == item
                    || model.is_below(to, item)
                    || !model.live(to)
                    || model.depth(to) + 1 + model.height(item) > 32
                {
                    Outcome::Failed
                } else {
                    Outcome::Done
                };
                let result = w
                    .store
                    .move_object(&ctx(actor), item, node.version, to)
                    .await;
                assert_eq!(outcome(&result), expected, "{op:?}: {result:?}");
                if expected == Outcome::Done && node.parent != to {
                    let n = model.nodes.get_mut(&item).unwrap();
                    n.parent = to;
                    n.version += 1;
                }
            }
            Op::Trash { actor, item } if !boxes.is_empty() => {
                let item = pick(&boxes, item);
                let expected = if !model.can(actor, CoreVerb::Delete, item) {
                    model.denied(actor, item)
                } else if !model.live(item) {
                    Outcome::Failed
                } else {
                    Outcome::Done
                };
                let result = w
                    .store
                    .trash(&ctx(actor), item, model.nodes[&item].version)
                    .await;
                assert_eq!(outcome(&result), expected, "{op:?}: {result:?}");
                if expected == Outcome::Done {
                    let affected: Vec<ObjectId> = model
                        .nodes
                        .keys()
                        .copied()
                        .filter(|&id| (id == item || model.is_below(id, item)) && model.live(id))
                        .collect();
                    for id in affected {
                        let n = model.nodes.get_mut(&id).unwrap();
                        n.state = State::Trashed;
                        n.trash_root = Some(item);
                        n.version += 1;
                    }
                }
            }
            Op::Restore { actor, item } if !boxes.is_empty() => {
                let item = pick(&boxes, item);
                let node = model.nodes[&item].clone();
                let expected = if !model.can(actor, CoreVerb::Delete, item) {
                    model.denied(actor, item)
                } else if node.trash_root != Some(item) || !model.live(node.parent) {
                    Outcome::Failed
                } else {
                    Outcome::Done
                };
                let result = w.store.restore(&ctx(actor), item, node.version).await;
                assert_eq!(outcome(&result), expected, "{op:?}: {result:?}");
                if expected == Outcome::Done {
                    for n in model
                        .nodes
                        .values_mut()
                        .filter(|n| n.trash_root == Some(item))
                    {
                        n.state = State::Live;
                        n.trash_root = None;
                        n.version += 1;
                    }
                }
            }
            Op::Grant {
                actor,
                item,
                principal,
                role,
            } => {
                let item = pick(&containers, item);
                let verbs = model.verbs(actor, item);
                let escalates = ROLES[role]
                    .1
                    .iter()
                    .enumerate()
                    .any(|(i, yes)| *yes && !verbs.contains(&VERBS[i]));
                let may_share = verbs.contains(&CoreVerb::Share)
                    && !escalates
                    && (role != OWNER_ROLE || model.holds_owner(actor, item));
                // Who runs the org appoints a space's Manager without sharing it, and never
                // themselves or a group they are in.
                let appoints = !may_share && model.appoints(actor, item, role);
                let expected = if appoints && model.principals(actor).contains(&principal) {
                    Outcome::Refused
                } else if !may_share && !appoints {
                    model.denied(actor, item)
                } else if !model.live(item)
                    || model.nodes[&item].grants.contains(&(principal, role))
                {
                    Outcome::Failed
                } else {
                    Outcome::Done
                };
                let result = w
                    .store
                    .grant(&ctx(actor), item, ids[principal], &roles[role], None, None)
                    .await;
                assert_eq!(outcome(&result), expected, "{op:?}: {result:?}");
                if expected == Outcome::Done {
                    model
                        .nodes
                        .get_mut(&item)
                        .unwrap()
                        .grants
                        .insert((principal, role));
                }
            }
            Op::Revoke { actor, which } => {
                let all: Vec<(ObjectId, usize, usize)> = model
                    .nodes
                    .iter()
                    .flat_map(|(id, n)| n.grants.iter().map(move |(p, r)| (*id, *p, *r)))
                    .collect();
                if all.is_empty() {
                    continue;
                }
                let (item, principal, role) = all[which % all.len()];
                let verbs = model.verbs(actor, item);
                // Anyone who views it may give up their own grant, but not an Owner's
                // (decision 0062).
                let own =
                    principal == actor && role != OWNER_ROLE && verbs.contains(&CoreVerb::View);
                let expected = if !own
                    && (!verbs.contains(&CoreVerb::Share)
                        || (role == OWNER_ROLE && !model.holds_owner(actor, item)))
                    && !model.appoints(actor, item, role)
                {
                    model.denied(actor, item)
                } else {
                    Outcome::Done
                };
                let grant = w.grant_id(item, ids[principal], &roles[role]).await;
                let result = w.store.revoke(&ctx(actor), grant).await;
                assert_eq!(outcome(&result), expected, "{op:?} on {item}: {result:?}");
                if expected == Outcome::Done {
                    model
                        .nodes
                        .get_mut(&item)
                        .unwrap()
                        .grants
                        .remove(&(principal, role));
                }
            }
            Op::Inherit {
                actor,
                item,
                inherits,
                capped,
                copy,
            } => {
                let item = pick(&containers, item);
                let node = model.nodes[&item].clone();
                let expected = if !model.can(actor, CoreVerb::Manage, item) {
                    model.denied(actor, item)
                } else if !model.live(item) || (capped && !inherits) {
                    Outcome::Failed
                } else {
                    Outcome::Done
                };
                let result = w
                    .store
                    .set_inheritance(&ctx(actor), item, node.version, inherits, capped, copy)
                    .await;
                assert_eq!(outcome(&result), expected, "{op:?}: {result:?}");
                if expected == Outcome::Done && (node.inherits, node.capped) != (inherits, capped) {
                    // What it inherited becomes its own; a capped grant as Commenter, or as
                    // Viewer for a role without `comment`, never more (decision 0052).
                    let copied: BTreeSet<(usize, usize)> = if node.inherits && !inherits && copy {
                        model
                            .granted(node.parent)
                            .into_iter()
                            .map(|(p, r, c)| {
                                // Capped above, or by this container itself.
                                if !c && !node.capped {
                                    (p, r)
                                } else if ROLES[r].1[1] {
                                    (p, COMMENTER_ROLE)
                                } else {
                                    (p, VIEWER_ROLE)
                                }
                            })
                            .collect()
                    } else {
                        BTreeSet::new()
                    };
                    let n = model.nodes.get_mut(&item).unwrap();
                    n.grants.extend(copied);
                    n.inherits = inherits;
                    n.capped = capped;
                    n.version += 1;
                }
            }
            Op::SetMembers {
                actor,
                item,
                members,
            } if !teams.is_empty() => {
                let item = pick(&teams, item);
                let node = model.nodes[&item].clone();
                let (old, new) = (node.members.clone().unwrap(), members_of(members));
                let verbs = model.verbs(actor, item);
                // Changing who is in the field is granting and revoking its role (spec 4.9).
                let escalates = ROLES[MEMBER_ROLE]
                    .1
                    .iter()
                    .enumerate()
                    .any(|(i, yes)| *yes && !verbs.contains(&VERBS[i]));
                let adds = new.iter().any(|m| !old.contains(m));
                let expected = if !verbs.contains(&CoreVerb::Edit) {
                    model.denied(actor, item)
                } else if !model.live(item) {
                    Outcome::Failed
                } else if old != new && (!verbs.contains(&CoreVerb::Share) || (adds && escalates)) {
                    Outcome::Refused
                } else {
                    Outcome::Done
                };
                let result = w
                    .store
                    .update(&ctx(actor), item, node.version, body_of(&new, "t"))
                    .await;
                assert_eq!(outcome(&result), expected, "{op:?}: {result:?}");
                if expected == Outcome::Done && old != new {
                    let n = model.nodes.get_mut(&item).unwrap();
                    n.members = Some(new);
                    n.version += 1;
                }
            }
            Op::RevokeMember { actor, which } => {
                let all: Vec<(ObjectId, usize)> = model
                    .nodes
                    .iter()
                    .flat_map(|(id, n)| n.members.iter().flatten().map(move |m| (*id, *m)))
                    .collect();
                if all.is_empty() {
                    continue;
                }
                let (item, member) = all[which % all.len()];
                // A field's grant is never revoked by itself; those who cannot see it are told
                // there is no such grant.
                let expected = if model.can(actor, CoreVerb::View, item) {
                    Outcome::Failed
                } else {
                    Outcome::Hidden
                };
                let grant = w.field_grant_id(item, "members", ids[member]).await;
                let result = w.store.revoke(&ctx(actor), grant).await;
                assert_eq!(outcome(&result), expected, "{op:?} on {item}: {result:?}");
                if expected == Outcome::Failed {
                    assert!(
                        matches!(result, Err(StoreError::FieldGrant(_))),
                        "{result:?}"
                    );
                }
            }
            Op::CreateNote { actor, parent } => {
                // Notes live in boxes.
                let in_boxes: Vec<ObjectId> = boxes
                    .iter()
                    .copied()
                    .filter(|b| !teams.contains(b))
                    .collect();
                if in_boxes.is_empty() {
                    continue;
                }
                let parent = pick(&in_boxes, parent);
                let expected = if !model.can(actor, CoreVerb::CreateChild, parent) {
                    model.denied(actor, parent)
                } else if !model.live(parent) || model.depth(parent) + 1 > 32 {
                    Outcome::Failed
                } else {
                    Outcome::Done
                };
                let result = w
                    .store
                    .create(
                        &ctx(actor),
                        NewObject::new("test.note".parse().unwrap(), parent, json!({})),
                    )
                    .await;
                assert_eq!(outcome(&result), expected, "{op:?}: {result:?}");
                if let Ok(created) = result {
                    model.nodes.insert(
                        created.id,
                        Node {
                            parent,
                            inherits: true,
                            capped: false,
                            owner: actor,
                            creator: actor,
                            state: State::Live,
                            trash_root: None,
                            version: 1,
                            grants: BTreeSet::new(),
                            members: None,
                        },
                    );
                    notes.push(created.id);
                }
            }
            Op::Attach {
                actor,
                source,
                note,
            } if !notes.is_empty() => {
                let (source, note) = (pick(&containers, source), pick(&notes, note));
                let on_note = model.verbs(actor, note);
                let expected = if !model.can(actor, CoreVerb::Edit, source) {
                    model.denied(actor, source)
                } else if !model.live(source) {
                    Outcome::Failed
                } else if !on_note.contains(&CoreVerb::View) {
                    Outcome::Hidden
                } else if !on_note.contains(&CoreVerb::Share) {
                    Outcome::Refused
                } else {
                    Outcome::Done
                };
                let result = w
                    .store
                    .link(
                        &ctx(actor),
                        source,
                        note,
                        scribant_model::LinkType::Attachment,
                    )
                    .await;
                assert_eq!(outcome(&result), expected, "{op:?}: {result:?}");
                if expected == Outcome::Done {
                    model.attached.insert((source, note));
                }
            }
            Op::Detach { actor, which } => {
                let all: Vec<(ObjectId, ObjectId)> = model.attached.iter().copied().collect();
                if all.is_empty() {
                    continue;
                }
                let (source, note) = all[which % all.len()];
                let expected = if !model.can(actor, CoreVerb::Edit, source) {
                    model.denied(actor, source)
                } else if !model.live(source) {
                    Outcome::Failed
                } else if !model.can(actor, CoreVerb::View, note) {
                    Outcome::Hidden
                } else {
                    Outcome::Done
                };
                let result = w
                    .store
                    .unlink(
                        &ctx(actor),
                        source,
                        note,
                        scribant_model::LinkType::Attachment,
                    )
                    .await;
                assert_eq!(outcome(&result), expected, "{op:?}: {result:?}");
                if expected == Outcome::Done {
                    model.attached.remove(&(source, note));
                }
            }
            Op::Join { group, member } => {
                // A loop, or a membership that already exists, is refused.
                let circular = GROUPS.contains(&member)
                    && (member == group || model.principals(group).contains(&member));
                let expected =
                    if group == ALL_MEMBERS || circular || model.members.contains(&(group, member))
                    {
                        Outcome::Failed
                    } else {
                        Outcome::Done
                    };
                let result = w.store.add_to_group(&w.ctx, ids[group], ids[member]).await;
                assert_eq!(outcome(&result), expected, "{op:?}: {result:?}");
                if expected == Outcome::Done {
                    model.members.insert((group, member));
                }
            }
            Op::Leave { group, member } => {
                let expected = if group != ALL_MEMBERS && model.members.contains(&(group, member)) {
                    Outcome::Done
                } else {
                    Outcome::Failed
                };
                let result = w
                    .store
                    .remove_from_group(&w.ctx, ids[group], ids[member])
                    .await;
                assert_eq!(outcome(&result), expected, "{op:?}: {result:?}");
                if expected == Outcome::Done {
                    model.members.remove(&(group, member));
                }
            }
            Op::Transfer { actor, item, to } => {
                let item = pick(&containers, item);
                let node = model.nodes[&item].clone();
                let expected = if model.holds_owner(actor, item) {
                    Outcome::Done
                } else {
                    model.denied(actor, item)
                };
                let result = w
                    .store
                    .transfer_owner(&ctx(actor), item, node.version, ids[to])
                    .await;
                assert_eq!(outcome(&result), expected, "{op:?}: {result:?}");
                if expected == Outcome::Done && node.owner != to {
                    let n = model.nodes.get_mut(&item).unwrap();
                    n.owner = to;
                    n.version += 1;
                }
            }
            _ => {}
        }
    }

    // Every verb, for every user, on every object, including the root.
    let mut objects: Vec<ObjectId> = model.nodes.keys().copied().collect();
    objects.push(w.root);
    for user in 0..USERS {
        for &id in &objects {
            for verb in VERBS {
                let allowed = if id == w.root {
                    verb == CoreVerb::View
                } else {
                    model.can(user, verb, id)
                };
                let sees = id == w.root || model.can(user, CoreVerb::View, id);
                let expected = match (allowed, sees) {
                    (true, _) => Ok(true),
                    (false, true) => Ok(false),
                    (false, false) => Err(()),
                };
                let got = w.store.can(&ctx(user), id, &Action::Core(verb)).await;
                let got = match got {
                    Ok(b) => Ok(b),
                    Err(StoreError::NotFound(_)) => Err(()),
                    Err(e) => panic!("can({user}, {verb:?}, {id}): {e}"),
                };
                assert_eq!(got, expected, "can({user}, {verb:?}, {id})");
            }
        }
        // What each user sees in each container.
        for &id in &objects {
            let got = w.store.children(&ctx(user), id, true).await;
            let can_view = id == w.root || model.can(user, CoreVerb::View, id);
            if !can_view {
                assert!(
                    matches!(got, Err(StoreError::NotFound(_))),
                    "children({user}, {id})"
                );
                continue;
            }
            let got: BTreeSet<ObjectId> = got.unwrap().into_iter().map(|o| o.id).collect();
            let expected: BTreeSet<ObjectId> = model
                .nodes
                .iter()
                .filter(|(c, n)| n.parent == id && model.can(user, CoreVerb::View, **c))
                .map(|(c, _)| *c)
                .collect();
            assert_eq!(got, expected, "children({user}, {id})");
        }
    }
    // And the envelope fields the model tracks.
    for (id, node) in &model.nodes {
        let stored = w.store.get(&w.ctx_as(ids[node.owner]), *id).await.unwrap();
        assert_eq!(
            (
                stored.parent,
                stored.inherits,
                stored.inherits_capped,
                stored.owner,
                stored.state,
                stored.version
            ),
            (
                Some(node.parent),
                node.inherits,
                node.capped,
                ids[node.owner],
                node.state,
                node.version
            ),
            "object {id}"
        );
        if let Some(members) = &node.members {
            assert_eq!(stored.body, body_of(members, "t"), "team {id}");
        }
    }
    w.check_boundaries().await;
}
