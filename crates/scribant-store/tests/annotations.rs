//! Annotations in the store (spec 8.1, decision 0028): setting, replacing and clearing them,
//! who may, who sees them, and how they are recorded. The property test in `scribant-events`
//! covers their delivery across access changes.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use common::{World, world};
use scribant_model::{MutationId, ObjectId, RoleName, TypeName};
use scribant_store::{
    Mutation, MutationResult, NewObject, Operation, PermissionContext, StoreError,
};
use serde_json::{Value, json};

fn kind(name: &str) -> TypeName {
    name.parse().unwrap()
}

fn role(name: &str) -> RoleName {
    name.parse().unwrap()
}

/// Ada's world, a box with a note in it, and Bob, holding `bob_role` on the box if any.
async fn setup(bob_role: Option<&str>) -> (World, ObjectId, ObjectId, PermissionContext) {
    let w = world().await;
    let open = w
        .store
        .create(
            &w.ctx,
            NewObject::new(
                "test.box".parse().unwrap(),
                w.space,
                json!({ "name": "Open" }),
            ),
        )
        .await
        .unwrap()
        .id;
    let note = w
        .store
        .create(
            &w.ctx,
            NewObject::new("test.note".parse().unwrap(), open, json!({})),
        )
        .await
        .unwrap()
        .id;
    let bob = w.store.create_user(&w.ctx, "Bob").await.unwrap();
    if let Some(r) = bob_role {
        w.store
            .grant(&w.ctx, open, bob, &role(r), None, None)
            .await
            .unwrap();
    }
    let bob = w.ctx_as(bob);
    (w, open, note, bob)
}

#[tokio::test]
async fn set_replace_and_clear() {
    let (w, _, note, _) = setup(None).await;
    let saved = kind("test.saved");
    let first = w
        .store
        .annotate(&w.ctx, note, &saved, "", &json!({ "note": "read later" }))
        .await
        .unwrap();
    assert_eq!(first.version, 1);
    assert_eq!(first.holder, Some(w.ctx.actor()));
    assert!(!first.shared);
    // Setting it again replaces the value and keeps the id.
    let second = w
        .store
        .annotate(&w.ctx, note, &saved, "", &json!({ "note": "today" }))
        .await
        .unwrap();
    assert_eq!((second.id, second.version), (first.id, 2));
    assert_eq!(second.value, json!({ "note": "today" }));
    // The same value again changes nothing.
    let same = w
        .store
        .annotate(&w.ctx, note, &saved, "", &json!({ "note": "today" }))
        .await
        .unwrap();
    assert_eq!(same.version, 2);
    assert_eq!(
        w.store.annotations(&w.ctx, note).await.unwrap(),
        vec![second.clone()]
    );
    // Cleared, and clearing again changes nothing.
    let cleared = w
        .store
        .clear_annotation(&w.ctx, note, &saved, "", None)
        .await
        .unwrap();
    assert_eq!(cleared, Some(first.id));
    let again = w
        .store
        .clear_annotation(&w.ctx, note, &saved, "", None)
        .await
        .unwrap();
    assert_eq!(again, None);
    assert!(w.store.annotations(&w.ctx, note).await.unwrap().is_empty());
    // A new one has a new id.
    let third = w
        .store
        .annotate(&w.ctx, note, &saved, "", &json!({}))
        .await
        .unwrap();
    assert_ne!(third.id, first.id);
    assert_eq!(third.version, 1);
    // Recorded as events and audited, with ids only: never the key or value.
    let actions = w.audit_actions(w.ctx.org()).await;
    assert_eq!(
        actions
            .iter()
            .filter(|a| a.starts_with("annotation_"))
            .collect::<Vec<_>>(),
        [
            "annotation_set",
            "annotation_set",
            "annotation_cleared",
            "annotation_set"
        ]
    );
}

