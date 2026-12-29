//! Phase 1 step 7, from the client: presence reaches only people who can view the
//! conversation, and a restarted server rebuilds it from the clients that connect again
//! (spec 5.8, decision 0032).
//!
//! Two clients run as the app runs them, against a real server and a real PostgreSQL in
//! Docker, each through a proxy, so that the server can be restarted under them.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::client::{Device, enrol, eventually, live, offline, open, settled};
use common::proxy::Proxy;
use common::world;
use scribant_client_core::Account;
use scribant_client_core::view::{Change, PresenceEntryView, PresenceView};
use scribant_model::{ObjectId, PrincipalId};
use serde_json::json;

fn entry(user: PrincipalId, active: bool) -> PresenceEntryView {
    PresenceEntryView {
        user: user.to_string(),
        active,
    }
}

/// What `account` should show of `container`: these people online, these typing.
fn view(container: &str, online: &[(PrincipalId, bool)], typing: &[PrincipalId]) -> PresenceView {
    let mut online: Vec<PresenceEntryView> = online.iter().map(|(u, a)| entry(*u, *a)).collect();
    online.sort_by(|a, b| a.user.cmp(&b.user));
    let mut typing: Vec<String> = typing.iter().map(ToString::to_string).collect();
    typing.sort();
    PresenceView {
        container: container.to_owned(),
        online,
        typing,
        cursors: vec![],
    }
}

async fn shows(account: &Account, container: &str, want: PresenceView) {
    eventually(&format!("presence {want:?}"), || async {
        (account.presence(container).await.unwrap().as_ref() == Some(&want)).then_some(())
    })
    .await;
}

#[tokio::test]
async fn presence_reaches_only_viewers_and_comes_back_after_a_restart() {
    let mut w = world().await;
    let ada_id = w.ada.actor();
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob_id: PrincipalId = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user;
    let cy_code = scribant_server::secrets::new_code().unwrap();
    let cy_id: PrincipalId = w
        .store
        .invite(&w.ada, "Cy", &cy_code.hash())
        .await
        .unwrap()
        .user;

    let route = Proxy::start(w.server.addr()).await;
    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let ada = enrol(&w, &ada_client, route.addr(), &w.ada_code, ada_id).await;
    let bob_device = Device::new(&w);
    let bob_client = bob_device.start();
    let bob = enrol(&w, &bob_client, route.addr(), &bob_code, bob_id).await;
    let cy_device = Device::new(&w);
    let cy_client = cy_device.start();
    let cy = enrol(&w, &cy_client, route.addr(), &cy_code, cy_id).await;
    live(&ada).await;
    live(&bob).await;
    live(&cy).await;

    // A restricted space: Ada shares it with Bob, who may post; Cy cannot see it.
    let room = ada.create_space("Launch", None, true).await.unwrap();
    ada.grant(&room, &bob_id.to_string(), "coldline.contributor")
        .await
        .unwrap();
    settled(&ada).await;
    let grant = ada
        .grants(&room)
        .await
        .unwrap()
        .into_iter()
        .find(|g| g.principal == bob_id.to_string())
        .unwrap()
        .id;
    // The device keeps it once it is opened (decision 0184).
    open(&bob, room.parse().unwrap()).await;

    ada.watch_presence(&room).await.unwrap();
    bob.watch_presence(&room).await.unwrap();
    // To Cy it does not exist.
    assert!(matches!(
        cy.watch_presence(&room).await,
        Err(scribant_client_core::ClientError::Refused(_))
    ));
    assert_eq!(cy.presence(&room).await.unwrap(), None);
    let both = view(&room, &[(ada_id, true), (bob_id, true)], &[]);
    shows(&ada, &room, both.clone()).await;
    shows(&bob, &room, both).await;

    // Bob types, then his Mac goes idle.
    bob.typing(&room).await.unwrap();
    shows(
        &ada,
        &room,
        view(&room, &[(ada_id, true), (bob_id, true)], &[bob_id]),
    )
    .await;
    bob.stop_typing(&room).await.unwrap();
    bob.set_active(false).await.unwrap();
    let bob_idle = view(&room, &[(ada_id, true), (bob_id, false)], &[]);
    shows(&ada, &room, bob_idle.clone()).await;

    // The server restarts: it knows nobody until the clients connect again, and then shows
    // what it did before, Bob still idle, without the UI watching anything again.
    route.cut();
    offline(&ada).await;
    offline(&bob).await;
    assert_eq!(ada.presence(&room).await.unwrap(), None, "unknown offline");
    let restarted = w.restart().await;
    route.set_upstream(restarted);
    route.restore();
    live(&ada).await;
    live(&bob).await;
    shows(&ada, &room, bob_idle.clone()).await;
    shows(&bob, &room, bob_idle).await;

    // Bob loses access: his watch ends, and Ada no longer sees him.
    let before = bob_device.changes.lock().unwrap().len();
    ada.revoke(&room, &grant).await.unwrap();
    eventually("Bob's watch to end", || async {
        bob_device.changes.lock().unwrap()[before..]
            .iter()
            .any(|c| matches!(c, Change::Presence { container, .. } if *container == room))
            .then_some(())
    })
    .await;
    eventually("Bob to know nothing of the space", || async {
        bob.presence(&room).await.unwrap().is_none().then_some(())
    })
    .await;
    shows(&ada, &room, view(&room, &[(ada_id, true)], &[])).await;
    assert!(
        matches!(
            bob.typing(&room).await,
            Err(scribant_client_core::ClientError::NotAllowed(_))
        ),
        "typing needs a watch"
    );
}

