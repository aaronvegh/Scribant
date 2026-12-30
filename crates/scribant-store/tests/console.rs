//! What the admin console lists of the org's people and devices (spec 10.1), against a real
//! PostgreSQL:
//!
//! - People: everyone by name, with their roles, the groups they were put in, their devices,
//!   when they were last seen, and the invitation or recovery code that still works.
//! - Devices: every device of the org in one read, revoked ones too.
//! - A code is withdrawn, once, and the withdrawal is audited.
//! - Only Owners and Admins read or withdraw.
//! - Spaces: every space by what is known of it, also one the Admin cannot open.
//! - Health: the jobs that wait and what is stored.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::sync::Arc;

use common::{CreateTestOrg as _, World, fresh_database, world};
use p256::ecdsa::SigningKey;
use scribant_authz::OrgRole;
use scribant_model::{
    DeviceId, KeyKind, ObjectId, OrgId, Platform, PrincipalId, PublicKey, SetClock, builtin,
};
use scribant_store::{
    DeviceState, ENROLMENT_CODE_HOURS, NewEnrolment, NewObject, PermissionContext, Store,
    StoreError,
};
use sqlx::{Connection as _, PgConnection};
use time::Duration;
use time::macros::datetime;

fn key(seed: u8) -> PublicKey {
    let signing = SigningKey::from_slice(&[seed; 32]).unwrap();
    PublicKey::from_sec1(signing.verifying_key().to_sec1_point(false).as_bytes()).unwrap()
}

fn code(seed: u8) -> [u8; 32] {
    [seed; 32]
}

fn device(name: &str, platform: Platform, seed: u8) -> NewEnrolment {
    NewEnrolment {
        name: name.into(),
        platform,
        key_kind: KeyKind::Hardware,
        public_key: key(seed),
    }
}

/// An org on a clock the test moves: Ada its Owner; Ben, a member in Engineering, enrolled on
/// his laptop; and Cy, invited and not yet joined.
struct Org {
    store: Store,
    admin_url: String,
    clock: Arc<SetClock>,
    id: OrgId,
    ada: PermissionContext,
    ben: PermissionContext,
    cy: PrincipalId,
    engineering: PrincipalId,
    laptop: DeviceId,
}

async fn org() -> Org {
    let (url, admin_url) = fresh_database().await;
    let clock = Arc::new(SetClock::new(datetime!(2026-12-24 09:00 UTC)));
    let store = Store::connect(&url)
        .await
        .unwrap()
        .with_clock(Arc::clone(&clock) as Arc<dyn scribant_model::Clock>);
    let made = store
        .create_test_org("console.example", "Acme", "Ada")
        .await
        .unwrap();
    let ada = PermissionContext::new(made.org, made.owner);
    let ben = store.invite(&ada, "Ben", &code(1)).await.unwrap().user;
    let laptop = store
        .enrol(
            made.org,
            &code(1),
            device("Ben's MacBook", Platform::MacOs, 7),
        )
        .await
        .unwrap()
        .id;
    let cy = store.invite(&ada, "Cy", &code(3)).await.unwrap().user;
    let engineering = store.create_group(&ada, "Engineering").await.unwrap();
    store.add_to_group(&ada, engineering, ben).await.unwrap();
    Org {
        store,
        admin_url,
        clock,
        id: made.org,
        ada,
        ben: PermissionContext::new(made.org, ben),
        cy,
        engineering,
        laptop,
    }
}

impl Org {
    async fn audit_actions(&self) -> Vec<String> {
        let mut admin = PgConnection::connect(&self.admin_url).await.unwrap();
        sqlx::query_scalar("SELECT action FROM audit.log WHERE org_id = $1 ORDER BY seq")
            .bind(self.id.as_uuid())
            .fetch_all(&mut admin)
            .await
            .unwrap()
    }
}

fn forbidden<T: std::fmt::Debug>(result: &Result<T, StoreError>) -> bool {
    matches!(result, Err(StoreError::Forbidden { .. }))
}