#[tokio::test]
async fn keys_holders_and_one_per_object() {
    let (w, _, note, bob) = setup(Some("coldline.editor")).await;
    let reaction = kind("test.reaction");
    let ada_up = w
        .store
        .annotate(&w.ctx, note, &reaction, "👍", &json!({}))
        .await
        .unwrap();
    let ada_party = w
        .store
        .annotate(&w.ctx, note, &reaction, "🎉", &json!({}))
        .await
        .unwrap();
    let bob_up = w
        .store
        .annotate(&bob, note, &reaction, "👍", &json!({}))
        .await
        .unwrap();
    assert_eq!(bob_up.holder, Some(bob.actor()));
    assert_eq!(w.store.annotations(&bob, note).await.unwrap().len(), 3);
    assert_ne!(ada_up.id, ada_party.id);
    // A keyed kind needs a key; one without keys takes none.
    for (k, key) in [("test.reaction", ""), ("test.saved", "x")] {
        let refused = w
            .store
            .annotate(&w.ctx, note, &kind(k), key, &json!({}))
            .await;
        assert!(
            matches!(refused, Err(StoreError::AnnotationRefused(_))),
            "{k}: {refused:?}"
        );
    }
    // A pin is the object's own: anyone with `edit` sets and clears it.
    let pin = kind("test.pin");
    let pinned = w
        .store
        .annotate(&bob, note, &pin, "", &json!({}))
        .await
        .unwrap();
    assert_eq!(pinned.holder, None);
    let repinned = w
        .store
        .annotate(&w.ctx, note, &pin, "", &json!({}))
        .await
        .unwrap();
    // Its value is the same, so nothing changed: it is still Bob's setting.
    assert_eq!(repinned.id, pinned.id);
    assert_eq!(repinned.set_by, bob.actor());
    assert_eq!(repinned.version, 1);
    let named = w
        .store
        .clear_annotation(&w.ctx, note, &pin, "", Some(bob.actor()))
        .await;
    assert!(
        matches!(named, Err(StoreError::AnnotationRefused(_))),
        "{named:?}"
    );
    assert_eq!(
        w.store
            .clear_annotation(&bob, note, &pin, "", None)
            .await
            .unwrap(),
        Some(pinned.id)
    );
    // Pins go only on the types the kind names.
    let on_box = w
        .store
        .annotate(&w.ctx, w.space, &pin, "", &json!({}))
        .await;
    assert!(
        matches!(on_box, Err(StoreError::AnnotationRefused(_))),
        "{on_box:?}"
    );
    let unknown = w
        .store
        .annotate(&w.ctx, note, &kind("test.nothing"), "", &json!({}))
        .await;
    assert!(
        matches!(unknown, Err(StoreError::UnknownKind(_))),
        "{unknown:?}"
    );
    let bad_value = w
        .store
        .annotate(
            &w.ctx,
            note,
            &kind("test.saved"),
            "",
            &json!({ "colour": "red" }),
        )
        .await;
    assert!(
        matches!(bad_value, Err(StoreError::Body(_))),
        "{bad_value:?}"
    );
}

#[tokio::test]
async fn private_annotations_are_their_holders_alone() {
    let (w, _, note, bob) = setup(Some("coldline.manager")).await;
    let saved = kind("test.saved");
    let mine = w
        .store
        .annotate(&w.ctx, note, &saved, "", &json!({ "note": "mine" }))
        .await
        .unwrap();
    let his = w
        .store
        .annotate(&bob, note, &saved, "", &json!({ "note": "his" }))
        .await
        .unwrap();
    assert_eq!(
        w.store.annotations(&w.ctx, note).await.unwrap(),
        vec![mine.clone()]
    );
    assert_eq!(w.store.annotations(&bob, note).await.unwrap(), vec![his]);
    // Not even a manager can clear someone else's: to them it is not there.
    let cleared = w
        .store
        .clear_annotation(&bob, note, &saved, "", Some(w.ctx.actor()))
        .await;
    assert!(
        matches!(cleared, Err(StoreError::NotFound(_))),
        "{cleared:?}"
    );
    assert_eq!(w.store.annotations(&w.ctx, note).await.unwrap(), vec![mine]);
}

