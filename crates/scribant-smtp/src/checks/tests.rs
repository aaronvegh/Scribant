//! The checks against a test DNS server, with messages signed as their senders would sign them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use mail_auth::crypto::Ed25519Key;
use mail_auth::dkim::DkimSigner;
use mail_auth::hickory_resolver::proto::op::{Message, MessageType, OpCode, ResponseCode};
use mail_auth::hickory_resolver::proto::rr::rdata::{A, MX, TXT};
use mail_auth::hickory_resolver::proto::rr::{Name, RData, Record, RecordType};
use tokio::net::UdpSocket;

use super::*;

/// Records by lower-case name, without a final dot: TXT, but for values written `MX <preference>
/// <host>` or `A <address>`.
pub(crate) type Zone = Arc<Mutex<HashMap<String, Vec<String>>>>;

/// An authoritative DNS server on a random port of 127.0.0.1 answering TXT, MX and A queries
/// from `zone`, an empty answer for other types at a known name, and NXDOMAIN for other names.
pub(crate) async fn dns_server(zone: Zone) -> SocketAddr {
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr = socket.local_addr().unwrap();
    tokio::spawn(async move {
        let mut buffer = vec![0u8; 4096];
        loop {
            let Ok((n, from)) = socket.recv_from(&mut buffer).await else {
                return;
            };
            let Ok(query) = Message::from_vec(&buffer[..n]) else {
                continue;
            };
            let mut response = Message::response(query.metadata.id, OpCode::Query);
            response.metadata.authoritative = true;
            response.metadata.recursion_desired = query.metadata.recursion_desired;
            response.metadata.message_type = MessageType::Response;
            response.edns.clone_from(&query.edns);
            {
                let zone = zone.lock().unwrap();
                for q in &query.queries {
                    response.add_query(q.clone());
                    let name = q.name().to_ascii().trim_end_matches('.').to_lowercase();
                    let Some(values) = zone.get(&name) else {
                        response.metadata.response_code = ResponseCode::NXDomain;
                        continue;
                    };
                    for value in values {
                        let data = match (value.split_once(' '), q.query_type()) {
                            (Some(("MX", mx)), RecordType::MX) => {
                                let (preference, host) = mx.split_once(' ').unwrap();
                                let host = if host == "." {
                                    Name::root()
                                } else {
                                    Name::from_ascii(format!("{host}.")).unwrap()
                                };
                                RData::MX(MX::new(preference.parse().unwrap(), host))
                            }
                            (Some(("A", ip)), RecordType::A) => RData::A(A(ip.parse().unwrap())),
                            (Some(("MX" | "A", _)), _) => continue,
                            (_, RecordType::TXT) => {
                                let chunks: Vec<&[u8]> = value.as_bytes().chunks(255).collect();
                                RData::TXT(TXT::from_bytes(chunks))
                            }
                            _ => continue,
                        };
                        response.add_answer(Record::from_rdata(q.name().clone(), 60, data));
                    }
                }
            }
            let _ = socket.send_to(&response.to_vec().unwrap(), from).await;
        }
    });
    addr
}

pub(crate) fn publish(zone: &Zone, name: &str, value: &str) {
    zone.lock()
        .unwrap()
        .entry(name.to_owned())
        .or_default()
        .push(value.to_owned());
}

const PEER: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(192, 0, 2, 7));

/// `outside.example`: its mail comes from 192.0.2.7, it signs with Ed25519 under the selector
/// `s1`, and its DMARC policy is to reject.
struct Outside {
    zone: Zone,
    key: Vec<u8>,
}

impl Outside {
    fn new() -> Self {
        let key = Ed25519Key::generate_pkcs8().unwrap();
        let public = Ed25519Key::from_pkcs8_der(&key).unwrap().public_key();
        let zone = Zone::default();
        publish(&zone, "outside.example", "v=spf1 ip4:192.0.2.7 -all");
        publish(
            &zone,
            "s1._domainkey.outside.example",
            &format!(
                "v=DKIM1; k=ed25519; p={}",
                base64::engine::general_purpose::STANDARD.encode(public)
            ),
        );
        publish(&zone, "_dmarc.outside.example", "v=DMARC1; p=reject");
        publish(&zone, "lax.example", "v=spf1 ip4:198.51.100.1 -all");
        publish(&zone, "_dmarc.lax.example", "v=DMARC1; p=quarantine");
        Self { zone, key }
    }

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

    async fn checker(&self) -> Checker {
        let dns = dns_server(Arc::clone(&self.zone)).await;
        Checker::new(&[dns], "mx.acme.example").unwrap()
    }
}

fn mailbox(address: &str) -> Mailbox {
    let (local, domain) = address.split_once('@').unwrap();
    Mailbox {
        local: local.to_owned(),
        domain: domain.to_owned(),
    }
}

fn message(from: &str) -> String {
    format!(
        "From: Grace <{from}>\r\nTo: help@acme.example\r\nSubject: Hello\r\nDate: Fri, 20 Nov 2026 10:00:00 +0000\r\nMessage-ID: <1@outside.example>\r\n\r\nHello there.\r\n"
    )
}

