//! The org's policies (spec 10.2), against a real PostgreSQL:
//!
//! - Each has its default, is changed only by Owners and Admins, and is read back with who
//!   changed it; every change is audited.
//! - A device with a software key is refused once the org does not allow them, and a person is
//!   held to the most devices the org allows. The device is told nothing; the audit log says
//!   which policy refused it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use common::{World, world};
use p256::ecdsa::SigningKey;
use scribant_authz::{ExternalMail, OrgRole, SpaceCreation};
use scribant_model::{KeyKind, Platform, PrincipalId, PublicKey};
use scribant_store::{DeviceState, NewEnrolment, PermissionContext, Policy, StoreError};

fn device(name: &str, kind: KeyKind, seed: u8) -> NewEnrolment {
    let signing = SigningKey::from_slice(&[seed; 32]).unwrap();
    NewEnrolment {
        name: name.into(),
        platform: Platform::MacOs,
        key_kind: kind,
        public_key: PublicKey::from_sec1(signing.verifying_key().to_sec1_point(false).as_bytes())
            .unwrap(),
    }
}

/// Ben, invited with the code `[seed; 32]`.
async fn invited(w: &World, seed: u8) -> PrincipalId {
    w.store
        .invite(&w.ctx, "Ben", &[seed; 32])
        .await
        .unwrap()
        .user
}

async fn refusals(w: &World) -> usize {
    w.audit_actions(w.ctx.org())
        .await
        .iter()
        .filter(|a| *a == "enrolment_refused")
        .count()
}

#[tokio::test]
async fn policies_have_defaults_and_say_who_changed_them() {
    let w = world().await;
    let policies = w.store.policies(&w.ctx).await.unwrap();
    assert!(!policies.device_approval);
    assert!(policies.software_keys);
    assert_eq!(policies.max_devices, None);
    assert_eq!(policies.space_creation, SpaceCreation::Members);
    assert_eq!(policies.external_mail, ExternalMail::Members);
    assert!(policies.external_previews);
    assert!(policies.mail_receipts);
    assert!(!policies.emergency_approval);
    assert!(policies.mobile_push);
    assert!(policies.changed.is_empty());

    // An Admin changes each, and each says who did.
    let dee = w.store.create_user(&w.ctx, "Dee").await.unwrap();
    w.store
        .assign_org_role(&w.ctx, dee, OrgRole::Admin)
        .await
        .unwrap();
    let dee = w.ctx_as(dee);
    let before = w.audit_actions(w.ctx.org()).await.len();
    let changes = [
        Policy::DeviceApproval(true),
        Policy::SoftwareKeys(false),
        Policy::MaxDevices(Some(3)),
        Policy::SpaceCreation(SpaceCreation::Admins),
        Policy::ExternalMail(ExternalMail::Nobody),
        Policy::ExternalPreviews(false),
        Policy::MailReceipts(false),
        Policy::EmergencyApproval(true),
        Policy::MobilePush(false),
    ];
    for change in changes {
        w.store.set_policy(&dee, change).await.unwrap();
    }
    let policies = w.store.policies(&w.ctx).await.unwrap();
    assert!(policies.device_approval);
    assert!(!policies.software_keys);
    assert_eq!(policies.max_devices, Some(3));
    assert_eq!(policies.space_creation, SpaceCreation::Admins);
    assert_eq!(policies.external_mail, ExternalMail::Nobody);
    assert!(!policies.external_previews);
    assert!(!policies.mail_receipts);
    assert!(policies.emergency_approval);
    assert!(!policies.mobile_push);
    assert_eq!(policies.changed.len(), changes.len());
    for change in changes {
        assert_eq!(
            policies.changed[change.name()].by,
            dee.actor(),
            "{change:?}"
        );
    }
    // The earlier ways of setting one say who did as well.
    w.store.set_mobile_push(&w.ctx, true).await.unwrap();
    let policies = w.store.policies(&dee).await.unwrap();
    assert_eq!(policies.changed["mobile_push"].by, w.ctx.actor());
    assert!(policies.changed["mobile_push"].at >= policies.changed["max_devices"].at);
    // Every change is audited.
    let audited = w.audit_actions(w.ctx.org()).await;
    assert_eq!(
        audited[before..]
            .iter()
            .filter(|a| *a == "policy_changed")
            .count(),
        changes.len() + 1
    );

    // No limit again; and a limit of none, or of too many, is no limit at all.
    w.store
        .set_policy(&dee, Policy::MaxDevices(None))
        .await
        .unwrap();
    assert_eq!(w.store.policies(&dee).await.unwrap().max_devices, None);
    for most in [0, 101] {
        let refused = w
            .store
            .set_policy(&dee, Policy::MaxDevices(Some(most)))
            .await;
        assert!(
            matches!(refused, Err(StoreError::PolicyRefused(_))),
            "{refused:?}"
        );
    }

    // A Member and an Auditor neither read nor change them.
    let cy = w.store.create_user(&w.ctx, "Cy").await.unwrap();
    let forbidden = |ctx: PermissionContext| {
        let store = w.store.clone();
        async move {
            matches!(
                store.policies(&ctx).await,
                Err(StoreError::Forbidden { .. })
            ) && matches!(
                store.set_policy(&ctx, Policy::SoftwareKeys(true)).await,
                Err(StoreError::Forbidden { .. })
            )
        }
    };
    assert!(forbidden(w.ctx_as(cy)).await);
    w.store
        .assign_org_role(&w.ctx, cy, OrgRole::Auditor)
        .await
        .unwrap();
    assert!(forbidden(w.ctx_as(cy)).await);
    assert!(!w.store.policies(&dee).await.unwrap().software_keys);
}

