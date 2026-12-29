//! Who a change of access reaches, against a real PostgreSQL. A change that altered only the
//! grants a granting field gives names the principals whose grants changed, so that the hub
//! wakes only their subscribers to work out their access again; any other change of access
//! names nobody, and may reach anyone (decision 0168).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use common::{World, world};
use scribant_model::{Namespace, PrincipalId};
use scribant_store::{EventHead, NewObject, PermissionContext, Reach};
use serde_json::json;

const MEMOS: &str = r#"
[type."memo.note"]
version = 1
parents = ["coldline.space"]

[type."memo.note".fields]
subject = { kind = "text" }
to      = { kind = "list", of = { kind = "principal" }, grants = "coldline.commenter" }
"#;

async fn people(w: &World) -> (PrincipalId, PrincipalId) {
    let ns: Namespace = "memo".parse().unwrap();
    w.store.register_types(&w.ctx, &ns, MEMOS).await.unwrap();
    let bob = w.store.create_user(&w.ctx, "Bob").await.unwrap();
    let cy = w.store.create_user(&w.ctx, "Cy").await.unwrap();
    (bob, cy)
}

/// The events written since `after`.
async fn since(w: &World, ctx: &PermissionContext, after: u64) -> Vec<EventHead> {
    w.store.event_heads(ctx.org(), after, 100).await.unwrap()
}

#[tokio::test]
async fn a_change_to_a_granting_field_names_only_those_it_granted_or_ungranted() {
    let w = world().await;
    let (bob, cy) = people(&w).await;
    let ada = w.ctx.clone();

    let before = w.store.head(&ada).await.unwrap();
    let memo = w
        .store
        .create(
            &ada,
            NewObject::new(
                "memo.note".parse().unwrap(),
                w.space,
                json!({ "subject": "Plans", "to": [bob] }),
            ),
        )
        .await
        .unwrap();
    let heads = since(&w, &ada, before).await;
    let created = heads.iter().find(|h| h.object_id == Some(memo.id)).unwrap();
    assert_eq!(created.reach, Reach::Subtree);
    assert_eq!(created.grantees, Some(vec![bob]));
    assert_eq!(created.owner, Some(ada.actor()));

    // Moving the memo from Bob to Cy changes both their grants, and nobody else's.
    let before = w.store.head(&ada).await.unwrap();
    let memo = w
        .store
        .update(&ada, memo.id, memo.version, json!({ "to": [cy] }))
        .await
        .unwrap();
    let heads = since(&w, &ada, before).await;
    let updated = heads.iter().find(|h| h.object_id == Some(memo.id)).unwrap();
    assert_eq!(updated.reach, Reach::Subtree);
    let mut both = vec![bob, cy];
    both.sort();
    let mut named = updated.grantees.clone().unwrap();
    named.sort();
    assert_eq!(named, both);

    // A change that grants nothing changes nobody's access.
    let before = w.store.head(&ada).await.unwrap();
    w.store
        .update(
            &ada,
            memo.id,
            memo.version,
            json!({ "subject": "New plans" }),
        )
        .await
        .unwrap();
    let heads = since(&w, &ada, before).await;
    let edited = heads.iter().find(|h| h.object_id == Some(memo.id)).unwrap();
    assert_eq!(edited.reach, Reach::None);
    assert_eq!(edited.grantees, None);
}

#[tokio::test]
async fn any_other_change_of_access_names_nobody() {
    let w = world().await;
    let (bob, _) = people(&w).await;
    let ada = w.ctx.clone();
    let before = w.store.head(&ada).await.unwrap();
    let commenter = "coldline.commenter".parse().unwrap();
    w.store
        .grant(&ada, w.space, bob, &commenter, None, None)
        .await
        .unwrap();
    let heads = since(&w, &ada, before).await;
    let granted = heads.iter().find(|h| h.object_id == Some(w.space)).unwrap();
    assert_eq!(granted.reach, Reach::Subtree);
    assert_eq!(granted.grantees, None);
}