#[tokio::test]
async fn people_are_listed_with_what_an_admin_acts_on() {
    let o = org().await;
    let start = datetime!(2026-12-24 09:00 UTC);

    // Ben signs in an hour later, and offers a code for his phone: his own, not an Admin's.
    o.clock.set(start + Duration::hours(1));
    o.store
        .signed_in(o.id, o.laptop, "acme.example")
        .await
        .unwrap();
    o.store
        .offer_device_code(&o.ben, o.laptop, &code(2))
        .await
        .unwrap();

    let people = o.store.console_people(&o.ada).await.unwrap();
    let names: Vec<&str> = people.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Ada", "Ben", "Cy"]);

    let ada = &people[0];
    assert_eq!(ada.roles, [OrgRole::Owner]);
    assert!(ada.active);
    // She is in All Members alone, which everyone is in and which is not listed.
    assert!(ada.groups.is_empty());

    // Nor is her own mailbox's audience, which the platform keeps for her: once she has a
    // mailbox, her groups are as they were.
    let app: scribant_model::Namespace = scribant_model::builtin::MAIL_APP.parse().unwrap();
    let mail = PermissionContext::for_app(o.ada.org(), o.ada.actor(), app);
    o.store
        .personal_mailbox(&mail, o.ada.actor())
        .await
        .unwrap();
    let again = o.store.console_people(&o.ada).await.unwrap();
    assert!(again[0].groups.is_empty(), "{:?}", again[0].groups);

    let ben = &people[1];
    assert_eq!(ben.id, o.ben.actor());
    assert!(ben.roles.is_empty());
    assert_eq!(ben.groups, [o.engineering]);
    assert_eq!(ben.devices, 1);
    assert!(ben.enrolled);
    assert_eq!(ben.last_seen_at, Some(start + Duration::hours(1)));
    assert_eq!(ben.added_at, start);
    // The code he offered himself is not an Admin's to see.
    assert_eq!(ben.code, None);

    let cy = &people[2];
    assert_eq!(cy.id, o.cy);
    assert_eq!(cy.devices, 0);
    assert!(!cy.enrolled);
    assert_eq!(cy.last_seen_at, None);
    let invitation = cy.code.expect("Cy's invitation still works");
    assert_eq!(invitation.issued_at, start);
    assert_eq!(
        invitation.expires_at,
        start + Duration::hours(ENROLMENT_CODE_HOURS)
    );

    // A revoked device is no longer one of his, though he has enrolled; an invitation left to
    // expire is not shown; and someone disabled is listed as having left.
    o.store.revoke_device(&o.ada, o.laptop).await.unwrap();
    o.store.set_user_active(&o.ada, o.cy, false).await.unwrap();
    o.clock
        .set(start + Duration::hours(ENROLMENT_CODE_HOURS) + Duration::minutes(1));
    let people = o.store.console_people(&o.ada).await.unwrap();
    assert_eq!(people[1].devices, 0);
    assert!(people[1].enrolled);
    assert!(!people[2].active);
    assert_eq!(people[2].code, None);
}

#[tokio::test]
async fn every_device_of_the_org_is_listed_in_one_read() {
    let o = org().await;
    o.store
        .offer_device_code(&o.ben, o.laptop, &code(2))
        .await
        .unwrap();
    let phone = o
        .store
        .enrol(o.id, &code(2), device("Ben's iPhone", Platform::Ios, 8))
        .await
        .unwrap()
        .id;
    o.store.revoke_device(&o.ada, o.laptop).await.unwrap();

    let devices = o.store.org_devices(&o.ada).await.unwrap();
    // Ada has not enrolled, and Cy has not joined: the two are Ben's, oldest first.
    let listed: Vec<(DeviceId, PrincipalId, DeviceState)> =
        devices.iter().map(|d| (d.id, d.user, d.state)).collect();
    assert_eq!(
        listed,
        [
            (o.laptop, o.ben.actor(), DeviceState::Revoked),
            (phone, o.ben.actor(), DeviceState::Active),
        ]
    );
    assert_eq!(devices[1].name, "Ben's iPhone");
    assert_eq!(devices[1].platform, Platform::Ios);
}

#[tokio::test]
async fn an_invitation_is_withdrawn_once_and_the_withdrawal_is_audited() {
    let o = org().await;
    assert!(
        o.store
            .withdraw_enrolment_codes(&o.ada, o.cy)
            .await
            .unwrap()
    );

    // The code no longer enrols anything, and the console no longer shows it.
    let enrolled = o
        .store
        .enrol(o.id, &code(3), device("Cy's iPad", Platform::IpadOs, 9))
        .await;
    assert!(matches!(enrolled, Err(StoreError::EnrolmentRefused)));
    let people = o.store.console_people(&o.ada).await.unwrap();
    assert_eq!(people[2].code, None);

    // There is nothing left to withdraw, and nothing more is written of it.
    assert!(
        !o.store
            .withdraw_enrolment_codes(&o.ada, o.cy)
            .await
            .unwrap()
    );
    let actions = o.audit_actions().await;
    assert_eq!(
        actions
            .iter()
            .filter(|a| *a == "enrolment_code_withdrawn")
            .count(),
        1
    );
}

