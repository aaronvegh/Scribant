//! The Mail app, end to end (Phase 1 step 16, decisions 0065 and 0066): its actions through the
//! plugin host, against a real store, as several people, with the notifications each causes.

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
use scribant_mail::Mail;
use scribant_model::{Annotation, MutationId, Namespace, Object, ObjectId, PrincipalId, builtin};
use scribant_plugin_host::PluginHost;
use scribant_sdk::{Action, Error, Result, Value, json};
use scribant_store::{PermissionContext, Store};

struct Org {
    store: Store,
    host: PluginHost,
    mail: Namespace,
    ada: PermissionContext,
    ben: PermissionContext,
    cy: PermissionContext,
    dee: PermissionContext,
    eve: PermissionContext,
}

/// An org with Ada, its Owner, and Ben, Cy, Dee and Eve. Mail is registered as the server
/// registers it.
async fn org() -> Org {
    let (store, _) = common::store().await;
    let created = store
        .create_test_org("acme.example", "Acme", "Ada")
        .await
        .unwrap();
    let ada = PermissionContext::new(created.org, created.owner);
    let mut people = Vec::new();
    for name in ["Ben", "Cy", "Dee", "Eve"] {
        let id = store.create_user(&ada, name).await.unwrap();
        people.push(PermissionContext::new(created.org, id));
    }
    let mut host = PluginHost::new(
        store.clone(),
        Arc::new(TestSealer::new()),
        Arc::new(TestPresence::default()) as Arc<dyn scribant_plugin_host::Presence>,
    );
    let mail = host.register_builtin(Arc::new(Mail)).unwrap();
    let [ben, cy, dee, eve] = people.try_into().unwrap();
    Org {
        store,
        host,
        mail,
        ada,
        ben,
        cy,
        dee,
        eve,
    }
}

fn id_of(v: &Value) -> ObjectId {
    v["id"].as_str().unwrap().parse().unwrap()
}

fn principal_of(v: &Value) -> PrincipalId {
    v.as_str().unwrap().parse().unwrap()
}

fn ids(v: Option<&Value>) -> Vec<PrincipalId> {
    v.and_then(Value::as_array)
        .map(|a| a.iter().map(principal_of).collect())
        .unwrap_or_default()
}

fn text(paragraph: &str) -> Value {
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": paragraph }] }] })
}

impl Org {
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
        let outcome = self.host.act_once(who, id, &self.mail, &action).await?;
        Ok(outcome.data.unwrap_or(Value::Null))
    }

    async fn act(&self, who: &PermissionContext, name: &str, input: Value) -> Result<Value> {
        self.act_as(who, MutationId::generate(), name, input).await
    }

    async fn ok(&self, who: &PermissionContext, name: &str, input: Value) -> Value {
        self.act(who, name, input)
            .await
            .unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    /// `who`'s own mailbox, opened through Mail: its id and audience.
    async fn mailbox(&self, who: &PermissionContext) -> (ObjectId, PrincipalId) {
        let opened = self.ok(who, "mailbox.open", json!({})).await;
        (
            id_of(&opened["mailbox"]),
            principal_of(&opened["mailbox"]["audience"]),
        )
    }

    /// Sends mail as `who`, with `fields` added to a subject and body.
    async fn send(&self, who: &PermissionContext, fields: Value) -> Result<Object> {
        let mut input = json!({
            "id": ObjectId::generate().to_string(),
            "subject": "Plans",
            "body": text("Shall we?"),
        });
        for (k, v) in fields.as_object().unwrap() {
            input[k] = v.clone();
        }
        let sent = self.act(who, "mail.send", input).await?;
        Ok(serde_json::from_value(sent["item"].clone()).unwrap())
    }

    async fn reads(&self, who: &PermissionContext, id: ObjectId) -> Option<Object> {
        match self.store.get(who, id).await {
            Ok(object) => Some(object),
            Err(scribant_store::StoreError::NotFound(_)) => None,
            Err(e) => panic!("{e}"),
        }
    }

    /// The reasons `who` was notified about `object`.
    async fn told(&self, who: &PermissionContext, object: ObjectId) -> Vec<String> {
        self.kind(who, object, &builtin::notification())
            .await
            .into_iter()
            .filter(|a| a.holder == Some(who.actor()))
            .map(|a| a.value["trigger"].as_str().unwrap().to_owned())
            .collect()
    }

    /// The annotations of `kind` on `object` that `who` sees.
    async fn kind(
        &self,
        who: &PermissionContext,
        object: ObjectId,
        kind: &scribant_model::TypeName,
    ) -> Vec<Annotation> {
        self.store
            .annotations(who, object)
            .await
            .unwrap()
            .into_iter()
            .filter(|a| &a.kind == kind)
            .collect()
    }

    async fn group(&self, name: &str, members: &[&PermissionContext]) -> PrincipalId {
        let group = self.store.create_group(&self.ada, name).await.unwrap();
        for member in members {
            self.store
                .add_to_group(&self.ada, group, member.actor())
                .await
                .unwrap();
        }
        group
    }
}

fn mail_kind(name: &str) -> scribant_model::TypeName {
    format!("coldline.mail.{name}").parse().unwrap()
}

