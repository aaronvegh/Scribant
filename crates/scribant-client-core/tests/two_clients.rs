//! Chat from end to end, with two clients (spec 8.2; phase 1 plan, step 13): Ada and Bob, each
//! on their own device, as the app runs them, against a real server and a real PostgreSQL in
//! Docker. What each sees, they see through live queries, as the app's views do.
//!
//! - **A conversation:** both are in #home from their first device; Ada posts there and Bob's
//!   open conversation shows it, unread in his list until he reads it.
//! - **A thread:** Bob replies to Ada's message; her open thread shows it, her conversation counts
//!   it, and she is told.
//! - **A mention:** in a private channel Ada adds him to, Ada mentions Bob; he is told, and his
//!   list counts the mention.
//! - **An access change:** Ada removes Bob from the channel. It leaves his device, with what
//!   others said in it; what he posts is refused, and what is said after never reaches him.
//!   Added back, he sees it all again.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::client::{Device, enrol, eventually, live, named, settled, status};
use common::world;
use scribant_client_core::Account;
use scribant_client_core::chat::{ConversationView, MessageView, ThreadView};
use scribant_client_core::conversations::{ConversationEntry, ConversationList};
use scribant_client_core::live::{LiveQuery, LiveResult};
use scribant_client_core::view::{Change, NotificationView, OutboxStatus, Refusal};
use scribant_model::{ObjectId, PrincipalId};
use serde_json::{Value, json};

const CHAT: &str = "coldline.chat";

fn text(words: &str) -> Value {
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": words }] }] })
}

fn mentioning(who: PrincipalId, name: &str, words: &str) -> Value {
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [
        { "type": "mention", "attrs": { "kind": "user", "id": who.to_string(), "label": name } },
        { "type": "text", "text": words }
    ] }] })
}

/// The text of a message's body, as one string.
fn said(message: &MessageView) -> String {
    fn walk(node: &Value, out: &mut String) {
        if let Some(t) = node.get("text").and_then(Value::as_str) {
            out.push_str(t);
        }
        for child in node
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            walk(child, out);
        }
    }
    let mut out = String::new();
    if let Some(body) = &message.body {
        walk(body, &mut out);
    }
    out
}

/// Watches `query` on `account`, as a view in the app does: it shows the first result, which
/// comes back with the watch, then each change sent after it.
async fn watch(device: &Device, account: &Account, query: LiveQuery) -> String {
    let watched = account.watch(query).await.unwrap();
    device.changes.lock().unwrap().push(Change::Live {
        account: String::new(),
        watch: watched.id.clone(),
        result: watched.result,
    });
    watched.id
}

/// The newest result `device` was sent for `watch`, as the app would show it.
fn newest(device: &Device, watch: &str) -> Option<LiveResult> {
    device
        .changes
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find_map(|c| match c {
            Change::Live {
                watch: w, result, ..
            } if w == watch => Some(result.clone()),
            _ => None,
        })
}

/// The conversation `watch` shows on `device`, once it has been sent at least once.
fn conversation(device: &Device, watch: &str) -> Option<ConversationView> {
    match newest(device, watch)? {
        LiveResult::Conversation(view) => Some(view),
        other => panic!("not a conversation: {other:?}"),
    }
}

fn thread(device: &Device, watch: &str) -> Option<ThreadView> {
    match newest(device, watch)? {
        LiveResult::Thread(view) => Some(*view),
        other => panic!("not a thread: {other:?}"),
    }
}

fn list(device: &Device, watch: &str) -> Option<ConversationList> {
    match newest(device, watch)? {
        LiveResult::Conversations(list) => Some(list),
        other => panic!("not the list: {other:?}"),
    }
}

/// The joined channel `id` in a list, wherever it is.
fn joined(list: &ConversationList, id: &str) -> Option<ConversationEntry> {
    list.starred
        .iter()
        .chain(list.spaces.iter().flat_map(|s| s.channels.iter()))
        .find(|c| c.id == id)
        .cloned()
}

/// Whether `list` shows `id` anywhere at all, joined or not.
fn anywhere(list: &ConversationList, id: &str) -> bool {
    joined(list, id).is_some()
        || list
            .direct
            .iter()
            .chain(list.others.iter())
            .any(|c| c.id == id)
}

/// The alerts `device` raised, newest last.
fn alerts(device: &Device) -> Vec<NotificationView> {
    device
        .changes
        .lock()
        .unwrap()
        .iter()
        .filter_map(|c| match c {
            Change::Notified { latest, .. } => Some(latest.clone()),
            _ => None,
        })
        .collect()
}

/// Waits until `behind` has caught up with everything `ahead` has done.
async fn caught_up(behind: &Account, ahead: &Account) {
    settled(ahead).await;
    let cursor = status(ahead).await.cursor;
    eventually("the other device to catch up", || async {
        (status(behind).await.cursor >= cursor).then_some(())
    })
    .await;
}