#[tokio::test]
async fn only_owners_and_admins_read_or_withdraw() {
    let o = org().await;
    assert!(forbidden(&o.store.console_people(&o.ben).await));
    assert!(forbidden(&o.store.org_devices(&o.ben).await));
    assert!(forbidden(
        &o.store.withdraw_enrolment_codes(&o.ben, o.cy).await
    ));

    // An Admin does all three; an Auditor none.
    o.store
        .assign_org_role(&o.ada, o.ben.actor(), OrgRole::Admin)
        .await
        .unwrap();
    assert_eq!(o.store.console_people(&o.ben).await.unwrap().len(), 3);
    assert_eq!(o.store.org_devices(&o.ben).await.unwrap().len(), 1);
    assert!(
        o.store
            .withdraw_enrolment_codes(&o.ben, o.cy)
            .await
            .unwrap()
    );

    o.store
        .remove_org_role(&o.ada, o.ben.actor(), OrgRole::Admin)
        .await
        .unwrap();
    o.store
        .assign_org_role(&o.ada, o.ben.actor(), OrgRole::Auditor)
        .await
        .unwrap();
    assert!(forbidden(&o.store.console_people(&o.ben).await));
    assert!(forbidden(&o.store.org_devices(&o.ben).await));
}

async fn space(w: &World, name: &str, open: bool) -> ObjectId {
    let mut new = NewObject::new(
        builtin::space(),
        w.root,
        serde_json::json!({ "name": name, "description": "" }),
    );
    new.inherits = open;
    w.store.create(&w.ctx, new).await.unwrap().id
}

/// Gives `file` a version of `size` bytes whose content is `content`, as an upload leaves it.
async fn stored(w: &World, file: ObjectId, version: i32, content: u8, size: i64) {
    let mut admin = PgConnection::connect(&w.admin_url).await.unwrap();
    let org = w.ctx.org().as_uuid();
    sqlx::query(
        "INSERT INTO org_file_keys (org_id, version, sealed, created_at) \
         VALUES ($1, 1, '\\x00', now()) ON CONFLICT DO NOTHING",
    )
    .bind(org)
    .execute(&mut admin)
    .await
    .unwrap();
    let blob: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO blobs (org_id, id, sha256, size, data_key, key_version, created_at) \
         VALUES ($1, gen_random_uuid(), $2, $3, '\\x00', 1, now()) \
         ON CONFLICT (org_id, sha256) DO UPDATE SET size = EXCLUDED.size RETURNING id",
    )
    .bind(org)
    .bind(vec![content; 32])
    .bind(size)
    .fetch_one(&mut admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO file_versions (org_id, file_id, version, blob_id, name, media_type, created_by, created_at) \
         VALUES ($1, $2, $3, $4, 'f', 'text/plain', $5, now())",
    )
    .bind(org)
    .bind(file.as_uuid())
    .bind(version)
    .bind(blob)
    .bind(w.ctx.actor().as_uuid())
    .execute(&mut admin)
    .await
    .unwrap();
}

#[tokio::test]
async fn every_space_is_listed_by_what_is_known_of_it() {
    let w = world().await;
    let ben = w.store.create_user(&w.ctx, "Ben").await.unwrap();
    let cy = w.store.create_user(&w.ctx, "Cy").await.unwrap();
    let team = w.store.create_group(&w.ctx, "Team").await.unwrap();
    w.store.add_to_group(&w.ctx, team, cy).await.unwrap();

    let board = space(&w, "Board", false).await;
    let design = space(&w, "design", true).await;
    let manager = scribant_authz::roles::MANAGER.parse().unwrap();
    w.store
        .grant(&w.ctx, board, ben, &manager, None, None)
        .await
        .unwrap();
    w.store
        .grant(&w.ctx, design, team, &manager, None, None)
        .await
        .unwrap();

    // Two things in Board, one of them trashed, and files there: two versions of one, and
    // another whose content is the first's.
    let minutes = w.new_box(board, "Minutes").await;
    let old = w.new_box(minutes.id, "Old").await;
    stored(&w, minutes.id, 1, 1, 1000).await;
    stored(&w, minutes.id, 2, 2, 500).await;
    stored(&w, old.id, 1, 1, 1000).await;
    w.store.trash(&w.ctx, old.id, old.version).await.unwrap();

    // Dee is an Admin whom Board was never shared with.
    let dee = w.store.create_user(&w.ctx, "Dee").await.unwrap();
    w.store
        .assign_org_role(&w.ctx, dee, OrgRole::Admin)
        .await
        .unwrap();
    let dee = w.ctx_as(dee);
    let spaces = w.store.console_spaces(&dee).await.unwrap();
    let names: Vec<&str> = spaces.iter().map(|s| s.name.as_str()).collect();
    let at = |id: ObjectId| spaces.iter().find(|s| s.id == id).unwrap();
    // By name, whatever its case.
    let (b, d) = (
        names.iter().position(|n| *n == "Board").unwrap(),
        names.iter().position(|n| *n == "design").unwrap(),
    );
    assert!(b < d, "{names:?}");

    let listed = at(board);
    assert!(!listed.open);
    assert!(!listed.home);
    assert_eq!(listed.description, None);
    assert_eq!(listed.managers, [ben]);
    // Its owner and Ben; not Dee, who only administers.
    assert_eq!(listed.people, 2);
    assert_eq!(listed.items, 1);
    // The content the two files share is counted once.
    assert_eq!(listed.bytes, 1500);
    assert!(listed.changed_at >= listed.created_at);

    let listed = at(design);
    assert!(listed.open);
    assert_eq!(listed.managers, [team]);
    // Everyone who may sign in: the owner, Ben, Cy and Dee.
    assert_eq!(listed.people, 4);
    assert_eq!((listed.items, listed.bytes), (0, 0));

    // She is told of Board and still cannot open it, or what is in it.
    for hidden in [board, minutes.id] {
        let opened = w.store.get(&dee, hidden).await;
        assert!(
            matches!(opened, Err(StoreError::NotFound { .. })),
            "{opened:?}"
        );
    }

    // Someone disabled is no longer one of a space's people, and a trashed space is not listed.
    w.store.set_user_active(&w.ctx, ben, false).await.unwrap();
    let version = w.store.get(&w.ctx, design).await.unwrap().version;
    w.store.trash(&w.ctx, design, version).await.unwrap();
    let spaces = w.store.console_spaces(&dee).await.unwrap();
    assert!(spaces.iter().all(|s| s.id != design));
    assert_eq!(spaces.iter().find(|s| s.id == board).unwrap().people, 1);

    // A Member and an Auditor are refused.
    assert!(forbidden(&w.store.console_spaces(&w.ctx_as(cy)).await));
    w.store
        .assign_org_role(&w.ctx, cy, OrgRole::Auditor)
        .await
        .unwrap();
    assert!(forbidden(&w.store.console_spaces(&w.ctx_as(cy)).await));
}

