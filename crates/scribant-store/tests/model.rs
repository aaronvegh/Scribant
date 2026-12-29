//! Property test: random sequences of create, move, trash and restore, run against the real
//! store and against a small, obviously correct model of the tree. They must agree on which
//! operations succeed and on every object's parent, state, trash root and version.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use std::collections::BTreeMap;

use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use scribant_model::{ObjectId, State};
use serde_json::json;

#[derive(Debug, Clone, Copy)]
enum Op {
    Create { parent: usize },
    Move { item: usize, to: usize },
    Trash { item: usize },
    Restore { item: usize },
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => any::<usize>().prop_map(|parent| Op::Create { parent }),
        3 => (any::<usize>(), any::<usize>()).prop_map(|(item, to)| Op::Move { item, to }),
        2 => any::<usize>().prop_map(|item| Op::Trash { item }),
        2 => any::<usize>().prop_map(|item| Op::Restore { item }),
    ]
}

#[derive(Debug, Clone, PartialEq)]
struct Node {
    parent: ObjectId,
    state: State,
    trash_root: Option<ObjectId>,
    version: u64,
}

/// The model: the space is always live and never moves; boxes live below it.
struct Model {
    space: ObjectId,
    nodes: BTreeMap<ObjectId, Node>,
}

impl Model {
    fn live(&self, id: ObjectId) -> bool {
        id == self.space || self.nodes.get(&id).is_some_and(|n| n.state == State::Live)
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
}

fn pick(choices: &[ObjectId], i: usize) -> ObjectId {
    choices[i % choices.len()]
}

#[test]
fn store_agrees_with_the_model() {
    let mut runner = TestRunner::new(Config {
        cases: 24,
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

async fn run(ops: Vec<Op>) {
    let w = common::world().await;
    let mut model = Model {
        space: w.space,
        nodes: BTreeMap::new(),
    };
    let mut boxes: Vec<ObjectId> = Vec::new();

    for op in ops {
        let mut containers = vec![w.space];
        containers.extend(&boxes);
        match op {
            Op::Create { parent } => {
                let parent = pick(&containers, parent);
                let result = w
                    .store
                    .create(
                        &w.ctx,
                        scribant_store::NewObject::new(
                            "test.box".parse().unwrap(),
                            parent,
                            json!({ "name": "b" }),
                        ),
                    )
                    .await;
                assert_eq!(
                    result.is_ok(),
                    model.live(parent),
                    "create under {parent}: {result:?}"
                );
                if let Ok(created) = result {
                    model.nodes.insert(
                        created.id,
                        Node {
                            parent,
                            state: State::Live,
                            trash_root: None,
                            version: 1,
                        },
                    );
                    boxes.push(created.id);
                }
            }
            Op::Move { item, to } if !boxes.is_empty() => {
                let (item, to) = (pick(&boxes, item), pick(&containers, to));
                let node = model.nodes[&item].clone();
                let expected =
                    model.live(item) && model.live(to) && to != item && !model.is_below(to, item);
                let result = w.store.move_object(&w.ctx, item, node.version, to).await;
                assert_eq!(result.is_ok(), expected, "move {item} to {to}: {result:?}");
                if expected && node.parent != to {
                    let n = model.nodes.get_mut(&item).unwrap();
                    n.parent = to;
                    n.version += 1;
                }
            }
            Op::Trash { item } if !boxes.is_empty() => {
                let item = pick(&boxes, item);
                let expected = model.live(item);
                let result = w
                    .store
                    .trash(&w.ctx, item, model.nodes[&item].version)
                    .await;
                assert_eq!(result.is_ok(), expected, "trash {item}: {result:?}");
                if expected {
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
            Op::Restore { item } if !boxes.is_empty() => {
                let item = pick(&boxes, item);
                let node = model.nodes[&item].clone();
                let expected = node.trash_root == Some(item) && model.live(node.parent);
                let result = w.store.restore(&w.ctx, item, node.version).await;
                assert_eq!(result.is_ok(), expected, "restore {item}: {result:?}");
                if expected {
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
            _ => {}
        }
    }

    for (id, node) in &model.nodes {
        let stored = w.store.get(&w.ctx, *id).await.unwrap();
        let actual = Node {
            parent: stored.parent.unwrap(),
            state: stored.state,
            trash_root: stored.trash.map(|t| t.root),
            version: stored.version,
        };
        assert_eq!(&actual, node, "object {id}");
    }
    check_paths(&w).await;
}

async fn check_paths(w: &common::World) {
    let bad = w
        .count_in(
            w.ctx.org(),
            "WITH RECURSIVE chain AS (
                 SELECT id, ARRAY[]::uuid[] AS expected FROM objects WHERE parent_id IS NULL
                 UNION ALL
                 SELECT o.id, c.expected || c.id FROM objects o JOIN chain c ON o.parent_id = c.id
             )
             SELECT count(*) AS n FROM objects o LEFT JOIN chain c ON c.id = o.id WHERE c.expected IS DISTINCT FROM o.path",
        )
        .await;
    assert_eq!(bad, 0, "every path must equal the chain of parents");
}
