//! Mail going out to the internet (spec 6.8, decision 0099), against a real PostgreSQL: mail
//! that names a contact goes only from a mailbox with an outside address, and is queued with
//! the item; what is sent names Bcc recipients only among those it goes to; each outcome is
//! recorded for its recipient, and hard bounces in a row make an address undeliverable.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::{World, mail_domain, world};
use scribant_authz::ExternalMail;
use scribant_model::{EmailAddress, Namespace, ObjectId, PrincipalId, builtin};
use scribant_store::{
    AddressTarget, Delivered, JobKind, NewObject, OutgoingStatus, PermissionContext, Policy,
    StoreError,
};
use serde_json::json;

fn mail(ctx: &PermissionContext) -> PermissionContext {
    let app: Namespace = builtin::MAIL_APP.parse().unwrap();
    PermissionContext::for_app(ctx.org(), ctx.actor(), app)
}

fn address(text: &str) -> EmailAddress {
    text.parse().unwrap()
}

/// Ben, who sends; Cy, inside with no outside address; and Dee, inside at dee@.
struct Org {
    ben: PermissionContext,
    cy: PrincipalId,
    dee: PrincipalId,
}

async fn org(w: &World) -> Org {
    let ben = w.store.create_user(&w.ctx, "Ben").await.unwrap();
    let cy = w.store.create_user(&w.ctx, "Cy").await.unwrap();
    let dee = w.store.create_user(&w.ctx, "Dee").await.unwrap();
    Org {
        ben: PermissionContext::new(w.ctx.org(), ben),
        cy,
        dee,
    }
}

async fn send(w: &World, from: &PermissionContext, fields: serde_json::Value) -> ObjectId {
    let ctx = mail(from);
    let container = w.store.mail_container(&ctx).await.unwrap();
    let mailbox = w.store.personal_mailbox(&ctx, from.actor()).await.unwrap();
    let mut body = json!({ "subject": "Your order", "from": mailbox.audience });
    for (k, v) in fields.as_object().unwrap() {
        body[k] = v.clone();
    }
    let item = NewObject::new(builtin::mail_item(), container.id, body);
    match w.store.create(&ctx, item).await {
        Ok(item) => item.id,
        Err(e) => panic!("{e}"),
    }
}

async fn queued(w: &World, item: ObjectId) -> Vec<u32> {
    let admin = sqlx::PgPool::connect(&w.admin_url).await.unwrap();
    let mut attempts: Vec<i64> = sqlx::query_scalar(
        "SELECT (payload->>'attempt')::bigint FROM jobs WHERE kind = 'send_mail' AND payload->>'item' = $1",
    )
    .bind(item.to_string())
    .fetch_all(&admin)
    .await
    .unwrap();
    attempts.sort_unstable();
    attempts
        .into_iter()
        .map(|a| u32::try_from(a).unwrap())
        .collect()
}

