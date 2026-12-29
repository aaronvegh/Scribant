//! Mail's access in the store (spec 8.3, 4.12, decision 0065), against a real PostgreSQL: the
//! Mail container, personal mailboxes made on first use, role mailboxes linked to a group, and
//! mail addressed to mailboxes' audiences, Bcc hidden.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::{World, world};
use scribant_authz::GrantRefusal;
use scribant_model::{Namespace, Object, ObjectId, PrincipalId, RoleName, builtin};
use scribant_store::{Mailbox, NewObject, PermissionContext, RoleMailboxChange, Scope, StoreError};
use serde_json::{Value, json};
use sqlx::Connection as _;

fn link(group: PrincipalId) -> RoleMailboxChange {
    RoleMailboxChange {
        group: Some(group),
        ..RoleMailboxChange::default()
    }
}

fn mail(ctx: &PermissionContext) -> PermissionContext {
    let app: Namespace = builtin::MAIL_APP.parse().unwrap();
    PermissionContext::for_app(ctx.org(), ctx.actor(), app)
}

struct Org {
    w: World,
    ada: PermissionContext,
    ben: PermissionContext,
    cy: PermissionContext,
    dee: PermissionContext,
}

async fn org() -> Org {
    let w = world().await;
    let mut ctx = Vec::new();
    for name in ["Ben", "Cy", "Dee"] {
        let id = w.store.create_user(&w.ctx, name).await.unwrap();
        ctx.push(w.ctx_as(id));
    }
    let [ben, cy, dee] = <[PermissionContext; 3]>::try_from(ctx).unwrap();
    Org {
        ada: w.ctx.clone(),
        ben,
        cy,
        dee,
        w,
    }
}

impl Org {
    async fn mailbox(&self, who: &PermissionContext) -> Mailbox {
        self.w
            .store
            .personal_mailbox(&self.ada, who.actor())
            .await
            .unwrap()
    }

    /// `from` sends mail from their own mailbox, addressed to audiences.
    async fn send(
        &self,
        from: &PermissionContext,
        to: &[PrincipalId],
        bcc: &[PrincipalId],
    ) -> Result<Object, StoreError> {
        let container = self.w.store.mail_container(from).await.unwrap();
        let sender = self.w.store.personal_mailbox(from, from.actor()).await?;
        let new = NewObject::new(
            builtin::mail_item(),
            container.id,
            json!({ "subject": "Plans", "from": sender.audience, "to": to, "bcc": bcc }),
        );
        self.w.store.create(&mail(from), new).await
    }

    async fn reads(&self, who: &PermissionContext, id: ObjectId) -> Option<Object> {
        match self.w.store.get(who, id).await {
            Ok(object) => Some(object),
            Err(StoreError::NotFound(_)) => None,
            Err(e) => panic!("{e}"),
        }
    }
}

fn ids(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|a| a.iter().map(|v| v.as_str().unwrap().to_owned()).collect())
        .unwrap_or_default()
}

#[tokio::test]
async fn the_mail_container_is_made_once_and_holds_only_mail_from_members() {
    let o = org().await;
    let container = o.w.store.mail_container(&o.ben).await.unwrap();
    assert_eq!(container.type_ref.name, builtin::mail_container());
    assert_eq!(container.parent, Some(o.w.root));
    assert_eq!(
        o.w.store.mail_container(&o.cy).await.unwrap().id,
        container.id
    );
    // Everyone views it, and holds it with the root, as they do the Attachments container:
    // a member's device keeps their drafts, folders and labels on it. Nobody grants on it.
    assert!(o.reads(&o.dee, container.id).await.is_some());
    let attachments = o.w.store.attachments_container(&o.ben).await.unwrap();
    let mut reader = o.w.store.reader(&o.dee).await.unwrap();
    let held = reader.visible(&[Scope::Container(o.w.root)]).await.unwrap();
    reader.finish().await.unwrap();
    for fixed in [container.id, attachments.id] {
        assert!(held.iter().any(|object| object.id == fixed));
    }
    let manager: RoleName = "coldline.manager".parse().unwrap();
    let refused =
        o.w.store
            .grant(&o.ada, container.id, o.ben.actor(), &manager, None, None)
            .await;
    assert!(matches!(
        refused,
        Err(StoreError::Grant(GrantRefusal::Root))
    ));
    // A mailbox is never made through `create`, even by the Mail app for an Owner.
    let ben = o.mailbox(&o.ben).await;
    let forged = NewObject::new(
        builtin::mail_mailbox(),
        container.id,
        json!({ "kind": "personal", "user": o.ada.actor(), "audience": ben.audience }),
    );
    assert!(matches!(
        o.w.store.create(&mail(&o.ada), forged).await,
        Err(StoreError::Forbidden { .. })
    ));
    // Mail is the Mail app's to write.
    let new = NewObject::new(
        builtin::mail_item(),
        container.id,
        json!({ "subject": "Plans", "from": ben.audience }),
    );
    assert!(matches!(
        o.w.store.create(&o.ben, new).await,
        Err(StoreError::AppOwned { .. })
    ));
}

