//! A demo ends (decision 0198), with a real server: a device in one says when, and at that
//! time deletes what it holds of the org and says why, whether it is connected, offline, or
//! was closed and is opened again afterwards. An org that is no demo never ends.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    reason = "integration tests"
)]

mod common;

use std::time::Duration;

use common::client::{Device, enrol, eventually, live, status};
use common::{World, world, world_with};
use scribant_client_core::view::Change;
use scribant_server::config::DemoConfig;
use time::OffsetDateTime;

/// A demo that ends in `seconds`.
async fn demo(seconds: i64) -> (World, OffsetDateTime) {
    let ends_at = OffsetDateTime::now_utc() + time::Duration::seconds(seconds);
    let w = world_with(|config| config.demo = Some(DemoConfig { ends_at })).await;
    (w, ends_at)
}

fn ended(device: &Device) -> bool {
    device
        .changes
        .lock()
        .unwrap()
        .iter()
        .any(|c| matches!(c, Change::AccountRemoved { reason, .. } if reason == "demoEnded"))
}

#[tokio::test]
async fn a_connected_device_says_when_the_demo_ends_and_then_keeps_nothing() {
    let (w, ends_at) = demo(20).await;
    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, w.server.addr(), &w.ada_code, w.ada.actor()).await;
    live(&account).await;
    let said = eventually("the device to say when", || async {
        status(&account).await.ends_at
    })
    .await;
    let said =
        OffsetDateTime::parse(&said, &time::format_description::well_known::Rfc3339).unwrap();
    assert_eq!(said.unix_timestamp(), ends_at.unix_timestamp());
    assert!(!ended(&device));

    eventually("the demo to end", || async { ended(&device).then_some(()) }).await;
    assert!(OffsetDateTime::now_utc() >= ends_at);
    assert!(account.view().await.is_err());
    drop(account);
    drop(client);
    // Nothing of it is there when the app is opened again.
    assert!(device.start().accounts().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_demo_ends_on_a_device_that_is_offline_or_was_closed() {
    let (w, ends_at) = demo(20).await;
    let away = Device::new(&w);
    let away_client = away.start();
    let account = enrol(
        &w,
        &away_client,
        w.server.addr(),
        &w.ada_code,
        w.ada.actor(),
    )
    .await;
    live(&account).await;

    // A second person's device, whose app is closed before the end.
    let code = scribant_server::secrets::new_code().unwrap();
    let bob = w
        .store
        .invite(&w.ada, "Bob", &code.hash())
        .await
        .unwrap()
        .user;
    let closed = Device::new(&w);
    let client = closed.start();
    let bobs = enrol(&w, &client, w.server.addr(), &code, bob).await;
    live(&bobs).await;
    drop(bobs);
    drop(client);

    // The server is gone, as it is once a demo is over.
    w.server.stop().await;
    assert!(!ended(&away));
    eventually("the demo to end offline", || async {
        ended(&away).then_some(())
    })
    .await;
    assert!(OffsetDateTime::now_utc() >= ends_at);

    let client = closed.start();
    eventually("the closed app to notice", || async {
        ended(&closed).then_some(())
    })
    .await;
    assert!(client.accounts().await.unwrap().is_empty());
}

#[tokio::test]
async fn an_org_that_is_no_demo_names_no_end() {
    let w = world().await;
    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, w.server.addr(), &w.ada_code, w.ada.actor()).await;
    live(&account).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(status(&account).await.ends_at, None);
    assert!(!ended(&device));
}
