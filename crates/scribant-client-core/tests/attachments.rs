//! Attachments from end to end (spec 4.5, 5.9, 5.11, decision 0076), with two clients against a
//! real server and a real PostgreSQL in Docker, as the app runs them.
//!
//! - **Offline:** Ada attaches a file and pastes an image with no network. Both show at once,
//!   from the encrypted cache; the message naming them waits in the outbox, and a later
//!   message in the same channel waits behind it. Neither upload can be cancelled while the
//!   message names it.
//! - **Back online:** the uploads finish, the messages go in order, and Bob's device shows the
//!   files with their names and sizes, and opens their content, which Ada's device made.
//! - **Discarding:** a message held for an upload can be discarded, and its upload goes with it.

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
use scribant_client_core::chat::MessageView;
use scribant_model::PrincipalId;
use serde_json::{Value, json};

fn showing(words: &str, image: &str) -> Value {
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [
        { "type": "text", "text": words },
        { "type": "image", "attrs": { "file": image, "alt": "screenshot" } },
    ] }] })
}

fn text(words: &str) -> Value {
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": words }] }] })
}

/// The messages `account` holds in `conversation`, as the app shows them.
async fn messages(account: &Account, conversation: &str) -> Vec<MessageView> {
    use scribant_client_core::live::{LiveQuery, LiveResult};
    match account
        .watch(LiveQuery::Conversation {
            conversation: conversation.to_owned(),
            newest: None,
            through: None,
        })
        .await
        .unwrap()
        .result
    {
        LiveResult::Conversation(view) => view.messages,
        other => panic!("not a conversation: {other:?}"),
    }
}

