//! A device getting the org says how far it has got (decision 0172): while a snapshot of
//! several parts arrives, the account counts what has come against the total the server gives,
//! and says nothing once it is live. What it gets is what it keeps (decision 0184): here, the
//! spaces Ada marked, which come in her own scope.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    reason = "integration tests"
)]

mod common;

use common::client::{Device, enrol, live, status};
use common::world;
use scribant_model::builtin;
use scribant_store::NewObject;
use serde_json::json;

#[tokio::test]
async fn a_device_getting_the_org_counts_what_has_come() {
    let w = world().await;
    w.store
        .register_types(
            &w.ada,
            &"test".parse().unwrap(),
            "[annotation.\"test.saved\"]\nshared = false\n",
        )
        .await
        .unwrap();
    let saved = "test.saved".parse().unwrap();
    // Enough to need several parts: a part holds about 768 KiB.
    let words = "a long description ".repeat(200);
    for n in 0..600 {
        let mut new = NewObject::new(
            builtin::space(),
            w.root,
            json!({ "name": format!("Space {n}"), "description": words }),
        );
        new.inherits = false;
        let space = w.store.create(&w.ada, new).await.unwrap();
        w.store
            .annotate(&w.ada, space.id, &saved, "", &json!({}))
            .await
            .unwrap();
    }

    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, w.server.addr(), &w.ada_code, w.ada.actor()).await;
    let mut seen = Vec::new();
    loop {
        let view = status(&account).await;
        if let Some(getting) = view.getting {
            seen.push(getting);
        }
        if view.connection == scribant_client_core::view::ConnectionView::Live {
            assert_eq!(view.getting, None, "a live account is getting nothing");
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    }
    live(&account).await;
    let counted: Vec<_> = seen.iter().filter(|g| g.total.is_some()).collect();
    assert!(!counted.is_empty(), "no count was seen: {seen:?}");
    let total = counted[0].total.unwrap();
    assert!(total > 600, "the snapshot holds the spaces: {total}");
    for g in &counted {
        assert_eq!(g.total, Some(total));
        assert!(g.received > 0 && g.received < total, "{g:?}");
    }
    assert!(
        counted.windows(2).all(|p| p[0].received <= p[1].received),
        "the count only rises: {seen:?}"
    );
}