fn refused(result: Result<impl std::fmt::Debug>) -> String {
    match result {
        Err(Error::Refused(why)) => why,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[tokio::test]
async fn mail_reaches_people_groups_and_mailboxes_with_bcc_hidden() {
    let o = org().await;
    let (_, ada_box) = o.mailbox(&o.ada).await;
    let team = o.group("Team", &[&o.cy]).await;
    let id = ObjectId::generate();
    let input = json!({
        "id": id.to_string(),
        "subject": "Plans",
        "to": [o.ben.actor()],
        "cc": [team, o.ben.actor()],
        "bcc": [o.dee.actor()],
        "importance": "high",
    });
    let sent = o.ok(&o.ada, "mail.send", input.clone()).await;
    let item: Object = serde_json::from_value(sent["item"].clone()).unwrap();
    assert_eq!(item.id, id);

    // People stand for their mailboxes, made as they are first addressed; a principal stays in
    // the first field that names it.
    let ben_box = o
        .store
        .personal_mailbox(&o.ada, o.ben.actor())
        .await
        .unwrap();
    let dee_box = o
        .store
        .personal_mailbox(&o.ada, o.dee.actor())
        .await
        .unwrap();
    let whole = o.reads(&o.ada, id).await.unwrap();
    assert_eq!(principal_of(&whole.body["from"]), ada_box);
    assert_eq!(ids(whole.body.get("to")), [ben_box.audience]);
    assert_eq!(ids(whole.body.get("cc")), [team]);
    assert_eq!(ids(whole.body.get("bcc")), [dee_box.audience]);
    assert_eq!(whole.body["importance"], json!("high"));

    // Each recipient reads it and is told once; the Bcc shows each only themselves.
    let to_ben = o.reads(&o.ben, id).await.unwrap();
    assert!(to_ben.body.get("bcc").is_none());
    assert!(o.reads(&o.cy, id).await.unwrap().body.get("bcc").is_none());
    let to_dee = o.reads(&o.dee, id).await.unwrap();
    assert_eq!(ids(to_dee.body.get("bcc")), [dee_box.audience]);
    assert!(o.reads(&o.eve, id).await.is_none());
    for who in [&o.ben, &o.cy, &o.dee] {
        assert_eq!(o.told(who, id).await, ["mail"]);
    }
    assert!(o.told(&o.ada, id).await.is_empty());

    // Sending again with the same id sends nothing new.
    let again = o.ok(&o.ada, "mail.send", input).await;
    assert_eq!(id_of(&again["item"]), id);
    assert_eq!(o.told(&o.ben, id).await, ["mail"]);

    // What is refused.
    assert!(refused(o.send(&o.ada, json!({})).await).contains("at least one recipient"));
    let nobody = PrincipalId::generate();
    assert!(refused(o.send(&o.ada, json!({ "to": [nobody] })).await).contains("not a person"));
    let past = json!({ "to": [o.ben.actor()], "respond_by": "2020-01-01T00:00:00Z" });
    assert!(refused(o.send(&o.ada, past).await).contains("past"));
    o.store
        .set_user_active(&o.ada, o.eve.actor(), false)
        .await
        .unwrap();
    assert!(refused(o.send(&o.ada, json!({ "to": [o.eve.actor()] })).await).contains("disabled"));
    let theirs = json!({ "from": ben_box.id.to_string(), "to": [o.cy.actor()] });
    assert!(matches!(
        o.send(&o.ada, theirs).await,
        Err(Error::Denied { .. })
    ));
}

#[tokio::test]
async fn replies_join_the_conversation_of_the_first_item() {
    let o = org().await;
    let first = o
        .send(&o.ada, json!({ "to": [o.ben.actor()] }))
        .await
        .unwrap();
    assert!(first.body.get("conversation").is_none());
    let reply = o
        .send(
            &o.ben,
            json!({ "to": [o.ada.actor()], "reply_to": first.id.to_string(), "subject": "Re: Plans" }),
        )
        .await
        .unwrap();
    assert_eq!(reply.body["reply_to"], json!(first.id));
    assert_eq!(reply.body["conversation"], json!(first.id));
    let answer = o
        .send(
            &o.ada,
            json!({ "to": [o.ben.actor(), o.cy.actor()], "reply_to": reply.id.to_string() }),
        )
        .await
        .unwrap();
    assert_eq!(answer.body["conversation"], json!(first.id));
    // Cy joins the conversation at the answer, and cannot answer what she never saw.
    assert!(o.reads(&o.cy, answer.id).await.is_some());
    assert!(o.reads(&o.cy, first.id).await.is_none());
    assert!(matches!(
        o.send(
            &o.cy,
            json!({ "to": [o.ada.actor()], "reply_to": first.id.to_string() })
        )
        .await,
        Err(Error::NotFound)
    ));
}

#[tokio::test]
async fn marks_are_private_and_receipts_reach_only_the_sender() {
    let o = org().await;
    let (ben_box, _) = o.mailbox(&o.ben).await;
    let item = o
        .send(&o.ada, json!({ "to": [o.ben.actor(), o.cy.actor()] }))
        .await
        .unwrap()
        .id;
    let on_item = json!({ "item": item.to_string() });

    // Ben opens it twice; Ada holds one receipt, from the first time.
    o.ok(&o.ben, "mail.read", on_item.clone()).await;
    let first = o.kind(&o.ada, item, &builtin::mail_receipt()).await;
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].key, o.ben.actor().to_string());
    o.ok(&o.ben, "mail.read", on_item.clone()).await;
    assert_eq!(o.kind(&o.ada, item, &builtin::mail_receipt()).await, first);
    assert!(
        o.kind(&o.ben, item, &builtin::mail_receipt())
            .await
            .is_empty()
    );
    assert!(
        o.kind(&o.cy, item, &builtin::mail_receipt())
            .await
            .is_empty()
    );
    // Ada's own opening is no receipt.
    o.ok(&o.ada, "mail.read", on_item.clone()).await;
    assert_eq!(
        o.kind(&o.ada, item, &builtin::mail_receipt()).await.len(),
        1
    );

    // Ben stars it, makes a folder and a label, and files and labels it.
    o.ok(&o.ben, "mail.flag", on_item.clone()).await;
    let folder = ObjectId::generate().to_string();
    let label = ObjectId::generate().to_string();
    o.ok(
        &o.ben,
        "folder.save",
        json!({ "id": folder, "name": "Projects" }),
    )
    .await;
    o.ok(
        &o.ben,
        "label.save",
        json!({ "id": label, "name": "Urgent" }),
    )
    .await;
    let file = |folder: &str| json!({ "item": item.to_string(), "mailbox": ben_box.to_string(), "folder": folder });
    o.ok(&o.ben, "mail.file", file(&folder)).await;
    o.ok(
        &o.ben,
        "mail.label",
        json!({ "item": item.to_string(), "label": label }),
    )
    .await;
    let filed = o.kind(&o.ben, item, &mail_kind("filed")).await;
    assert_eq!(filed[0].key, ben_box.to_string());
    assert_eq!(filed[0].value["folder"], json!(folder));
    assert_eq!(o.kind(&o.ben, item, &mail_kind("labelled")).await.len(), 1);
    assert_eq!(o.kind(&o.ben, item, &mail_kind("flag")).await.len(), 1);
    assert_eq!(o.kind(&o.ben, item, &mail_kind("read")).await.len(), 1);

    // Nobody else sees any of it.
    for who in [&o.ada, &o.cy] {
        for kind in ["filed", "labelled", "flag"] {
            assert!(o.kind(who, item, &mail_kind(kind)).await.is_empty());
        }
    }
    assert_eq!(o.kind(&o.ada, item, &mail_kind("read")).await.len(), 1);

    // Folders and labels must be Ben's own; the Inbox and the Archive are everyone's.
    let other = ObjectId::generate().to_string();
    assert!(refused(o.act(&o.ben, "mail.file", file(&other)).await).contains("folder"));
    assert!(
        refused(
            o.act(
                &o.cy,
                "mail.label",
                json!({ "item": item.to_string(), "label": label })
            )
            .await
        )
        .contains("label")
    );
    // Every mailbox has the Archive and the Trash, and what is deleted from the Trash
    // (decision 0080); deleting is Ben's alone, and Ada keeps what she sent.
    for built_in in ["archive", "trash", "deleted"] {
        o.ok(&o.ben, "mail.file", file(built_in)).await;
        let filed = o.kind(&o.ben, item, &mail_kind("filed")).await;
        assert_eq!(filed[0].value["folder"], json!(built_in));
    }
    assert!(o.reads(&o.ada, item).await.is_some());
    o.ok(&o.ben, "mail.file", file("inbox")).await;
    assert!(o.kind(&o.ben, item, &mail_kind("filed")).await.is_empty());
    o.ok(&o.ben, "mail.unread", on_item.clone()).await;
    assert!(o.kind(&o.ben, item, &mail_kind("read")).await.is_empty());
    assert_eq!(
        o.kind(&o.ada, item, &builtin::mail_receipt()).await.len(),
        1
    );
}

