//! Devices: enrolment with single-use codes, sign-in before a permission context exists, and
//! revocation (spec 2.3, 2.4, 5.3, 10.3, decisions 0010 and 0011).

#![allow(clippy::unwrap_used, clippy::expect_used, reason = "integration tests")]

mod common;
use common::CreateTestOrg as _;

use common::{World, world};
use p256::ecdsa::SigningKey;
use scribant_model::{DeviceId, KeyKind, Platform, PrincipalId, PublicKey};
use scribant_store::{DeviceState, ENROLMENT_CODE_HOURS, NewEnrolment, Revoked, StoreError};
use sqlx::{Connection as _, PgConnection};

fn key(seed: u8) -> PublicKey {
    let signing = SigningKey::from_slice(&[seed; 32]).unwrap();
    PublicKey::from_sec1(signing.verifying_key().to_sec1_point(false).as_bytes()).unwrap()
}

fn code(seed: u8) -> [u8; 32] {
    [seed; 32]
}

fn laptop(seed: u8) -> NewEnrolment {
    NewEnrolment {
        name: "Ben's MacBook".into(),
        platform: Platform::MacOs,
        key_kind: KeyKind::Hardware,
        public_key: key(seed),
    }
}

async fn as_superuser(w: &World, sql: &str) {
    let mut admin = PgConnection::connect(&w.admin_url).await.unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()))
        .execute(&mut admin)
        .await
        .unwrap();
}

/// Ben, invited by Ada, with one enrolled device.
async fn ben_with_a_device(w: &World) -> (PrincipalId, DeviceId) {
    let issued = w.store.invite(&w.ctx, "Ben", &code(1)).await.unwrap();
    let device = w
        .store
        .enrol(w.ctx.org(), &code(1), laptop(7))
        .await
        .unwrap();
    (issued.user, device.id)
}

