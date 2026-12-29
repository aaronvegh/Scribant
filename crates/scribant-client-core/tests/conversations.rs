//! Chat's list of conversations from the client (spec 8.2): Ada posts in an open channel Bob
//! has joined, and his list shows what he has not read, and the mention among it; he reads it
//! and stars it on one device, and his list on the other follows. Ada's reply in his thread is a
//! mention the conversation's read mark does not read; opening the thread does (decision 0088).
//!
//! When Bob, offline, starts a direct conversation with Ada that she has started meanwhile, the
//! server answers with hers, and what he posted in his goes to hers (spec 8.2).
//!
//! Clients run as the app runs them, against a real server and a real PostgreSQL in Docker.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::client::{Device, enrol, eventually, live, offline, settled};
use common::proxy::Proxy;
use common::world;
use scribant_client_core::Account;
use scribant_client_core::conversations::{ConversationEntry, ConversationList};
use scribant_client_core::live::{LiveQuery, LiveResult};
use scribant_model::{ObjectId, PrincipalId};
use serde_json::{Value, json};

fn text(words: &str) -> Value {
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": words }] }] })
}

fn mentioning(who: PrincipalId) -> Value {
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [
        { "type": "mention", "attrs": { "kind": "user", "id": who.to_string(), "label": "Bob" } },
        { "type": "text", "text": " can you look?" }
    ] }] })
}

async fn list(account: &Account) -> ConversationList {
    let watched = account.watch(LiveQuery::Conversations).await.unwrap();
    account.unwatch(&watched.id).await.unwrap();
    match watched.result {
        LiveResult::Conversations(list) => list,
        other => panic!("not the list: {other:?}"),
    }
}

/// The joined channel `id` in `account`'s list, wherever it is, once nothing on it is pending.
async fn channel(account: &Account, id: &str) -> Option<ConversationEntry> {
    let list = list(account).await;
    list.starred
        .into_iter()
        .chain(list.spaces.into_iter().flat_map(|s| s.channels))
        .find(|c| c.id == id && !c.pending)
}

