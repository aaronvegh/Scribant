//! Phase 1 step 17 (spec 8.6, decision 0078): Home, as a live query, follows each of its lists
//! as what they are made from changes. "Needs you" takes approvals, then mail waiting on the
//! user, soonest due first, then unread direct messages and mentions, and holds three; mail in a
//! role mailbox is the user's once they claim it, until they mark it done.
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
use scribant_client_core::home::{HomeNeed, HomeOverview, HomeStarred};
use scribant_client_core::live::{LiveQuery, LiveResult};
use scribant_client_core::mail::{Composed, MailNavigation};
use scribant_client_core::view::Change;
use scribant_client_core::{Account, Client};
use scribant_model::{ObjectId, PrincipalId};
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

fn text(words: &str) -> Value {
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": words }] }] })
}

fn mentioning(who: PrincipalId) -> Value {
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [
        { "type": "mention", "attrs": { "kind": "user", "id": who.to_string(), "label": "Bob" } },
        { "type": "text", "text": " can you look?" }
    ] }] })
}

/// A time `days` from now, as mail asks for a response by.
fn in_days(days: i64) -> String {
    (OffsetDateTime::now_utc() + Duration::days(days))
        .format(&Rfc3339)
        .unwrap()
}

struct Member {
    account: Account,
    id: PrincipalId,
    device: Device,
    _client: Client,
}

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
    Member {
        account,
        id,
        device,
        _client: client,
    }
}

async fn navigation(account: &Account) -> MailNavigation {
    let watched = account.watch(LiveQuery::MailNavigation).await.unwrap();
    account.unwatch(&watched.id).await.unwrap();
    match watched.result {
        LiveResult::MailNavigation(n) => n,
        other => panic!("not Mail's navigation: {other:?}"),
    }
}

/// The latest Home a watch on `device` has been sent.
fn latest(device: &Device, watch: &str) -> Option<HomeOverview> {
    device
        .changes
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find_map(|c| match c {
            Change::Live {
                watch: w,
                result: LiveResult::Home(home),
                ..
            } if w == watch => Some((**home).clone()),
            _ => None,
        })
}

/// "Needs you", in words: what each card is about, by subject or conversation.
fn needs(home: &HomeOverview) -> Vec<String> {
    home.needs_you
        .iter()
        .map(|n| match n {
            HomeNeed::Approval { mail } => format!("approve {}", mail.subject),
            HomeNeed::Reply { mail } => format!("reply {}", mail.subject),
            HomeNeed::Unread { conversation } => {
                format!("read {}", conversation.name.as_deref().unwrap_or("direct"))
            }
        })
        .collect()
}

fn subjects<'a>(
    mail: impl IntoIterator<Item = &'a scribant_client_core::mail::HomeMail>,
) -> Vec<String> {
    mail.into_iter().map(|m| m.subject.clone()).collect()
}

/// Waits until the Home that `watch` was last sent passes `test`, and returns it.
async fn home_where(
    who: &Member,
    watch: &str,
    what: &str,
    test: impl Fn(&HomeOverview) -> bool,
) -> HomeOverview {
    eventually(what, || async {
        latest(&who.device, watch).filter(|h| test(h))
    })
    .await
}

