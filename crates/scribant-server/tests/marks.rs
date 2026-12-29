//! What a person marks for themselves, over a real server (spec 8.1, 8.2): Ben stars a
//! conversation, marks how far he has read it, and saves a message, each his own annotation;
//! and Chat refuses what does not fit.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use common::{Mode, World, world};
use scribant_model::{Annotation, MutationId, ObjectId, builtin};
use scribant_proto::scribant_capnp::{action_result, apps, session};
use serde_json::{Value, json};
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

/// The annotations of `kind` on `object` that `who` can see.
async fn held(
    w: &World,
    who: &scribant_store::PermissionContext,
    object: ObjectId,
    kind: &scribant_model::TypeName,
) -> Vec<Annotation> {
    w.store
        .annotations(who, object)
        .await
        .unwrap()
        .into_iter()
        .filter(|a| a.kind == *kind)
        .collect()
}

#[tokio::test]
async fn ben_stars_reads_and_saves_for_himself() {
    let w = world(Mode::Proxy).await;
    LocalSet::new()
        .run_until(async {
            let c = w.connect().await;
            let ben = c.sign_in(&w).await;
            let apps = apps_of(&ben).await;
            let made = chat(&apps, "channel.create", &json!({ "space": w.space.to_string(), "name": "general", "kind": "open" })).await.unwrap();
            let channel: ObjectId = made["channel"]["id"].as_str().unwrap().parse().unwrap();
            let mut posted = Vec::new();
            for words in ["one", "two"] {
                let id = ObjectId::generate();
                chat(&apps, "message.post", &json!({ "id": id.to_string(), "conversation": channel.to_string(), "body": text(words) })).await.unwrap();
                posted.push(id);
            }
            let reply = ObjectId::generate();
            chat(&apps, "message.post", &json!({ "id": reply.to_string(), "conversation": posted[0].to_string(), "body": text("in a thread") })).await.unwrap();
            let on = |id: ObjectId| json!({ "conversation": channel.to_string(), "through": id.to_string() });

            // Starred, then not.
            chat(&apps, "conversation.star", &json!({ "conversation": channel.to_string() })).await.unwrap();
            assert_eq!(held(&w, &w.ben, channel, &builtin::chat_starred()).await.len(), 1);
            chat(&apps, "conversation.unstar", &json!({ "conversation": channel.to_string() })).await.unwrap();
            assert!(held(&w, &w.ben, channel, &builtin::chat_starred()).await.is_empty());

            // Read through the second message, then back to the first: it moves either way.
            chat(&apps, "conversation.read", &on(posted[1])).await.unwrap();
            chat(&apps, "conversation.read", &on(posted[0])).await.unwrap();
            let read = held(&w, &w.ben, channel, &builtin::chat_read()).await;
            assert_eq!(read.len(), 1);
            assert_eq!(read[0].value["through"], json!(posted[0].to_string()));
            assert!(read[0].value["at"].is_string());

            // Saved, and unsaved; a reply may be saved too.
            for message in [posted[1], reply] {
                chat(&apps, "message.save", &json!({ "message": message.to_string() })).await.unwrap();
                assert_eq!(held(&w, &w.ben, message, &builtin::chat_saved()).await.len(), 1);
            }
            chat(&apps, "message.unsave", &json!({ "message": reply.to_string() })).await.unwrap();
            assert!(held(&w, &w.ben, reply, &builtin::chat_saved()).await.is_empty());

            // What does not fit is refused.
            let refusals = [
                ("conversation.star", json!({ "conversation": posted[0].to_string() })),
                ("conversation.read", on(reply)),
                ("conversation.read", on(channel)),
                ("conversation.read", json!({ "conversation": channel.to_string() })),
                ("message.save", json!({ "message": channel.to_string() })),
                ("message.save", json!({ "message": ObjectId::generate().to_string() })),
            ];
            for (name, input) in refusals {
                assert!(chat(&apps, name, &input).await.is_err(), "{name} {input}");
            }
        })
        .await;
}
