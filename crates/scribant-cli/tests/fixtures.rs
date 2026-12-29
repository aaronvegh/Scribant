//! `scribant fixtures` (decision 0071), at a small scale, against a real PostgreSQL: the org it
//! builds has history spread over three months, keeps Bcc hidden, and hands the Owner and Claude
//! codes that enrol.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use std::collections::BTreeMap;

use scribant_model::{ObjectId, OrgId, PrincipalId};
use scribant_server::Server;
use scribant_store::PermissionContext;
use sqlx::{Connection as _, PgConnection, Row as _};
use time::{Duration, OffsetDateTime};

use common::{HOST, cli, install};

/// The code printed after `label`.
fn code_after(out: &str, label: &str) -> String {
    out.lines()
        .find_map(|l| l.split_once(label).map(|(_, code)| code.trim().to_owned()))
        .unwrap_or_else(|| panic!("no {label:?} in\n{out}"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fixtures_build_an_org_with_three_months_of_history() {
    let install = install().await;
    let config = install.dir.join("server.toml");
    let before = OffsetDateTime::now_utc();
    let run = cli(
        &install.dir.join("cli"),
        &[
            "fixtures",
            "--config",
            config.to_str().unwrap(),
            "--host",
            HOST,
            "--org-name",
            "Acme",
            "--owner-name",
            "Ada",
            "--scale",
            "small",
        ],
    );
    assert!(run.ok, "fixtures failed:\n{}\n{}", run.out, run.err);
    assert!(
        !run.out.contains(" an issue: "),
        "the server refused an issue's change:\n{}",
        run.out
    );
    let fingerprint = code_after(&run.out, "signing key fingerprint:");
    let owner_code = code_after(&run.out, "enrolment code:");
    let claude_code = code_after(
        run.out.lines().find(|l| l.starts_with("Claude")).unwrap(),
        "enrolment code:",
    );

    // A second run refuses: the install is no longer empty.
    let again = cli(
        &install.dir.join("cli"),
        &[
            "fixtures",
            "--config",
            config.to_str().unwrap(),
            "--host",
            HOST,
            "--org-name",
            "Acme",
            "--owner-name",
            "Ada",
            "--scale",
            "small",
        ],
    );
    assert!(!again.ok);
    assert!(again.err.contains("empty install"), "{}", again.err);

    // History spread over three months, by the server's own stamps, and none of it ahead.
    let mut admin = PgConnection::connect(&install.admin_url).await.unwrap();
    for (kind, least) in [("coldline.chat.message", 100), ("coldline.mail.item", 30)] {
        let row = sqlx::query(
            "SELECT count(*) AS n, min(created_at) AS first, max(created_at) AS last \
             FROM objects WHERE type_name = $1",
        )
        .bind(kind)
        .fetch_one(&mut admin)
        .await
        .unwrap();
        let n: i64 = row.get("n");
        let first: OffsetDateTime = row.get("first");
        let last: OffsetDateTime = row.get("last");
        assert!(n >= least, "{n} of {kind}");
        assert!(
            first < before - Duration::days(75),
            "the first {kind} is at {first}"
        );
        assert!(
            last > before - Duration::days(30),
            "the last {kind} is at {last}"
        );
        assert!(
            last <= OffsetDateTime::now_utc(),
            "a {kind} at {last} is ahead"
        );
    }

    // Every bug scene is filed once, numbered in order in the one list; most are triaged, some
    // fixed, and a few of the newest still wait (decision 0104).
    let issues = sqlx::query(
        "SELECT (body->>'number')::bigint AS number, lifecycle_state AS status, \
         body->>'assignee' AS assignee, body->>'milestone' AS milestone \
         FROM objects WHERE type_name = 'coldline.issues.issue' ORDER BY 1",
    )
    .fetch_all(&mut admin)
    .await
    .unwrap();
    assert!(issues.len() >= 20, "{} issues", issues.len());
    let numbers: Vec<i64> = issues.iter().map(|r| r.get("number")).collect();
    let in_order: Vec<i64> = (1..=i64::try_from(issues.len()).unwrap()).collect();
    assert_eq!(
        numbers, in_order,
        "issues are numbered 1, 2, 3… in their list"
    );
    let status = |s: &str| {
        issues
            .iter()
            .filter(|r| r.get::<Option<String>, _>("status").as_deref() == Some(s))
            .count()
    };
    assert!(status("fixed") >= 5, "{} fixed", status("fixed"));
    assert!(status("triage") >= 1, "none waits for triage");
    assert!(
        issues
            .iter()
            .any(|r| r.get::<Option<String>, _>("milestone").is_some()),
        "no issue is in a milestone"
    );
    let comments: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM objects WHERE type_name = 'coldline.issues.comment'",
    )
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert!(comments >= 10, "{comments} comments");
    let closed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM objects WHERE type_name = 'coldline.issues.milestone' \
         AND lifecycle_state = 'closed'",
    )
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(closed, 1, "the milestone already past is closed");

    // Customers wrote to support@ through the gateway: each conversation a ticket numbered
    // from HELP-1, some solved, some linked to the issue they report, which holds the report;
    // the answers reached the customers' server, the one to a gone address failed, and spam
    // was held (decisions 0098 to 0106, 0116).
    let reached: usize = run
        .out
        .lines()
        .find_map(|l| l.strip_suffix(" messages reached the customers' mail server"))
        .unwrap()
        .parse()
        .unwrap();
    assert!(reached >= 5, "{reached} answers reached the customers");
    let count = async |sql: &'static str| -> i64 {
        sqlx::query_scalar(sql)
            .fetch_one(&mut PgConnection::connect(&install.admin_url).await.unwrap())
            .await
            .unwrap()
    };
    let tickets: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT value FROM annotations WHERE kind = 'coldline.mail.ticket' ORDER BY (value->>'number')::bigint",
    )
    .fetch_all(&mut admin)
    .await
    .unwrap();
    assert!(tickets.len() >= 8, "{} tickets", tickets.len());
    for (i, ticket) in tickets.iter().enumerate() {
        assert_eq!(ticket["key"], "HELP");
        assert_eq!(ticket["number"], serde_json::json!(i + 1));
    }
    let with_status = |s: &str| tickets.iter().filter(|t| t["status"] == s).count();
    assert!(
        with_status("solved") >= 3,
        "{} solved",
        with_status("solved")
    );
    let linked = tickets
        .iter()
        .filter(|t| t["issues"].as_array().is_some_and(|i| !i.is_empty()))
        .count();
    assert!(linked >= 3, "{linked} tickets linked to issues");
    let n = count("SELECT count(*) FROM annotations WHERE kind = 'coldline.mail.report'").await;
    assert!(
        n >= 3,
        "{n}: SELECT count(*) FROM annotations WHERE kind = 'coldline.mail.report'"
    );
    assert!(
        count("SELECT count(*) FROM objects WHERE type_name = 'coldline.mail.item' AND body->>'note' = 'true'").await >= 3,
        "too few internal notes"
    );
    assert!(
        count("SELECT count(*) FROM annotations WHERE kind = 'coldline.mail.outgoing' AND value->>'status' = 'failed'").await >= 1,
        "the answer to the gone address did not fail"
    );
    assert!(
        count("SELECT count(*) FROM objects WHERE type_name = 'coldline.mail.item' AND body ? 'quarantine'").await >= 1,
        "no spam is held"
    );

    // Documents worked on together: comments, replies, a mention, resolved threads and named
    // versions; files with later versions, pictures with previews, and check-outs.
    let n = count("SELECT count(*) FROM objects WHERE type_name = 'coldline.docs.document'").await;
    assert!(
        n >= 6,
        "{n}: SELECT count(*) FROM objects WHERE type_name = 'coldline.docs.document'"
    );
    let n = count("SELECT count(*) FROM annotations WHERE kind = 'coldline.docs.comment'").await;
    assert!(
        n >= 6,
        "{n}: SELECT count(*) FROM annotations WHERE kind = 'coldline.docs.comment'"
    );
    assert!(
        count("SELECT count(*) FROM annotations WHERE kind = 'coldline.docs.comment' AND jsonb_array_length(value->'mentions') > 0").await >= 1,
        "no comment mentions anyone"
    );
    let n = count("SELECT count(*) FROM annotations WHERE kind = 'coldline.docs.thread' AND value->>'resolved' = 'true'").await;
    assert!(
        n >= 2,
        "{n}: SELECT count(*) FROM annotations WHERE kind = 'coldline.docs.thread' AND value->>'resolved' = 'true'"
    );
    let n = count("SELECT count(*) FROM annotations WHERE kind = 'coldline.docs.version'").await;
    assert!(
        n >= 4,
        "{n}: SELECT count(*) FROM annotations WHERE kind = 'coldline.docs.version'"
    );
    let n = count("SELECT count(*) FROM objects WHERE type_name = 'coldline.files.folder'").await;
    assert!(
        n >= 5,
        "{n}: SELECT count(*) FROM objects WHERE type_name = 'coldline.files.folder'"
    );
    let n = count("SELECT count(*) FROM objects WHERE type_name = 'coldline.files.file'").await;
    assert!(
        n >= 12,
        "{n}: SELECT count(*) FROM objects WHERE type_name = 'coldline.files.file'"
    );
    let n = count("SELECT count(*) FROM objects WHERE type_name = 'coldline.files.file' AND (body->>'file_version')::int >= 2").await;
    assert!(
        n >= 5,
        "{n}: SELECT count(*) FROM objects WHERE type_name = 'coldline.files.file' AND (body->>'file_version')::int >= 2"
    );
    let n = count("SELECT count(*) FROM objects WHERE type_name = 'coldline.files.file' AND body->>'thumbnail' = 'true'").await;
    assert!(
        n >= 3,
        "{n}: SELECT count(*) FROM objects WHERE type_name = 'coldline.files.file' AND body->>'thumbnail' = 'true'"
    );
    let n = count("SELECT count(*) FROM objects WHERE type_name = 'coldline.files.file' AND body ? 'checked_out_by'").await;
    assert!(
        n >= 2,
        "{n}: SELECT count(*) FROM objects WHERE type_name = 'coldline.files.file' AND body ? 'checked_out_by'"
    );

    // Each item sent with a Bcc hides it from those it was sent to.
    let org = OrgId::from_uuid(
        sqlx::query_scalar("SELECT id FROM orgs")
            .fetch_one(&mut admin)
            .await
            .unwrap(),
    );
    let owner = PrincipalId::from_uuid(
        sqlx::query_scalar("SELECT id FROM principals WHERE kind = 'user' AND name = 'Ada'")
            .fetch_one(&mut admin)
            .await
            .unwrap(),
    );
    let store = &install.store;
    let as_owner = PermissionContext::new(org, owner);
    let mut user_of: BTreeMap<String, PrincipalId> = BTreeMap::new();
    for person in store.directory(&as_owner).await.unwrap().people {
        let mailbox = store.personal_mailbox(&as_owner, person.id).await.unwrap();
        user_of.insert(mailbox.audience.to_string(), person.id);
    }
    // The store keeps Bcc only in hidden field grants, never in the body.
    let with_bcc = sqlx::query(
        "SELECT o.id, o.body->'to' AS to, array_agg(g.principal_id) AS bcc \
         FROM objects o JOIN grants g ON g.object_id = o.id AND g.field = 'bcc' \
         WHERE o.type_name = 'coldline.mail.item' GROUP BY o.id, o.body",
    )
    .fetch_all(&mut admin)
    .await
    .unwrap();
    assert!(!with_bcc.is_empty(), "no mail was sent with a Bcc");
    for row in &with_bcc {
        let item = ObjectId::from_uuid(row.get("id"));
        let to: serde_json::Value = row.get("to");
        let bcc: Vec<uuid::Uuid> = row.get("bcc");
        for audience in to.as_array().unwrap() {
            let Some(&user) = user_of.get(audience.as_str().unwrap()) else {
                continue;
            };
            let seen = store
                .get(&PermissionContext::new(org, user), item)
                .await
                .unwrap();
            assert!(
                seen.body.get("bcc").is_none(),
                "a To recipient sees the Bcc"
            );
        }
        // Each Bcc recipient sees the item, and in its Bcc only themselves.
        for hidden in &bcc {
            let Some(&user) = user_of.get(&hidden.to_string()) else {
                continue;
            };
            let seen = store
                .get(&PermissionContext::new(org, user), item)
                .await
                .unwrap();
            assert_eq!(
                seen.body.get("bcc"),
                Some(&serde_json::json!([hidden.to_string()])),
                "a Bcc recipient sees others in the Bcc"
            );
        }
    }

    // The Owner and Claude enrol their real devices with the codes printed.
    let server = Server::start(&install.config, store.clone()).await.unwrap();
    let address = format!("{HOST}:{}", server.addr().port());
    let connect_to = format!("127.0.0.1:{}", server.addr().port());
    for (name, code) in [("ada", &owner_code), ("claude", &claude_code)] {
        cli(
            &install.dir.join(name),
            &[
                "enrol",
                &address,
                "--code",
                code,
                "--name",
                name,
                "--fingerprint",
                &fingerprint,
                "--ca",
                install.cert.to_str().unwrap(),
                "--connect-to",
                &connect_to,
            ],
        )
        .ok();
        let accounts = cli(&install.dir.join(name), &["accounts"]).ok();
        assert!(accounts.contains("Acme"), "{accounts}");
    }
    // The fixture's own devices for them were revoked: each has just the one now.
    let active: i64 =
        sqlx::query_scalar("SELECT count(*) FROM devices WHERE user_id = $1 AND state = 'active'")
            .bind(owner.as_uuid())
            .fetch_one(&mut admin)
            .await
            .unwrap();
    assert_eq!(active, 1);
    server.stop().await;
}

