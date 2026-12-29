//! Phase 0 step 4's test: a subscriber never receives an event for an object it cannot see,
//! including across grant changes (plan, step 4).
//!
//! Random histories of creates, edits, moves, trash and restore, grants and revocations,
//! inheritance switches, group changes, disabled users, ownership transfers, reconnections and
//! scope changes run against the real store, with four users subscribed. A client may go away
//! and miss what happens until it reconnects from its cursor, saying what it holds where access
//! changed meanwhile or, as a client from before decision 0183, not. After every operation each
//! connected client syncs to the head of the log, and then:
//!
//! 1. every object delivered in an event is one its user can view now;
//! 2. every object the client was told it gained can be fetched;
//! 3. what the client holds is exactly the objects in its scopes that its user can view, at
//!    their current place and version, worked out object by object with `can()`, which the
//!    step 3 property test checks against its reference model. So nothing it cannot see stays
//!    behind, and no event on anything it can see was missed.
//!
//! Phase 4 adds a note's `to` field, which grants each principal it names (decision 0168):
//! notes are created naming some, and addressed again later, so that access changes that
//! reach only some principals are among the histories too.
//!
//! Phase 1 step 3 adds annotations (decision 0028): users react to objects and save them, and
//! moderators clear others' reactions. Then also:
//!
//! 4. no client was ever sent another user's private annotation;
//! 5. what the client holds of annotations is exactly those on the objects it holds that its
//!    user may see (every shared one, and their own private ones), at their current version.
//!    So shared annotations follow access changes, and none is missed or left behind.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::cognitive_complexity,
    reason = "integration tests"
)]

mod common;

use std::collections::BTreeMap;

use common::{Client, World};
use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use scribant_events::{EventsError, Scope};
use scribant_model::{AnnotationId, ObjectId, PrincipalId, RoleName, TypeName};
use scribant_store::{NewObject, PermissionContext, StoreError};
use serde_json::json;
use sqlx::Row;

const ROLES: [&str; 6] = [
    "coldline.viewer",
    "coldline.commenter",
    "coldline.contributor",
    "coldline.editor",
    "coldline.manager",
    "coldline.owner",
];

/// People: 0 is Ada, the org's Owner, who owns the space; 1 to 3 are members; 4 is a group.
const USERS: usize = 4;
const PRINCIPALS: usize = 5;

#[derive(Debug, Clone, Copy)]
enum Op {
    Create {
        actor: usize,
        parent: usize,
        note: bool,
        /// Which principals a note's `to` names, one bit each.
        to: u8,
    },
    Address {
        actor: usize,
        item: usize,
        to: u8,
    },
    Update {
        actor: usize,
        item: usize,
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
        copy: bool,
    },
    Join {
        member: usize,
    },
    Leave {
        member: usize,
    },
    Active {
        user: usize,
        active: bool,
    },
    Transfer {
        actor: usize,
        item: usize,
        to: usize,
    },
    /// The client goes offline until it reconnects, and misses what happens meanwhile.
    Away {
        client: usize,
    },
    /// The client reconnects from its cursor; `answers` is whether it can say what it holds
    /// where access changed while it was away, which a client from before decision 0183 cannot.
    Reconnect {
        client: usize,
        answers: bool,
    },
    AddScope {
        client: usize,
        item: usize,
        container: bool,
    },
    RemoveScope {
        client: usize,
        which: usize,
    },
    Annotate {
        actor: usize,
        item: usize,
        shared: bool,
        key: usize,
    },
    Clear {
        actor: usize,
        item: usize,
        shared: bool,
        key: usize,
        /// Someone else's, to moderate.
        holder: Option<usize>,
    },
}

/// Ada half the time, so that enough operations succeed to make interesting trees.
fn actor() -> impl Strategy<Value = usize> {
    prop_oneof![1 => Just(0usize), 1 => 0..USERS]
}

