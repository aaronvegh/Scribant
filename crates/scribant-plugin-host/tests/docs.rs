//! The Docs app, end to end (Phase 2 step 11, decision 0108): its actions through the plugin
//! host, against a real store, as several people. Comment threads, replies, resolving, deleting,
//! and naming versions; and who may do each.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::sync::Arc;

use common::{CreateTestOrg as _, TestPresence, TestSealer};
use scribant_docs_app::Docs;
use scribant_model::{MutationId, Namespace, ObjectId, RoleName, builtin};
use scribant_plugin_host::PluginHost;
use scribant_sdk::{Action, Error, Result, Value, json};
use scribant_store::{PermissionContext, Store};

struct Org {
    store: Store,
    host: PluginHost,
    docs: Namespace,
    /// The document's owner, who manages it.
    ada: PermissionContext,
    /// An editor.
    bob: PermissionContext,
    /// A commenter.
    cy: PermissionContext,
    /// A viewer.
    dee: PermissionContext,
    doc: ObjectId,
}

fn role(name: &str) -> RoleName {
    name.parse().unwrap()
}

async fn org() -> Org {
    let (store, _) = common::store().await;
    let created = store
        .create_test_org("acme.example", "Acme", "Ada")
        .await
        .unwrap();
    let ada = PermissionContext::new(created.org, created.owner);
    let mut new = scribant_store::NewObject::new(
        builtin::space(),
        created.root.id,
        json!({ "name": "Planning" }),
    );
    new.inherits = false;
    let space = store.create(&ada, new).await.unwrap();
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
    let doc = store
        .create(
            &ada,
            scribant_store::NewObject::new(
                builtin::document(),
                space.id,
                json!({ "title": "Release plan" }),
            ),
        )
        .await
        .unwrap()
        .id;
    let mut people = Vec::new();
    for (name, granted) in [
        ("Bob", "coldline.editor"),
        ("Cy", "coldline.commenter"),
        ("Dee", "coldline.viewer"),
    ] {
        let id = store.create_user(&ada, name).await.unwrap();
        store
            .grant(&ada, doc, id, &role(granted), None, None)
            .await
            .unwrap();
        people.push(PermissionContext::new(created.org, id));
    }
    let mut host = PluginHost::new(
        store.clone(),
        Arc::new(TestSealer::new()),
        Arc::new(TestPresence::default()) as Arc<dyn scribant_plugin_host::Presence>,
    );
    let docs = host.register_builtin(Arc::new(Docs)).unwrap();
    let [bob, cy, dee] = people.try_into().unwrap();
    Org {
        store,
        host,
        docs,
        ada,
        bob,
        cy,
        dee,
        doc,
    }
}

impl Org {
    async fn act(&self, who: &PermissionContext, name: &str, input: Value) -> Result<Value> {
        let action = Action {
            name: name.into(),
            target: None,
            input,
        };
        let outcome = self
            .host
            .act_once(who, MutationId::generate(), &self.docs, &action)
            .await?;
        Ok(outcome.data.unwrap_or(Value::Null))
    }