/// `--scale large`, at a size a test can wait for (decision 0167): two teams side by side, each
/// in its own space with its own groups, role mailboxes, issue list, tickets and customers, the
/// Owner and Claude in both, and history in order on the one clock.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_large_org_is_many_teams_played_side_by_side() {
    let install = install().await;
    let config = install.dir.join("server.toml");
    let before = OffsetDateTime::now_utc();
    let run = cli(
        &install.dir.join("cli"),
        &[
            "fixtures",
            "--config",
            config.to_str().unwrap(),
            "--host",
            HOST,
            "--org-name",
            "Acme",
            "--owner-name",
            "Ada",
            "--scale",
            "large",
            "--teams",
            "2",
            "--days",
            "14",
        ],
    );
    assert!(run.ok, "fixtures failed:\n{}\n{}", run.out, run.err);
    assert!(
        !run.out.contains("were refused"),
        "the server refused some of the fixture:\n{}",
        run.out
    );
    let mut admin = PgConnection::connect(&install.admin_url).await.unwrap();
    let names = async |sql: &'static str| -> Vec<String> {
        sqlx::query_scalar(sql)
            .fetch_all(&mut PgConnection::connect(&install.admin_url).await.unwrap())
            .await
            .unwrap()
    };

    // A space for each team, named for its product, and groups and mailboxes named for it.
    let spaces =
        names("SELECT body->>'name' FROM objects WHERE type_name = 'coldline.space' ORDER BY 1")
            .await;
    assert!(
        spaces.contains(&"Harbor".to_owned()) && spaces.contains(&"Beacon".to_owned()),
        "{spaces:?}"
    );
    let groups = names("SELECT name FROM principals WHERE kind = 'group' ORDER BY 1").await;
    for group in ["Engineering", "Engineering · Beacon", "Leadership · Beacon"] {
        assert!(groups.contains(&group.to_owned()), "{group} in {groups:?}");
    }
    let lists = names(
        "SELECT body->>'key' FROM objects WHERE type_name = 'coldline.issues.list' ORDER BY 1",
    )
    .await;
    assert_eq!(lists, ["BEA", "HAR"]);

    // Each team's support numbers its own tickets, from customers of its own.
    let keys = names(
        "SELECT DISTINCT value->>'key' FROM annotations WHERE kind = 'coldline.mail.ticket' ORDER BY 1",
    )
    .await;
    assert_eq!(keys, ["BEAHELP", "HELP"]);

    // Both teams talked in their own spaces' channels, and nothing is stamped ahead.
    let talked = names(
        "SELECT DISTINCT s.body->>'name' FROM objects m \
         JOIN objects c ON c.id = m.parent_id AND c.type_name = 'coldline.chat.channel' \
         JOIN objects s ON s.id = c.parent_id \
         WHERE m.type_name = 'coldline.chat.message' ORDER BY 1",
    )
    .await;
    for space in ["Harbor", "Beacon"] {
        assert!(talked.contains(&space.to_owned()), "{space} in {talked:?}");
    }
    let row = sqlx::query(
        "SELECT min(created_at) AS first, max(created_at) AS last \
         FROM objects WHERE type_name = 'coldline.chat.message'",
    )
    .fetch_one(&mut admin)
    .await
    .unwrap();
    let first: OffsetDateTime = row.get("first");
    let last: OffsetDateTime = row.get("last");
    assert!(
        first < before - Duration::days(10),
        "the first message is at {first}"
    );
    assert!(
        last <= OffsetDateTime::now_utc(),
        "a message at {last} is ahead"
    );
    // The Owner is in every team.
    let owner_groups: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM group_members gm JOIN principals g ON g.id = gm.group_id \
         JOIN principals u ON u.id = gm.member_id \
         WHERE u.name = 'Ada' AND g.name LIKE 'Leadership%'",
    )
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(owner_groups, 2, "the Owner leads both teams");

    // The Owner's draft is left once, not once a team.
    let drafts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM annotations WHERE kind = 'coldline.mail.draft' \
         AND value->>'subject' = 'Thoughts on the 2027 roadmap'",
    )
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(drafts, 1);
}