#[tokio::test]
async fn a_software_key_is_refused_once_the_org_does_not_allow_them() {
    let w = world().await;
    invited(&w, 1).await;
    w.store
        .set_policy(&w.ctx, Policy::SoftwareKeys(false))
        .await
        .unwrap();
    let refused = w
        .store
        .enrol(w.ctx.org(), &[1; 32], device("cli", KeyKind::Software, 7))
        .await;
    assert!(
        matches!(refused, Err(StoreError::EnrolmentRefused)),
        "{refused:?}"
    );
    assert_eq!(refusals(&w).await, 1);

    // The code was not used up: a device with its key in hardware enrols with it.
    w.store
        .enrol(
            w.ctx.org(),
            &[1; 32],
            device("Ben's Mac", KeyKind::Hardware, 8),
        )
        .await
        .unwrap();
    assert_eq!(refusals(&w).await, 1);
}

#[tokio::test]
async fn a_person_is_held_to_the_most_devices_the_org_allows() {
    let w = world().await;
    let ben = invited(&w, 1).await;
    let ben = w.ctx_as(ben);
    let laptop = w
        .store
        .enrol(
            w.ctx.org(),
            &[1; 32],
            device("Ben's Mac", KeyKind::Hardware, 7),
        )
        .await
        .unwrap();
    w.store
        .set_policy(&w.ctx, Policy::MaxDevices(Some(1)))
        .await
        .unwrap();

    // He has his one: a second is refused, and the code he offered still works.
    w.store
        .offer_device_code(&ben, laptop.id, &[2; 32])
        .await
        .unwrap();
    let refused = w
        .store
        .enrol(
            w.ctx.org(),
            &[2; 32],
            device("Ben's iPad", KeyKind::Hardware, 8),
        )
        .await;
    assert!(
        matches!(refused, Err(StoreError::EnrolmentRefused)),
        "{refused:?}"
    );
    assert_eq!(refusals(&w).await, 1);

    // With room for two, it enrols.
    w.store
        .set_policy(&w.ctx, Policy::MaxDevices(Some(2)))
        .await
        .unwrap();
    w.store
        .enrol(
            w.ctx.org(),
            &[2; 32],
            device("Ben's iPad", KeyKind::Hardware, 8),
        )
        .await
        .unwrap();

    // A revoked device is not one of his: with the laptop gone, a code an Admin issues
    // enrols another.
    w.store.revoke_device(&w.ctx, laptop.id).await.unwrap();
    w.store
        .issue_enrolment_code(&w.ctx, ben.actor(), &[3; 32])
        .await
        .unwrap();
    w.store
        .enrol(
            w.ctx.org(),
            &[3; 32],
            device("Ben's new Mac", KeyKind::Hardware, 9),
        )
        .await
        .unwrap();
}

async fn audited(w: &World, action: &str) -> usize {
    w.audit_actions(w.ctx.org())
        .await
        .iter()
        .filter(|a| *a == action)
        .count()
}

