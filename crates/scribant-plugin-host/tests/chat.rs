//! The Chat app, end to end (Phase 1 step 13, decisions 0052 and 0053): its actions through the
//! plugin host, against a real store, as several people, with the notifications each causes.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::collections::BTreeSet;
use std::sync::Arc;

use common::{CreateTestOrg as _, TestPresence, TestSealer};
use scribant_chat::Chat;
use scribant_model::{MutationId, Namespace, ObjectId, PrincipalId, RoleName, builtin};
use scribant_plugin_host::PluginHost;
use scribant_sdk::{Action, Error, Result, Value, json};
use scribant_store::{PermissionContext, Store};

struct Org {
    store: Store,
    host: PluginHost,
    presence: Arc<TestPresence>,
    chat: Namespace,
    ada: PermissionContext,
    bob: PermissionContext,
    cy: PermissionContext,
    dee: PermissionContext,
    space: ObjectId,
}

fn role(name: &str) -> RoleName {
    name.parse().unwrap()
}

/// An org with Ada, its Owner, who made a restricted space and manages it; Bob and Cy, Contributors in the space; and
/// Dee, a Viewer of it. Chat is registered as the server registers it.
async fn org() -> Org {
    let (store, _) = common::store().await;
    let created = store
        .create_test_org("acme.example", "Acme", "Ada")
        .await
        .unwrap();
    let ada = PermissionContext::new(created.org, created.owner);
    // Restricted, so that only the grants below reach it: an open space would also give All
    // Members Contributor (decision 0061).
    let mut new = scribant_store::NewObject::new(
        builtin::space(),
        created.root.id,
        json!({ "name": "Engineering" }),
    );
    new.inherits = false;
    let space = store.create(&ada, new).await.unwrap();
    // Ada manages the space she made, as a space's Managers do (spec 8.2).
    store
        .grant(
            &ada,
            space.id,
            ada.actor(),
            &role("coldline.manager"),
            None,
            None,
        )
        .await
        .unwrap();
    let mut people = Vec::new();
    for (name, granted) in [
        ("Bob", "coldline.contributor"),
        ("Cy", "coldline.contributor"),
        ("Dee", "coldline.viewer"),
    ] {
        let id = store.create_user(&ada, name).await.unwrap();
        store
            .grant(&ada, space.id, id, &role(granted), None, None)
            .await
            .unwrap();
        people.push(PermissionContext::new(created.org, id));
    }
    let presence = Arc::new(TestPresence::default());
    let mut host = PluginHost::new(
        store.clone(),
        Arc::new(TestSealer::new()),
        Arc::clone(&presence) as Arc<dyn scribant_plugin_host::Presence>,
    );
    let chat = host.register_builtin(Arc::new(Chat)).unwrap();
    let [bob, cy, dee] = people.try_into().unwrap();
    Org {
        store,
        host,
        presence,
        chat,
        ada,
        bob,
        cy,
        dee,
        space: space.id,
    }
}

/// A body of one paragraph: text, then mentions of `kind`s (`here`, `channel`, or a user's id).
fn body(text: &str, mentions: &[&str]) -> Value {
    let mut inline = vec![json!({ "type": "text", "text": text })];
    for m in mentions {
        let attrs = match *m {
            "here" | "channel" => json!({ "kind": m, "id": null, "label": m }),
            id => json!({ "kind": "user", "id": id, "label": "someone" }),
        };
        inline.push(json!({ "type": "text", "text": " " }));
        inline.push(json!({ "type": "mention", "attrs": attrs }));
    }
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": inline }] })
}

fn id_of(v: &Value) -> ObjectId {
    v["id"].as_str().unwrap().parse().unwrap()
}

impl Org {
    async fn act(&self, who: &PermissionContext, name: &str, input: Value) -> Result<Value> {
        self.act_as(who, MutationId::generate(), name, input).await
    }

    async fn act_as(
        &self,
        who: &PermissionContext,
        id: MutationId,
        name: &str,
        input: Value,
    ) -> Result<Value> {
        let action = Action {
            name: name.into(),
            target: None,
            input,
        };
        let outcome = self.host.act_once(who, id, &self.chat, &action).await?;
        Ok(outcome.data.unwrap_or(Value::Null))
    }

