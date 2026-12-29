//! Mail from the client (spec 8.3, decision 0068): Ada writes to Bob, whose Inbox shows it
//! unread on both his devices; he reads it, which Ada sees as a receipt, and archives it. A
//! draft follows him from one device to the other, and his rules show in his settings. A role
//! mailbox linked to his group shows among his mailboxes, with the claim he makes.
//!
//! End to end (Phase 1 step 16, piece 7): Bcc is hidden, from the others and from replies; a
//! role mailbox's conversation is claimed by one member when two claim it at once; an approval
//! is answered once by each recipient, and only by recipients.
//!
//! Mail from outside held in quarantine is in no list until it is released (decision 0098).
//!
//! Clients run as the app runs them, against a real server and a real PostgreSQL in Docker.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::client::{Device, enrol, eventually, live, settled};
use common::{World, world};
use scribant_client_core::live::{LiveQuery, LiveResult};
use scribant_client_core::mail::{
    Composed, MailConversationView, MailDraftView, MailFolder, MailList, MailNavigation, MailRule,
    MailSettings, MailTagKind,
};
use scribant_client_core::view::{OutboxStatus, Refusal};
use scribant_client_core::{Account, Client};
use scribant_model::PrincipalId;
use serde_json::{Value, json};

fn text(words: &str) -> Value {
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": words }] }] })
}

async fn read(account: &Account, query: LiveQuery) -> LiveResult {
    let watched = account.watch(query).await.unwrap();
    account.unwatch(&watched.id).await.unwrap();
    watched.result
}

async fn navigation(account: &Account) -> MailNavigation {
    match read(account, LiveQuery::MailNavigation).await {
        LiveResult::MailNavigation(n) => n,
        other => panic!("not Mail's navigation: {other:?}"),
    }
}

async fn list(account: &Account, mailbox: &str, folder: MailFolder) -> MailList {
    let query = LiveQuery::MailList {
        mailbox: mailbox.to_owned(),
        folder,
    };
    match read(account, query).await {
        LiveResult::MailList(l) => l,
        other => panic!("not a mail list: {other:?}"),
    }
}

async fn conversation(account: &Account, id: &str) -> MailConversationView {
    let query = LiveQuery::MailConversation {
        conversation: id.to_owned(),
    };
    match read(account, query).await {
        LiveResult::MailConversation(c) => c,
        other => panic!("not a mail conversation: {other:?}"),
    }
}

async fn drafts(account: &Account) -> Vec<MailDraftView> {
    match read(account, LiveQuery::MailDrafts).await {
        LiveResult::MailDrafts(d) => d,
        other => panic!("not mail drafts: {other:?}"),
    }
}

async fn settings(account: &Account) -> MailSettings {
    match read(account, LiveQuery::MailSettings).await {
        LiveResult::MailSettings(s) => s,
        other => panic!("not mail settings: {other:?}"),
    }
}

/// `account`'s own mailbox's id, once it is there.
async fn own_mailbox(account: &Account) -> String {
    eventually("the user's own mailbox", || async {
        navigation(account)
            .await
            .mailboxes
            .into_iter()
            .find(|m| m.own)
            .map(|m| m.id)
    })
    .await
}

