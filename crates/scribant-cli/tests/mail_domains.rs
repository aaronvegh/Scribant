//! `scribant admin domain` and `scribant admin address` (spec 6.8, 10.1, decision 0042), from
//! the CLI's own enrolled device, against a real server and a real PostgreSQL in Docker: a
//! domain is added and its records printed, listed, checked, and removed once no address is on
//! it; addresses are given to a person and a role mailbox, listed and taken away. A member's
//! device is refused. The records' check against DNS itself is the server's tests'.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::{admin, world_with};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_owner_adds_a_mail_domain_and_addresses_from_the_cli() {
    // The discard port: a check asks nobody outside, and finds nothing.
    let w = world_with(|c| {
        c.mail.nameservers = vec![std::net::SocketAddr::from(([127, 0, 0, 1], 9))];
    })
    .await;
    let ada = w.enrol("ada", &w.owner_code);
    let invited = admin(&ada, &["invite", "Ben", "--json"]).json();
    let ben_id = invited["user"].as_str().unwrap().to_owned();
    let ben = w.enrol("ben", invited["code"].as_str().unwrap());

    // Added, it prints the four records to publish, and as zone file lines.
    let added = admin(&ada, &["domain", "add", "Acme-Mail.example"]).ok();
    assert!(
        added.contains("added mail domain acme-mail.example"),
        "{added}"
    );
    assert!(
        added.contains("scribant admin domain check acme-mail.example"),
        "{added}"
    );
    for wanted in [
        "MX    acme-mail.example",
        "10 acme.example.",
        "v=spf1 a:acme.example ~all",
        "._domainkey.acme-mail.example",
        "v=DKIM1; k=rsa; p=",
        "_dmarc.acme-mail.example",
        "v=DMARC1; p=quarantine; adkim=r; aspf=r",
        "acme-mail.example. 3600 IN MX 10 acme.example.",
        "\"v=DKIM1; k=rsa; p=",
    ] {
        assert!(added.contains(wanted), "{wanted:?} in {added}");
    }
    let refused = admin(&ada, &["domain", "add", "acme-mail.example"]).refused();
    assert!(refused.contains("already in use"), "{refused}");
    assert!(
        admin(&ada, &["domain", "add", "localhost"])
            .refused()
            .contains("not a mail domain")
    );
    assert!(
        !admin(&ben, &["domain", "add", "ben.example"])
            .refused()
            .is_empty()
    );
    assert!(!admin(&ben, &["domain", "list"]).refused().is_empty());

    let listed = admin(&ada, &["domain", "list", "--json"]).json();
    assert_eq!(listed[0]["name"], "acme-mail.example");
    assert_eq!(listed[0]["state"], "unchecked");
    let records = admin(&ada, &["domain", "records", "acme-mail.example", "--json"]).json();
    let kinds: Vec<&str> = records["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["mx", "spf", "dkim", "dmarc"]);
    assert!(
        admin(&ada, &["domain", "records", "nowhere.example"])
            .refused()
            .contains("no mail domain nowhere.example")
    );

    // Nothing answers: each record is said to have failed, and what to publish is shown.
    let checked = admin(&ada, &["domain", "check", "acme-mail.example"]).ok();
    assert!(
        checked.contains("acme-mail.example: not verified"),
        "{checked}"
    );
    assert!(checked.contains("MX    failed"), "{checked}");
    assert!(checked.contains("publish:  10 acme.example."), "{checked}");
    let checked = admin(&ada, &["domain", "check", "acme-mail.example", "--json"]).json();
    assert!(checked["checked_at"].is_string());
    assert!(checked["verified_at"].is_null());
    assert_eq!(checked["records"][0]["status"], "failed");

    // Addresses, for a person by name and for a role mailbox by its address.
    admin(&ada, &["group", "create", "Support team"]).ok();
    admin(
        &ada,
        &[
            "mailbox",
            "create",
            "support",
            "--name",
            "Support",
            "--group",
            "Support team",
        ],
    )
    .ok();
    let given = admin(
        &ada,
        &["address", "add", "Ben@acme-mail.example", "--user", "Ben"],
    )
    .ok();
    assert!(
        given.contains("ben@acme-mail.example now reaches Ben"),
        "{given}"
    );
    let given = admin(
        &ada,
        &[
            "address",
            "add",
            "help@acme-mail.example",
            "--mailbox",
            "support@",
            "--json",
        ],
    )
    .json();
    assert_eq!(given["reaches"], "support@");
    assert!(
        admin(&ada, &["address", "add", "x@acme-mail.example"])
            .refused()
            .contains("--user")
    );
    assert!(
        admin(
            &ada,
            &["address", "add", "x@other.example", "--user", "Ada"]
        )
        .refused()
        .contains("no mail domain other.example")
    );
    assert!(
        !admin(
            &ben,
            &["address", "add", "b@acme-mail.example", "--user", "Ben"]
        )
        .refused()
        .is_empty()
    );
    let listed = admin(&ada, &["address", "list", "--json"]).json();
    let rows: Vec<(&str, &str)> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            (
                a["address"].as_str().unwrap(),
                a["reaches"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("ben@acme-mail.example", "Ben"),
            ("help@acme-mail.example", "support@")
        ]
    );
    assert_eq!(listed[0]["user"], ben_id.as_str());
    let table = admin(&ada, &["address", "list"]).ok();
    assert!(table.starts_with("ADDRESS"), "{table}");

    // A domain in use stays; without addresses it goes.
    let refused = admin(&ada, &["domain", "remove", "acme-mail.example"]).refused();
    assert!(refused.contains("remove them first"), "{refused}");
    for address in ["ben@acme-mail.example", "HELP@acme-mail.example"] {
        admin(&ada, &["address", "remove", address]).ok();
    }
    assert!(
        admin(&ada, &["address", "list"])
            .ok()
            .contains("no external addresses")
    );
    admin(&ada, &["domain", "remove", "acme-mail.example"]).ok();
    assert!(
        admin(&ada, &["domain", "list"])
            .ok()
            .contains("no mail domains")
    );
}