    async fn ok(&self, who: &PermissionContext, name: &str, input: Value) -> Value {
        self.act(who, name, input)
            .await
            .unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    async fn channel(&self, who: &PermissionContext, kind: &str) -> ObjectId {
        id_of(
            &self
                .ok(
                    who,
                    "channel.create",
                    json!({ "space": self.space.to_string(), "name": kind, "kind": kind }),
                )
                .await["channel"],
        )
    }

    async fn post(
        &self,
        who: &PermissionContext,
        conversation: ObjectId,
        body: Value,
    ) -> Result<ObjectId> {
        let posted = self
            .act(
                who,
                "message.post",
                json!({
                    "id": ObjectId::generate().to_string(),
                    "conversation": conversation.to_string(),
                    "body": body,
                }),
            )
            .await?;
        Ok(id_of(&posted["message"]))
    }

    /// The reasons `who` was notified about `object`.
    async fn told(&self, who: &PermissionContext, object: ObjectId) -> Vec<String> {
        self.store
            .annotations(who, object)
            .await
            .unwrap()
            .into_iter()
            .filter(|a| a.kind == builtin::notification() && a.holder == Some(who.actor()))
            .map(|a| a.value["trigger"].as_str().unwrap().to_owned())
            .collect()
    }

    /// The notices in a conversation, with whom each is about, oldest first.
    async fn notices(&self, conversation: ObjectId) -> Vec<(String, Option<PrincipalId>)> {
        self.store
            .children(&self.ada, conversation, false)
            .await
            .unwrap()
            .into_iter()
            .filter_map(|m| {
                let notice = m.body.get("notice")?.as_str()?.to_owned();
                let subject = m
                    .body
                    .get("notice_subject")
                    .and_then(Value::as_str)
                    .map(|s| s.parse().unwrap());
                Some((notice, subject))
            })
            .collect()
    }

    async fn members(&self, channel: ObjectId) -> BTreeSet<PrincipalId> {
        self.store
            .annotations(&self.ada, channel)
            .await
            .unwrap()
            .into_iter()
            .filter(|a| a.kind.as_str() == "coldline.chat.membership")
            .filter_map(|a| a.holder)
            .collect()
    }

    async fn version(&self, id: ObjectId) -> u64 {
        self.store.get(&self.ada, id).await.unwrap().version
    }
}

#[tokio::test]
async fn channels_of_each_kind_with_joining_and_notices() {
    let o = org().await;
    let open = o.channel(&o.ada, "open").await;
    let private = o.channel(&o.ada, "private").await;
    let news = o.channel(&o.ada, "announcement").await;

    // Each kind takes its access from the space as decision 0052 says, and its creator joins.
    let get = |id| o.store.get(&o.ada, id);
    let (open_o, private_o, news_o) = (
        get(open).await.unwrap(),
        get(private).await.unwrap(),
        get(news).await.unwrap(),
    );
    assert!(open_o.inherits && !open_o.inherits_capped);
    assert!(!private_o.inherits);
    assert!(news_o.inherits && news_o.inherits_capped);
    assert_eq!(o.members(open).await, BTreeSet::from([o.ada.actor()]));
    assert_eq!(o.notices(open).await, [("created".to_owned(), None)]);

    // Bob joins and leaves the open channel; each is told in a notice, once.
    o.ok(
        &o.bob,
        "channel.join",
        json!({ "channel": open.to_string() }),
    )
    .await;
    o.ok(
        &o.bob,
        "channel.join",
        json!({ "channel": open.to_string() }),
    )
    .await;
    assert!(o.members(open).await.contains(&o.bob.actor()));
    o.ok(
        &o.bob,
        "channel.leave",
        json!({ "channel": open.to_string() }),
    )
    .await;
    assert!(!o.members(open).await.contains(&o.bob.actor()));
    let bob = Some(o.bob.actor());
    assert_eq!(
        o.notices(open).await,
        [
            ("created".to_owned(), None),
            ("joined".to_owned(), bob),
            ("left".to_owned(), bob),
        ]
    );

    // Bob cannot see the private channel, so cannot join it.
    assert_eq!(
        o.act(
            &o.bob,
            "channel.join",
            json!({ "channel": private.to_string() })
        )
        .await,
        Err(Error::NotFound)
    );

    // In the announcement channel, Bob, a Contributor of the space, reads, reacts and replies,
    // but does not post or pin. Ada, who owns it, posts.
    let notice = o
        .post(&o.ada, news, body("Offsite on Friday", &[]))
        .await
        .unwrap();
    assert!(matches!(
        o.post(&o.bob, news, body("Can I come?", &[])).await,
        Err(Error::Denied { .. })
    ));
    o.post(&o.bob, notice, body("Count me in", &[]))
        .await
        .unwrap();
    o.ok(
        &o.bob,
        "message.react",
        json!({ "message": notice.to_string(), "emoji": "🎉" }),
    )
    .await;
    assert!(matches!(
        o.act(
            &o.bob,
            "message.pin",
            json!({ "message": notice.to_string() })
        )
        .await,
        Err(Error::Denied { .. })
    ));
    o.ok(
        &o.ada,
        "message.pin",
        json!({ "message": notice.to_string() }),
    )
    .await;
    let kinds: Vec<String> = o
        .store
        .annotations(&o.dee, notice)
        .await
        .unwrap()
        .into_iter()
        .map(|a| a.kind.to_string())
        .collect();
    assert!(kinds.contains(&"coldline.chat.reaction".to_owned()));
    assert!(kinds.contains(&"coldline.chat.pin".to_owned()));

    // The kind is fixed; renaming and a new topic are told in notices.
    assert!(matches!(
        o.act(
            &o.ada,
            "channel.update",
            json!({ "channel": open.to_string(), "base": o.version(open).await, "kind": "private" }),
        )
        .await,
        Err(Error::Refused(_))
    ));
    o.ok(
        &o.ada,
        "channel.update",
        json!({ "channel": open.to_string(), "base": o.version(open).await, "name": "general", "topic": "Anything" }),
    )
    .await;
    let notices: Vec<String> = o.notices(open).await.into_iter().map(|(n, _)| n).collect();
    assert_eq!(notices[3..], ["renamed", "topic"]);
    assert_eq!(get(open).await.unwrap().body["name"], "general");

    // Nothing Chat makes can be made around it, through the generic API.
    let around = o
        .store
        .create(
            &o.ada,
            scribant_store::NewObject::new(builtin::chat_message(), open, json!({})),
        )
        .await;
    assert!(matches!(
        around,
        Err(scribant_store::StoreError::AppOwned { .. })
    ));
}

/// A space's channels have different names, whatever their case, when made or renamed
/// (POL-4). A private channel someone cannot see does not stop them, so nothing of it is told.
#[tokio::test]
async fn a_space_names_each_channel_once() {
    let o = org().await;
    let open = o.channel(&o.ada, "open").await;
    for (who, name) in [(&o.ada, "Open"), (&o.bob, " OPEN ")] {
        let refused = o
            .act(
                who,
                "channel.create",
                json!({ "space": o.space.to_string(), "name": name, "kind": "private" }),
            )
            .await;
        assert!(
            matches!(&refused, Err(Error::Refused(why)) if why.contains('#')),
            "{name}: {refused:?}"
        );
    }

    // Bob cannot see Ada's private #plans, so he may make his own.
    o.channel(&o.ada, "private").await;
    let plans = id_of(
        &o.ok(
            &o.ada,
            "channel.create",
            json!({ "space": o.space.to_string(), "name": "plans", "kind": "private" }),
        )
        .await["channel"],
    );
    o.ok(
        &o.bob,
        "channel.create",
        json!({ "space": o.space.to_string(), "name": "plans", "kind": "open" }),
    )
    .await;

    // Renaming to a name taken is refused; changing only its case is not.
    let o = &o;
    let rename = |channel: ObjectId, name: &'static str| async move {
        o.act(
            &o.ada,
            "channel.update",
            json!({ "channel": channel.to_string(), "base": o.version(channel).await, "name": name }),
        )
        .await
    };
    assert!(matches!(
        rename(plans, "private").await,
        Err(Error::Refused(_))
    ));
    assert!(rename(open, "OPEN").await.is_ok());

