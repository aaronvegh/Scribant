//! Search never shows what the store would not (Phase 1 step 9, decision 0035), checked with
//! random histories against a real PostgreSQL (CLAUDE.md, rule 4).
//!
//! The store's access is itself checked against a reference model
//! (`scribant-store/tests/access_model.rs`), so the store is the oracle here. Each history
//! creates boxes and notes with words from a small vocabulary, edits them, grants and revokes
//! roles, switches inheritance, moves, trashes and restores, attaches notes to boxes, and
//! changes a group's members. The index catches up only at random points, so it is often
//! behind. After every step, for every person and every word:
//!
//! - everything search returns is an object the store lets that person view now, live;
//! - once the index has caught up, search returns exactly the live objects the person can view
//!   whose text holds the word.
//!
//! At the end, the index built step by step must give the same answers as one built again
//! from PostgreSQL.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::{World, boxed, doc, world};
use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use scribant_model::{GrantId, LinkType, ObjectId, PrincipalId, RoleName, State};
use scribant_search::{Request, Search};
use scribant_store::PermissionContext;
use serde_json::json;

const WORDS: [&str; 4] = ["amber", "birch", "cedar", "delta"];

/// Ada (the org's Owner), Ben, Cy, Di.
const USERS: usize = 4;

/// Who a grant goes to: Ben, Cy, or the Reviewers group.
const GRANTEES: usize = 3;

#[derive(Debug, Clone, Copy)]
enum Op {
    /// A box, by Ada, in the space or in another box.
    Box {
        parent: usize,
        word: usize,
    },
    /// A note, by Ada or by whoever, in the space or a box; its title and body hold a word each.
    Note {
        actor: usize,
        parent: usize,
        title: usize,
        body: usize,
    },
    /// A note's body changed to another word.
    Edit {
        item: usize,
        word: usize,
    },
    Grant {
        item: usize,
        grantee: usize,
        editor: bool,
    },
    Revoke {
        which: usize,
    },
    Inherits {
        item: usize,
        inherits: bool,
    },
    Move {
        item: usize,
        to: usize,
    },
    Trash {
        item: usize,
    },
    Restore {
        item: usize,
    },
    Attach {
        container: usize,
        note: usize,
    },
    Detach {
        which: usize,
    },
    /// Cy or Di joins (or leaves) the Reviewers.
    Group {
        member: usize,
        join: bool,
    },
    /// The index catches up.
    CatchUp,
}

fn op() -> impl Strategy<Value = Op> {
    let i = || 0..64usize;
    let w = || 0..WORDS.len();
    prop_oneof![
        2 => (i(), w()).prop_map(|(parent, word)| Op::Box { parent, word }),
        4 => (0..USERS, i(), w(), w()).prop_map(|(actor, parent, title, body)| Op::Note {
            actor,
            parent,
            title,
            body
        }),
        2 => (i(), w()).prop_map(|(item, word)| Op::Edit { item, word }),
        3 => (i(), 0..GRANTEES, any::<bool>()).prop_map(|(item, grantee, editor)| Op::Grant {
            item,
            grantee,
            editor
        }),
        2 => i().prop_map(|which| Op::Revoke { which }),
        1 => (i(), any::<bool>()).prop_map(|(item, inherits)| Op::Inherits { item, inherits }),
        2 => (i(), i()).prop_map(|(item, to)| Op::Move { item, to }),
        1 => i().prop_map(|item| Op::Trash { item }),
        1 => i().prop_map(|item| Op::Restore { item }),
        1 => (i(), i()).prop_map(|(container, note)| Op::Attach { container, note }),
        1 => i().prop_map(|which| Op::Detach { which }),
        1 => (1..3usize, any::<bool>()).prop_map(|(member, join)| Op::Group { member, join }),
        3 => Just(Op::CatchUp),
    ]
}

