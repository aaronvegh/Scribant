//! Mail from and to outside, through the client core (Phase 2 step 6, decisions 0098 to 0100),
//! and support tickets made of it (Phase 2 step 8, decision 0103).
//!
//! Mail comes in through the real SMTP gateway, checked against a test DNS server. The client
//! names its sender, who is not in the directory, and shows what the gateway found and the
//! sanitised HTML. Spam is held in the Quarantine, where it is read alone, then let through
//! or deleted. Mail sent to an outside address that cannot be reached shows why on its item,
//! and on its row in Sent.
//!
//! The client runs as the app runs it, against a real server and a real PostgreSQL in Docker.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

#[path = "../../scribant-server/tests/common/dns.rs"]
#[allow(
    dead_code,
    unreachable_pub,
    reason = "shared with the server's tests, which use all of it"
)]
mod dns;

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::sync::Arc;

use common::client::{Device, enrol, eventually, live, settled};
use common::{World, world};
use dns::{Zone, dns_server, publish_a, publish_mx};
use scribant_client_core::Account;
use scribant_client_core::issues::IssueView;
use scribant_client_core::live::{LiveQuery, LiveResult};
use scribant_client_core::mail::{
    Composed, MailConversationView, MailFolder, MailList, MailNavigation, MailSettings,
    MailboxEntry,
};
use scribant_client_core::view::Refusal;
use scribant_files::KeySealer as _;
use scribant_server::config::SmtpConfig;
use scribant_server::secrets::{MasterKey, Passphrase};
use scribant_store::{AddressTarget, NewDkimKey, NewMailDomain, SealedFileKey};
use serde_json::json;
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::TcpStream;

const DOMAIN: &str = "acme-mail.example";
const DKIM_KEY: &[u8] = include_bytes!("../../scribant-smtp/src/compose/test-key.der");
const DKIM_PUBLIC: &[u8] = include_bytes!("../../scribant-smtp/src/compose/test-key.pub.der");

async fn read(account: &Account, query: LiveQuery) -> LiveResult {
    let watched = account.watch(query).await.unwrap();
    account.unwatch(&watched.id).await.unwrap();
    watched.result
}