    // Another space may use the same name.
    let other = o
        .store
        .create(
            &o.ada,
            scribant_store::NewObject::new(
                builtin::space(),
                o.store.root(&o.ada).await.unwrap().id,
                json!({ "name": "Design" }),
            ),
        )
        .await
        .unwrap();
    o.ok(
        &o.ada,
        "channel.create",
        json!({ "space": other.id.to_string(), "name": "open", "kind": "open" }),
    )
    .await;
}

#[tokio::test]
async fn private_channels_add_and_remove_people_by_grants() {
    let o = org().await;
    let private = o.channel(&o.ada, "private").await;
    let input = |who: &PermissionContext| json!({ "channel": private.to_string(), "principal": who.actor().to_string() });

    // Adding Bob grants him a place, tells him, and says so in the channel.
    o.ok(&o.ada, "channel.add", input(&o.bob)).await;
    assert_eq!(o.told(&o.bob, private).await, ["share"]);
    o.post(&o.bob, private, body("Thanks", &[])).await.unwrap();
    assert_eq!(
        o.notices(private).await,
        [
            ("created".to_owned(), None),
            ("added".to_owned(), Some(o.bob.actor())),
        ]
    );

    // Bob, a Contributor, may not add others; open channels take no one this way.
    assert!(matches!(
        o.act(&o.bob, "channel.add", input(&o.cy)).await,
        Err(Error::Denied { .. })
    ));
    let open = o.channel(&o.ada, "open").await;
    assert!(matches!(
        o.act(
            &o.ada,
            "channel.add",
            json!({ "channel": open.to_string(), "principal": o.cy.actor().to_string() }),
        )
        .await,
        Err(Error::Refused(_))
    ));

    // Removing him revokes the grant: the channel is gone for him.
    o.ok(&o.ada, "channel.remove", input(&o.bob)).await;
    assert!(o.store.get(&o.bob, private).await.is_err());
    assert_eq!(
        o.act(&o.ada, "channel.remove", input(&o.bob)).await,
        Err(Error::NotFound)
    );
}

