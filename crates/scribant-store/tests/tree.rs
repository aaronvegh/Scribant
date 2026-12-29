//! Phase 0 step 2: objects are created, moved and trashed against a real PostgreSQL (spec 4.2 to
//! 4.7, 6.3, 6.5).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;
use common::CreateTestOrg as _;

use common::{World, world};
use scribant_model::{MAX_ANCESTORS, Namespace, ObjectId, State};
use scribant_store::{NewObject, PermissionContext, Store, StoreError};
use serde_json::json;

#[tokio::test]
async fn refuses_a_role_that_bypasses_row_level_security() {
    let (_, superuser_url) = common::fresh_database().await;
    let error = Store::connect(&superuser_url).await.unwrap_err();
    assert!(
        matches!(error, StoreError::UnsafeRole(ref role) if role == "postgres"),
        "{error}"
    );
}

#[tokio::test]
async fn creates_an_org_with_its_root() {
    let (store, _) = common::store().await;
    let created = store
        .create_test_org("acme.example", "Acme", "Ada")
        .await
        .unwrap();
    let (root, owner) = (created.root, created.owner);
    assert!(root.is_root());
    assert_eq!(root.type_ref.to_string(), "coldline.org@1");
    assert_eq!(root.path, Vec::<ObjectId>::new());
    assert_eq!(
        (root.version, root.owner, root.created_by),
        (1, owner, owner)
    );
    assert_eq!(root.body, json!({ "name": "Acme" }));

    let ctx = PermissionContext::new(root.org, owner);
    assert_eq!(store.root(&ctx).await.unwrap(), root);
    assert!(matches!(
        store.create_test_org("acme.example", "Other", "Bo").await,
        Err(StoreError::HostTaken(_))
    ));
    assert!(matches!(
        store.create_test_org("b.example", "", "Bo").await,
        Err(StoreError::Body(_))
    ));
    assert!(matches!(
        store.create_test_org("c.example", "C", " ").await,
        Err(StoreError::InvalidName(_))
    ));
}

#[tokio::test]
async fn creates_objects_where_their_types_allow() {
    let w = world().await;
    let space = w.store.get(&w.ctx, w.space).await.unwrap();
    assert_eq!(space.path, vec![w.root]);
    let outer = w.new_box(w.space, "Outer").await;
    let inner = w.new_box(outer.id, "Inner").await;
    assert_eq!(inner.path, vec![w.root, w.space, outer.id]);
    let note = w.new_note(inner.id, json!({ "priority": 3 })).await;
    assert_eq!(note.lifecycle_state.as_deref(), Some("draft"));
    assert_eq!(note.owner, w.ctx.actor());

    let refused = |parent, type_name: &str, body| {
        let store = w.store.clone();
        let ctx = w.ctx.clone();
        let new = NewObject::new(type_name.parse().unwrap(), parent, body);
        async move { store.create(&ctx, new).await.unwrap_err() }
    };
    // A note cannot sit directly in a space, a space not in a box, nothing in a note.
    assert!(matches!(
        refused(w.space, "test.note", json!({})).await,
        StoreError::ParentRefused { .. }
    ));
    assert!(matches!(
        refused(outer.id, "coldline.space", json!({ "name": "x" })).await,
        StoreError::ParentRefused { .. }
    ));
    assert!(matches!(
        refused(note.id, "test.note", json!({})).await,
        StoreError::ParentRefused { .. }
    ));
    // Nobody creates org roots this way: only spaces go in the root (decision 0008).
    assert!(matches!(
        refused(w.root, "coldline.org", json!({ "name": "x" })).await,
        StoreError::Forbidden { .. }
    ));
    assert!(matches!(
        refused(w.space, "test.nothing", json!({})).await,
        StoreError::UnknownType(_)
    ));
    assert!(matches!(
        refused(ObjectId::generate(), "test.box", json!({ "name": "x" })).await,
        StoreError::NotFound(_)
    ));
    assert!(matches!(
        refused(outer.id, "test.box", json!({ "name": 7 })).await,
        StoreError::Body(_)
    ));

    let mut not_container = NewObject::new("test.note".parse().unwrap(), inner.id, json!({}));
    not_container.inherits = false;
    assert!(matches!(
        w.store.create(&w.ctx, not_container).await,
        Err(StoreError::InheritsOnNonContainer)
    ));
    let mut boundary = NewObject::new(
        "test.box".parse().unwrap(),
        inner.id,
        json!({ "name": "Private" }),
    );
    boundary.inherits = false;
    assert!(!w.store.create(&w.ctx, boundary).await.unwrap().inherits);

    let children = w.store.children(&w.ctx, inner.id, false).await.unwrap();
    assert_eq!(children.len(), 2);
}

