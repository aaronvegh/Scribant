//! Mail going out, end to end (spec 6.8, decision 0099): a real server sends mail items named
//! to outside addresses, to a stand-in SMTP server found by MX through a test DNS server, or
//! through a relay over TLS with a password. The message is signed and passes DKIM and DMARC as
//! its recipient checks it; a Bcc recipient is only in the envelope; a recipient deferred is
//! tried again; and a bounce sent back to the gateway marks its recipient failed and joins the
//! conversation.
//!
//! And the website's help form, end to end (decision 0194, the Phase 4 gate's own words): a
//! question asked through the form's service arrives in the support mailbox as a ticket, and
//! its answer goes to the person who asked.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use common::dns::{Zone, dns_server, publish_a, publish_mx, publish_txt};
use common::{Mode, World, world_with};
use scribant_files::KeySealer as _;
use scribant_model::{Namespace, ObjectId, PrincipalId, builtin};
use scribant_server::config::{MailgunEvents, RelayConfig, RelayTls, SmtpConfig};
use scribant_store::{AddressTarget, NewDkimKey, NewMailDomain, NewObject, SealedFileKey};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

const DOMAIN: &str = "acme-mail.example";
const SELECTOR: &str = "scribant-202612";
const HELLO: &str = "scribant.acme-mail.example";

/// A test key only, made for the SMTP crate's tests: RSA-2048 as PKCS #8, and its public half.
const DKIM_KEY: &[u8] = include_bytes!("../../scribant-smtp/src/compose/test-key.der");
const DKIM_PUBLIC: &[u8] = include_bytes!("../../scribant-smtp/src/compose/test-key.pub.der");

/// One session the sink served.
#[derive(Debug, Clone, Default)]
struct Served {
    helo: String,
    from: String,
    to: Vec<String>,
    accepted: Vec<String>,
    data: Vec<u8>,
    tls: bool,
    auth: Option<String>,
}

/// A stand-in for the recipients' server, or a relay: refuses the recipients in `refuse` with
/// their reply, and keeps each session it served.
#[derive(Clone, Default)]
struct Sink {
    refuse: Arc<Mutex<HashMap<String, String>>>,
    served: Arc<Mutex<Vec<Served>>>,
    tls: Option<Arc<rustls::ServerConfig>>,
}

impl Sink {
    async fn start(self) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let Ok((tcp, _)) = listener.accept().await else {
                    return;
                };
                let sink = self.clone();
                tokio::spawn(async move { sink.serve(tcp).await });
            }
        });
        port
    }

    async fn serve(&self, mut tcp: TcpStream) {
        tcp.write_all(b"220 sink ESMTP\r\n").await.unwrap();
        let mut served = Served::default();
        if let Some(tcp) = self.session(tcp, &mut served, false).await {
            let acceptor = tokio_rustls::TlsAcceptor::from(self.tls.clone().unwrap());
            let tls = acceptor.accept(tcp).await.unwrap();
            served.tls = true;
            self.session(tls, &mut served, true).await;
        }
    }

    /// Serves until QUIT, or hands the stream back at STARTTLS.
    async fn session<S: AsyncRead + AsyncWrite + Unpin>(
        &self,
        io: S,
        served: &mut Served,
        secure: bool,
    ) -> Option<S> {
        let mut io = BufReader::new(io);
        loop {
            let mut line = String::new();
            if io.read_line(&mut line).await.unwrap_or(0) == 0 {
                return None;
            }
            let line = line.trim_end().to_owned();
            let upper = line.to_ascii_uppercase();
            let answer = if let Some(helo) = upper.strip_prefix("EHLO ") {
                served.helo = helo.to_ascii_lowercase();
                let mut offers = vec!["250-sink", "250-8BITMIME", "250-SIZE 52428800"];
                if self.tls.is_some() && !secure {
                    offers.push("250-STARTTLS");
                }
                if secure {
                    offers.push("250-AUTH PLAIN");
                }
                offers.push("250 SMTPUTF8");
                offers.join("\r\n")
            } else if upper == "STARTTLS" {
                io.get_mut()
                    .write_all(b"220 2.0.0 Go ahead\r\n")
                    .await
                    .unwrap();
                return Some(io.into_inner());
            } else if upper.starts_with("AUTH PLAIN ") {
                let decoded = base64::engine::general_purpose::STANDARD
                    .decode(&line["AUTH PLAIN ".len()..])
                    .unwrap();
                served.auth = Some(String::from_utf8(decoded).unwrap());
                "235 2.7.0 Authenticated".into()
            } else if upper.starts_with("MAIL FROM:<") {
                let from = &line["MAIL FROM:<".len()..];
                from[..from.find('>').unwrap()].clone_into(&mut served.from);
                "250 2.1.0 OK".into()
            } else if upper.starts_with("RCPT TO:<") {
                let to = &line["RCPT TO:<".len()..];
                let to = to[..to.find('>').unwrap()].to_ascii_lowercase();
                served.to.push(to.clone());
                let refused = self.refuse.lock().unwrap().get(&to).cloned();
                refused.unwrap_or_else(|| {
                    served.accepted.push(to);
                    "250 2.1.5 OK".into()
                })
            } else if upper == "DATA" {
                io.get_mut().write_all(b"354 Go ahead\r\n").await.unwrap();
                let mut data = Vec::new();
                while !data.ends_with(b"\r\n.\r\n") {
                    let mut byte = [0u8; 1];
                    io.read_exact(&mut byte).await.unwrap();
                    data.push(byte[0]);
                }
                data.truncate(data.len() - 5);
                served.data = data;
                // Kept as soon as it is taken: the client need not wait for what follows.
                self.served.lock().unwrap().push(served.clone());
                "250 2.0.0 Queued".into()
            } else if upper == "QUIT" {
                let _ = io.get_mut().write_all(b"221 2.0.0 Bye\r\n").await;
                return None;
            } else if upper == "RSET" || upper == "NOOP" {
                "250 2.0.0 OK".into()
            } else {
                "500 5.5.2 What?".into()
            };
            if io
                .get_mut()
                .write_all(format!("{answer}\r\n").as_bytes())
                .await
                .is_err()
            {
                return None;
            }
        }
    }

    fn served(&self) -> Vec<Served> {
        self.served.lock().unwrap().clone()
    }
}