#[tokio::test]
async fn health_counts_the_jobs_that_wait_and_what_is_stored() {
    let w = world().await;
    // A new org's housekeeping is its only backlog.
    let mine = |kind: &str| kind == "send_mail" || kind == "thumbnail" || kind == "push";
    let health = w.store.health_numbers(&w.ctx).await.unwrap();
    assert!(
        !health.jobs.iter().any(|j| mine(&j.kind)),
        "{:?}",
        health.jobs
    );
    assert_eq!(
        (health.stored.contents, health.stored.content_bytes),
        (0, 0)
    );
    assert!(health.stored.database_bytes > 0);

    // Two jobs due and one running of one kind, one due of another; one not yet due, one
    // stopped, and one of the instance's own, which are not the org's backlog.
    let mut admin = PgConnection::connect(&w.admin_url).await.unwrap();
    for (kind, org, due_in, running, parked) in [
        ("send_mail", true, "-2 hours", false, false),
        ("send_mail", true, "-1 hours", false, false),
        ("send_mail", true, "1 hours", true, false),
        ("thumbnail", true, "-5 minutes", false, false),
        ("thumbnail", true, "1 hours", false, false),
        ("push", true, "-1 hours", false, true),
        ("drop_event_partitions", false, "-1 hours", false, false),
    ] {
        sqlx::query(
            "INSERT INTO jobs (id, org_id, kind, key, payload, run_at, parked, lease, leased_until, created_at) \
             VALUES (gen_random_uuid(), $1, $2, gen_random_uuid()::text, '{}', \
                     now() + $3::interval, $5, CASE WHEN $4 THEN gen_random_uuid() END, \
                     CASE WHEN $4 THEN now() + interval '1 minute' END, now())",
        )
        .bind(org.then(|| w.ctx.org().as_uuid()))
        .bind(kind)
        .bind(due_in)
        .bind(running)
        .bind(parked)
        .execute(&mut admin)
        .await
        .unwrap();
    }
    let file = w.new_box(w.space, "Report").await;
    stored(&w, file.id, 1, 7, 2048).await;

    let health = w.store.health_numbers(&w.ctx).await.unwrap();
    // The longest list is first.
    assert_eq!(health.jobs[0].kind, "send_mail");
    let jobs: Vec<_> = health.jobs.iter().filter(|j| mine(&j.kind)).collect();
    let counted: Vec<(&str, u64)> = jobs.iter().map(|j| (j.kind.as_str(), j.waiting)).collect();
    assert_eq!(counted, [("send_mail", 3), ("thumbnail", 1)]);
    // The oldest of a kind is the one that has waited longest.
    assert!(jobs[0].oldest_due_at < jobs[1].oldest_due_at);
    assert_eq!(
        (health.stored.contents, health.stored.content_bytes),
        (1, 2048)
    );

    // Only Owners and Admins.
    let ben = w.store.create_user(&w.ctx, "Ben").await.unwrap();
    assert!(forbidden(&w.store.health_numbers(&w.ctx_as(ben)).await));
}
