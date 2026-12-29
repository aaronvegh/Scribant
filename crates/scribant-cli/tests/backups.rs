//! `scribant admin backups` (spec 6.9, decision 0190), against a real server with the backup
//! service beside it: an Owner sees the backups, sets them and takes one; what is not a
//! setting is refused; nobody else sees them; and an instance that says so keeps them out of
//! the console altogether.
//!
//! The tests need `pg_dump` of PostgreSQL 18 or newer: in `PG_BIN_DIR`, in Homebrew's
//! `postgresql@18`, or on `PATH`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{admin, world_with};
use scribant_server::Config;
use scribant_server::backup::Tools;
use scribant_server::backups::Service;

fn tools() -> Tools {
    if let Some(dir) = std::env::var_os("PG_BIN_DIR") {
        return Tools::in_dir(Some(Path::new(&dir)));
    }
    let brew = Path::new("/opt/homebrew/opt/postgresql@18/bin");
    Tools::in_dir(brew.exists().then_some(brew))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_owner_sees_sets_and_takes_backups_from_the_command_line() {
    let kept: Arc<Mutex<Option<Config>>> = Arc::default();
    let w = world_with(|config| {
        *kept.lock().unwrap() = Some(config.clone());
    })
    .await;
    let config = kept.lock().unwrap().clone().unwrap();
    let ada = w.enrol("ada", &w.owner_code);

    // Before the backup service has ever run, the Owner is told so, and cannot ask it for one.
    let said = admin(&ada, &["backups"]).ok();
    for line in [
        "When:   only when asked for",
        "Where:  the install's backups folder, on the server's machine",
        "Kept:   14 days",
        "No backup has been made.",
        "Warning: The backup service is not running",
        "Warning: No schedule is set",
    ] {
        assert!(said.contains(line), "{line:?} in:\n{said}");
    }
    let refused = admin(&ada, &["backups", "now"]).refused();
    assert!(refused.contains("is not running"), "{refused}");

    let scratch = tempfile::tempdir().unwrap();
    let mut service = Service::new(
        config,
        w.store.clone(),
        w.admin_url.clone(),
        tools(),
        scratch.path().join("backups"),
    );
    assert_eq!(service.look().await.unwrap().taken, None);

    // What is not a setting is refused, and says why.
    let refused = admin(
        &ada,
        &["backups", "set", "--time-zone", "Mars/Olympus_Mons"],
    )
    .refused();
    assert!(refused.contains("time zone"), "{refused}");
    let refused = admin(
        &ada,
        &[
            "backups",
            "set",
            "--bucket",
            "backups",
            "--access-key-id",
            "AKIDEXAMPLE",
        ],
    )
    .refused();
    assert!(refused.contains("secret access key is needed"), "{refused}");
    let refused = admin(&ada, &["backups", "set", "--every", "5"]).refused();
    assert!(refused.contains("1, 2, 3, 4, 6, 8, 12 or 24"), "{refused}");

    // A nightly schedule, shown back; the service takes the first backup the next time it
    // looks, and the Owner sees it, with nothing left to warn of.
    let said = admin(
        &ada,
        &[
            "backups",
            "set",
            "--every",
            "24",
            "--at",
            "3",
            "--time-zone",
            "America/Toronto",
            "--keep",
            "30",
        ],
    )
    .ok();
    assert!(
        said.contains("When:   every day at 03:00, America/Toronto"),
        "{said}"
    );
    assert!(said.contains("Kept:   30 days"), "{said}");
    let first = service.look().await.unwrap().taken.unwrap().unwrap();
    let said = admin(&ada, &["backups"]).ok();
    assert!(said.contains(&first), "{first} in:\n{said}");
    assert!(
        said.contains("Kept:   30 days; 1 backup there now, "),
        "{said}"
    );
    assert!(!said.contains("Warning:"), "{said}");

    // `now --wait` asks for one and says how it ended, once the service has taken it.
    let waiting = {
        let ada = ada.clone();
        tokio::spawn(async move { admin(&ada, &["backups", "now", "--wait"]) })
    };
    let second = loop {
        if let Some(taken) = service.look().await.unwrap().taken {
            break taken.unwrap();
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    let said = waiting.await.unwrap().ok();
    assert!(
        said.contains(&format!("The backup is good: {second}")),
        "{said}"
    );
    let json = admin(&ada, &["--json", "backups"]).json();
    assert_eq!(json["backups"]["settings"]["every_hours"], 24);
    assert_eq!(json["backups"]["settings"]["place"]["kind"], "folder");
    assert_eq!(json["backups"]["last_good"]["name"], second.as_str());
    assert_eq!(json["backups"]["last_good"]["asked"], true);
    assert_eq!(json["backups"]["kept"]["count"], 2);
    assert_eq!(json["warnings"].as_array().unwrap().len(), 0);

    // A bucket is set with its secret from a file, and the secret is never shown again.
    let secret = scratch.path().join("secret");
    std::fs::write(&secret, "a-secret-nobody-reads-back\n").unwrap();
    let said = admin(
        &ada,
        &[
            "backups",
            "set",
            "--bucket",
            "backups",
            "--endpoint",
            "https://s3.example.org",
            "--access-key-id",
            "AKIDEXAMPLE",
            "--secret-file",
            secret.to_str().unwrap(),
        ],
    )
    .ok();
    assert!(
        said.contains("Where:  the S3 bucket backups at https://s3.example.org"),
        "{said}"
    );
    let json = admin(&ada, &["--json", "backups"]).ok();
    assert!(
        json.contains("AKIDEXAMPLE") && !json.contains("nobody-reads-back"),
        "{json}"
    );

    // Someone who is no Owner or Admin neither sees them nor asks for one.
    let invited = admin(&ada, &["--json", "invite", "Ben"]).json();
    let ben = w.enrol("ben", invited["code"].as_str().unwrap());
    let refused = admin(&ben, &["backups"]).refused();
    assert!(!refused.contains("s3.example.org"), "{refused}");
    admin(&ben, &["backups", "set", "--off"]).refused();
    admin(&ben, &["backups", "now"]).refused();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_instance_that_says_so_keeps_its_backups_out_of_the_console() {
    let w = world_with(|config| config.backups.console = false).await;
    let ada = w.enrol("ada", &w.owner_code);
    for task in [
        &["backups"][..],
        &["backups", "set", "--every", "24"],
        &["backups", "now"],
    ] {
        let refused = admin(&ada, task).refused();
        assert!(
            refused.contains("not set from the console"),
            "{task:?}: {refused}"
        );
    }
}
