//! Grants from attachments (spec 4.5, decision 0031), against a real PostgreSQL: attaching
//! needs `share` on what is attached, gives everyone who can view the source Viewer on it, and
//! follows the source's access as it changes, Bcc included.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use common::{World, world};
use scribant_authz::{Action, CoreVerb};
use scribant_model::{LinkType, Namespace, Object, ObjectId, RoleName};
use scribant_store::{NewObject, PermissionContext, StoreError};
use serde_json::{Value, json};

const MESSAGING: &str = r#"
[type."msg.conversation"]
version = 1
parents = ["coldline.space"]
capabilities = { container = ["msg.message"] }

[type."msg.conversation".fields]
members = { kind = "list", of = { kind = "principal" }, grants = "coldline.contributor" }

[type."msg.message"]
version = 1
parents = ["msg.conversation"]

[type."msg.message".fields]
text = { kind = "text" }

[type."msg.mail"]
version = 1
parents = ["coldline.space"]

[type."msg.mail".fields]
to  = { kind = "list", of = { kind = "principal" }, grants = "coldline.commenter" }
bcc = { kind = "list", of = { kind = "principal" }, grants = "coldline.commenter", hidden = true }
"#;

struct Org {
    w: World,
    ada: PermissionContext,
    bob: PermissionContext,
    cy: PermissionContext,
    dan: PermissionContext,
    /// A box only Ada can see, holding the note she attaches.
    files: Object,
}

fn id(p: &PermissionContext) -> Value {
    json!(p.actor().to_string())
}

async fn org() -> Org {
    let w = world().await;
    let ns: Namespace = "msg".parse().unwrap();
    w.store
        .register_types(&w.ctx, &ns, MESSAGING)
        .await
        .unwrap();
    let mut people = Vec::new();
    for name in ["Bob", "Cy", "Dan"] {
        people.push(w.ctx_as(w.store.create_user(&w.ctx, name).await.unwrap()));
    }
    let files = w.new_box(w.space, "Ada's files").await;
    let files = w
        .store
        .set_inherits(&w.ctx, files.id, files.version, false, false)
        .await
        .unwrap();
    Org {
        ada: w.ctx.clone(),
        bob: people[0].clone(),
        cy: people[1].clone(),
        dan: people[2].clone(),
        files,
        w,
    }
}

impl Org {
    async fn create(
        &self,
        who: &PermissionContext,
        type_name: &str,
        parent: ObjectId,
        body: Value,
    ) -> Object {
        self.w
            .store
            .create(
                who,
                NewObject::new(type_name.parse().unwrap(), parent, body),
            )
            .await
            .unwrap()
    }

    async fn sees(&self, who: &PermissionContext, id: ObjectId) -> bool {
        self.w
            .store
            .can(who, id, &Action::Core(CoreVerb::View))
            .await
            .unwrap_or(false)
    }

    async fn current(&self, o: &Object) -> Object {
        self.w.store.get(&self.ada, o.id).await.unwrap()
    }
}

#[tokio::test]
async fn an_attachment_follows_who_is_in_the_conversation() {
    let o = org().await;
    let talk = o
        .create(
            &o.ada,
            "msg.conversation",
            o.w.space,
            json!({ "members": [id(&o.bob)] }),
        )
        .await;
    let message = o
        .create(
            &o.ada,
            "msg.message",
            talk.id,
            json!({ "text": "the plan" }),
        )
        .await;
    let file = o.w.new_note(o.files.id, json!({ "text": "plan" })).await;
    assert!(!o.sees(&o.bob, file.id).await);

    o.w.store
        .link(&o.ada, message.id, file.id, LinkType::Attachment)
        .await
        .unwrap();
    assert!(
        o.sees(&o.bob, file.id).await,
        "a member sees the attachment"
    );
    assert!(!o.sees(&o.cy, file.id).await);
    // Viewer only: Bob cannot change it.
    assert!(
        !o.w.store
            .can(&o.bob, file.id, &Action::Core(CoreVerb::Edit))
            .await
            .unwrap()
    );

    // Someone added sees it, as they see the history; someone removed loses it.
    let talk_now = o.current(&talk).await;
    o.w.store
        .update(
            &o.ada,
            talk.id,
            talk_now.version,
            json!({ "members": [id(&o.cy)] }),
        )
        .await
        .unwrap();
    assert!(o.sees(&o.cy, file.id).await);
    assert!(!o.sees(&o.bob, file.id).await);

    // Trashing the message takes it away; restoring brings it back.
    let message_now = o.current(&message).await;
    o.w.store
        .trash(&o.ada, message.id, message_now.version)
        .await
        .unwrap();
    assert!(!o.sees(&o.cy, file.id).await);
    let message_now = o.current(&message).await;
    o.w.store
        .restore(&o.ada, message.id, message_now.version)
        .await
        .unwrap();
    assert!(o.sees(&o.cy, file.id).await);

    // The grant cannot be revoked by itself: it goes with the attachment.
    let grants = o.w.store.grants_on(&o.ada, file.id).await.unwrap();
    let via = grants.iter().find(|g| g.principal == o.cy.actor()).unwrap();
    assert_eq!(via.via, Some(message.id));
    assert!(matches!(
        o.w.store.revoke(&o.ada, via.id).await,
        Err(StoreError::LinkGrant(source)) if source == message.id
    ));
    assert!(
        o.w.store
            .unlink(&o.ada, message.id, file.id, LinkType::Attachment)
            .await
            .unwrap()
    );
    assert!(!o.sees(&o.cy, file.id).await);
    assert!(
        o.w.store
            .grants_on(&o.ada, file.id)
            .await
            .unwrap()
            .is_empty()
    );
    o.w.check_boundaries().await;
}