#[tokio::test]
async fn two_people_talk_reply_mention_and_lose_access() {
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
    let ada_list = watch(&ada_device, &ada, LiveQuery::Conversations).await;
    let bob_list = watch(&bob_device, &bob, LiveQuery::Conversations).await;

    // --- A conversation ---------------------------------------------------------------------

    // Both are in #home from their first device, without asking (decision 0061).
    let home = eventually("the org's home", || async {
        bob.directory().await.unwrap()?.home
    })
    .await
    .channel;
    for (device, watch) in [(&ada_device, &ada_list), (&bob_device, &bob_list)] {
        let entry = eventually("#home in the list", || async {
            list(device, watch).and_then(|l| joined(&l, &home))
        })
        .await;
        assert_eq!(entry.name.as_deref(), Some("home"));
        assert_eq!(entry.space_name.as_deref(), Some("Acme"));
        assert!(entry.joined);
    }

    // Bob has #home open; Ada says good morning, and it appears.
    let bob_home = watch(
        &bob_device,
        &bob,
        LiveQuery::Conversation {
            conversation: home.clone(),
            newest: None,
            through: None,
        },
    )
    .await;
    let morning = ada
        .post_message(&home, text("Good morning"), &[], false)
        .await
        .unwrap();
    // On her own device at once, still pending.
    let mine = ada
        .watch(LiveQuery::Conversation {
            conversation: home.clone(),
            newest: None,
            through: None,
        })
        .await
        .unwrap();
    let LiveResult::Conversation(at_once) = &mine.result else {
        panic!("not a conversation");
    };
    assert!(at_once.messages.iter().any(|m| m.id == morning));
    let ada_home = mine.id;
    let shown = eventually("Ada's message on Bob's device", || async {
        conversation(&bob_device, &bob_home)?
            .messages
            .into_iter()
            .find(|m| m.id == morning && !m.pending)
    })
    .await;
    assert_eq!(shown.author, ada_id.to_string());
    assert_eq!(said(&shown), "Good morning");
    // Unread in his list, until he reads it.
    eventually("one unread for Bob", || async {
        list(&bob_device, &bob_list)
            .and_then(|l| joined(&l, &home))
            .filter(|c| c.unread == 1 && c.mentions == 0)
    })
    .await;
    bob.mark_read(&home, &morning).await.unwrap();
    eventually("nothing unread for Bob", || async {
        list(&bob_device, &bob_list)
            .and_then(|l| joined(&l, &home))
            .filter(|c| c.unread == 0 && !c.pending)
    })
    .await;

    // --- A thread ---------------------------------------------------------------------------

    // Ada opens her message's thread; Bob replies in it.
    let ada_thread = watch(
        &ada_device,
        &ada,
        LiveQuery::Thread {
            message: morning.clone(),
        },
    )
    .await;
    let reply = bob
        .post_message(&morning, text("Morning! The build is green"), &[], false)
        .await
        .unwrap();
    let in_thread = eventually("Bob's reply in Ada's thread", || async {
        let view = thread(&ada_device, &ada_thread)?;
        let root = view.root.filter(|r| r.id == morning && r.replies == 1)?;
        view.replies
            .into_iter()
            .find(|m| m.id == reply && !m.pending)
            .map(|m| (root, m))
    })
    .await;
    assert_eq!(in_thread.1.author, bob_id.to_string());
    assert_eq!(in_thread.1.parent, morning);
    assert_eq!(said(&in_thread.1), "Morning! The build is green");
    // Her conversation counts it, and does not show the reply itself.
    eventually("the reply counted in #home", || async {
        let view = conversation(&ada_device, &ada_home)?;
        assert!(view.messages.iter().all(|m| m.id != reply));
        view.messages
            .into_iter()
            .find(|m| m.id == morning && m.replies == 1 && m.last_reply_at.is_some())
    })
    .await;
    // She started the thread, so she is told.
    eventually("Ada told of the reply", || async {
        alerts(&ada_device)
            .into_iter()
            .find(|n| n.trigger == "reply" && n.actor.as_deref() == Some(&bob_id.to_string()))
    })
    .await;

    // --- A mention --------------------------------------------------------------------------

    // Ada makes an open space from Chat, and a private channel in it, and adds Bob.
    let space = ada.create_space("Launch", None, false).await.unwrap();
    let plans = ObjectId::generate().to_string();
    ada.act(
        CHAT,
        "channel.create",
        None,
        json!({ "id": plans, "space": space, "name": "launch-plans", "kind": "private" }),
    )
    .await
    .unwrap();
    settled(&ada).await;
    // Before he is added, Bob sees the open space but not the private channel.
    caught_up(&bob, &ada).await;
    // The directory names it; the device keeps only what it needs (decision 0184).
    assert!(named(&bob, &space).await, "an open space");
    assert!(bob.object(&plans).await.unwrap().is_none());
    assert!(!anywhere(&list(&bob_device, &bob_list).unwrap(), &plans));
    ada.act(
        CHAT,
        "channel.add",
        Some(&plans),
        json!({ "channel": plans, "principal": bob_id.to_string() }),
    )
    .await
    .unwrap();
    let entry = eventually("the private channel in Bob's list", || async {
        list(&bob_device, &bob_list).and_then(|l| joined(&l, &plans))
    })
    .await;
    assert_eq!(entry.kind, "private");
    assert_eq!(entry.space_name.as_deref(), Some("Launch"));

    // Ada mentions him: he is told, and his list counts the mention.
    let bob_plans = watch(
        &bob_device,
        &bob,
        LiveQuery::Conversation {
            conversation: plans.clone(),
            newest: None,
            through: None,
        },
    )
    .await;
    let ask = ada
        .post_message(
            &plans,
            mentioning(bob_id, "Bob", " can you check the dates?"),
            &[],
            false,
        )
        .await
        .unwrap();
    let told = eventually("Bob told of the mention", || async {
        alerts(&bob_device)
            .into_iter()
            .find(|n| n.trigger == "mention" && n.object == ask)
    })
    .await;
    assert_eq!(told.actor.as_deref(), Some(ada_id.to_string().as_str()));
    eventually("the mention in Bob's list", || async {
        list(&bob_device, &bob_list)
            .and_then(|l| joined(&l, &plans))
            .filter(|c| c.unread == 1 && c.mentions == 1)
    })
    .await;
    eventually("the mention in Bob's open channel", || async {
        conversation(&bob_device, &bob_plans)?
            .messages
            .into_iter()
            .find(|m| m.id == ask && !m.pending)
    })
    .await;
    let answer = bob
        .post_message(&plans, text("Dates look right"), &[], false)
        .await
        .unwrap();
    settled(&bob).await;

    // --- An access change -------------------------------------------------------------------

    // Ada removes Bob. The channel leaves his device, with what was said in it.
    ada.act(
        CHAT,
        "channel.remove",
        Some(&plans),
        json!({ "channel": plans, "principal": bob_id.to_string() }),
    )
    .await
    .unwrap();
    settled(&ada).await;
    eventually("the channel gone from Bob's list", || async {
        list(&bob_device, &bob_list)
            .filter(|l| !anywhere(l, &plans))
            .map(|_| ())
    })
    .await;
    // What others said there leaves his device. What he wrote himself he still owns, and may
    // view (decision 0062), but the device keeps only what its screens need, and none offers
    // the channel any more: it lets the channel go, and his message with it (decision 0184).
    eventually("the channel's messages gone from Bob's device", || async {
        conversation(&bob_device, &bob_plans)
            .filter(|v| v.messages.is_empty())
            .map(|_| ())
    })
    .await;
    for gone in [&plans, &ask, &answer] {
        assert!(bob.object(gone).await.unwrap().is_none(), "{gone} left");
    }

    // What he posts there now is refused, and nobody sees it.
    let refused = bob
        .post_message(&plans, text("Still here?"), &[], false)
        .await
        .unwrap();
    let entry = eventually("Bob's post refused", || async {
        bob.outbox()
            .await
            .unwrap()
            .into_iter()
            .find(|e| e.object == refused && e.status == OutboxStatus::Refused)
    })
    .await;
    // Refused as not found: nothing is said about a channel he cannot see.
    assert_eq!(entry.refusal, Some(Refusal::NotFound));
    assert!(ada.object(&refused).await.unwrap().is_none());
    bob.discard(&entry.id).await.unwrap();

    // What Ada says there now never reaches him, though everything else does.
    let secret = ada
        .post_message(&plans, text("Between us: the date moves"), &[], false)
        .await
        .unwrap();
    let elsewhere = ada
        .post_message(&home, text("Lunch at noon"), &[], false)
        .await
        .unwrap();
    caught_up(&bob, &ada).await;
    eventually("the message in #home on Bob's device", || async {
        conversation(&bob_device, &bob_home)?
            .messages
            .into_iter()
            .find(|m| m.id == elsewhere)
    })
    .await;
    assert!(bob.object(&secret).await.unwrap().is_none());
    assert!(
        alerts(&bob_device).iter().all(|n| n.object != secret),
        "nothing told of it"
    );

    // Added back, he sees the channel again, with all that was said, the part he missed too.
    ada.act(
        CHAT,
        "channel.add",
        Some(&plans),
        json!({ "channel": plans, "principal": bob_id.to_string() }),
    )
    .await
    .unwrap();
    let back = eventually("the channel back in Bob's view", || async {
        let view = conversation(&bob_device, &bob_plans)?;
        let ids: Vec<&str> = view.messages.iter().map(|m| m.id.as_str()).collect();
        [&ask, &answer, &secret]
            .iter()
            .all(|id| ids.contains(&id.as_str()))
            .then_some(view)
    })
    .await;
    assert!(back.messages.iter().all(|m| m.id != refused));
    eventually("the channel back in Bob's list", || async {
        list(&bob_device, &bob_list).and_then(|l| joined(&l, &plans))
    })
    .await;
}
