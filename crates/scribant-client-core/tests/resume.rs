//! Phase 3 step 3: the app comes back from the background (spec 5.13, decision 0006).
//!
//! iOS suspends an app that is not in front, and closes its sockets without telling it. When
//! the app runs again its connection looks open and is dead. The client must find that out at
//! once and connect again, not wait for a message that will never come.
//!
//! As everywhere, the server is the real one over a real `PostgreSQL` (CLAUDE.md), and the
//! network is cut by a proxy between the two.

#![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

mod common;

use std::time::Duration;

use common::client::{Device, enrol, eventually, live, settled, status};
use common::proxy::Proxy;
use common::world;
use scribant_client_core::view::ConnectionView;

#[tokio::test]
async fn a_connection_that_died_unseen_is_found_when_the_app_comes_back() {
    let w = world().await;
    let proxy = Proxy::start(w.server.addr()).await;
    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, proxy.addr(), &w.ada_code, w.ada.actor()).await;
    live(&account).await;
    let before = proxy.connections();

    // The app is suspended: its connection dies, and nothing says so.
    proxy.stall();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(status(&account).await.connection, ConnectionView::Live);
    assert_eq!(proxy.connections(), before);

    // The app comes back. It asks the server something, hears nothing, gives the connection
    // up and makes another.
    let started = tokio::time::Instant::now();
    client.resumed();
    eventually("a new connection", || async {
        (proxy.connections() > before).then_some(())
    })
    .await;
    // Within the time it gives the server to answer, and the first, short, wait to try again.
    assert!(
        started.elapsed() < Duration::from_secs(8),
        "{:?}",
        started.elapsed()
    );
    live(&account).await;

    // Nothing was missed, and work goes on: a change made now reaches the server.
    account
        .create_space("After the train", None, false)
        .await
        .unwrap();
    settled(&account).await;
}

#[tokio::test]
async fn coming_back_to_a_working_connection_keeps_it() {
    let w = world().await;
    let proxy = Proxy::start(w.server.addr()).await;
    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, proxy.addr(), &w.ada_code, w.ada.actor()).await;
    live(&account).await;
    let before = proxy.connections();

    // A glance at Control Centre, say: the server answers, and nothing changes.
    client.resumed();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(status(&account).await.connection, ConnectionView::Live);
    assert_eq!(proxy.connections(), before);
}

#[tokio::test]
async fn coming_back_cuts_short_the_wait_to_try_again() {
    let w = world().await;
    let proxy = Proxy::start(w.server.addr()).await;
    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, proxy.addr(), &w.ada_code, w.ada.actor()).await;
    live(&account).await;

    // Long enough offline that the waits between tries have grown.
    proxy.cut();
    eventually("a long wait to try again", || async {
        matches!(
            status(&account).await.connection,
            ConnectionView::Offline { retry_in_seconds, .. } if retry_in_seconds >= 4
        )
        .then_some(())
    })
    .await;

    proxy.restore();
    let started = tokio::time::Instant::now();
    client.resumed();
    live(&account).await;
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
}