/// Decision 0062: in a private channel, being added is being in it, and leaving gives up the
/// place, until someone who manages it adds them back. Someone in it through a group cannot
/// leave alone. Removing someone also takes them out of its members.
#[tokio::test]
async fn leaving_a_private_channel_gives_up_the_place() {
    let o = org().await;
    let private = o.channel(&o.ada, "private").await;
    let channel = json!({ "channel": private.to_string() });
    let input =
        |who: PrincipalId| json!({ "channel": private.to_string(), "principal": who.to_string() });

    // Bob is added, joins as well, and leaves: the notice is posted while he may still post,
    // and then the channel is gone for him, joining included.
    o.ok(&o.ada, "channel.add", input(o.bob.actor())).await;
    o.ok(&o.bob, "channel.join", channel.clone()).await;
    o.ok(&o.bob, "channel.leave", channel.clone()).await;
    assert!(o.store.get(&o.bob, private).await.is_err());
    assert!(!o.members(private).await.contains(&o.bob.actor()));
    assert_eq!(
        o.notices(private).await.last(),
        Some(&("left".to_owned(), Some(o.bob.actor())))
    );
    assert!(
        o.act(&o.bob, "channel.join", channel.clone())
            .await
            .is_err()
    );
    // Added back, he is in it again.
    o.ok(&o.ada, "channel.add", input(o.bob.actor())).await;
    o.post(&o.bob, private, body("Back", &[])).await.unwrap();

    // Removing Cy after he joined takes him out of the members too.
    o.ok(&o.ada, "channel.add", input(o.cy.actor())).await;
    o.ok(&o.cy, "channel.join", channel.clone()).await;
    assert!(o.members(private).await.contains(&o.cy.actor()));
    o.ok(&o.ada, "channel.remove", input(o.cy.actor())).await;
    assert!(!o.members(private).await.contains(&o.cy.actor()));
    assert!(o.store.get(&o.cy, private).await.is_err());

    // Dee is in it only through a group: she cannot leave alone, and keeps her place.
    let group = o.store.create_group(&o.ada, "Design").await.unwrap();
    o.store
        .add_to_group(&o.ada, group, o.dee.actor())
        .await
        .unwrap();
    o.ok(&o.ada, "channel.add", input(group)).await;
    let left = o.act(&o.dee, "channel.leave", channel.clone()).await;
    assert!(matches!(left, Err(Error::Refused(_))), "{left:?}");
    assert!(o.store.get(&o.dee, private).await.is_ok());

    // Ada, who made it, may leave too: her own grant goes, but she still owns it, and may come
    // back.
    o.ok(&o.ada, "channel.leave", channel.clone()).await;
    assert!(!o.members(private).await.contains(&o.ada.actor()));
    assert!(
        o.store
            .grants_on(&o.ada, private)
            .await
            .unwrap()
            .iter()
            .all(|g| g.principal != o.ada.actor())
    );
    o.ok(&o.ada, "channel.join", channel).await;
}