/// Waits up to 20 seconds for `ready` to give something.
async fn until<T>(mut ready: impl AsyncFnMut() -> Option<T>) -> T {
    for _ in 0..200 {
        if let Some(found) = ready().await {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("it did not happen in time");
}

fn mail(ctx: &scribant_store::PermissionContext) -> scribant_store::PermissionContext {
    let app: Namespace = builtin::MAIL_APP.parse().unwrap();
    scribant_store::PermissionContext::for_app(ctx.org(), ctx.actor(), app)
}

fn zone() -> Zone {
    let zone = Zone::default();
    publish_txt(
        &zone,
        &format!("{SELECTOR}._domainkey.{DOMAIN}"),
        &format!(
            "v=DKIM1; k=rsa; p={}",
            base64::engine::general_purpose::STANDARD.encode(DKIM_PUBLIC)
        ),
    );
    publish_txt(&zone, DOMAIN, "v=spf1 ip4:127.0.0.1 -all");
    publish_txt(&zone, &format!("_dmarc.{DOMAIN}"), "v=DMARC1; p=reject");
    publish_mx(&zone, "outside.example", 10, "mx.outside.example");
    publish_a(&zone, "mx.outside.example", Ipv4Addr::LOCALHOST);
    publish_txt(&zone, "mx.outside.example", "v=spf1 ip4:127.0.0.1 -all");
    zone
}

/// The org with `acme-mail.example` verified, its DKIM key sealed as the server seals it, and
/// addresses for Ada and Ben.
async fn org_with_domain(w: &World) {
    let org = w.ada.org();
    let file_key = [3u8; 32];
    let sealed = w.master.seal_file_key(org, 1, &file_key).unwrap();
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
                    selector: SELECTOR.into(),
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
    for (who, local) in [(&w.ada, "ada"), (&w.ben, "ben")] {
        w.store
            .add_mail_address(
                &w.ada,
                &format!("{local}@{DOMAIN}"),
                AddressTarget::User(who.actor()),
            )
            .await
            .unwrap();
    }
}

/// Ben sends a mail item with these addressing fields, through Mail's context.
async fn ben_sends(w: &World, fields: serde_json::Value) -> ObjectId {
    let ctx = mail(&w.ben);
    let container = w.store.mail_container(&ctx).await.unwrap();
    let from = w.store.personal_mailbox(&ctx, w.ben.actor()).await.unwrap();
    let mut body = json!({
        "subject": "Your order",
        "from": from.audience,
        "body": scribant_model::rich_text::from_plain("It shipped today.").0,
    });
    for (k, v) in fields.as_object().unwrap() {
        body[k] = v.clone();
    }
    let item = NewObject::new(builtin::mail_item(), container.id, body);
    w.store.create(&ctx, item).await.unwrap().id
}

async fn contact(w: &World, address: &str) -> PrincipalId {
    w.store
        .find_contact(&w.ben, &address.parse().unwrap(), Some("Grace Hopper"))
        .await
        .unwrap()
        .id
}

/// Each outside recipient's status on `item`, by contact, as Ben sees it.
async fn statuses(w: &World, item: ObjectId) -> HashMap<String, String> {
    w.store
        .annotations(&w.ben, item)
        .await
        .unwrap()
        .into_iter()
        .filter(|a| a.kind == builtin::mail_outgoing())
        .map(|a| (a.key, a.value["status"].as_str().unwrap().to_owned()))
        .collect()
}

#[tokio::test]
async fn mail_goes_out_signed_by_mx_is_tried_again_and_its_bounce_comes_back() {
    let sink = Sink::default();
    sink.refuse.lock().unwrap().insert(
        "linus@outside.example".into(),
        "451 4.7.1 Greylisted, try again later".into(),
    );
    let port = sink.clone().start().await;
    let dns = dns_server(zone()).await;
    let w = world_with(Mode::Tls, |config| {
        config.mail.nameservers = vec![dns];
        config.mail.hostname = Some(HELLO.into());
        config.mail.direct_port = port;
        config.smtp = Some(SmtpConfig {
            listen: SocketAddr::from(([127, 0, 0, 1], 0)),
            hostname: format!("mx.{DOMAIN}"),
            clamav: None,
        });
    })
    .await;
    org_with_domain(&w).await;
    let grace = contact(&w, "grace@outside.example").await;
    let linus = contact(&w, "linus@outside.example").await;
    let ada = w
        .store
        .personal_mailbox(&mail(&w.ben), w.ada.actor())
        .await
        .unwrap()
        .audience;
    let item = ben_sends(&w, json!({ "to": [grace], "cc": [ada], "bcc": [linus] })).await;

    // It goes to outside.example's MX host, from its bounce address, greeting it by name.
    let first = until(async || sink.served().first().cloned()).await;
    assert_eq!(first.helo, HELLO);
    assert_eq!(first.from, format!("bounce+{item}@{DOMAIN}"));
    assert_eq!(first.to, ["grace@outside.example", "linus@outside.example"]);
    assert_eq!(first.accepted, ["grace@outside.example"]);
    // Linus, in Bcc, is in the envelope and nowhere in the message.
    let text = String::from_utf8_lossy(&first.data).into_owned();
    assert!(!text.contains("linus"), "{text}");
    assert!(!text.to_ascii_lowercase().contains("\nbcc:"), "{text}");
    assert!(text.contains("grace@outside.example"), "{text}");
    assert!(text.contains(&format!("ada@{DOMAIN}")), "{text}");
    assert!(text.contains(&format!("<{item}@{DOMAIN}>")), "{text}");
    assert!(text.contains("It shipped today."), "{text}");

    // Its recipient finds it signed by the domain, and passing DMARC.
    let checker = scribant_smtp::checks::Checker::new(&[dns], "mx.outside.example").unwrap();
    let from = scribant_smtp::command::Mailbox {
        local: format!("bounce+{item}"),
        domain: DOMAIN.into(),
    };
    let found = checker
        .check(Ipv4Addr::LOCALHOST.into(), HELLO, Some(&from), &first.data)
        .await
        .unwrap();
    assert_eq!(
        found.dkim,
        scribant_smtp::checks::Outcome::Pass,
        "{found:?}"
    );
    assert_eq!(found.dkim_domains, [DOMAIN]);
    assert_eq!(
        found.dmarc,
        scribant_smtp::checks::Outcome::Pass,
        "{found:?}"
    );

    // Grace's is sent; Linus's waits, and is tried again when its time comes.
    let recorded = until(async || {
        let s = statuses(&w, item).await;
        (s.len() == 2).then_some(s)
    })
    .await;
    assert_eq!(recorded[&grace.to_string()], "sent");
    assert_eq!(recorded[&linus.to_string()], "waiting");
    sink.refuse.lock().unwrap().clear();
    let admin = sqlx::PgPool::connect(&w.admin_url).await.unwrap();
    let due = sqlx::query(
        "UPDATE jobs SET run_at = now() WHERE kind = 'send_mail' AND payload->>'item' = $1 AND payload->>'attempt' = '1'",
    )
    .bind(item.to_string())
    .execute(&admin)
    .await
    .unwrap();
    assert_eq!(due.rows_affected(), 1);
    // The workers are told, as queuing a job tells them.
    sqlx::query("SELECT pg_notify($1, '')")
        .bind(scribant_store::JOBS_CHANNEL)
        .execute(&admin)
        .await
        .unwrap();
    let second = until(async || sink.served().get(1).cloned()).await;
    assert_eq!(second.to, ["linus@outside.example"]);
    until(async || (statuses(&w, item).await[&linus.to_string()] == "sent").then_some(())).await;

    // A bounce for Grace comes back to the gateway, at the item's bounce address only.
    let gateway = w.server.as_ref().unwrap().smtp_addr().unwrap();
    let mut session = Smtp::open(gateway).await;
    assert!(
        session
            .command("EHLO mx.outside.example")
            .await
            .starts_with("250")
    );
    assert!(session.command("MAIL FROM:<>").await.starts_with("250"));
    let unknown = session
        .command(&format!(
            "RCPT TO:<bounce+{}@{DOMAIN}>",
            ObjectId::generate()
        ))
        .await;
    assert!(unknown.starts_with("550"), "{unknown}");
    let bounce = format!(
        "From: Mail Delivery System <MAILER-DAEMON@mx.outside.example>\r\n\
         To: bounce+{item}@{DOMAIN}\r\n\
         Subject: Undelivered Mail Returned to Sender\r\n\
         Date: Fri, 20 Nov 2026 10:00:00 +0000\r\n\
         Message-ID: <dsn-1@mx.outside.example>\r\n\
         Auto-Submitted: auto-replied\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: multipart/report; report-type=delivery-status; boundary=\"b\"\r\n\
         \r\n\
         --b\r\n\
         Content-Type: text/plain\r\n\
         \r\n\
         Your message could not be delivered.\r\n\
         --b\r\n\
         Content-Type: message/delivery-status\r\n\
         \r\n\
         Reporting-MTA: dns; mx.outside.example\r\n\
         \r\n\
         Final-Recipient: rfc822; grace@outside.example\r\n\
         Action: failed\r\n\
         Status: 5.1.1\r\n\
         Diagnostic-Code: smtp; 550 5.1.1 User unknown\r\n\
         --b\r\n\
         Content-Type: text/rfc822-headers\r\n\
         \r\n\
         Message-ID: <{item}@{DOMAIN}>\r\n\
         --b--\r\n"
    );
    let rcpt = session
        .command(&format!("RCPT TO:<bounce+{item}@{DOMAIN}>"))
        .await;
    assert!(rcpt.starts_with("250"), "{rcpt}");
    assert!(session.command("DATA").await.starts_with("354"));
    let delivered = session.data(bounce.as_bytes()).await;
    assert!(delivered.starts_with("250"), "{delivered}");
    assert_eq!(statuses(&w, item).await[&grace.to_string()], "failed");
    let marks = w.store.annotations(&w.ben, item).await.unwrap();
    let graces = marks
        .iter()
        .find(|a| a.kind == builtin::mail_outgoing() && a.key == grace.to_string())
        .unwrap();
    assert_eq!(graces.value["reply"], json!("550 5.1.1 User unknown"));

    // A report sent to Ben's own address, returning the item, is read too.
    let to_ben = bounce
        .replace(
            &format!("To: bounce+{item}@{DOMAIN}"),
            &format!("To: ben@{DOMAIN}"),
        )
        .replace("grace@outside.example", "linus@outside.example")
        .replace("dsn-1@", "dsn-2@");
    assert!(session.command("RSET").await.starts_with("250"));
    assert!(session.command("MAIL FROM:<>").await.starts_with("250"));
    let rcpt = session.command(&format!("RCPT TO:<ben@{DOMAIN}>")).await;
    assert!(rcpt.starts_with("250"), "{rcpt}");
    assert!(session.command("DATA").await.starts_with("354"));
    let delivered = session.data(to_ben.as_bytes()).await;
    assert!(delivered.starts_with("250"), "{delivered}");
    assert_eq!(statuses(&w, item).await[&linus.to_string()], "failed");

    // Each report joins the conversation, for Ben, as mail sent by itself.
    let container = w.store.mail_container(&w.ben).await.unwrap();
    let reports: Vec<_> = w
        .store
        .children(&w.ben, container.id, false)
        .await
        .unwrap()
        .into_iter()
        .filter(|o| o.type_ref.name == builtin::mail_item() && o.body["reply_to"] == json!(item))
        .collect();
    assert_eq!(reports.len(), 2);
    for report in reports {
        assert_eq!(report.body["conversation"], json!(item));
        assert_eq!(report.body["automatic"], json!(true));
        assert_eq!(report.body["external"], json!(true));
    }
}

#[tokio::test]
async fn relayed_mail_goes_over_tls_with_the_relays_password() {
    let made = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![made.cert.der().clone()],
            rustls::pki_types::PrivateKeyDer::Pkcs8(made.signing_key.serialize_der().into()),
        )
        .unwrap();
    let sink = Sink {
        tls: Some(Arc::new(tls)),
        ..Sink::default()
    };
    let port = sink.clone().start().await;
    let dir = tempfile::tempdir().unwrap();
    let ca = dir.path().join("relay-ca.pem");
    std::fs::write(&ca, made.cert.pem()).unwrap();
    let password = dir.path().join("relay-password");
    std::fs::write(&password, "s3cret relay password\n").unwrap();
    std::fs::set_permissions(
        &password,
        std::os::unix::fs::PermissionsExt::from_mode(0o600),
    )
    .unwrap();
    let dns = dns_server(zone()).await;
    let w = world_with(Mode::Tls, |config| {
        config.mail.nameservers = vec![dns];
        config.mail.hostname = Some(HELLO.into());
        config.mail.relay = Some(RelayConfig {
            host: "localhost".into(),
            port,
            tls: RelayTls::Starttls,
            username: Some(format!("postmaster@{DOMAIN}")),
            password_file: Some(password.clone()),
            ca_file: Some(ca.clone()),
            mailgun: None,
        });
    })
    .await;
    org_with_domain(&w).await;
    let grace = contact(&w, "grace@outside.example").await;
    let item = ben_sends(&w, json!({ "to": [grace] })).await;

    let served = until(async || sink.served().first().cloned()).await;
    assert!(served.tls);
    assert_eq!(
        served.auth.as_deref(),
        Some(format!("\0postmaster@{DOMAIN}\0s3cret relay password").as_str())
    );
    assert_eq!(served.from, format!("bounce+{item}@{DOMAIN}"));
    assert_eq!(served.accepted, ["grace@outside.example"]);
    until(async || (statuses(&w, item).await.get(&grace.to_string())? == "sent").then_some(()))
        .await;
}

/// An event as Mailgun posts it, signed with `key`, `age` seconds ago.
fn mailgun_event(key: &str, age: i64, token: &str, data: &serde_json::Value) -> String {
    let timestamp = time::OffsetDateTime::now_utc().unix_timestamp() - age;
    let signature = ring::hmac::sign(
        &ring::hmac::Key::new(ring::hmac::HMAC_SHA256, key.as_bytes()),
        format!("{timestamp}{token}").as_bytes(),
    );
    let hex = signature.as_ref().iter().fold(String::new(), |mut hex, b| {
        std::fmt::Write::write_fmt(&mut hex, format_args!("{b:02x}")).unwrap();
        hex
    });
    json!({
        "signature": { "timestamp": timestamp.to_string(), "token": token, "signature": hex },
        "event-data": data,
    })
    .to_string()
}

/// Posts `body` to the server's Mailgun route, and gives back the response's status.
async fn post_mailgun(w: &World, body: &str) -> u16 {
    let mut tcp = TcpStream::connect(w.addr()).await.unwrap();
    tcp.write_all(
        format!(
            "POST /mail/relay/mailgun HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            w.host,
            body.len()
        )
        .as_bytes(),
    )
    .await
    .unwrap();
    let mut response = String::new();
    tcp.read_to_string(&mut response).await.unwrap();
    response
        .strip_prefix("HTTP/1.1 ")
        .and_then(|r| r.get(..3))
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("{response}"))
}

