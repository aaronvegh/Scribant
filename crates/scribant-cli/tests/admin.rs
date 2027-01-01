//! Phase 1 step 11: `scribant admin`, from the CLI's own enrolled device, against a real server
//! and a real PostgreSQL in Docker (spec 10.1, decision 0042).
//!
//! Each command runs the real binary, as a person or a script would. The CLI enrols with a
//! code after checking the org key's fingerprint; an Owner then invites, issues codes, gives
//! and takes org roles, manages groups and role mailboxes, creates spaces with Managers, lists and revokes
//! devices, disables and enables a person, and sees and reruns stopped jobs. A device that is
//! not an Admin's is refused, and a revoked one cannot sign in.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use serde_json::Value;
use sqlx::{Connection as _, PgConnection};

use common::{HOST, admin, cli, world};

fn ids(list: &Value, key: &str, value: &str) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .filter(|item| item[key] == value)
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_owner_runs_the_org_from_the_cli() {
    let w = world().await;

    // Enrolling checks the org key's fingerprint first: a wrong one enrols nothing.
    let ada = w.dir.join("ada");
    let port = w.connect_to.rsplit(':').next().unwrap();
    let address = format!("{HOST}:{port}");
    let wrong = cli(
        &ada,
        &[
            "enrol",
            &address,
            "--code",
            &w.owner_code,
            "--name",
            "Ada's CLI",
            "--fingerprint",
            &"0".repeat(64),
            "--ca",
            &w.ca,
            "--connect-to",
            &w.connect_to,
        ],
    )
    .refused();
    assert!(wrong.contains("not the one given"), "{wrong}");
    assert!(cli(&ada, &["accounts"]).ok().contains("not enrolled"));
    // Without a fingerprint and without a terminal, it will not guess.
    let unasked = cli(
        &ada,
        &[
            "enrol",
            &address,
            "--code",
            &w.owner_code,
            "--name",
            "Ada's CLI",
            "--ca",
            &w.ca,
            "--connect-to",
            &w.connect_to,
        ],
    )
    .refused();
    assert!(unasked.contains("--fingerprint"), "{unasked}");

    let ada = w.enrol("ada", &w.owner_code);
    assert!(cli(&ada, &["accounts"]).ok().contains(HOST));
    // The key is in files only its owner can read.
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(ada.join("secrets"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "the CLI's key directory is private");
    }

    // People and invitations.
    let people = admin(&ada, &["people", "--json"]).json();
    assert_eq!(people[0]["name"], "Ada");
    assert_eq!(people[0]["roles"], serde_json::json!(["owner"]));
    let invited = admin(&ada, &["invite", "Ben", "--json"]).json();
    let ben_id = invited["user"].as_str().unwrap().to_owned();
    let ben = w.enrol("ben", invited["code"].as_str().unwrap());

    // Ben is not an Admin: the server refuses him.
    let refused = admin(&ben, &["invite", "Cy"]).refused();
    assert!(!refused.is_empty());
    assert!(!admin(&ben, &["jobs"]).refused().is_empty());

    // Org roles, by name.
    admin(&ada, &["role", "add", "Ben", "admin"]).ok();
    let people = admin(&ada, &["people", "--json"]).json();
    let ben_row = people
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == ben_id.as_str())
        .unwrap();
    assert_eq!(ben_row["roles"], serde_json::json!(["admin"]));
    // As an Admin, Ben may now invite; he may not appoint Owners.
    admin(&ben, &["invite", "Cy"]).ok();
    admin(&ben, &["role", "add", "Cy", "owner"]).refused();
    admin(&ada, &["role", "remove", "Ben", "admin"]).ok();
    admin(&ben, &["invite", "Dee"]).refused();
    assert!(
        admin(&ada, &["role", "add", "Ben", "boss"])
            .refused()
            .contains("not an org role")
    );

    // Groups, nested, by name.
    let builders = admin(&ada, &["group", "create", "Builders", "--json"]).json()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    admin(&ada, &["group", "create", "Leads"]).ok();
    admin(&ada, &["group", "add", "Builders", "Ben"]).ok();
    admin(&ada, &["group", "add", "Leads", "Builders"]).ok();
    let groups = admin(&ada, &["groups", "--json"]).json();
    assert_eq!(ids(&groups, "name", "Builders"), [builders.as_str()]);
    let members = admin(&ada, &["group", "members", "Leads", "--json"]).json();
    assert_eq!(ids(&members, "name", "Builders"), [builders.as_str()]);
    let members = admin(&ada, &["group", "members", "Builders"]).ok();
    assert!(members.contains("Ben"), "{members}");
    // A group never goes inside itself.
    admin(&ada, &["group", "add", "Builders", "Leads"]).refused();
    admin(&ada, &["group", "remove", "Builders", "Ben"]).ok();
    assert_eq!(
        admin(&ada, &["group", "members", "Builders", "--json"]).json(),
        serde_json::json!([])
    );
    assert!(
        admin(&ada, &["group", "add", "Nobody", "Ben"])
            .refused()
            .contains("no group")
    );

    // Role mailboxes (decision 0066): made and changed by an Admin, read by a group, listed by
    // address, and never listed as groups.
    admin(
        &ada,
        &[
            "mailbox", "create", "Support@", "--name", "Support", "--group", "Builders",
        ],
    )
    .ok();
    admin(
        &ben,
        &[
            "mailbox", "create", "billing", "--name", "Billing", "--group", "Builders",
        ],
    )
    .refused();
    let boxes = admin(&ada, &["mailboxes", "--json"]).json();
    assert_eq!(boxes.as_array().unwrap().len(), 1, "{boxes}");
    assert_eq!(boxes[0]["address"], "support@");
    assert_eq!(boxes[0]["name"], "Support");
    assert_eq!(boxes[0]["group"], "Builders");
    admin(
        &ada,
        &[
            "mailbox",
            "update",
            "@support",
            "--name",
            "Help desk",
            "--group",
            "Leads",
        ],
    )
    .ok();
    let boxes = admin(&ada, &["mailboxes", "--json"]).json();
    assert_eq!(boxes[0]["name"], "Help desk");
    assert_eq!(boxes[0]["group"], "Leads");
    assert!(admin(&ada, &["mailboxes"]).ok().contains("support@"));
    assert!(
        admin(&ada, &["mailbox", "update", "nowhere", "--name", "x"])
            .refused()
            .contains("no role mailbox")
    );
    let groups = admin(&ada, &["groups", "--json"]).json();
    assert!(ids(&groups, "name", "support@").is_empty());

    // Spaces: a restricted one with Ben as its Manager reaches Ben; one without him does not.
    let space = admin(
        &ada,
        &[
            "space",
            "create",
            "Plans",
            "--restricted",
            "--manager",
            "Ben",
            "--description",
            "What comes next",
            "--json",
        ],
    )
    .json();
    admin(&ada, &["space", "create", "Board", "--restricted"]).ok();
    let spaces = admin(&ada, &["spaces", "--json"]).json();
    assert_eq!(
        ids(&spaces, "name", "Plans"),
        [space["id"].as_str().unwrap().to_owned()]
    );
    assert_eq!(ids(&spaces, "name", "Board").len(), 1);
    let bens = admin(&ben, &["spaces", "--json"]).json();
    assert_eq!(
        ids(&bens, "name", "Plans").len(),
        1,
        "Ben manages Plans: {bens}"
    );
    assert!(
        ids(&bens, "name", "Board").is_empty(),
        "Ben cannot see Board: {bens}"
    );
    // A Manager that does not exist stops the space before it is made.
    admin(&ada, &["space", "create", "Ghosts", "--manager", "Nobody"]).refused();
    assert!(ids(&admin(&ada, &["spaces", "--json"]).json(), "name", "Ghosts").is_empty());

    // The row of a list that is named `name`.
    let row = |rows: &serde_json::Value, name: &str| {
        rows.as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == name)
            .unwrap()
            .clone()
    };
    // The console's Spaces: every space by what is known of it, for an Owner alone here.
    let all = admin(&ada, &["spaces", "--all", "--json"]).json();
    let plans = row(&all, "Plans");
    assert_eq!(plans["open"], false, "{plans}");
    assert_eq!(plans["description"], "What comes next");
    assert_eq!(plans["managers"].as_array().unwrap().len(), 1, "{plans}");
    // Ada, who made it, and Ben, its Manager.
    assert_eq!(plans["people"], 2, "{plans}");
    assert_eq!(plans["bytes"], 0);
    assert!(
        all.as_array().unwrap().iter().any(|s| s["home"] == true),
        "{all}"
    );
    let table = admin(&ada, &["spaces", "--all"]).ok();
    assert!(
        table
            .lines()
            .any(|l| l.contains("Plans") && l.contains("restricted") && l.contains("Ben")),
        "{table}"
    );
    assert!(!admin(&ben, &["spaces", "--all"]).refused().is_empty());

    // A space's Managers are given and taken away by name (spec 10.1).
    admin(&ada, &["space", "appoint", "Board", "Ben"]).ok();
    let all = admin(&ada, &["spaces", "--all", "--json"]).json();
    assert_eq!(row(&all, "Board")["managers"].as_array().unwrap().len(), 1);
    assert_eq!(
        ids(&admin(&ben, &["spaces", "--json"]).json(), "name", "Board").len(),
        1
    );
    admin(&ada, &["space", "appoint", "Board", "Nobody"]).refused();
    admin(&ada, &["space", "appoint", "Nowhere", "Ben"]).refused();
    let said = admin(&ada, &["space", "dismiss", "Board", "Ben"]).ok();
    assert!(
        said.contains("Ben is no longer a Manager of Board"),
        "{said}"
    );
    let all = admin(&ada, &["spaces", "--all", "--json"]).json();
    assert!(
        row(&all, "Board")["managers"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // Archived, a space is listed as that, and it comes back. The org's home is never
    // archived, and a member archives nothing from here.
    admin(&ada, &["space", "archive", "Plans"]).ok();
    let all = admin(&ada, &["spaces", "--all", "--json"]).json();
    assert_eq!(row(&all, "Plans")["archived"], true);
    assert_eq!(row(&all, "Board")["archived"], false);
    let table = admin(&ada, &["spaces", "--all"]).ok();
    assert!(
        table
            .lines()
            .any(|l| l.contains("Plans") && l.contains("archived")),
        "{table}"
    );
    admin(&ben, &["space", "restore", "Plans"]).refused();
    // The org's name is an Owner's to change.
    admin(&ben, &["rename", "Mine"]).refused();
    admin(&ada, &["rename", "Acme Works"]).ok();
    admin(&ada, &["rename", "Acme"]).ok();
    admin(&ada, &["space", "restore", "Plans"]).ok();
    let all = admin(&ada, &["spaces", "--all", "--json"]).json();
    assert_eq!(row(&all, "Plans")["archived"], false);
    let home = all
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["home"] == true)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    admin(&ada, &["space", "archive", &home]).refused();

    // The audit log (decision 0192): read newest first, by who and what; checked; and
    // exported, which is itself audited. A member reads none of it.
    let log = admin(&ada, &["audit", "list", "--limit", "5", "--json"]).json();
    let rows = log.as_array().unwrap();
    assert_eq!(rows.len(), 5, "{log}");
    assert!(rows[0]["seq"].as_u64() > rows[4]["seq"].as_u64());
    let transitions = admin(
        &ada,
        &[
            "audit",
            "list",
            "--action",
            "transition",
            "--by",
            "Ada",
            "--json",
        ],
    )
    .json();
    assert_eq!(transitions.as_array().unwrap().len(), 2, "{transitions}");
    admin(&ada, &["audit", "list", "--since", "yesterday"]).refused();
    assert!(
        admin(&ada, &["audit", "list", "--until", "2020-01-01", "--json"])
            .json()
            .as_array()
            .unwrap()
            .is_empty()
    );
    let chain = admin(&ada, &["audit", "check", "--json"]).json();
    assert!(chain["rows"].as_u64().unwrap() > 5, "{chain}");
    assert_eq!(chain["head"].as_str().unwrap().len(), 64, "{chain}");
    assert!(chain["broken_at"].is_null(), "{chain}");
    assert!(
        admin(&ada, &["audit", "check"])
            .ok()
            .contains("every row holds")
    );
    let file = std::env::temp_dir().join(format!("scribant-audit-{}.jsonl", std::process::id()));
    let path = file.to_str().unwrap();
    admin(&ada, &["audit", "export", path, "--action", "grant"]).ok();
    let exported = std::fs::read_to_string(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    let lines: Vec<serde_json::Value> = exported
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(!lines.is_empty() && lines.iter().all(|l| l["action"] == "grant"));
    // Oldest first, as a log runs.
    assert!(
        lines
            .windows(2)
            .all(|w| w[0]["seq"].as_u64() < w[1]["seq"].as_u64())
    );
    let exports = admin(
        &ada,
        &["audit", "list", "--action", "audit_exported", "--json"],
    )
    .json();
    assert_eq!(exports.as_array().unwrap().len(), 1, "{exports}");
    assert_eq!(exports[0]["details"]["action"], "grant", "{exports}");
    admin(&ben, &["audit", "list"]).refused();
    admin(&ben, &["audit", "check"]).refused();

    // Emergency access (spec 4.11): asked for with a reason, open for a time, listed, and
    // ended early. A member asks for none.
    admin(&ada, &["emergency", "request", "Board"]).refused();
    admin(
        &ada,
        &[
            "emergency",
            "request",
            "Board",
            "--reason",
            "x",
            "--hours",
            "200",
        ],
    )
    .refused();
    let asked = admin(
        &ada,
        &[
            "emergency",
            "request",
            "Board",
            "--reason",
            "A customer disputes the minutes",
            "--hours",
            "2",
            "--json",
        ],
    )
    .json();
    assert_eq!(asked["state"], "granted", "{asked}");
    assert_eq!(asked["space_name"], "Board");
    assert_eq!(asked["hours"], 2);
    let id = asked["id"].as_str().unwrap();
    let listed = admin(&ada, &["emergency", "list", "--json"]).json();
    assert_eq!(listed.as_array().unwrap().len(), 1, "{listed}");
    assert_eq!(listed[0]["reason"], "A customer disputes the minutes");
    let table = admin(&ada, &["emergency", "list"]).ok();
    assert!(
        table
            .lines()
            .any(|l| l.contains("Board") && l.contains("granted") && l.contains("Ada")),
        "{table}"
    );
    // Nobody approves what does not wait.
    admin(&ada, &["emergency", "approve", id]).refused();
    let ended = admin(&ada, &["emergency", "end", id, "--json"]).json();
    assert_eq!(ended["state"], "ended", "{ended}");
    admin(&ada, &["emergency", "end", id]).refused();
    admin(&ben, &["emergency", "list"]).refused();
    admin(
        &ben,
        &["emergency", "request", "Plans", "--reason", "curious"],
    )
    .refused();

    // Health's numbers: the index has taken in everything once it is asked, and a member is
    // told nothing.
    let health = admin(&ada, &["health", "--json"]).json();
    assert!(health["database_bytes"].as_u64().unwrap() > 0, "{health}");
    assert!(health["index_head"].as_u64().unwrap() > 0, "{health}");
    assert!(
        health["indexed"].as_u64().unwrap() <= health["index_head"].as_u64().unwrap(),
        "{health}"
    );
    let said = admin(&ada, &["health"]).ok();
    assert!(said.contains("search: the index is"), "{said}");
    assert!(said.contains("storage: "), "{said}");
    assert!(!admin(&ben, &["health"]).refused().is_empty());

    // Policies: each has its default, and a change says who made it. A member is refused.
    let policies = admin(&ada, &["policy", "list", "--json"]).json();
    assert_eq!(policies["software_keys"], true, "{policies}");
    assert!(policies["max_devices"].is_null(), "{policies}");
    assert_eq!(policies["external_mail"], "members");
    assert!(
        policies["changed"].as_array().unwrap().is_empty(),
        "{policies}"
    );
    let said = admin(&ada, &["policy", "max-devices", "5"]).ok();
    assert!(said.contains("max-devices is 5"), "{said}");
    let said = admin(&ada, &["policy", "external-mail", "admins"]).ok();
    assert!(said.contains("external-mail is admins"), "{said}");
    let said = admin(&ada, &["policy", "mail-receipts"]).ok();
    assert!(said.contains("mail-receipts is on"), "{said}");
    admin(&ada, &["policy", "max-devices", "0"]).refused();
    admin(&ada, &["policy", "max-devices", "several"]).refused();
    assert!(
        !admin(&ben, &["policy", "max-devices", "9"])
            .refused()
            .is_empty()
    );
    assert!(!admin(&ben, &["policy", "list"]).refused().is_empty());
    let policies = admin(&ada, &["policy", "list", "--json"]).json();
    assert_eq!(policies["max_devices"], 5, "{policies}");
    assert_eq!(
        policies["changed"].as_array().unwrap().len(),
        2,
        "{policies}"
    );
    let table = admin(&ada, &["policy", "list"]).ok();
    assert!(
        table
            .lines()
            .any(|l| l.contains("max-devices") && l.contains('5') && l.contains("Ada")),
        "{table}"
    );
    // The trash period and the time a device may stay away take only the values offered.
    let said = admin(&ada, &["policy", "trash-period"]).ok();
    assert!(said.contains("trash-period is 30 days"), "{said}");
    let said = admin(&ada, &["policy", "trash-period", "90"]).ok();
    assert!(said.contains("trash-period is 90 days"), "{said}");
    admin(&ada, &["policy", "trash-period", "5"]).refused();
    let said = admin(&ada, &["policy", "wipe-after", "never"]).ok();
    assert!(said.contains("wipe-after is never"), "{said}");
    let said = admin(&ada, &["policy", "wipe-after", "60"]).ok();
    assert!(said.contains("wipe-after is 60 days"), "{said}");
    admin(&ada, &["policy", "wipe-after", "45"]).refused();
    let policies = admin(&ada, &["policy", "list", "--json"]).json();
    assert_eq!(policies["trash_days"], 90, "{policies}");
    assert_eq!(policies["wipe_days"], 60, "{policies}");
    admin(&ada, &["policy", "max-devices", "none"]).ok();
    admin(&ada, &["policy", "external-mail", "members"]).ok();

    // The console's People: someone invited who has not joined, with the code that still
    // works for them, beside someone who has.
    admin(&ada, &["invite", "Dee"]).ok();
    let people = admin(&ada, &["people", "--json"]).json();
    let dee = row(&people, "Dee");
    assert_eq!(dee["enrolled"], false, "{dee}");
    assert_eq!(dee["devices"], 0, "{dee}");
    assert!(dee["last_seen_at"].is_null(), "{dee}");
    assert!(dee["code"]["expires_at"].is_string(), "{dee}");
    let ben_row = row(&people, "Ben");
    assert_eq!(ben_row["enrolled"], true, "{ben_row}");
    assert_eq!(ben_row["devices"], 1, "{ben_row}");
    assert!(ben_row["last_seen_at"].is_string(), "{ben_row}");
    assert!(ben_row["code"].is_null(), "{ben_row}");
    let listed = admin(&ada, &["people"]).ok();
    assert!(
        listed
            .lines()
            .any(|l| l.contains("Dee") && l.contains("invited")),
        "{listed}"
    );
    // Her invitation is withdrawn, once. Ben, a member, may neither withdraw nor list.
    assert!(!admin(&ben, &["withdraw", "Dee"]).refused().is_empty());
    assert!(!admin(&ben, &["people"]).refused().is_empty());
    let withdrawn = admin(&ada, &["withdraw", "Dee"]).ok();
    assert!(
        withdrawn.contains("withdrew Dee's enrolment code"),
        "{withdrawn}"
    );
    assert!(row(&admin(&ada, &["people", "--json"]).json(), "Dee")["code"].is_null());
    let again = admin(&ada, &["withdraw", "Dee"]).ok();
    assert!(again.contains("no enrolment code to withdraw"), "{again}");

    // Devices: software keys, and revoking one.
    let devices = admin(&ada, &["devices", "--json"]).json();
    assert_eq!(devices.as_array().unwrap().len(), 2, "{devices}");
    assert!(
        devices
            .as_array()
            .unwrap()
            .iter()
            .all(|d| d["key_kind"] == "software")
    );
    let bens_devices = admin(&ada, &["devices", "Ben", "--json"]).json();
    let ben_device = bens_devices[0]["id"].as_str().unwrap().to_owned();
    assert_eq!(bens_devices[0]["name"], "ben");
    admin(&ada, &["revoke", &ben_device]).ok();
    let after = admin(&ben, &["spaces"]).refused();
    assert!(
        after.contains("refused") || after.contains("revoked"),
        "{after}"
    );

    // A new code, for Ben's next device.
    let code = admin(&ada, &["code", "Ben", "--json"]).json();
    let second_device = w.enrol("ben-again", code["code"].as_str().unwrap());
    admin(&second_device, &["spaces"]).ok();

    // Disabling Ben revokes every device of his; enabling him lets him enrol again.
    admin(&ada, &["disable", "Ben"]).ok();
    let people = admin(&ada, &["people", "--json"]).json();
    let ben_row = people
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == ben_id.as_str())
        .unwrap();
    assert_eq!(ben_row["active"], false);
    admin(&second_device, &["spaces"]).refused();
    // Offboarded to Cy (spec 10.3), who takes over what was his and reads his mailbox. Never
    // to himself, and a hand-over names who it is to.
    let offboarded = admin(
        &ada,
        &[
            "offboard",
            "Ben",
            "--successor",
            "Cy",
            "--hand-over",
            "--json",
        ],
    )
    .json();
    assert_eq!(offboarded["claims_handed"], 0, "{offboarded}");
    assert!(offboarded["reowned"].is_u64(), "{offboarded}");
    admin(&ada, &["offboard", "Ben", "--successor", "Ben"]).refused();
    admin(&ada, &["offboard", "Ben", "--hand-over"]).refused();
    admin(&ada, &["offboard", "Nobody"]).refused();
    admin(&ada, &["enable", "Ben"]).ok();
    let code = admin(&ada, &["code", "Ben", "--json"]).json();
    let third_device = w.enrol("ben-third", code["code"].as_str().unwrap());

    // Leaving revokes the device and removes the account from it.
    let left = cli(&third_device, &["leave"]).ok();
    assert!(left.contains("revoked"), "{left}");
    assert!(
        cli(&third_device, &["accounts"])
            .ok()
            .contains("not enrolled")
    );
    let bens_devices = admin(&ada, &["devices", "Ben", "--json"]).json();
    assert!(
        bens_devices
            .as_array()
            .unwrap()
            .iter()
            .all(|d| d["state"] == "revoked"),
        "{bens_devices}"
    );

    // Stopped jobs: the org's from the device, the instance's on the server's machine.
    let org_id: uuid::Uuid = {
        let mut admin_db = PgConnection::connect(&w.admin_url).await.unwrap();
        sqlx::query_scalar("SELECT id FROM orgs")
            .fetch_one(&mut admin_db)
            .await
            .unwrap()
    };
    let job = w.parked_job(Some(org_id), "a_test_job").await;
    let jobs = admin(&ada, &["jobs", "--json"]).json();
    assert_eq!(ids(&jobs, "kind", "a_test_job"), [job.to_string()]);
    assert!(admin(&ada, &["jobs"]).ok().contains("it broke"));
    admin(&ada, &["job", "retry", &job.to_string()]).ok();
    assert!(
        ids(
            &admin(&ada, &["jobs", "--json"]).json(),
            "kind",
            "a_test_job"
        )
        .is_empty()
    );
    admin(&ada, &["job", "retry", &job.to_string()]).refused();

    let instance_job = w.parked_job(None, "an_instance_job").await;
    let config = w.dir.join("server.toml");
    let listed = cli(
        &w.dir,
        &["instance-jobs", "--config", config.to_str().unwrap()],
    )
    .ok();
    assert!(
        listed.contains(&instance_job.to_string()) && listed.contains("an_instance_job"),
        "{listed}"
    );
    // The org's admins do not see the instance's jobs.
    assert!(!admin(&ada, &["jobs"]).ok().contains("an_instance_job"));

    // Plain text for people.
    let text = admin(&ada, &["people"]).ok();
    assert!(text.starts_with("ID"), "{text}");
    assert!(
        text.contains("Ada") && text.contains("owner") && text.contains("Cy"),
        "{text}"
    );
}