#[tokio::test]
async fn announcement_channels_name_their_posters() {
    let o = org().await;
    let news = o.channel(&o.ada, "announcement").await;
    let input = |who: &PermissionContext| json!({ "channel": news.to_string(), "principal": who.actor().to_string() });

    // Bob, a Contributor of the space, may not post until Ada names him a poster.
    assert!(matches!(
        o.post(&o.bob, news, body("Draft agenda", &[])).await,
        Err(Error::Denied { .. })
    ));
    o.ok(&o.ada, "channel.add", input(&o.bob)).await;
    o.post(&o.bob, news, body("Agenda for Friday", &[]))
        .await
        .unwrap();
    // A poster may post, and pin, but not name others; naming him was not a notice.
    let posted = o
        .post(&o.bob, news, body("Room is booked", &[]))
        .await
        .unwrap();
    o.ok(
        &o.bob,
        "message.pin",
        json!({ "message": posted.to_string() }),
    )
    .await;
    assert!(matches!(
        o.act(&o.bob, "channel.add", input(&o.cy)).await,
        Err(Error::Denied { .. })
    ));
    assert_eq!(o.notices(news).await, [("created".to_owned(), None)]);

    // Cy, who may only read it, joins and leaves it quietly: a notice would be a post.
    let join = json!({ "channel": news.to_string() });
    o.ok(&o.cy, "channel.join", join.clone()).await;
    o.ok(&o.cy, "channel.leave", join).await;
    assert_eq!(o.notices(news).await, [("created".to_owned(), None)]);

    // Removing him takes only the poster grant: he still reads it, as the space's Contributor.
    o.ok(&o.ada, "channel.remove", input(&o.bob)).await;
    assert!(matches!(
        o.post(&o.bob, news, body("One more thing", &[])).await,
        Err(Error::Denied { .. })
    ));
    assert!(o.store.get(&o.bob, news).await.is_ok());
    assert_eq!(
        o.act(&o.ada, "channel.remove", input(&o.bob)).await,
        Err(Error::NotFound)
    );
    // Ada's own Manager grant on it is not a poster's, so removing her finds nothing.
    assert_eq!(
        o.act(&o.ada, "channel.remove", input(&o.ada)).await,
        Err(Error::NotFound)
    );
}

