#![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

use std::net::{IpAddr, Ipv4Addr};

use base64::Engine as _;
use serde_json::json;

use super::*;
use crate::checks::tests::{Zone, dns_server, publish};
use crate::checks::{Checker, Outcome};

/// A test key only, made for these tests: RSA-2048 as PKCS #8, and its public half.
const KEY: &[u8] = include_bytes!("test-key.der");
const PUBLIC: &[u8] = include_bytes!("test-key.pub.der");

fn doc() -> Value {
    json!({ "type": "doc", "content": [
        { "type": "heading", "attrs": { "level": 2 }, "content": [{ "type": "text", "text": "Order <1234>" }] },
        { "type": "paragraph", "content": [
            { "type": "text", "text": "Hi " },
            { "type": "mention", "attrs": { "kind": "user", "id": "0192e4a0-0000-7000-8000-000000000001", "label": "Ben" } },
            { "type": "text", "text": ", see " },
            { "type": "text", "text": "the site", "marks": [{ "type": "link", "attrs": { "href": "https://acme.example/a?b=1&c=2" } }] },
            { "type": "text", "text": " and " },
            { "type": "text", "text": "our plan", "marks": [{ "type": "link", "attrs": { "href": "coldline:0192e4a0-0000-7000-8000-000000000002" } }] },
            { "type": "hardBreak" },
            { "type": "text", "text": "Thanks", "marks": [{ "type": "bold" }, { "type": "italic" }] }
        ]},
        { "type": "blockquote", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Where is it?" }] }] },
        { "type": "orderedList", "attrs": { "start": 3 }, "content": [
            { "type": "listItem", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Pack" }] }] },
            { "type": "listItem", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Ship" }] }] }
        ]},
        { "type": "paragraph", "content": [
            { "type": "image", "attrs": { "file": "0192e4a0-0000-7000-8000-000000000003", "alt": "Logo" } },
            { "type": "image", "attrs": { "file": "0192e4a0-0000-7000-8000-000000000004", "alt": "Chart" } }
        ]}
    ]})
}

#[test]
fn rich_text_becomes_html_with_nothing_unescaped() {
    let cid = |file: &str| (file.ends_with('3')).then(|| content_id(file));
    let html = html(&doc(), &cid);
    assert!(html.contains("<h2>Order &lt;1234&gt;</h2>"), "{html}");
    assert!(
        html.contains("Hi @Ben, see <a href=\"https://acme.example/a?b=1&amp;c=2\">the site</a>"),
        "{html}"
    );
    // A link to a Scribant object means nothing outside.
    assert!(html.contains(" and our plan<br>"), "{html}");
    assert!(html.contains("<strong><em>Thanks</em></strong>"), "{html}");
    assert!(
        html.contains("<blockquote><p>Where is it?</p>\n</blockquote>"),
        "{html}"
    );
    assert!(html.contains("<ol start=\"3\"><li><p>Pack</p>"), "{html}");
    assert!(
        html.contains(
            "<img src=\"cid:0192e4a0-0000-7000-8000-000000000003@scribant\" alt=\"Logo\">Chart"
        ),
        "{html}"
    );
}

#[test]
fn rich_text_becomes_plain_text() {
    assert_eq!(
        text(&doc()),
        "Order <1234>\n\n\
         Hi @Ben, see the site <https://acme.example/a?b=1&c=2> and our plan\nThanks\n\n\
         > Where is it?\n\n\
         3. Pack\n4. Ship\n\n\
         [Logo][Chart]\n"
    );
}

fn message() -> Message {
    Message {
        from: Named {
            name: Some("Ben \"B\" Smith".into()),
            address: "ben@acme.example".into(),
        },
        to: vec![Named {
            name: Some("Grace Hopper".into()),
            address: "grace@outside.example".into(),
        }],
        cc: vec![Named {
            name: None,
            address: "help@acme.example".into(),
        }],
        reply_to: vec![Named {
            name: Some("The desk".into()),
            address: "desk@acme.example".into(),
        }],
        subject: "Your order\r\nBcc: everyone@outside.example".into(),
        body: Some(doc()),
        date: 1_795_000_000,
        message_id: "0192e4a0-0000-7000-8000-00000000000a@acme.example".into(),
        in_reply_to: Some("m1@outside.example".into()),
        references: vec!["m0@outside.example".into(), "m1@outside.example".into()],
        auto: Some(Auto::Replied),
        attachments: vec![Part {
            name: "invoice.pdf".into(),
            media_type: "application/pdf".into(),
            content: b"%PDF-1.7 test".to_vec(),
        }],
        images: vec![(
            "0192e4a0-0000-7000-8000-000000000003".into(),
            Part {
                name: "logo.png".into(),
                media_type: "image/png".into(),
                content: b"\x89PNG\r\n\x1a\n".to_vec(),
            },
        )],
    }
}

#[test]
fn a_message_reads_back_as_it_was_meant_with_no_header_injected() {
    let raw = compose(&message()).unwrap();
    let wire = String::from_utf8_lossy(&raw);
    assert!(!wire.contains("\r\nBcc:"), "{wire}");
    assert!(
        wire.contains("\r\nAuto-Submitted: auto-replied\r\n"),
        "{wire}"
    );
    assert!(
        wire.contains("<0192e4a0-0000-7000-8000-000000000003@scribant>"),
        "{wire}"
    );
    let read = crate::message::read(&raw).unwrap();
    assert_eq!(read.subject, "Your order  Bcc: everyone@outside.example");
    let from = read.from.unwrap();
    assert_eq!(from.address, "ben@acme.example");
    assert_eq!(from.name.as_deref(), Some("Ben \"B\" Smith"));
    assert_eq!(read.to[0].address, "grace@outside.example");
    assert_eq!(read.cc[0].address, "help@acme.example");
    assert_eq!(read.reply_to.len(), 1);
    assert_eq!(read.reply_to[0].address, "desk@acme.example");
    assert_eq!(read.reply_to[0].name.as_deref(), Some("The desk"));
    assert_eq!(
        read.message_id.as_deref(),
        Some("0192e4a0-0000-7000-8000-00000000000a@acme.example")
    );
    assert_eq!(read.answers, ["m1@outside.example", "m0@outside.example"]);
    assert_eq!(read.date, Some(1_795_000_000));
    assert!(read.text.contains("Hi @Ben"), "{}", read.text);
    assert!(
        read.html
            .unwrap()
            .html
            .contains("<strong><em>Thanks</em></strong>")
    );
    let names: Vec<&str> = read.attachments.iter().map(|a| a.name.as_str()).collect();
    assert!(names.contains(&"invoice.pdf"), "{names:?}");
}

#[tokio::test]
async fn a_signed_message_passes_dkim_as_its_recipient_checks_it() {
    let zone: Zone = Zone::default();
    publish(
        &zone,
        "scribant-202612._domainkey.acme.example",
        &format!(
            "v=DKIM1; k=rsa; p={}",
            base64::engine::general_purpose::STANDARD.encode(PUBLIC)
        ),
    );
    publish(&zone, "acme.example", "v=spf1 ip4:192.0.2.9 -all");
    publish(&zone, "_dmarc.acme.example", "v=DMARC1; p=reject");
    let dns = dns_server(zone).await;
    let gateway = Checker::new(&[dns], "mx.outside.example").unwrap();
    let raw = compose(&message()).unwrap();
    let signed = sign(&raw, "acme.example", "scribant-202612", KEY).unwrap();
    let from = crate::command::Mailbox {
        local: "bounce+1".into(),
        domain: "acme.example".into(),
    };
    let peer = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 9));
    let found = gateway
        .check(peer, "mx.acme.example", Some(&from), &signed)
        .await
        .unwrap();
    assert_eq!(found.dkim, Outcome::Pass, "{found:?}");
    assert_eq!(found.dkim_domains, ["acme.example"]);
    assert_eq!(found.dmarc, Outcome::Pass, "{found:?}");

    // Changed on the way, it fails.
    let mut changed = signed.clone();
    let at = changed.windows(5).position(|w| w == b"Hi @B").unwrap();
    changed[at] = b'h';
    let found = gateway
        .check(peer, "mx.acme.example", Some(&from), &changed)
        .await
        .unwrap();
    assert_eq!(found.dkim, Outcome::Fail, "{found:?}");

    assert!(sign(&raw, "acme.example", "s", b"not a key").is_err());
}