fn op() -> impl Strategy<Value = Op> {
    let a = actor;
    let i = any::<usize>;
    let b = any::<bool>;
    prop_oneof![
        5 => (a(), i(), b(), any::<u8>())
            .prop_map(|(actor, parent, note, to)| Op::Create { actor, parent, note, to }),
        3 => (a(), i(), any::<u8>()).prop_map(|(actor, item, to)| Op::Address { actor, item, to }),
        3 => (a(), i()).prop_map(|(actor, item)| Op::Update { actor, item }),
        2 => (a(), i(), i()).prop_map(|(actor, item, to)| Op::Move { actor, item, to }),
        1 => (a(), i()).prop_map(|(actor, item)| Op::Trash { actor, item }),
        1 => (a(), i()).prop_map(|(actor, item)| Op::Restore { actor, item }),
        5 => (a(), i(), 0..PRINCIPALS, 0..ROLES.len())
            .prop_map(|(actor, item, principal, role)| Op::Grant { actor, item, principal, role }),
        2 => (a(), i()).prop_map(|(actor, which)| Op::Revoke { actor, which }),
        2 => (a(), i(), b(), b())
            .prop_map(|(actor, item, inherits, copy)| Op::Inherit { actor, item, inherits, copy }),
        2 => (0..USERS).prop_map(|member| Op::Join { member }),
        2 => (0..USERS).prop_map(|member| Op::Leave { member }),
        1 => (1..USERS, b()).prop_map(|(user, active)| Op::Active { user, active }),
        1 => (a(), i(), 0..USERS).prop_map(|(actor, item, to)| Op::Transfer { actor, item, to }),
        2 => (0..USERS).prop_map(|client| Op::Away { client }),
        3 => (0..USERS, prop::bool::weighted(0.75))
            .prop_map(|(client, answers)| Op::Reconnect { client, answers }),
        2 => (0..USERS, i(), b())
            .prop_map(|(client, item, container)| Op::AddScope { client, item, container }),
        1 => (0..USERS, i()).prop_map(|(client, which)| Op::RemoveScope { client, which }),
        5 => (0..USERS, i(), b(), 0..2usize)
            .prop_map(|(actor, item, shared, key)| Op::Annotate { actor, item, shared, key }),
        2 => (0..USERS, i(), b(), 0..2usize, prop::option::of(0..USERS))
            .prop_map(|(actor, item, shared, key, holder)| Op::Clear { actor, item, shared, key, holder }),
    ]
}

/// Away and back, with changes of access while away that reach only some objects, never the
/// whole org, which would send a snapshot: catching up asks the client what it holds there
/// (decision 0183).
fn op_while_away() -> impl Strategy<Value = Op> {
    let a = actor;
    let i = any::<usize>;
    let b = any::<bool>;
    prop_oneof![
        5 => (a(), i(), b(), any::<u8>())
            .prop_map(|(actor, parent, note, to)| Op::Create { actor, parent, note, to }),
        4 => (a(), i(), any::<u8>()).prop_map(|(actor, item, to)| Op::Address { actor, item, to }),
        2 => (a(), i()).prop_map(|(actor, item)| Op::Update { actor, item }),
        3 => (a(), i(), i()).prop_map(|(actor, item, to)| Op::Move { actor, item, to }),
        1 => (a(), i()).prop_map(|(actor, item)| Op::Trash { actor, item }),
        1 => (a(), i()).prop_map(|(actor, item)| Op::Restore { actor, item }),
        5 => (a(), i(), 0..PRINCIPALS, 0..ROLES.len())
            .prop_map(|(actor, item, principal, role)| Op::Grant { actor, item, principal, role }),
        4 => (a(), i()).prop_map(|(actor, which)| Op::Revoke { actor, which }),
        3 => (a(), i(), b(), b())
            .prop_map(|(actor, item, inherits, copy)| Op::Inherit { actor, item, inherits, copy }),
        1 => (a(), i(), 0..USERS).prop_map(|(actor, item, to)| Op::Transfer { actor, item, to }),
        4 => (0..USERS).prop_map(|client| Op::Away { client }),
        4 => (0..USERS, prop::bool::weighted(0.9))
            .prop_map(|(client, answers)| Op::Reconnect { client, answers }),
        2 => (0..USERS, i(), b(), 0..2usize)
            .prop_map(|(actor, item, shared, key)| Op::Annotate { actor, item, shared, key }),
    ]
}