#[tokio::test]
async fn writing_follows_the_objects_access() {
    let (w, open, note, bob) = setup(Some("coldline.viewer")).await;
    let reaction = kind("test.reaction");
    let saved = kind("test.saved");
    // A viewer may save, but reacting needs `comment`.
    w.store
        .annotate(&bob, note, &saved, "", &json!({}))
        .await
        .unwrap();
    let react = w
        .store
        .annotate(&bob, note, &reaction, "👍", &json!({}))
        .await;
    assert!(
        matches!(&react, Err(StoreError::Forbidden { action, .. }) if action == "comment"),
        "{react:?}"
    );
    // Someone who cannot see the object is told it does not exist.
    let stranger = w.ctx_as(w.store.create_user(&w.ctx, "Cy").await.unwrap());
    for result in [
        w.store
            .annotate(&stranger, note, &saved, "", &json!({}))
            .await
            .map(|_| ()),
        w.store
            .clear_annotation(&stranger, note, &saved, "", None)
            .await
            .map(|_| ()),
        w.store.annotations(&stranger, note).await.map(|_| ()),
        w.store
            .annotate(&stranger, ObjectId::generate(), &saved, "", &json!({}))
            .await
            .map(|_| ()),
    ] {
        assert!(matches!(result, Err(StoreError::NotFound(_))), "{result:?}");
    }
    // One's own shared annotation can always be cleared; someone else's needs `manage`.
    w.store
        .annotate(&w.ctx, note, &reaction, "👍", &json!({}))
        .await
        .unwrap();
    let moderated = w
        .store
        .clear_annotation(&bob, note, &reaction, "👍", Some(w.ctx.actor()))
        .await;
    assert!(
        matches!(&moderated, Err(StoreError::Forbidden { action, .. }) if action == "manage"),
        "{moderated:?}"
    );
    w.store
        .grant(
            &w.ctx,
            open,
            bob.actor(),
            &role("coldline.manager"),
            None,
            None,
        )
        .await
        .unwrap();
    let moderated = w
        .store
        .clear_annotation(&bob, note, &reaction, "👍", Some(w.ctx.actor()))
        .await
        .unwrap();
    assert!(moderated.is_some());
    // A trashed object takes no new annotations.
    let current = w.store.get(&w.ctx, note).await.unwrap();
    w.store.trash(&w.ctx, note, current.version).await.unwrap();
    let trashed = w.store.annotate(&w.ctx, note, &saved, "", &json!({})).await;
    assert!(
        matches!(trashed, Err(StoreError::NotLive { .. })),
        "{trashed:?}"
    );
    // Annotations never change the object.
    assert_eq!(
        w.store.get(&w.ctx, note).await.unwrap().version,
        current.version + 1
    );
}

#[tokio::test]
async fn references_in_values_need_view() {
    let (w, _, note, bob) = setup(Some("coldline.viewer")).await;
    let secret = w
        .store
        .create(
            &w.ctx,
            NewObject::new(
                "test.box".parse().unwrap(),
                w.space,
                json!({ "name": "Secret" }),
            ),
        )
        .await
        .unwrap()
        .id;
    let saved = kind("test.saved");
    let hidden = w
        .store
        .annotate(&bob, note, &saved, "", &json!({ "remind": secret }))
        .await;
    let missing = w
        .store
        .annotate(
            &bob,
            note,
            &saved,
            "",
            &json!({ "remind": ObjectId::generate() }),
        )
        .await;
    let message = |r: &Result<_, StoreError>, id: String| match r {
        Err(e @ StoreError::Reference { .. }) => e.to_string().replace(&id, "<id>"),
        other => panic!("expected a reference error, got {other:?}"),
    };
    let missing_id = match &missing {
        Err(StoreError::Reference { message, .. }) => message.split(' ').nth(2).unwrap().to_owned(),
        other => panic!("{other:?}"),
    };
    assert_eq!(
        message(&hidden, secret.to_string()),
        message(&missing, missing_id)
    );
    let visible = w
        .store
        .annotate(&bob, note, &saved, "", &json!({ "remind": note }))
        .await;
    assert!(visible.is_ok(), "{visible:?}");
}

