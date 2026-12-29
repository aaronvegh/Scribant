//! Mail coming in from the internet (spec 6.8, decision 0098), against a real PostgreSQL: mail
//! is routed by verified domains alone, across the instance; an item from outside is written
//! from the sender's contact, addressed to the org's mailboxes, its files its own and readable
//! by those it reaches; it joins the conversation it answers; quarantined mail waits, is
//! released once, and is deleted when its time is up.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::{CreateTestOrg as _, World, mail_domain as domain, world};
use scribant_model::{EmailAddress, Namespace, ObjectId, OrgId, PrincipalId, builtin};
use scribant_store::{
    AddressTarget, Job, JobKind, Named, NewBlob, PermissionContext, Quarantine, ReceivedFile,
    ReceivedMail, StoreError,
};
use serde_json::json;
use uuid::Uuid;

fn mail(ctx: &PermissionContext) -> PermissionContext {
    let app: Namespace = builtin::MAIL_APP.parse().unwrap();
    PermissionContext::for_app(ctx.org(), ctx.actor(), app)
}

fn address(text: &str) -> EmailAddress {
    text.parse().unwrap()
}

fn named(text: &str, name: Option<&str>) -> Named {
    Named {
        address: address(text),
        name: name.map(str::to_owned),
    }
}

/// A file as the file service would hand it over: its blob already stored.
fn file(name: &str, media_type: &str, content: &[u8]) -> ReceivedFile {
    use sha2::Digest as _;
    ReceivedFile {
        blob: NewBlob {
            id: Uuid::now_v7(),
            sha256: sha2::Sha256::digest(content).into(),
            size: content.len() as u64,
            data_key: vec![9; 40],
            key_version: 1,
        },
        name: name.to_owned(),
        media_type: media_type.to_owned(),
    }
}

fn message(recipients: &[&str]) -> ReceivedMail {
    ReceivedMail {
        from: named("grace@outside.example", Some("Grace Hopper")),
        to: vec![named("help@acme.example", None)],
        cc: vec![
            named("ben@acme.example", Some("Ben")),
            named("ann@elsewhere.example", Some("Ann")),
        ],
        reply_to: vec![],
        recipients: recipients.iter().map(|a| address(a)).collect(),
        subject: "Order 1234".into(),
        body: scribant_model::rich_text::from_plain("Where is my order?").0,
        message_id: Some(format!("{}@outside.example", Uuid::now_v7())),
        answers: vec![],
        checks: "spf=pass dkim=pass dmarc=pass; score=0.0".into(),
        quarantine: None,
        original: file(
            "message.eml",
            "message/rfc822",
            b"From: grace@outside.example\r\n\r\nWhere?",
        ),
        html: None,
        remote_images: vec!["https://cdn.outside.example/logo.png".into()],
        attachments: vec![file("invoice.pdf", "application/pdf", b"%PDF-1.7")],
        more_attachments: 0,
        automatic: false,
    }
}

/// The org with acme.example verified: Ben with ben@, and the Support role mailbox, linked to a
/// group holding Cy, at help@.
struct Org {
    ben: PrincipalId,
    cy: PrincipalId,
    dee: PrincipalId,
}

async fn org(w: &World) -> Org {
    domain(w, &w.ctx, "acme.example", true).await;
    let ben = w.store.create_user(&w.ctx, "Ben").await.unwrap();
    let cy = w.store.create_user(&w.ctx, "Cy").await.unwrap();
    let dee = w.store.create_user(&w.ctx, "Dee").await.unwrap();
    let team = w.store.create_group(&w.ctx, "Support team").await.unwrap();
    w.store.add_to_group(&w.ctx, team, cy).await.unwrap();
    let support = w
        .store
        .create_role_mailbox(&mail(&w.ctx), "support", "Support", team)
        .await
        .unwrap();
    w.store
        .add_mail_address(&w.ctx, "ben@acme.example", AddressTarget::User(ben))
        .await
        .unwrap();
    w.store
        .add_mail_address(
            &w.ctx,
            "help@acme.example",
            AddressTarget::Mailbox(support.id),
        )
        .await
        .unwrap();
    Org { ben, cy, dee }
}