#[tokio::test]
async fn genuine_mail_passes_every_check() {
    let outside = Outside::new();
    let checker = outside.checker().await;
    let raw = outside.sign(&message("grace@outside.example"));
    let results = checker
        .check(
            PEER,
            "mail.outside.example",
            Some(&mailbox("grace@outside.example")),
            &raw,
        )
        .await
        .unwrap();
    assert_eq!(results.spf, Outcome::Pass);
    assert_eq!(results.dkim, Outcome::Pass);
    assert_eq!(results.dkim_domains, ["outside.example"]);
    assert_eq!(results.dmarc, Outcome::Pass);
    assert_eq!(results.arc, Outcome::None);
    assert_eq!(results.dmarc_policy, DmarcPolicy::Reject);
    assert_eq!(results.from_domain, "outside.example");
    assert!(!results.must_refuse() && !results.is_forged());
    assert!(
        results
            .header
            .starts_with("Authentication-Results: mx.acme.example;")
    );
    assert!(results.header.contains("dmarc=pass"));
}

#[tokio::test]
async fn a_forgery_of_a_rejecting_domain_is_to_be_refused() {
    let outside = Outside::new();
    let checker = outside.checker().await;
    // From someone else's server, unsigned.
    let raw = message("grace@outside.example").into_bytes();
    let other: IpAddr = "203.0.113.9".parse().unwrap();
    let results = checker
        .check(
            other,
            "evil.example",
            Some(&mailbox("grace@outside.example")),
            &raw,
        )
        .await
        .unwrap();
    assert_eq!(results.spf, Outcome::Fail);
    assert_eq!(results.dkim, Outcome::None);
    assert_eq!(results.dmarc, Outcome::Fail);
    assert!(results.must_refuse());
}

#[tokio::test]
async fn a_signature_that_does_not_hold_fails() {
    let outside = Outside::new();
    let checker = outside.checker().await;
    let raw = String::from_utf8(outside.sign(&message("grace@outside.example")))
        .unwrap()
        .replace("Hello there.", "Send the money.");
    let results = checker
        .check(
            PEER,
            "mail.outside.example",
            Some(&mailbox("grace@outside.example")),
            raw.as_bytes(),
        )
        .await
        .unwrap();
    assert_eq!(results.dkim, Outcome::Fail);
    // SPF still passes and aligns, so DMARC passes: the sender's server did send it.
    assert_eq!(results.dmarc, Outcome::Pass);
}

#[tokio::test]
async fn a_forgery_of_a_quarantining_domain_is_forged_but_not_refused() {
    let outside = Outside::new();
    let checker = outside.checker().await;
    let raw = message("ben@lax.example").into_bytes();
    let results = checker
        .check(
            PEER,
            "mail.outside.example",
            Some(&mailbox("ben@lax.example")),
            &raw,
        )
        .await
        .unwrap();
    assert_eq!(results.spf, Outcome::Fail);
    assert_eq!(results.dmarc, Outcome::Fail);
    assert_eq!(results.dmarc_policy, DmarcPolicy::Quarantine);
    assert!(results.is_forged() && !results.must_refuse());
}

#[tokio::test]
async fn a_domain_with_no_records_proves_nothing() {
    let outside = Outside::new();
    let checker = outside.checker().await;
    publish(&outside.zone, "quiet.example", "unrelated");
    let raw = message("someone@quiet.example").into_bytes();
    let results = checker
        .check(
            PEER,
            "quiet.example",
            Some(&mailbox("someone@quiet.example")),
            &raw,
        )
        .await
        .unwrap();
    assert_eq!(results.spf, Outcome::None);
    assert_eq!(results.dkim, Outcome::None);
    assert_eq!(results.dmarc, Outcome::None);
    assert!(!results.must_refuse() && !results.is_forged());
}

#[tokio::test]
async fn a_bounce_is_checked_by_its_helo_name() {
    let outside = Outside::new();
    let checker = outside.checker().await;
    publish(
        &outside.zone,
        "mail.outside.example",
        "v=spf1 ip4:192.0.2.7 -all",
    );
    let raw = outside.sign(&message("mailer-daemon@outside.example"));
    let results = checker
        .check(PEER, "mail.outside.example", None, &raw)
        .await
        .unwrap();
    assert_eq!(results.spf, Outcome::Pass);
    assert_eq!(results.dmarc, Outcome::Pass);
}

#[tokio::test]
async fn a_message_with_no_from_has_no_domain_for_dmarc() {
    let outside = Outside::new();
    let checker = outside.checker().await;
    let results = checker
        .check(
            PEER,
            "x.example",
            None,
            b"Subject: no sender\r\n\r\nbody\r\n",
        )
        .await
        .unwrap();
    assert_eq!(results.from_domain, "");
    assert_ne!(results.dmarc, Outcome::Pass);
}