#[tokio::test]
async fn mail_reaches_bob_on_every_device_and_ada_sees_he_read_it() {
    let w = world().await;
    let ada_id = w.ada.actor();
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob_id: PrincipalId = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user;

    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let ada = enrol(&w, &ada_client, w.server.addr(), &w.ada_code, ada_id).await;
    let laptop_device = Device::new(&w);
    let laptop_client = laptop_device.start();
    let laptop = enrol(&w, &laptop_client, w.server.addr(), &bob_code, bob_id).await;
    let phone_code = scribant_server::secrets::new_code().unwrap();
    w.store
        .issue_enrolment_code(&w.ada, bob_id, &phone_code.hash())
        .await
        .unwrap();
    let phone_device = Device::new(&w);
    let phone_client = phone_device.start();
    let phone = enrol(&w, &phone_client, w.server.addr(), &phone_code, bob_id).await;
    for account in [&ada, &laptop, &phone] {
        live(account).await;
    }

    // Opening Mail makes each their own mailbox, and the Mail container.
    for account in [&ada, &laptop] {
        account.open_mailbox().await.unwrap();
        settled(account).await;
    }
    let ada_box = own_mailbox(&ada).await;
    let bob_box = own_mailbox(&phone).await;

    // Ada writes to Bob; it is unread in his Inbox on his phone.
    let mail = Composed {
        subject: "Pilot kickoff".into(),
        body: Some(text("Four of us on Tuesday's call.")),
        to: vec![bob_id.to_string()],
        approval: true,
        ..Composed::default()
    };
    let item = ada.send_mail(None, &mail).await.unwrap();
    // Shown at once in Ada's Sent, pending.
    let sent = list(&ada, &ada_box, MailFolder::Sent).await;
    assert_eq!(sent.rows.len(), 1);
    assert!(sent.rows[0].pending);
    settled(&ada).await;

    let row = eventually("the item in Bob's Inbox", || async {
        list(&phone, &bob_box, MailFolder::Inbox)
            .await
            .rows
            .into_iter()
            .find(|r| r.item == item)
    })
    .await;
    assert_eq!(row.subject, "Pilot kickoff");
    assert_eq!(row.snippet, "Four of us on Tuesday's call.");
    assert_eq!(row.author, ada_id.to_string());
    assert!(row.unread && row.awaiting_decision && !row.pending);
    let unread = navigation(&phone)
        .await
        .mailboxes
        .into_iter()
        .find(|m| m.own)
        .unwrap()
        .unread;
    assert_eq!(unread, 1);

    // He reads and approves it on his laptop; his phone follows, and Ada sees both.
    eventually("the item on the laptop", || async {
        (!list(&laptop, &bob_box, MailFolder::Inbox)
            .await
            .rows
            .is_empty())
        .then_some(())
    })
    .await;
    // The mail notified him; reading it reads the notification, so it leaves the badge
    // (decision 0145).
    let notified = || async {
        laptop
            .notifications()
            .await
            .unwrap()
            .into_iter()
            .find(|n| n.object == item)
    };
    let before = eventually("the mail's notification", notified).await;
    assert!(!before.read);
    laptop
        .mark_mail_read(std::slice::from_ref(&item), true)
        .await
        .unwrap();
    assert!(
        notified().await.is_some_and(|n| n.read),
        "read with the mail"
    );
    // Read at once, and not marked as waiting: only mail being sent is.
    let read = list(&laptop, &bob_box, MailFolder::Inbox).await;
    assert!(read.rows.iter().all(|r| !r.unread && !r.pending));
    laptop.decide_mail(&item, true).await.unwrap();
    let shown = conversation(&laptop, &item).await;
    assert!(
        shown.items[0].read && !shown.items[0].pending,
        "shown at once"
    );
    assert!(
        shown.items[0].decisions.iter().any(|d| d.pending),
        "the approval is marked until it is final"
    );
    settled(&laptop).await;
    // One left unread about mail he has read is read when the app catches up.
    laptop.mark_notification(&before.id, false).await.unwrap();
    assert_eq!(laptop.read_seen_notifications().await.unwrap(), 1);
    assert!(notified().await.is_some_and(|n| n.read));
    settled(&laptop).await;
    eventually("read on the phone", || async {
        list(&phone, &bob_box, MailFolder::Inbox)
            .await
            .rows
            .into_iter()
            .find(|r| r.item == item && !r.unread && !r.awaiting_decision && !r.pending)
    })
    .await;
    let seen = eventually("Ada to see the receipt and decision", || async {
        conversation(&ada, &item)
            .await
            .items
            .into_iter()
            .find(|i| !i.receipts.is_empty() && !i.decisions.is_empty())
    })
    .await;
    assert_eq!(seen.receipts[0].reader, bob_id.to_string());
    assert_eq!(seen.decisions[0].decision, "approved");

    // He files it in a folder of his, then the Archive.
    let folder = laptop
        .save_mail_tag(MailTagKind::Folder, None, "Pilots")
        .await
        .unwrap();
    laptop
        .file_mail(std::slice::from_ref(&item), &bob_box, &folder)
        .await
        .unwrap();
    let filed = list(&laptop, &bob_box, MailFolder::Folder { id: folder.clone() }).await;
    assert_eq!(filed.rows.len(), 1, "shown in the folder at once");
    assert!(
        list(&laptop, &bob_box, MailFolder::Inbox)
            .await
            .rows
            .is_empty()
    );
    settled(&laptop).await;
    eventually("the folder on the phone", || async {
        let nav = navigation(&phone).await;
        let named = nav
            .folders
            .iter()
            .any(|f| f.id == folder && f.name == "Pilots");
        let inside = list(&phone, &bob_box, MailFolder::Folder { id: folder.clone() }).await;
        (named && inside.rows.len() == 1).then_some(())
    })
    .await;
    // A deleted folder's items show in the Archive.
    laptop
        .delete_mail_tag(MailTagKind::Folder, &folder)
        .await
        .unwrap();
    settled(&laptop).await;
    eventually("the item in the Archive on the phone", || async {
        (list(&phone, &bob_box, MailFolder::Archive).await.rows.len() == 1).then_some(())
    })
    .await;

    // He replies on his phone, from a draft that follows him to the laptop.
    let reply = Composed {
        subject: "Re: Pilot kickoff".into(),
        body: Some(text("Sending the proposal")),
        to: vec![ada_id.to_string()],
        reply_to: Some(item.clone()),
        ..Composed::default()
    };
    let draft = phone.save_mail_draft(None, &reply, None).await.unwrap();
    assert_eq!(
        conversation(&phone, &item).await.drafts.len(),
        1,
        "the draft answers the conversation"
    );
    settled(&phone).await;
    let followed = eventually("the draft on the laptop", || async {
        drafts(&laptop)
            .await
            .into_iter()
            .find(|d| d.id == draft && !d.pending)
    })
    .await;
    assert_eq!(followed.mail.subject, "Re: Pilot kickoff");
    assert_eq!(navigation(&laptop).await.drafts, 1);
    laptop
        .send_mail(Some(&draft), &followed.mail)
        .await
        .unwrap();
    assert!(drafts(&laptop).await.is_empty(), "sending clears the draft");
    settled(&laptop).await;
    let thread = eventually("the reply in Ada's conversation", || async {
        let c = conversation(&ada, &item).await;
        (c.items.len() == 2).then_some(c)
    })
    .await;
    assert_eq!(thread.items[1].id, draft);
    assert_eq!(thread.items[1].conversation, item);

    // His rules show in his settings on every device.
    laptop
        .save_mail_rule(&MailRule {
            subject: Some("invoice".into()),
            star: true,
            ..MailRule::default()
        })
        .await
        .unwrap();
    settled(&laptop).await;
    let rules = eventually("the rule on the phone", || async {
        let s = settings(&phone).await;
        (s.rules.len() == 1 && !s.pending).then_some(s.rules)
    })
    .await;
    assert_eq!(rules[0].subject.as_deref(), Some("invoice"));
    assert!(rules[0].star);

    // Ada makes Bob her delegate: her directory says so, and his shows her mailbox as one he
    // reads, without saying who else does (decision 0069).
    ada.set_mail_delegate(&ada_box, &bob_id.to_string(), true)
        .await
        .unwrap();
    settled(&ada).await;
    let delegates = eventually("Bob as Ada's delegate", || async {
        let own = navigation(&ada)
            .await
            .mailboxes
            .into_iter()
            .find(|m| m.own)?;
        (!own.delegates.is_empty()).then_some(own.delegates)
    })
    .await;
    assert_eq!(delegates, [bob_id.to_string()]);
    let hers = eventually("Ada's mailbox on Bob's phone", || async {
        navigation(&phone)
            .await
            .mailboxes
            .into_iter()
            .find(|m| m.id == ada_box)
    })
    .await;
    assert!(!hers.own);
    assert!(hers.delegates.is_empty());
}