/// Typing shows in Chat's own conversations (spec 8.2): a channel Bob joined, where he posts
/// as a member, and a direct conversation.
#[tokio::test]
async fn typing_shows_in_a_channel_and_in_a_direct_conversation() {
    let w = world().await;
    let ada_id = w.ada.actor();
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob_id: PrincipalId = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user;
    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let ada = enrol(&w, &ada_client, w.server.addr(), &w.ada_code, ada_id).await;
    let bob_device = Device::new(&w);
    let bob_client = bob_device.start();
    let bob = enrol(&w, &bob_client, w.server.addr(), &bob_code, bob_id).await;
    live(&ada).await;
    live(&bob).await;

    let space = ada.create_space("Platform", None, false).await.unwrap();
    ada.grant(&space, &bob_id.to_string(), "coldline.viewer")
        .await
        .unwrap();
    let channel = ObjectId::generate().to_string();
    ada.act(
        "coldline.chat",
        "channel.create",
        None,
        json!({ "id": channel, "space": space, "name": "sync", "kind": "open" }),
    )
    .await
    .unwrap();
    settled(&ada).await;
    // The device keeps it once it is opened (decision 0184).
    open(&bob, channel.parse().unwrap()).await;
    bob.act(
        "coldline.chat",
        "channel.join",
        Some(&channel),
        json!({ "channel": channel }),
    )
    .await
    .unwrap();
    settled(&bob).await;
    let direct = ObjectId::generate().to_string();
    ada.act(
        "coldline.chat",
        "direct.open",
        None,
        json!({ "id": direct, "participants": [ada_id.to_string(), bob_id.to_string()] }),
    )
    .await
    .unwrap();
    settled(&ada).await;
    // The device keeps it once it is opened (decision 0184).
    open(&bob, direct.parse().unwrap()).await;

    for room in [&channel, &direct] {
        ada.watch_presence(room).await.unwrap();
        bob.watch_presence(room).await.unwrap();
        let both = [(ada_id, true), (bob_id, true)];
        shows(&ada, room, view(room, &both, &[])).await;
        bob.typing(room).await.unwrap();
        shows(&ada, room, view(room, &both, &[bob_id])).await;
        bob.stop_typing(room).await.unwrap();
        shows(&ada, room, view(room, &both, &[])).await;
    }
}