#[tokio::test]
async fn bobs_list_shows_what_he_has_not_read_on_every_device() {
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
    let laptop_device = Device::new(&w);
    let laptop_client = laptop_device.start();
    let laptop = enrol(&w, &laptop_client, w.server.addr(), &bob_code, bob_id).await;
    let phone_code = scribant_server::secrets::new_code().unwrap();
    w.store
        .issue_enrolment_code(&w.ada, bob_id, &phone_code.hash())
        .await
        .unwrap();
    let phone_device = Device::new(&w);
    let phone_client = phone_device.start();
    let phone = enrol(&w, &phone_client, w.server.addr(), &phone_code, bob_id).await;
    for account in [&ada, &laptop, &phone] {
        live(account).await;
    }

    // A space Bob may view, and an open channel in it; he finds it among those he may join, and joins.
    let space = ada.create_space("Platform", None, false).await.unwrap();
    ada.grant(&space, &bob_id.to_string(), "coldline.viewer")
        .await
        .unwrap();
    let id = ObjectId::generate().to_string();
    ada.act(
        "coldline.chat",
        "channel.create",
        None,
        json!({ "id": id, "space": space, "name": "sync", "kind": "open" }),
    )
    .await
    .unwrap();
    settled(&ada).await;
    let offered = eventually("the channel offered to Bob", || async {
        list(&laptop).await.others.into_iter().find(|c| c.id == id)
    })
    .await;
    assert_eq!(offered.space_name.as_deref(), Some("Platform"));
    assert!(!offered.joined);
    laptop
        .act(
            "coldline.chat",
            "channel.join",
            Some(&id),
            json!({ "channel": id }),
        )
        .await
        .unwrap();
    settled(&laptop).await;

    // Ada posts twice, once mentioning him.
    let first = ada
        .post_message(&id, text("Morning"), &[], false)
        .await
        .unwrap();
    let second = ada
        .post_message(&id, mentioning(bob_id), &[], false)
        .await
        .unwrap();
    settled(&ada).await;
    let shown = eventually("two unread on the phone", || async {
        channel(&phone, &id)
            .await
            .filter(|c| c.unread == 2 && c.mentions == 1)
    })
    .await;
    assert_eq!(shown.name.as_deref(), Some("sync"));

    // On the laptop he reads the first, then stars it; the phone follows.
    laptop.mark_read(&id, &first).await.unwrap();
    laptop.star(&id, true).await.unwrap();
    settled(&laptop).await;
    eventually("the phone to follow", || async {
        list(&phone)
            .await
            .starred
            .into_iter()
            .find(|c| c.id == id && !c.pending && c.unread == 1 && c.mentions == 1)
    })
    .await;

    // The mention is a notification, unread on both devices until he reads through it.
    let about = |account: &Account| {
        let account = account.clone();
        let second = second.clone();
        async move {
            account
                .notifications()
                .await
                .unwrap()
                .into_iter()
                .find(|n| n.object == second)
        }
    };
    for device in [&laptop, &phone] {
        let notified = eventually("the mention's notification", || about(device)).await;
        assert!(!notified.read);
    }

    // He reads the rest: nothing unread, and no mention. Reading through the mention reads its
    // notification, so it no longer counts on the badge (decision 0145).
    laptop.mark_read(&id, &second).await.unwrap();
    assert!(
        about(&laptop).await.is_some_and(|n| n.read),
        "read at once on the laptop"
    );
    settled(&laptop).await;
    eventually("all read on the phone", || async {
        channel(&phone, &id)
            .await
            .filter(|c| c.unread == 0 && c.mentions == 0 && c.starred)
    })
    .await;
    eventually("the notification read on the phone", || async {
        about(&phone).await.filter(|n| n.read)
    })
    .await;

    // A notification left unread about what he has read, as one made before reading marked
    // them was, is read when the app catches up, and only once (decision 0145).
    let left = about(&phone).await.unwrap();
    phone.mark_notification(&left.id, false).await.unwrap();
    assert!(about(&phone).await.is_some_and(|n| !n.read));
    assert_eq!(phone.read_seen_notifications().await.unwrap(), 1);
    assert!(about(&phone).await.is_some_and(|n| n.read));
    assert_eq!(phone.read_seen_notifications().await.unwrap(), 0);

    // A mention Ada then deletes has nothing left to see. The server refuses any mark on what is
    // deleted, so it is not shown or counted, and never marked: once the app marked such
    // notifications, each refusal left them unread to be marked again, and Aaron's refused
    // changes climbed past 400.
    let deleted = ada
        .post_message(&id, mentioning(bob_id), &[], false)
        .await
        .unwrap();
    settled(&ada).await;
    let shown = |account: &Account| {
        let account = account.clone();
        let deleted = deleted.clone();
        async move {
            account
                .notifications()
                .await
                .unwrap()
                .into_iter()
                .any(|n| n.object == deleted)
        }
    };
    eventually("the deleted mention's notification", || async {
        shown(&phone).await.then_some(())
    })
    .await;
    ada.delete_message(&deleted).await.unwrap();
    settled(&ada).await;
    eventually("the notification gone with the message", || async {
        (!shown(&phone).await).then_some(())
    })
    .await;
    assert_eq!(phone.read_seen_notifications().await.unwrap(), 0);
    settled(&phone).await;
    assert!(
        phone
            .outbox()
            .await
            .unwrap()
            .iter()
            .all(|e| e.refusal.is_none()),
        "nothing the phone sent was refused"
    );

    // What he wrote himself is never unread.
    let his = phone
        .post_message(&id, text("On it"), &[], false)
        .await
        .unwrap();
    settled(&phone).await;
    let mine = eventually("his own message to arrive", || async {
        channel(&laptop, &id).await.filter(|c| {
            c.last_message_at.is_some() && c.read_through.as_deref() == Some(second.as_str())
        })
    })
    .await;
    assert_eq!(mine.unread, 0);

    // Ada replies in his thread, which notifies him. He has read the conversation, but not the
    // reply: a mention, on both devices.
    phone.mark_read(&id, &his).await.unwrap();
    settled(&phone).await;
    ada.post_message(&his, text("Thanks"), &[], false)
        .await
        .unwrap();
    settled(&ada).await;
    for device in [&laptop, &phone] {
        eventually("the reply as a mention", || async {
            channel(device, &id)
                .await
                .filter(|c| c.unread == 0 && c.mentions == 1)
        })
        .await;
    }

    // He opens the thread on the laptop: it is read there and on the phone, and opening it
    // again marks nothing more.
    assert_eq!(laptop.read_notifications_under(&his).await.unwrap(), 1);
    assert_eq!(
        channel(&laptop, &id).await.map(|c| c.mentions),
        Some(0),
        "read at once on the laptop"
    );
    settled(&laptop).await;
    eventually("the thread read on the phone", || async {
        channel(&phone, &id).await.filter(|c| c.mentions == 0)
    })
    .await;
    assert_eq!(laptop.read_notifications_under(&his).await.unwrap(), 0);
}

