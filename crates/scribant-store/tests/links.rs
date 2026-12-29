//! Links between objects (spec 4.5, decision 0029): who may make them, who sees them, and how
//! they go with their objects.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use common::world;
use scribant_model::{LinkType, RoleName};
use scribant_store::StoreError;
use serde_json::json;

fn role(name: &str) -> RoleName {
    name.parse().unwrap()
}

#[tokio::test]
async fn links_need_edit_on_the_source_and_view_on_the_target() {
    let w = world().await;
    let shared = w.new_box(w.space, "Shared").await;
    let hidden = w.new_box(w.space, "Hidden").await;
    w.store
        .set_inherits(&w.ctx, hidden.id, hidden.version, false, false)
        .await
        .unwrap();
    let a = w.new_note(shared.id, json!({})).await;
    let b = w.new_note(shared.id, json!({})).await;
    let secret = w.new_note(hidden.id, json!({})).await;
    let bob = w.store.create_user(&w.ctx, "Bob").await.unwrap();
    w.store
        .grant(&w.ctx, shared.id, bob, &role("coldline.viewer"), None, None)
        .await
        .unwrap();
    let bob = w.ctx_as(bob);

    // Ada links a to b, twice: the second changes nothing.
    let link = w
        .store
        .link(&w.ctx, a.id, b.id, LinkType::References)
        .await
        .unwrap();
    assert_eq!(link.target, Some(b.id));
    let again = w
        .store
        .link(&w.ctx, a.id, b.id, LinkType::References)
        .await
        .unwrap();
    assert_eq!(again, link);
    let actions = w.audit_actions(w.ctx.org()).await;
    assert_eq!(actions.iter().filter(|a| *a == "link_created").count(), 1);

    // Not to itself.
    assert!(matches!(
        w.store.link(&w.ctx, a.id, a.id, LinkType::RelatesTo).await,
        Err(StoreError::LinkRefused(_))
    ));

    // Bob, a viewer, may not link from a note; and a target he cannot see is not there.
    assert!(matches!(
        w.store.link(&bob, a.id, b.id, LinkType::RelatesTo).await,
        Err(StoreError::Forbidden { .. })
    ));
    w.store
        .grant(
            &w.ctx,
            shared.id,
            bob.actor(),
            &role("coldline.editor"),
            None,
            None,
        )
        .await
        .unwrap();
    assert!(matches!(
        w.store.link(&bob, a.id, secret.id, LinkType::ReplyTo).await,
        Err(StoreError::NotFound(id)) if id == secret.id
    ));
    w.store
        .link(&bob, a.id, b.id, LinkType::RelatesTo)
        .await
        .unwrap();

    // Ada links a to the hidden note, as a reply and as a reference.
    w.store
        .link(&w.ctx, a.id, secret.id, LinkType::ReplyTo)
        .await
        .unwrap();
    w.store
        .link(&w.ctx, a.id, secret.id, LinkType::References)
        .await
        .unwrap();
    w.store
        .link(&w.ctx, secret.id, b.id, LinkType::ReplyTo)
        .await
        .unwrap();

    // Ada sees every link from a, with its target.
    let ada_sees = w.store.links_from(&w.ctx, a.id).await.unwrap();
    assert_eq!(ada_sees.len(), 4);
    assert!(
        ada_sees
            .iter()
            .all(|(l, o)| l.target.is_some() && o.is_some())
    );

    // Bob sees the reply as restricted, not the reference, and no backlink from it.
    let bob_sees = w.store.links_from(&bob, a.id).await.unwrap();
    let shown: Vec<_> = bob_sees
        .iter()
        .map(|(l, o)| (l.link_type, l.target, o.is_some()))
        .collect();
    assert_eq!(
        shown,
        vec![
            (LinkType::References, Some(b.id), true),
            (LinkType::RelatesTo, Some(b.id), true),
            (LinkType::ReplyTo, None, false),
        ]
    );
    let back: Vec<_> = w
        .store
        .links_to(&bob, b.id)
        .await
        .unwrap()
        .iter()
        .map(|(l, _)| (l.source, l.link_type))
        .collect();
    assert_eq!(
        back,
        vec![(a.id, LinkType::References), (a.id, LinkType::RelatesTo)]
    );
    assert_eq!(w.store.links_to(&w.ctx, b.id).await.unwrap().len(), 3);
    // He cannot list the links of what he cannot see, nor unlink to it.
    assert!(matches!(
        w.store.links_from(&bob, secret.id).await,
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        w.store
            .unlink(&bob, a.id, secret.id, LinkType::ReplyTo)
            .await,
        Err(StoreError::NotFound(_))
    ));

    // Unlinking.
    assert!(
        w.store
            .unlink(&bob, a.id, b.id, LinkType::RelatesTo)
            .await
            .unwrap()
    );
    assert!(
        !w.store
            .unlink(&bob, a.id, b.id, LinkType::RelatesTo)
            .await
            .unwrap()
    );
    let actions = w.audit_actions(w.ctx.org()).await;
    assert_eq!(actions.iter().filter(|a| *a == "link_removed").count(), 1);

    // A trashed source cannot gain links.
    let trashed = w.store.trash(&w.ctx, b.id, b.version).await.unwrap();
    assert!(matches!(
        w.store
            .link(&w.ctx, trashed.id, a.id, LinkType::RelatesTo)
            .await,
        Err(StoreError::NotLive { .. })
    ));
}