#[tokio::test]
async fn limits_depth() {
    let w = world().await;
    // The space has one ancestor; each box adds one level.
    let mut parent = w.space;
    let mut depth = 1;
    while depth < MAX_ANCESTORS {
        parent = w.new_box(parent, "level").await.id;
        depth += 1;
    }
    let deepest = w.store.get(&w.ctx, parent).await.unwrap();
    assert_eq!(deepest.depth(), MAX_ANCESTORS);
    let error = w
        .store
        .create(
            &w.ctx,
            NewObject::new(
                "test.box".parse().unwrap(),
                parent,
                json!({ "name": "too deep" }),
            ),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(
            error,
            StoreError::TooDeep {
                depth: 33,
                limit: 32
            }
        ),
        "{error}"
    );
}

#[tokio::test]
async fn moves_subtrees() {
    let w = world().await;
    let a = w.new_box(w.space, "A").await;
    let b = w.new_box(w.space, "B").await;
    let a1 = w.new_box(a.id, "A1").await;
    let a1_note = w.new_note(a1.id, json!({})).await;

    let moved = w
        .store
        .move_object(&w.ctx, a.id, a.version, b.id)
        .await
        .unwrap();
    assert_eq!((moved.parent, moved.version), (Some(b.id), 2));
    assert_eq!(moved.path, vec![w.root, w.space, b.id]);
    let a1_now = w.store.get(&w.ctx, a1.id).await.unwrap();
    assert_eq!(a1_now.path, vec![w.root, w.space, b.id, a.id]);
    assert_eq!(a1_now.version, a1.version, "descendants keep their version");
    assert_eq!(
        w.store.get(&w.ctx, a1_note.id).await.unwrap().path,
        vec![w.root, w.space, b.id, a.id, a1.id]
    );
    // What is below each object is found by its ancestors' rows, which follow the move.
    w.check_ancestors().await;

    // A stale version, a cycle, and a parent that cannot hold the type are refused.
    assert!(matches!(
        w.store.move_object(&w.ctx, a.id, 1, w.space).await,
        Err(StoreError::Conflict { current: Some(ref current), .. }) if current.version == 2
    ));
    assert!(matches!(
        w.store.move_object(&w.ctx, b.id, b.version, b.id).await,
        Err(StoreError::Cycle(_))
    ));
    assert!(matches!(
        w.store.move_object(&w.ctx, b.id, b.version, a1.id).await,
        Err(StoreError::Cycle(_))
    ));
    assert!(matches!(
        w.store
            .move_object(&w.ctx, a1_note.id, a1_note.version, w.space)
            .await,
        Err(StoreError::ParentRefused { .. })
    ));
    // Nothing but `view` is allowed on the org root (decision 0008).
    assert!(matches!(
        w.store.move_object(&w.ctx, w.root, 1, w.space).await,
        Err(StoreError::Forbidden { .. })
    ));
    // Moving to the same parent changes nothing.
    assert_eq!(
        w.store
            .move_object(&w.ctx, a.id, 2, b.id)
            .await
            .unwrap()
            .version,
        2
    );

    let history = w.store.history(&w.ctx, a.id).await.unwrap();
    assert_eq!(
        history
            .iter()
            .map(|(v, c, _)| (*v, c.as_str()))
            .collect::<Vec<_>>(),
        [(1, "create"), (2, "move")]
    );
    assert_eq!(
        history[1].2,
        json!({ "parent": { "old": w.space, "new": b.id } })
    );
}

