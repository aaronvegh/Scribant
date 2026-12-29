//! A device joining an org that approves each new device (spec 5.3, 10.2), with a real server:
//!
//! - It waits, holding nothing, and says so from the moment it has enrolled; once an Owner or
//!   Admin approves it, it signs in by itself and catches up.
//! - Turned down, it wipes itself and says why.
//! - It takes its own request back, which removes it from the org's devices.
//! - A device revoked while it was away is told so when it comes back, and wipes.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::client::{Device, enrol, eventually, live, status};
use common::world;
use scribant_client_core::view::{Change, ConnectionView};
use scribant_model::PrincipalId;
use scribant_store::{DeviceState, Policy};

/// Someone invited, with the code to join with.
async fn invited(w: &common::World, name: &str) -> (PrincipalId, scribant_model::EnrolmentCode) {
    let code = scribant_server::secrets::new_code().unwrap();
    let user = w
        .store
        .invite(&w.ada, name, &code.hash())
        .await
        .unwrap()
        .user;
    (user, code)
}

fn removed_because(device: &Device, why: &str) -> bool {
    device
        .changes
        .lock()
        .unwrap()
        .iter()
        .any(|c| matches!(c, Change::AccountRemoved { reason, .. } if reason == why))
}

#[tokio::test]
async fn a_device_waits_until_it_is_approved_then_signs_in_by_itself() {
    let w = world().await;
    // Ada has a device, so there is someone to approve the next.
    let adas = Device::new(&w);
    let ada_client = adas.start();
    let ada = enrol(&w, &ada_client, w.server.addr(), &w.ada_code, w.ada.actor()).await;
    live(&ada).await;
    w.store
        .set_policy(&w.ada, Policy::DeviceApproval(true))
        .await
        .unwrap();

    let (bob, code) = invited(&w, "Bob").await;
    let bobs = Device::new(&w);
    let client = bobs.start();
    let account = enrol(&w, &client, w.server.addr(), &code, bob).await;
    // It says it waits at once, and goes on saying so.
    assert_eq!(
        status(&account).await.connection,
        ConnectionView::WaitingForApproval
    );
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let view = status(&account).await;
    assert_eq!(view.connection, ConnectionView::WaitingForApproval);
    assert_eq!(view.cursor, 0);

    // Still waiting after the app is closed and opened again.
    drop(account);
    drop(client);
    let client = bobs.start();
    let account = client.account(&view.id).unwrap();
    assert_eq!(
        status(&account).await.connection,
        ConnectionView::WaitingForApproval
    );

    // Ada approves it from her own device; it signs in with nobody touching it.
    let waiting = w.store.devices(&w.ada, bob).await.unwrap();
    assert_eq!(waiting[0].state, DeviceState::Pending);
    ada.approve_device(&waiting[0].id.to_string())
        .await
        .unwrap();
    live(&account).await;
    assert!(account.directory().await.unwrap().is_some());
    // And stays approved the next time it is opened.
    drop(account);
    drop(client);
    let client = bobs.start();
    live(&client.account(&view.id).unwrap()).await;
}

#[tokio::test]
async fn a_device_turned_down_or_withdrawn_keeps_nothing() {
    let w = world().await;
    let adas = Device::new(&w);
    let ada_client = adas.start();
    let ada = enrol(&w, &ada_client, w.server.addr(), &w.ada_code, w.ada.actor()).await;
    live(&ada).await;
    w.store
        .set_policy(&w.ada, Policy::DeviceApproval(true))
        .await
        .unwrap();

    // Turned down: the device wipes itself and says it was not approved.
    let (bob, code) = invited(&w, "Bob").await;
    let bobs = Device::new(&w);
    let client = bobs.start();
    let account = enrol(&w, &client, w.server.addr(), &code, bob).await;
    let view = status(&account).await;
    let folder = bobs.data_dir.join("accounts").join(&view.id);
    assert!(folder.exists());
    let waiting = w.store.devices(&w.ada, bob).await.unwrap();
    ada.revoke_device(&waiting[0].id.to_string()).await.unwrap();
    account.reconnect();
    eventually("the account to be wiped", || async {
        client.accounts().await.unwrap().is_empty().then_some(())
    })
    .await;
    assert!(removed_because(&bobs, "turnedDown"));
    assert!(!folder.exists());

    // Withdrawn: the person takes the request back, and the org no longer lists the device
    // as waiting. A device that is not waiting has nothing to take back.
    let (cy, code) = invited(&w, "Cy").await;
    let cys = Device::new(&w);
    let client = cys.start();
    let account = enrol(&w, &client, w.server.addr(), &code, cy).await;
    let view = status(&account).await;
    drop(account);
    client.withdraw_request(&view.id).await.unwrap();
    assert!(client.accounts().await.unwrap().is_empty());
    assert!(removed_because(&cys, "withdrawn"));
    let devices = w.store.devices(&w.ada, cy).await.unwrap();
    assert_eq!(devices[0].state, DeviceState::Revoked);
    let ada_view = status(&ada).await;
    assert!(ada_client.withdraw_request(&ada_view.id).await.is_err());
    live(&ada).await;
}

#[tokio::test]
async fn a_device_revoked_while_it_was_away_wipes_when_it_comes_back() {
    let w = world().await;
    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, w.server.addr(), &w.ada_code, w.ada.actor()).await;
    let view = live(&account).await;
    drop(account);
    drop(client);

    // Revoked with the app closed. Ada keeps her place through a second device's code, so
    // the org still has an Owner who can act.
    let devices = w.store.devices(&w.ada, w.ada.actor()).await.unwrap();
    w.store.revoke_device(&w.ada, devices[0].id).await.unwrap();

    let client = device.start();
    eventually("the account to be wiped", || async {
        client.accounts().await.unwrap().is_empty().then_some(())
    })
    .await;
    assert!(removed_because(&device, "revoked"));
    assert!(!device.data_dir.join("accounts").join(&view.id).exists());
}