#[tokio::test]
async fn an_approval_is_decided_once_by_each_recipient() {
    let o = org().await;
    let item = o
        .send(
            &o.ada,
            json!({ "to": [o.ben.actor()], "cc": [o.cy.actor()], "approval": true }),
        )
        .await
        .unwrap()
        .id;
    let on_item = json!({ "item": item.to_string() });
    assert!(matches!(
        o.act(&o.ada, "mail.approve", on_item.clone()).await,
        Err(Error::Denied { .. })
    ));
    assert!(matches!(
        o.act(&o.dee, "mail.approve", on_item.clone()).await,
        Err(Error::NotFound)
    ));
    o.ok(&o.ben, "mail.approve", on_item.clone()).await;
    assert!(refused(o.act(&o.ben, "mail.decline", on_item.clone()).await).contains("already"));
    o.ok(&o.cy, "mail.decline", on_item.clone()).await;

    // Shared: the sender and each recipient see every decision.
    for who in [&o.ada, &o.ben, &o.cy] {
        let mut decisions: Vec<(PrincipalId, String)> = o
            .kind(who, item, &builtin::mail_approval())
            .await
            .into_iter()
            .map(|a| {
                (
                    a.holder.unwrap(),
                    a.value["decision"].as_str().unwrap().to_owned(),
                )
            })
            .collect();
        decisions.sort();
        let mut expected = vec![
            (o.ben.actor(), "approved".to_owned()),
            (o.cy.actor(), "declined".to_owned()),
        ];
        expected.sort();
        assert_eq!(decisions, expected);
    }

    // Mail that asks for nothing is not decided on.
    let plain = o
        .send(&o.ada, json!({ "to": [o.ben.actor()] }))
        .await
        .unwrap()
        .id;
    assert!(
        refused(
            o.act(&o.ben, "mail.approve", json!({ "item": plain.to_string() }))
                .await
        )
        .contains("approval")
    );
}

#[tokio::test]
async fn a_role_mailbox_is_made_by_an_admin_and_its_mail_claimed_by_one_member() {
    let o = org().await;
    let support = o.group("Support", &[&o.ben, &o.cy]).await;
    let made = json!({ "address": "@Support", "name": "Support", "group": support });
    assert!(matches!(
        o.act(&o.ben, "mailbox.create", made.clone()).await,
        Err(Error::Denied { .. })
    ));
    let created = o.ok(&o.ada, "mailbox.create", made).await;
    let inbox = id_of(&created["mailbox"]);
    let audience = principal_of(&created["mailbox"]["audience"]);
    assert_eq!(created["mailbox"]["address"], json!("support"));

    // Dee writes to support@: Support's members are told, and read it.
    let item = o
        .send(&o.dee, json!({ "to": [audience] }))
        .await
        .unwrap()
        .id;
    for who in [&o.ben, &o.cy] {
        assert_eq!(o.told(who, item).await, ["mail"]);
    }
    // Making the mailbox gives Ada none of its mail.
    assert!(o.reads(&o.ada, item).await.is_none());

    // One member claims it; the other cannot while the claim stands.
    let claim = json!({ "item": item.to_string(), "mailbox": inbox.to_string() });
    let (ben_try, cy_try) = tokio::join!(
        o.act(&o.ben, "mail.claim", claim.clone()),
        o.act(&o.cy, "mail.claim", claim.clone())
    );
    assert_eq!(
        [ben_try.is_ok(), cy_try.is_ok()]
            .iter()
            .filter(|ok| **ok)
            .count(),
        1,
        "{ben_try:?} {cy_try:?}"
    );
    let (holder, other) = if ben_try.is_ok() {
        (&o.ben, &o.cy)
    } else {
        (&o.cy, &o.ben)
    };
    let claims = o.kind(other, item, &mail_kind("claim")).await;
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0].holder, Some(holder.actor()));
    assert!(refused(o.act(other, "mail.claim", claim.clone()).await).contains("claimed"));
    assert!(refused(o.act(other, "mail.done", claim.clone()).await).contains("claim"));
    assert!(matches!(
        o.act(&o.dee, "mail.claim", claim.clone()).await,
        Err(Error::Denied { .. })
    ));

    // The holder marks it done, then lets it go, and the other claims it.
    o.ok(holder, "mail.done", claim.clone()).await;
    let done = o.kind(&o.dee, item, &mail_kind("claim")).await;
    assert_eq!(done[0].value["done"], json!(true));
    o.ok(holder, "mail.release", claim.clone()).await;
    o.ok(other, "mail.claim", claim.clone()).await;

    // Taken out of Support, the claim no longer counts.
    o.store
        .remove_from_group(&o.ada, support, other.actor())
        .await
        .unwrap();
    o.ok(holder, "mail.claim", claim.clone()).await;

    // Members send as support@; others may not.
    let (dee_box, _) = o.mailbox(&o.dee).await;
    let answer = o
        .send(
            holder,
            json!({ "from": inbox.to_string(), "to": [o.dee.actor()], "reply_to": item.to_string() }),
        )
        .await
        .unwrap();
    assert_eq!(principal_of(&answer.body["from"]), audience);
    assert!(matches!(
        o.send(
            &o.dee,
            json!({ "from": inbox.to_string(), "to": [o.ben.actor()] })
        )
        .await,
        Err(Error::Denied { .. })
    ));
    // A personal mailbox's mail is not claimed.
    let personal = json!({ "item": answer.id.to_string(), "mailbox": dee_box.to_string() });
    assert!(refused(o.act(&o.dee, "mail.claim", personal).await).contains("role mailbox"));

    // An Admin renames it and links it to another group.
    let billing = o.group("Billing", &[&o.eve]).await;
    let change = json!({ "mailbox": inbox.to_string(), "address": "help", "name": "Help", "group": billing });
    assert!(matches!(
        o.act(holder, "mailbox.update", change.clone()).await,
        Err(Error::Denied { .. })
    ));
    let changed = o.ok(&o.ada, "mailbox.update", change).await;
    assert_eq!(changed["mailbox"]["body"]["address"], json!("help"));
    assert!(o.reads(&o.eve, item).await.is_some());
    assert!(o.reads(holder, item).await.is_none());
}

#[tokio::test]
async fn a_delegate_reads_and_sends_for_their_person_until_removed() {
    let o = org().await;
    let (ben_box, ben_audience) = o.mailbox(&o.ben).await;
    let before = o
        .send(&o.ada, json!({ "to": [o.ben.actor()] }))
        .await
        .unwrap()
        .id;
    let added = o
        .ok(&o.ben, "delegate.add", json!({ "delegate": o.cy.actor() }))
        .await;
    assert_eq!(ids(added.get("delegates")), [o.cy.actor()]);

    // Cy reads Ben's mail, past and new, and is not told of it: Ben is.
    assert!(o.reads(&o.cy, before).await.is_some());
    let after = o
        .send(&o.ada, json!({ "to": [o.ben.actor()] }))
        .await
        .unwrap()
        .id;
    assert_eq!(o.told(&o.ben, after).await, ["mail"]);
    assert!(o.told(&o.cy, after).await.is_empty());

    // Cy sends as Ben, but chooses no other delegates.
    let as_ben = o
        .send(
            &o.cy,
            json!({ "from": ben_box.to_string(), "to": [o.ada.actor()] }),
        )
        .await
        .unwrap();
    assert_eq!(principal_of(&as_ben.body["from"]), ben_audience);
    assert!(matches!(
        o.act(
            &o.cy,
            "delegate.add",
            json!({ "delegate": o.dee.actor(), "mailbox": ben_box.to_string() })
        )
        .await,
        Err(Error::Denied { .. })
    ));

    // Cy steps down, and reads none of it any more.
    o.ok(
        &o.cy,
        "delegate.remove",
        json!({ "delegate": o.cy.actor(), "mailbox": ben_box.to_string() }),
    )
    .await;
    assert!(o.reads(&o.cy, before).await.is_none());
    assert!(o.reads(&o.cy, after).await.is_none());
    assert!(
        refused(
            o.act(&o.ben, "delegate.add", json!({ "delegate": o.ben.actor() }))
                .await
        )
        .contains("delegate")
    );
}