/// The tickets Home lists for the account's user: each one's number and status (decision 0113).
async fn home_tickets(account: &Account) -> Vec<(u64, String)> {
    match read(account, LiveQuery::Home).await {
        LiveResult::Home(home) => home
            .tickets
            .iter()
            .filter_map(|m| m.ticket.as_ref())
            .map(|t| (t.number, t.status.clone()))
            .collect(),
        other => panic!("not Home: {other:?}"),
    }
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

async fn quarantine(account: &Account) -> MailList {
    match read(account, LiveQuery::MailQuarantine).await {
        LiveResult::MailQuarantine(l) => l,
        other => panic!("not the Quarantine: {other:?}"),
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

async fn settings(account: &Account) -> MailSettings {
    match read(account, LiveQuery::MailSettings).await {
        LiveResult::MailSettings(s) => s,
        other => panic!("not Mail's settings: {other:?}"),
    }
}

/// One reply from the server, its continuation lines skipped.
async fn reply(lines: &mut tokio::io::Lines<BufReader<tokio::net::tcp::OwnedReadHalf>>) -> String {
    loop {
        let line = lines.next_line().await.unwrap().unwrap();
        if line.as_bytes().get(3) != Some(&b'-') {
            return line;
        }
    }
}

/// Sends `message` to `to` through the gateway, from `from`, and returns its last reply.
async fn send(smtp: SocketAddr, from: &str, to: &str, message: &str) -> String {
    let stream = TcpStream::connect(smtp).await.unwrap();
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read).lines();
    reply(&mut lines).await;
    for command in [
        "EHLO mx.outside.example".to_owned(),
        format!("MAIL FROM:<{from}>"),
        format!("RCPT TO:<{to}>"),
        "DATA".to_owned(),
    ] {
        write
            .write_all(format!("{command}\r\n").as_bytes())
            .await
            .unwrap();
        let answer = reply(&mut lines).await;
        assert!(
            answer.starts_with('2') || answer.starts_with('3'),
            "{command}: {answer}"
        );
    }
    write
        .write_all(format!("{}\r\n.\r\n", message.replace('\n', "\r\n")).as_bytes())
        .await
        .unwrap();
    let last = reply(&mut lines).await;
    write.write_all(b"QUIT\r\n").await.unwrap();
    last
}

/// A message from outside, with `subject`, the HTML `html`, and `attachment`, if any.
fn message(from: &str, subject: &str, html: &str, attachment: Option<&str>) -> String {
    let id = uuid::Uuid::now_v7();
    let mut message = format!(
        "From: {from}\nTo: Ada <ada@{DOMAIN}>\nSubject: {subject}\nDate: Fri, 20 Nov 2026 09:31:00 +0000\nMessage-ID: <{id}@outside.example>\nMIME-Version: 1.0\nContent-Type: multipart/mixed; boundary=b\n\n--b\nContent-Type: multipart/alternative; boundary=a\n\n--a\nContent-Type: text/plain\n\nThanks for the walkthrough.\n--a\nContent-Type: text/html\n\n{html}\n--a--\n"
    );
    if let Some(name) = attachment {
        let _ = write!(
            message,
            "--b\nContent-Type: application/octet-stream; name={name}\nContent-Disposition: attachment; filename={name}\nContent-Transfer-Encoding: base64\n\nTVqQAAMAAAAEAAAA\n"
        );
    }
    message.push_str("--b--");
    message
}

/// The world with its gateway on, checking against `zone`, and `acme-mail.example` verified
/// with a DKIM key, and an address for Ada. Mail sent straight to outside goes to
/// `direct_port` at each recipient's MX host, if given.
async fn mail_world(zone: Zone, direct_port: Option<u16>) -> World {
    let mut w = world().await;
    w.config.mail.nameservers = vec![dns_server(zone).await];
    if let Some(port) = direct_port {
        w.config.mail.direct_port = port;
    }
    w.config.smtp = Some(SmtpConfig {
        listen: SocketAddr::from(([127, 0, 0, 1], 0)),
        hostname: "mx.acme-mail.example".into(),
        clamav: None,
    });
    let addr = w.restart().await;
    w.endpoint.port = addr.port();
    w.endpoint.connect_to = Some(addr);

    let org = w.ada.org();
    let master = MasterKey::load(
        &w.config.master_key_file,
        &Passphrase::read(&w.config.master_key_passphrase_file).unwrap(),
    )
    .unwrap();
    let file_key = [3u8; 32];
    let sealed = master.seal_file_key(org, 1, &file_key).unwrap();
    w.store
        .add_org_file_key(org, &SealedFileKey { version: 1, sealed })
        .await
        .unwrap();
    let id = uuid::Uuid::now_v7();
    let sealed = scribant_files::OrgKey::from_bytes(file_key, 1)
        .seal_secret(org.as_uuid(), "dkim", id, DKIM_KEY)
        .unwrap();
    w.store
        .add_mail_domain(
            &w.ada,
            &NewMailDomain {
                id,
                name: DOMAIN.into(),
                dkim: NewDkimKey {
                    selector: "scribant-202612".into(),
                    public_key: DKIM_PUBLIC.to_vec(),
                    sealed,
                    key_version: 1,
                },
            },
        )
        .await
        .unwrap();
    w.store
        .record_mail_domain_check(&w.ada, DOMAIN, &json!({}), true)
        .await
        .unwrap();
    w.store
        .add_mail_address(
            &w.ada,
            &format!("ada@{DOMAIN}"),
            AddressTarget::User(w.ada.actor()),
        )
        .await
        .unwrap();
    w
}

#[tokio::test]
async fn mail_from_outside_reads_in_the_client_and_held_mail_is_decided_there() {
    let zone: Zone = Arc::default();
    let w = mail_world(Arc::clone(&zone), None).await;
    let smtp = w.server.smtp_addr().unwrap();
    let device = Device::new(&w);
    let client = device.start();
    let ada = enrol(&w, &client, w.server.addr(), &w.ada_code, w.ada.actor()).await;
    live(&ada).await;
    ada.open_mailbox().await.unwrap();
    settled(&ada).await;
    let mailbox = eventually("Ada's mailbox", || async {
        navigation(&ada).await.mailboxes.into_iter().find(|m| m.own)
    })
    .await
    .id;

    // A customer's mail, with a remote image; and two that look like spam, each with a program
    // attached.
    let image = "https://images.outside.example/logo.png";
    let html =
        format!(r#"<p>Thanks for the <b>walkthrough</b>.</p><img src="{image}" alt="Northwind">"#);
    let to = format!("ada@{DOMAIN}");
    let sent = send(
        smtp,
        "grace@outside.example",
        &to,
        &message(
            // She asks for answers at another address, as a form or a list does.
            "Grace Hopper <grace@outside.example>\nReply-To: Grace at home <grace@home.example>",
            "Pilot kickoff",
            &html,
            None,
        ),
    )
    .await;
    assert!(sent.starts_with("250"), "{sent}");
    for subject in ["You won", "Claim your prize"] {
        let sent = send(
            smtp,
            "prize@winner.example",
            &to,
            &message(
                "Prizes <prize@winner.example>",
                subject,
                "<p>Open it</p>",
                Some("prize.exe"),
            ),
        )
        .await;
        assert!(sent.starts_with("250"), "{sent}");
    }

    // The customer's mail is in the Inbox; the client names its sender, who is not in the
    // directory (decision 0100).
    let row = eventually("the customer's mail", || async {
        let rows = list(&ada, &mailbox, MailFolder::Inbox).await.rows;
        rows.into_iter().find(|r| r.subject == "Pilot kickoff")
    })
    .await;
    let contacts = ada
        .contacts(std::slice::from_ref(&row.author))
        .await
        .unwrap();
    assert_eq!(contacts.len(), 1);
    assert_eq!(contacts[0].address, "grace@outside.example");
    assert_eq!(contacts[0].name.as_deref(), Some("Grace Hopper"));
    assert!(
        row.outside,
        "a conversation with someone outside is marked so"
    );

    // What the gateway found, and the sanitised HTML, with the image held back.
    let item = &conversation(&ada, &row.conversation).await.items[0];
    let outside = item.outside.as_ref().expect("mail from outside says so");
    assert_eq!(
        (outside.checks.spf.as_str(), outside.checks.dmarc.as_str()),
        ("none", "none")
    );
    assert!(outside.checks.score.is_some_and(|s| s < 5.0), "{outside:?}");
    assert_eq!(outside.quarantine, None);
    // Where a reply goes: the address the message asks for answers at.
    assert_eq!(outside.answer_to.len(), 1, "{outside:?}");
    assert_eq!(outside.answer_to[0].address, "grace@home.example");
    assert_eq!(outside.answer_to[0].name.as_deref(), Some("Grace at home"));
    assert_eq!(outside.remote_images, [image]);
    assert!(outside.original.is_some());
    let shown = ada.mail_html(&item.id).await.unwrap().unwrap();
    assert!(shown.contains("<b>walkthrough</b>"), "{shown}");
    assert!(
        shown.contains(&format!("coldline-remote:{image}")),
        "{shown}"
    );
    // The server fetches only the images the item names.
    let elsewhere = ada
        .mail_image(&item.id, "https://elsewhere.example/x.png")
        .await;
    assert!(elsewhere.is_err(), "{elsewhere:?}");

    // The spam is held: in no list but the Quarantine, each read alone.
    assert_eq!(list(&ada, &mailbox, MailFolder::Inbox).await.rows.len(), 1);
    let held = eventually("the Quarantine", || async {
        let rows = quarantine(&ada).await.rows;
        (rows.len() == 2).then_some(rows)
    })
    .await;
    assert!(held.iter().all(|r| r.held.as_deref() == Some("spam")));
    assert_eq!(navigation(&ada).await.quarantined, 2);
    let alone = conversation(&ada, &held[0].conversation).await;
    assert_eq!(alone.items.len(), 1);
    assert_eq!(
        alone.items[0]
            .outside
            .as_ref()
            .unwrap()
            .quarantine
            .as_deref(),
        Some("spam")
    );

    // Let through, one arrives in the Inbox; deleted, the other is gone.
    ada.release_held_mail(&held[0].item).await.unwrap();
    ada.delete_held_mail(&held[1].item).await.unwrap();
    eventually("the Quarantine emptied", || async {
        quarantine(&ada).await.rows.is_empty().then_some(())
    })
    .await;
    let inbox = eventually("the released mail", || async {
        let rows = list(&ada, &mailbox, MailFolder::Inbox).await.rows;
        (rows.len() == 2).then_some(rows)
    })
    .await;
    assert!(inbox.iter().any(|r| r.item == held[0].item));
    assert!(!inbox.iter().any(|r| r.item == held[1].item));
    assert_eq!(navigation(&ada).await.quarantined, 0);

    // A domain's images, always.
    ada.set_mail_images("Outside.example", true).await.unwrap();
    eventually("the image setting", || async {
        (settings(&ada).await.images == ["outside.example"]).then_some(())
    })
    .await;

    // Mail to an outside address nobody can reach fails, and says why, on the item and its
    // row in Sent (decision 0100).
    let composed = Composed {
        subject: "Proposal".into(),
        body: Some(
            json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Here it is." }] }] }),
        ),
        to: vec!["nobody@nowhere.example".into()],
        ..Composed::default()
    };
    let id = ada.send_mail(None, &composed).await.unwrap();
    let failed = eventually("the failed delivery", || async {
        let view = conversation(&ada, &id).await;
        let item = view.items.into_iter().next()?;
        (item.delivery.first()?.status == "failed").then_some(item)
    })
    .await;
    let reached = ada.contacts(&failed.to).await.unwrap();
    assert_eq!(reached[0].address, "nobody@nowhere.example");
    assert_eq!(failed.delivery[0].contact, reached[0].id);
    assert!(failed.delivery[0].reply.is_some());
    let sent = list(&ada, &mailbox, MailFolder::Sent).await.rows;
    assert!(
        sent.iter().any(|r| r.item == id && r.undelivered),
        "{sent:?}"
    );
}

/// A stand-in for outside's mail servers: takes every message, and keeps each one's
/// recipients and text.
/// A message taken: its recipients and its text.
type Taken = (Vec<String>, String);

#[derive(Clone, Default)]
struct Sink(Arc<std::sync::Mutex<Vec<Taken>>>);

impl Sink {
    async fn start(&self) -> u16 {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let kept = Arc::clone(&self.0);
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let kept = Arc::clone(&kept);
                tokio::spawn(async move {
                    let (read, mut write) = tcp.into_split();
                    let mut lines = BufReader::new(read).lines();
                    write.write_all(b"220 sink ESMTP\r\n").await.unwrap();
                    let mut to = Vec::new();
                    while let Ok(Some(line)) = lines.next_line().await {
                        let upper = line.to_ascii_uppercase();
                        let answer = if upper.starts_with("EHLO") {
                            "250-sink\r\n250 8BITMIME"
                        } else if let Some(rcpt) = upper.strip_prefix("RCPT TO:<") {
                            to.push(rcpt.trim_end_matches('>').to_ascii_lowercase());
                            "250 OK"
                        } else if upper == "DATA" {
                            write.write_all(b"354 Go ahead\r\n").await.unwrap();
                            let mut text = String::new();
                            while let Ok(Some(line)) = lines.next_line().await {
                                if line == "." {
                                    break;
                                }
                                text.push_str(&line);
                                text.push('\n');
                            }
                            kept.lock().unwrap().push((std::mem::take(&mut to), text));
                            "250 Queued"
                        } else if upper == "QUIT" {
                            let _ = write.write_all(b"221 Bye\r\n").await;
                            break;
                        } else {
                            "250 OK"
                        };
                        if write
                            .write_all(format!("{answer}\r\n").as_bytes())
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                });
            }
        });
        port
    }

    fn taken(&self) -> Vec<Taken> {
        self.0.lock().unwrap().clone()
    }
}

/// A plain message from Grace outside to support@, answering `answers` if given.
fn to_support(subject: &str, words: &str, answers: Option<&str>) -> String {
    from_customer(
        "Grace Hopper <grace@outside.example>",
        subject,
        words,
        answers,
    )
}

fn from_customer(from: &str, subject: &str, words: &str, answers: Option<&str>) -> String {
    let id = uuid::Uuid::now_v7();
    let mut message = format!(
        "From: {from}\nTo: Support <support@{DOMAIN}>\nSubject: {subject}\nDate: Sat, 21 Nov 2026 09:31:00 +0000\nMessage-ID: <{id}@outside.example>\n"
    );
    if let Some(answers) = answers {
        let _ = write!(
            message,
            "In-Reply-To: <{answers}>\nReferences: <{answers}>\n"
        );
    }
    let _ = write!(
        message,
        "MIME-Version: 1.0\nContent-Type: text/plain\n\n{words}"
    );
    message
}

/// Ada makes support@, read by a Support group she is in, gives it its outside address, and
/// turns support on, with tickets numbered SUPPORT-1, SUPPORT-2, … Returns it and the group.
async fn support_desk(w: &World, ada: &Account) -> (MailboxEntry, scribant_model::PrincipalId) {
    let team = w.store.create_group(&w.ada, "Support").await.unwrap();
    w.store
        .add_to_group(&w.ada, team, w.ada.actor())
        .await
        .unwrap();
    ada.act(
        "coldline.mail",
        "mailbox.create",
        None,
        json!({ "address": "support", "name": "Support", "group": team }),
    )
    .await
    .unwrap();
    settled(ada).await;
    let support = eventually("the support mailbox", || async {
        navigation(ada)
            .await
            .mailboxes
            .into_iter()
            .find(|m| m.address.as_deref() == Some("support"))
    })
    .await;
    w.store
        .add_mail_address(
            &w.ada,
            &format!("support@{DOMAIN}"),
            AddressTarget::Mailbox(support.id.parse().unwrap()),
        )
        .await
        .unwrap();
    ada.act(
        "coldline.mail",
        "mailbox.update",
        Some(&support.id),
        json!({ "mailbox": support.id, "support": true, "ticket_key": "SUPPORT" }),
    )
    .await
    .unwrap();
    settled(ada).await;
    eventually("support turned on", || async {
        let nav = navigation(ada).await;
        nav.mailboxes
            .into_iter()
            .find(|m| m.id == support.id && m.ticket_key.as_deref() == Some("SUPPORT"))
    })
    .await;
    (support, team)
}

fn words(text: &str) -> serde_json::Value {
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": text }] }] })
}

#[tokio::test]
async fn customer_mail_makes_a_ticket_whose_notes_stay_inside_and_which_reopens() {
    let sink = Sink::default();
    let port = sink.start().await;
    let zone: Zone = Arc::default();
    publish_mx(&zone, "outside.example", 10, "mx.outside.example");
    publish_a(&zone, "mx.outside.example", std::net::Ipv4Addr::LOCALHOST);
    let w = mail_world(Arc::clone(&zone), Some(port)).await;
    let smtp = w.server.smtp_addr().unwrap();
    let device = Device::new(&w);
    let client = device.start();
    let ada = enrol(&w, &client, w.server.addr(), &w.ada_code, w.ada.actor()).await;
    live(&ada).await;
    ada.open_mailbox().await.unwrap();
    settled(&ada).await;

    // Ada makes support@, read by the Support group she is in, gives it its outside address,
    // and turns support on, with tickets numbered SUPPORT-1, SUPPORT-2, …
    let (support, _) = support_desk(&w, &ada).await;

    // A customer writes in: a new ticket.
    let to = format!("support@{DOMAIN}");
    let sent = send(
        smtp,
        "grace@outside.example",
        &to,
        &to_support("Order 1234", "Where is my order?", None),
    )
    .await;
    assert!(sent.starts_with("250"), "{sent}");
    let row = eventually("the ticket", || async {
        let rows = list(&ada, &support.id, MailFolder::Inbox).await.rows;
        rows.into_iter().find(|r| r.subject == "Order 1234")
    })
    .await;
    let ticket = row.ticket.clone().expect("customer mail is a ticket");
    assert_eq!((ticket.key.as_str(), ticket.number), ("SUPPORT", 1));
    assert_eq!(ticket.status, "new");
    let customer = row.author.clone();
    // The ticket's key finds its mail (decision 0114).
    eventually("SUPPORT-1 found", || async {
        let page = ada
            .search(
                scribant_client_core::view::SearchQueryView {
                    text: "SUPPORT-1".into(),
                    ..Default::default()
                },
                0,
                10,
            )
            .await
            .ok()?;
        page.hits.iter().any(|h| h.id == row.item).then_some(())
    })
    .await;

    // Ada takes it, and writes a note: in the conversation, marked so, and never sent.
    assert!(home_tickets(&ada).await.is_empty(), "nobody's yet");
    ada.claim_mail(&row.conversation, &support.id, true)
        .await
        .unwrap();
    // Taken, it is in Ada's Home.
    eventually("the ticket in Ada's Home", || async {
        (home_tickets(&ada).await == [(1, "new".to_owned())]).then_some(())
    })
    .await;
    let note = Composed {
        from: Some(support.id.clone()),
        subject: "Re: Order 1234".into(),
        body: Some(words("Shipped Tuesday, per the warehouse.")),
        to: vec![support.audience.clone()],
        reply_to: Some(row.item.clone()),
        note: true,
        ..Composed::default()
    };
    let note = ada.send_mail(None, &note).await.unwrap();
    settled(&ada).await;
    let shown = eventually("the note", || async {
        let view = conversation(&ada, &row.conversation).await;
        view.items.into_iter().find(|i| i.id == note && !i.pending)
    })
    .await;
    assert!(shown.note);
    assert!(shown.delivery.is_empty(), "{:?}", shown.delivery);

    // Ada answers the customer: it goes out, and the ticket waits on them.
    let answer = Composed {
        from: Some(support.id.clone()),
        subject: "Re: Order 1234".into(),
        body: Some(words("It is on its way.")),
        to: vec![customer.clone()],
        reply_to: Some(row.item.clone()),
        ..Composed::default()
    };
    let answer = ada.send_mail(None, &answer).await.unwrap();
    let (recipients, text) = eventually("the answer outside", || async {
        sink.taken().into_iter().next()
    })
    .await;
    assert_eq!(recipients, ["grace@outside.example"]);
    assert!(text.contains("It is on its way."), "{text}");
    let waiting = eventually("waiting on the customer", || async {
        let rows = list(&ada, &support.id, MailFolder::Inbox).await.rows;
        let ticket = rows
            .into_iter()
            .find(|r| r.conversation == row.conversation)?
            .ticket?;
        (ticket.status == "waiting" && !ticket.pending).then_some(ticket)
    })
    .await;
    assert_eq!(waiting.number, 1);
    eventually("waiting in Ada's Home", || async {
        (home_tickets(&ada).await == [(1, "waiting".to_owned())]).then_some(())
    })
    .await;

    // Solved; then the customer writes again, answering Ada: the same ticket, open again.
    ada.set_ticket(&row.conversation, &support.id, Some("solved"), None)
        .await
        .unwrap();
    settled(&ada).await;
    eventually("solved", || async {
        let view = conversation(&ada, &row.conversation).await;
        let ticket = view.items.first()?.tickets.first()?.clone();
        (ticket.status == "solved" && !ticket.pending).then_some(())
    })
    .await;
    // Solved, it leaves Home.
    eventually("solved, out of Ada's Home", || async {
        home_tickets(&ada).await.is_empty().then_some(())
    })
    .await;
    let again = send(
        smtp,
        "grace@outside.example",
        &to,
        &to_support(
            "Re: Order 1234",
            "It has not come yet.",
            Some(&format!("{answer}@{DOMAIN}")),
        ),
    )
    .await;
    assert!(again.starts_with("250"), "{again}");
    let reopened = eventually("the ticket opened again", || async {
        let rows = list(&ada, &support.id, MailFolder::Inbox).await.rows;
        let row = rows
            .into_iter()
            .find(|r| r.conversation == row.conversation)?;
        (row.ticket.as_ref()?.status == "open").then_some(row)
    })
    .await;
    assert_eq!(reopened.ticket.unwrap().number, 1);
    assert_eq!(reopened.count, 4);
    assert_eq!(reopened.claim.unwrap().by, w.ada.actor().to_string());
    // Open again, still Ada's, it is back in her Home.
    eventually("open again in Ada's Home", || async {
        (home_tickets(&ada).await == [(1, "open".to_owned())]).then_some(())
    })
    .await;

    // Only the answer went outside, never the note.
    let taken = sink.taken();
    assert_eq!(taken.len(), 1, "{taken:?}");
    assert!(!taken[0].1.contains("warehouse"));
}

async fn issue(account: &Account, id: &str) -> Option<IssueView> {
    match read(
        account,
        LiveQuery::Issue {
            issue: id.to_owned(),
        },
    )
    .await
    {
        LiveResult::Issue(view) => view.map(|v| *v),
        other => panic!("not an issue: {other:?}"),
    }
}

/// The issues the ticket in `conversation` reports, as `account` sees them, once final.
async fn reported(account: &Account, id: &str) -> Option<Vec<(String, String)>> {
    let view = conversation(account, id).await;
    let ticket = view.items.first()?.tickets.first()?.clone();
    if ticket.pending {
        return None;
    }
    Some(
        ticket
            .issues
            .into_iter()
            .map(|i| (i.key, i.status))
            .collect(),
    )
}

#[tokio::test]
async fn two_customers_tickets_report_one_issue_and_say_when_it_is_fixed() {
    let zone: Zone = Arc::default();
    let w = mail_world(Arc::clone(&zone), None).await;
    let smtp = w.server.smtp_addr().unwrap();
    let server = w.server.addr();
    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let ada = enrol(&w, &ada_client, server, &w.ada_code, w.ada.actor()).await;
    live(&ada).await;
    ada.open_mailbox().await.unwrap();
    settled(&ada).await;
    let (support, team) = support_desk(&w, &ada).await;

    // Ben answers support mail too, but cannot see the engineering space the issue is in.
    let ben_code = scribant_server::secrets::new_code().unwrap();
    let ben_id = w
        .store
        .invite(&w.ada, "Ben", &ben_code.hash())
        .await
        .unwrap()
        .user;
    w.store.add_to_group(&w.ada, team, ben_id).await.unwrap();
    let ben_device = Device::new(&w);
    let ben_client = ben_device.start();
    let ben = enrol(&w, &ben_client, server, &ben_code, ben_id).await;
    live(&ben).await;

    // Ada files an issue in a list in a restricted space.
    let engineering = ada.create_space("Engineering", None, true).await.unwrap();
    let list = ada
        .create_issue_list(&engineering, "Bugs", "BUG", None, Vec::new())
        .await
        .unwrap();
    let bug = ada
        .file_issue(
            &list,
            &json!({ "title": "Sync stalls after the Mac wakes" }),
        )
        .await
        .unwrap();
    settled(&ada).await;
    eventually("the issue numbered", || async {
        let view = issue(&ada, &bug).await?;
        (view.issue.key == "BUG-1").then_some(())
    })
    .await;

    // Two customers write in: two tickets.
    let to = format!("support@{DOMAIN}");
    for (name, address, subject) in [
        (
            "Grace Hopper",
            "grace@outside.example",
            "Stuck on Connecting",
        ),
        (
            "Alan Kay",
            "alan@outside.example",
            "Messages late after sleep",
        ),
    ] {
        let from = format!("{name} <{address}>");
        let sent = send(
            smtp,
            address,
            &to,
            &from_customer(&from, subject, "It stops after the Mac sleeps.", None),
        )
        .await;
        assert!(sent.starts_with("250"), "{sent}");
    }
    let rows = eventually("both tickets", || async {
        let rows: Vec<_> = list_rows(&ada, &support.id).await;
        (rows.len() == 2).then_some(rows)
    })
    .await;

    // Ada links each ticket to the issue: each shows it, and the issue shows both customers.
    for row in &rows {
        ada.link_ticket_issue(&row.conversation, &support.id, &bug, true)
            .await
            .unwrap();
    }
    settled(&ada).await;
    for row in &rows {
        let issues = eventually("the ticket's issue", || async {
            reported(&ada, &row.conversation)
                .await
                .filter(|i| !i.is_empty())
        })
        .await;
        assert_eq!(issues, [("BUG-1".to_owned(), "triage".to_owned())]);
    }
    let view = eventually("the issue's reports", || async {
        issue(&ada, &bug).await.filter(|v| v.reports.len() == 2)
    })
    .await;
    assert_eq!(view.waiting, 2);
    let tickets: Vec<_> = view.reports.iter().map(|r| r.ticket.as_str()).collect();
    assert_eq!(tickets, ["SUPPORT-1", "SUPPORT-2"]);
    assert!(view.reports.iter().all(|r| r.customer.is_some()));

    // Ben sees the tickets, but not the issue: his ticket shows none, and his link is refused
    // as if the issue did not exist.
    let first = &rows[0].conversation;
    let shown = eventually("Ben's ticket", || async {
        let view = conversation(&ben, first).await;
        view.items.first()?.tickets.first().cloned()
    })
    .await;
    assert!(shown.issues.is_empty(), "{:?}", shown.issues);
    assert!(issue(&ben, &bug).await.is_none());
    ben.link_ticket_issue(first, &support.id, &bug, true)
        .await
        .unwrap();
    // The refused link is undone, and nothing is shown (decision 0148).
    let refusal = eventually("Ben's link undone", || async {
        let taken = ben.take_undone(None).await.unwrap();
        taken
            .into_iter()
            .find(|u| u.operation == "ticket.link")
            .map(|u| u.refusal)
    })
    .await;
    assert_eq!(refusal, Refusal::NotFound);
    assert!(ben.outbox().await.unwrap().is_empty());

    // Solving one ticket leaves one customer waiting.
    ada.set_ticket(&rows[1].conversation, &support.id, Some("solved"), None)
        .await
        .unwrap();
    settled(&ada).await;
    eventually("one customer waiting", || async {
        issue(&ada, &bug).await.filter(|v| v.waiting == 1).map(drop)
    })
    .await;

    // Ada fixes the issue: both tickets say so.
    ada.set_issue_status(&bug, "fixed").await.unwrap();
    settled(&ada).await;
    for row in &rows {
        eventually("the ticket says fixed", || async {
            let issues = reported(&ada, &row.conversation).await?;
            (issues == [("BUG-1".to_owned(), "fixed".to_owned())]).then_some(())
        })
        .await;
    }

    // Unlinked, a ticket no longer reports it, and the issue no longer counts it.
    ada.link_ticket_issue(first, &support.id, &bug, false)
        .await
        .unwrap();
    settled(&ada).await;
    eventually("one report left", || async {
        issue(&ada, &bug)
            .await
            .filter(|v| v.reports.len() == 1)
            .map(drop)
    })
    .await;
    assert_eq!(reported(&ada, first).await, Some(Vec::new()));
}

async fn list_rows(account: &Account, mailbox: &str) -> Vec<scribant_client_core::mail::MailRow> {
    list(account, mailbox, MailFolder::Inbox).await.rows
}