#[tokio::test]
async fn new_messages_notify_as_decided() {
    let o = org().await;
    let open = o.channel(&o.ada, "open").await;
    for who in [&o.bob, &o.cy] {
        o.ok(who, "channel.join", json!({ "channel": open.to_string() }))
            .await;
    }

    // At the default level, a plain message notifies nobody. Bob asks for everything in the
    // channel, and hears of the next one.
    let plain = o.post(&o.ada, open, body("Morning", &[])).await.unwrap();
    for who in [&o.bob, &o.cy, &o.dee] {
        assert!(o.told(who, plain).await.is_empty());
    }
    o.store
        .annotate(
            &o.bob,
            open,
            &builtin::notification_level(),
            "",
            &json!({ "level": "everything" }),
        )
        .await
        .unwrap();
    let busy = o.post(&o.ada, open, body("Standup", &[])).await.unwrap();
    assert_eq!(o.told(&o.bob, busy).await, ["activity"]);
    assert!(o.told(&o.cy, busy).await.is_empty());

    // `@channel` needs the verb or the channel's setting. Ada, its owner, holds every verb:
    // it reaches the members once each, and not Dee, who can view but has not joined.
    assert_eq!(
        o.post(&o.bob, open, body("Look", &["channel"])).await,
        Err(Error::Denied {
            action: "chat.mention_all".into()
        })
    );
    let all = o
        .post(&o.ada, open, body("Release", &["channel"]))
        .await
        .unwrap();
    assert_eq!(o.told(&o.bob, all).await, ["mention"]);
    assert_eq!(o.told(&o.cy, all).await, ["mention"]);
    assert!(o.told(&o.dee, all).await.is_empty());
    assert!(o.told(&o.ada, all).await.is_empty());

    // With `mention_all` on, Bob may; `@here` reaches whoever is online, joined or not.
    o.ok(
        &o.ada,
        "channel.update",
        json!({ "channel": open.to_string(), "base": o.version(open).await, "mention_all": true }),
    )
    .await;
    o.presence.set(&[o.dee.actor(), o.cy.actor()]);
    let here = o
        .post(&o.bob, open, body("Lunch?", &["here"]))
        .await
        .unwrap();
    assert_eq!(o.told(&o.dee, here).await, ["mention"]);
    assert_eq!(o.told(&o.cy, here).await, ["mention"]);
    assert!(o.told(&o.ada, here).await.is_empty());

    // A reply tells the thread's people; one also posted in the channel tells the channel too.
    let first = o.post(&o.cy, plain, body("Morning!", &[])).await.unwrap();
    assert_eq!(o.told(&o.ada, first).await, ["reply"]);
    let second = o.post(&o.bob, plain, body("Hi both", &[])).await.unwrap();
    assert_eq!(o.told(&o.ada, second).await, ["reply"]);
    assert_eq!(o.told(&o.cy, second).await, ["reply"]);
    let top = o
        .post(&o.ada, open, body("Retro at four", &[]))
        .await
        .unwrap();
    let shown = o
        .ok(
            &o.cy,
            "message.post",
            json!({
                "id": ObjectId::generate().to_string(),
                "conversation": top.to_string(),
                "body": body("Moving it to five", &[]),
                "also_in_channel": true,
            }),
        )
        .await;
    let shown = id_of(&shown["message"]);
    assert_eq!(o.told(&o.ada, shown).await, ["reply"]);
    assert_eq!(o.told(&o.bob, shown).await, ["activity"]);

    // Dee, a Viewer, does not reply: that needs `comment`.
    assert!(matches!(
        o.post(&o.dee, plain, body("Hello", &[])).await,
        Err(Error::Denied { .. })
    ));

    // A person mentioned by name hears of it as a mention, not twice.
    let named = o
        .post(
            &o.ada,
            plain,
            body("Bob, see this", &[&o.bob.actor().to_string()]),
        )
        .await
        .unwrap();
    assert_eq!(o.told(&o.bob, named).await, ["mention"]);

    // Threads are one level deep; only a reply is also posted to the channel.
    assert!(matches!(
        o.post(&o.ada, first, body("Deeper", &[])).await,
        Err(Error::Refused(_))
    ));
    assert!(matches!(
        o.act(
            &o.ada,
            "message.post",
            json!({
                "id": ObjectId::generate().to_string(),
                "conversation": open.to_string(),
                "body": body("Top", &[]),
                "also_in_channel": true,
            }),
        )
        .await,
        Err(Error::Refused(_))
    ));
}