/// Spec 10.3: the mailbox of someone who has left can be handed to their successor, who reads
/// it and sends nothing from it.
#[tokio::test]
async fn the_mailbox_of_someone_who_left_is_read_and_not_sent_from() {
    let o = org().await;
    let (ben_box, _) = o.mailbox(&o.ben).await;
    let before = o
        .send(&o.ada, json!({ "to": [o.ben.actor()] }))
        .await
        .unwrap()
        .id;
    assert!(o.reads(&o.cy, before).await.is_none());

    // Ben leaves, and his mailbox is handed to Cy.
    o.store
        .offboard(&o.ada, o.ben.actor(), Some(o.cy.actor()), true)
        .await
        .unwrap();
    assert!(o.reads(&o.cy, before).await.is_some());
    // Nothing new arrives for him: someone disabled receives no mail.
    let after = o.send(&o.ada, json!({ "to": [o.ben.actor()] })).await;
    assert!(refused(after).contains("receives no mail"));
    // Cy sends nothing as Ben, and still sends as himself.
    let as_ben = o
        .send(
            &o.cy,
            json!({ "from": ben_box.to_string(), "to": [o.ada.actor()] }),
        )
        .await;
    assert!(
        matches!(&as_ben, Err(Error::Denied { action }) if action.contains("someone who has left")),
        "{as_ben:?}"
    );
    o.send(&o.cy, json!({ "to": [o.ada.actor()] }))
        .await
        .unwrap();
}

#[test]
fn the_sdk_and_the_store_agree_on_the_most_delegates() {
    assert_eq!(scribant_sdk::MAX_DELEGATES, scribant_store::MAX_DELEGATES);
}

impl Org {
    /// Runs `who`'s annotation of `kind` on `object` as its due job would, if it is there.
    async fn fall_due(&self, who: &PermissionContext, object: ObjectId, kind: &str) -> bool {
        let Some(due) = self
            .kind(who, object, &mail_kind(kind))
            .await
            .into_iter()
            .find(|a| a.holder == Some(who.actor()))
        else {
            return false;
        };
        let found = self
            .store
            .due_annotation(who.org(), due.id, due.version)
            .await
            .unwrap()
            .expect("due");
        self.host.due(who.org(), found).await.unwrap();
        true
    }

    async fn container(&self) -> ObjectId {
        self.store.mail_container(&self.ada).await.unwrap().id
    }

    /// The items `who` can see from `sender`, newest last.
    async fn sent_by(&self, who: &PermissionContext, sender: &PermissionContext) -> Vec<Object> {
        let container = self.container().await;
        self.store
            .children(who, container, false)
            .await
            .unwrap()
            .into_iter()
            .filter(|o| o.type_ref.name == builtin::mail_item() && o.created_by == sender.actor())
            .collect()
    }
}