#[tokio::test]
async fn a_new_device_waits_for_approval_where_the_org_asks_for_it() {
    let w = world().await;
    let org = w.ctx.org();
    w.store
        .set_policy(&w.ctx, Policy::DeviceApproval(true))
        .await
        .unwrap();

    // Nobody who runs the org has a device yet, so nobody could approve: the Owner's own
    // first device needs only its code, or the org would be locked out of itself.
    w.store
        .issue_enrolment_code(&w.ctx, w.ctx.actor(), &[9; 32])
        .await
        .unwrap();
    let owners = w
        .store
        .enrol(org, &[9; 32], device("Ada's Mac", KeyKind::Hardware, 20))
        .await
        .unwrap();
    assert_eq!(owners.state, DeviceState::Active);

    // Ben's first device waits. It may not sign in, and he is still only invited.
    let ben = invited(&w, 1).await;
    let laptop = w
        .store
        .enrol(org, &[1; 32], device("Ben's Mac", KeyKind::Hardware, 7))
        .await
        .unwrap();
    assert_eq!(laptop.state, DeviceState::Pending);
    assert!(
        w.store
            .device_for_sign_in(org, laptop.id)
            .await
            .unwrap()
            .is_none()
    );
    let waiting = w
        .store
        .enrolled_device(org, laptop.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(waiting.state, DeviceState::Pending);
    let people = w.store.console_people(&w.ctx).await.unwrap();
    let listed = people.iter().find(|p| p.id == ben).unwrap();
    assert_eq!((listed.devices, listed.enrolled), (0, false));

    // Those who run the org are told, as from Ben; Ben is not, and nobody is told of a
    // device that does not wait.
    assert_eq!(
        w.store.notify_device_waiting(org, laptop.id).await.unwrap(),
        1
    );
    assert_eq!(
        w.store.notify_device_waiting(org, owners.id).await.unwrap(),
        0
    );
    let notices = |who: scribant_store::PermissionContext| {
        let store = w.store.clone();
        async move {
            let mut on_root = store.annotations(&who, w.root).await.unwrap();
            on_root.retain(|a| a.kind == scribant_model::builtin::notification());
            on_root
        }
    };
    let told = notices(w.ctx.clone()).await;
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].value["trigger"], "device_waiting");
    assert_eq!(told[0].value["actor"], ben.to_string());
    assert!(notices(w.ctx_as(ben)).await.is_empty());

    // Only an Owner or Admin approves; then it signs in, and approving again changes nothing.
    let ben = w.ctx_as(ben);
    assert!(matches!(
        w.store.approve_device(&ben, laptop.id).await,
        Err(StoreError::Forbidden { .. })
    ));
    w.store.approve_device(&w.ctx, laptop.id).await.unwrap();
    w.store.approve_device(&w.ctx, laptop.id).await.unwrap();
    assert!(
        w.store
            .device_for_sign_in(org, laptop.id)
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(audited(&w, "device_approved").await, 1);

    // The code he offers for his phone is not an approval, since he does not run the org:
    // the phone waits, and an Owner turns it down. That is not undone.
    w.store
        .offer_device_code(&ben, laptop.id, &[2; 32])
        .await
        .unwrap();
    let phone = w
        .store
        .enrol(org, &[2; 32], device("Ben's iPhone", KeyKind::Hardware, 8))
        .await
        .unwrap();
    assert_eq!(phone.state, DeviceState::Pending);
    w.store.revoke_device(&w.ctx, phone.id).await.unwrap();
    assert_eq!(audited(&w, "device_refused").await, 1);
    assert_eq!(
        w.store
            .enrolled_device(org, phone.id)
            .await
            .unwrap()
            .unwrap()
            .state,
        DeviceState::Revoked
    );
    assert!(matches!(
        w.store.approve_device(&w.ctx, phone.id).await,
        Err(StoreError::DeviceRefused)
    ));

    // A device that waits withdraws itself, once.
    w.store
        .offer_device_code(&ben, laptop.id, &[3; 32])
        .await
        .unwrap();
    let pad = w
        .store
        .enrol(org, &[3; 32], device("Ben's iPad", KeyKind::Hardware, 9))
        .await
        .unwrap();
    assert!(w.store.withdraw_device(org, pad.id).await.unwrap());
    assert!(!w.store.withdraw_device(org, pad.id).await.unwrap());
    assert!(!w.store.withdraw_device(org, laptop.id).await.unwrap());
    assert_eq!(audited(&w, "device_withdrawn").await, 1);
    assert!(
        w.store
            .device_for_sign_in(org, laptop.id)
            .await
            .unwrap()
            .is_some()
    );

    // A code an Owner offers from her own device, for another of hers, is her approval.
    w.store
        .offer_device_code(&w.ctx, owners.id, &[4; 32])
        .await
        .unwrap();
    let second = w
        .store
        .enrol(org, &[4; 32], device("Ada's iPhone", KeyKind::Hardware, 21))
        .await
        .unwrap();
    assert_eq!(second.state, DeviceState::Active);

    // With the policy off again, an invitation is enough.
    w.store
        .set_policy(&w.ctx, Policy::DeviceApproval(false))
        .await
        .unwrap();
    w.store.invite(&w.ctx, "Cy", &[5; 32]).await.unwrap();
    let cys = w
        .store
        .enrol(org, &[5; 32], device("Cy's Mac", KeyKind::Hardware, 10))
        .await
        .unwrap();
    assert_eq!(cys.state, DeviceState::Active);
}

