//! What a device gains access to while it is away is on the device by the time it says it is
//! live, or, if it does not keep it, by the time it says a place opened is held (spec 5.6,
//! decision 0184). Found on our own instance: a device that did not yet hold the org root's
//! scope asked for it only after the server had caught it up, said it was live, and answered
//! the first read with an empty list.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use common::client::{Device, enrol, holding, live, offline, open};
use common::proxy::Proxy;
use common::world;
use scribant_model::{PrincipalId, RoleName, TypeName, builtin};
use scribant_store::NewObject;
use serde_json::json;

const TYPES: &str = r#"
[type."test.box"]
version = 1
parents = ["coldline.space", "test.box"]
capabilities = { container = [] }

[type."test.box".fields]
name = { kind = "text", required = true, max = 100 }
"#;

/// Enough objects that fetching them takes many round trips.
const BOXES: usize = 40;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_space_shared_while_away_is_held_when_the_device_says_it_is_live() {
    gained_while_away(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_open_space_made_while_away_is_held_when_the_device_says_it_is_live() {
    gained_while_away(true).await;
}

/// Bob is away while Ada fills a space, open to everyone or restricted and then shared with
/// him. His device does not keep the space until he opens it; once it says the space is held,
/// it holds everything in it.
async fn gained_while_away(open_space: bool) {
    let w = world().await;
    w.store
        .register_types(&w.ada, &"test".parse().unwrap(), TYPES)
        .await
        .unwrap();
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob_id: PrincipalId = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user;
    let route = Proxy::start(w.endpoint.connect_to.unwrap()).await;
    let bob_device = Device::new(&w);
    let bob_client = bob_device.start();
    let bob = enrol(&w, &bob_client, route.addr(), &bob_code, bob_id).await;
    live(&bob).await;
    route.cut();
    offline(&bob).await;

    // A space full of boxes: open, so All Members reaches it, or restricted.
    let mut new = NewObject::new(builtin::space(), w.root, json!({ "name": "Plans" }));
    new.inherits = open_space;
    let space = w.store.create(&w.ada, new).await.unwrap();
    let boxed: TypeName = "test.box".parse().unwrap();
    for i in 0..BOXES {
        w.store
            .create(
                &w.ada,
                NewObject::new(
                    boxed.clone(),
                    space.id,
                    json!({ "name": format!("box {i}") }),
                ),
            )
            .await
            .unwrap();
    }

    if !open_space {
        let viewer: RoleName = "coldline.viewer".parse().unwrap();
        w.store
            .grant(&w.ada, space.id, bob_id, &viewer, None, None)
            .await
            .unwrap();
    }
    route.restore();

    // Live, it keeps only what it needs: not the space, until he opens it.
    live(&bob).await;
    assert!(matches!(
        holding(&bob, space.id).await,
        scribant_client_core::view::HoldingState::Getting { .. }
    ));
    // The moment his device says the space is held, it holds the space and everything in it.
    open(&bob, space.id).await;
    let held = bob.object(&space.id.to_string()).await.unwrap();
    assert!(held.is_some(), "the space");
    assert_eq!(
        bob.children(&space.id.to_string(), false)
            .await
            .unwrap()
            .len(),
        BOXES
    );
}