/// What happens while a client is away: mostly access taken away, by revoking, by an item no
/// longer inheriting and by moving, with some given and some content.
fn op_taking_away() -> impl Strategy<Value = Op> {
    let a = actor;
    let i = any::<usize>;
    let b = any::<bool>;
    prop_oneof![
        2 => (a(), i(), b(), any::<u8>())
            .prop_map(|(actor, parent, note, to)| Op::Create { actor, parent, note, to }),
        3 => (a(), i(), any::<u8>()).prop_map(|(actor, item, to)| Op::Address { actor, item, to }),
        1 => (a(), i()).prop_map(|(actor, item)| Op::Update { actor, item }),
        3 => (a(), i(), i()).prop_map(|(actor, item, to)| Op::Move { actor, item, to }),
        1 => (a(), i()).prop_map(|(actor, item)| Op::Trash { actor, item }),
        2 => (a(), i(), 0..PRINCIPALS, 0..ROLES.len())
            .prop_map(|(actor, item, principal, role)| Op::Grant { actor, item, principal, role }),
        6 => (a(), i()).prop_map(|(actor, which)| Op::Revoke { actor, which }),
        5 => (a(), i(), Just(false), b())
            .prop_map(|(actor, item, inherits, copy)| Op::Inherit { actor, item, inherits, copy }),
        1 => (a(), i(), 0..USERS).prop_map(|(actor, item, to)| Op::Transfer { actor, item, to }),
    ]
}