#[tokio::test]
async fn mail_to_a_contact_goes_from_an_outside_address_and_is_queued_with_its_item() {
    let w = world().await;
    let o = org(&w).await;
    let grace = w
        .store
        .find_contact(
            &o.ben,
            &address("grace@outside.example"),
            Some("Grace Hopper"),
        )
        .await
        .unwrap();

    // Without an outside address, nothing is written.
    let ctx = mail(&o.ben);
    let container = w.store.mail_container(&ctx).await.unwrap();
    let mailbox = w.store.personal_mailbox(&ctx, o.ben.actor()).await.unwrap();
    let refused = w
        .store
        .create(
            &ctx,
            NewObject::new(
                builtin::mail_item(),
                container.id,
                json!({ "subject": "Hi", "from": mailbox.audience, "to": [grace.id] }),
            ),
        )
        .await;
    assert!(
        matches!(&refused, Err(StoreError::MailRefused(why)) if why.contains("external address")),
        "{refused:?}"
    );
    // Nor on a domain that is not verified.
    mail_domain(&w, &w.ctx, "acme.example", false).await;
    w.store
        .add_mail_address(
            &w.ctx,
            "ben@acme.example",
            AddressTarget::User(o.ben.actor()),
        )
        .await
        .unwrap();
    let refused = w
        .store
        .create(
            &ctx,
            NewObject::new(
                builtin::mail_item(),
                container.id,
                json!({ "subject": "Hi", "from": mailbox.audience, "to": [grace.id] }),
            ),
        )
        .await;
    assert!(matches!(refused, Err(StoreError::MailRefused(_))));

    w.store
        .record_mail_domain_check(&w.ctx, "acme.example", &json!({}), true)
        .await
        .unwrap();
    let item = send(&w, &o.ben, json!({ "to": [grace.id] })).await;
    assert_eq!(queued(&w, item).await, [0]);

    // Mail that stays inside is not queued.
    let inside = send(&w, &o.ben, json!({ "to": [o.cy] })).await;
    assert!(queued(&w, inside).await.is_empty());

    // The org's policy narrows who sends outside it (spec 10.2): only Owners and Admins, or
    // nobody. Mail inside is not its concern.
    let outside = |from: PermissionContext| {
        let (store, to) = (w.store.clone(), grace.id);
        async move {
            let ctx = mail(&from);
            let container = store.mail_container(&ctx).await.unwrap();
            let mailbox = store.personal_mailbox(&ctx, from.actor()).await.unwrap();
            let body = json!({ "subject": "Hi", "from": mailbox.audience, "to": [to] });
            store
                .create(
                    &ctx,
                    NewObject::new(builtin::mail_item(), container.id, body),
                )
                .await
        }
    };
    let forbidden = |r: &Result<scribant_model::Object, StoreError>| matches!(r, Err(StoreError::Forbidden { action, .. }) if action == builtin::SEND_EXTERNAL);
    let set = |who| w.store.set_policy(&w.ctx, Policy::ExternalMail(who));
    set(ExternalMail::Admins).await.unwrap();
    assert!(forbidden(&outside(o.ben.clone()).await));
    send(&w, &o.ben, json!({ "to": [o.cy] })).await;
    w.store
        .assign_org_role(&w.ctx, o.ben.actor(), scribant_authz::OrgRole::Admin)
        .await
        .unwrap();
    outside(o.ben.clone()).await.unwrap();
    set(ExternalMail::Nobody).await.unwrap();
    assert!(forbidden(&outside(o.ben.clone()).await));
    set(ExternalMail::Members).await.unwrap();
    w.store
        .remove_org_role(&w.ctx, o.ben.actor(), scribant_authz::OrgRole::Admin)
        .await
        .unwrap();
    outside(o.ben.clone()).await.unwrap();
}