#[tokio::test]
async fn refuses_moves_that_would_be_too_deep() {
    let w = world().await;
    // A chain of 5 boxes below the space, and a long chain to move it under.
    let top = w.new_box(w.space, "top").await;
    let mut tail = top.id;
    for _ in 0..4 {
        tail = w.new_box(tail, "chain").await.id;
    }
    let mut deep = w.space;
    for _ in 0..(MAX_ANCESTORS - 5) {
        deep = w.new_box(deep, "deep").await.id;
    }
    // `deep` has MAX - 4 ancestors; under it `top` would have MAX - 3 and its chain reaches MAX + 1.
    let error = w
        .store
        .move_object(&w.ctx, top.id, top.version, deep)
        .await
        .unwrap_err();
    assert!(
        matches!(error, StoreError::TooDeep { depth: 33, .. }),
        "{error}"
    );
    let deep_parent = w.store.get(&w.ctx, deep).await.unwrap().parent.unwrap();
    // One level higher fits exactly.
    w.store
        .move_object(&w.ctx, top.id, top.version, deep_parent)
        .await
        .unwrap();
    assert_eq!(
        w.store.get(&w.ctx, tail).await.unwrap().depth(),
        MAX_ANCESTORS
    );
}

#[tokio::test]
async fn trashes_and_restores_subtrees_together() {
    let w = world().await;
    let a = w.new_box(w.space, "A").await;
    let a1 = w.new_box(a.id, "A1").await;
    let a2 = w.new_box(a.id, "A2").await;
    let a2_note = w.new_note(a2.id, json!({})).await;

    // A2 goes to the trash on its own first, then A with the rest.
    let a2_trashed = w.store.trash(&w.ctx, a2.id, a2.version).await.unwrap();
    assert_eq!(a2_trashed.state, State::Trashed);
    assert_eq!(a2_trashed.trash.as_ref().unwrap().root, a2.id);
    let outer_trashed = w.store.trash(&w.ctx, a.id, a.version).await.unwrap();
    assert_eq!(outer_trashed.version, 2);
    let a1_now = w.store.get(&w.ctx, a1.id).await.unwrap();
    assert_eq!(
        (a1_now.state, a1_now.trash.as_ref().unwrap().root),
        (State::Trashed, a.id)
    );
    assert_eq!(
        w.store
            .get(&w.ctx, a2_note.id)
            .await
            .unwrap()
            .trash
            .unwrap()
            .root,
        a2.id,
        "keeps its own trashing"
    );

    assert!(
        w.store
            .children(&w.ctx, w.space, false)
            .await
            .unwrap()
            .iter()
            .all(|o| o.id != a.id)
    );
    assert!(
        w.store
            .children(&w.ctx, w.space, true)
            .await
            .unwrap()
            .iter()
            .any(|o| o.id == a.id)
    );
    assert!(matches!(
        w.store
            .create(
                &w.ctx,
                NewObject::new("test.box".parse().unwrap(), a.id, json!({ "name": "x" }))
            )
            .await,
        Err(StoreError::NotLive { .. })
    ));
    assert!(matches!(
        w.store.trash(&w.ctx, a.id, 2).await,
        Err(StoreError::NotLive { .. })
    ));
    assert!(matches!(
        w.store.trash(&w.ctx, w.root, 1).await,
        Err(StoreError::Forbidden { .. })
    ));
    assert!(matches!(
        w.store
            .move_object(&w.ctx, a1.id, a1_now.version, w.space)
            .await,
        Err(StoreError::NotLive { .. })
    ));

    // Only the object that was trashed can be restored, and only into a live parent.
    assert!(matches!(
        w.store.restore(&w.ctx, a1.id, a1_now.version).await,
        Err(StoreError::NotTrashRoot { .. })
    ));
    assert!(matches!(
        w.store.restore(&w.ctx, a2.id, a2_trashed.version).await,
        Err(StoreError::NotLive { .. })
    ));
    assert!(matches!(
        w.store.restore(&w.ctx, w.space, 1).await,
        Err(StoreError::NotTrashed(_))
    ));

    let outer_back = w
        .store
        .restore(&w.ctx, a.id, outer_trashed.version)
        .await
        .unwrap();
    assert_eq!(
        (
            outer_back.state,
            outer_back.version,
            outer_back.trash.clone()
        ),
        (State::Live, 3, None)
    );
    assert_eq!(w.store.get(&w.ctx, a1.id).await.unwrap().state, State::Live);
    assert_eq!(
        w.store.get(&w.ctx, a2.id).await.unwrap().state,
        State::Trashed,
        "A2 was trashed separately and stays"
    );
    let a2_back = w
        .store
        .restore(&w.ctx, a2.id, a2_trashed.version)
        .await
        .unwrap();
    assert_eq!(a2_back.state, State::Live);
    assert_eq!(
        w.store.get(&w.ctx, a2_note.id).await.unwrap().state,
        State::Live
    );

    let history = w.store.history(&w.ctx, a1.id).await.unwrap();
    assert_eq!(
        history
            .iter()
            .map(|(_, c, _)| c.as_str())
            .collect::<Vec<_>>(),
        ["create", "trash", "restore"]
    );
}