#[tokio::test]
async fn mailguns_signed_event_marks_a_recipient_it_could_not_reach() {
    const KEY: &str = "key-mailgun-webhook-signing-test";
    let sink = Sink::default();
    let made = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![made.cert.der().clone()],
            rustls::pki_types::PrivateKeyDer::Pkcs8(made.signing_key.serialize_der().into()),
        )
        .unwrap();
    let sink = Sink {
        tls: Some(Arc::new(tls)),
        ..sink
    };
    let port = sink.clone().start().await;
    let dir = tempfile::tempdir().unwrap();
    let ca = dir.path().join("relay-ca.pem");
    std::fs::write(&ca, made.cert.pem()).unwrap();
    let key = dir.path().join("mailgun-signing-key");
    std::fs::write(&key, format!("{KEY}\n")).unwrap();
    std::fs::set_permissions(&key, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    let dns = dns_server(zone()).await;
    let w = world_with(Mode::Proxy, |config| {
        config.mail.nameservers = vec![dns];
        config.mail.hostname = Some(HELLO.into());
        config.mail.relay = Some(RelayConfig {
            host: "localhost".into(),
            port,
            tls: RelayTls::Starttls,
            username: None,
            password_file: None,
            ca_file: Some(ca.clone()),
            mailgun: Some(MailgunEvents {
                signing_key_file: key.clone(),
            }),
        });
    })
    .await;
    org_with_domain(&w).await;
    let grace = contact(&w, "grace@outside.example").await;
    let alan = contact(&w, "alan@outside.example").await;
    let item = ben_sends(&w, json!({ "to": [grace, alan] })).await;
    until(async || {
        let now = statuses(&w, item).await;
        (now.get(&grace.to_string())? == "sent" && now.get(&alan.to_string())? == "sent")
            .then_some(())
    })
    .await;

    // What Mailgun posted for step 7's test: Gmail refused the address.
    let failed = |recipient: &str| {
        json!({
            "event": "failed",
            "severity": "permanent",
            "reason": "bounce",
            "recipient": recipient,
            "message": { "headers": { "message-id": format!("{item}@{DOMAIN}") } },
            "delivery-status": {
                "code": 550,
                "enhanced-code": "5.1.1",
                "message": "5.1.1 The email account that you tried to reach does not exist.",
            },
        })
    };
    let grace_failed = failed("grace@outside.example");

    // Not Mailgun's: signed with another key, or not an event at all.
    let forged = mailgun_event("someone else's key", 0, "token-1", &grace_failed);
    assert_eq!(post_mailgun(&w, &forged).await, 401);
    assert_eq!(post_mailgun(&w, "{}").await, 406);
    // Too old to believe.
    let stale = mailgun_event(KEY, 10 * 60 * 60, "token-2", &grace_failed);
    assert_eq!(post_mailgun(&w, &stale).await, 406);
    assert_eq!(statuses(&w, item).await[&grace.to_string()], "sent");

    // Mailgun's own: Grace is marked failed, Alan is not.
    let genuine = mailgun_event(KEY, 30, "token-3", &grace_failed);
    assert_eq!(post_mailgun(&w, &genuine).await, 200);
    let now = statuses(&w, item).await;
    assert_eq!(now[&grace.to_string()], "failed");
    assert_eq!(now[&alan.to_string()], "sent");
    let words = w
        .store
        .annotations(&w.ben, item)
        .await
        .unwrap()
        .into_iter()
        .find(|a| a.kind == builtin::mail_outgoing() && a.key == grace.to_string())
        .unwrap()
        .value;
    assert_eq!(
        words["reply"],
        "5.1.1 The email account that you tried to reach does not exist."
    );
    // A notice joins the conversation, for Ben, as mail sent by itself, so that he finds the
    // failure in his Inbox.
    let notices = async || {
        let container = w.store.mail_container(&w.ben).await.unwrap();
        w.store
            .children(&w.ben, container.id, false)
            .await
            .unwrap()
            .into_iter()
            .filter(|o| {
                o.type_ref.name == builtin::mail_item() && o.body["reply_to"] == json!(item)
            })
            .collect::<Vec<_>>()
    };
    let notice = notices().await;
    assert_eq!(notice.len(), 1);
    assert_eq!(notice[0].body["conversation"], json!(item));
    assert_eq!(notice[0].body["automatic"], json!(true));
    assert_eq!(
        notice[0].body["checks"],
        json!("relay=mailgun; signature=pass")
    );
    assert!(
        notice[0].body["subject"]
            .as_str()
            .unwrap()
            .starts_with("Not delivered"),
        "{}",
        notice[0].body
    );
    // Posted again, as Mailgun may: taken once, and no second notice.
    assert_eq!(post_mailgun(&w, &genuine).await, 200);
    // The same failure in a new event, as a relay may send: no news, so no notice.
    let again = mailgun_event(KEY, 0, "token-6", &grace_failed);
    assert_eq!(post_mailgun(&w, &again).await, 200);
    assert_eq!(notices().await.len(), 1);

    // Mailgun will try Alan again: nothing changes yet.
    let mut deferred = failed("alan@outside.example");
    deferred["severity"] = "temporary".into();
    let deferred = mailgun_event(KEY, 0, "token-4", &deferred);
    assert_eq!(post_mailgun(&w, &deferred).await, 200);
    assert_eq!(statuses(&w, item).await[&alan.to_string()], "sent");

    // Mail Scribant never sent, or another instance's, is acknowledged and passed over.
    let mut elsewhere = failed("alan@outside.example");
    elsewhere["message"]["headers"]["message-id"] = "20261121.1234@mailgun.example".into();
    let elsewhere = mailgun_event(KEY, 0, "token-5", &elsewhere);
    assert_eq!(post_mailgun(&w, &elsewhere).await, 200);
    assert_eq!(statuses(&w, item).await[&alan.to_string()], "sent");
}

