//! Drafts, scheduled messages and reminders over a real server (spec 8.2, decision 0056):
//! Ben schedules a message and the server posts it at its time, with nobody's device needed,
//! and drops the draft; he is reminded of a message; a message that can no longer be posted
//! when its time comes stays a draft and he is told; and what cannot be scheduled is refused.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::time::Duration;

use common::{Mode, World, world};
use scribant_model::{Annotation, MutationId, ObjectId, builtin};
use scribant_proto::scribant_capnp::{action_result, apps, session};
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::task::LocalSet;

async fn apps_of(session: &session::Client) -> apps::Client {
    session
        .apps_request()
        .send()
        .promise
        .await
        .unwrap()
        .get()
        .unwrap()
        .get_apps()
        .unwrap()
}

/// Asks Chat to act: its data, or why it refused.
async fn chat(apps: &apps::Client, name: &str, input: &Value) -> Result<Value, String> {
    let mut request = apps.act_request();
    request
        .get()
        .set_id(MutationId::generate().as_uuid().as_bytes());
    request.get().set_app(builtin::CHAT_APP);
    request.get().set_name(name);
    request.get().set_input(input.to_string().as_str());
    let reply = request.send().promise.await.unwrap();
    let result = reply.get().unwrap().get_result().unwrap();
    match result.which().unwrap() {
        action_result::Done(outcome) => Ok(serde_json::from_str(
            outcome.unwrap().get_data().unwrap().to_str().unwrap(),
        )
        .unwrap()),
        action_result::Refused(why) => Err(why.unwrap().to_string().unwrap()),
        _ => Err("something else".into()),
    }
}

fn text(words: &str) -> Value {
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": words }] }] })
}

fn from_now(seconds: i64) -> String {
    (OffsetDateTime::now_utc() + time::Duration::seconds(seconds))
        .format(&Rfc3339)
        .unwrap()
}

/// Waits until `check` gives something, or fails after 20 seconds.
async fn eventually<T, F, Fut>(what: &str, mut check: F) -> T
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Option<T>>,
{
    for _ in 0..100 {
        if let Some(found) = check().await {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    panic!("timed out waiting for {what}");
}

/// Ben's annotations on `object` of `kind`.
async fn bens(w: &World, object: ObjectId, kind: &scribant_model::TypeName) -> Vec<Annotation> {
    w.store
        .annotations(&w.ben, object)
        .await
        .unwrap()
        .into_iter()
        .filter(|a| a.kind == *kind)
        .collect()
}

/// The triggers of Ben's notifications about `object`.
async fn told(w: &World, object: ObjectId) -> Vec<String> {
    bens(w, object, &builtin::notification())
        .await
        .iter()
        .map(|a| a.value["trigger"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn the_server_sends_scheduled_messages_and_reminds_when_their_time_comes() {
    let w = world(Mode::Proxy).await;
    LocalSet::new()
        .run_until(async {
            let c = w.connect().await;
            let ben = c.sign_in(&w).await;
            let apps = apps_of(&ben).await;
            let made = chat(&apps, "channel.create", &json!({ "space": w.space.to_string(), "name": "general", "kind": "open" })).await.unwrap();
            let channel: ObjectId = made["channel"]["id"].as_str().unwrap().parse().unwrap();
            let draft = builtin::chat_draft();

            // A draft, kept for Ben alone.
            chat(&apps, "draft.save", &json!({ "on": channel.to_string(), "body": text("thinking") })).await.unwrap();
            let kept = bens(&w, channel, &draft).await;
            assert_eq!(kept.len(), 1);
            assert!(!kept[0].shared);
            assert!(kept[0].value.get("send_at").is_none());

            // Scheduled: posted at its time as the message Ben's device chose, and the draft
            // dropped.
            let id = ObjectId::generate();
            chat(&apps, "draft.save", &json!({ "on": channel.to_string(), "body": text("on time"), "send_at": from_now(2), "send_id": id.to_string() })).await.unwrap();
            assert!(w.store.get(&w.ben, id).await.is_err(), "not before its time");
            let sent = eventually("the scheduled message", || async { w.store.get(&w.ben, id).await.ok() }).await;
            assert_eq!(sent.parent, Some(channel));
            assert_eq!(sent.created_by, w.ben.actor());
            assert_eq!(sent.body["body"], text("on time"));
            eventually("the draft to go", || async { bens(&w, channel, &draft).await.is_empty().then_some(()) }).await;

            // A reminder: Ben is told of the message, and the reminder goes.
            chat(&apps, "reminder.set", &json!({ "message": id.to_string(), "at": from_now(1) })).await.unwrap();
            assert_eq!(bens(&w, id, &builtin::chat_reminder()).await.len(), 1);
            eventually("the reminder", || async { told(&w, id).await.contains(&"reminder".to_owned()).then_some(()) }).await;
            eventually("the reminder to go", || async { bens(&w, id, &builtin::chat_reminder()).await.is_empty().then_some(()) }).await;

            // Scheduled in a thread, then the channel is archived before its time: it stays a
            // draft, no longer scheduled, and Ben is told.
            let reply = ObjectId::generate();
            chat(&apps, "draft.save", &json!({ "on": id.to_string(), "body": text("too late"), "send_at": from_now(2), "send_id": reply.to_string() })).await.unwrap();
            let version = w.store.get(&w.ben, channel).await.unwrap().version;
            chat(&apps, "channel.archive", &json!({ "channel": channel.to_string(), "base": version })).await.unwrap();
            eventually("Ben to be told", || async { told(&w, id).await.contains(&"not_sent".to_owned()).then_some(()) }).await;
            assert!(w.store.get(&w.ben, reply).await.is_err(), "never posted");
            let left = bens(&w, id, &draft).await;
            assert_eq!(left.len(), 1);
            assert_eq!(left[0].value["body"], text("too late"));
            assert!(left[0].value.get("send_at").is_none());

            // What cannot be scheduled is refused at once.
            let other = chat(&apps, "channel.create", &json!({ "space": w.space.to_string(), "name": "random", "kind": "open" })).await.unwrap();
            let other: ObjectId = other["channel"]["id"].as_str().unwrap().parse().unwrap();
            let schedule = |on: ObjectId, at: String| json!({ "on": on.to_string(), "body": text("x"), "send_at": at, "send_id": ObjectId::generate().to_string() });
            for (input, why) in [
                (schedule(other, from_now(400 * 24 * 3600)), "a year"),
                (schedule(other, "tomorrow".into()), "date and time"),
                (schedule(channel, from_now(60)), "archived"),
                (json!({ "on": other.to_string(), "body": text("x"), "send_at": from_now(60) }), "send_id"),
            ] {
                let refused = chat(&apps, "draft.save", &input).await.unwrap_err();
                assert!(refused.contains(why), "{refused} should say {why}");
            }
            let posted = chat(&apps, "message.post", &json!({ "id": ObjectId::generate().to_string(), "conversation": other.to_string(), "body": text("hi") })).await.unwrap();
            let message: ObjectId = posted["message"]["id"].as_str().unwrap().parse().unwrap();
            let reply_to_reply = chat(&apps, "message.post", &json!({ "id": ObjectId::generate().to_string(), "conversation": message.to_string(), "body": text("re") })).await.unwrap();
            let in_thread = reply_to_reply["message"]["id"].as_str().unwrap();
            assert!(chat(&apps, "draft.save", &json!({ "on": in_thread, "body": text("x") })).await.unwrap_err().contains("one level"));
            assert!(chat(&apps, "reminder.set", &json!({ "message": other.to_string(), "at": from_now(60) })).await.unwrap_err().contains("on a message"));
        })
        .await;
}