/// A large build kept in a folder of its own (decision 0170): stopped by Ctrl-C partway, it
/// goes on from where it stopped when run again, refuses to go on as another org's build, and
/// ends with the same org as a build that never stopped.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_large_build_that_stopped_goes_on_where_it_stopped() {
    let whole = install().await;
    let stopped = install().await;
    let args = |install: &common::Install, seed: &str, state: Option<&std::path::Path>| {
        let mut args: Vec<String> = [
            "fixtures",
            "--config",
            install.dir.join("server.toml").to_str().unwrap(),
            "--host",
            HOST,
            "--org-name",
            "Acme",
            "--owner-name",
            "Ada",
            "--scale",
            "large",
            "--teams",
            "1",
            "--days",
            "7",
            "--seed",
            seed,
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        if let Some(state) = state {
            args.extend(["--state".to_owned(), state.to_str().unwrap().to_owned()]);
        }
        args
    };
    let run = |args: &[String], dir: &std::path::Path| {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        cli(dir, &args)
    };

    // Both builds begin together, as the history's dates follow when a build begins.
    let spawn = |install: &common::Install, state: Option<&std::path::Path>| {
        std::process::Command::new(env!("CARGO_BIN_EXE_scribant"))
            .args(args(install, "1", state))
            .env("SCRIBANT_CLI_DIR", install.dir.join("cli"))
            .env_remove("SCRIBANT_ACCOUNT")
            .env_remove("SCRIBANT_CONFIG")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    };
    let once = spawn(&whole, None);

    // Stopped by Ctrl-C on the third day of history.
    let state = stopped.dir.join("build");
    let mut child = spawn(&stopped, Some(&state));
    let stderr = child.stderr.take().unwrap();
    let pid = child.id().to_string();
    let err = tokio::task::block_in_place(|| {
        use std::io::BufRead as _;
        let mut days = 0;
        let mut all = String::new();
        for line in std::io::BufReader::new(stderr).lines() {
            let line = line.unwrap();
            if line.contains(" changes, at ") {
                days += 1;
                if days == 3 {
                    std::process::Command::new("kill")
                        .args(["-INT", &pid])
                        .status()
                        .unwrap();
                }
            }
            all.push_str(&line);
            all.push('\n');
        }
        all
    });
    let status = tokio::task::block_in_place(|| child.wait().unwrap());
    assert!(!status.success(), "the build did not stop:\n{err}");
    assert!(
        err.contains("run the same command again to go on"),
        "the build did not say how to go on:\n{err}"
    );
    assert!(state.join("progress.json").exists());

    // Another org's build is not gone on with.
    let other = run(&args(&stopped, "2", Some(&state)), &stopped.dir.join("cli"));
    assert!(!other.ok);
    assert!(
        other.err.contains("holds a build of another org"),
        "{}",
        other.err
    );

    let once = tokio::task::block_in_place(|| once.wait_with_output().unwrap());
    assert!(
        once.status.success(),
        "fixtures failed:\n{}",
        String::from_utf8_lossy(&once.stderr)
    );

    let again = run(&args(&stopped, "1", Some(&state)), &stopped.dir.join("cli"));
    assert!(again.ok, "going on failed:\n{}\n{}", again.out, again.err);
    assert!(
        again.err.contains("going on with the build from"),
        "{}",
        again.err
    );
    assert!(!again.out.contains("were refused"), "{}", again.out);
    assert!(!state.exists(), "the finished build's folder is left");
    code_after(&again.out, "enrolment code:");

    // The same org as the build that never stopped: nothing made twice, nothing left out.
    let counts = async |install: &common::Install| -> Vec<(String, i64)> {
        sqlx::query_as(
            "SELECT type_name, count(*) FROM objects WHERE state = 'live' \
             GROUP BY 1 ORDER BY 1",
        )
        .fetch_all(&mut PgConnection::connect(&install.admin_url).await.unwrap())
        .await
        .unwrap()
    };
    // Mail items by subject, sender and mailbox, to name any that differ.
    let items = async |install: &common::Install| -> Vec<String> {
        sqlx::query_scalar(
            "SELECT concat_ws(' | ', o.body->>'subject', p.name, m.name) FROM objects o \
             LEFT JOIN principals p ON p.id = o.created_by \
             LEFT JOIN principals m ON m.id::text = o.body->>'mailbox' \
             WHERE o.type_name = 'coldline.mail.item' AND o.state = 'live' ORDER BY 1",
        )
        .fetch_all(&mut PgConnection::connect(&install.admin_url).await.unwrap())
        .await
        .unwrap()
    };
    let (resumed, unbroken) = (items(&stopped).await, items(&whole).await);
    let only = |a: &[String], b: &[String]| {
        let mut left = a.to_vec();
        for x in b {
            if let Some(i) = left.iter().position(|y| y == x) {
                left.remove(i);
            }
        }
        left
    };
    assert_eq!(
        (only(&resumed, &unbroken), only(&unbroken, &resumed)),
        (Vec::new(), Vec::new()),
        "mail only in the build that went on, and only in the one that did not stop"
    );
    assert_eq!(counts(&stopped).await, counts(&whole).await);
}