/// A session with the gateway.
struct Smtp {
    reader: BufReader<TcpStream>,
}

impl Smtp {
    async fn open(addr: SocketAddr) -> Self {
        let mut session = Self {
            reader: BufReader::new(TcpStream::connect(addr).await.unwrap()),
        };
        session.reply().await;
        session
    }

    async fn reply(&mut self) -> String {
        let mut whole = String::new();
        loop {
            let mut line = String::new();
            self.reader.read_line(&mut line).await.unwrap();
            assert!(!line.is_empty(), "the gateway closed the connection");
            whole.push_str(&line);
            if line.as_bytes().get(3) != Some(&b'-') {
                return whole;
            }
        }
    }

    async fn command(&mut self, line: &str) -> String {
        self.reader
            .get_mut()
            .write_all(format!("{line}\r\n").as_bytes())
            .await
            .unwrap();
        self.reply().await
    }

    async fn data(&mut self, message: &[u8]) -> String {
        let stream = self.reader.get_mut();
        stream.write_all(message).await.unwrap();
        stream.write_all(b".\r\n").await.unwrap();
        self.reply().await
    }
}

/// The website's help form, as its own service runs it, with `gateway` as the support
/// address's mail server: signed with the test key for `site.example`.
fn help_form(gateway: SocketAddr, dns: SocketAddr, dir: &std::path::Path) -> axum::Router {
    let key = dir.join("help-dkim.pem");
    let der = base64::engine::general_purpose::STANDARD.encode(DKIM_KEY);
    let lines: Vec<&str> = der
        .as_bytes()
        .chunks(64)
        .map(|line| std::str::from_utf8(line).unwrap())
        .collect();
    std::fs::write(
        &key,
        format!(
            "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
            lines.join("\n")
        ),
    )
    .unwrap();
    scribant_help::service::router(&scribant_help::service::Config {
        listen: SocketAddr::from(([127, 0, 0, 1], 0)),
        origin: "https://site.example".into(),
        path: "/help/ask".into(),
        forwarded_for: false,
        mail: scribant_help::mail::MailConfig {
            to: format!("help@{DOMAIN}"),
            from: "form@site.example".into(),
            from_name: "Website help form".into(),
            host: Some(gateway.ip().to_string()),
            port: gateway.port(),
            dkim: Some(scribant_help::mail::DkimConfig {
                selector: "form".into(),
                key,
            }),
            nameservers: vec![dns],
        },
        limits: scribant_help::service::Limits {
            seconds_before_sending: 0,
            ..scribant_help::service::Limits::default()
        },
    })
    .unwrap()
}