fn cases() -> u32 {
    std::env::var("SCRIBANT_EVENTS_CASES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(12)
}

fn check_histories(histories: impl Strategy<Value = Vec<Op>>, at_least: u32) {
    let mut runner = TestRunner::new(Config {
        cases: cases().max(at_least),
        ..Config::default()
    });
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runner
        .run(&histories, |ops| {
            runtime.block_on(run(ops));
            Ok(())
        })
        .unwrap();
}

#[test]
fn subscribers_see_exactly_what_they_may() {
    check_histories(prop::collection::vec(op(), 1..40), 0);
}

/// One client takes part in the history, goes away for the rest of it, and catches up at its
/// end: Ben's or Cy's, who can lose what they hold, where Ada sees everything and Di holds
/// nothing.
#[test]
fn clients_away_catch_up_where_access_changed() {
    let histories = (
        1..3usize,
        prop::collection::vec(op_while_away(), 0..25),
        prop::collection::vec(op_taking_away(), 1..15),
        prop::bool::weighted(0.9),
    )
        .prop_map(|(client, mut ops, away, answers)| {
            ops.push(Op::Away { client });
            ops.extend(away);
            ops.push(Op::Reconnect { client, answers });
            ops
        });
    // A loss while away comes up in about one history in twenty.
    check_histories(histories, 60);
}

/// The principals whose bits are set in `bits`.
fn named(principals: &[PrincipalId], bits: u8) -> Vec<PrincipalId> {
    principals
        .iter()
        .enumerate()
        .filter(|(i, _)| bits & (1 << i) != 0)
        .map(|(_, p)| *p)
        .collect()
}

fn pick<T: Copy>(choices: &[T], i: usize) -> T {
    choices[i % choices.len()]
}

/// The ids of every grant, oldest first.
async fn grants(w: &World) -> Vec<scribant_model::GrantId> {
    let pool = w.raw();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
        .bind(w.ada.org().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let rows = sqlx::query("SELECT id FROM grants ORDER BY granted_at, id")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    rows.iter()
        .map(|r| scribant_model::GrantId::from_uuid(r.get("id")))
        .collect()
}

async fn run(ops: Vec<Op>) {
    let w = common::world().await;
    let users: [PermissionContext; USERS] =
        [w.ada.clone(), w.ben.clone(), w.cy.clone(), w.di.clone()];
    let group = w.store.create_group(&w.ada, "Team").await.unwrap();
    let principals: Vec<PrincipalId> = users
        .iter()
        .map(PermissionContext::actor)
        .chain([group])
        .collect();
    let viewer: RoleName = ROLES[0].parse().unwrap();
    w.store
        .grant(&w.ada, w.space, w.ben.actor(), &viewer, None, None)
        .await
        .unwrap();

    // Objects other than the root, and whether each is a note.
    let mut items: Vec<ObjectId> = vec![w.space];
    let mut notes: BTreeMap<ObjectId, bool> = BTreeMap::from([(w.space, false)]);
    let mut clients = vec![
        Client::new(w.ada.clone(), vec![Scope::Container(w.root)]),
        // Ben and Di also keep what they hold an annotation on, wherever it is (decision 0184).
        Client::new(w.ben.clone(), vec![Scope::Container(w.space), Scope::Own]),
        Client::new(w.cy.clone(), vec![Scope::Container(w.root)]),
        Client::new(w.di.clone(), vec![Scope::Own]),
    ];
    for client in &mut clients {
        client.connect(&w.hub).await.unwrap();
    }
    check(&w, &mut clients, "start").await;

    for (step, op) in ops.into_iter().enumerate() {
        let objects = w.all_objects().await;
        let version = |id: ObjectId| objects[&id].1;
        match op {
            Op::Create {
                actor,
                parent,
                note,
                to,
            } => {
                let parent = pick(&items, parent);
                let (type_name, body) = if note {
                    (
                        "test.note",
                        json!({ "text": format!("note {step}"), "to": named(&principals, to) }),
                    )
                } else {
                    ("test.box", json!({ "name": format!("box {step}") }))
                };
                if let Ok(o) = w
                    .store
                    .create(
                        &users[actor],
                        NewObject::new(type_name.parse().unwrap(), parent, body),
                    )
                    .await
                {
                    items.push(o.id);
                    notes.insert(o.id, note);
                }
            }
            Op::Update { actor, item } => {
                let id = pick(&items, item);
                let body = if notes[&id] {
                    json!({ "text": format!("edit {step}") })
                } else {
                    json!({ "name": format!("renamed {step}") })
                };
                let _ = w.store.update(&users[actor], id, version(id), body).await;
            }
            Op::Address { actor, item, to } => {
                let id = pick(&items, item);
                if notes[&id] {
                    let body = json!({ "to": named(&principals, to) });
                    let _ = w.store.update(&users[actor], id, version(id), body).await;
                }
            }
            Op::Move { actor, item, to } => {
                let id = pick(&items, item);
                let to = pick(&items, to);
                let _ = w
                    .store
                    .move_object(&users[actor], id, version(id), to)
                    .await;
            }
            Op::Trash { actor, item } => {
                let id = pick(&items, item);
                let _ = w.store.trash(&users[actor], id, version(id)).await;
            }
            Op::Restore { actor, item } => {
                let id = pick(&items, item);
                let _ = w.store.restore(&users[actor], id, version(id)).await;
            }
            Op::Grant {
                actor,
                item,
                principal,
                role,
            } => {
                let _ = w
                    .store
                    .grant(
                        &users[actor],
                        pick(&items, item),
                        principals[principal],
                        &ROLES[role].parse().unwrap(),
                        None,
                        None,
                    )
                    .await;
            }
            Op::Revoke { actor, which } => {
                let all = grants(&w).await;
                if !all.is_empty() {
                    let _ = w.store.revoke(&users[actor], pick(&all, which)).await;
                }
            }
            Op::Inherit {
                actor,
                item,
                inherits,
                copy,
            } => {
                let id = pick(&items, item);
                let _ = w
                    .store
                    .set_inherits(&users[actor], id, version(id), inherits, copy)
                    .await;
            }
            Op::Join { member } => {
                let _ = w
                    .store
                    .add_to_group(&w.ada, group, principals[member])
                    .await;
            }
            Op::Leave { member } => {
                let _ = w
                    .store
                    .remove_from_group(&w.ada, group, principals[member])
                    .await;
            }
            Op::Active { user, active } => {
                let _ = w
                    .store
                    .set_user_active(&w.ada, principals[user], active)
                    .await;
            }
            Op::Transfer { actor, item, to } => {
                let id = pick(&items, item);
                let _ = w
                    .store
                    .transfer_owner(&users[actor], id, version(id), principals[to])
                    .await;
            }
            Op::Away { client } => clients[client].disconnect(),
            Op::Reconnect { client, answers } => {
                let c = &mut clients[client];
                c.disconnect();
                c.answers_held = answers;
                match c.connect(&w.hub).await {
                    // Disabled: the client stays away until the user is enabled again.
                    Ok(()) | Err(EventsError::NotMember) => {}
                    // A scope's object is out of sight now: the client drops that scope.
                    Err(EventsError::Store(StoreError::NotFound(_))) => {
                        let mut keep = Vec::new();
                        for scope in &c.scopes {
                            let viewable = match scope.root() {
                                Some(root) => w.can_view(&c.ctx, root).await,
                                None => true,
                            };
                            if viewable {
                                keep.push(*scope);
                            }
                        }
                        c.scopes = keep;
                        c.forget_outside_scopes();
                        c.connect(&w.hub).await.unwrap();
                    }
                    Err(e) => panic!("reconnecting: {e}"),
                }
            }
            Op::AddScope {
                client,
                item,
                container,
            } => {
                let id = pick(&items, item);
                let scope = if container {
                    Scope::Container(id)
                } else {
                    Scope::Object(id)
                };
                let c = &mut clients[client];
                if c.subscription.is_some() && !c.scopes.contains(&scope) {
                    match c.add_scope(scope).await {
                        Ok(()) => {}
                        Err(EventsError::Store(StoreError::NotFound(_))) => {
                            assert!(!w.can_view(&c.ctx, id).await);
                        }
                        Err(e) => panic!("adding a scope: {e}"),
                    }
                }
            }
            Op::RemoveScope { client, which } => {
                let c = &mut clients[client];
                if let Some(subscription) = &c.subscription
                    && !c.scopes.is_empty()
                {
                    let scope = pick(&c.scopes, which);
                    subscription.remove_scope(scope).await.unwrap();
                    c.scopes.retain(|s| *s != scope);
                    c.forget_outside_scopes();
                }
            }
            Op::Annotate {
                actor,
                item,
                shared,
                key,
            } => {
                let (kind, key) = annotation_kind(shared, key);
                let value = json!({ "note": format!("step {step}") });
                let _ = w
                    .store
                    .annotate(&users[actor], pick(&items, item), &kind, key, &value)
                    .await;
            }
            Op::Clear {
                actor,
                item,
                shared,
                key,
                holder,
            } => {
                let (kind, key) = annotation_kind(shared, key);
                let _ = w
                    .store
                    .clear_annotation(
                        &users[actor],
                        pick(&items, item),
                        &kind,
                        key,
                        holder.map(|h| principals[h]),
                    )
                    .await;
            }
        }
        check(&w, &mut clients, &format!("step {step}: {op:?}")).await;
    }
}

/// A shared reaction, keyed, or a private saved item, which has no key.
fn annotation_kind(shared: bool, key: usize) -> (TypeName, &'static str) {
    if shared {
        ("test.reaction".parse().unwrap(), ["👍", "🎉"][key])
    } else {
        ("test.saved".parse().unwrap(), "")
    }
}

/// Every annotation in the org, read past the store, by id: its object, whether it is shared,
/// its holder and version.
async fn all_annotations(
    w: &World,
) -> Vec<(AnnotationId, ObjectId, bool, Option<PrincipalId>, u64)> {
    let pool = w.raw();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
        .bind(w.ada.org().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let rows = sqlx::query("SELECT id, object_id, shared, holder, version FROM annotations")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    rows.iter()
        .map(|r| {
            (
                AnnotationId::from_uuid(r.get("id")),
                ObjectId::from_uuid(r.get("object_id")),
                r.get("shared"),
                r.get::<Option<uuid::Uuid>, _>("holder")
                    .map(PrincipalId::from_uuid),
                u64::try_from(r.get::<i64, _>("version")).unwrap(),
            )
        })
        .collect()
}

async fn check(w: &World, clients: &mut [Client], when: &str) {
    let head = w.head().await;
    let annotations = all_annotations(w).await;
    for c in clients.iter_mut() {
        if c.subscription.is_none() {
            continue;
        }
        c.sync_to(w, head).await;
        for id in c.delivered() {
            assert!(
                w.can_view(&c.ctx, id).await,
                "{when}: {} was sent an event on {id}, which they cannot view",
                c.user()
            );
        }
        assert!(
            c.unfetchable.is_empty(),
            "{when}: {} gained {:?} but cannot fetch them",
            c.user(),
            c.unfetchable
        );
        let expected = w.expected(&c.ctx, &c.scopes).await;
        assert_eq!(
            c.held,
            expected,
            "{when}: {} with scopes {:?} holds the wrong objects; log {:#?}",
            c.user(),
            c.scopes,
            c.log
        );
        for a in &c.seen {
            assert!(
                a.shared || a.holder == Some(c.user()),
                "{when}: {} was sent {:?}'s private annotation {}",
                c.user(),
                a.holder,
                a.id
            );
        }
        let expected: BTreeMap<AnnotationId, u64> = annotations
            .iter()
            .filter(|(_, object, shared, holder, _)| {
                c.held.contains_key(object) && (*shared || *holder == Some(c.user()))
            })
            .map(|(id, _, _, _, version)| (*id, *version))
            .collect();
        let holding: BTreeMap<AnnotationId, u64> = c
            .annotations
            .iter()
            .map(|(id, a)| (*id, a.version))
            .collect();
        assert_eq!(
            holding,
            expected,
            "{when}: {} holds the wrong annotations; log {:#?}",
            c.user(),
            c.log
        );
        assert_eq!(
            c.directory.as_ref(),
            Some(&w.store.directory(&c.ctx).await.unwrap()),
            "{when}: {} has a stale directory",
            c.user()
        );
        c.take();
    }
}