#[tokio::test]
async fn updates_bodies_with_optimistic_versions() {
    let w = world().await;
    let b = w.new_box(w.space, "Box").await;
    let note = w
        .new_note(b.id, json!({ "priority": 2, "due": "2026-12-01" }))
        .await;
    let other = w.new_note(b.id, json!({})).await;

    let updated = w
        .store
        .update(
            &w.ctx,
            note.id,
            1,
            json!({ "priority": 4, "related": other.id, "due": null }),
        )
        .await
        .unwrap();
    assert_eq!(updated.version, 2);
    // A change from version 1 to a field that has changed since conflicts (decision 0010).
    assert!(matches!(
        w.store
            .update(&w.ctx, note.id, 1, json!({ "priority": 3 }))
            .await,
        Err(StoreError::Conflict {
            current: Some(_),
            ..
        })
    ));
    assert!(matches!(
        w.store.update(&w.ctx, note.id, 1, json!([])).await,
        Err(StoreError::BadPatch)
    ));
    assert!(matches!(
        w.store
            .update(&w.ctx, note.id, 2, json!({ "priority": 9 }))
            .await,
        Err(StoreError::Body(_))
    ));
    // References must point at something real, of an allowed type, in this org.
    let missing = w
        .store
        .update(
            &w.ctx,
            note.id,
            2,
            json!({ "related": ObjectId::generate() }),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(missing, StoreError::Reference { ref path, .. } if path == "related"),
        "{missing}"
    );
    assert!(matches!(
        w.store
            .update(&w.ctx, note.id, 2, json!({ "related": b.id }))
            .await,
        Err(StoreError::Reference { .. })
    ));
    // An unchanged body is not a new version.
    assert_eq!(
        w.store
            .update(
                &w.ctx,
                note.id,
                2,
                json!({ "priority": 4, "related": other.id })
            )
            .await
            .unwrap()
            .version,
        2
    );

    let history = w.store.history(&w.ctx, note.id).await.unwrap();
    assert_eq!(
        history[1].2,
        json!({
            "priority": { "old": 2, "new": 4 },
            "due": { "old": "2026-12-01", "new": null },
            "related": { "old": null, "new": other.id },
        })
    );
    // Indexed fields follow the body: priority now, due gone.
    let org = w.ctx.org();
    assert_eq!(
        w.count_in(
            org,
            "SELECT count(*) AS n FROM object_fields WHERE field = 'priority' AND number = 4"
        )
        .await,
        1
    );
    assert_eq!(
        w.count_in(
            org,
            "SELECT count(*) AS n FROM object_fields WHERE field = 'due'"
        )
        .await,
        0
    );
    // The box type keeps full snapshots; the org root keeps no history.
    assert_eq!(
        w.count_in(
            org,
            "SELECT count(*) AS n FROM object_versions WHERE snapshot IS NOT NULL"
        )
        .await,
        1
    );
    assert_eq!(w.store.history(&w.ctx, w.root).await.unwrap().len(), 0);
}