#[tokio::test]
async fn attaching_needs_share_and_follows_the_rules_of_what_can_be_attached() {
    let o = org().await;
    let talk = o
        .create(
            &o.ada,
            "msg.conversation",
            o.w.space,
            json!({ "members": [id(&o.bob)] }),
        )
        .await;
    let message = o
        .create(&o.bob, "msg.message", talk.id, json!({ "text": "mine" }))
        .await;
    let file = o.w.new_note(o.files.id, json!({})).await;
    let viewer: RoleName = "coldline.viewer".parse().unwrap();
    o.w.store
        .grant(&o.ada, file.id, o.bob.actor(), &viewer, None, None)
        .await
        .unwrap();
    // Bob can view the file but not share it, so he may not attach it.
    assert!(matches!(
        o.w.store
            .link(&o.bob, message.id, file.id, LinkType::Attachment)
            .await,
        Err(StoreError::Grant(_))
    ));
    // A link of another kind gives nothing, and needs no `share`.
    o.w.store
        .link(&o.bob, message.id, file.id, LinkType::References)
        .await
        .unwrap();

    // Only something that holds nothing can be attached.
    let message = o
        .create(&o.ada, "msg.message", talk.id, json!({ "text": "Ada's" }))
        .await;
    assert!(matches!(
        o.w.store
            .link(&o.ada, message.id, o.files.id, LinkType::Attachment)
            .await,
        Err(StoreError::LinkRefused(_))
    ));
    // Something attached has no attachments of its own, and what has them is not attached.
    let other = o.w.new_note(o.files.id, json!({})).await;
    o.w.store
        .link(&o.ada, message.id, file.id, LinkType::Attachment)
        .await
        .unwrap();
    assert!(matches!(
        o.w.store
            .link(&o.ada, file.id, other.id, LinkType::Attachment)
            .await,
        Err(StoreError::LinkRefused(_))
    ));
    let note_in_talk_box = o.w.new_note(o.files.id, json!({})).await;
    assert!(matches!(
        o.w.store
            .link(
                &o.ada,
                note_in_talk_box.id,
                message.id,
                LinkType::Attachment
            )
            .await,
        Err(StoreError::LinkRefused(_))
    ));
}

#[tokio::test]
async fn a_bcc_recipient_sees_the_attachment_and_nobody_sees_them_in_its_access() {
    let o = org().await;
    let mail = o
        .create(
            &o.ada,
            "msg.mail",
            o.w.space,
            json!({ "to": [id(&o.bob)], "bcc": [id(&o.cy)] }),
        )
        .await;
    let file = o.w.new_note(o.files.id, json!({})).await;
    o.w.store
        .link(&o.ada, mail.id, file.id, LinkType::Attachment)
        .await
        .unwrap();
    assert!(o.sees(&o.bob, file.id).await);
    assert!(o.sees(&o.cy, file.id).await);
    assert!(!o.sees(&o.dan, file.id).await);

    let holders = |grants: Vec<scribant_store::Grant>| {
        grants.into_iter().map(|g| g.principal).collect::<Vec<_>>()
    };
    // Bob, a To recipient, does not see that Cy holds it; Cy sees only himself and Bob; Ada,
    // who sent it and owns the file, sees everyone.
    let bob_sees = holders(o.w.store.grants_on(&o.bob, file.id).await.unwrap());
    assert!(bob_sees.contains(&o.bob.actor()));
    assert!(!bob_sees.contains(&o.cy.actor()));
    let cy_sees = holders(o.w.store.grants_on(&o.cy, file.id).await.unwrap());
    assert!(cy_sees.contains(&o.cy.actor()));
    let ada_sees = holders(o.w.store.grants_on(&o.ada, file.id).await.unwrap());
    assert!(ada_sees.contains(&o.bob.actor()) && ada_sees.contains(&o.cy.actor()));
    // Cy's grant is hidden from Bob even when he tries to revoke it by id.
    let cy_grant =
        o.w.store
            .grants_on(&o.ada, file.id)
            .await
            .unwrap()
            .into_iter()
            .find(|g| g.principal == o.cy.actor())
            .unwrap();
    assert!(matches!(
        o.w.store.revoke(&o.bob, cy_grant.id).await,
        Err(StoreError::NoSuchGrant(_))
    ));
}

#[tokio::test]
async fn the_owner_of_the_source_sees_its_attachments() {
    let o = org().await;
    let talk = o
        .create(
            &o.ada,
            "msg.conversation",
            o.w.space,
            json!({ "members": [] }),
        )
        .await;
    let file = o.w.new_note(o.files.id, json!({})).await;
    o.w.store
        .link(&o.ada, talk.id, file.id, LinkType::Attachment)
        .await
        .unwrap();
    assert!(!o.sees(&o.dan, file.id).await);
    // Dan, who holds no grant anywhere, becomes the conversation's owner.
    let talk_now = o.current(&talk).await;
    o.w.store
        .transfer_owner(&o.ada, talk.id, talk_now.version, o.dan.actor())
        .await
        .unwrap();
    assert!(o.sees(&o.dan, file.id).await);
    o.w.check_boundaries().await;
}