#[tokio::test]
async fn direct_conversations_are_found_by_their_people() {
    let o = org().await;
    let opened = o
        .ok(
            &o.ada,
            "direct.open",
            json!({ "participants": [o.bob.actor().to_string()] }),
        )
        .await;
    let conversation = id_of(&opened["conversation"]);

    // Bob opening the same pair finds the same conversation; Cy cannot see it.
    let again = o
        .ok(
            &o.bob,
            "direct.open",
            json!({ "participants": [o.ada.actor().to_string(), o.bob.actor().to_string()] }),
        )
        .await;
    assert_eq!(id_of(&again["conversation"]), conversation);
    assert!(o.store.get(&o.cy, conversation).await.is_err());

    // A message tells the others in it, and nobody else.
    let hello = o
        .post(&o.ada, conversation, body("Hi Bob", &[]))
        .await
        .unwrap();
    assert_eq!(o.told(&o.bob, hello).await, ["message"]);
    assert!(o.store.annotations(&o.cy, hello).await.is_err());

    // Anyone in it may use `@channel`; it reaches the same people, once.
    let all = o
        .post(&o.bob, conversation, body("Both of us", &["channel"]))
        .await
        .unwrap();
    assert_eq!(o.told(&o.ada, all).await, ["mention"]);

    // A group of three is a different conversation; a stranger or too many are refused.
    let three = o
        .ok(
            &o.cy,
            "direct.open",
            json!({ "participants": [o.ada.actor().to_string(), o.bob.actor().to_string()] }),
        )
        .await;
    assert_ne!(id_of(&three["conversation"]), conversation);
    assert!(matches!(
        o.act(
            &o.ada,
            "direct.open",
            json!({ "participants": [PrincipalId::generate().to_string()] }),
        )
        .await,
        Err(Error::Refused(_))
    ));
    let many: Vec<String> = (0..50)
        .map(|_| PrincipalId::generate().to_string())
        .collect();
    assert!(matches!(
        o.act(&o.ada, "direct.open", json!({ "participants": many }))
            .await,
        Err(Error::Refused(_))
    ));

    // Opening a new pair at the same moment from both sides settles on one conversation.
    let (from_cy, from_dee) = tokio::join!(
        o.act(
            &o.cy,
            "direct.open",
            json!({ "participants": [o.dee.actor().to_string()] })
        ),
        o.act(
            &o.dee,
            "direct.open",
            json!({ "participants": [o.cy.actor().to_string()] })
        ),
    );
    let (from_cy, from_dee) = (
        id_of(&from_cy.unwrap()["conversation"]),
        id_of(&from_dee.unwrap()["conversation"]),
    );
    assert_eq!(from_cy, from_dee);
    let container = o.store.direct_container(&o.cy).await.unwrap();
    let pair = json!(
        [o.cy.actor(), o.dee.actor()]
            .iter()
            .collect::<BTreeSet<_>>()
    );
    let live: Vec<_> = o
        .store
        .children(&o.cy, container.id, false)
        .await
        .unwrap()
        .into_iter()
        .filter(|c| c.body["participants"] == pair)
        .collect();
    assert_eq!(live.len(), 1);
}

#[tokio::test]
async fn editing_deleting_and_archiving() {
    let o = org().await;
    let open = o.channel(&o.ada, "open").await;
    let mine = o.post(&o.bob, open, body("Frist", &[])).await.unwrap();

    // Only the author edits, though Ada owns the channel; a notice is never edited.
    let edit = |id: ObjectId, text: &str, base: u64| json!({ "message": id.to_string(), "base": base, "body": body(text, &[]) });
    assert_eq!(
        o.act(
            &o.ada,
            "message.edit",
            edit(mine, "First", o.version(mine).await)
        )
        .await,
        Err(Error::Denied {
            action: "edit".into()
        })
    );
    let edited = o
        .ok(
            &o.bob,
            "message.edit",
            edit(mine, "First", o.version(mine).await),
        )
        .await;
    assert_eq!(edited["message"]["version"], 2);
    let notice = o
        .store
        .children(&o.ada, open, false)
        .await
        .unwrap()
        .into_iter()
        .find(|m| m.body.get("notice").is_some())
        .unwrap();
    assert!(matches!(
        o.act(
            &o.ada,
            "message.edit",
            edit(notice.id, "Hacked", notice.version)
        )
        .await,
        Err(Error::Refused(_))
    ));

    // Cy may not delete Bob's message; Ada, who manages the channel, may.
    let delete = |id: ObjectId, base: u64| json!({ "message": id.to_string(), "base": base });
    assert!(matches!(
        o.act(&o.cy, "message.delete", delete(mine, o.version(mine).await))
            .await,
        Err(Error::Denied { .. })
    ));
    let deleted = o
        .ok(
            &o.ada,
            "message.delete",
            delete(mine, o.version(mine).await),
        )
        .await;
    assert_eq!(deleted["message"]["state"], "trashed");

    // Bob may not archive; Ada does. The archived channel is read-only, but leaving works.
    let o = &o;
    let archive = |name: &'static str| async move {
        o.act(
            &o.ada,
            name,
            json!({ "channel": open.to_string(), "base": o.version(open).await }),
        )
        .await
    };
    assert!(matches!(
        o.act(
            &o.bob,
            "channel.archive",
            json!({ "channel": open.to_string(), "base": o.version(open).await }),
        )
        .await,
        Err(Error::Denied { .. })
    ));
    archive("channel.archive").await.unwrap();
    let later = o.post(&o.bob, open, body("Hello?", &[])).await;
    assert_eq!(
        later,
        Err(Error::Refused("this channel is archived".into()))
    );
    assert!(matches!(
        o.act(
            &o.bob,
            "channel.join",
            json!({ "channel": open.to_string() })
        )
        .await,
        Err(Error::Refused(_))
    ));
    o.ok(
        &o.ada,
        "channel.leave",
        json!({ "channel": open.to_string() }),
    )
    .await;
    archive("channel.unarchive").await.unwrap();
    o.post(&o.bob, open, body("Back", &[])).await.unwrap();
    let notices: Vec<String> = o.notices(open).await.into_iter().map(|(n, _)| n).collect();
    assert_eq!(notices, ["created", "archived", "unarchived"]);
}