    async fn ok(&self, who: &PermissionContext, name: &str, input: Value) -> Value {
        self.act(who, name, input)
            .await
            .unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    /// The annotations of `kind` on the document, as `who` sees them: key and value.
    async fn seen(&self, who: &PermissionContext, kind: &str) -> Vec<(String, Value)> {
        self.store
            .annotations(who, self.doc)
            .await
            .unwrap()
            .into_iter()
            .filter(|a| a.kind.as_str() == kind)
            .map(|a| (a.key, a.value))
            .collect()
    }

    fn doc(&self) -> String {
        self.doc.to_string()
    }
}

fn new_id() -> String {
    ObjectId::generate().to_string()
}

#[tokio::test]
async fn comment_threads_are_started_replied_to_resolved_and_deleted() {
    let o = org().await;
    let doc = o.doc();

    // Cy, a commenter, starts a thread on the words she marked; Bob replies.
    let thread = new_id();
    o.ok(
        &o.cy,
        "comment.post",
        json!({ "document": doc, "id": thread, "text": "Can the freeze move to Wednesday?", "quote": "when we freeze" }),
    )
    .await;
    let reply = new_id();
    o.ok(
        &o.bob,
        "comment.post",
        json!({ "document": doc, "id": reply, "thread": thread, "text": "Fine by me." }),
    )
    .await;
    // Everyone who can view sees both, Dee too.
    let comments = o.seen(&o.dee, "coldline.docs.comment").await;
    assert_eq!(comments.len(), 2);
    let first = comments.iter().find(|(k, _)| *k == thread).unwrap();
    assert_eq!(first.1["thread"], json!(thread));
    assert_eq!(first.1["quote"], json!("when we freeze"));
    let second = comments.iter().find(|(k, _)| *k == reply).unwrap();
    assert_eq!(second.1["thread"], json!(thread));

    // A viewer cannot comment; nobody replies in a thread that is not there, or reuses an id.
    let refused = o
        .act(
            &o.dee,
            "comment.post",
            json!({ "document": doc, "id": new_id(), "text": "Me too" }),
        )
        .await
        .unwrap_err();
    assert!(matches!(refused, Error::Denied { .. }), "{refused:?}");
    let refused = o
        .act(
            &o.bob,
            "comment.post",
            json!({ "document": doc, "id": new_id(), "thread": new_id(), "text": "Where?" }),
        )
        .await
        .unwrap_err();
    assert!(matches!(refused, Error::NotFound), "{refused:?}");
    let refused = o
        .act(
            &o.bob,
            "comment.post",
            json!({ "document": doc, "id": reply, "text": "Again" }),
        )
        .await
        .unwrap_err();
    assert!(matches!(refused, Error::Refused(_)), "{refused:?}");
    // A reply is not a thread to reply to.
    let refused = o
        .act(
            &o.cy,
            "comment.post",
            json!({ "document": doc, "id": new_id(), "thread": reply, "text": "Nested" }),
        )
        .await
        .unwrap_err();
    assert!(matches!(refused, Error::NotFound), "{refused:?}");

    // Only its author changes a comment.
    o.ok(
        &o.cy,
        "comment.edit",
        json!({ "document": doc, "comment": thread, "text": "Can the freeze move to Thursday?" }),
    )
    .await;
    let refused = o
        .act(
            &o.bob,
            "comment.edit",
            json!({ "document": doc, "comment": thread, "text": "Mine now" }),
        )
        .await
        .unwrap_err();
    assert!(matches!(refused, Error::Denied { .. }), "{refused:?}");
    let comments = o.seen(&o.ada, "coldline.docs.comment").await;
    let first = comments.iter().find(|(k, _)| *k == thread).unwrap();
    assert_eq!(first.1["text"], json!("Can the freeze move to Thursday?"));
    assert_eq!(first.1["quote"], json!("when we freeze"), "the quote stays");

    // Anyone who may comment resolves it; a reply reopens it.
    o.ok(
        &o.bob,
        "thread.resolve",
        json!({ "document": doc, "thread": thread, "resolved": true }),
    )
    .await;
    assert_eq!(
        o.seen(&o.dee, "coldline.docs.thread").await,
        vec![(thread.clone(), json!({ "resolved": true }))]
    );
    let refused = o
        .act(
            &o.dee,
            "thread.resolve",
            json!({ "document": doc, "thread": thread, "resolved": false }),
        )
        .await
        .unwrap_err();
    assert!(matches!(refused, Error::Denied { .. }), "{refused:?}");
    o.ok(
        &o.cy,
        "comment.post",
        json!({ "document": doc, "id": new_id(), "thread": thread, "text": "One more thing" }),
    )
    .await;
    assert_eq!(
        o.seen(&o.dee, "coldline.docs.thread").await,
        vec![(thread.clone(), json!({ "resolved": false }))]
    );

    // Cy may delete her own reply but not Bob's; deleting her thread, which holds Bob's reply,
    // needs a manager. Ada deletes it, and the thread goes whole.
    let refused = o
        .act(
            &o.cy,
            "comment.delete",
            json!({ "document": doc, "comment": reply }),
        )
        .await
        .unwrap_err();
    assert!(matches!(refused, Error::Denied { .. }), "{refused:?}");
    let refused = o
        .act(
            &o.cy,
            "comment.delete",
            json!({ "document": doc, "comment": thread }),
        )
        .await
        .unwrap_err();
    assert!(matches!(refused, Error::Denied { .. }), "{refused:?}");
    assert_eq!(o.seen(&o.ada, "coldline.docs.comment").await.len(), 3);
    o.ok(
        &o.ada,
        "comment.delete",
        json!({ "document": doc, "comment": thread }),
    )
    .await;
    assert!(o.seen(&o.ada, "coldline.docs.comment").await.is_empty());
    assert!(o.seen(&o.ada, "coldline.docs.thread").await.is_empty());

    // The kinds are the app's: nobody sets them around it.
    let around = o
        .store
        .annotate(
            &o.cy,
            o.doc,
            &"coldline.docs.comment".parse().unwrap(),
            &new_id(),
            &json!({ "thread": "x", "text": "Sneaky" }),
        )
        .await;
    assert!(around.is_err());
}

#[tokio::test]
async fn editors_name_the_documents_versions() {
    let o = org().await;
    let doc = o.doc();
    let version = o.store.get(&o.ada, o.doc).await.unwrap().version;
    o.ok(
        &o.bob,
        "version.name",
        json!({ "document": doc, "version": version, "name": "Sent to the team" }),
    )
    .await;
    assert_eq!(
        o.seen(&o.dee, "coldline.docs.version").await,
        vec![(version.to_string(), json!({ "name": "Sent to the team" }))]
    );
    // A commenter cannot name one; nor can anyone name a version the document has not had.
    let refused = o
        .act(
            &o.cy,
            "version.name",
            json!({ "document": doc, "version": version, "name": "Mine" }),
        )
        .await
        .unwrap_err();
    assert!(matches!(refused, Error::Denied { .. }), "{refused:?}");
    let refused = o
        .act(
            &o.bob,
            "version.name",
            json!({ "document": doc, "version": version + 1, "name": "Later" }),
        )
        .await
        .unwrap_err();
    assert!(matches!(refused, Error::Refused(_)), "{refused:?}");
    o.ok(
        &o.bob,
        "version.unname",
        json!({ "document": doc, "version": version }),
    )
    .await;
    assert!(o.seen(&o.dee, "coldline.docs.version").await.is_empty());
    // Only documents' versions.
    let space = o.store.get(&o.ada, o.doc).await.unwrap().parent.unwrap();
    let refused = o
        .act(
            &o.ada,
            "version.name",
            json!({ "document": space.to_string(), "version": 1, "name": "Space" }),
        )
        .await
        .unwrap_err();
    // The app cannot even read a space.
    assert!(matches!(refused, Error::OutOfScope(_)), "{refused:?}");
}

#[tokio::test]
async fn stars_are_each_persons_own() {
    let o = org().await;
    let doc = o.doc();
    // Viewing is enough to star, and a star is seen only by the one who set it.
    o.ok(&o.dee, "item.star", json!({ "item": doc, "starred": true }))
        .await;
    assert_eq!(o.seen(&o.dee, "coldline.docs.starred").await.len(), 1);
    assert!(o.seen(&o.ada, "coldline.docs.starred").await.is_empty());
    o.ok(
        &o.dee,
        "item.star",
        json!({ "item": doc, "starred": false }),
    )
    .await;
    assert!(o.seen(&o.dee, "coldline.docs.starred").await.is_empty());
    // A folder and a file may be starred too, but not what Docs does not hold.
    let space = o.store.get(&o.ada, o.doc).await.unwrap().parent.unwrap();
    let folder = o
        .store
        .create(
            &o.ada,
            scribant_store::NewObject::new(builtin::folder(), space, json!({ "name": "Plans" })),
        )
        .await
        .unwrap()
        .id;
    o.ok(
        &o.ada,
        "item.star",
        json!({ "item": folder.to_string(), "starred": true }),
    )
    .await;
    let refused = o
        .act(
            &o.ada,
            "item.star",
            json!({ "item": space.to_string(), "starred": true }),
        )
        .await
        .unwrap_err();
    assert!(matches!(refused, Error::OutOfScope(_)), "{refused:?}");
    let refused = o
        .act(&o.ada, "item.star", json!({ "item": doc }))
        .await
        .unwrap_err();
    assert!(matches!(refused, Error::Refused(_)), "{refused:?}");
    // Someone who cannot see it cannot star it.
    let eve = o.store.create_user(&o.ada, "Eve").await.unwrap();
    let eve = PermissionContext::new(o.ada.org(), eve);
    let refused = o
        .act(&eve, "item.star", json!({ "item": doc, "starred": true }))
        .await
        .unwrap_err();
    assert!(!matches!(refused, Error::Refused(_)), "{refused:?}");
}

impl Org {
    /// The app notifications `who` has about the document, oldest first: "title — text".
    async fn told(&self, who: &PermissionContext) -> Vec<String> {
        self.store
            .annotations(who, self.doc)
            .await
            .unwrap()
            .into_iter()
            .filter(|a| {
                a.kind == builtin::notification()
                    && a.holder == Some(who.actor())
                    && a.value["trigger"] == json!("app")
            })
            .map(|a| {
                format!(
                    "{} — {}",
                    a.value["title"].as_str().unwrap_or(""),
                    a.value["text"].as_str().unwrap_or("")
                )
            })
            .collect()
    }
}

/// Decision 0114: a comment tells those it mentions, and a reply the others who wrote in its
/// thread; nobody is told twice, nor of their own words.
#[tokio::test]
async fn comments_tell_those_they_mention_and_replies_the_thread() {
    let o = org().await;
    let doc = o.doc();

    // Cy starts a thread mentioning Dee, and herself: Dee is told, Cy is not.
    let thread = new_id();
    o.ok(
        &o.cy,
        "comment.post",
        json!({ "document": doc, "id": thread, "text": "@Dee can you check the dates?", "quote": "the dates",
                "mentions": [o.dee.actor().to_string(), o.cy.actor().to_string()] }),
    )
    .await;
    let kept = o.seen(&o.ada, "coldline.docs.comment").await;
    assert_eq!(
        kept[0].1["mentions"],
        json!([o.dee.actor().to_string(), o.cy.actor().to_string()])
    );
    assert_eq!(
        o.told(&o.dee).await,
        ["Release plan — Mentioned you in a comment: @Dee can you check the dates?"]
    );
    assert!(o.told(&o.cy).await.is_empty());
    assert!(o.told(&o.bob).await.is_empty());

    // Bob replies: Cy, who wrote in the thread, is told; Dee, only mentioned, is not again.
    o.ok(
        &o.bob,
        "comment.post",
        json!({ "document": doc, "id": new_id(), "thread": thread, "text": "They hold." }),
    )
    .await;
    assert_eq!(
        o.told(&o.cy).await,
        ["Release plan — Replied in a thread you’re in: They hold."]
    );
    assert_eq!(o.told(&o.dee).await.len(), 1);
    assert!(o.told(&o.bob).await.is_empty(), "not of his own reply");

    // Cy replies mentioning Bob, who wrote in the thread: he is told once, of the mention.
    o.ok(
        &o.cy,
        "comment.post",
        json!({ "document": doc, "id": new_id(), "thread": thread, "text": "Thanks, Bob.",
                "mentions": [o.bob.actor().to_string()] }),
    )
    .await;
    assert_eq!(
        o.told(&o.bob).await,
        ["Release plan — Mentioned you in a comment: Thanks, Bob."]
    );
    // And a reply by Ada tells both who wrote, Cy and Bob, but not Ada.
    o.ok(
        &o.ada,
        "comment.post",
        json!({ "document": doc, "id": new_id(), "thread": thread, "text": "Agreed." }),
    )
    .await;
    assert_eq!(o.told(&o.bob).await.len(), 2);
    assert_eq!(
        o.told(&o.cy).await.last().map(String::as_str),
        Some("Release plan — Replied in a thread you’re in: Agreed.")
    );
    assert!(o.told(&o.ada).await.is_empty());
}