#[tokio::test]
async fn files_attached_offline_show_at_once_and_their_message_waits_for_them() {
    let w = world().await;
    let ada_id = w.ada.actor();
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob_id: PrincipalId = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user;
    let proxy = Proxy::start(w.server.addr()).await;
    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let ada = enrol(&w, &ada_client, proxy.addr(), &w.ada_code, ada_id).await;
    let bob_device = Device::new(&w);
    let bob_client = bob_device.start();
    let bob = enrol(&w, &bob_client, w.server.addr(), &bob_code, bob_id).await;
    live(&ada).await;
    live(&bob).await;
    let home = eventually("the org's home", || async {
        ada.directory().await.unwrap()?.home
    })
    .await
    .channel;

    // --- Offline ----------------------------------------------------------------------------

    proxy.cut();
    offline(&ada).await;
    let plan_bytes: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    let source = w.dir.join("plan.pdf");
    std::fs::write(&source, &plan_bytes).unwrap();
    let plan = ada
        .attach_file(source.to_str().unwrap(), None)
        .await
        .unwrap();
    // Taken whole when attached: the source may change or go.
    std::fs::remove_file(&source).unwrap();
    assert_eq!(plan.name, "plan.pdf");
    assert_eq!(plan.media_type, "application/pdf");
    let plan_id = plan
        .attachment
        .clone()
        .expect("a file to attach has its id");
    let shot_bytes = b"\x89PNG\r\n\x1a\nnot really an image, but bytes".to_vec();
    let shot = ada
        .attach_data("Screenshot.png", "image/png", shot_bytes.clone())
        .await
        .unwrap();
    let shot_id = shot.attachment.clone().unwrap();

    // Both open at once, from the cache, with no network; an image stands for its thumbnail.
    let size = u64::try_from(plan_bytes.len()).unwrap();
    assert_eq!(
        ada.read_file(
            &plan_id,
            None,
            scribant_client_core::cache::Rendition::Content,
            0..size
        )
        .await
        .unwrap(),
        plan_bytes
    );
    let thumb = ada
        .open_file(
            &shot_id,
            None,
            scribant_client_core::cache::Rendition::Thumbnail,
        )
        .await
        .unwrap();
    assert_eq!(thumb.media_type, "image/png");

    // The message names both, and shows them, uploading; it waits for them.
    let first = ada
        .post_message(
            &home,
            showing("The plan, and what it looks like ", &shot_id),
            std::slice::from_ref(&plan_id),
            false,
        )
        .await
        .unwrap();
    let second = ada
        .post_message(&home, text("Questions welcome"), &[], false)
        .await
        .unwrap();
    let shown = messages(&ada, &home).await;
    let mine = shown.iter().find(|m| m.id == first).unwrap();
    assert!(mine.pending);
    assert_eq!(mine.attachments.len(), 1);
    assert_eq!(mine.attachments[0].name.as_deref(), Some("plan.pdf"));
    assert_eq!(mine.attachments[0].size, Some(size));
    assert!(mine.attachments[0].upload.is_some(), "still uploading");
    let outbox = ada.outbox().await.unwrap();
    let waiting = outbox.iter().find(|e| e.object == first).unwrap();
    let mut named = waiting.waiting_for.clone();
    named.sort();
    let mut expected = vec![plan_id.clone(), shot_id.clone()];
    expected.sort();
    assert_eq!(named, expected, "it waits for both files, the image too");
    // A file a waiting message names cannot be cancelled from under it.
    assert!(ada.cancel_upload(&plan.id).await.is_err());

    // --- Back online ------------------------------------------------------------------------

    proxy.restore();
    live(&ada).await;
    settled(&ada).await;
    assert!(ada.uploads().await.unwrap().is_empty());
    let on_bob = eventually("both messages on Bob's device", || async {
        let shown = messages(&bob, &home).await;
        let first = shown.iter().find(|m| m.id == first && !m.pending)?.clone();
        let second = shown.iter().find(|m| m.id == second && !m.pending)?.clone();
        // The file arrives by sync, with the message.
        (first.attachments.first()?.name.is_some()).then_some((first, second))
    })
    .await;
    let (got, after) = on_bob;
    assert!(
        got.created_at <= after.created_at,
        "the later message kept its place"
    );
    let file = &got.attachments[0];
    assert_eq!(file.id, plan_id);
    assert_eq!(file.name.as_deref(), Some("plan.pdf"));
    assert_eq!(file.size, Some(size));
    assert!(!file.restricted);
    assert!(file.upload.is_none(), "Bob's device uploads nothing");
    // Bob opens both: the attachment and the image in the words.
    assert_eq!(
        bob.read_file(
            &plan_id,
            None,
            scribant_client_core::cache::Rendition::Content,
            0..size
        )
        .await
        .unwrap(),
        plan_bytes
    );
    let shot_size = u64::try_from(shot_bytes.len()).unwrap();
    assert_eq!(
        bob.read_file(
            &shot_id,
            None,
            scribant_client_core::cache::Rendition::Content,
            0..shot_size
        )
        .await
        .unwrap(),
        shot_bytes
    );
    // And saves a plain copy where he chose.
    let saved = w.dir.join("saved-plan.pdf");
    let exported = bob.export_file(&plan_id, None, &saved).await.unwrap();
    assert_eq!(exported.name, "plan.pdf");
    assert_eq!(std::fs::read(&saved).unwrap(), plan_bytes);

    // --- Discarding -------------------------------------------------------------------------

    proxy.cut();
    offline(&ada).await;
    let doodle = ada
        .attach_data("doodle.png", "image/png", vec![1, 2, 3])
        .await
        .unwrap();
    let doodle_id = doodle.attachment.clone().unwrap();
    ada.post_message(
        &home,
        text("Never mind"),
        std::slice::from_ref(&doodle_id),
        false,
    )
    .await
    .unwrap();
    let held = ada
        .outbox()
        .await
        .unwrap()
        .into_iter()
        .find(|e| e.waiting_for == vec![doodle_id.clone()])
        .unwrap();
    ada.discard(&held.id).await.unwrap();
    assert!(
        ada.uploads().await.unwrap().is_empty(),
        "its upload went with it"
    );
    proxy.restore();
    live(&ada).await;
    settled(&ada).await;
    assert!(
        !messages(&ada, &home)
            .await
            .iter()
            .any(|m| m.attachments.iter().any(|a| a.id == doodle_id)),
        "nothing was posted"
    );
}