#[tokio::test]
async fn what_is_sent_names_each_recipient_bcc_only_in_the_envelope() {
    let w = world().await;
    let o = org(&w).await;
    mail_domain(&w, &w.ctx, "acme.example", true).await;
    for (who, local) in [(o.ben.actor(), "ben"), (o.dee, "dee")] {
        w.store
            .add_mail_address(
                &w.ctx,
                &format!("{local}@acme.example"),
                AddressTarget::User(who),
            )
            .await
            .unwrap();
    }
    let contact = |text: &'static str, name: Option<&'static str>| {
        let (w, ben) = (&w, &o.ben);
        async move {
            w.store
                .find_contact(ben, &address(text), name)
                .await
                .unwrap()
        }
    };
    let grace = contact("grace@outside.example", Some("Grace Hopper")).await;
    let linus = contact("linus@outside.example", None).await;
    let ken = contact("ken@outside.example", None).await;
    // Mail names people by their mailboxes' audiences.
    let audience = async |user: PrincipalId| {
        w.store
            .personal_mailbox(&mail(&o.ben), user)
            .await
            .unwrap()
            .audience
    };
    let (cy, dee) = (audience(o.cy).await, audience(o.dee).await);
    let first = send(&w, &o.ben, json!({ "to": [grace.id] })).await;
    let item = send(
        &w,
        &o.ben,
        json!({
            "to": [grace.id, cy],
            "cc": [dee, ken.id],
            "bcc": [linus.id],
            "reply_to": first,
            "conversation": first,
        }),
    )
    .await;

    let out = w
        .store
        .outgoing_mail(w.ctx.org(), item)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(out.from.address, address("ben@acme.example"));
    assert_eq!(out.from.name.as_deref(), Some("Ben"));
    // Cy has no outside address, so is not shown; Dee is, at hers.
    let shown = |list: &[scribant_store::Named]| -> Vec<String> {
        list.iter().map(|n| n.address.to_string()).collect()
    };
    assert_eq!(shown(&out.to), ["grace@outside.example"]);
    assert_eq!(out.to[0].name.as_deref(), Some("Grace Hopper"));
    assert_eq!(shown(&out.cc), ["dee@acme.example", "ken@outside.example"]);
    // Linus is sent to, and named nowhere.
    let to: Vec<String> = out
        .recipients
        .iter()
        .map(|r| r.address.to_string())
        .collect();
    assert_eq!(
        to,
        [
            "grace@outside.example",
            "ken@outside.example",
            "linus@outside.example"
        ]
    );
    assert!(out.recipients.iter().all(|r| !r.done && r.attempts == 0));
    assert_eq!(out.message_id, format!("{item}@acme.example"));
    assert_eq!(out.in_reply_to, Some(format!("{first}@acme.example")));
    assert_eq!(out.references, [format!("{first}@acme.example")]);
    assert_eq!(out.subject, "Your order");

    // Outcomes are recorded for each recipient; the sender sees them.
    let next = w.store.now() + time::Duration::minutes(5);
    w.store
        .record_outgoing(
            w.ctx.org(),
            item,
            0,
            &[
                Delivered {
                    contact: grace.id,
                    status: OutgoingStatus::Sent,
                    reply: Some("250 2.0.0 Ok: queued".into()),
                },
                Delivered {
                    contact: ken.id,
                    status: OutgoingStatus::Waiting,
                    reply: Some("451 4.7.1 Try again later".into()),
                },
                Delivered {
                    contact: linus.id,
                    status: OutgoingStatus::Failed { hard: true },
                    reply: Some("550 5.1.1 No such user".into()),
                },
            ],
            Some((1, next)),
        )
        .await
        .unwrap();
    assert_eq!(queued(&w, item).await, [0, 1]);
    let marks = w.store.annotations(&o.ben, item).await.unwrap();
    let status = |id: PrincipalId| {
        marks
            .iter()
            .find(|a| a.kind == builtin::mail_outgoing() && a.key == id.to_string())
            .map(|a| a.value["status"].as_str().unwrap().to_owned())
    };
    assert_eq!(status(grace.id).as_deref(), Some("sent"));
    assert_eq!(status(ken.id).as_deref(), Some("waiting"));
    assert_eq!(status(linus.id).as_deref(), Some("failed"));
    // Only what is waiting says when it is tried next (decision 0100).
    let next_of = |id: PrincipalId| {
        marks
            .iter()
            .find(|a| a.kind == builtin::mail_outgoing() && a.key == id.to_string())
            .and_then(|a| a.value.get("next").cloned())
    };
    let when = time::OffsetDateTime::parse(
        next_of(ken.id).unwrap().as_str().unwrap(),
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap();
    assert_eq!(when.unix_timestamp(), next.unix_timestamp());
    assert_eq!(next_of(grace.id), None);
    assert_eq!(next_of(linus.id), None);
    let out = w
        .store
        .outgoing_mail(w.ctx.org(), item)
        .await
        .unwrap()
        .unwrap();
    let done: Vec<bool> = out.recipients.iter().map(|r| r.done).collect();
    assert_eq!(done, [true, false, true]);
    assert!(out.recipients.iter().all(|r| r.attempts == 1));

    // Nobody sets or clears the record by hand.
    let kind = builtin::mail_outgoing();
    let value = json!({ "status": "sent", "at": "2026-11-20T10:00:00Z" });
    let set = w
        .store
        .annotate(&mail(&o.ben), item, &kind, &linus.id.to_string(), &value)
        .await;
    assert!(
        matches!(&set, Err(StoreError::AnnotationRefused(why)) if why.contains("recorded by Scribant")),
        "{set:?}"
    );
    let cleared = w
        .store
        .clear_annotation(&mail(&o.ben), item, &kind, &linus.id.to_string(), None)
        .await;
    assert!(cleared.is_err(), "{cleared:?}");
}

#[tokio::test]
async fn three_hard_bounces_in_a_row_make_an_address_undeliverable_until_it_is_delivered_to() {
    let w = world().await;
    let o = org(&w).await;
    mail_domain(&w, &w.ctx, "acme.example", true).await;
    w.store
        .add_mail_address(
            &w.ctx,
            "ben@acme.example",
            AddressTarget::User(o.ben.actor()),
        )
        .await
        .unwrap();
    let gone = w
        .store
        .find_contact(&o.ben, &address("gone@outside.example"), None)
        .await
        .unwrap();
    let undeliverable = async |item: ObjectId| {
        w.store
            .outgoing_mail(w.ctx.org(), item)
            .await
            .unwrap()
            .unwrap()
            .recipients[0]
            .undeliverable
    };
    let mut last = None;
    for n in 0..3 {
        let item = send(&w, &o.ben, json!({ "to": [gone.id] })).await;
        assert!(!undeliverable(item).await, "before bounce {n}");
        // A bounce coming back, by the item's id.
        let at = w
            .store
            .record_bounce(
                w.ctx.org(),
                item,
                &[(
                    address("gone@outside.example"),
                    true,
                    "550 5.1.1 User unknown".into(),
                )],
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(at.mailbox, address("ben@acme.example"));
        assert_eq!(at.message_id, format!("{item}@acme.example"));
        assert!(at.news);
        last = Some(item);
    }
    let item = send(&w, &o.ben, json!({ "to": [gone.id] })).await;
    assert!(undeliverable(item).await);
    assert!(undeliverable(last.unwrap()).await);

    // A bounce for an address the item was not sent to, or an item that is not ours, does
    // nothing.
    w.store
        .record_bounce(
            w.ctx.org(),
            item,
            &[(address("other@outside.example"), true, "550".into())],
        )
        .await
        .unwrap();
    assert!(
        w.store
            .record_bounce(w.ctx.org(), ObjectId::generate(), &[])
            .await
            .unwrap()
            .is_none()
    );

    // The same failure reported again, as a relay may, counts once.
    let twice = w
        .store
        .find_contact(&o.ben, &address("twice@outside.example"), None)
        .await
        .unwrap();
    let item = send(&w, &o.ben, json!({ "to": [twice.id] })).await;
    for n in 0..3 {
        let bounced = w
            .store
            .record_bounce(
                w.ctx.org(),
                item,
                &[(address("twice@outside.example"), true, "550 5.1.1".into())],
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(bounced.news, n == 0, "report {n}");
    }
    let item = send(&w, &o.ben, json!({ "to": [twice.id] })).await;
    assert!(!undeliverable(item).await);

    // An Owner or Admin may clear the mark; nobody else.
    let refused = w.store.clear_undeliverable(&o.ben, gone.id).await;
    assert!(
        matches!(refused, Err(StoreError::Forbidden { .. })),
        "{refused:?}"
    );
    assert!(w.store.clear_undeliverable(&w.ctx, gone.id).await.unwrap());
    assert!(!undeliverable(item).await);
    assert!(!w.store.clear_undeliverable(&w.ctx, gone.id).await.unwrap());
    let nobody = w
        .store
        .clear_undeliverable(&w.ctx, PrincipalId::generate())
        .await;
    assert!(
        matches!(nobody, Err(StoreError::UnknownPrincipal(_))),
        "{nobody:?}"
    );

    // Delivered to after all, it is deliverable again.
    w.store
        .record_outgoing(
            w.ctx.org(),
            item,
            0,
            &[Delivered {
                contact: gone.id,
                status: OutgoingStatus::Sent,
                reply: None,
            }],
            None,
        )
        .await
        .unwrap();
    assert!(!undeliverable(item).await);
}

#[test]
fn bounce_addresses_name_their_item() {
    let item = ObjectId::generate();
    let at = scribant_store::bounce_address(item, "acme.example");
    let (local, domain) = at.split_once('@').unwrap();
    assert_eq!(domain, "acme.example");
    assert_eq!(scribant_store::bounced_item(local), Some(item));
    assert_eq!(scribant_store::bounced_item("bounce+nope"), None);
    assert_eq!(scribant_store::bounced_item("ben"), None);
    let _ = JobKind::SendMail { item, attempt: 0 };
}

/// The address a mailbox sends from (spec 8.3): the oldest until one is chosen. What was sent
/// before keeps the address it went out from, so that a conversation holds together for those
/// outside, who know each message by the `Message-ID` it came with.
#[tokio::test]
async fn a_mailbox_sends_from_the_address_chosen_and_conversations_hold() {
    let w = world().await;
    let o = org(&w).await;
    mail_domain(&w, &w.ctx, "old.example", true).await;
    mail_domain(&w, &w.ctx, "new.example", true).await;
    mail_domain(&w, &w.ctx, "soon.example", false).await;
    for given in ["ben@old.example", "ben@new.example", "ben@soon.example"] {
        w.store
            .add_mail_address(&w.ctx, given, AddressTarget::User(o.ben.actor()))
            .await
            .unwrap();
    }
    let sends = async || -> Vec<String> {
        w.store
            .mail_addresses(&w.ctx)
            .await
            .unwrap()
            .into_iter()
            .filter(|a| a.sends)
            .map(|a| a.address)
            .collect()
    };
    let out = async |item| {
        w.store
            .outgoing_mail(w.ctx.org(), item)
            .await
            .unwrap()
            .unwrap()
    };
    let grace = w
        .store
        .find_contact(&o.ben, &address("grace@outside.example"), None)
        .await
        .unwrap();

    // The oldest, until one is chosen.
    assert_eq!(sends().await, ["ben@old.example"]);
    let first = send(&w, &o.ben, json!({ "to": [grace.id] })).await;
    assert_eq!(out(first).await.from.address, address("ben@old.example"));

    // Not by a member, nor one that is not there, nor on a domain mail cannot go out from.
    assert!(matches!(
        w.store.send_mail_from(&o.ben, "ben@new.example").await,
        Err(StoreError::Forbidden { .. })
    ));
    assert!(matches!(
        w.store.send_mail_from(&w.ctx, "nobody@new.example").await,
        Err(StoreError::NoSuchMailAddress(_))
    ));
    assert!(matches!(
        w.store.send_mail_from(&w.ctx, "ben@soon.example").await,
        Err(StoreError::MailRefused(why)) if why.contains("verified")
    ));
    assert_eq!(sends().await, ["ben@old.example"]);

    let chosen = w
        .store
        .send_mail_from(&w.ctx, "Ben@New.example")
        .await
        .unwrap();
    assert!(chosen.sends && chosen.verified && chosen.address == "ben@new.example");
    assert_eq!(sends().await, ["ben@new.example"]);
    assert_eq!(
        w.audit_actions(w.ctx.org()).await.last().unwrap(),
        "mail_address_chosen"
    );

    // What was sent, and may still be tried again, goes as it was written.
    let again = out(first).await;
    assert_eq!(again.from.address, address("ben@old.example"));
    assert_eq!(again.message_id, format!("{first}@old.example"));

    // What answers it goes from the new one, and names it as Grace knows it.
    let answer = |to: ObjectId| json!({ "to": [grace.id], "reply_to": to, "conversation": first });
    let second = send(&w, &o.ben, answer(first)).await;
    let third = send(&w, &o.ben, answer(second)).await;
    let last = out(third).await;
    assert_eq!(last.from.address, address("ben@new.example"));
    assert_eq!(last.message_id, format!("{third}@new.example"));
    assert_eq!(last.in_reply_to, Some(format!("{second}@new.example")));
    assert_eq!(
        last.references,
        [
            format!("{first}@old.example"),
            format!("{second}@new.example")
        ]
    );

    // Its old address taken away, the first goes from what is left, still the same message.
    w.store
        .remove_mail_address(&w.ctx, "ben@old.example")
        .await
        .unwrap();
    let again = out(first).await;
    assert_eq!(again.from.address, address("ben@new.example"));
    assert_eq!(again.message_id, format!("{first}@old.example"));
    // The one chosen taken away, or its domain failing, mail goes from the oldest that can.
    w.store
        .add_mail_address(&w.ctx, "b@old.example", AddressTarget::User(o.ben.actor()))
        .await
        .unwrap();
    assert_eq!(sends().await, ["ben@new.example"]);
    w.store
        .record_mail_domain_check(&w.ctx, "new.example", &json!({}), false)
        .await
        .unwrap();
    assert_eq!(sends().await, ["b@old.example"]);
    w.store
        .record_mail_domain_check(&w.ctx, "new.example", &json!({}), true)
        .await
        .unwrap();
    assert_eq!(sends().await, ["ben@new.example"]);
    w.store
        .remove_mail_address(&w.ctx, "ben@new.example")
        .await
        .unwrap();
    assert_eq!(sends().await, ["b@old.example"]);
}

/// The migration that brings the choice records what was sent before it, from the address it
/// would have gone from then.
#[tokio::test]
async fn what_was_sent_before_the_choice_keeps_its_address() {
    let w = world().await;
    let o = org(&w).await;
    mail_domain(&w, &w.ctx, "old.example", true).await;
    mail_domain(&w, &w.ctx, "new.example", true).await;
    for given in ["ben@old.example", "ben@new.example"] {
        w.store
            .add_mail_address(&w.ctx, given, AddressTarget::User(o.ben.actor()))
            .await
            .unwrap();
    }
    let grace = w
        .store
        .find_contact(&o.ben, &address("grace@outside.example"), None)
        .await
        .unwrap();
    let item = send(&w, &o.ben, json!({ "to": [grace.id] })).await;
    let sent = Delivered {
        contact: grace.id,
        status: OutgoingStatus::Sent,
        reply: None,
    };
    w.store
        .record_outgoing(w.ctx.org(), item, 0, &[sent], None)
        .await
        .unwrap();

    // As it was before the migration, whose own statement then fills the table.
    let migration = include_str!("../migrations/20261231000001_sending_address.sql");
    let from = migration.find("INSERT INTO mail_sent_from").unwrap();
    let fill = &migration[from..=from + migration[from..].find(';').unwrap()];
    let admin = sqlx::PgPool::connect(&w.admin_url).await.unwrap();
    sqlx::query("DELETE FROM mail_sent_from")
        .execute(&admin)
        .await
        .unwrap();
    sqlx::raw_sql(fill).execute(&admin).await.unwrap();
    let kept: Vec<(uuid::Uuid, String)> =
        sqlx::query_as("SELECT item_id, address FROM mail_sent_from")
            .fetch_all(&admin)
            .await
            .unwrap();
    assert_eq!(kept, [(item.as_uuid(), "ben@old.example".to_owned())]);
}