#[tokio::test]
async fn home_follows_what_needs_the_user_their_unread_their_waiting_mail_and_their_stars() {
    let w = world().await;
    let ada = member(&w, None).await;
    let bob = member(&w, Some("Bob")).await;
    let home_channel = eventually("the org's #home", || async {
        Some(bob.account.directory().await.unwrap()?.home?.channel)
    })
    .await;
    let bob_home = bob.account.watch(LiveQuery::Home).await.unwrap();
    let ada_home = ada.account.watch(LiveQuery::Home).await.unwrap();
    let watch = bob_home.id.clone();

    // A message in #home is unread, but a busy channel needs nobody.
    ada.account
        .post_message(&home_channel, text("Morning, all"), &[], false)
        .await
        .unwrap();
    settled(&ada.account).await;
    home_where(&bob, &watch, "#home unread, needing nothing", |h| {
        h.unread
            .iter()
            .any(|e| e.id == home_channel && e.unread > 0)
            && h.needs_you.is_empty()
    })
    .await;

    // A mention of Bob needs him.
    let mention = ada
        .account
        .post_message(&home_channel, mentioning(bob.id), &[], false)
        .await
        .unwrap();
    settled(&ada.account).await;
    home_where(&bob, &watch, "the mention in Needs you", |h| {
        needs(h) == ["read home"]
    })
    .await;

    // Mail asking for a reply comes before it, the soonest due first; Ada waits on others.
    for (subject, days) in [("Budget", 2), ("Venue", 1)] {
        ada.account
            .send_mail(
                None,
                &Composed {
                    subject: subject.into(),
                    body: Some(text("By when you can.")),
                    to: vec![bob.id.to_string()],
                    respond_by: Some(in_days(days)),
                    ..Composed::default()
                },
            )
            .await
            .unwrap();
    }
    settled(&ada.account).await;
    home_where(&bob, &watch, "the replies before the mention", |h| {
        needs(h) == ["reply Venue", "reply Budget", "read home"]
    })
    .await;
    let theirs = home_where(&ada, &ada_home.id, "Ada waiting on Bob", |h| {
        h.waiting_on_others.len() == 2
    })
    .await;
    assert_eq!(subjects(&theirs.waiting_on_others), ["Venue", "Budget"]);
    assert!(theirs.waiting_on_me.is_empty() && theirs.needs_you.is_empty());

    // An approval comes first of all, and Needs you holds three.
    let approval = ada
        .account
        .send_mail(
            None,
            &Composed {
                subject: "Offsite".into(),
                body: Some(text("May we book it?")),
                to: vec![bob.id.to_string()],
                approval: true,
                ..Composed::default()
            },
        )
        .await
        .unwrap();
    // And a direct message, unread too.
    let direct = ObjectId::generate().to_string();
    ada.account
        .act(
            "coldline.chat",
            "direct.open",
            None,
            json!({ "id": direct, "participants": [ada.id.to_string(), bob.id.to_string()] }),
        )
        .await
        .unwrap();
    let hello = ada
        .account
        .post_message(&direct, text("Got a minute?"), &[], false)
        .await
        .unwrap();
    settled(&ada.account).await;
    let now = home_where(&bob, &watch, "three cards, the approval first", |h| {
        needs(h) == ["approve Offsite", "reply Venue", "reply Budget"]
            && h.unread.iter().any(|e| e.id == direct)
    })
    .await;
    assert_eq!(
        subjects(&now.waiting_on_me),
        ["Venue", "Budget", "Offsite"],
        "approvals wait on him too, after what is due by a time"
    );
    let unread: Vec<_> = now.unread.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(
        unread,
        [direct.as_str(), home_channel.as_str()],
        "newest first"
    );

    // Bob approves, and answers Venue: each leaves, and Ada no longer waits on Venue.
    bob.account.decide_mail(&approval, true).await.unwrap();
    let venue = now
        .waiting_on_me
        .iter()
        .find(|m| m.subject == "Venue")
        .unwrap()
        .clone();
    bob.account
        .send_mail(
            None,
            &Composed {
                subject: "Re: Venue".into(),
                body: Some(text("The loft.")),
                to: vec![ada.id.to_string()],
                reply_to: Some(venue.item.clone()),
                ..Composed::default()
            },
        )
        .await
        .unwrap();
    settled(&bob.account).await;
    home_where(&bob, &watch, "the direct message moved up", |h| {
        needs(h) == ["reply Budget", "read direct", "read home"]
    })
    .await;
    home_where(&ada, &ada_home.id, "Ada waiting on Budget only", |h| {
        subjects(&h.waiting_on_others) == ["Budget"]
    })
    .await;

    // Reading clears them; stars show, newest first.
    bob.account.mark_read(&direct, &hello).await.unwrap();
    bob.account
        .mark_read(&home_channel, &mention)
        .await
        .unwrap();
    bob.account.star(&home_channel, true).await.unwrap();
    let budget = latest(&bob.device, &watch)
        .unwrap()
        .waiting_on_me
        .into_iter()
        .find(|m| m.subject == "Budget")
        .unwrap();
    bob.account.star_mail(&budget.item, true).await.unwrap();
    settled(&bob.account).await;
    let read = home_where(&bob, &watch, "nothing unread, and two stars", |h| {
        h.unread.is_empty() && h.starred.len() == 2 && !h.starred.iter().any(pending)
    })
    .await;
    assert_eq!(needs(&read), ["reply Budget"]);
    assert!(
        matches!(&read.starred[..], [HomeStarred::Mail { mail }, HomeStarred::Conversation { conversation }]
            if mail.subject == "Budget" && conversation.id == home_channel),
        "{:?}",
        read.starred
    );

    // A role mailbox's mail is Bob's once he claims it, until he marks it done.
    let support = w.store.create_group(&w.ada, "Support").await.unwrap();
    w.store.add_to_group(&w.ada, support, bob.id).await.unwrap();
    ada.account
        .act(
            "coldline.mail",
            "mailbox.create",
            None,
            json!({ "address": "support", "name": "Support", "group": support.to_string() }),
        )
        .await
        .unwrap();
    settled(&ada.account).await;
    let shared = eventually("support@ for Bob", || async {
        navigation(&bob.account)
            .await
            .mailboxes
            .into_iter()
            .find(|m| m.address.as_deref() == Some("support"))
    })
    .await;
    let ticket = ada
        .account
        .send_mail(
            None,
            &Composed {
                subject: "Login broken".into(),
                body: Some(text("Since this morning.")),
                to: vec![shared.audience.clone()],
                respond_by: Some(in_days(3)),
                ..Composed::default()
            },
        )
        .await
        .unwrap();
    settled(&ada.account).await;
    eventually("the ticket in support@", || async {
        let watched = bob
            .account
            .watch(LiveQuery::MailList {
                mailbox: shared.id.clone(),
                folder: scribant_client_core::mail::MailFolder::Inbox,
            })
            .await
            .unwrap();
        bob.account.unwatch(&watched.id).await.unwrap();
        matches!(watched.result, LiveResult::MailList(l) if l.rows.iter().any(|r| r.item == ticket))
            .then_some(())
    })
    .await;
    let unclaimed = latest(&bob.device, &watch).unwrap();
    assert_eq!(
        subjects(&unclaimed.waiting_on_me),
        ["Budget"],
        "the team's, not yet his"
    );

    bob.account
        .claim_mail(&ticket, &shared.id, true)
        .await
        .unwrap();
    settled(&bob.account).await;
    let claimed = home_where(&bob, &watch, "the claimed ticket waiting on Bob", |h| {
        h.waiting_on_me.iter().any(|m| m.subject == "Login broken")
    })
    .await;
    let ticket_row = claimed
        .waiting_on_me
        .iter()
        .find(|m| m.subject == "Login broken")
        .unwrap();
    assert_eq!(ticket_row.mailbox, shared.id);
    assert_eq!(subjects(&claimed.waiting_on_me), ["Budget", "Login broken"]);

    bob.account
        .mail_done(&ticket, &shared.id, true)
        .await
        .unwrap();
    settled(&bob.account).await;
    home_where(&bob, &watch, "the done ticket gone", |h| {
        subjects(&h.waiting_on_me) == ["Budget"]
    })
    .await;

    // Deleting Budget, starred and waited on, takes it off Home (decision 0080).
    bob.account
        .file_mail(std::slice::from_ref(&budget.item), &budget.mailbox, "trash")
        .await
        .unwrap();
    settled(&bob.account).await;
    home_where(&bob, &watch, "the deleted mail gone from Home", |h| {
        h.waiting_on_me.is_empty()
            && h.needs_you.is_empty()
            && !h
                .starred
                .iter()
                .any(|s| matches!(s, HomeStarred::Mail { .. }))
    })
    .await;
}

