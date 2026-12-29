//! Phase 0 step 5: batches of mutations apply all or nothing, and each result is kept so that a
//! resend applies nothing twice (spec 5.7, decision 0010).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::{World, world};
use scribant_model::{MutationId, ObjectId};
use scribant_store::{MAX_BATCH, Mutation, MutationResult, NewObject, Operation, StoreError};
use serde_json::{Map, Value, json};

fn patch(value: &Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

fn create_box(w: &World, id: ObjectId, name: &str) -> Operation {
    let mut new = NewObject::new(
        "test.box".parse().unwrap(),
        w.space,
        json!({ "name": name }),
    );
    new.id = Some(id);
    Operation::Create(new)
}

fn mutation(op: Operation) -> Mutation {
    Mutation {
        id: MutationId::generate(),
        op,
    }
}

async fn events(w: &World) -> i64 {
    w.count_in(w.ctx.org(), "SELECT count(*) AS n FROM events")
        .await
}

#[tokio::test]
async fn a_batch_commits_together_and_a_resend_applies_nothing_twice() {
    let w = world().await;
    let a = ObjectId::generate();
    let batch = vec![
        mutation(create_box(&w, a, "A")),
        mutation(Operation::Update {
            object: a,
            base: 1,
            patch: patch(&json!({ "name": "A, renamed" })),
        }),
    ];
    let before = events(&w).await;
    let results = w.store.mutate(&w.ctx, batch.clone()).await.unwrap();
    assert!(matches!(
        results[0],
        MutationResult::Committed { object, version: 1, seq: Some(_), grant: None, annotation: None } if object == a
    ));
    assert!(matches!(
        results[1],
        MutationResult::Committed {
            version: 2,
            seq: Some(_),
            ..
        }
    ));
    assert_eq!(events(&w).await, before + 2);
    assert_eq!(
        w.store.get(&w.ctx, a).await.unwrap().body["name"],
        "A, renamed"
    );

    // The reply was lost; the client sends the batch again.
    let again = w.store.mutate(&w.ctx, batch).await.unwrap();
    assert_eq!(again, results);
    assert_eq!(events(&w).await, before + 2, "nothing applied twice");
}

#[tokio::test]
async fn one_refusal_applies_nothing() {
    let w = world().await;
    let a = ObjectId::generate();
    let b = ObjectId::generate();
    let bad = mutation(Operation::Update {
        object: b,
        base: 1,
        patch: patch(&json!({ "name": "x".repeat(101) })),
    });
    let first = mutation(create_box(&w, a, "A"));
    let second = mutation(create_box(&w, b, "B"));
    let last = mutation(Operation::Trash { object: a, base: 1 });
    let batch = vec![first.clone(), second.clone(), bad.clone(), last.clone()];
    let before = events(&w).await;
    let results = w.store.mutate(&w.ctx, batch.clone()).await.unwrap();
    assert!(
        matches!(&results[2], MutationResult::Invalid { errors } if !errors.is_empty()),
        "{results:?}"
    );
    for i in [0, 1, 3] {
        assert_eq!(
            results[i],
            MutationResult::NotApplied { blocked_by: bad.id }
        );
    }
    assert_eq!(events(&w).await, before);
    assert!(matches!(
        w.store.get(&w.ctx, a).await,
        Err(StoreError::NotFound(_))
    ));

    // Sending the same batch again gives the same answer: the refusal is kept.
    assert_eq!(w.store.mutate(&w.ctx, batch).await.unwrap(), results);

    // The client drops the refused mutation and sends the others again, under their own ids.
    let fixed = w
        .store
        .mutate(&w.ctx, vec![first, second, last])
        .await
        .unwrap();
    assert!(fixed.iter().all(MutationResult::is_committed), "{fixed:?}");
    assert_eq!(events(&w).await, before + 3);
}

#[tokio::test]
async fn a_conflict_shows_the_object_as_it_is_without_the_batch() {
    let w = world().await;
    let note_box = w.new_box(w.space, "Box").await;
    // Someone else renames the box first.
    w.store
        .update(&w.ctx, note_box.id, 1, json!({ "name": "Theirs" }))
        .await
        .unwrap();
    // The batch's first change is undone, and the conflict shows the box as stored.
    let other = w.new_box(w.space, "Other").await;
    let results = w
        .store
        .mutate(
            &w.ctx,
            vec![
                mutation(Operation::Update {
                    object: other.id,
                    base: 1,
                    patch: patch(&json!({ "name": "Batch" })),
                }),
                mutation(Operation::Update {
                    object: note_box.id,
                    base: 1,
                    patch: patch(&json!({ "name": "Mine" })),
                }),
            ],
        )
        .await
        .unwrap();
    let MutationResult::Conflict {
        object,
        current: Some(current),
    } = &results[1]
    else {
        panic!("{results:?}");
    };
    assert_eq!(*object, note_box.id);
    assert_eq!(
        (current.version, &current.body["name"]),
        (2, &json!("Theirs"))
    );
    assert_eq!(
        w.store.get(&w.ctx, other.id).await.unwrap().body["name"],
        "Other"
    );
}

#[tokio::test]
async fn refusals_say_no_more_than_the_actor_may_know() {
    let w = world().await;
    let secret = w.new_box(w.space, "Secret").await;
    let shared = w.new_box(w.space, "Shared").await;
    let ben = w.store.create_user(&w.ctx, "Ben").await.unwrap();
    w.store
        .grant(
            &w.ctx,
            shared.id,
            ben,
            &"coldline.viewer".parse().unwrap(),
            None,
            None,
        )
        .await
        .unwrap();
    let as_ben = w.ctx_as(ben);
    let rename = |object| {
        vec![mutation(Operation::Update {
            object,
            base: 1,
            patch: patch(&json!({ "name": "Ben's" })),
        })]
    };
    assert_eq!(
        w.store.mutate(&as_ben, rename(secret.id)).await.unwrap(),
        [MutationResult::NotFound]
    );
    assert!(matches!(
        &w.store.mutate(&as_ben, rename(shared.id)).await.unwrap()[..],
        [MutationResult::Denied { verb }] if verb == "edit"
    ));

    // A mutation id is the actor's own: Ben cannot read Ada's result by reusing its id.
    let adas = mutation(Operation::Update {
        object: secret.id,
        base: 1,
        patch: patch(&json!({ "name": "Still secret" })),
    });
    assert!(w.store.mutate(&w.ctx, vec![adas.clone()]).await.unwrap()[0].is_committed());
    let reused = Mutation {
        id: adas.id,
        op: Operation::Trash {
            object: shared.id,
            base: 1,
        },
    };
    assert!(matches!(
        &w.store.mutate(&as_ben, vec![reused]).await.unwrap()[..],
        [MutationResult::Invalid { .. }]
    ));
}

#[tokio::test]
async fn batches_have_limits() {
    let w = world().await;
    let too_many: Vec<Mutation> = (0..=MAX_BATCH)
        .map(|_| mutation(create_box(&w, ObjectId::generate(), "x")))
        .collect();
    assert!(matches!(
        w.store.mutate(&w.ctx, too_many).await,
        Err(StoreError::BadBatch(_))
    ));
    let twice = mutation(create_box(&w, ObjectId::generate(), "x"));
    assert!(matches!(
        w.store.mutate(&w.ctx, vec![twice.clone(), twice]).await,
        Err(StoreError::BadBatch(_))
    ));
    assert!(w.store.mutate(&w.ctx, Vec::new()).await.unwrap().is_empty());
    // A create must carry the client's id.
    let no_id = Operation::Create(NewObject::new(
        "test.box".parse().unwrap(),
        w.space,
        json!({ "name": "x" }),
    ));
    assert!(matches!(
        &w.store.mutate(&w.ctx, vec![mutation(no_id)]).await.unwrap()[..],
        [MutationResult::Invalid { .. }]
    ));
    // A full batch is fine.
    let full: Vec<Mutation> = (0..MAX_BATCH)
        .map(|i| mutation(create_box(&w, ObjectId::generate(), &format!("box {i}"))))
        .collect();
    let results = w.store.mutate(&w.ctx, full).await.unwrap();
    assert!(results.iter().all(MutationResult::is_committed));
}

#[tokio::test]
async fn grants_and_ownership_go_through_mutations_too() {
    let w = world().await;
    let b = w.new_box(w.space, "Box").await;
    let ben = w.store.create_user(&w.ctx, "Ben").await.unwrap();
    let results = w
        .store
        .mutate(
            &w.ctx,
            vec![
                mutation(Operation::Grant {
                    object: b.id,
                    principal: ben,
                    role: "coldline.editor".parse().unwrap(),
                    expires_at: None,
                    reason: None,
                }),
                mutation(Operation::SetInherits {
                    object: b.id,
                    base: 1,
                    inherits: false,
                    capped: false,
                    copy_inherited: true,
                }),
                mutation(Operation::TransferOwner {
                    object: b.id,
                    base: 1,
                    owner: ben,
                }),
            ],
        )
        .await
        .unwrap();
    let MutationResult::Committed {
        grant: Some(grant),
        version: 1,
        ..
    } = results[0]
    else {
        panic!("{results:?}");
    };
    assert!(matches!(
        results[1],
        MutationResult::Committed { version: 2, .. }
    ));
    assert!(matches!(
        results[2],
        MutationResult::Committed { version: 3, .. }
    ));
    // Ada kept no grant of her own on the box, and no longer owns it, so it is gone from her
    // view; Ben, its owner now, removes the grant.
    let revoke = || vec![mutation(Operation::Revoke { grant })];
    assert_eq!(
        w.store.mutate(&w.ctx, revoke()).await.unwrap(),
        [MutationResult::NotFound]
    );
    let revoked = w.store.mutate(&w.ctx_as(ben), revoke()).await.unwrap();
    assert!(revoked[0].is_committed(), "{revoked:?}");
}