#[tokio::test]
async fn an_action_runs_once_for_its_id() {
    let o = org().await;
    let open = o.channel(&o.ada, "open").await;
    let action = MutationId::generate();
    let input = json!({
        "id": ObjectId::generate().to_string(),
        "conversation": open.to_string(),
        "body": body("Once", &[]),
    });

    // Sent twice, it posts once and gives the same result.
    let first = o
        .act_as(&o.bob, action, "message.post", input.clone())
        .await
        .unwrap();
    let again = o
        .act_as(&o.bob, action, "message.post", input.clone())
        .await
        .unwrap();
    assert_eq!(first, again);

    // Under a new action id the same message is still posted once: the message's own id.
    let anew = o.act(&o.bob, "message.post", input.clone()).await.unwrap();
    assert_eq!(id_of(&anew["message"]), id_of(&first["message"]));
    let posted = o
        .store
        .children(&o.ada, open, false)
        .await
        .unwrap()
        .into_iter()
        .filter(|m| m.body.get("notice").is_none())
        .count();
    assert_eq!(posted, 1);

    // A refusal is kept too; another person's id is refused.
    let refused = o
        .act_as(
            &o.dee,
            MutationId::generate(),
            "message.post",
            input.clone(),
        )
        .await;
    assert!(refused.is_err());
    assert!(matches!(
        o.act_as(&o.cy, action, "message.post", input).await,
        Err(Error::Refused(_))
    ));
}

/// The org's #home (decision 0061): everyone is in it and stays, and it stays open. The server
/// makes it at start, as here: the store keeps its ids, the space is made open, and Chat makes
/// the channel.
#[tokio::test]
async fn nobody_leaves_or_archives_home() {
    let o = org().await;
    let home = o.store.reserve_home(&o.ada).await.unwrap().home;
    let root = o.store.root(&o.ada).await.unwrap();
    let mut new =
        scribant_store::NewObject::new(builtin::space(), root.id, json!({ "name": "Acme" }));
    new.id = Some(home.space);
    o.store.create(&o.ada, new).await.unwrap();
    o.ok(
        &o.ada,
        "channel.create",
        json!({ "id": home.channel.to_string(), "space": home.space.to_string(), "name": "home", "kind": "open" }),
    )
    .await;
    for who in [&o.bob, &o.dee] {
        o.ok(
            who,
            "channel.join",
            json!({ "channel": home.channel.to_string() }),
        )
        .await;
    }
    assert_eq!(
        o.members(home.channel).await,
        BTreeSet::from([o.ada.actor(), o.bob.actor(), o.dee.actor()])
    );

    // Dee, a Viewer of Engineering, posts in #home: All Members holds Contributor on the space.
    o.post(&o.dee, home.channel, body("hello", &[]))
        .await
        .unwrap();

    // Nobody leaves it, its creator included, and nobody archives it.
    for who in [&o.ada, &o.bob] {
        let left = o
            .act(
                who,
                "channel.leave",
                json!({ "channel": home.channel.to_string() }),
            )
            .await;
        assert!(matches!(left, Err(Error::Refused(_))), "{left:?}");
    }
    let archived = o
        .act(
            &o.ada,
            "channel.archive",
            json!({ "channel": home.channel.to_string(), "base": o.version(home.channel).await }),
        )
        .await;
    assert!(matches!(archived, Err(Error::Refused(_))), "{archived:?}");
    assert_eq!(o.members(home.channel).await.len(), 3);
    // No notice of an archiving that did not happen.
    assert!(
        o.notices(home.channel)
            .await
            .iter()
            .all(|(notice, _)| notice != "archived")
    );

    // Other channels are left and archived as ever.
    let other = o.channel(&o.bob, "open").await;
    o.ok(
        &o.bob,
        "channel.leave",
        json!({ "channel": other.to_string() }),
    )
    .await;
}