/// Makes the expiry of `item`'s quarantine due, and runs it as a worker would. Returns the job.
async fn expire(w: &World, item: ObjectId) -> Job {
    let admin = sqlx::PgPool::connect(&w.admin_url).await.unwrap();
    sqlx::query(
        "UPDATE jobs SET run_at = now() - interval '1 second' \
         WHERE kind = 'expire_quarantine' AND payload->>'item' = $1",
    )
    .bind(item.to_string())
    .execute(&admin)
    .await
    .unwrap();
    loop {
        let job = w
            .store
            .claim_job(std::time::Duration::from_mins(1))
            .await
            .unwrap()
            .expect("the expiry is due");
        if job.kind == JobKind::ExpireQuarantine(item) {
            w.store.run_job(&job).await.unwrap();
            assert!(w.store.finish_job(&job).await.unwrap());
            return job;
        }
    }
}

/// How many notifications `user` holds about `item`.
async fn told(w: &World, org: OrgId, user: PrincipalId, item: ObjectId) -> i64 {
    let pool = w.raw().await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
        .bind(org.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM annotations WHERE kind = 'coldline.notification' AND holder = $1 \
         AND object_id = $2",
    )
    .bind(user.as_uuid())
    .bind(item.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    n
}

#[tokio::test]
async fn mail_is_routed_by_verified_domains_across_the_instance() {
    let w = world().await;
    domain(&w, &w.ctx, "acme.example", false).await;
    assert_eq!(
        w.store.org_for_mail_domain("acme.example").await.unwrap(),
        None
    );
    w.store
        .record_mail_domain_check(&w.ctx, "acme.example", &json!({}), true)
        .await
        .unwrap();
    assert_eq!(
        w.store.org_for_mail_domain("ACME.example").await.unwrap(),
        Some(w.ctx.org())
    );

    // Another org's verified domain routes to it, and neither sees the other's domains.
    let other = w
        .store
        .create_test_org("other.test", "Other", "Olive")
        .await
        .unwrap();
    let olive = PermissionContext::new(other.org, other.owner);
    domain(&w, &olive, "other.example", true).await;
    assert_eq!(
        w.store.org_for_mail_domain("other.example").await.unwrap(),
        Some(other.org)
    );
    assert_eq!(w.store.mail_domains(&w.ctx).await.unwrap().len(), 1);
    assert_eq!(w.store.mail_domains(&olive).await.unwrap().len(), 1);

    // A failed check, or removing it, stops the routing.
    w.store
        .record_mail_domain_check(&w.ctx, "acme.example", &json!({}), false)
        .await
        .unwrap();
    assert_eq!(
        w.store.org_for_mail_domain("acme.example").await.unwrap(),
        None
    );
    w.store
        .remove_mail_domain(&olive, "other.example")
        .await
        .unwrap();
    assert_eq!(
        w.store.org_for_mail_domain("other.example").await.unwrap(),
        None
    );
    for not_a_domain in ["", "not a domain", "a@b.example"] {
        assert_eq!(
            w.store.org_for_mail_domain(not_a_domain).await.unwrap(),
            None
        );
    }
}

#[tokio::test]
async fn mail_from_outside_reaches_its_mailboxes_from_its_senders_contact() {
    let w = world().await;
    let o = org(&w).await;
    let org = w.ctx.org();
    // Dee is a hidden recipient: the envelope reaches her mailbox, the headers do not name it.
    w.store
        .add_mail_address(&w.ctx, "dee@acme.example", AddressTarget::User(o.dee))
        .await
        .unwrap();
    let mut first = message(&["help@acme.example", "ben@acme.example", "dee@acme.example"]);
    first.message_id = Some("m1@outside.example".into());
    // She asks for answers at home. Nobody outside says where the org's own mail goes, and
    // her own address, or one said twice, says nothing new.
    first.reply_to = vec![
        named("grace@home.example", Some("Grace at home")),
        named("help@acme.example", None),
        named("grace@outside.example", None),
        named("grace@home.example", None),
        named("desk@home.example", None),
    ];
    let received = w.store.receive_mail(org, first).await.unwrap();
    let item = received.item;
    assert!(received.duplicates.is_empty());
    assert_eq!(
        item.body["answer_to"],
        json!([
            { "address": "grace@home.example", "name": "Grace at home" },
            { "address": "desk@home.example" },
        ])
    );

    // From the sender's contact, who made and owns it, and marked external.
    let grace = w
        .store
        .find_contact(&w.ctx, &address("grace@outside.example"), None)
        .await
        .unwrap();
    assert_eq!(grace.name.as_deref(), Some("Grace Hopper"));
    assert_eq!(item.body["from"], json!(grace.id));
    assert_eq!((item.created_by, item.owner), (grace.id, grace.id));
    assert_eq!(item.body["external"], json!(true));
    assert_eq!(
        item.body["remote_images"],
        json!(["https://cdn.outside.example/logo.png"])
    );
    assert_eq!(item.body["message_id"], json!("m1@outside.example"));
    assert_eq!(
        item.body["checks"],
        json!("spf=pass dkim=pass dmarc=pass; score=0.0")
    );
    assert!(item.body.get("quarantine").is_none());

    // Each person it reaches reads it, its attachment and its original; nobody else does.
    for user in [o.ben, o.cy, o.dee] {
        let ctx = w.ctx_as(user);
        let seen = w.store.get(&ctx, item.id).await.unwrap();
        assert_eq!(seen.body["subject"], json!("Order 1234"));
        for field in ["original"] {
            let file: ObjectId = seen.body[field].as_str().unwrap().parse().unwrap();
            w.store.get(&ctx, file).await.unwrap();
        }
        let attached: ObjectId = seen.body["attachments"][0]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        let file = w.store.get(&ctx, attached).await.unwrap();
        assert_eq!(file.body["name"], json!("invoice.pdf"));
        assert_eq!(file.owner, grace.id);
        assert_eq!(told(&w, org, user, item.id).await, 1, "{user}");
    }

    // Each is told by Grace's contact, and marks it read as the app does, sending it back with
    // `read`: a notification may name a contact (decision 0158).
    let kind = builtin::notification();
    let ben = w.ctx_as(o.ben);
    let mine = w
        .store
        .annotations(&ben, item.id)
        .await
        .unwrap()
        .into_iter()
        .find(|a| a.kind == kind)
        .unwrap();
    assert_eq!(mine.value["actor"], json!(grace.id));
    let mut read = mine.value.clone();
    read["read"] = json!(true);
    let marked = w
        .store
        .annotate(&ben, item.id, &kind, &mine.key, &read)
        .await
        .unwrap();
    assert_eq!(marked.value["read"], json!(true));
    let outsider = w.store.create_user(&w.ctx, "Eve").await.unwrap();
    assert!(matches!(
        w.store.get(&w.ctx_as(outsider), item.id).await,
        Err(StoreError::NotFound(_))
    ));

    // Ben, named in Cc, sees the outside address there too, and Dee hidden only to the others.
    let as_ben = w.store.get(&w.ctx_as(o.ben), item.id).await.unwrap();
    let ann = w
        .store
        .find_contact(&w.ctx, &address("ann@elsewhere.example"), None)
        .await
        .unwrap();
    assert_eq!(ann.name.as_deref(), Some("Ann"));
    assert_eq!(as_ben.body["cc"].as_array().unwrap().len(), 2);
    assert!(
        as_ben.body["cc"]
            .as_array()
            .unwrap()
            .contains(&json!(ann.id))
    );
    assert!(as_ben.body.get("bcc").is_none());
    let as_dee = w.store.get(&w.ctx_as(o.dee), item.id).await.unwrap();
    assert_eq!(as_dee.body["bcc"].as_array().unwrap().len(), 1);

    // The same content again uses the org's blob.
    let again = w
        .store
        .receive_mail(org, message(&["ben@acme.example"]))
        .await
        .unwrap();
    assert_ne!(again.item.id, item.id);
    assert_eq!(again.duplicates.len(), 2);

    // The same message sent again, as a server that missed the reply sends it, is the item
    // it made; nobody is told twice.
    let mut sent_again = message(&["ben@acme.example"]);
    sent_again.message_id = Some("m1@outside.example".into());
    let resent = w.store.receive_mail(org, sent_again).await.unwrap();
    assert_eq!(resent.item.id, item.id);
    assert_eq!(resent.duplicates.len(), 2);
    assert_eq!(told(&w, org, o.ben, item.id).await, 1);
    assert!(
        w.audit_actions(org)
            .await
            .contains(&"contact_created".to_owned())
    );
}

#[tokio::test]
async fn an_answer_joins_the_conversation_it_answers() {
    let w = world().await;
    let o = org(&w).await;
    let org = w.ctx.org();
    let mut first = message(&["ben@acme.example"]);
    first.message_id = Some("m1@outside.example".into());
    let first = w.store.receive_mail(org, first).await.unwrap().item;
    let mut second = message(&["ben@acme.example"]);
    second.message_id = Some("m2@outside.example".into());
    second.answers = vec!["unknown@x".into(), "m1@outside.example".into()];
    let second = w.store.receive_mail(org, second).await.unwrap().item;
    assert_eq!(second.body["reply_to"], json!(first.id));
    assert_eq!(second.body["conversation"], json!(first.id));
    let mut third = message(&["ben@acme.example"]);
    third.message_id = Some("m3@outside.example".into());
    third.answers = vec!["m2@outside.example".into()];
    let third = w.store.receive_mail(org, third).await.unwrap().item;
    assert_eq!(third.body["reply_to"], json!(second.id));
    assert_eq!(third.body["conversation"], json!(first.id));
    let _ = o;
}

#[tokio::test]
async fn mail_that_cannot_be_ours_is_refused() {
    let w = world().await;
    let _ = org(&w).await;
    let org = w.ctx.org();
    let mut forged = message(&["ben@acme.example"]);
    forged.from = named("ceo@acme.example", None);
    assert!(matches!(
        w.store.receive_mail(org, forged).await,
        Err(StoreError::MailRefused(_))
    ));
    assert!(matches!(
        w.store
            .receive_mail(org, message(&["nobody@acme.example"]))
            .await,
        Err(StoreError::MailRefused(_))
    ));
    assert!(matches!(
        w.store.receive_mail(org, message(&[])).await,
        Err(StoreError::MailRefused(_))
    ));
    // Nothing of a refused message is kept.
    assert_eq!(
        w.count_in(
            org,
            "SELECT count(*) AS n FROM objects WHERE type_name = 'coldline.mail.item'"
        )
        .await,
        0
    );
    assert_eq!(
        w.count_in(org, "SELECT count(*) AS n FROM external_contacts")
            .await,
        0
    );
}

#[tokio::test]
async fn quarantined_mail_waits_until_released_once_or_its_time_is_up() {
    let w = world().await;
    let o = org(&w).await;
    let org = w.ctx.org();
    let mut held = message(&["ben@acme.example", "help@acme.example"]);
    held.quarantine = Some(Quarantine::Spam);
    let item = w.store.receive_mail(org, held).await.unwrap().item;
    assert_eq!(item.body["quarantine"], json!("spam"));
    // Kept and readable, but nobody is told.
    let ben = mail(&w.ctx_as(o.ben));
    w.store.get(&ben, item.id).await.unwrap();
    assert_eq!(told(&w, org, o.ben, item.id).await, 0);
    assert_eq!(told(&w, org, o.cy, item.id).await, 0);
    assert_eq!(
        w.count_in(
            org,
            "SELECT count(*) AS n FROM jobs WHERE kind = 'expire_quarantine' \
             AND run_at > now() + interval '29 days'"
        )
        .await,
        1
    );

    // Only held mail is released; Ben releases it, once, for good.
    let fine = w
        .store
        .receive_mail(org, message(&["ben@acme.example"]))
        .await
        .unwrap()
        .item;
    let at = json!({ "at": "2026-11-21T10:00:00Z" });
    assert!(matches!(
        w.store
            .annotate(&ben, fine.id, &builtin::mail_released(), "", &at)
            .await,
        Err(StoreError::AnnotationRefused(_))
    ));
    w.store
        .annotate(&ben, item.id, &builtin::mail_released(), "", &at)
        .await
        .unwrap();
    // Delivered as if it had just arrived: Cy is told; Ben, who let it through, is not.
    assert_eq!(told(&w, org, o.cy, item.id).await, 1);
    assert_eq!(told(&w, org, o.ben, item.id).await, 0);
    assert!(matches!(
        w.store
            .annotate(&ben, item.id, &builtin::mail_released(), "", &at)
            .await,
        Err(StoreError::AnnotationRefused(_))
    ));
    assert!(matches!(
        w.store
            .clear_annotation(&ben, item.id, &builtin::mail_released(), "", None)
            .await,
        Err(StoreError::AnnotationRefused(_))
    ));
    assert!(
        w.audit_actions(org)
            .await
            .contains(&"annotation_set".to_owned())
    );
    // Someone it does not reach cannot release it.
    let mut other = message(&["help@acme.example"]);
    other.quarantine = Some(Quarantine::Forged);
    other.cc.clear();
    let other = w.store.receive_mail(org, other).await.unwrap().item;
    assert!(
        w.store
            .annotate(&ben, other.id, &builtin::mail_released(), "", &at)
            .await
            .is_err()
    );

    // When their time is up, the released one stays and the other is deleted.
    expire(&w, item.id).await;
    w.store.get(&ben, item.id).await.unwrap();
    let job_again = expire(&w, other.id).await;
    let cy = w.ctx_as(o.cy);
    let gone = w.store.get(&cy, other.id).await;
    assert!(
        matches!(&gone, Ok(o) if o.state == scribant_model::State::Trashed)
            || matches!(gone, Err(StoreError::NotFound(_))),
    );
    // Running it again does nothing.
    w.store.run_job(&job_again).await.unwrap();
    assert_eq!(told(&w, org, o.cy, other.id).await, 0);
}