#[tokio::test]
async fn a_role_mailbox_shows_for_its_group_with_who_claimed_what() {
    let w = world().await;
    let ada_id = w.ada.actor();
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob_id: PrincipalId = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user;
    let support = w.store.create_group(&w.ada, "Support").await.unwrap();
    w.store.add_to_group(&w.ada, support, bob_id).await.unwrap();

    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let ada = enrol(&w, &ada_client, w.server.addr(), &w.ada_code, ada_id).await;
    let bob_device = Device::new(&w);
    let bob_client = bob_device.start();
    let bob = enrol(&w, &bob_client, w.server.addr(), &bob_code, bob_id).await;
    live(&ada).await;
    live(&bob).await;

    ada.act(
        "coldline.mail",
        "mailbox.create",
        None,
        json!({ "address": "support", "name": "Support", "group": support.to_string() }),
    )
    .await
    .unwrap();
    settled(&ada).await;
    let mailbox = eventually("support@ among Bob's mailboxes", || async {
        navigation(&bob)
            .await
            .mailboxes
            .into_iter()
            .find(|m| m.address.as_deref() == Some("support"))
    })
    .await;
    assert_eq!(mailbox.kind, "role");
    assert!(!mailbox.own);

    let item = ada
        .send_mail(
            None,
            &Composed {
                subject: "Login broken".into(),
                to: vec![mailbox.audience.clone()],
                ..Composed::default()
            },
        )
        .await
        .unwrap();
    settled(&ada).await;
    eventually("the item in support@'s Inbox", || async {
        list(&bob, &mailbox.id, MailFolder::Inbox)
            .await
            .rows
            .into_iter()
            .find(|r| r.item == item && r.unread)
    })
    .await;
    bob.claim_mail(&item, &mailbox.id, true).await.unwrap();
    settled(&bob).await;
    let claimed = eventually("Bob's claim", || async {
        list(&bob, &mailbox.id, MailFolder::Inbox)
            .await
            .rows
            .into_iter()
            .find_map(|r| r.claim.filter(|c| !c.pending))
    })
    .await;
    assert_eq!(claimed.by, bob_id.to_string());
    assert!(!claimed.done);
}

// --- End to end ---

/// A member of the org on a device of their own, with Mail open.
struct Member {
    account: Account,
    id: PrincipalId,
    /// Their own mailbox's id and audience.
    mailbox: String,
    audience: String,
    _client: Client,
    _device: Device,
}

/// Invites `name` (or, for `None`, is Ada) and enrols a device for them, opening Mail.
async fn member(w: &World, name: Option<&str>) -> Member {
    let (code, id) = match name {
        None => (w.ada_code.clone(), w.ada.actor()),
        Some(name) => {
            let code = scribant_server::secrets::new_code().unwrap();
            let id = w
                .store
                .invite(&w.ada, name, &code.hash())
                .await
                .unwrap()
                .user;
            (code, id)
        }
    };
    let device = Device::new(w);
    let client = device.start();
    let account = enrol(w, &client, w.server.addr(), &code, id).await;
    live(&account).await;
    account.open_mailbox().await.unwrap();
    settled(&account).await;
    let own = eventually("the member's own mailbox", || async {
        navigation(&account)
            .await
            .mailboxes
            .into_iter()
            .find(|m| m.own)
    })
    .await;
    Member {
        account,
        id,
        mailbox: own.id,
        audience: own.audience,
        _client: client,
        _device: device,
    }
}

/// The server's answer to `member`'s changes about `object`: `None` once they are taken, or
/// why one was refused, which the client then undid (decision 0148).
async fn answer(member: &Member, object: &str) -> Option<Refusal> {
    eventually("the server's answer", || async {
        let ours: Vec<_> = member
            .account
            .outbox()
            .await
            .unwrap()
            .into_iter()
            .filter(|e| e.object == object)
            .collect();
        // Mail sent keeps its refusal, shown in place, until it is deleted.
        if let Some(kept) = ours.iter().find(|e| e.status == OutboxStatus::Refused) {
            member.account.discard(&kept.id).await.unwrap();
            return Some(kept.refusal.clone());
        }
        let answered = ours.iter().all(|e| e.status == OutboxStatus::Committed);
        if !answered {
            return None;
        }
        // The core undoes a refused change and keeps why in one step, so once nothing of the
        // object's waits, the refusal is there if there was one.
        let mut undone = member
            .account
            .take_undone(Some(object.to_owned()))
            .await
            .unwrap();
        Some((!undone.is_empty()).then(|| undone.remove(0).refusal))
    })
    .await
}