/// Spec 5.11 and 10.2: a device that has not signed in for longer than the org lets one stay
/// away is revoked as it comes back, which makes it wipe itself; the directory tells every
/// device how long that is; and an org may say never.
#[tokio::test]
async fn a_device_away_longer_than_the_org_allows_is_revoked_as_it_comes_back() {
    use sqlx::Connection as _;

    let w = world().await;
    let org = w.ctx.org();
    // A new org's devices may stay away thirty days.
    assert_eq!(w.store.policies(&w.ctx).await.unwrap().wipe_days, Some(30));
    assert_eq!(w.store.directory(&w.ctx).await.unwrap().wipe_days, Some(30));
    assert_eq!(w.store.policies(&w.ctx).await.unwrap().trash_days, 30);

    invited(&w, 1).await;
    let laptop = w
        .store
        .enrol(org, &[1; 32], device("Ben's Mac", KeyKind::Hardware, 7))
        .await
        .unwrap()
        .id;
    w.store
        .signed_in(org, laptop, "acme.example")
        .await
        .unwrap();
    let mut admin = sqlx::PgConnection::connect(&w.admin_url).await.unwrap();
    let mut away = async |device: scribant_model::DeviceId, days: i32| {
        sqlx::query(
            "UPDATE devices SET last_seen_at = now() - make_interval(days => $2), \
               added_at = now() - make_interval(days => $2 + 1) WHERE id = $1",
        )
        .bind(device.as_uuid())
        .bind(days)
        .execute(&mut admin)
        .await
        .unwrap();
    };
    let signs_in = async |device| {
        w.store
            .device_for_sign_in(org, device)
            .await
            .unwrap()
            .is_some()
    };

    // Twenty-nine days away, it signs in; thirty-one, it is revoked for good.
    away(laptop, 29).await;
    assert!(signs_in(laptop).await);
    away(laptop, 31).await;
    assert!(!signs_in(laptop).await);
    away(laptop, 0).await;
    assert!(!signs_in(laptop).await);
    let state = w.store.enrolled_device(org, laptop).await.unwrap().unwrap();
    assert_eq!(state.state, DeviceState::Revoked);
    assert_eq!(audited(&w, "device_away_too_long").await, 1);
    assert_eq!(audited(&w, "device_revoked").await, 1);

    // Only 30, 60, 90 days or never. At sixty, a device away for forty-five signs in.
    assert!(matches!(
        w.store.set_policy(&w.ctx, Policy::WipeDays(Some(45))).await,
        Err(StoreError::PolicyRefused(_))
    ));
    w.store
        .set_policy(&w.ctx, Policy::WipeDays(Some(60)))
        .await
        .unwrap();
    assert_eq!(w.store.directory(&w.ctx).await.unwrap().wipe_days, Some(60));
    w.store
        .issue_enrolment_code(&w.ctx, w.ctx.actor(), &[2; 32])
        .await
        .unwrap();
    let phone = w
        .store
        .enrol(org, &[2; 32], device("Ada's iPhone", KeyKind::Hardware, 8))
        .await
        .unwrap()
        .id;
    away(phone, 45).await;
    assert!(signs_in(phone).await);

    // Never: a device away a year signs in.
    w.store
        .set_policy(&w.ctx, Policy::WipeDays(None))
        .await
        .unwrap();
    assert_eq!(w.store.directory(&w.ctx).await.unwrap().wipe_days, None);
    away(phone, 365).await;
    assert!(signs_in(phone).await);
    assert_eq!(audited(&w, "device_away_too_long").await, 1);
}
