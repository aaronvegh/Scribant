//! Drafts, scheduled messages and reminders from the client (spec 8.2, decision 0056): a draft
//! written on one of Ada's devices shows on her other; a message she schedules while offline
//! is sent by the server at its time, with no device of hers online, and shows on both; and a
//! reminder she sets reaches her as a notification.
//!
//! Clients run as the app runs them, against a real server and a real PostgreSQL in Docker,
//! the first device through a proxy, so that it can be taken offline.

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
use scribant_client_core::chat::ConversationView;
use scribant_client_core::live::{LiveQuery, LiveResult};
use scribant_model::ObjectId;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

fn text(words: &str) -> Value {
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": words }] }] })
}

fn from_now(seconds: i64) -> String {
    (OffsetDateTime::now_utc() + time::Duration::seconds(seconds))
        .format(&Rfc3339)
        .unwrap()
}

async fn conversation(account: &Account, id: &str) -> ConversationView {
    let watched = account
        .watch(LiveQuery::Conversation {
            conversation: id.to_owned(),
            newest: None,
            through: None,
        })
        .await
        .unwrap();
    account.unwatch(&watched.id).await.unwrap();
    match watched.result {
        LiveResult::Conversation(view) => view,
        other => panic!("not a conversation: {other:?}"),
    }
}

#[tokio::test]
async fn drafts_follow_ada_and_the_server_sends_what_she_scheduled() {
    let w = world().await;
    let ada_id = w.ada.actor();
    let route = Proxy::start(w.server.addr()).await;
    let laptop_device = Device::new(&w);
    let laptop_client = laptop_device.start();
    let laptop = enrol(&w, &laptop_client, route.addr(), &w.ada_code, ada_id).await;
    // A second code for her phone, issued once the first is used.
    let second_code = scribant_server::secrets::new_code().unwrap();
    w.store
        .issue_enrolment_code(&w.ada, ada_id, &second_code.hash())
        .await
        .unwrap();

    let phone_device = Device::new(&w);
    let phone_client = phone_device.start();
    let phone = enrol(&w, &phone_client, w.server.addr(), &second_code, ada_id).await;
    live(&laptop).await;
    live(&phone).await;
    eventually("Ada's directory", || async {
        laptop.directory().await.unwrap().map(|_| ())
    })
    .await;

    let space = laptop.create_space("Launch", None, false).await.unwrap();
    let channel = ObjectId::generate().to_string();
    laptop
        .act(
            "coldline.chat",
            "channel.create",
            None,
            json!({ "id": channel, "space": space, "name": "general", "kind": "open" }),
        )
        .await
        .unwrap();
    settled(&laptop).await;
    eventually("the channel on the phone", || async {
        phone.object(&channel).await.ok().flatten().map(|_| ())
    })
    .await;

    // A draft on the laptop, saved as Ada types, shows on her phone as she left it.
    for words in ["Pl", "Plans", "Plans for spring"] {
        laptop.save_draft(&channel, text(words), &[]).await.unwrap();
    }
    let draft = conversation(&laptop, &channel).await.draft.unwrap();
    assert_eq!(draft.body, text("Plans for spring"));
    settled(&laptop).await;
    // The phone may show an earlier save first: the first was sent before the later ones
    // replaced it in the outbox. It ends on the last.
    let on_phone = eventually("the last draft on the phone", || async {
        conversation(&phone, &channel)
            .await
            .draft
            .filter(|d| d.body == text("Plans for spring") && !d.pending)
    })
    .await;
    assert_eq!(
        (on_phone.body, on_phone.pending),
        (text("Plans for spring"), false)
    );

    // Offline, the laptop schedules it; it shows scheduled at once.
    route.cut();
    offline(&laptop).await;
    let sent = laptop
        .schedule_message(&channel, text("Plans for spring"), &[], &from_now(4))
        .await
        .unwrap();
    let scheduled = conversation(&laptop, &channel).await.draft.unwrap();
    assert!(scheduled.pending && scheduled.send_at.is_some());
    assert_eq!(scheduled.send_id.as_deref(), Some(sent.as_str()));

    // Back online it reaches the server, which sends it at its time, both devices aside.
    route.restore();
    settled(&laptop).await;
    route.cut();
    offline(&laptop).await;
    let view = eventually("the phone to see the message sent", || async {
        let view = conversation(&phone, &channel).await;
        view.messages.iter().any(|m| m.id == sent).then_some(view)
    })
    .await;
    let message = view.messages.iter().find(|m| m.id == sent).unwrap();
    assert_eq!(message.author, ada_id.to_string());
    assert_eq!(message.body, Some(text("Plans for spring")));
    eventually("the draft to go from the phone", || async {
        conversation(&phone, &channel)
            .await
            .draft
            .is_none()
            .then_some(())
    })
    .await;

    // A reminder set on the phone shows on the message, and then reminds her.
    phone.remind(&sent, Some(&from_now(1))).await.unwrap();
    let shown = conversation(&phone, &channel).await;
    assert!(
        shown
            .messages
            .iter()
            .find(|m| m.id == sent)
            .unwrap()
            .reminder
            .is_some()
    );
    eventually("Ada to be reminded", || async {
        phone
            .notifications()
            .await
            .unwrap()
            .into_iter()
            .any(|n| n.trigger == "reminder" && n.object == sent)
            .then_some(())
    })
    .await;
    eventually("the reminder to go", || async {
        let view = conversation(&phone, &channel).await;
        view.messages
            .iter()
            .find(|m| m.id == sent)
            .is_some_and(|m| m.reminder.is_none())
            .then_some(())
    })
    .await;
    assert!(matches!(
        phone.remind(&sent, Some("next week")).await,
        Err(scribant_client_core::ClientError::NotAllowed(_))
    ));

    // When the laptop is back, it catches up: the message sent, and no draft left.
    route.restore();
    live(&laptop).await;
    eventually("the laptop to catch up", || async {
        let view = conversation(&laptop, &channel).await;
        (view.draft.is_none() && view.messages.iter().any(|m| m.id == sent && !m.pending))
            .then_some(())
    })
    .await;
}