#[tokio::test]
async fn merges_changes_to_other_properties() {
    let w = world().await;
    let a = w.new_box(w.space, "A").await;
    let b = w.new_box(w.space, "B").await;
    let note = w.new_note(a.id, json!({ "priority": 2 })).await;

    // Each change below is based on version 1, and changes something nobody else has.
    let v2 = w
        .store
        .update(&w.ctx, note.id, 1, json!({ "priority": 3 }))
        .await
        .unwrap();
    let v3 = w
        .store
        .update(&w.ctx, note.id, 1, json!({ "due": "2026-12-01" }))
        .await
        .unwrap();
    assert_eq!((v2.version, v3.version), (2, 3));
    assert_eq!(v3.body, json!({ "priority": 3, "due": "2026-12-01" }));
    let v4 = w.store.move_object(&w.ctx, note.id, 1, b.id).await.unwrap();
    assert_eq!((v4.version, v4.parent), (4, Some(b.id)));
    let v5 = w
        .store
        .update(&w.ctx, note.id, 2, json!({ "priority": 5 }))
        .await
        .unwrap();
    assert_eq!(v5.version, 5);

    // But a change to something that has changed since its base conflicts.
    assert!(matches!(
        w.store.move_object(&w.ctx, note.id, 3, a.id).await,
        Err(StoreError::Conflict { current: Some(ref c), .. }) if c.version == 5
    ));
    assert!(matches!(
        w.store
            .update(&w.ctx, note.id, 4, json!({ "priority": 6 }))
            .await,
        Err(StoreError::Conflict { .. })
    ));
    // A base from the future, or version 0, always conflicts.
    for base in [0, 6] {
        assert!(matches!(
            w.store.trash(&w.ctx, note.id, base).await,
            Err(StoreError::Conflict { .. })
        ));
    }
    let trashed = w.store.trash(&w.ctx, note.id, 1).await.unwrap();
    assert_eq!((trashed.state, trashed.version), (State::Trashed, 6));
    assert!(matches!(
        w.store.restore(&w.ctx, note.id, 5).await,
        Err(StoreError::Conflict { .. })
    ));
}

#[tokio::test]
async fn clients_choose_object_ids_unique_in_their_org() {
    let w = world().await;
    let id = ObjectId::generate();
    let mut new = NewObject::new(
        "test.box".parse().unwrap(),
        w.space,
        json!({ "name": "Mine" }),
    );
    new.id = Some(id);
    let created = w.store.create(&w.ctx, new.clone()).await.unwrap();
    assert_eq!(created.id, id);
    // The same id again is refused.
    assert!(matches!(
        w.store.create(&w.ctx, new.clone()).await,
        Err(StoreError::BadObjectId(bad)) if bad == id
    ));
    // So is an id that is not a UUIDv7 (decision 0010).
    let mut v4 = new.clone();
    v4.id = Some(ObjectId::from_uuid(uuid::Uuid::from_u128(
        0x6f1e_2c3a_9b7d_4e21_8a5f_0c1d_2e3f_4a5b,
    )));
    assert!(matches!(
        w.store.create(&w.ctx, v4).await,
        Err(StoreError::BadObjectId(_))
    ));
    // Another org may use the same id: ids are unique within an org only.
    let other = w
        .store
        .create_test_org("other.example", "Other", "Olu")
        .await
        .unwrap();
    let other_ctx = PermissionContext::new(other.org, other.owner);
    let mut theirs = NewObject::new(
        "coldline.space".parse().unwrap(),
        other.root.id,
        json!({ "name": "Theirs" }),
    );
    theirs.id = Some(id);
    let made = w.store.create(&other_ctx, theirs).await.unwrap();
    assert_eq!(made.id, id);
    assert_eq!(w.store.get(&w.ctx, id).await.unwrap().body["name"], "Mine");
    assert_eq!(
        w.store.get(&other_ctx, id).await.unwrap().body["name"],
        "Theirs"
    );
}