/// One request to the help form's service: its status and what it answered.
async fn asked(
    form: &axum::Router,
    request: axum::http::Request<axum::body::Body>,
) -> (u16, serde_json::Value) {
    use tower::ServiceExt as _;
    let mut request = request;
    let peer = SocketAddr::from(([127, 0, 0, 1], 4000));
    request
        .extensions_mut()
        .insert(axum::extract::ConnectInfo(peer));
    let response = form.clone().oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let body = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    (status, serde_json::from_slice(&body).unwrap())
}

#[tokio::test]
async fn a_question_asked_on_the_website_arrives_as_a_ticket_and_is_answered() {
    let sink = Sink::default();
    let port = sink.clone().start().await;
    let zone = zone();
    // The form's own domain publishes its key and asks for forgeries to be refused. It has no
    // SPF record: the gateway sees the form's service at a private address.
    publish_txt(
        &zone,
        "form._domainkey.site.example",
        &format!(
            "v=DKIM1; k=rsa; p={}",
            base64::engine::general_purpose::STANDARD.encode(DKIM_PUBLIC)
        ),
    );
    publish_txt(&zone, "_dmarc.site.example", "v=DMARC1; p=reject");
    // The asker's own mail server.
    publish_mx(&zone, "far.example", 10, "mx.outside.example");
    let dns = dns_server(zone).await;
    let w = world_with(Mode::Tls, |config| {
        config.mail.nameservers = vec![dns];
        config.mail.hostname = Some(HELLO.into());
        config.mail.direct_port = port;
        config.smtp = Some(SmtpConfig {
            listen: SocketAddr::from(([127, 0, 0, 1], 0)),
            hostname: format!("mx.{DOMAIN}"),
            clamav: None,
        });
    })
    .await;
    org_with_domain(&w).await;

    // The support mailbox, help@, which Ben reads: each conversation in it is a ticket.
    let team = w.store.create_group(&w.ada, "Help desk").await.unwrap();
    w.store
        .add_to_group(&w.ada, team, w.ben.actor())
        .await
        .unwrap();
    let help = w
        .store
        .create_role_mailbox(&mail(&w.ada), "help", "Help", team)
        .await
        .unwrap();
    w.store
        .update_role_mailbox(
            &mail(&w.ada),
            help.id,
            &scribant_store::RoleMailboxChange {
                support: Some(true),
                ticket_key: Some("HELP".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    w.store
        .add_mail_address(
            &w.ada,
            &format!("help@{DOMAIN}"),
            AddressTarget::Mailbox(help.id),
        )
        .await
        .unwrap();

    // Someone opens the Help page, writes a question, attaches their server's log, and sends.
    let dir = tempfile::tempdir().unwrap();
    let gateway = w.server.as_ref().unwrap().smtp_addr().unwrap();
    let form = help_form(gateway, dns, dir.path());
    let page = axum::http::Request::builder()
        .uri("/help/ask")
        .body(axum::body::Body::empty())
        .unwrap();
    let (status, opened) = asked(&form, page).await;
    assert_eq!(status, 200);
    let token = opened["token"].as_str().unwrap();
    let log = b"scribant  | the certificate could not be renewed\n";
    let written = scribant_help::question::written(
        "----question",
        &[
            ("name", None, b"Kim Lee"),
            ("email", None, b"kim@far.example"),
            ("about", None, b"running"),
            (
                "message",
                None,
                b"The certificate did not renew last night.\r\nWhat do I look at first?",
            ),
            ("version", None, b"0.4.0"),
            ("website", None, b""),
            ("file", Some("server.log"), log),
        ],
    );
    let send = axum::http::Request::builder()
        .method("POST")
        .uri(format!("/help/ask?token={token}"))
        .header("origin", "https://site.example")
        .header("content-type", "multipart/form-data; boundary=----question")
        .body(axum::body::Body::from(written))
        .unwrap();
    let (status, answer) = asked(&form, send).await;
    assert_eq!(
        (status, &answer),
        (200, &json!({ "sent": true })),
        "{answer}"
    );

    // It is in the help mailbox, for Ben, from the form: the gateway found the form's
    // signature good, held nothing, and kept where the asker wants the answer.
    let container = w.store.mail_container(&w.ben).await.unwrap();
    let items = w.store.children(&w.ben, container.id, false).await.unwrap();
    let items: Vec<_> = items
        .into_iter()
        .filter(|o| o.type_ref.name == builtin::mail_item())
        .collect();
    assert_eq!(items.len(), 1);
    let question = &items[0];
    assert_eq!(question.body["to"], json!([help.audience]));
    assert_eq!(
        question.body["subject"],
        json!("Running a server: The certificate did not renew last night.")
    );
    let checks = question.body["checks"].as_str().unwrap();
    assert!(
        checks.contains("dkim=pass") && checks.contains("dmarc=pass"),
        "{checks}"
    );
    assert!(question.body.get("quarantine").is_none(), "{checks}");
    assert_eq!(
        question.body["answer_to"],
        json!([{ "address": "kim@far.example", "name": "Kim Lee" }])
    );
    assert_eq!(question.body["attachments"].as_array().unwrap().len(), 1);
    let sender = w
        .store
        .find_contact(&w.ben, &"form@site.example".parse().unwrap(), None)
        .await
        .unwrap();
    assert_eq!(question.body["from"], json!(sender.id));
    assert_eq!(sender.name.as_deref(), Some("Website help form"));

    // It is a ticket, the mailbox's first, and new.
    let ticket: Vec<_> = w
        .store
        .annotations(&w.ben, question.id)
        .await
        .unwrap()
        .into_iter()
        .filter(|a| a.kind == builtin::mail_ticket())
        .collect();
    assert_eq!(ticket.len(), 1);
    assert_eq!(ticket[0].key, help.id.to_string());
    assert_eq!(ticket[0].value["key"], "HELP");
    assert_eq!(ticket[0].value["number"], 1);
    assert_eq!(ticket[0].value["status"], "new");

    // Ben answers it from the help mailbox, to the address the question asks for, as the
    // apps address a reply. The answer goes to the asker's own mail server, in the
    // question's conversation.
    let kim = w
        .store
        .find_contact(&w.ben, &"kim@far.example".parse().unwrap(), Some("Kim Lee"))
        .await
        .unwrap()
        .id;
    let ctx = mail(&w.ben);
    let reply = NewObject::new(
        builtin::mail_item(),
        container.id,
        json!({
            "subject": "Re: Running a server: The certificate did not renew last night.",
            "from": help.audience,
            "to": [kim],
            "reply_to": question.id,
            "conversation": question.id,
            "body": scribant_model::rich_text::from_plain("Look at port 443 first.").0,
        }),
    );
    w.store.create(&ctx, reply).await.unwrap();
    let answered = until(async || sink.served().first().cloned()).await;
    assert_eq!(answered.to, ["kim@far.example"]);
    let text = String::from_utf8_lossy(&answered.data).into_owned();
    assert!(text.contains(&format!("help@{DOMAIN}")), "{text}");
    assert!(text.contains("Look at port 443 first."), "{text}");
    let asked_id = question.body["message_id"].as_str().unwrap();
    assert!(asked_id.ends_with("@site.example"), "{asked_id}");
    assert!(
        text.contains(&format!("In-Reply-To: <{asked_id}>")),
        "{text}"
    );
}