#[tokio::test]
async fn mutations_annotate_once_however_often_sent() {
    let (w, _, note, _) = setup(None).await;
    let id = MutationId::generate();
    let batch = || {
        vec![Mutation {
            id,
            op: Operation::Annotate {
                object: note,
                kind: kind("test.reaction"),
                key: "👍".to_owned(),
                value: json!({}),
            },
        }]
    };
    let first = w.store.mutate(&w.ctx, batch()).await.unwrap();
    let again = w.store.mutate(&w.ctx, batch()).await.unwrap();
    assert_eq!(first, again);
    let MutationResult::Committed {
        annotation: Some((annotation, 1)),
        seq: Some(_),
        ..
    } = first[0]
    else {
        panic!("{first:?}");
    };
    let clear = |id| Mutation {
        id,
        op: Operation::ClearAnnotation {
            object: note,
            kind: kind("test.reaction"),
            key: "👍".to_owned(),
            holder: None,
        },
    };
    let cleared = w
        .store
        .mutate(&w.ctx, vec![clear(MutationId::generate())])
        .await
        .unwrap();
    assert!(matches!(
        cleared[0],
        MutationResult::Committed { annotation: Some((found, 0)), .. } if found == annotation
    ));
    let nothing = w
        .store
        .mutate(&w.ctx, vec![clear(MutationId::generate())])
        .await
        .unwrap();
    assert!(matches!(
        nothing[0],
        MutationResult::Committed {
            annotation: None,
            seq: None,
            ..
        }
    ));
    let denied = w
        .store
        .mutate(
            &w.ctx,
            vec![Mutation {
                id: MutationId::generate(),
                op: Operation::Annotate {
                    object: note,
                    kind: kind("test.nothing"),
                    key: String::new(),
                    value: Value::Null,
                },
            }],
        )
        .await
        .unwrap();
    assert!(
        matches!(denied[0], MutationResult::Invalid { .. }),
        "{denied:?}"
    );
}

#[tokio::test]
async fn kinds_are_registered_once() {
    let w = world().await;
    let acme = "acme".parse().unwrap();
    let manifest = "[annotation.\"acme.star\"]\nshared = false\n";
    w.store
        .register_types(&w.ctx, &acme, manifest)
        .await
        .unwrap();
    // Unchanged: accepted, and nothing is stored twice.
    w.store
        .register_types(&w.ctx, &acme, manifest)
        .await
        .unwrap();
    let changed = w
        .store
        .register_types(&w.ctx, &acme, "[annotation.\"acme.star\"]\nshared = true\n")
        .await;
    assert!(
        matches!(changed, Err(StoreError::Registry(_))),
        "{changed:?}"
    );
    let bad_verb = w
        .store
        .register_types(
            &w.ctx,
            &acme,
            "[annotation.\"acme.vote\"]\nshared = true\nverb = \"approve\"\n",
        )
        .await;
    assert!(
        matches!(bad_verb, Err(StoreError::AnnotationRefused(_))),
        "{bad_verb:?}"
    );
    let registry = w.store.registry(&w.ctx).await.unwrap();
    assert!(registry.kind(&kind("acme.star")).is_some());
    assert!(registry.kind(&kind("acme.vote")).is_none());
    // Only Owners and Admins register.
    let bob = w.ctx_as(w.store.create_user(&w.ctx, "Bob").await.unwrap());
    let refused = w
        .store
        .register_types(&bob, &acme, "[annotation.\"acme.other\"]\nshared = false\n")
        .await;
    assert!(
        matches!(refused, Err(StoreError::Forbidden { .. })),
        "{refused:?}"
    );
}