#[tokio::test]
async fn a_personal_mailbox_is_made_when_first_needed_and_only_its_audience_sees_it() {
    let o = org().await;
    // Ada addresses Ben before he has used Mail: his mailbox is made for him.
    let ben = o.mailbox(&o.ben).await;
    assert_eq!(
        o.w.store
            .personal_mailbox(&o.ben, o.ben.actor())
            .await
            .unwrap(),
        ben
    );
    let object = o.reads(&o.ben, ben.id).await.unwrap();
    assert_eq!(object.body["kind"], json!("personal"));
    assert_eq!(object.body["user"], json!(o.ben.actor()));
    assert_eq!(object.owner, o.ben.actor());
    assert!(o.reads(&o.cy, ben.id).await.is_none());
    assert!(
        o.w.store
            .can(&o.ben, ben.id, &"manage".parse().unwrap())
            .await
            .unwrap()
    );

    // The directory lists it as Ben's address, and nobody changes its audience as a group.
    let directory = o.w.store.directory(&o.cy).await.unwrap();
    let entry = directory
        .groups
        .iter()
        .find(|g| g.id == ben.audience)
        .unwrap();
    let listed = entry.mailbox.as_ref().unwrap();
    assert_eq!((listed.id, listed.user), (ben.id, Some(o.ben.actor())));
    for change in [
        o.w.store
            .add_to_group(&o.ada, ben.audience, o.cy.actor())
            .await,
        o.w.store
            .remove_from_group(&o.ada, ben.audience, o.ben.actor())
            .await,
    ] {
        assert!(matches!(change, Err(StoreError::MailboxMembers)));
    }
    assert!(matches!(
        o.w.store.create_group(&o.ada, "support@").await,
        Err(StoreError::InvalidName(_))
    ));

    // Someone disabled before they had a mailbox is given none.
    o.w.store
        .set_user_active(&o.ada, o.dee.actor(), false)
        .await
        .unwrap();
    assert!(
        o.w.store
            .personal_mailbox(&o.ada, o.dee.actor())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn mail_reaches_its_addressees_and_bcc_shows_each_only_themselves() {
    let o = org().await;
    let (ben, cy) = (o.mailbox(&o.ben).await, o.mailbox(&o.cy).await);
    let ada = o.mailbox(&o.ada).await;
    let item = o
        .send(&o.ada, &[ben.audience], &[cy.audience])
        .await
        .unwrap();

    // Ada sees it whole; Ben sees no Bcc; Cy sees only herself in it; Dee sees nothing.
    let whole = o.reads(&o.ada, item.id).await.unwrap();
    assert_eq!(ids(whole.body.get("bcc")), [cy.audience.to_string()]);
    assert_eq!(whole.body["from"], json!(ada.audience));
    let to_ben = o.reads(&o.ben, item.id).await.unwrap();
    assert!(to_ben.body.get("bcc").is_none());
    assert_eq!(ids(to_ben.body.get("to")), [ben.audience.to_string()]);
    let to_cy = o.reads(&o.cy, item.id).await.unwrap();
    assert_eq!(ids(to_cy.body.get("bcc")), [cy.audience.to_string()]);
    assert!(o.reads(&o.dee, item.id).await.is_none());
    // Recipients comment; they do not edit what was sent.
    assert!(
        o.w.store
            .can(&o.ben, item.id, &"comment".parse().unwrap())
            .await
            .unwrap()
    );
    assert!(
        !o.w.store
            .can(&o.ben, item.id, &"edit".parse().unwrap())
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn a_role_mailbox_is_read_by_its_linked_groups_members_past_mail_included() {
    let o = org().await;
    let support = o.w.store.create_group(&o.ada, "Support").await.unwrap();
    let billing = o.w.store.create_group(&o.ada, "Billing").await.unwrap();
    o.w.store
        .add_to_group(&o.ada, support, o.ben.actor())
        .await
        .unwrap();
    o.w.store
        .add_to_group(&o.ada, billing, o.cy.actor())
        .await
        .unwrap();

    // Only an Owner or Admin, and only through the Mail app.
    assert!(matches!(
        o.w.store
            .create_role_mailbox(&o.ada, "support", "Support", support)
            .await,
        Err(StoreError::AppOwned { .. })
    ));
    assert!(matches!(
        o.w.store
            .create_role_mailbox(&mail(&o.ben), "support", "Support", support)
            .await,
        Err(StoreError::Forbidden { .. })
    ));
    let inbox =
        o.w.store
            .create_role_mailbox(&mail(&o.ada), "support", "Support", support)
            .await
            .unwrap();
    assert!(matches!(
        o.w.store
            .create_role_mailbox(&mail(&o.ada), "support", "Again", billing)
            .await,
        Err(StoreError::InvalidName(_))
    ));
    assert!(matches!(
        o.w.store
            .create_role_mailbox(&mail(&o.ada), "Not An Address", "x", billing)
            .await,
        Err(StoreError::Body(_))
    ));
    let ben = o.mailbox(&o.ben).await;
    assert!(matches!(
        o.w.store
            .create_role_mailbox(&mail(&o.ada), "loop", "Loop", ben.audience)
            .await,
        Err(StoreError::MailboxMembers)
    ));
    let directory = o.w.store.directory(&o.dee).await.unwrap();
    let listed = directory
        .groups
        .iter()
        .find(|g| g.id == inbox.audience)
        .and_then(|g| g.mailbox.clone())
        .unwrap();
    assert_eq!(listed.address.as_deref(), Some("support"));
    assert_eq!(listed.name.as_deref(), Some("Support"));
    assert_eq!(listed.user, None);

    // Mail to support@ reaches Support's members, and its members manage the mailbox.
    let item = o.send(&o.dee, &[inbox.audience], &[]).await.unwrap();
    assert!(o.reads(&o.ben, item.id).await.is_some());
    assert!(o.reads(&o.cy, item.id).await.is_none());
    assert!(
        o.w.store
            .can(&o.ben, inbox.id, &"manage".parse().unwrap())
            .await
            .unwrap()
    );

    // Linked to Billing instead, Cy reads it, mail from before included, and Ben no longer.
    assert!(matches!(
        o.w.store
            .update_role_mailbox(&o.ada, inbox.id, &link(billing))
            .await,
        Err(StoreError::AppOwned { .. })
    ));
    assert!(matches!(
        o.w.store
            .update_role_mailbox(&mail(&o.ben), inbox.id, &link(billing))
            .await,
        Err(StoreError::Forbidden { .. })
    ));
    let relinked =
        o.w.store
            .update_role_mailbox(&mail(&o.ada), inbox.id, &link(billing))
            .await
            .unwrap();
    assert_eq!(relinked.body["group"], json!(billing));
    assert_eq!(relinked.version, 2);
    assert!(o.reads(&o.cy, item.id).await.is_some());
    assert!(o.reads(&o.ben, item.id).await.is_none());
    assert!(o.reads(&o.ben, inbox.id).await.is_none());
    // A personal mailbox is not relinked.
    assert!(matches!(
        o.w.store
            .update_role_mailbox(&mail(&o.ada), ben.id, &link(billing))
            .await,
        Err(StoreError::NotFound(_))
    ));
}

#[tokio::test]
async fn a_mailbox_changes_only_through_mail() {
    let o = org().await;
    let ben = o.mailbox(&o.ben).await;
    let object = o.reads(&o.ben, ben.id).await.unwrap();
    // Not even the Mail app, acting for the mailbox's own user, gives its audience away.
    let as_mail = mail(&o.ben);
    let changed =
        o.w.store
            .update(
                &as_mail,
                ben.id,
                object.version,
                json!({ "audience": o.cy.actor() }),
            )
            .await;
    assert!(matches!(changed, Err(StoreError::Mailbox)), "{changed:?}");
    let trashed = o.w.store.trash(&as_mail, ben.id, object.version).await;
    assert!(matches!(trashed, Err(StoreError::Mailbox)), "{trashed:?}");
    let viewer: RoleName = "coldline.viewer".parse().unwrap();
    let shared =
        o.w.store
            .grant(&as_mail, ben.id, o.cy.actor(), &viewer, None, None)
            .await;
    assert!(matches!(shared, Err(StoreError::Mailbox)), "{shared:?}");
    assert!(o.reads(&o.cy, ben.id).await.is_none());
}

#[tokio::test]
async fn a_role_mailbox_is_renamed_and_its_address_stays_unique() {
    let o = org().await;
    let support = o.w.store.create_group(&o.ada, "Support").await.unwrap();
    let help =
        o.w.store
            .create_role_mailbox(&mail(&o.ada), "help", "Help", support)
            .await
            .unwrap();
    o.w.store
        .create_role_mailbox(&mail(&o.ada), "billing", "Billing", support)
        .await
        .unwrap();
    let taken = RoleMailboxChange {
        address: Some("billing".into()),
        ..RoleMailboxChange::default()
    };
    assert!(matches!(
        o.w.store
            .update_role_mailbox(&mail(&o.ada), help.id, &taken)
            .await,
        Err(StoreError::InvalidName(_))
    ));
    let renamed = RoleMailboxChange {
        address: Some("support".into()),
        name: Some("Support desk".into()),
        ..RoleMailboxChange::default()
    };
    let object =
        o.w.store
            .update_role_mailbox(&mail(&o.ada), help.id, &renamed)
            .await
            .unwrap();
    assert_eq!(object.body["address"], json!("support"));
    assert_eq!(object.version, 2);
    let directory = o.w.store.directory(&o.dee).await.unwrap();
    let entry = directory
        .groups
        .iter()
        .find(|g| g.id == help.audience)
        .unwrap();
    assert_eq!(entry.name, "support@");
    let listed = entry.mailbox.as_ref().unwrap();
    assert_eq!(listed.address.as_deref(), Some("support"));
    assert_eq!(listed.name.as_deref(), Some("Support desk"));
    assert_eq!(listed.group, Some(support));
    // Its old address is free again.
    o.w.store
        .create_role_mailbox(&mail(&o.ada), "help", "Help", support)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_delegate_reads_the_whole_mailbox_only_while_a_delegate() {
    let o = org().await;
    let ben = o.mailbox(&o.ben).await;
    let before = o.send(&o.ada, &[ben.audience], &[]).await.unwrap();
    assert!(o.reads(&o.cy, before.id).await.is_none());

    // Only the mailbox's user names delegates, and only through Mail.
    assert!(matches!(
        o.w.store
            .set_delegates(&o.ben, ben.id, &[o.cy.actor()])
            .await,
        Err(StoreError::AppOwned { .. })
    ));
    assert!(matches!(
        o.w.store
            .set_delegates(&mail(&o.ada), ben.id, &[o.cy.actor()])
            .await,
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        o.w.store
            .set_delegates(&mail(&o.ben), ben.id, &[o.ben.actor()])
            .await,
        Err(StoreError::MailRefused(_))
    ));
    let set =
        o.w.store
            .set_delegates(&mail(&o.ben), ben.id, &[o.cy.actor(), o.dee.actor()])
            .await
            .unwrap();
    assert_eq!(set.len(), 2);

    // Ben's directory says who his delegates are; nobody else's does, not even theirs.
    let delegates_seen_by = |who: PermissionContext| {
        let store = o.w.store.clone();
        async move {
            store
                .directory(&who)
                .await
                .unwrap()
                .groups
                .into_iter()
                .find(|g| g.id == ben.audience)
                .and_then(|g| g.mailbox)
                .map(|m| m.delegates)
        }
    };
    let mut both = vec![o.cy.actor(), o.dee.actor()];
    both.sort();
    assert_eq!(delegates_seen_by(o.ben.clone()).await, Some(both));
    assert_eq!(delegates_seen_by(o.cy.clone()).await, Some(vec![]));
    assert_eq!(delegates_seen_by(o.ada.clone()).await, Some(vec![]));

    // Cy reads mail from before and after, and Ben's Bcc, and may send as Ben.
    assert!(o.reads(&o.cy, before.id).await.is_some());
    let bcc = o.send(&o.ada, &[], &[ben.audience]).await.unwrap();
    let seen = o.reads(&o.cy, bcc.id).await.unwrap();
    assert_eq!(ids(seen.body.get("bcc")), [ben.audience.to_string()]);
    assert!(o.reads(&o.cy, ben.id).await.is_some());

    // A delegate does not choose who else reads it, but may step down.
    assert!(matches!(
        o.w.store
            .set_delegates(&mail(&o.cy), ben.id, &[o.cy.actor()])
            .await,
        Err(StoreError::Forbidden { .. })
    ));
    let left =
        o.w.store
            .set_delegates(&mail(&o.dee), ben.id, &[o.cy.actor()])
            .await
            .unwrap();
    assert_eq!(left, [o.cy.actor()]);
    assert!(o.reads(&o.dee, before.id).await.is_none());

    // Taken off, Cy reads none of it any more.
    o.w.store
        .set_delegates(&mail(&o.ben), ben.id, &[])
        .await
        .unwrap();
    assert!(o.reads(&o.cy, before.id).await.is_none());
    assert!(o.reads(&o.cy, bcc.id).await.is_none());
    assert!(o.reads(&o.ben, before.id).await.is_some());
}

#[tokio::test]
async fn a_receipt_is_the_senders_alone_and_kept_once() {
    let o = org().await;
    let (ben, cy) = (o.mailbox(&o.ben).await, o.mailbox(&o.cy).await);
    let item = o
        .send(&o.ada, &[ben.audience, cy.audience], &[])
        .await
        .unwrap();
    let receipt = builtin::mail_receipt();
    let receipts = |who: PermissionContext| {
        let store = o.w.store.clone();
        let kind = receipt.clone();
        async move {
            store
                .annotations(&who, item.id)
                .await
                .unwrap()
                .into_iter()
                .filter(|a| a.kind == kind)
                .collect::<Vec<_>>()
        }
    };

    // Only through Mail; the sender's own opening is not one.
    assert!(matches!(
        o.w.store.mail_receipt(&o.ben, item.id).await,
        Err(StoreError::AppOwned { .. })
    ));
    assert!(
        !o.w.store
            .mail_receipt(&mail(&o.ada), item.id)
            .await
            .unwrap()
    );
    // While the org has receipts off (spec 10.2), none is kept.
    let set = |on| {
        o.w.store
            .set_policy(&o.w.ctx, scribant_store::Policy::MailReceipts(on))
    };
    set(false).await.unwrap();
    assert!(
        !o.w.store
            .mail_receipt(&mail(&o.ben), item.id)
            .await
            .unwrap()
    );
    assert!(receipts(o.ada.clone()).await.is_empty());
    set(true).await.unwrap();
    assert!(
        o.w.store
            .mail_receipt(&mail(&o.ben), item.id)
            .await
            .unwrap()
    );
    assert!(
        !o.w.store
            .mail_receipt(&mail(&o.ben), item.id)
            .await
            .unwrap()
    );
    assert!(matches!(
        o.w.store.mail_receipt(&mail(&o.dee), item.id).await,
        Err(StoreError::NotFound(_))
    ));

    let ada_sees = receipts(o.ada.clone()).await;
    assert_eq!(ada_sees.len(), 1);
    assert_eq!(ada_sees[0].holder, Some(o.ada.actor()));
    assert_eq!(ada_sees[0].key, o.ben.actor().to_string());
    assert!(receipts(o.ben.clone()).await.is_empty());
    assert!(receipts(o.cy.clone()).await.is_empty());
}

#[tokio::test]
async fn an_approval_is_audited_with_its_decision() {
    let o = org().await;
    let ben = o.mailbox(&o.ben).await;
    let item = o.send(&o.ada, &[ben.audience], &[]).await.unwrap();
    let approval =
        o.w.store
            .annotate(
                &mail(&o.ben),
                item.id,
                &builtin::mail_approval(),
                "",
                &json!({ "decision": "approved" }),
            )
            .await
            .unwrap();
    let mut admin = sqlx::PgConnection::connect(&o.w.admin_url).await.unwrap();
    let details: Value = sqlx::query_scalar(
        "SELECT details FROM audit.log WHERE org_id = $1 AND action = 'annotation_set' \
         ORDER BY seq DESC LIMIT 1",
    )
    .bind(o.w.ctx.org().as_uuid())
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(details["annotation"], json!(approval.id));
    assert_eq!(details["holder"], json!(o.ben.actor()));
    assert_eq!(details["value"], json!({ "decision": "approved" }));
}