fn pending(starred: &HomeStarred) -> bool {
    match starred {
        HomeStarred::Conversation { conversation } => conversation.pending,
        HomeStarred::Mail { mail } => mail.pending,
    }
}

/// The keys of Home's issues, in order.
fn issue_keys(home: &HomeOverview) -> Vec<String> {
    home.issues.iter().map(|i| i.issue.key.clone()).collect()
}

/// The titles of Home's recent documents, in order.
fn document_names(home: &HomeOverview) -> Vec<String> {
    home.documents.iter().map(|d| d.item.name.clone()).collect()
}

/// Phase 2 step 15 (decision 0113): Home lists the issues assigned to the user and not done,
/// the most severe first, and the documents they opened lately with where each is; both follow
/// the issues and the opening as they change.
#[tokio::test]
async fn home_follows_the_users_issues_and_the_documents_they_open() {
    let w = world().await;
    let ada = member(&w, None).await;
    let bob = member(&w, Some("Bob")).await;
    let watch = bob.account.watch(LiveQuery::Home).await.unwrap().id;
    let bob_id = bob.id.to_string();

    // Ada files four issues in an open space's list: two for Bob, one for herself, one for
    // nobody.
    let platform = ada
        .account
        .create_space("Platform", None, false)
        .await
        .unwrap();
    let list = ada
        .account
        .create_issue_list(&platform, "Bugs", "BUG", None, Vec::new())
        .await
        .unwrap();
    let mut filed = Vec::new();
    for (title, severity, assignee) in [
        ("Typo on the about page", Some("low"), Some(bob_id.clone())),
        (
            "Sync stalls after the Mac wakes",
            Some("critical"),
            Some(bob_id.clone()),
        ),
        ("Ada's own", Some("high"), Some(ada.id.to_string())),
        ("Nobody's", None, None),
    ] {
        let mut fields = json!({ "title": title });
        if let Some(s) = severity {
            fields["severity"] = json!(s);
        }
        if let Some(a) = assignee {
            fields["assignee"] = json!(a);
        }
        filed.push(ada.account.file_issue(&list, &fields).await.unwrap());
    }
    settled(&ada.account).await;
    let home = home_where(&bob, &watch, "Bob's two issues, numbered", |h| {
        h.issues.len() == 2 && h.issues.iter().all(|i| i.issue.number.is_some())
    })
    .await;
    // The critical one first, though filed later; each with its list's name.
    assert_eq!(issue_keys(&home), ["BUG-2", "BUG-1"]);
    assert!(home.issues.iter().all(|i| i.list_name == "Bugs"));

    // Fixed, it leaves; unassigned, so does the other.
    ada.account
        .set_issue_status(&filed[1], "fixed")
        .await
        .unwrap();
    home_where(&bob, &watch, "the fixed issue gone", |h| {
        issue_keys(h) == ["BUG-1"]
    })
    .await;
    ada.account
        .update_issue(&filed[0], &json!({ "assignee": null }))
        .await
        .unwrap();
    home_where(&bob, &watch, "the unassigned issue gone", |h| {
        h.issues.is_empty()
    })
    .await;

    // Ada writes two documents in a folder; Bob's Home has neither until he opens one.
    let releases = ada
        .account
        .create_folder(&platform, "Releases")
        .await
        .unwrap();
    let plan = ada
        .account
        .create_document(&releases, "Release plan")
        .await
        .unwrap();
    let notes = ada
        .account
        .create_document(&releases, "Release notes")
        .await
        .unwrap();
    settled(&ada.account).await;
    eventually("Bob holds both documents", || async {
        let listing = match bob
            .account
            .watch(LiveQuery::DocsListing {
                place: scribant_client_core::browser::DocsPlace::Folder {
                    id: releases.clone(),
                },
            })
            .await
            .unwrap()
            .result
        {
            LiveResult::DocsListing(l) => l,
            other => panic!("not a listing: {other:?}"),
        };
        (listing.items.len() == 2).then_some(())
    })
    .await;
    assert!(latest(&bob.device, &watch).unwrap().documents.is_empty());
    bob.account.docs_opened(&plan).await.unwrap();
    let home = home_where(&bob, &watch, "the plan in Bob's Home", |h| {
        document_names(h) == ["Release plan"]
    })
    .await;
    let path: Vec<&str> = home.documents[0]
        .path
        .iter()
        .map(|p| p.name.as_str())
        .collect();
    assert_eq!(path, ["Platform", "Releases"]);
    // Opened later, the notes come first.
    bob.account.docs_opened(&notes).await.unwrap();
    home_where(&bob, &watch, "the notes first", |h| {
        document_names(h) == ["Release notes", "Release plan"]
    })
    .await;
}