/// A large build that stopped can be ended where it was saved (decision 0171): its history
/// stops there, the Owner's state is set as of then, and the mail they scheduled is still to
/// come.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stopped_large_build_ends_where_it_was_saved() {
    let install = install().await;
    let state = install.dir.join("build");
    let mut args: Vec<String> = [
        "fixtures",
        "--config",
        install.dir.join("server.toml").to_str().unwrap(),
        "--host",
        HOST,
        "--org-name",
        "Acme",
        "--owner-name",
        "Ada",
        "--scale",
        "large",
        "--teams",
        "1",
        "--days",
        "7",
        "--state",
        state.to_str().unwrap(),
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();

    // Ending a build that was never saved is refused.
    let mut never = args.clone();
    never.push("--end-here".to_owned());
    let refused = cli(
        &install.dir.join("cli"),
        &never.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    assert!(!refused.ok);
    assert!(refused.err.contains("holds none"), "{}", refused.err);

    // Stopped by Ctrl-C on the third day of seven.
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_scribant"))
        .args(&args)
        .env("SCRIBANT_CLI_DIR", install.dir.join("cli"))
        .env_remove("SCRIBANT_ACCOUNT")
        .env_remove("SCRIBANT_CONFIG")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let stderr = child.stderr.take().unwrap();
    let pid = child.id().to_string();
    let err = tokio::task::block_in_place(|| {
        use std::io::BufRead as _;
        let mut days = 0;
        let mut all = String::new();
        for line in std::io::BufReader::new(stderr).lines() {
            let line = line.unwrap();
            if line.contains(" changes, at ") {
                days += 1;
                if days == 3 {
                    std::process::Command::new("kill")
                        .args(["-INT", &pid])
                        .status()
                        .unwrap();
                }
            }
            all.push_str(&line);
            all.push('\n');
        }
        all
    });
    let status = tokio::task::block_in_place(|| child.wait().unwrap());
    assert!(!status.success(), "the build did not stop:\n{err}");

    args.push("--end-here".to_owned());
    let ended = cli(
        &install.dir.join("cli"),
        &args.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    assert!(ended.ok, "ending failed:\n{}\n{}", ended.out, ended.err);
    assert!(ended.err.contains("ending the history at"), "{}", ended.err);
    assert!(!ended.err.contains(" changes, at "), "{}", ended.err);
    assert!(!state.exists(), "the finished build's folder is left");
    code_after(&ended.out, "enrolment code:");

    let mut db = PgConnection::connect(&install.admin_url).await.unwrap();
    // The history stopped days before today.
    let newest: time::OffsetDateTime = sqlx::query_scalar(
        "SELECT max(created_at) FROM objects WHERE type_name = 'coldline.chat.message'",
    )
    .fetch_one(&mut db)
    .await
    .unwrap();
    assert!(
        newest < time::OffsetDateTime::now_utc() - time::Duration::days(2),
        "a message from {newest}"
    );
    // The mail the Owner scheduled has not gone out.
    let sent: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM objects WHERE type_name = 'coldline.mail.item' \
         AND body->>'subject' = 'Monday: the quarter in review'",
    )
    .fetch_one(&mut db)
    .await
    .unwrap();
    assert_eq!(sent, 0, "the scheduled mail went out");
}