#[test]
fn search_returns_only_and_all_of_what_the_store_shows() {
    let cases = std::env::var("SCRIBANT_SEARCH_CASES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(16);
    let mut runner = TestRunner::new(Config {
        cases,
        ..Config::default()
    });
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runner
        .run(&prop::collection::vec(op(), 1..40), |ops| {
            runtime.block_on(run(ops));
            Ok(())
        })
        .unwrap();
}

/// What the history has made: every box and note, with the words of its text.
struct History {
    containers: Vec<ObjectId>,
    notes: Vec<ObjectId>,
    words: BTreeMap<ObjectId, BTreeSet<usize>>,
    grants: Vec<GrantId>,
    attachments: Vec<(ObjectId, ObjectId)>,
}

fn pick<T: Copy>(choices: &[T], i: usize) -> Option<T> {
    (!choices.is_empty()).then(|| choices[i % choices.len()])
}

/// The object's version, if Ada can see it: she acts on everything, and what she cannot see
/// (a note someone else made, in a space that does not grant her) is left alone.
async fn version(w: &World, id: ObjectId) -> Option<u64> {
    w.store.get(&w.ada, id).await.ok().map(|o| o.version)
}

/// Everything `ctx` finds for `word`, across every page; pages are small so that paging is
/// exercised too.
async fn found(search: &Search, ctx: &PermissionContext, word: &str) -> BTreeSet<ObjectId> {
    let mut request = Request {
        text: word.into(),
        limit: 3,
        ..Request::default()
    };
    let mut all = BTreeSet::new();
    loop {
        let page = search.query(ctx, &request).await.unwrap();
        for hit in &page.hits {
            assert!(all.insert(hit.object.id), "a hit was returned twice");
        }
        match page.next {
            Some(next) => request.after = next,
            None => return all,
        }
    }
}

/// What the store shows `ctx`, live, holding `word`.
async fn expected(
    w: &World,
    h: &History,
    ctx: &PermissionContext,
    word: usize,
) -> BTreeSet<ObjectId> {
    let mut out = BTreeSet::new();
    for (&id, words) in &h.words {
        if words.contains(&word) && viewable_live(w, ctx, id).await {
            out.insert(id);
        }
    }
    out
}

async fn viewable_live(w: &World, ctx: &PermissionContext, id: ObjectId) -> bool {
    matches!(w.store.get(ctx, id).await, Ok(o) if o.state == State::Live)
}

async fn run(ops: Vec<Op>) {
    let w = world().await;
    let dir = tempfile::tempdir().unwrap();
    let search = Search::new(w.store.clone(), dir.path()).unwrap();
    let users = [w.ada.clone(), w.ben.clone(), w.cy.clone(), w.di.clone()];
    let grantees: [PrincipalId; GRANTEES] = [w.ben.actor(), w.cy.actor(), w.reviewers];
    let viewer: RoleName = "coldline.viewer".parse().unwrap();
    let editor: RoleName = "coldline.editor".parse().unwrap();
    let mut h = History {
        containers: vec![w.space],
        notes: Vec::new(),
        words: BTreeMap::new(),
        grants: Vec::new(),
        attachments: Vec::new(),
    };
    // Ben starts in the Reviewers; Cy and Di do not.
    let mut reviewers = [true, true, false, false];
    let mut caught_up = false;

    for op in ops {
        match op {
            Op::Box { parent, word } => {
                let parent = pick(&h.containers, parent).unwrap();
                if viewable_live(&w, &w.ada, parent).await {
                    let made = boxed(&w, &w.ada, parent, WORDS[word]).await;
                    h.containers.push(made.id);
                    h.words.insert(made.id, BTreeSet::from([word]));
                    caught_up = false;
                }
            }
            Op::Note {
                actor,
                parent,
                title,
                body,
            } => {
                let parent = pick(&h.containers, parent).unwrap();
                let made = w
                    .store
                    .create(
                        &users[actor],
                        scribant_store::NewObject::new(
                            "test.note".parse().unwrap(),
                            parent,
                            json!({ "title": WORDS[title], "body": doc(WORDS[body]) }),
                        ),
                    )
                    .await;
                if let Ok(made) = made {
                    h.notes.push(made.id);
                    h.words.insert(made.id, BTreeSet::from([title, body]));
                    caught_up = false;
                }
            }
            Op::Edit { item, word } => {
                let Some(id) = pick(&h.notes, item) else {
                    continue;
                };
                let Ok(current) = w.store.get(&w.ada, id).await else {
                    continue;
                };
                if current.state == State::Live {
                    w.store
                        .update(
                            &w.ada,
                            id,
                            current.version,
                            json!({ "body": doc(WORDS[word]) }),
                        )
                        .await
                        .unwrap();
                    let title = current.body["title"].as_str().unwrap();
                    let title = WORDS.iter().position(|x| *x == title).unwrap();
                    h.words.insert(id, BTreeSet::from([title, word]));
                    caught_up = false;
                }
            }
            Op::Grant {
                item,
                grantee,
                editor: as_editor,
            } => {
                let all: Vec<ObjectId> = h.containers.iter().chain(&h.notes).copied().collect();
                let id = pick(&all, item).unwrap();
                let role = if as_editor { &editor } else { &viewer };
                if let Ok(grant) = w
                    .store
                    .grant(&w.ada, id, grantees[grantee], role, None, None)
                    .await
                {
                    h.grants.push(grant.id);
                    caught_up = false;
                }
            }
            Op::Revoke { which } => {
                let Some(grant) = pick(&h.grants, which) else {
                    continue;
                };
                if w.store.revoke(&w.ada, grant).await.is_ok() {
                    caught_up = false;
                }
                h.grants.retain(|g| *g != grant);
            }
            Op::Inherits { item, inherits } => {
                let id = pick(&h.containers, item).unwrap();
                let Some(base) = version(&w, id).await else {
                    continue;
                };
                if w.store
                    .set_inherits(&w.ada, id, base, inherits, false)
                    .await
                    .is_ok()
                {
                    caught_up = false;
                }
            }
            Op::Move { item, to } => {
                let all: Vec<ObjectId> =
                    h.containers[1..].iter().chain(&h.notes).copied().collect();
                let Some(id) = pick(&all, item) else { continue };
                let to = pick(&h.containers, to).unwrap();
                let Some(base) = version(&w, id).await else {
                    continue;
                };
                if w.store.move_object(&w.ada, id, base, to).await.is_ok() {
                    caught_up = false;
                }
            }
            Op::Trash { item } => {
                let all: Vec<ObjectId> =
                    h.containers[1..].iter().chain(&h.notes).copied().collect();
                let Some(id) = pick(&all, item) else { continue };
                let Some(base) = version(&w, id).await else {
                    continue;
                };
                if w.store.trash(&w.ada, id, base).await.is_ok() {
                    caught_up = false;
                }
            }
            Op::Restore { item } => {
                let all: Vec<ObjectId> =
                    h.containers[1..].iter().chain(&h.notes).copied().collect();
                let Some(id) = pick(&all, item) else { continue };
                let Some(base) = version(&w, id).await else {
                    continue;
                };
                if w.store.restore(&w.ada, id, base).await.is_ok() {
                    caught_up = false;
                }
            }
            Op::Attach { container, note } => {
                let Some(target) = pick(&h.notes, note) else {
                    continue;
                };
                let source = pick(&h.containers, container).unwrap();
                if w.store
                    .link(&w.ada, source, target, LinkType::Attachment)
                    .await
                    .is_ok()
                {
                    h.attachments.push((source, target));
                    caught_up = false;
                }
            }
            Op::Detach { which } => {
                let Some((source, target)) = pick(&h.attachments, which) else {
                    continue;
                };
                if w.store
                    .unlink(&w.ada, source, target, LinkType::Attachment)
                    .await
                    .is_ok()
                {
                    caught_up = false;
                }
                h.attachments.retain(|a| *a != (source, target));
            }
            Op::Group { member, join } => {
                let who = users[member + 1].actor();
                let done = if join && !reviewers[member + 1] {
                    w.store.add_to_group(&w.ada, w.reviewers, who).await.is_ok()
                } else if !join && reviewers[member + 1] {
                    w.store
                        .remove_from_group(&w.ada, w.reviewers, who)
                        .await
                        .is_ok()
                } else {
                    false
                };
                if done {
                    reviewers[member + 1] = join;
                    caught_up = false;
                }
            }
            Op::CatchUp => {
                search.catch_up(w.ada.org()).await.unwrap();
                caught_up = true;
            }
        }

        for ctx in &users {
            for (word, text) in WORDS.iter().enumerate() {
                let got = found(&search, ctx, text).await;
                for id in &got {
                    assert!(
                        viewable_live(&w, ctx, *id).await,
                        "{op:?}: search showed {id} to {} for {text:?}, which the store does not",
                        ctx.actor()
                    );
                }
                if caught_up {
                    assert_eq!(
                        got,
                        expected(&w, &h, ctx, word).await,
                        "{op:?}: {} searching {text:?} after catching up",
                        ctx.actor()
                    );
                }
            }
        }
    }

    // Built step by step, then built again from PostgreSQL: the same answers.
    search.catch_up(w.ada.org()).await.unwrap();
    let mut before = Vec::new();
    for ctx in &users {
        for text in WORDS {
            before.push(found(&search, ctx, text).await);
        }
    }
    search.forget(w.ada.org()).await.unwrap();
    let mut after = Vec::new();
    for ctx in &users {
        for text in WORDS {
            after.push(found(&search, ctx, text).await);
        }
    }
    assert_eq!(before, after, "a rebuilt index answers differently");
}