#[tokio::test]
async fn an_invitation_enrols_one_device_once() {
    let w = world().await;
    let issued = w.store.invite(&w.ctx, "Ben", &code(1)).await.unwrap();
    let ben = issued.user;
    let hours = (issued.expires_at - time::OffsetDateTime::now_utc()).whole_hours();
    assert!((ENROLMENT_CODE_HOURS - 1..=ENROLMENT_CODE_HOURS).contains(&hours));

    let device = w
        .store
        .enrol(w.ctx.org(), &code(1), laptop(7))
        .await
        .unwrap();
    assert_eq!((device.state, device.user), (DeviceState::Active, ben));
    assert_eq!(device.public_key, key(7));
    // The code is spent.
    assert!(matches!(
        w.store.enrol(w.ctx.org(), &code(1), laptop(8)).await,
        Err(StoreError::EnrolmentRefused)
    ));

    // Ben sees his own devices; only Owners and Admins see other people's.
    let as_ben = w.ctx_as(ben);
    assert_eq!(
        w.store.devices(&as_ben, ben).await.unwrap(),
        std::slice::from_ref(&device)
    );
    assert_eq!(w.store.devices(&w.ctx, ben).await.unwrap().len(), 1);
    assert!(matches!(
        w.store.devices(&as_ben, w.ctx.actor()).await,
        Err(StoreError::Forbidden { .. })
    ));

    // Sign-in starts from the host name, in any case, and finds the device's key.
    let host = w.host.clone();
    let org = w
        .store
        .org_for_host(&host.to_uppercase())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(org, w.ctx.org());
    assert_eq!(w.store.org_for_host("nowhere.example").await.unwrap(), None);
    assert_eq!(w.store.org_for_host("not a host").await.unwrap(), None);
    let found = w
        .store
        .device_for_sign_in(org, device.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((found.user, found.public_key), (ben, key(7)));
    assert_eq!(
        w.store
            .device_for_sign_in(org, DeviceId::generate())
            .await
            .unwrap(),
        None
    );

    // Signing in is audited, makes no event, and gives Ben's context and the org's last event.
    let events = w.count_in(org, "SELECT count(*) AS n FROM events").await;
    let signed_in = w
        .store
        .signed_in(org, device.id, "acme.example")
        .await
        .unwrap();
    assert_eq!(signed_in.ctx, as_ben);
    assert_eq!(
        w.count_in(org, "SELECT count(*) AS n FROM events").await,
        events
    );
    assert_eq!(
        w.count_in(org, "SELECT max(seq) AS n FROM events").await,
        i64::try_from(signed_in.seq).unwrap()
    );
    let seen = w.store.devices(&as_ben, ben).await.unwrap();
    assert!(seen[0].last_seen_at.is_some());
    let actions = w.audit_actions(org).await;
    assert!(actions.contains(&"enrolment_code_issued".to_owned()));
    assert!(actions.contains(&"device_enrolled".to_owned()));
    assert_eq!(actions.last().map(String::as_str), Some("sign_in"));
}

#[tokio::test]
async fn codes_are_refused_alike_whatever_is_wrong() {
    let w = world().await;
    let ben = w.store.invite(&w.ctx, "Ben", &code(1)).await.unwrap().user;
    let refused = async |hash: [u8; 32], seed: u8| {
        matches!(
            w.store.enrol(w.ctx.org(), &hash, laptop(seed)).await,
            Err(StoreError::EnrolmentRefused)
        )
    };

    // A code nobody issued.
    assert!(refused(code(9), 7).await);
    // A code from another org.
    let other = w
        .store
        .create_test_org("other.example", "Other", "Olu")
        .await
        .unwrap();
    let olu = scribant_store::PermissionContext::new(other.org, other.owner);
    w.store.invite(&olu, "Oz", &code(2)).await.unwrap();
    assert!(refused(code(2), 7).await);
    // A code withdrawn by a newer one.
    w.store
        .issue_enrolment_code(&w.ctx, ben, &code(3))
        .await
        .unwrap();
    assert!(refused(code(1), 7).await);
    // An expired code.
    as_superuser(
        &w,
        "UPDATE enrolment_codes SET issued_at = now() - interval '80 hours', \
         expires_at = now() - interval '8 hours'",
    )
    .await;
    assert!(refused(code(3), 7).await);
    // A key that is already enrolled; the code still works with another key.
    w.store
        .issue_enrolment_code(&w.ctx, ben, &code(4))
        .await
        .unwrap();
    w.store
        .enrol(w.ctx.org(), &code(4), laptop(7))
        .await
        .unwrap();
    w.store
        .issue_enrolment_code(&w.ctx, ben, &code(5))
        .await
        .unwrap();
    assert!(refused(code(5), 7).await);
    w.store
        .enrol(w.ctx.org(), &code(5), laptop(8))
        .await
        .unwrap();
    // A device name that is not valid is said to be so, before the code is looked at.
    w.store
        .issue_enrolment_code(&w.ctx, ben, &code(6))
        .await
        .unwrap();
    let mut unnamed = laptop(9);
    unnamed.name = " ".into();
    assert!(matches!(
        w.store.enrol(w.ctx.org(), &code(6), unnamed).await,
        Err(StoreError::InvalidName(_))
    ));
    // A disabled user's code; disabling withdrew it, and re-enabling does not bring it back.
    w.store.set_user_active(&w.ctx, ben, false).await.unwrap();
    w.store.set_user_active(&w.ctx, ben, true).await.unwrap();
    assert!(refused(code(6), 9).await);
}

#[tokio::test]
async fn only_owners_and_admins_issue_codes() {
    let w = world().await;
    let (ben, _) = ben_with_a_device(&w).await;
    let as_ben = w.ctx_as(ben);
    assert!(matches!(
        w.store.invite(&as_ben, "Cy", &code(2)).await,
        Err(StoreError::Forbidden { .. })
    ));
    assert!(matches!(
        w.store.issue_enrolment_code(&as_ben, ben, &code(2)).await,
        Err(StoreError::Forbidden { .. })
    ));
    // Codes are for active users only.
    w.store.set_user_active(&w.ctx, ben, false).await.unwrap();
    assert!(matches!(
        w.store.issue_enrolment_code(&w.ctx, ben, &code(2)).await,
        Err(StoreError::Forbidden { .. })
    ));
    assert!(matches!(
        w.store.invite(&w.ctx, " ", &code(2)).await,
        Err(StoreError::InvalidName(_))
    ));
}

#[tokio::test]
async fn a_revoked_device_never_signs_in_again() {
    let w = world().await;
    let org = w.ctx.org();
    let (ben, laptop_id) = ben_with_a_device(&w).await;
    let as_ben = w.ctx_as(ben);
    w.store
        .issue_enrolment_code(&w.ctx, ben, &code(2))
        .await
        .unwrap();
    let phone = w.store.enrol(org, &code(2), laptop(8)).await.unwrap().id;
    let ada_code = w
        .store
        .issue_enrolment_code(&w.ctx, w.ctx.actor(), &code(3))
        .await
        .unwrap();
    assert_eq!(ada_code.user, w.ctx.actor());
    let ada_device = w.store.enrol(org, &code(3), laptop(9)).await.unwrap().id;
    let before = w
        .store
        .signed_in(org, laptop_id, "acme.example")
        .await
        .unwrap()
        .seq;
    let all = [laptop_id, phone, ada_device];
    assert_eq!(
        w.store.revoked_among(org, before, &all).await.unwrap(),
        Revoked {
            devices: Vec::new(),
            seq: before
        }
    );

    // Ben revokes his own laptop, and cannot touch Ada's device.
    w.store.revoke_device(&as_ben, laptop_id).await.unwrap();
    assert!(matches!(
        w.store.revoke_device(&as_ben, ada_device).await,
        Err(StoreError::DeviceNotFound(_))
    ));
    assert!(matches!(
        w.store.revoke_device(&as_ben, DeviceId::generate()).await,
        Err(StoreError::DeviceNotFound(_))
    ));
    assert_eq!(
        w.store.device_for_sign_in(org, laptop_id).await.unwrap(),
        None
    );
    assert!(matches!(
        w.store.signed_in(org, laptop_id, "acme.example").await,
        Err(StoreError::DeviceRefused)
    ));
    let revoked = w.store.revoked_among(org, before, &all).await.unwrap();
    assert_eq!(revoked.devices, vec![laptop_id]);
    assert!(revoked.seq > before);
    // Nothing has happened since.
    assert!(
        w.store
            .revoked_among(org, revoked.seq, &all)
            .await
            .unwrap()
            .devices
            .is_empty()
    );
    // Revoking again changes nothing, and makes no event.
    let events = w.count_in(org, "SELECT count(*) AS n FROM events").await;
    w.store.revoke_device(&as_ben, laptop_id).await.unwrap();
    assert_eq!(
        w.count_in(org, "SELECT count(*) AS n FROM events").await,
        events
    );
    // An Admin revokes anyone's device.
    w.store.revoke_device(&w.ctx, phone).await.unwrap();
    let devices = w.store.devices(&as_ben, ben).await.unwrap();
    assert!(
        devices
            .iter()
            .all(|d| d.state == DeviceState::Revoked && d.revoked_at.is_some())
    );
    // Ben can no longer sign in, but he is still a member: he enrols again with a new code.
    w.store
        .issue_enrolment_code(&w.ctx, ben, &code(4))
        .await
        .unwrap();
    // His old key does not come back.
    assert!(matches!(
        w.store.enrol(org, &code(4), laptop(7)).await,
        Err(StoreError::EnrolmentRefused)
    ));
    let again = w.store.enrol(org, &code(4), laptop(10)).await.unwrap();
    assert_eq!(again.state, DeviceState::Active);
}

#[tokio::test]
async fn disabling_a_user_revokes_every_device() {
    let w = world().await;
    let org = w.ctx.org();
    let (ben, laptop_id) = ben_with_a_device(&w).await;
    w.store
        .issue_enrolment_code(&w.ctx, ben, &code(2))
        .await
        .unwrap();
    let phone = w.store.enrol(org, &code(2), laptop(8)).await.unwrap().id;
    let before = w
        .store
        .signed_in(org, phone, "acme.example")
        .await
        .unwrap()
        .seq;

    w.store.set_user_active(&w.ctx, ben, false).await.unwrap();
    let revoked = w
        .store
        .revoked_among(org, before, &[laptop_id, phone])
        .await
        .unwrap();
    assert_eq!(revoked.devices, vec![laptop_id, phone]);
    // Returning, Ben's devices stay revoked: they enrol again (spec 10.3).
    w.store.set_user_active(&w.ctx, ben, true).await.unwrap();
    assert_eq!(w.store.device_for_sign_in(org, phone).await.unwrap(), None);
    let devices = w.store.devices(&w.ctx, ben).await.unwrap();
    assert!(devices.iter().all(|d| d.state == DeviceState::Revoked));
    let actions = w.audit_actions(org).await;
    assert_eq!(
        actions
            .iter()
            .filter(|a| a.as_str() == "device_revoked")
            .count(),
        2
    );
}

#[tokio::test]
async fn devices_belong_to_their_org() {
    let w = world().await;
    let (_, device) = ben_with_a_device(&w).await;
    let other = w
        .store
        .create_test_org("other.example", "Other", "Olu")
        .await
        .unwrap();
    assert_eq!(
        w.store.device_for_sign_in(other.org, device).await.unwrap(),
        None
    );
    assert!(matches!(
        w.store.signed_in(other.org, device, "acme.example").await,
        Err(StoreError::DeviceRefused)
    ));
    let olu = scribant_store::PermissionContext::new(other.org, other.owner);
    assert!(matches!(
        w.store.revoke_device(&olu, device).await,
        Err(StoreError::DeviceNotFound(_))
    ));
}

#[tokio::test]
async fn the_well_known_document_reads_public_facts() {
    let w = world().await;
    let public = w
        .store
        .public_org(&w.host.to_uppercase())
        .await
        .unwrap()
        .unwrap();
    assert_eq!((public.org, public.name.as_str()), (w.ctx.org(), "Acme"));
    let stored = w.store.org_signing_key(w.ctx.org()).await.unwrap();
    assert_eq!(stored.public_key, public.signing_key);
    assert_eq!(w.store.public_org("nowhere.example").await.unwrap(), None);
    assert_eq!(w.store.public_org("not a host").await.unwrap(), None);
}

#[tokio::test]
async fn host_names_are_checked_and_unique() {
    let w = world().await;
    assert!(matches!(
        w.store.create_test_org("Bad Host", "B", "Bo").await,
        Err(StoreError::InvalidName(_))
    ));
    assert!(matches!(
        w.store.create_test_org("-x.example", "B", "Bo").await,
        Err(StoreError::InvalidName(_))
    ));
    let host = w.host.clone();
    assert!(matches!(
        w.store
            .create_test_org(&host.to_uppercase(), "B", "Bo")
            .await,
        Err(StoreError::HostTaken(_))
    ));
}

#[tokio::test]
async fn the_host_can_let_an_owner_back_in() {
    let w = world().await;
    let org = w.ctx.org();
    let (ben, _) = ben_with_a_device(&w).await;
    // Only for an active Owner.
    assert!(matches!(
        w.store.issue_owner_code_on_host(org, ben, &code(2)).await,
        Err(StoreError::Forbidden { .. })
    ));
    let issued = w
        .store
        .issue_owner_code_on_host(org, w.ctx.actor(), &code(3))
        .await
        .unwrap();
    assert_eq!(issued.user, w.ctx.actor());
    let device = w.store.enrol(org, &code(3), laptop(9)).await.unwrap();
    assert_eq!(device.user, w.ctx.actor());
    // Audited as done on the server's machine, by nobody in the org.
    let mut admin = PgConnection::connect(&w.admin_url).await.unwrap();
    let actor: Option<uuid::Uuid> = sqlx::query_scalar(
        "SELECT actor FROM audit.log WHERE org_id = $1 AND action = 'enrolment_code_issued' \
         ORDER BY seq DESC LIMIT 1",
    )
    .bind(org.as_uuid())
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(actor, None);
}

#[tokio::test]
async fn an_org_moves_to_a_new_address_and_leaves_the_old_one_once_nobody_uses_it() {
    let w = world().await;
    let org = w.ctx.org();
    let old = w.host.clone();
    let new = format!("new.{old}");
    let (_, device) = ben_with_a_device(&w).await;
    w.store.signed_in(org, device, &old).await.unwrap();
    let hosts = async || -> Vec<(String, bool, u64)> {
        let hosts = w.store.org_hosts(org).await.unwrap();
        hosts
            .into_iter()
            .map(|h| (h.host, h.main, h.devices))
            .collect()
    };
    assert_eq!(hosts().await, [(old.clone(), true, 1)]);

    // The old address still answers, and the device is still there.
    assert!(w.store.move_org(org, &new.to_uppercase()).await.unwrap());
    assert!(!w.store.move_org(org, &new).await.unwrap());
    assert_eq!(
        hosts().await,
        [(new.clone(), true, 0), (old.clone(), false, 1)]
    );
    assert_eq!(w.store.org_for_host(&old).await.unwrap(), Some(org));
    assert_eq!(w.store.org_for_host(&new).await.unwrap(), Some(org));
    assert_eq!(w.store.host_of_org(org).await.unwrap(), new);
    assert!(
        w.audit_actions(org)
            .await
            .contains(&"address_moved".to_owned())
    );

    // Neither the main address nor one in use is removed.
    assert!(matches!(
        w.store.remove_org_host(org, &new, true).await,
        Err(StoreError::HostIsMain(_))
    ));
    assert!(matches!(
        w.store.remove_org_host(org, &old, false).await,
        Err(StoreError::HostInUse { devices: 1, .. })
    ));
    assert!(matches!(
        w.store.remove_org_host(org, "nowhere.example", false).await,
        Err(StoreError::HostNotFound(_))
    ));
    w.store.signed_in(org, device, &new).await.unwrap();
    w.store.remove_org_host(org, &old, false).await.unwrap();
    assert_eq!(hosts().await, [(new, true, 1)]);
    assert_eq!(w.store.org_for_host(&old).await.unwrap(), None);
}

#[tokio::test]
async fn an_org_cannot_take_anothers_address() {
    let w = world().await;
    let theirs = "other.example";
    let other = w
        .store
        .create_test_org(theirs, "Other", "Olu")
        .await
        .unwrap();
    assert!(matches!(
        w.store.move_org(w.ctx.org(), theirs).await,
        Err(StoreError::HostTaken(_))
    ));
    assert_eq!(w.store.host_of_org(w.ctx.org()).await.unwrap(), w.host);
    assert_eq!(w.store.org_for_host(theirs).await.unwrap(), Some(other.org));
}