#[tokio::test]
async fn follows_the_lifecycle() {
    let w = world().await;
    let b = w.new_box(w.space, "Box").await;
    let note = w.new_note(b.id, json!({})).await;
    assert!(matches!(
        w.store.transition(&w.ctx, note.id, 1, "done").await,
        Err(StoreError::Lifecycle(_))
    ));
    let review = w
        .store
        .transition(&w.ctx, note.id, 1, "review")
        .await
        .unwrap();
    assert_eq!(
        (review.lifecycle_state.as_deref(), review.version),
        (Some("review"), 2)
    );
    let done = w
        .store
        .transition(&w.ctx, note.id, 2, "done")
        .await
        .unwrap();
    assert_eq!(done.lifecycle_state.as_deref(), Some("done"));
    assert!(matches!(
        w.store.transition(&w.ctx, b.id, b.version, "done").await,
        Err(StoreError::Lifecycle(_))
    ));
}

#[tokio::test]
async fn keeps_orgs_apart() {
    let w = world().await;
    let created = w
        .store
        .create_test_org("other.example", "Other", "Olu")
        .await
        .unwrap();
    let other_root = created.root;
    let other = PermissionContext::new(created.org, created.owner);
    let secret = w.new_box(w.space, "Secret").await;

    // The other org cannot see, change, move into or reference the first org's objects.
    assert!(matches!(
        w.store.get(&other, secret.id).await,
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        w.store
            .update(&other, secret.id, 1, json!({ "name": "x" }))
            .await,
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        w.store.trash(&other, secret.id, 1).await,
        Err(StoreError::NotFound(_))
    ));
    let other_space = w
        .store
        .create(
            &other,
            NewObject::new(
                "coldline.space".parse().unwrap(),
                other_root.id,
                json!({ "name": "S" }),
            ),
        )
        .await
        .unwrap();
    assert!(matches!(
        w.store
            .move_object(&w.ctx, secret.id, 1, other_space.id)
            .await,
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        w.store
            .create(
                &other,
                NewObject::new(
                    "coldline.space".parse().unwrap(),
                    w.root,
                    json!({ "name": "S" })
                )
            )
            .await,
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        w.store.children(&other, w.space, true).await,
        Err(StoreError::NotFound(_))
    ));
    // Nor can one org's people act in the other.
    let stranger = PermissionContext::new(w.ctx.org(), created.owner);
    assert!(matches!(
        w.store.get(&stranger, w.space).await,
        Err(StoreError::UnknownActor(_))
    ));
    // Types are per org: the other org has not registered the test types.
    let test: Namespace = "test".parse().unwrap();
    assert!(matches!(
        w.store
            .create(
                &other,
                NewObject::new(
                    "test.box".parse().unwrap(),
                    other_space.id,
                    json!({ "name": "x" })
                )
            )
            .await,
        Err(StoreError::UnknownType(_))
    ));
    w.store
        .register_types(&other, &test, common::TEST_TYPES)
        .await
        .unwrap();

    // Underneath the store: with no org set, the store's role sees nothing at all.
    let pool = w.raw().await;
    let visible: i64 = sqlx::query_scalar("SELECT count(*) FROM objects")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(visible, 0);
    // Scoped to the first org, it sees only that org's rows, and cannot write rows for another.
    assert_eq!(
        w.count_in(other.org(), "SELECT count(*) AS n FROM objects")
            .await,
        2
    );
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
        .bind(w.ctx.org().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let smuggled = sqlx::query("UPDATE objects SET org_id = $1 WHERE id = $2")
        .bind(other.org().as_uuid())
        .bind(secret.id.as_uuid())
        .execute(&mut *tx)
        .await;
    assert!(
        smuggled.is_err(),
        "row-level security must refuse moving a row to another org"
    );
}

#[tokio::test]
async fn type_registration_is_all_or_nothing() {
    let w = world().await;
    let test: Namespace = "test".parse().unwrap();
    let manifest = "[type.\"test.extra\"]\nversion = 1\n[type.\"test.box\"]\nversion = 1\n";
    // test.box@1 already exists, so neither type is registered.
    assert!(matches!(
        w.store.register_types(&w.ctx, &test, manifest).await,
        Err(StoreError::Registry(_))
    ));
    assert!(
        w.store
            .registry(&w.ctx)
            .await
            .unwrap()
            .latest(&"test.extra".parse().unwrap())
            .is_none()
    );
    // Another namespace cannot register into `test`, nor anyone into `scribant`.
    let evil: Namespace = "evil".parse().unwrap();
    assert!(
        w.store
            .register_types(&w.ctx, &evil, "[type.\"test.x\"]\nversion = 1\n")
            .await
            .is_err()
    );
    assert!(
        w.store
            .register_types(
                &w.ctx,
                &"coldline".parse().unwrap(),
                "[type.\"coldline.x\"]\nversion = 1\n"
            )
            .await
            .is_err()
    );
}

/// Concurrent moves of two boxes into each other must not create a cycle: the org write lock
/// puts them in order, so the second sees the first and is refused.
#[tokio::test]
async fn concurrent_moves_cannot_make_a_cycle() {
    let w = world().await;
    for _ in 0..10 {
        let a = w.new_box(w.space, "A").await;
        let b = w.new_box(w.space, "B").await;
        let (s1, s2) = (w.store.clone(), w.store.clone());
        let (c1, c2) = (w.ctx.clone(), w.ctx.clone());
        let first = tokio::spawn(async move { s1.move_object(&c1, a.id, 1, b.id).await });
        let second = tokio::spawn(async move { s2.move_object(&c2, b.id, 1, a.id).await });
        let (first, second) = (first.await.unwrap(), second.await.unwrap());
        assert!(
            first.is_ok() != second.is_ok(),
            "exactly one move succeeds: {first:?} / {second:?}"
        );
        check_paths(&w).await;
    }
}

/// Every object's path is exactly its chain of parents.
async fn check_paths(w: &World) {
    let pool = w.raw().await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
        .bind(w.ctx.org().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let bad: i64 = sqlx::query_scalar(
        "WITH RECURSIVE chain AS (
             SELECT id, ARRAY[]::uuid[] AS expected FROM objects WHERE parent_id IS NULL
             UNION ALL
             SELECT o.id, c.expected || c.id FROM objects o JOIN chain c ON o.parent_id = c.id
         )
         SELECT count(*) FROM objects o LEFT JOIN chain c ON c.id = o.id WHERE c.expected IS DISTINCT FROM o.path",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(bad, 0, "every path must equal the chain of parents");
}

#[tokio::test]
async fn children_come_page_by_page() {
    let w = world().await;
    let b = w.new_box(w.space, "Box").await;
    let mut all = Vec::new();
    for i in 0..7 {
        all.push(w.new_box(b.id, &format!("child {i}")).await.id);
    }
    let mut seen = Vec::new();
    let mut after = None;
    loop {
        let (page, more) = w
            .store
            .children_page(&w.ctx, b.id, false, after, Some(3))
            .await
            .unwrap();
        assert!(page.len() <= 3);
        seen.extend(page.iter().map(|o| o.id));
        after = page.last().map(|o| o.id);
        if !more {
            break;
        }
    }
    assert_eq!(seen, all);
    let (exact, more) = w
        .store
        .children_page(&w.ctx, b.id, false, None, Some(7))
        .await
        .unwrap();
    assert_eq!((exact.len(), more), (7, false));
}