#[tokio::test]
async fn deleting_an_object_deletes_its_annotations() {
    // Purging arrives with retention; the database already guarantees that an object's
    // annotations go with it.
    let (w, _, note, bob) = setup(Some("coldline.commenter")).await;
    w.store
        .annotate(&w.ctx, note, &kind("test.saved"), "", &json!({}))
        .await
        .unwrap();
    w.store
        .annotate(&bob, note, &kind("test.reaction"), "+1", &json!({}))
        .await
        .unwrap();
    // Bob also holds the notification of his share, on the note's parent.
    let count = "SELECT count(*) AS n FROM annotations WHERE kind <> 'coldline.notification'";
    assert_eq!(w.count_in(w.ctx.org(), count).await, 2);
    let pool = w.raw().await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
        .bind(w.ctx.org().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    // As a purge will: the object's history first, then the object.
    for sql in [
        "DELETE FROM object_versions WHERE object_id = $1",
        "DELETE FROM objects WHERE id = $1",
    ] {
        sqlx::query(sql)
            .bind(note.as_uuid())
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    assert_eq!(w.count_in(w.ctx.org(), count).await, 0);
}

#[tokio::test]
async fn saved_and_recent_searches_are_private_and_checked() {
    // Bob can view the box with the note, not the space around it.
    let (w, open, _, bob) = setup(Some("coldline.viewer")).await;
    let saved = kind("coldline.saved_search");
    let recent = kind("coldline.recent_searches");
    let query = |within: ObjectId| {
        json!({
            "text": "launch",
            "types": ["test.note"],
            "within": within.to_string(),
            "author": w.ctx.actor().to_string(),
            "modified_from": "2026-01-01T00:00:00Z",
            "has_attachment": true,
            "states": ["open"],
            "order": "newest",
        })
    };
    let adas = w
        .store
        .annotate(
            &w.ctx,
            w.root,
            &saved,
            "launch",
            &json!({ "name": "Launch notes", "query": query(open) }),
        )
        .await
        .unwrap();
    assert!(!adas.shared);
    w.store
        .annotate(
            &bob,
            w.root,
            &saved,
            "mine",
            &json!({ "name": "In the box", "query": query(open) }),
        )
        .await
        .unwrap();
    w.store
        .annotate(
            &bob,
            w.root,
            &recent,
            "",
            &json!({ "searches": [query(open), { "text": "retro" }] }),
        )
        .await
        .unwrap();
    // Each sees only their own.
    let of = |ctx: PermissionContext| {
        let store = w.store.clone();
        let root = w.root;
        async move {
            let mut kinds: Vec<(String, String)> = store
                .annotations(&ctx, root)
                .await
                .unwrap()
                .into_iter()
                .map(|a| (a.kind.to_string(), a.key))
                .collect();
            kinds.sort();
            kinds
        }
    };
    assert_eq!(
        of(w.ctx.clone()).await,
        [("coldline.saved_search".to_owned(), "launch".to_owned())]
    );
    assert_eq!(
        of(bob.clone()).await,
        [
            ("coldline.recent_searches".to_owned(), String::new()),
            ("coldline.saved_search".to_owned(), "mine".to_owned()),
        ]
    );
    // A search within something Bob cannot view is refused; so are a missing name, an unknown
    // order, too many recent searches, and either kind anywhere but the org root.
    let refused = |r: scribant_store::Result<scribant_model::Annotation>| r.is_err();
    assert!(refused(
        w.store
            .annotate(
                &bob,
                w.root,
                &saved,
                "x",
                &json!({ "name": "S", "query": query(w.space) })
            )
            .await
    ));
    assert!(refused(
        w.store
            .annotate(&bob, w.root, &saved, "x", &json!({ "query": {} }))
            .await
    ));
    assert!(refused(
        w.store
            .annotate(
                &bob,
                w.root,
                &saved,
                "x",
                &json!({ "name": "S", "query": { "order": "oldest" } })
            )
            .await
    ));
    let many: Vec<Value> = (0..21)
        .map(|i| json!({ "text": format!("t{i}") }))
        .collect();
    assert!(refused(
        w.store
            .annotate(&bob, w.root, &recent, "", &json!({ "searches": many }))
            .await
    ));
    assert!(refused(
        w.store
            .annotate(
                &bob,
                open,
                &saved,
                "x",
                &json!({ "name": "S", "query": {} })
            )
            .await
    ));
}
