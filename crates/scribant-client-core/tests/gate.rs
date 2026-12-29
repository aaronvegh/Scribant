//! Phase 0 step 8, the gate scenario: two devices, two users and a restricted container. One
//! user sees the container and the other does not; a grant makes it appear on the other's
//! device, and removing the grant makes it vanish there, live (spec 4.10, 5.6, decision 0018).
//!
//! Each device is a client run as the app runs it, with its own data folder and keystore,
//! against one real server and PostgreSQL (see `common`). The same scenario is checked by hand
//! on two Macs with the signed app before a release (decision 0018).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    reason = "integration tests"
)]

mod common;

use common::client::{Device, enrol, eventually, live, names, open, settled, sorted, status};
use common::proxy::Proxy;
use common::world;
use scribant_client_core::Account;
use scribant_model::{ObjectId, PrincipalId};
use scribant_store::PermissionContext;

/// Whether `account` has `object` on its device.
async fn holds(account: &Account, object: &str) -> bool {
    account.object(object).await.unwrap().is_some()
}

#[tokio::test]
async fn a_restricted_container_is_seen_only_through_a_grant_live() {
    let w = world().await;

    // Ada, the Owner, invites Bob.
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob: PrincipalId = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user;
    let bob_on_server = PermissionContext::new(w.ada.org(), bob);

    // Each enrols a device of their own.
    let server = w.endpoint.connect_to.unwrap();
    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let ada = enrol(&w, &ada_client, server, &w.ada_code, w.ada.actor()).await;
    // Bob's device reaches the server through a proxy that counts its connections, to show
    // that what follows arrives live, not by reconnecting and syncing again.
    let bob_route = Proxy::start(server).await;
    let bob_device = Device::new(&w);
    let bob_client = bob_device.start();
    let bob_account = enrol(&w, &bob_client, bob_route.addr(), &bob_code, bob).await;
    live(&ada).await;
    live(&bob_account).await;
    let bob_connections = bob_route.connections();

    // Ada makes a space she shares with Bob, and a restricted one she does not. Everyone also
    // sees Acme, the org's open home space, which the server made at start (decision 0061).
    let engineering = ada.create_space("Engineering", None, false).await.unwrap();
    ada.grant(&engineering, &bob.to_string(), "coldline.viewer")
        .await
        .unwrap();
    let personnel = ada.create_space("Personnel", None, true).await.unwrap();
    settled(&ada).await;
    // The device keeps a space once it is opened (decision 0184).
    open(&ada, personnel.parse().unwrap()).await;
    let shown = ada.object(&personnel).await.unwrap().unwrap();
    assert!(!shown.inherits);
    assert_eq!(
        names(&ada, w.root).await,
        sorted(&["Acme", "Engineering", "Personnel"])
    );

    // Bob sees the shared space, and not the restricted one, once his device has caught up
    // with everything Ada did.
    let ada_cursor = status(&ada).await.cursor;
    eventually("Bob to catch up", || async {
        let view = status(&bob_account).await;
        (view.cursor >= ada_cursor
            && names(&bob_account, w.root).await == sorted(&["Acme", "Engineering"]))
        .then_some(())
    })
    .await;
    assert!(!holds(&bob_account, &personnel).await);
    let personnel_id: ObjectId = personnel.parse().unwrap();
    assert!(w.store.get(&bob_on_server, personnel_id).await.is_err());

    // A grant makes it appear on Bob's device.
    ada.grant(&personnel, &bob.to_string(), "coldline.viewer")
        .await
        .unwrap();
    settled(&ada).await;
    eventually("Personnel to appear for Bob", || async {
        (names(&bob_account, w.root).await == sorted(&["Acme", "Engineering", "Personnel"]))
            .then_some(())
    })
    .await;
    open(&bob_account, personnel_id).await;
    assert!(holds(&bob_account, &personnel).await);

    // Ada finds the grant and removes it: Personnel vanishes from Bob's device, live, and is
    // deleted there (spec 5.11); Engineering stays.
    let grants = ada.grants(&personnel).await.unwrap();
    let bobs = grants
        .iter()
        .find(|g| g.principal == bob.to_string() && g.role == "coldline.viewer")
        .expect("Bob's grant on Personnel");
    assert_eq!(bobs.granted_by, w.ada.actor().to_string());
    ada.revoke(&personnel, &bobs.id).await.unwrap();
    settled(&ada).await;
    eventually("Personnel to vanish for Bob", || async {
        (names(&bob_account, w.root).await == sorted(&["Acme", "Engineering"])
            && !holds(&bob_account, &personnel).await)
            .then_some(())
    })
    .await;
    assert!(
        ada.grants(&personnel)
            .await
            .unwrap()
            .iter()
            .all(|g| g.principal != bob.to_string())
    );

    // Bob's device saw all of it over the connection it already had; Ada still has both
    // spaces.
    live(&ada).await;
    live(&bob_account).await;
    assert_eq!(bob_route.connections(), bob_connections);
    assert_eq!(
        names(&ada, w.root).await,
        sorted(&["Acme", "Engineering", "Personnel"])
    );
}
