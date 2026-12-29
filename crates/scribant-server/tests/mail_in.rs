//! Mail coming in, end to end (spec 6.8, decision 0098): a real server runs its SMTP gateway,
//! and real SMTP sessions send it mail, checked against a test DNS server and scanned by a
//! stand-in for clamd. Genuine mail arrives for its recipient, sanitised, with its attachment;
//! spam is held; mail to unknown or other domains' addresses, forgeries under `p=reject` and
//! malware are refused in the session, and nothing of them is kept.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::net::SocketAddr;
use std::sync::Arc;

use base64::Engine as _;
use common::dns::{self, Zone, dns_server};
use common::{Mode, World, world_with};
use mail_auth::crypto::Ed25519Key;
use mail_auth::dkim::DkimSigner;
use mail_auth::headers::HeaderWriter as _;
use scribant_files::KeySealer as _;
use scribant_model::builtin;
use scribant_server::config::SmtpConfig;
use scribant_store::{AddressTarget, NewDkimKey, NewMailDomain, SealedFileKey};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

const DOMAIN: &str = "acme-mail.example";

fn publish(zone: &Zone, name: &str, value: &str) {
    dns::publish_txt(zone, name, value);
}

/// A stand-in for clamd: answers `INSTREAM` with `FOUND` when the content holds the EICAR test
/// string's marker, and `OK` otherwise.
async fn fake_clamd() -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let mut command = [0u8; 10];
                stream.read_exact(&mut command).await.unwrap();
                let mut content = Vec::new();
                loop {
                    let mut length = [0u8; 4];
                    stream.read_exact(&mut length).await.unwrap();
                    let length = u32::from_be_bytes(length) as usize;
                    if length == 0 {
                        break;
                    }
                    let mut chunk = vec![0u8; length];
                    stream.read_exact(&mut chunk).await.unwrap();
                    content.extend(chunk);
                }
                let found = content.windows(16).any(|w| w == b"EICAR-STANDARD-A");
                let answer: &[u8] = if found {
                    b"stream: Win.Test.EICAR_HDB-1 FOUND\0"
                } else {
                    b"stream: OK\0"
                };
                stream.write_all(answer).await.unwrap();
            });
        }
    });
    addr
}

/// One SMTP session: each command's reply, as `code text`, the greeting first.
struct Session {
    reader: BufReader<TcpStream>,
    replies: Vec<String>,
}

impl Session {
    async fn open(addr: SocketAddr) -> Self {
        let stream = TcpStream::connect(addr).await.unwrap();
        let mut session = Self {
            reader: BufReader::new(stream),
            replies: Vec::new(),
        };
        session.read_reply().await;
        session
    }

    async fn read_reply(&mut self) -> String {
        let mut whole = String::new();
        loop {
            let mut line = String::new();
            self.reader.read_line(&mut line).await.unwrap();
            assert!(!line.is_empty(), "the gateway closed the connection");
            whole.push_str(line.trim_end());
            whole.push('\n');
            if line.as_bytes().get(3) != Some(&b'-') {
                break;
            }
        }
        self.replies.push(whole.clone());
        whole
    }

    async fn command(&mut self, line: &str) -> String {
        self.reader
            .get_mut()
            .write_all(format!("{line}\r\n").as_bytes())
            .await
            .unwrap();
        self.read_reply().await
    }

    /// Sends a whole message; the reply to its end.
    async fn send(&mut self, from: &str, to: &[&str], message: &[u8]) -> String {
        assert!(
            self.command(&format!("MAIL FROM:<{from}>"))
                .await
                .starts_with("250")
        );
        for rcpt in to {
            let reply = self.command(&format!("RCPT TO:<{rcpt}>")).await;
            if !reply.starts_with("250") {
                return reply;
            }
        }
        assert!(self.command("DATA").await.starts_with("354"));
        let stream = self.reader.get_mut();
        stream.write_all(message).await.unwrap();
        stream.write_all(b"\r\n.\r\n").await.unwrap();
        self.read_reply().await
    }
}

