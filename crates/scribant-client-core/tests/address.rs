//! An org moves to a new address (decision 0199), with a real server: a device in it follows by
//! itself, once the server there has proved that it holds the org's key, and stays where it is
//! while it has not.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    reason = "integration tests"
)]

mod common;

use std::time::Duration;

use common::client::{Device, enrol, eventually, live, status};
use common::{World, world};
use scribant_client_core::push::PushAccounts as _;

/// Gives the server a certificate for `names`, signed by itself, for when it next starts.
fn certificate(w: &World, names: &[&str]) -> Vec<u8> {
    let names: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
    let made = rcgen::generate_simple_self_signed(names).unwrap();
    std::fs::write(w.dir.join("cert.pem"), made.cert.pem()).unwrap();
    std::fs::write(w.dir.join("key.pem"), made.signing_key.serialize_pem()).unwrap();
    made.cert.der().to_vec()
}

async fn devices_at(w: &World, host: &str) -> u64 {
    let hosts = w.store.org_hosts(w.ada.org()).await.unwrap();
    hosts.iter().find(|h| h.host == host).unwrap().devices
}

#[tokio::test]
async fn a_connected_device_follows_its_org_to_a_new_address() {
    let mut w = world().await;
    let old = w.endpoint.host.clone();
    let new = format!("new.{old}");
    let root = certificate(&w, &[&old, &new]);
    let addr = w.restart().await;
    w.endpoint.extra_roots = vec![root];
    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, addr, &w.ada_code, w.ada.actor()).await;
    live(&account).await;
    assert_eq!(status(&account).await.host, old);

    assert!(w.store.move_org(w.ada.org(), &new).await.unwrap());
    eventually("the device to move", || async {
        (status(&account).await.host == new).then_some(())
    })
    .await;
    live(&account).await;
    // The phone's extension signs in at the new address too.
    let id = status(&account).await.device.parse().unwrap();
    let kept = device
        .push
        .get(scribant_model::DeviceId::from_uuid(id))
        .unwrap()
        .unwrap();
    assert_eq!(kept.record.host, new);
    eventually("the server to see it there", || async {
        (devices_at(&w, &new).await == 1).then_some(())
    })
    .await;

    // The old address can go, and the device, opened again, is still at home.
    w.store
        .remove_org_host(w.ada.org(), &old, false)
        .await
        .unwrap();
    let id = status(&account).await.id;
    drop(account);
    drop(client);
    let client = device.start();
    let account = client.account(&id).unwrap();
    live(&account).await;
}

#[tokio::test]
async fn a_device_stays_while_the_new_address_cannot_be_trusted() {
    let w = world().await;
    let old = w.endpoint.host.clone();
    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, w.server.addr(), &w.ada_code, w.ada.actor()).await;
    live(&account).await;

    // The server's certificate does not name the new address.
    let new = format!("new.{old}");
    assert!(w.store.move_org(w.ada.org(), &new).await.unwrap());
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(status(&account).await.host, old);
    live(&account).await;
    assert_eq!(devices_at(&w, &old).await, 1);
}
