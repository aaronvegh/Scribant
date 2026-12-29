//! Opening a search result older than what a device holds (decision 0078), with two clients
//! against a real server and a real PostgreSQL in Docker.
//!
//! Ada posts more messages in the org's home channel than its window keeps (decision 0054),
//! the first with a reply. Bob's device, enrolled afterwards, holds only the newest. He finds
//! the oldest by searching for its words, and opens the reply to it: his device reads the
//! conversation back to the message the reply answers, so it holds the thread and everything
//! newer, with no gap.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::client::{Device, enrol, eventually, live, settled};
use common::world;
use scribant_client_core::Account;
use scribant_client_core::chat::ConversationView;
use scribant_client_core::live::{LiveQuery, LiveResult};
use scribant_client_core::view::SearchQueryView;
use scribant_model::PrincipalId;
use serde_json::{Value, json};

/// The window of a channel: the newest messages a sync holds (decision 0054).
const WINDOW: usize = 200;

fn text(words: &str) -> Value {
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": words }] }] })
}

async fn conversation(account: &Account, id: &str) -> ConversationView {
    match account
        .watch(LiveQuery::Conversation {
            conversation: id.to_owned(),
            newest: None,
            through: None,
        })
        .await
        .unwrap()
        .result
    {
        LiveResult::Conversation(view) => view,
        other => panic!("not a conversation: {other:?}"),
    }
}

#[tokio::test]
async fn a_result_older_than_the_window_is_read_back_to_with_its_thread() {
    let w = world().await;
    let ada_id = w.ada.actor();
    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let ada = enrol(&w, &ada_client, w.server.addr(), &w.ada_code, ada_id).await;
    live(&ada).await;
    let home = eventually("the org's home", || async {
        ada.directory().await.unwrap()?.home
    })
    .await
    .channel;

    // The oldest message, its reply, then more than a window of newer ones.
    let first = ada
        .post_message(
            &home,
            text("Kickoff notes for the harbour project"),
            &[],
            false,
        )
        .await
        .unwrap();
    let reply = ada
        .post_message(&first, text("Thanks, reading now"), &[], false)
        .await
        .unwrap();
    for i in 0..WINDOW + 5 {
        ada.post_message(&home, text(&format!("Update {i}")), &[], false)
            .await
            .unwrap();
    }
    settled(&ada).await;

    // Bob joins later: his device holds the newest messages only.
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob_id: PrincipalId = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user;
    let bob_device = Device::new(&w);
    let bob_client = bob_device.start();
    let bob = enrol(&w, &bob_client, w.server.addr(), &bob_code, bob_id).await;
    live(&bob).await;
    let held = eventually("Bob's window of the home channel", || async {
        let view = conversation(&bob, &home).await;
        (view.messages.len() == WINDOW).then_some(view)
    })
    .await;
    assert!(!held.at_start);
    assert!(bob.object(&first).await.unwrap().is_none());
    assert!(bob.object(&reply).await.unwrap().is_none());

    // He finds the first message by its words.
    let found = eventually("the first message in Bob's search", || async {
        let page = bob
            .search(
                SearchQueryView {
                    text: "kickoff harbour".into(),
                    ..SearchQueryView::default()
                },
                0,
                10,
            )
            .await
            .ok()?;
        page.hits.into_iter().find(|h| h.id == first)
    })
    .await;
    assert_eq!(found.parent.as_deref(), Some(home.as_str()));

    // Opening the reply reads back to the message it answers, with its thread.
    assert!(bob.reveal(&reply).await.unwrap());
    assert!(bob.object(&first).await.unwrap().is_some());
    assert!(bob.object(&reply).await.unwrap().is_some());
    let view = conversation(&bob, &home).await;
    assert!(
        view.at_start,
        "the first message is the conversation's first"
    );
    // Everything newer than it, with no gap: all Ada sees, and Bob's joining.
    let ids = |v: &ConversationView| v.messages.iter().map(|m| m.id.clone()).collect::<Vec<_>>();
    let on_ada = eventually("Bob's joining on Ada's device", || async {
        let on_ada = conversation(&ada, &home).await;
        (on_ada.messages.len() == view.messages.len()).then_some(on_ada)
    })
    .await;
    assert_eq!(ids(&view), ids(&on_ada));
    assert!(view.messages.len() > WINDOW + 6);
    assert!(view.messages.iter().position(|m| m.id == first) < Some(2));
    let opened = view.messages.iter().find(|m| m.id == first).unwrap();
    assert_eq!(opened.replies, 1, "its thread came with it");

    // What the device holds opens at once, offline or not.
    assert!(bob.reveal(&first).await.unwrap());
    assert!(bob.reveal(&home).await.unwrap());
}