/// The ids of the messages `account` shows in conversation `id`, sorted, once none is pending.
async fn settled_messages(account: &Account, id: &str) -> Option<Vec<String>> {
    let watched = account
        .watch(LiveQuery::Conversation {
            conversation: id.to_owned(),
            newest: None,
            through: None,
        })
        .await
        .unwrap();
    account.unwatch(&watched.id).await.unwrap();
    let LiveResult::Conversation(view) = watched.result else {
        panic!("not a conversation");
    };
    let mut ids: Vec<String> = view.messages.iter().map(|m| m.id.clone()).collect();
    ids.sort();
    (!view.messages.iter().any(|m| m.pending)).then_some(ids)
}

#[tokio::test]
async fn a_direct_conversation_started_twice_is_one() {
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

    // Bob, offline, starts a conversation with Ada and posts in it; it shows at once.
    bob_route.cut();
    offline(&bob).await;
    let his = ObjectId::generate().to_string();
    bob.act(
        "coldline.chat",
        "direct.open",
        None,
        json!({ "id": his, "participants": [ada_id.to_string()] }),
    )
    .await
    .unwrap();
    let from_bob = bob
        .post_message(&his, text("Are you there?"), &[], false)
        .await
        .unwrap();
    assert!(list(&bob).await.direct.iter().any(|c| c.id == his));

    // Ada starts hers with him meanwhile, and posts.
    let hers = ObjectId::generate().to_string();
    ada.act(
        "coldline.chat",
        "direct.open",
        None,
        json!({ "id": hers, "participants": [bob_id.to_string()] }),
    )
    .await
    .unwrap();
    let from_ada = ada
        .post_message(&hers, text("Morning"), &[], false)
        .await
        .unwrap();
    settled(&ada).await;

    // Back online, his is answered with hers: his post goes there, and his list says so.
    bob_route.restore();
    settled(&bob).await;
    let moved = list(&bob).await.moved;
    assert_eq!(moved.get(&his), Some(&hers));
    let mut both = [from_ada, from_bob];
    both.sort();
    eventually("both posts in Ada's conversation, for Ada", || async {
        settled_messages(&ada, &hers).await.filter(|m| *m == both)
    })
    .await;
    // Bob sees them there, by either id; his list holds hers alone.
    for id in [&hers, &his] {
        eventually("both posts in Ada's conversation, for Bob", || async {
            settled_messages(&bob, id).await.filter(|m| *m == both)
        })
        .await;
    }
    let shown: Vec<String> = eventually("Bob's list to settle", || async {
        let list = list(&bob).await;
        let direct: Vec<ConversationEntry> = list.starred.into_iter().chain(list.direct).collect();
        (!direct.iter().any(|c| c.pending)).then(|| direct.into_iter().map(|c| c.id).collect())
    })
    .await;
    assert_eq!(shown, [hers]);
}
