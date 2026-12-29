//! App actions over a real server (spec 7.3, decision 0053): Ben makes a channel and posts in
//! it through Chat; an action sent again does not run again; refusals come back as results,
//! and malformed requests fail.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use common::{Mode, world};
use scribant_model::{MutationId, ObjectId, builtin};
use scribant_proto::convert;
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

/// What an action came back with: its data, or the refusal's name and words.
#[derive(Debug, PartialEq)]
enum Got {
    Done(Value),
    NotFound,
    Refused(String),
    Other,
}

async fn act(
    apps: &apps::Client,
    id: MutationId,
    app: &str,
    name: &str,
    input: &Value,
) -> Result<Got, capnp::Error> {
    let mut request = apps.act_request();
    request.get().set_id(id.as_uuid().as_bytes());
    request.get().set_app(app);
    request.get().set_name(name);
    request.get().set_input(input.to_string().as_str());
    let reply = request.send().promise.await?;
    let result = reply.get()?.get_result()?;
    Ok(match result.which()? {
        action_result::Done(outcome) => {
            let outcome = outcome?;
            assert!(outcome.get_message()?.is_empty());
            assert!(
                outcome.get_seq() > 0,
                "a done action names the sequence number to wait for"
            );
            Got::Done(serde_json::from_str(outcome.get_data()?.to_str()?).unwrap())
        }
        action_result::NotFound(()) => Got::NotFound,
        action_result::Refused(why) => Got::Refused(why?.to_string()?),
        _ => Got::Other,
    })
}

/// Reads back the newest deep page of `conversation`, with annotations: each object's id and
/// parent, whether older ones remain, and the annotations' kinds.
async fn read_back(
    session: &session::Client,
    conversation: ObjectId,
) -> (Vec<(ObjectId, Option<ObjectId>)>, bool, Vec<String>) {
    let objects = session
        .objects_request()
        .send()
        .promise
        .await
        .unwrap()
        .get()
        .unwrap()
        .get_objects()
        .unwrap();
    let mut request = objects.list_request();
    request.get().set_parent(conversation.as_uuid().as_bytes());
    request.get().set_older(true);
    request.get().set_deep(true);
    request.get().set_with_annotations(true);
    let reply = request.send().promise.await.unwrap();
    let r = reply.get().unwrap();
    let listed = r
        .get_objects()
        .unwrap()
        .iter()
        .map(|o| {
            let id = ObjectId::from_uuid(convert::uuid(o.get_id().unwrap()).unwrap());
            let parent = convert::optional_uuid(o.get_parent().unwrap())
                .unwrap()
                .map(ObjectId::from_uuid);
            (id, parent)
        })
        .collect();
    let kinds = r
        .get_annotations()
        .unwrap()
        .iter()
        .map(|a| a.get_kind().unwrap().to_string().unwrap())
        .collect();
    (listed, r.get_more(), kinds)
}

#[tokio::test]
async fn chat_acts_over_rpc_once_for_each_id() {
    let w = world(Mode::Proxy).await;
    LocalSet::new()
        .run_until(async {
            let c = w.connect().await;
            let ben = c.sign_in(&w).await;
            let apps = apps_of(&ben).await;

            let create = MutationId::generate();
            let input = json!({ "space": w.space.to_string(), "name": "general", "kind": "open" });
            let Got::Done(made) = act(&apps, create, "coldline.chat", "channel.create", &input).await.unwrap() else {
                panic!("the channel was not made");
            };
            let channel: ObjectId = made["channel"]["id"].as_str().unwrap().parse().unwrap();

            // Sent again, it gives the same channel and makes no other.
            let again = act(&apps, create, "coldline.chat", "channel.create", &input).await.unwrap();
            assert_eq!(again, Got::Done(made.clone()));
            let channels = w
                .store
                .children(&w.ben, w.space, false)
                .await
                .unwrap()
                .into_iter()
                .filter(|o| o.type_ref.name == builtin::chat_channel())
                .count();
            assert_eq!(channels, 1);

            // Ben posts; a message where nobody may write, or no such object, is refused.
            let body = json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Hello" }] }] });
            let post = |conversation: String| json!({ "id": ObjectId::generate().to_string(), "conversation": conversation, "body": body });
            assert!(matches!(
                act(&apps, MutationId::generate(), "coldline.chat", "message.post", &post(channel.to_string())).await.unwrap(),
                Got::Done(_)
            ));
            assert_eq!(
                act(&apps, MutationId::generate(), "coldline.chat", "message.post", &post(ObjectId::generate().to_string())).await.unwrap(),
                Got::NotFound
            );
            assert!(matches!(
                act(&apps, MutationId::generate(), "coldline.chat", "nothing", &json!({})).await.unwrap(),
                Got::Refused(_)
            ));
            assert_eq!(
                act(&apps, MutationId::generate(), "coldline.files", "x", &json!({})).await.unwrap(),
                Got::NotFound
            );
            // Ben made the channel, so he owns it and may use `@channel`.
            let mut loud = post(channel.to_string());
            loud["body"]["content"][0]["content"]
                .as_array_mut()
                .unwrap()
                .push(json!({ "type": "mention", "attrs": { "kind": "channel", "id": null, "label": "channel" } }));
            assert!(matches!(
                act(&apps, MutationId::generate(), "coldline.chat", "message.post", &loud).await.unwrap(),
                Got::Done(_)
            ));

            // Ben replies, then reads the channel back: one deep page, its messages with their
            // replies and his reaction, oldest first, and nothing older.
            let Got::Done(posted) = act(&apps, MutationId::generate(), "coldline.chat", "message.post", &post(channel.to_string())).await.unwrap() else {
                panic!("not posted");
            };
            let first: ObjectId = posted["message"]["id"].as_str().unwrap().parse().unwrap();
            let Got::Done(_) = act(&apps, MutationId::generate(), "coldline.chat", "message.post", &post(first.to_string())).await.unwrap() else {
                panic!("no reply");
            };
            let react = json!({ "message": first.to_string(), "emoji": "👍" });
            assert!(matches!(
                act(&apps, MutationId::generate(), "coldline.chat", "message.react", &react).await.unwrap(),
                Got::Done(_)
            ));
            let (listed, more, kinds) = read_back(&ben, channel).await;
            assert!(!more);
            let top: Vec<ObjectId> = listed.iter().filter(|(_, p)| *p == Some(channel)).map(|(id, _)| *id).collect();
            assert_eq!(top.len(), 4, "the notice and three messages");
            assert!(top.windows(2).all(|p| p[0] < p[1]));
            assert!(listed.iter().any(|(_, p)| *p == Some(first)), "the reply came with its message");
            assert!(kinds.iter().any(|k| k == "coldline.chat.reaction"));

            // A malformed id, app or input fails the call.
            let mut request = apps.act_request();
            request.get().set_id(&[1; 3]);
            request.get().set_app("coldline.chat");
            request.get().set_name("channel.join");
            assert!(request.send().promise.await.is_err());
            let mut request = apps.act_request();
            request.get().set_id(MutationId::generate().as_uuid().as_bytes());
            request.get().set_app("Not An App");
            assert!(request.send().promise.await.is_err());
            let mut request = apps.act_request();
            request.get().set_id(MutationId::generate().as_uuid().as_bytes());
            request.get().set_app("coldline.chat");
            request.get().set_input("[1,");
            assert!(request.send().promise.await.is_err());
        })
        .await;
}