#[tokio::test]
async fn a_scheduled_draft_is_sent_then_and_kept_when_it_cannot_be() {
    let o = org().await;
    let container = o.container().await;
    let id = ObjectId::generate();
    let draft = json!({
        "id": id.to_string(),
        "subject": "Later",
        "to": [o.ben.actor()],
        "send_at": "2026-01-01T09:00:00Z",
    });
    // Checked now as sending will check it.
    let mut nobody = draft.clone();
    nobody["to"] = json!([PrincipalId::generate()]);
    assert!(refused(o.act(&o.ada, "draft.save", nobody).await).contains("not a person"));
    o.ok(&o.ada, "draft.save", draft.clone()).await;
    assert!(o.reads(&o.ben, id).await.is_none());

    // Its time has come: it is sent as the id the draft had, and the draft is gone.
    assert!(o.fall_due(&o.ada, container, "draft").await);
    let sent = o.reads(&o.ben, id).await.unwrap();
    assert_eq!(sent.body["subject"], json!("Later"));
    assert_eq!(o.told(&o.ben, id).await, ["mail"]);
    assert!(
        o.kind(&o.ada, container, &mail_kind("draft"))
            .await
            .is_empty()
    );

    // One that can no longer be sent stays a draft, unscheduled, and Ada is told.
    let second = ObjectId::generate();
    let mut later = draft.clone();
    later["id"] = json!(second);
    o.ok(&o.ada, "draft.save", later).await;
    o.store
        .set_user_active(&o.ada, o.ben.actor(), false)
        .await
        .unwrap();
    assert!(o.fall_due(&o.ada, container, "draft").await);
    let kept = o.kind(&o.ada, container, &mail_kind("draft")).await;
    assert_eq!(kept.len(), 1);
    assert!(kept[0].value.get("send_at").is_none());
    assert!(
        o.told(&o.ada, container)
            .await
            .contains(&"not_sent".to_owned())
    );

    // Sending a draft by hand clears it.
    let mut by_hand = kept[0].value.clone();
    by_hand["id"] = json!(second);
    by_hand["to"] = json!([o.cy.actor()]);
    o.ok(&o.ada, "mail.send", by_hand).await;
    assert!(
        o.kind(&o.ada, container, &mail_kind("draft"))
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn rules_file_incoming_mail_for_whoever_set_them() {
    let o = org().await;
    let (ben_box, _) = o.mailbox(&o.ben).await;
    let folder = ObjectId::generate().to_string();
    let label = ObjectId::generate().to_string();
    o.ok(
        &o.ben,
        "folder.save",
        json!({ "id": folder, "name": "Budgets" }),
    )
    .await;
    o.ok(
        &o.ben,
        "label.save",
        json!({ "id": label, "name": "Money" }),
    )
    .await;
    assert!(
        refused(
            o.act(
                &o.ben,
                "rule.save",
                json!({ "id": ObjectId::generate().to_string(), "star": true })
            )
            .await
        )
        .contains("condition")
    );
    // A rule may send mail to the Trash, never out of sight (decision 0080).
    let rule = |folder: &str| json!({ "id": ObjectId::generate().to_string(), "subject": "spam", "folder": folder });
    o.ok(&o.ben, "rule.save", rule("trash")).await;
    assert!(refused(o.act(&o.ben, "rule.save", rule("deleted")).await).contains("folder"));
    o.ok(
        &o.ben,
        "rule.save",
        json!({
            "id": ObjectId::generate().to_string(),
            "from": [o.ada.actor()],
            "subject": "BUDGET",
            "folder": folder,
            "label": label,
            "star": true,
            "read": true,
        }),
    )
    .await;

    let matching = o
        .send(
            &o.ada,
            json!({ "to": [o.ben.actor(), o.cy.actor()], "subject": "Q3 budget" }),
        )
        .await
        .unwrap()
        .id;
    let other = o
        .send(&o.ada, json!({ "to": [o.ben.actor()], "subject": "Lunch" }))
        .await
        .unwrap()
        .id;
    // Only Ben asked to be acted for.
    assert!(!o.fall_due(&o.cy, matching, "delivery").await);
    assert!(o.fall_due(&o.ben, matching, "delivery").await);
    assert!(o.fall_due(&o.ben, other, "delivery").await);
    assert!(
        o.kind(&o.ben, matching, &mail_kind("delivery"))
            .await
            .is_empty()
    );

    let filed = o.kind(&o.ben, matching, &mail_kind("filed")).await;
    assert_eq!(filed.len(), 1);
    assert_eq!(filed[0].key, ben_box.to_string());
    assert_eq!(filed[0].value["folder"], json!(folder));
    for kind in ["labelled", "flag", "read"] {
        assert_eq!(
            o.kind(&o.ben, matching, &mail_kind(kind)).await.len(),
            1,
            "{kind}"
        );
        assert!(
            o.kind(&o.ben, other, &mail_kind(kind)).await.is_empty(),
            "{kind}"
        );
    }
    assert_eq!(
        o.kind(&o.ada, matching, &builtin::mail_receipt())
            .await
            .len(),
        1
    );
    assert!(
        o.kind(&o.cy, matching, &mail_kind("filed"))
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn out_of_office_answers_each_sender_once_and_never_an_automatic_reply() {
    let o = org().await;
    o.ok(
        &o.ben,
        "away.set",
        json!({ "starts": "2026-01-01T00:00:00Z", "ends": "2099-01-01T00:00:00Z", "subject": "Away until Monday" }),
    )
    .await;
    o.ok(&o.cy, "away.set", json!({ "starts": "2026-01-01T00:00:00Z", "ends": "2099-01-01T00:00:00Z", "subject": "Cy is away" }))
        .await;

    let first = o
        .send(&o.ada, json!({ "to": [o.ben.actor()] }))
        .await
        .unwrap()
        .id;
    assert!(o.fall_due(&o.ben, first, "delivery").await);
    let replies = o.sent_by(&o.ada, &o.ben).await;
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].body["auto"], json!("away"));
    assert_eq!(replies[0].body["subject"], json!("Away until Monday"));
    assert_eq!(replies[0].body["reply_to"], json!(first));
    assert_eq!(o.told(&o.ada, replies[0].id).await, ["mail"]);

    // A second item from Ada gets no second reply.
    let second = o
        .send(&o.ada, json!({ "to": [o.ben.actor()] }))
        .await
        .unwrap()
        .id;
    assert!(o.fall_due(&o.ben, second, "delivery").await);
    assert_eq!(o.sent_by(&o.ada, &o.ben).await.len(), 1);

    // Ben writes to Cy, who is away too: Cy's reply reaches Ben, and Ben's does not answer it.
    let to_cy = o
        .send(&o.ben, json!({ "to": [o.cy.actor()] }))
        .await
        .unwrap()
        .id;
    assert!(o.fall_due(&o.cy, to_cy, "delivery").await);
    let cys = o.sent_by(&o.ben, &o.cy).await;
    assert_eq!(cys.len(), 1);
    assert!(o.fall_due(&o.ben, cys[0].id, "delivery").await);
    let bens_to_cy = o.sent_by(&o.cy, &o.ben).await;
    assert_eq!(bens_to_cy.len(), 1);
    assert!(bens_to_cy[0].body.get("auto").is_none());

    // Bcc gets no reply.
    let dee_bcc = o
        .send(&o.dee, json!({ "bcc": [o.ben.actor()] }))
        .await
        .unwrap()
        .id;
    assert!(o.fall_due(&o.ben, dee_bcc, "delivery").await);
    assert!(o.sent_by(&o.dee, &o.ben).await.is_empty());
}

#[tokio::test]
async fn forwarded_mail_goes_on_once_and_is_never_forwarded_again() {
    let o = org().await;
    o.ok(&o.ben, "forwarding.set", json!({ "to": [o.cy.actor()] }))
        .await;
    o.ok(&o.cy, "forwarding.set", json!({ "to": [o.ben.actor()] }))
        .await;
    let item = o
        .send(
            &o.ada,
            json!({ "to": [o.ben.actor()], "subject": "Invoice" }),
        )
        .await
        .unwrap()
        .id;
    assert!(o.fall_due(&o.ben, item, "delivery").await);
    let forwarded = o.sent_by(&o.cy, &o.ben).await;
    assert_eq!(forwarded.len(), 1);
    assert_eq!(forwarded[0].body["subject"], json!("Invoice"));
    assert_eq!(forwarded[0].body["forwarded"], json!(item));
    assert_eq!(forwarded[0].body["auto"], json!("forwarded"));
    assert!(o.reads(&o.cy, item).await.is_none());

    // Cy forwards to Ben, but not what was itself forwarded.
    assert!(o.fall_due(&o.cy, forwarded[0].id, "delivery").await);
    assert!(o.sent_by(&o.ben, &o.cy).await.is_empty());

    // Cleared, nothing more is forwarded, and no mark is made for Ben.
    o.ok(&o.ben, "forwarding.clear", json!({})).await;
    let next = o
        .send(&o.ada, json!({ "to": [o.ben.actor()] }))
        .await
        .unwrap()
        .id;
    assert!(!o.fall_due(&o.ben, next, "delivery").await);
}

#[tokio::test]
async fn signatures_and_templates_are_kept_for_their_owner() {
    let o = org().await;
    let container = o.container().await;
    let (ben_box, _) = o.mailbox(&o.ben).await;
    let body = text("Ben, Engineering");
    o.ok(
        &o.ben,
        "signature.save",
        json!({ "mailbox": ben_box.to_string(), "body": body }),
    )
    .await;
    assert!(matches!(
        o.act(
            &o.cy,
            "signature.save",
            json!({ "mailbox": ben_box.to_string(), "body": body })
        )
        .await,
        Err(Error::Denied { .. })
    ));
    let template = ObjectId::generate().to_string();
    o.ok(
        &o.ben,
        "template.save",
        json!({ "id": template, "name": "Weekly", "subject": "Weekly update" }),
    )
    .await;
    let kept = o.kind(&o.ben, container, &mail_kind("signature")).await;
    assert_eq!(kept[0].key, ben_box.to_string());
    assert_eq!(
        o.kind(&o.ben, container, &mail_kind("template"))
            .await
            .len(),
        1
    );
    assert!(
        o.kind(&o.cy, container, &mail_kind("template"))
            .await
            .is_empty()
    );
    o.ok(&o.ben, "template.delete", json!({ "id": template }))
        .await;
    assert!(
        o.kind(&o.ben, container, &mail_kind("template"))
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn mail_to_an_outside_address_names_its_contact_and_tells_nobody() {
    let o = org().await;
    o.mailbox(&o.ada).await;
    let id = ObjectId::generate();
    let input = json!({
        "id": id.to_string(),
        "subject": "Hello",
        "to": [" Grace@Example.org "],
        "cc": [o.ben.actor()],
        "bcc": ["linus@example.org"],
    });
    // Mail to outside addresses goes only from a mailbox with an address outside (decision
    // 0099).
    let refusal = refused(o.act(&o.ada, "mail.send", input.clone()).await);
    assert!(refusal.contains("external address"), "{refusal}");
    own_domain(&o, "acme-mail.example").await;
    o.store
        .record_mail_domain_check(&o.ada, "acme-mail.example", &json!({}), true)
        .await
        .unwrap();
    for (who, local) in [(&o.ada, "ada"), (&o.ben, "ben"), (&o.cy, "cy")] {
        o.store
            .add_mail_address(
                &o.ada,
                &format!("{local}@acme-mail.example"),
                scribant_store::AddressTarget::User(who.actor()),
            )
            .await
            .unwrap();
    }
    o.ok(&o.ada, "mail.send", input).await;

    // Each address stands for its contact, found or made; the item names the contacts, and
    // grants them nothing.
    let address = |text: &str| scribant_model::EmailAddress::parse(text).unwrap();
    let grace = o
        .store
        .find_contact(&o.ada, &address("grace@example.org"), None)
        .await
        .unwrap();
    let linus = o
        .store
        .find_contact(&o.ada, &address("linus@example.org"), None)
        .await
        .unwrap();
    let whole = o.reads(&o.ada, id).await.unwrap();
    assert_eq!(ids(whole.body.get("to")), [grace.id]);
    assert_eq!(ids(whole.body.get("bcc")), [linus.id]);
    let grants = o.store.grants_on(&o.ada, id).await.unwrap();
    assert!(
        grants
            .iter()
            .all(|g| g.principal != grace.id && g.principal != linus.id)
    );

    // Ben reads it, sees Grace and not the Bcc line, and is told once; nobody else is told.
    let to_ben = o.reads(&o.ben, id).await.unwrap();
    assert_eq!(ids(to_ben.body.get("to")), [grace.id]);
    assert!(to_ben.body.get("bcc").is_none());
    assert_eq!(o.told(&o.ben, id).await, ["mail"]);
    assert!(o.told(&o.ada, id).await.is_empty());

    // Ben may name Grace by her id, which he has seen; Cy, who has not, may not, nor Linus.
    o.send(&o.ben, json!({ "to": [grace.id] })).await.unwrap();
    for hidden in [grace.id, linus.id] {
        let refusal = refused(o.send(&o.cy, json!({ "to": [hidden] })).await);
        assert!(refusal.contains("not a person"), "{refusal}");
    }
    // An address that is not one is refused, saying why.
    let refusal = refused(o.send(&o.cy, json!({ "to": ["grace@"] })).await);
    assert!(refusal.contains("after the `@`"), "{refusal}");

    // A draft keeps an address as its contact, as sending will name it.
    let container = o.container().await;
    let draft = json!({ "id": ObjectId::generate().to_string(), "to": ["new@example.org"] });
    o.ok(&o.cy, "draft.save", draft).await;
    let kept = o.kind(&o.cy, container, &mail_kind("draft")).await;
    let named = ids(kept[0].value.get("to"));
    let found = o.store.contacts(&o.cy, &named).await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].address.as_str(), "new@example.org");
}

/// Adds `name` as a mail domain of the org, as the server would; the store never opens the
/// key, so any bytes stand in for it.
async fn own_domain(o: &Org, name: &str) {
    o.store
        .add_org_file_key(
            o.ada.org(),
            &scribant_store::SealedFileKey {
                version: 1,
                sealed: vec![1; 60],
            },
        )
        .await
        .unwrap();
    let new = scribant_store::NewMailDomain {
        id: uuid::Uuid::now_v7(),
        name: name.to_owned(),
        dkim: scribant_store::NewDkimKey {
            selector: "scribant-202611".into(),
            public_key: vec![0x30, 1, 2, 3],
            sealed: vec![7; 40],
            key_version: 1,
        },
    };
    o.store.add_mail_domain(&o.ada, &new).await.unwrap();
}

#[tokio::test]
async fn mail_to_one_of_the_orgs_own_addresses_stays_inside() {
    let o = org().await;
    let support = o.group("Support", &[&o.ben]).await;
    let made = json!({ "address": "support", "name": "Support", "group": support });
    let created = o.ok(&o.ada, "mailbox.create", made).await;
    let inbox = id_of(&created["mailbox"]);
    let audience = principal_of(&created["mailbox"]["audience"]);
    own_domain(&o, "acme-mail.example").await;
    o.store
        .add_mail_address(
            &o.ada,
            "help@acme-mail.example",
            scribant_store::AddressTarget::Mailbox(inbox),
        )
        .await
        .unwrap();

    // Cy writes to help@ by its address: it goes to Support's mailbox, as if addressed to it,
    // and no contact is made for it.
    let id = ObjectId::generate();
    o.ok(
        &o.cy,
        "mail.send",
        json!({ "id": id.to_string(), "subject": "Printer", "to": ["Help@Acme-Mail.example"] }),
    )
    .await;
    let sent = o.reads(&o.cy, id).await.unwrap();
    assert_eq!(ids(sent.body.get("to")), [audience]);
    assert_eq!(o.told(&o.ben, id).await, ["mail"]);

    // A draft names the mailbox too.
    let container = o.container().await;
    let draft = json!({ "id": ObjectId::generate().to_string(), "to": ["help@acme-mail.example"] });
    o.ok(&o.cy, "draft.save", draft).await;
    let kept = o.kind(&o.cy, container, &mail_kind("draft")).await;
    assert_eq!(ids(kept[0].value.get("to")), [audience]);

    // An address on the org's own domain that no mailbox has is refused, never made a contact:
    // mail to it would go out and come back in.
    let refusal = refused(
        o.send(&o.cy, json!({ "to": ["nobody@acme-mail.example"] }))
            .await,
    );
    assert!(refusal.contains("own mail domains"), "{refusal}");
    let address = scribant_model::EmailAddress::parse("nobody@acme-mail.example").unwrap();
    assert!(o.store.find_contact(&o.cy, &address, None).await.is_err());
}

/// Mail from `from` outside, to `to` at one of the org's addresses, as the gateway hands it
/// over: its original's blob already stored.
fn from_outside(from: &str, to: &str, automatic: bool) -> scribant_store::ReceivedMail {
    let address = |text: &str| scribant_model::EmailAddress::parse(text).unwrap();
    let content = b"From: someone\r\n\r\nHello";
    scribant_store::ReceivedMail {
        from: scribant_store::Named {
            address: address(from),
            name: None,
        },
        to: vec![scribant_store::Named {
            address: address(to),
            name: None,
        }],
        cc: vec![],
        reply_to: Vec::new(),
        recipients: vec![address(to)],
        subject: "Order 1234".into(),
        body: scribant_model::rich_text::from_plain("Where is my order?").0,
        message_id: Some(format!("{}@outside.example", uuid::Uuid::now_v7())),
        answers: vec![],
        checks: "spf=pass dkim=pass dmarc=pass; score=0.0".into(),
        quarantine: None,
        original: scribant_store::ReceivedFile {
            blob: scribant_store::NewBlob {
                id: uuid::Uuid::now_v7(),
                sha256: ring::digest::digest(&ring::digest::SHA256, content)
                    .as_ref()
                    .try_into()
                    .unwrap(),
                size: content.len() as u64,
                data_key: vec![9; 40],
                key_version: 1,
            },
            name: "message.eml".into(),
            media_type: "message/rfc822".into(),
        },
        html: None,
        remote_images: vec![],
        attachments: vec![],
        more_attachments: 0,
        automatic,
    }
}

#[tokio::test]
async fn forwarding_rules_and_out_of_office_name_outside_addresses() {
    let o = org().await;
    own_domain(&o, "acme-mail.example").await;
    o.store
        .record_mail_domain_check(&o.ada, "acme-mail.example", &json!({}), true)
        .await
        .unwrap();
    o.store
        .add_mail_address(
            &o.ada,
            "ben@acme-mail.example",
            scribant_store::AddressTarget::User(o.ben.actor()),
        )
        .await
        .unwrap();

    // Mail is forwarded outside only from a mailbox with an outside address (decision 0099).
    let outside = json!({ "to": ["helper@outside.example"] });
    let refusal = refused(o.act(&o.cy, "forwarding.set", outside.clone()).await);
    assert!(refusal.contains("external address"), "{refusal}");
    o.ok(&o.ben, "forwarding.set", outside).await;
    // A rule names an outside sender by address.
    o.ok(
        &o.ben,
        "rule.save",
        json!({ "id": ObjectId::generate().to_string(), "from": ["Grace@Outside.example"], "star": true }),
    )
    .await;
    o.ok(
        &o.ben,
        "away.set",
        json!({ "starts": "2026-01-01T00:00:00Z", "ends": "2099-01-01T00:00:00Z", "subject": "Away" }),
    )
    .await;

    let o = &o;
    let received = async |automatic| {
        o.store
            .receive_mail(
                o.ada.org(),
                from_outside("grace@outside.example", "ben@acme-mail.example", automatic),
            )
            .await
            .unwrap()
            .item
    };
    let auto = |item: &Object| item.body["auto"].as_str().map(str::to_owned);
    let by_ben = async |kind: &str| {
        o.sent_by(&o.ben, &o.ben)
            .await
            .into_iter()
            .filter(|i| auto(i).as_deref() == Some(kind))
            .collect::<Vec<_>>()
    };

    // Mail sent by itself is filed and forwarded, and never answered.
    let list = received(true).await;
    assert_eq!(list.body["automatic"], json!(true));
    assert!(o.fall_due(&o.ben, list.id, "delivery").await);
    assert_eq!(o.kind(&o.ben, list.id, &mail_kind("flag")).await.len(), 1);
    assert!(by_ben("away").await.is_empty());
    let forwarded = by_ben("forwarded").await;
    assert_eq!(forwarded.len(), 1);
    let helper = o
        .store
        .find_contact(
            &o.ben,
            &scribant_model::EmailAddress::parse("helper@outside.example").unwrap(),
            None,
        )
        .await
        .unwrap();
    assert_eq!(ids(forwarded[0].body.get("to")), [helper.id]);

    // A person's mail is answered, outside.
    let person = received(false).await;
    assert!(person.body.get("automatic").is_none());
    assert!(o.fall_due(&o.ben, person.id, "delivery").await);
    let away = by_ben("away").await;
    assert_eq!(away.len(), 1);
    assert_eq!(
        ids(away[0].body.get("to")),
        ids(person.body.get("from").map(|f| json!([f])).as_ref())
    );
}

/// Mail held in quarantine is let through or deleted by its mailbox's people, for everyone it
/// reached, once; and a person loads a domain's images without asking (decision 0100).
#[tokio::test]
async fn held_mail_is_released_or_deleted_by_its_mailboxs_people() {
    let o = org().await;
    own_domain(&o, "acme-mail.example").await;
    o.store
        .record_mail_domain_check(&o.ada, "acme-mail.example", &json!({}), true)
        .await
        .unwrap();
    o.store
        .add_mail_address(
            &o.ada,
            "ben@acme-mail.example",
            scribant_store::AddressTarget::User(o.ben.actor()),
        )
        .await
        .unwrap();
    let o = &o;
    let held = async || {
        let mut mail = from_outside("grace@outside.example", "ben@acme-mail.example", false);
        mail.quarantine = Some(scribant_store::Quarantine::Spam);
        o.store.receive_mail(o.ada.org(), mail).await.unwrap().item
    };

    // Mail that is not held is neither released nor deleted so.
    let fine = o
        .store
        .receive_mail(
            o.ada.org(),
            from_outside("grace@outside.example", "ben@acme-mail.example", false),
        )
        .await
        .unwrap()
        .item;
    for action in ["held.release", "held.delete"] {
        let refusal = refused(o.act(&o.ben, action, json!({ "item": fine.id })).await);
        assert!(refusal.contains("not in quarantine"), "{refusal}");
    }

    // Someone it was not sent to cannot see it, so cannot release it.
    let first = held().await;
    assert!(
        o.act(&o.cy, "held.release", json!({ "item": first.id }))
            .await
            .is_err()
    );
    o.ok(&o.ben, "held.release", json!({ "item": first.id }))
        .await;
    assert_eq!(
        o.kind(&o.ben, first.id, &mail_kind("released")).await.len(),
        1
    );
    // Once; and released, it is deleted as other mail is.
    assert!(
        o.act(&o.ben, "held.release", json!({ "item": first.id }))
            .await
            .is_err()
    );
    assert!(
        o.act(&o.ben, "held.delete", json!({ "item": first.id }))
            .await
            .is_err()
    );

    // Deleted, it goes to the trash at once.
    let second = held().await;
    o.ok(&o.ben, "held.delete", json!({ "item": second.id }))
        .await;
    let gone = o.store.get(&o.ada, second.id).await;
    assert!(
        matches!(&gone, Ok(object) if object.state != scribant_model::State::Live) || gone.is_err(),
        "{gone:?}"
    );
    assert!(
        o.act(&o.ben, "held.release", json!({ "item": second.id }))
            .await
            .is_err()
    );

    // Images from a domain, always, until asked again.
    o.ok(
        &o.ben,
        "images.always",
        json!({ "domain": "Northwind.Example" }),
    )
    .await;
    let container = o.store.mail_container(&o.ben).await.unwrap();
    let images = o.kind(&o.ben, container.id, &mail_kind("images")).await;
    assert_eq!(images.len(), 1);
    assert_eq!(images[0].key, "northwind.example");
    o.ok(
        &o.ben,
        "images.ask",
        json!({ "domain": "northwind.example" }),
    )
    .await;
    assert!(
        o.kind(&o.ben, container.id, &mail_kind("images"))
            .await
            .is_empty()
    );
    assert!(
        o.act(&o.ben, "images.always", json!({ "domain": "nowhere" }))
            .await
            .is_err()
    );
}

impl Org {
    /// The ticket `who` sees on `item` in `mailbox`.
    async fn ticket(
        &self,
        who: &PermissionContext,
        item: ObjectId,
        mailbox: ObjectId,
    ) -> Option<Value> {
        self.kind(who, item, &mail_kind("ticket"))
            .await
            .into_iter()
            .find(|a| a.key == mailbox.to_string())
            .map(|a| a.value)
    }

    /// The title of what `who` was last told about `object` by an app.
    async fn told_title(&self, who: &PermissionContext, object: ObjectId) -> Option<String> {
        self.kind(who, object, &builtin::notification())
            .await
            .into_iter()
            .filter(|a| a.holder == Some(who.actor()) && a.value["trigger"] == json!("app"))
            .map(|a| {
                format!(
                    "{} — {}",
                    a.value["title"].as_str().unwrap_or(""),
                    a.value["text"].as_str().unwrap_or("")
                )
            })
            .next_back()
    }
}

#[tokio::test]
async fn customer_mail_in_a_support_mailbox_is_a_ticket_with_notes_never_sent() {
    let o = org().await;
    own_domain(&o, "acme-mail.example").await;
    o.store
        .record_mail_domain_check(&o.ada, "acme-mail.example", &json!({}), true)
        .await
        .unwrap();
    let team = o.group("Support", &[&o.ben, &o.cy]).await;
    let made = json!({ "address": "support", "name": "Support", "group": team });
    let created = o.ok(&o.ada, "mailbox.create", made).await;
    let inbox = id_of(&created["mailbox"]);
    let audience = principal_of(&created["mailbox"]["audience"]);
    o.store
        .add_mail_address(
            &o.ada,
            "help@acme-mail.example",
            scribant_store::AddressTarget::Mailbox(inbox),
        )
        .await
        .unwrap();

    // Only an Owner or Admin turns support on, and it needs a key to number tickets after.
    let on = json!({ "mailbox": inbox.to_string(), "support": true });
    assert!(matches!(
        o.act(&o.ben, "mailbox.update", on.clone()).await,
        Err(Error::Denied { .. })
    ));
    assert!(o.act(&o.ada, "mailbox.update", on).await.is_err());
    let keyed = json!({ "mailbox": inbox.to_string(), "support": true, "ticket_key": "Help" });
    o.ok(&o.ada, "mailbox.update", keyed).await;

    // Each customer's first mail opens a ticket, numbered in the mailbox; mail sent by itself
    // opens none.
    let receive = |mail| async {
        o.store
            .receive_mail(o.ada.org(), mail)
            .await
            .unwrap()
            .item
            .id
    };
    let first = receive(from_outside(
        "grace@outside.example",
        "help@acme-mail.example",
        false,
    ))
    .await;
    let second = receive(from_outside(
        "hal@outside.example",
        "help@acme-mail.example",
        false,
    ))
    .await;
    let auto = receive(from_outside(
        "bot@outside.example",
        "help@acme-mail.example",
        true,
    ))
    .await;
    let ticket = o.ticket(&o.ben, first, inbox).await.unwrap();
    assert_eq!(ticket["key"], json!("HELP"));
    assert_eq!(ticket["number"], json!(1));
    assert_eq!(ticket["status"], json!("new"));
    assert_eq!(ticket["priority"], json!("normal"));
    assert_eq!(
        o.ticket(&o.cy, second, inbox).await.unwrap()["number"],
        json!(2)
    );
    assert!(o.ticket(&o.ben, auto, inbox).await.is_none());

    // Ben takes it by claiming it. Cy raises its priority, and Ben, its assignee, hears.
    let about = json!({ "item": first.to_string(), "mailbox": inbox.to_string() });
    o.ok(&o.ben, "mail.claim", about.clone()).await;
    let mut raise = about.clone();
    raise["priority"] = json!("high");
    o.ok(&o.cy, "ticket.set", raise.clone()).await;
    assert_eq!(
        o.ticket(&o.ben, first, inbox).await.unwrap()["priority"],
        json!("high")
    );
    assert_eq!(
        o.told_title(&o.ben, first).await.as_deref(),
        Some("HELP-1: Order 1234 — Priority: high")
    );
    // Only the mailbox's people change tickets, and only to a status or priority there is.
    assert!(matches!(
        o.act(&o.dee, "ticket.set", raise).await,
        Err(Error::NotFound | Error::Denied { .. })
    ));
    let mut wrong = about.clone();
    wrong["status"] = json!("closed");
    assert!(refused(o.act(&o.cy, "ticket.set", wrong).await).contains("status"));

    // Cy writes an internal note: only the mailbox's people read it, it is never sent, and
    // Ben hears of it.
    let note = o
        .send(
            &o.cy,
            json!({ "from": inbox.to_string(), "to": [audience], "reply_to": first.to_string(), "note": true }),
        )
        .await
        .unwrap();
    assert_eq!(note.body["note"], json!(true));
    assert!(o.reads(&o.ben, note.id).await.is_some());
    assert!(o.reads(&o.dee, note.id).await.is_none());
    assert!(
        o.store
            .outgoing_mail(o.ada.org(), note.id)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        o.told_title(&o.ben, first).await.as_deref(),
        Some("HELP-1: Order 1234 — Internal note")
    );
    assert_eq!(
        o.ticket(&o.ben, first, inbox).await.unwrap()["status"],
        json!("new")
    );
    // A note goes to the ticket's mailbox alone, in a ticket.
    for fields in [
        json!({ "to": [audience, "grace@outside.example"], "reply_to": first.to_string(), "note": true }),
        json!({ "to": [audience], "cc": [o.dee.actor()], "reply_to": first.to_string(), "note": true }),
        json!({ "to": [audience], "reply_to": auto.to_string(), "note": true }),
        json!({ "to": [audience], "note": true }),
    ] {
        assert!(o.send(&o.cy, fields.clone()).await.is_err(), "{fields}");
    }

    // Ben answers the customer: it is sent, and the ticket waits on them.
    let reply = o
        .send(
            &o.ben,
            json!({ "from": inbox.to_string(), "to": ["grace@outside.example"], "reply_to": first.to_string() }),
        )
        .await
        .unwrap();
    assert!(
        o.store
            .outgoing_mail(o.ada.org(), reply.id)
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(
        o.ticket(&o.ben, first, inbox).await.unwrap()["status"],
        json!("waiting")
    );
    // Claiming through any item of the ticket claims the ticket, which Ben holds.
    let later = json!({ "item": reply.id.to_string(), "mailbox": inbox.to_string() });
    assert!(refused(o.act(&o.cy, "mail.claim", later).await).contains("claimed"));

    // Solved; the customer's answer opens it again, the same ticket. An automatic answer
    // does not.
    let mut solve = about.clone();
    solve["status"] = json!("solved");
    o.ok(&o.ben, "ticket.set", solve).await;
    let answer = |automatic| {
        let mut mail = from_outside("grace@outside.example", "help@acme-mail.example", automatic);
        mail.answers = vec![scribant_store::message_id_of(reply.id, "acme-mail.example")];
        mail
    };
    let away = receive(answer(true)).await;
    assert!(o.ticket(&o.ben, away, inbox).await.is_none());
    assert_eq!(
        o.ticket(&o.ben, first, inbox).await.unwrap()["status"],
        json!("solved")
    );
    let again = receive(answer(false)).await;
    let reopened = o.ticket(&o.ben, first, inbox).await.unwrap();
    assert_eq!(reopened["status"], json!("open"));
    assert_eq!(reopened["number"], json!(1));
    assert!(o.ticket(&o.ben, again, inbox).await.is_none());
}
