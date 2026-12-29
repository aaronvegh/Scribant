#![allow(clippy::unwrap_used, reason = "tests")]

use crate::checks::tests::{Zone, dns_server, publish};
use crate::client::tests::{Script, server};
use crate::client::{Security, Session};

use super::*;

const MESSAGE: &[u8] = b"From: ben@acme.example\r\nSubject: Hi\r\n\r\nHello\r\n";

fn to(list: &[&str]) -> Vec<String> {
    list.iter().map(|&a| a.to_owned()).collect()
}

async fn direct(zone: Zone, port: u16) -> Deliverer {
    let dns = dns_server(zone).await;
    let route = Route::Direct {
        port,
        hello: "scribant.acme.example".into(),
    };
    Deliverer::new(route, &[dns]).unwrap()
}

#[tokio::test]
async fn direct_mail_goes_to_each_domains_mx_hosts_in_order_of_preference() {
    let script = Script {
        refuse: vec![
            ("gone@outside.example", "550 5.1.1 No such user"),
            ("full@outside.example", "452 4.2.2 Mailbox full"),
        ],
        ..Script::default()
    };
    let (sink, seen) = server(script).await;
    let zone = Zone::default();
    // The preferred host has no address, so the next is used.
    publish(&zone, "outside.example", "MX 20 mx2.outside.example");
    publish(&zone, "outside.example", "MX 10 mx1.outside.example");
    publish(&zone, "mx1.outside.example", "v=spf1 -all");
    publish(&zone, "mx2.outside.example", "A 127.0.0.1");
    // No MX: the domain itself takes the mail.
    publish(&zone, "plain.example", "A 127.0.0.1");
    // A null MX: it takes no mail.
    publish(&zone, "nomail.example", "MX 0 .");
    let deliverer = direct(zone, sink.port()).await;
    let recipients = to(&[
        "grace@outside.example",
        "gone@outside.example",
        "full@outside.example",
        "ada@plain.example",
        "who@nomail.example",
        "who@nowhere.example",
    ]);
    let done = deliverer
        .deliver("bounce+1@acme.example", &recipients, MESSAGE)
        .await;
    assert!(
        matches!(&done[0], Delivery::Sent(r) if r.starts_with("250")),
        "{done:?}"
    );
    assert_eq!(
        done[1],
        Delivery::Failed {
            reason: "550 5.1.1 No such user".into(),
            hard: true
        }
    );
    assert_eq!(done[2], Delivery::Deferred("452 4.2.2 Mailbox full".into()));
    assert!(matches!(&done[3], Delivery::Sent(_)), "{done:?}");
    assert!(
        matches!(&done[4], Delivery::Failed { reason, hard: true } if reason.contains("takes no mail")),
        "{done:?}"
    );
    assert!(
        matches!(&done[5], Delivery::Failed { reason, hard: true } if reason.contains("does not exist")),
        "{done:?}"
    );
    // One session for each domain that takes mail, greeting it by the instance's name.
    let seen = seen.lock().unwrap();
    let hellos = seen
        .commands
        .iter()
        .filter(|c| c.starts_with("EHLO"))
        .count();
    assert_eq!(hellos, 2, "{:?}", seen.commands);
    assert!(
        seen.commands
            .contains(&"EHLO scribant.acme.example".to_owned())
    );
}

#[tokio::test]
async fn a_server_that_cannot_be_reached_defers_its_recipients() {
    // Nothing listens on the port the sink had.
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let zone = Zone::default();
    publish(&zone, "outside.example", "MX 10 mx.outside.example");
    publish(&zone, "mx.outside.example", "A 127.0.0.1");
    let deliverer = direct(zone, port).await;
    let done = deliverer
        .deliver(
            "bounce+1@acme.example",
            &to(&["a@outside.example", "b@outside.example"]),
            MESSAGE,
        )
        .await;
    assert_eq!(done.len(), 2);
    assert!(
        done.iter().all(
            |d| matches!(d, Delivery::Deferred(why) if why.starts_with("mx.outside.example:"))
        ),
        "{done:?}"
    );
}

#[tokio::test]
async fn relayed_mail_goes_to_the_relay_in_one_session() {
    let (sink, seen) = server(Script::default()).await;
    let route = Route::Relay {
        host: "127.0.0.1".into(),
        port: sink.port(),
        session: Session {
            hello: "scribant.acme.example".into(),
            server: "127.0.0.1".into(),
            security: Security::Opportunistic,
            credentials: None,
        },
    };
    let deliverer = Deliverer::new(route, &[dns_server(Zone::default()).await]).unwrap();
    let done = deliverer
        .deliver(
            "bounce+1@acme.example",
            &to(&["a@one.example", "b@two.example"]),
            MESSAGE,
        )
        .await;
    assert!(
        done.iter().all(|d| matches!(d, Delivery::Sent(_))),
        "{done:?}"
    );
    let seen = seen.lock().unwrap();
    let to: Vec<&String> = seen
        .commands
        .iter()
        .filter(|c| c.starts_with("RCPT"))
        .collect();
    assert_eq!(to, ["RCPT TO:<a@one.example>", "RCPT TO:<b@two.example>"]);
}