#[track_caller]
fn refused_because(refusal: Option<Refusal>, why: &str) {
    match refusal {
        Some(Refusal::Refused { reason }) => assert!(reason.contains(why), "refused: {reason}"),
        other => panic!("expected a refusal saying {why:?}, not {other:?}"),
    }
}

/// `account`'s view of a conversation, once it holds `count` items, none of them pending.
async fn items(account: &Account, id: &str, count: usize) -> MailConversationView {
    eventually("the conversation's items", || async {
        let view = conversation(account, id).await;
        (view.items.len() == count && view.items.iter().all(|i| !i.pending)).then_some(view)
    })
    .await
}

#[tokio::test]
async fn bcc_is_hidden_from_the_others_and_from_replies() {
    let w = world().await;
    let ada = member(&w, None).await;
    let bob = member(&w, Some("Bob")).await;
    let cy = member(&w, Some("Cy")).await;
    let dee = member(&w, Some("Dee")).await;
    let eve = member(&w, Some("Eve")).await;

    // Ada writes to Bob, copies Cy, and blind-copies Dee and Eve.
    let item = ada
        .account
        .send_mail(
            None,
            &Composed {
                subject: "Offsite budget".into(),
                body: Some(text("Here is the budget for the offsite.")),
                to: vec![bob.id.to_string()],
                cc: vec![cy.id.to_string()],
                bcc: vec![dee.id.to_string(), eve.id.to_string()],
                ..Composed::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(answer(&ada, &item).await, None);

    // Ada sees whom she blind-copied.
    let sent = items(&ada.account, &item, 1).await;
    assert_eq!(sent.items[0].bcc.len(), 2);
    assert!(sent.items[0].bcc.contains(&dee.audience));
    assert!(sent.items[0].bcc.contains(&eve.audience));

    // Bob and Cy see that nobody was; Dee and Eve each see only themselves.
    for (who, bcc) in [
        (&bob, vec![]),
        (&cy, vec![]),
        (&dee, vec![dee.audience.clone()]),
        (&eve, vec![eve.audience.clone()]),
    ] {
        let seen = items(&who.account, &item, 1).await;
        assert_eq!(seen.items[0].bcc, bcc);
        assert_eq!(seen.items[0].to, std::slice::from_ref(&bob.audience));
        assert_eq!(seen.items[0].cc, std::slice::from_ref(&cy.audience));
        let stored = who.account.object(&item).await.unwrap().unwrap();
        let line = stored.body.get("bcc").cloned().unwrap_or_else(|| json!([]));
        assert_eq!(
            line,
            json!(bcc),
            "the stored copy holds only what its reader may see"
        );
        let inbox = list(&who.account, &who.mailbox, MailFolder::Inbox).await;
        assert!(inbox.rows.iter().any(|r| r.item == item && r.unread));
    }

    // Bob replies to all he can see: Ada and Cy have it, and Dee and Eve never do.
    let reply = bob
        .account
        .send_mail(
            None,
            &Composed {
                subject: "Re: Offsite budget".into(),
                body: Some(text("Looks right to me.")),
                to: vec![sent.items[0].from.clone()],
                cc: vec![cy.audience.clone()],
                reply_to: Some(item.clone()),
                ..Composed::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(answer(&bob, &reply).await, None);
    items(&ada.account, &item, 2).await;
    items(&cy.account, &item, 2).await;

    // Dee answers Ada alone: only Ada has it.
    let aside = dee
        .account
        .send_mail(
            None,
            &Composed {
                subject: "Re: Offsite budget".into(),
                body: Some(text("Can we add a day?")),
                to: vec![sent.items[0].from.clone()],
                reply_to: Some(item.clone()),
                ..Composed::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(answer(&dee, &aside).await, None);
    let all = items(&ada.account, &item, 3).await;
    assert_eq!(all.items.iter().filter(|i| i.id == aside).count(), 1);

    // Everyone else has caught up with Ada, and holds only what reached them.
    let marker = ada
        .account
        .send_mail(
            None,
            &Composed {
                subject: "Venue booked".into(),
                to: vec![
                    bob.id.to_string(),
                    cy.id.to_string(),
                    dee.id.to_string(),
                    eve.id.to_string(),
                ],
                ..Composed::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(answer(&ada, &marker).await, None);
    for who in [&bob, &cy, &dee, &eve] {
        items(&who.account, &marker, 1).await;
    }
    let held =
        |view: &MailConversationView| view.items.iter().map(|i| i.id.clone()).collect::<Vec<_>>();
    assert_eq!(
        held(&conversation(&bob.account, &item).await),
        [item.clone(), reply.clone()]
    );
    assert_eq!(
        held(&conversation(&cy.account, &item).await),
        [item.clone(), reply.clone()]
    );
    assert_eq!(
        held(&conversation(&dee.account, &item).await),
        [item.clone(), aside.clone()]
    );
    assert_eq!(
        held(&conversation(&eve.account, &item).await),
        std::slice::from_ref(&item)
    );
    assert!(bob.account.object(&aside).await.unwrap().is_none());
    assert!(eve.account.object(&reply).await.unwrap().is_none());
}

#[tokio::test]
async fn a_role_mailbox_conversation_is_claimed_by_one_member() {
    let w = world().await;
    let ada = member(&w, None).await;
    let bob = member(&w, Some("Bob")).await;
    let cy = member(&w, Some("Cy")).await;
    let dan = member(&w, Some("Dan")).await;
    let support = w.store.create_group(&w.ada, "Support").await.unwrap();
    for who in [&bob, &cy] {
        w.store.add_to_group(&w.ada, support, who.id).await.unwrap();
    }

    let made = ada
        .account
        .act(
            "coldline.mail",
            "mailbox.create",
            None,
            json!({ "address": "support", "name": "Support", "group": support.to_string() }),
        )
        .await
        .unwrap();
    settled(&ada.account).await;
    assert!(!made.is_empty());
    let shared = eventually("support@ for Bob and Cy", || async {
        let find = |nav: MailNavigation| {
            nav.mailboxes
                .into_iter()
                .find(|m| m.address.as_deref() == Some("support"))
        };
        let bobs = find(navigation(&bob.account).await)?;
        find(navigation(&cy.account).await)?;
        Some(bobs)
    })
    .await;
    assert!(
        navigation(&dan.account)
            .await
            .mailboxes
            .iter()
            .all(|m| m.id != shared.id),
        "support@ is not among Dan's mailboxes"
    );

    // Dan writes to support@; Bob and Cy both see it, unclaimed.
    let item = dan
        .account
        .send_mail(
            None,
            &Composed {
                subject: "Login broken".into(),
                body: Some(text("I cannot sign in since this morning.")),
                to: vec![shared.audience.clone()],
                ..Composed::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(answer(&dan, &item).await, None);
    for who in [&bob, &cy] {
        eventually("the item in support@'s Inbox", || async {
            list(&who.account, &shared.id, MailFolder::Inbox)
                .await
                .rows
                .into_iter()
                .find(|r| r.item == item && r.unread && r.claim.is_none())
        })
        .await;
    }

    // Both claim it at once: one claim stands, and the other is refused.
    bob.account
        .claim_mail(&item, &shared.id, true)
        .await
        .unwrap();
    cy.account
        .claim_mail(&item, &shared.id, true)
        .await
        .unwrap();
    let (bobs, cys) = tokio::join!(answer(&bob, &item), answer(&cy, &item));
    let (holder, other, refusal) = match (bobs, cys) {
        (None, refusal @ Some(_)) => (&bob, &cy, refusal),
        (refusal @ Some(_), None) => (&cy, &bob, refusal),
        both => panic!("exactly one claim should stand: {both:?}"),
    };
    refused_because(refusal, "someone has already claimed this");
    let claimed_by = |who: &'static str, by: PrincipalId, done: bool| {
        let shared = shared.id.clone();
        let item = item.clone();
        move |account: &Account| {
            let shared = shared.clone();
            let item = item.clone();
            let account = account.clone();
            async move {
                eventually(who, || async {
                    let row = list(&account, &shared, MailFolder::Inbox)
                        .await
                        .rows
                        .into_iter()
                        .find(|r| r.item == item)?;
                    row.claim
                        .filter(|c| !c.pending && c.by == by.to_string() && c.done == done)
                })
                .await
            }
        }
    };
    for who in [&bob, &cy] {
        claimed_by("the standing claim", holder.id, false)(&who.account).await;
    }

    // Only the holder marks it done; someone outside support@ cannot claim it at all.
    other
        .account
        .mail_done(&item, &shared.id, true)
        .await
        .unwrap();
    refused_because(answer(other, &item).await, "claim it first");
    holder
        .account
        .mail_done(&item, &shared.id, true)
        .await
        .unwrap();
    assert_eq!(answer(holder, &item).await, None);
    for who in [&bob, &cy] {
        claimed_by("the claim marked done", holder.id, true)(&who.account).await;
    }
    dan.account
        .claim_mail(&item, &shared.id, true)
        .await
        .unwrap();
    assert!(
        answer(&dan, &item).await.is_some(),
        "Dan is not in support@"
    );

    // Once the holder lets go, the other may claim it.
    holder
        .account
        .claim_mail(&item, &shared.id, false)
        .await
        .unwrap();
    assert_eq!(answer(holder, &item).await, None);
    other
        .account
        .claim_mail(&item, &shared.id, true)
        .await
        .unwrap();
    assert_eq!(answer(other, &item).await, None);
    for who in [&bob, &cy] {
        claimed_by("the new claim", other.id, false)(&who.account).await;
    }
}

#[tokio::test]
async fn an_approval_is_answered_once_by_each_recipient() {
    let w = world().await;
    let ada = member(&w, None).await;
    let bob = member(&w, Some("Bob")).await;
    let cy = member(&w, Some("Cy")).await;
    let dee = member(&w, Some("Dee")).await;
    let eve = member(&w, Some("Eve")).await;
    let leads = w.store.create_group(&w.ada, "Leads").await.unwrap();
    for who in [&cy, &dee] {
        w.store.add_to_group(&w.ada, leads, who.id).await.unwrap();
    }

    // Ada asks Bob, and the Leads group, to approve the plan.
    let item = ada
        .account
        .send_mail(
            None,
            &Composed {
                subject: "Approve the Q1 plan".into(),
                body: Some(text("Please approve or decline by Friday.")),
                to: vec![bob.id.to_string(), leads.to_string()],
                approval: true,
                ..Composed::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(answer(&ada, &item).await, None);
    for who in [&bob, &cy, &dee] {
        eventually("the request, awaiting a decision", || async {
            list(&who.account, &who.mailbox, MailFolder::Inbox)
                .await
                .rows
                .into_iter()
                .find(|r| r.item == item && r.awaiting_decision)
        })
        .await;
    }

    // Bob approves and Cy, through the group, declines.
    bob.account.decide_mail(&item, true).await.unwrap();
    assert_eq!(answer(&bob, &item).await, None);
    cy.account.decide_mail(&item, false).await.unwrap();
    assert_eq!(answer(&cy, &item).await, None);

    // Each answer is final, and Ada, who asked, does not answer.
    bob.account.decide_mail(&item, false).await.unwrap();
    refused_because(answer(&bob, &item).await, "you have already decided");
    ada.account.decide_mail(&item, true).await.unwrap();
    assert!(
        matches!(answer(&ada, &item).await, Some(Refusal::Denied { .. })),
        "the sender does not decide"
    );
    // Eve, who it was not sent to, cannot see it to answer it.
    eve.account.decide_mail(&item, true).await.unwrap();
    assert_eq!(answer(&eve, &item).await, Some(Refusal::NotFound));

    // Everyone on it sees both answers; Bob's and Cy's rows no longer await them.
    for who in [&ada, &bob, &cy, &dee] {
        eventually("both decisions", || async {
            let view = conversation(&who.account, &item).await;
            let mut decided: Vec<(String, String)> = view
                .items
                .first()?
                .decisions
                .iter()
                .filter(|d| !d.pending)
                .map(|d| (d.by.clone(), d.decision.clone()))
                .collect();
            decided.sort();
            let mut wanted = vec![
                (bob.id.to_string(), "approved".to_owned()),
                (cy.id.to_string(), "declined".to_owned()),
            ];
            wanted.sort();
            (decided == wanted).then_some(())
        })
        .await;
    }
    for (who, awaiting) in [(&bob, false), (&cy, false), (&dee, true)] {
        let row = eventually("the request's row", || async {
            list(&who.account, &who.mailbox, MailFolder::Inbox)
                .await
                .rows
                .into_iter()
                .find(|r| r.item == item)
        })
        .await;
        assert_eq!(row.awaiting_decision, awaiting);
    }

    // Mail that does not ask for approval is not answered.
    let note = ada
        .account
        .send_mail(
            None,
            &Composed {
                subject: "FYI".into(),
                to: vec![bob.id.to_string()],
                ..Composed::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(answer(&ada, &note).await, None);
    items(&bob.account, &note, 1).await;
    bob.account.decide_mail(&note, true).await.unwrap();
    refused_because(answer(&bob, &note).await, "does not ask for approval");
}

#[tokio::test]
async fn a_row_shows_its_conversations_newest_item_but_sent_shows_what_was_sent() {
    let w = world().await;
    let ada = member(&w, None).await;
    let bob = member(&w, Some("Bob")).await;

    let first = ada
        .account
        .send_mail(
            None,
            &Composed {
                subject: "Monthly numbers".into(),
                body: Some(text("Here they are.")),
                to: vec![bob.id.to_string()],
                ..Composed::default()
            },
        )
        .await
        .unwrap();
    settled(&ada.account).await;
    eventually("the mail in Bob's Inbox", || async {
        list(&bob.account, &bob.mailbox, MailFolder::Inbox)
            .await
            .rows
            .into_iter()
            .find(|r| r.item == first)
    })
    .await;

    bob.account
        .mark_mail_read(std::slice::from_ref(&first), true)
        .await
        .unwrap();
    // Bob's reply goes to Ada, so it is in his Sent, not his Inbox; his Inbox row shows it all
    // the same, as the conversation's newest (decision 0069, as changed).
    let reply = bob
        .account
        .send_mail(
            None,
            &Composed {
                subject: "Re: Monthly numbers".into(),
                body: Some(text("What was the biggest new account?")),
                to: vec![ada.id.to_string()],
                reply_to: Some(first.clone()),
                ..Composed::default()
            },
        )
        .await
        .unwrap();
    settled(&bob.account).await;
    let inbox = list(&bob.account, &bob.mailbox, MailFolder::Inbox).await;
    assert_eq!(inbox.rows.len(), 1);
    let row = &inbox.rows[0];
    assert_eq!(row.conversation, first);
    assert_eq!(row.item, reply);
    assert_eq!(row.snippet, "What was the biggest new account?");
    assert_eq!(row.author, bob.id.to_string());
    assert_eq!(row.count, 2);
    assert_eq!(
        row.received.as_deref(),
        Some(first.as_str()),
        "Mark as Unread marks Ada's, since his own is always read"
    );
    assert!(
        !row.unread,
        "the row's marks are its items' in the list: Ada's, which he read"
    );

    // Ada's Sent shows what she sent, alone; her Inbox, the reply.
    let sent = eventually("Ada's Sent and Inbox", || async {
        let inbox = list(&ada.account, &ada.mailbox, MailFolder::Inbox).await;
        inbox.rows.iter().any(|r| r.item == reply).then_some(())?;
        Some(list(&ada.account, &ada.mailbox, MailFolder::Sent).await)
    })
    .await;
    assert_eq!(sent.rows.len(), 1);
    assert_eq!(sent.rows[0].item, first);
    assert_eq!(sent.rows[0].snippet, "Here they are.");
    assert_eq!(sent.rows[0].to, std::slice::from_ref(&bob.audience));
    assert_eq!(sent.rows[0].count, 1);
}

#[tokio::test]
async fn deleted_mail_waits_in_the_trash_and_emptying_it_hides_it_from_its_reader_alone() {
    let w = world().await;
    let ada = member(&w, None).await;
    let bob = member(&w, Some("Bob")).await;
    let send = |subject: &'static str, reply_to: Option<String>| {
        let ada = ada.account.clone();
        let bob = bob.id;
        async move {
            let item = ada
                .send_mail(
                    None,
                    &Composed {
                        subject: subject.into(),
                        body: Some(text("Old news.")),
                        to: vec![bob.to_string()],
                        reply_to,
                        ..Composed::default()
                    },
                )
                .await
                .unwrap();
            settled(&ada).await;
            item
        }
    };
    let first = send("Newsletter", None).await;
    let row = eventually("the newsletter in Bob's Inbox", || async {
        list(&bob.account, &bob.mailbox, MailFolder::Inbox)
            .await
            .rows
            .into_iter()
            .find(|r| r.item == first)
    })
    .await;
    // A row names its conversation's items, which the list's actions act on.
    assert_eq!(row.items, std::slice::from_ref(&first));

    // Deleting, as the list does: it leaves the Inbox, and shows only in the Trash, even
    // starred (decision 0080).
    bob.account.star_mail(&first, true).await.unwrap();
    bob.account
        .file_mail(&row.items, &bob.mailbox, "trash")
        .await
        .unwrap();
    settled(&bob.account).await;
    let lists = |folder: MailFolder| list(&bob.account, &bob.mailbox, folder);
    assert!(lists(MailFolder::Inbox).await.rows.is_empty());
    assert!(lists(MailFolder::Archive).await.rows.is_empty());
    assert!(lists(MailFolder::Starred).await.rows.is_empty());
    let trash = lists(MailFolder::Trash).await;
    assert_eq!(trash.rows.len(), 1);
    assert_eq!(trash.rows[0].item, first);
    assert_eq!(conversation(&bob.account, &first).await.items.len(), 1);

    // Emptying the Trash: shown nowhere, not even in its conversation; Ada keeps what she sent.
    bob.account
        .file_mail(&row.items, &bob.mailbox, "deleted")
        .await
        .unwrap();
    settled(&bob.account).await;
    assert!(lists(MailFolder::Trash).await.rows.is_empty());
    assert!(conversation(&bob.account, &first).await.items.is_empty());
    assert_eq!(
        list(&ada.account, &ada.mailbox, MailFolder::Sent)
            .await
            .rows
            .len(),
        1
    );

    // A new reply in the conversation arrives on its own.
    let again = send("Re: Newsletter", Some(first.clone())).await;
    let row = eventually("the reply in Bob's Inbox", || async {
        list(&bob.account, &bob.mailbox, MailFolder::Inbox)
            .await
            .rows
            .into_iter()
            .find(|r| r.item == again)
    })
    .await;
    assert_eq!(row.items, std::slice::from_ref(&again));
    assert_eq!(row.count, 1);
    let items: Vec<_> = conversation(&bob.account, &first)
        .await
        .items
        .into_iter()
        .map(|i| i.id)
        .collect();
    assert_eq!(items, [again]);
}

#[tokio::test]
async fn mail_read_unread_and_read_again_stays_read() {
    let w = world().await;
    let ada = member(&w, None).await;
    let bob = member(&w, Some("Bob")).await;
    let item = ada
        .account
        .send_mail(
            None,
            &Composed {
                subject: "Lunch".into(),
                body: Some(text("Noon?")),
                to: vec![bob.id.to_string()],
                ..Composed::default()
            },
        )
        .await
        .unwrap();
    settled(&ada.account).await;
    eventually("the mail in Bob's Inbox", || async {
        list(&bob.account, &bob.mailbox, MailFolder::Inbox)
            .await
            .rows
            .into_iter()
            .find(|r| r.item == item)
    })
    .await;
    for (round, read) in [true, false, true, false, true].into_iter().enumerate() {
        bob.account
            .mark_mail_read(std::slice::from_ref(&item), read)
            .await
            .unwrap();
        assert_eq!(answer(&bob, &item).await, None, "round {round}");
        let shown = items(&bob.account, &item, 1).await;
        assert_eq!(shown.items[0].read, read, "round {round}");
    }
    // At once, without waiting between.
    for read in [false, true] {
        bob.account
            .mark_mail_read(std::slice::from_ref(&item), read)
            .await
            .unwrap();
    }
    assert_eq!(answer(&bob, &item).await, None);
    assert!(items(&bob.account, &item, 1).await.items[0].read);
}

/// A message from outside, as the gateway hands it to the store, for `to`.
fn from_outside(
    to: &str,
    subject: &str,
    quarantine: Option<scribant_store::Quarantine>,
) -> scribant_store::ReceivedMail {
    use sha2::Digest as _;
    let address = |a: &str| scribant_model::EmailAddress::parse(a).unwrap();
    let content = b"From: grace@outside.example\r\n\r\nHello";
    scribant_store::ReceivedMail {
        from: scribant_store::Named {
            address: address("grace@outside.example"),
            name: Some("Grace Hopper".into()),
        },
        to: vec![scribant_store::Named {
            address: address(to),
            name: None,
        }],
        cc: Vec::new(),
        reply_to: Vec::new(),
        recipients: vec![address(to)],
        subject: subject.into(),
        body: scribant_model::rich_text::from_plain("Hello").0,
        message_id: Some(format!("{}@outside.example", uuid::Uuid::now_v7())),
        answers: Vec::new(),
        checks: "spf=pass; score=0.0; scan=clean; tls=yes".into(),
        quarantine,
        original: scribant_store::ReceivedFile {
            blob: scribant_store::NewBlob {
                id: uuid::Uuid::now_v7(),
                sha256: sha2::Sha256::digest(content).into(),
                size: content.len() as u64,
                data_key: vec![9; 40],
                key_version: 1,
            },
            name: "message.eml".into(),
            media_type: "message/rfc822".into(),
        },
        html: None,
        remote_images: Vec::new(),
        attachments: Vec::new(),
        more_attachments: 0,
        automatic: false,
    }
}

#[tokio::test]
async fn quarantined_mail_is_in_no_list_until_it_is_released() {
    let w = world().await;
    let ada = member(&w, None).await;
    let org = w.ada.org();
    // A file key for the DKIM key and the original to name; nothing here opens either.
    w.store
        .add_org_file_key(
            org,
            &scribant_store::SealedFileKey {
                version: 1,
                sealed: vec![1; 60],
            },
        )
        .await
        .unwrap();
    w.store
        .add_mail_domain(
            &w.ada,
            &scribant_store::NewMailDomain {
                id: uuid::Uuid::now_v7(),
                name: "acme-mail.example".into(),
                dkim: scribant_store::NewDkimKey {
                    selector: "scribant-202612".into(),
                    public_key: vec![0x30, 1, 2, 3],
                    sealed: vec![7; 40],
                    key_version: 1,
                },
            },
        )
        .await
        .unwrap();
    w.store
        .record_mail_domain_check(&w.ada, "acme-mail.example", &json!({}), true)
        .await
        .unwrap();
    w.store
        .add_mail_address(
            &w.ada,
            "ada@acme-mail.example",
            scribant_store::AddressTarget::User(w.ada.actor()),
        )
        .await
        .unwrap();
    let to = "ada@acme-mail.example";
    let fine = w
        .store
        .receive_mail(org, from_outside(to, "Order 1234", None))
        .await
        .unwrap()
        .item;
    let held = w
        .store
        .receive_mail(
            org,
            from_outside(to, "You won", Some(scribant_store::Quarantine::Spam)),
        )
        .await
        .unwrap()
        .item;
    let inbox = |want: usize| {
        let ada = &ada;
        async move {
            eventually("Ada's Inbox", || async {
                let rows = list(&ada.account, &ada.mailbox, MailFolder::Inbox)
                    .await
                    .rows;
                (rows.len() == want).then_some(rows)
            })
            .await
        }
    };
    let rows = inbox(1).await;
    assert_eq!(rows[0].item, fine.id.to_string());

    // The client names its sender, who is not in the directory (decision 0100); an id that is
    // no contact is left out.
    let contacts = ada
        .account
        .contacts(&[rows[0].author.clone(), w.ada.actor().to_string()])
        .await
        .unwrap();
    assert_eq!(contacts.len(), 1);
    assert_eq!(contacts[0].id, rows[0].author);
    assert_eq!(contacts[0].address, "grace@outside.example");
    assert_eq!(contacts[0].name.as_deref(), Some("Grace Hopper"));
    for folder in [MailFolder::Archive, MailFolder::Trash, MailFolder::Starred] {
        assert!(
            list(&ada.account, &ada.mailbox, folder)
                .await
                .rows
                .is_empty()
        );
    }

    // Released, it arrives as if it had just come. Mail releases it; its action for that comes
    // with the Quarantine, in step 6.
    let as_mail = scribant_store::PermissionContext::for_app(
        org,
        w.ada.actor(),
        scribant_model::builtin::MAIL_APP.parse().unwrap(),
    );
    w.store
        .annotate(
            &as_mail,
            held.id,
            &scribant_model::builtin::mail_released(),
            "",
            &json!({ "at": "2026-11-21T10:00:00Z" }),
        )
        .await
        .unwrap();
    let rows = inbox(2).await;
    assert!(rows.iter().any(|r| r.item == held.id.to_string()));
}

/// Someone who joins after the org's Mail container was made holds it from their first
/// snapshot, as every member may view it (decision 0065): what they keep on it, such as a
/// draft, is kept at once, before any mail has reached them.
#[tokio::test]
async fn a_member_who_joins_later_keeps_a_draft_before_any_mail_reaches_them() {
    let w = world().await;
    let ada = member(&w, None).await;
    let ben = member(&w, Some("Ben")).await;

    let mail = Composed {
        subject: "Hello".into(),
        body: Some(text("A first draft")),
        to: vec![ada.id.to_string()],
        ..Composed::default()
    };
    let draft = ben
        .account
        .save_mail_draft(None, &mail, None)
        .await
        .unwrap();
    settled(&ben.account).await;
    let kept = eventually("the draft Ben kept", || async {
        drafts(&ben.account)
            .await
            .into_iter()
            .find(|d| d.id == draft && !d.pending)
    })
    .await;
    assert_eq!(kept.mail.subject, "Hello");
}
