//! The user's verbs on an object from the client (decision 0059): in an announcement channel a
//! space's Contributor may react and reply but not post, until made a poster; the answer is kept,
//! so that offline the device still knows.
//!
//! Clients run as the app runs them, against a real server and a real PostgreSQL in Docker.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    reason = "integration tests"
)]

mod common;

use common::client::{Device, enrol, live, offline, settled};
use common::proxy::Proxy;
use common::world;
use scribant_client_core::{Account, ClientError};
use scribant_model::{ObjectId, PrincipalId};
use serde_json::json;

async fn verbs(account: &Account, object: &str) -> (Vec<String>, bool) {
    let view = account.verbs(object).await.unwrap();
    (view.verbs, view.current)
}

fn has(verbs: &[String], verb: &str) -> bool {
    verbs.iter().any(|v| v == verb)
}

#[tokio::test]
async fn a_poster_may_post_in_an_announcement_channel_and_the_device_remembers() {
    let w = world().await;
    let ada_id = w.ada.actor();
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob_id: PrincipalId = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user;

    let server = w.endpoint.connect_to.unwrap();
    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let ada = enrol(&w, &ada_client, server, &w.ada_code, ada_id).await;
    let bob_route = Proxy::start(server).await;
    let bob_device = Device::new(&w);
    let bob_client = bob_device.start();
    let bob = enrol(&w, &bob_client, bob_route.addr(), &bob_code, bob_id).await;
    live(&ada).await;
    live(&bob).await;

    // Bob contributes to a space, which has an open channel and an announcement channel.
    let space = ada.create_space("Company", None, false).await.unwrap();
    ada.grant(&space, &bob_id.to_string(), "coldline.contributor")
        .await
        .unwrap();
    settled(&ada).await;
    let mut channels = Vec::new();
    for (name, kind) in [("random", "open"), ("news", "announcement")] {
        let id = ObjectId::generate().to_string();
        ada.act(
            "coldline.chat",
            "channel.create",
            None,
            json!({ "id": id, "space": space, "name": name, "kind": kind }),
        )
        .await
        .unwrap();
        channels.push(id);
    }
    settled(&ada).await;
    let (open, news) = (&channels[0], &channels[1]);
    // The device keeps each once it is opened (decision 0184).
    for id in [open, news] {
        common::client::open(&bob, id.parse().unwrap()).await;
    }

    // In the open channel he may post; in the announcement channel only react and reply.
    let (in_open, current) = verbs(&bob, open).await;
    assert!(current);
    assert!(has(&in_open, "create_child") && has(&in_open, "comment"));
    let (in_news, _) = verbs(&bob, news).await;
    assert!(has(&in_news, "view") && has(&in_news, "comment"));
    assert!(!has(&in_news, "create_child") && !has(&in_news, "manage"));
    // Ada made it, so she owns it.
    let (adas, _) = verbs(&ada, news).await;
    assert!(has(&adas, "create_child") && has(&adas, "manage"));

    // Ada names him a poster: asking again tells him he may post.
    ada.act(
        "coldline.chat",
        "channel.add",
        Some(news),
        json!({ "channel": news, "principal": bob_id.to_string() }),
    )
    .await
    .unwrap();
    settled(&ada).await;
    let (in_news, _) = verbs(&bob, news).await;
    assert!(has(&in_news, "create_child"));

    // Offline, his device still knows, and says the answer is not current.
    bob_route.cut();
    offline(&bob).await;
    let (kept, current) = verbs(&bob, news).await;
    assert_eq!(kept, in_news);
    assert!(!current);
    // Something never asked about is not known offline.
    let never = ObjectId::generate().to_string();
    assert!(matches!(
        bob.verbs(&never).await,
        Err(ClientError::Network(_))
    ));
    bob_route.restore();
    bob.reconnect();
    live(&bob).await;

    // Something he cannot view is refused, and nothing is said about it.
    let private = ObjectId::generate().to_string();
    ada.act(
        "coldline.chat",
        "channel.create",
        None,
        json!({ "id": private, "space": space, "name": "board", "kind": "private" }),
    )
    .await
    .unwrap();
    settled(&ada).await;
    assert!(bob.verbs(&private).await.is_err());
}
