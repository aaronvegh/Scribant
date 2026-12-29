//! A code one of a person's devices offers for their next (spec 5.3, 10.3, decision 0136): no
//! Owner or Admin is needed, it works once and for ten minutes, it enrols a device for its own
//! user only, and it goes with the device that offered it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::sync::Arc;

use common::{CreateTestOrg as _, fresh_database};
use p256::ecdsa::SigningKey;
use scribant_model::{DeviceId, KeyKind, Platform, PrincipalId, PublicKey, SetClock};
use scribant_store::{
    DeviceState, NewEnrolment, OFFER_MINUTES, PermissionContext, Store, StoreError,
};
use time::Duration;
use time::macros::datetime;

fn key(seed: u8) -> PublicKey {
    let signing = SigningKey::from_slice(&[seed; 32]).unwrap();
    PublicKey::from_sec1(signing.verifying_key().to_sec1_point(false).as_bytes()).unwrap()
}

fn code(seed: u8) -> [u8; 32] {
    [seed; 32]
}

fn phone(seed: u8) -> NewEnrolment {
    NewEnrolment {
        name: "Ben's iPhone".into(),
        platform: Platform::Ios,
        key_kind: KeyKind::Hardware,
        public_key: key(seed),
    }
}

/// An org on a clock the test moves, with Ada its Owner, and Ben, a member, enrolled on his
/// laptop.
struct Org {
    store: Store,
    clock: Arc<SetClock>,
    ada: PermissionContext,
    ben: PermissionContext,
    laptop: DeviceId,
}

async fn org() -> Org {
    let (url, _) = fresh_database().await;
    let clock = Arc::new(SetClock::new(datetime!(2026-11-28 09:00 UTC)));
    let store = Store::connect(&url)
        .await
        .unwrap()
        .with_clock(Arc::clone(&clock) as Arc<dyn scribant_model::Clock>);
    let made = store
        .create_test_org("offers.example", "Acme", "Ada")
        .await
        .unwrap();
    let ada = PermissionContext::new(made.org, made.owner);
    let ben = store.invite(&ada, "Ben", &code(1)).await.unwrap().user;
    let laptop = store.enrol(made.org, &code(1), phone(7)).await.unwrap().id;
    let ben = PermissionContext::new(made.org, ben);
    Org {
        store,
        clock,
        ada,
        ben,
        laptop,
    }
}

impl Org {
    async fn enrols(
        &self,
        hash: &[u8; 32],
        seed: u8,
    ) -> Result<scribant_store::Device, StoreError> {
        self.store.enrol(self.ben.org(), hash, phone(seed)).await
    }
}

fn refused<T: std::fmt::Debug>(result: &Result<T, StoreError>) -> bool {
    matches!(result, Err(StoreError::EnrolmentRefused))
}

#[tokio::test]
async fn a_device_adds_another_for_its_user_without_an_admin_once() {
    let o = org().await;
    // Ben is a member, not an Owner or Admin, and offers the code himself.
    let offered = o
        .store
        .offer_device_code(&o.ben, o.laptop, &code(2))
        .await
        .unwrap();
    assert_eq!(offered.user, o.ben.actor());
    assert_eq!(
        offered.expires_at,
        datetime!(2026-11-28 09:00 UTC) + Duration::minutes(OFFER_MINUTES)
    );

    let added = o.enrols(&code(2), 8).await.unwrap();
    assert_eq!(added.user, o.ben.actor());
    assert_eq!(added.state, DeviceState::Active);
    let devices = o.store.devices(&o.ben, o.ben.actor()).await.unwrap();
    assert_eq!(devices.len(), 2);

    // Once only, whoever tries it next.
    assert!(refused(&o.enrols(&code(2), 9).await));
}

#[tokio::test]
async fn the_code_lasts_ten_minutes() {
    let o = org().await;
    o.store
        .offer_device_code(&o.ben, o.laptop, &code(2))
        .await
        .unwrap();
    o.clock.advance(Duration::minutes(OFFER_MINUTES));
    assert!(refused(&o.enrols(&code(2), 8).await));

    // A minute short of it, it works.
    o.store
        .offer_device_code(&o.ben, o.laptop, &code(3))
        .await
        .unwrap();
    o.clock.advance(Duration::minutes(OFFER_MINUTES - 1));
    assert!(o.enrols(&code(3), 8).await.is_ok());
}

#[tokio::test]
async fn a_code_enrols_only_for_the_user_who_offered_it() {
    let o = org().await;
    let ada = o.ada.actor();
    // Ada cannot offer a code from Ben's laptop: it is not hers, so it is not found.
    assert!(matches!(
        o.store.offer_device_code(&o.ada, o.laptop, &code(2)).await,
        Err(StoreError::DeviceNotFound(_))
    ));
    // Ben's code makes a device of Ben's, even in Ada's hands; she gains nothing by it.
    o.store
        .offer_device_code(&o.ben, o.laptop, &code(3))
        .await
        .unwrap();
    let added = o.enrols(&code(3), 8).await.unwrap();
    assert_eq!(added.user, o.ben.actor());
    assert_ne!(added.user, ada);
    let adas: Vec<PrincipalId> = o
        .store
        .devices(&o.ada, ada)
        .await
        .unwrap()
        .iter()
        .map(|d| d.user)
        .collect();
    assert!(adas.iter().all(|u| *u == ada));
}

#[tokio::test]
async fn revoking_the_device_that_offered_it_withdraws_the_code() {
    let o = org().await;
    o.store
        .offer_device_code(&o.ben, o.laptop, &code(2))
        .await
        .unwrap();
    o.store.revoke_device(&o.ben, o.laptop).await.unwrap();
    assert!(refused(&o.enrols(&code(2), 8).await));
    // And a revoked device offers no more.
    assert!(matches!(
        o.store.offer_device_code(&o.ben, o.laptop, &code(3)).await,
        Err(StoreError::DeviceNotFound(_))
    ));
}

#[tokio::test]
async fn a_new_offer_withdraws_the_last_and_a_disabled_user_offers_none() {
    let o = org().await;
    o.store
        .offer_device_code(&o.ben, o.laptop, &code(2))
        .await
        .unwrap();
    o.store
        .offer_device_code(&o.ben, o.laptop, &code(3))
        .await
        .unwrap();
    assert!(refused(&o.enrols(&code(2), 8).await));
    assert!(o.enrols(&code(3), 8).await.is_ok());

    o.store
        .set_user_active(&o.ada, o.ben.actor(), false)
        .await
        .unwrap();
    assert!(
        o.store
            .offer_device_code(&o.ben, o.laptop, &code(4))
            .await
            .is_err()
    );
}