struct Mail {
    w: World,
    smtp: SocketAddr,
    key: Vec<u8>,
}

impl Mail {
    fn sign(&self, message: &str) -> Vec<u8> {
        let signature = DkimSigner::from_key(Ed25519Key::from_pkcs8_der(&self.key).unwrap())
            .domain("outside.example")
            .selector("s1")
            .headers(["From", "To", "Subject", "Date", "Message-ID"])
            .sign(message.as_bytes())
            .unwrap();
        let mut signed = signature.to_header().into_bytes();
        signed.extend_from_slice(message.as_bytes());
        signed
    }

    /// The mail items Ben can see, oldest first.
    async fn bens_items(&self) -> Vec<scribant_model::Object> {
        let container = self.w.store.mail_container(&self.w.ben).await.unwrap();
        self.w
            .store
            .children(&self.w.ben, container.id, false)
            .await
            .unwrap()
            .into_iter()
            .filter(|o| o.type_ref.name == builtin::mail_item())
            .collect()
    }
}

async fn mail_world() -> Mail {
    let zone: Zone = Arc::default();
    let key = Ed25519Key::generate_pkcs8().unwrap();
    let public = Ed25519Key::from_pkcs8_der(&key).unwrap().public_key();
    publish(&zone, "outside.example", "v=spf1 ip4:127.0.0.1 -all");
    publish(
        &zone,
        "s1._domainkey.outside.example",
        &format!(
            "v=DKIM1; k=ed25519; p={}",
            base64::engine::general_purpose::STANDARD.encode(public)
        ),
    );
    publish(&zone, "_dmarc.outside.example", "v=DMARC1; p=reject");
    publish(&zone, "bank.example", "v=spf1 ip4:198.51.100.1 -all");
    publish(&zone, "_dmarc.bank.example", "v=DMARC1; p=reject");
    let dns = dns_server(zone).await;
    let clamd = fake_clamd().await;
    let w = world_with(Mode::Tls, |config| {
        config.mail.nameservers = vec![dns];
        config.smtp = Some(SmtpConfig {
            listen: SocketAddr::from(([127, 0, 0, 1], 0)),
            hostname: "mx.acme-mail.example".into(),
            clamav: Some(format!("tcp:{clamd}")),
        });
    })
    .await;
    let smtp = w.server.as_ref().unwrap().smtp_addr().unwrap();

    // The org's file key, sealed as the server seals it, then a verified domain with an
    // address for Ben.
    let org = w.ada.org();
    let file_key = [3u8; 32];
    let sealed = w.master.seal_file_key(org, 1, &file_key).unwrap();
    w.store
        .add_org_file_key(org, &SealedFileKey { version: 1, sealed })
        .await
        .unwrap();
    w.store
        .add_mail_domain(
            &w.ada,
            &NewMailDomain {
                id: uuid::Uuid::now_v7(),
                name: DOMAIN.into(),
                dkim: NewDkimKey {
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
        .record_mail_domain_check(&w.ada, DOMAIN, &json!({}), true)
        .await
        .unwrap();
    w.store
        .add_mail_address(
            &w.ada,
            &format!("ben@{DOMAIN}"),
            AddressTarget::User(w.ben.actor()),
        )
        .await
        .unwrap();
    Mail { w, smtp, key }
}

fn genuine(subject: &str, id: &str) -> String {
    format!(
        "From: \"Grace Hopper\" <grace@outside.example>\r\n\
         To: ben@{DOMAIN}\r\n\
         Subject: {subject}\r\n\
         Date: Fri, 20 Nov 2026 10:00:00 +0000\r\n\
         Message-ID: <{id}@outside.example>\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=b\r\n\
         \r\n\
         --b\r\n\
         Content-Type: multipart/alternative; boundary=a\r\n\
         \r\n\
         --a\r\n\
         Content-Type: text/plain\r\n\
         \r\n\
         Where is my order?\r\n\
         --a\r\n\
         Content-Type: text/html\r\n\
         \r\n\
         <p onclick=steal()>Where is my <b>order</b>?<img src=https://127.0.0.1/p.gif><script>steal()</script></p>\r\n\
         --a--\r\n\
         --b\r\n\
         Content-Type: application/pdf; name=invoice.pdf\r\n\
         Content-Disposition: attachment; filename=invoice.pdf\r\n\
         Content-Transfer-Encoding: base64\r\n\
         \r\n\
         JVBERi0xLjcK\r\n\
         --b--\r\n"
    )
}

#[tokio::test]
async fn genuine_mail_arrives_for_its_recipient_and_the_rest_is_held_or_refused() {
    let m = mail_world().await;
    let ben = format!("ben@{DOMAIN}");

    // The greeting names the gateway, which offers STARTTLS with the instance's certificate.
    let mut s = Session::open(m.smtp).await;
    assert!(
        s.replies[0].starts_with("220 mx.acme-mail.example"),
        "{:?}",
        s.replies
    );
    let ehlo = s.command("EHLO sender.outside.example").await;
    assert!(ehlo.contains("STARTTLS") && ehlo.contains("SIZE"), "{ehlo}");

    // Genuine mail is delivered.
    let reply = s
        .send(
            "grace@outside.example",
            &[&ben],
            &m.sign(&genuine("Order 1234", "m1")),
        )
        .await;
    assert!(reply.starts_with("250"), "{reply}");

    // Unknown addresses, and other domains', are refused at RCPT.
    assert!(s.command("RSET").await.starts_with("250"));
    let reply = s
        .send(
            "grace@outside.example",
            &[&format!("nobody@{DOMAIN}")],
            b"x",
        )
        .await;
    assert!(reply.starts_with("550 5.1.1"), "{reply}");
    assert!(s.command("RSET").await.starts_with("250"));
    let reply = s
        .send(
            "grace@outside.example",
            &["someone@elsewhere.example"],
            b"x",
        )
        .await;
    assert!(reply.starts_with("550 5.7.1"), "{reply}");

    // A forgery of a domain that asks for rejection is refused after DATA.
    assert!(s.command("RSET").await.starts_with("250"));
    let forged = format!(
        "From: security@bank.example\r\nTo: {ben}\r\nSubject: Verify your account\r\n\
         Date: Fri, 20 Nov 2026 10:00:00 +0000\r\nMessage-ID: <f1@bank.example>\r\n\r\nClick here.\r\n"
    );
    let reply = s
        .send("security@bank.example", &[&ben], forged.as_bytes())
        .await;
    assert!(reply.starts_with("550 5.7.1"), "{reply}");

    // Malware is refused.
    assert!(s.command("RSET").await.starts_with("250"));
    let malware = m.sign(&format!(
        "From: grace@outside.example\r\nTo: {ben}\r\nSubject: Invoice\r\n\
         Date: Fri, 20 Nov 2026 10:00:00 +0000\r\nMessage-ID: <v1@outside.example>\r\n\r\n\
         X5O!P%@AP[4\\PZX54(P^)7CC)7}}$EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*\r\n"
    ));
    let reply = s.send("grace@outside.example", &[&ben], &malware).await;
    assert!(reply.starts_with("554 5.7.1"), "{reply}");

    // Spam is kept, held, and told to nobody.
    assert!(s.command("RSET").await.starts_with("250"));
    let spam = format!(
        "From: \"ceo@acme-mail.example\" <deals@spam.example>\r\nTo: {ben}\r\n\
         Subject: You won\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n\
         --b\r\nContent-Type: text/html\r\n\r\n<a href=http://203.0.113.9/claim>Claim</a>\r\n\
         --b\r\nContent-Type: application/octet-stream; name=prize.exe\r\n\
         Content-Disposition: attachment; filename=prize.exe\r\n\r\nMZ\r\n--b--\r\n"
    );
    let reply = s.send("deals@spam.example", &[&ben], spam.as_bytes()).await;
    assert!(reply.starts_with("250"), "{reply}");
    assert!(s.command("QUIT").await.starts_with("221"));

    // What arrived: the genuine item and the held one, nothing else.
    let items = m.bens_items().await;
    assert_eq!(items.len(), 2, "{items:#?}");
    let item = items
        .iter()
        .find(|i| i.body["subject"] == json!("Order 1234"))
        .unwrap();
    assert_eq!(item.body["external"], json!(true));
    assert_eq!(item.body["message_id"], json!("m1@outside.example"));
    assert!(item.body.get("quarantine").is_none());
    let checks = item.body["checks"].as_str().unwrap();
    for found in [
        "dkim=pass",
        "spf=pass",
        "dmarc=pass",
        "scan=clean",
        "tls=no",
    ] {
        assert!(checks.contains(found), "{checks}");
    }
    assert_eq!(
        scribant_model::rich_text::plain_text(&item.body["body"]),
        "Where is my order?"
    );
    for (field, name) in [("html", "message.html"), ("original", "message.eml")] {
        let file: scribant_model::ObjectId = item.body[field].as_str().unwrap().parse().unwrap();
        let file = m.w.store.get(&m.w.ben, file).await.unwrap();
        assert_eq!(file.body["name"], json!(name));
    }
    let attached: scribant_model::ObjectId = item.body["attachments"][0]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let attached = m.w.store.get(&m.w.ben, attached).await.unwrap();
    assert_eq!(attached.body["name"], json!("invoice.pdf"));
    assert_eq!(attached.body["media_type"], json!("application/pdf"));

    let held = items
        .iter()
        .find(|i| i.body["subject"] == json!("You won"))
        .unwrap();
    assert_eq!(held.body["quarantine"], json!("spam"));
    let held_checks = held.body["checks"].as_str().unwrap();
    assert!(
        held_checks.contains("EXECUTABLE_ATTACHMENT"),
        "{held_checks}"
    );

    // Ada, whom none of it reached, sees none of it.
    let container = m.w.store.mail_container(&m.w.ada).await.unwrap();
    let adas: Vec<_> =
        m.w.store
            .children(&m.w.ada, container.id, false)
            .await
            .unwrap()
            .into_iter()
            .filter(|o| o.type_ref.name == builtin::mail_item())
            .collect();
    assert!(adas.is_empty());

    // Ben may ask for a remote image his item names: the server fetches it, never from inside
    // the network, so this one has nothing to show. An address the item does not name fails
    // the call.
    assert_eq!(
        item.body["remote_images"],
        json!(["https://127.0.0.1/p.gif"])
    );
    let item_id = item.id;
    tokio::task::LocalSet::new()
        .run_until(Box::pin(async {
            let c = m.w.connect().await;
            let session = c.sign_in(&m.w).await;
            let previews = session
                .previews_request()
                .send()
                .promise
                .await
                .unwrap()
                .get()
                .unwrap()
                .get_previews()
                .unwrap();
            let ask = |url: &str| {
                let mut request = previews.mail_image_request();
                request.get().set_item(item_id.as_uuid().as_bytes());
                request.get().set_url(url);
                request.send().promise
            };
            let reply = ask("https://127.0.0.1/p.gif").await.unwrap();
            let got = reply.get().unwrap();
            assert!(got.get_image().unwrap().is_empty());
            assert!(got.get_media_type().unwrap().is_empty());
            for not_named in ["https://127.0.0.1/other.gif", "https://t.example/p.gif"] {
                assert!(ask(not_named).await.is_err(), "{not_named}");
            }
        }))
        .await;
}
