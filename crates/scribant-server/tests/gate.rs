//! Only enrolled, active devices sign in (spec 2.4, 5.3), and a hostile client can end only its
//! own connection (decision 0003).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    reason = "integration tests"
)]

mod common;

use std::time::Duration;

use common::{Mode, World, key, objects, world, world_with};
use futures::StreamExt;
use scribant_model::DeviceId;
use tokio::task::LocalSet;
use tokio_tungstenite::tungstenite::Message;

async fn local<F: Future<Output = ()>>(f: F) {
    LocalSet::new().run_until(f).await;
}

fn refused(result: Result<impl Sized, capnp::Error>) {
    let Err(error) = result else {
        panic!("signed in");
    };
    assert!(error.to_string().contains("refused"), "{error}");
}

async fn only_the_right_key_signs_in(w: World) {
    let c = w.connect().await;
    // Another key, an unknown device, and a disabled user are all refused alike.
    refused(c.sign_in_with(w.ben_device, &key(9), None).await);
    refused(c.sign_in_with(DeviceId::generate(), &w.ben_key, None).await);
    let c = w.connect().await;
    assert!(c.sign_in_with(w.ben_device, &w.ben_key, None).await.is_ok());
    // Once signed in, the gate takes no second sign-in.
    refused(c.sign_in_with(w.ben_device, &w.ben_key, None).await);

    let c = w.connect().await;
    w.store
        .set_user_active(&w.ada, w.ben.actor(), false)
        .await
        .unwrap();
    refused(c.sign_in_with(w.ben_device, &w.ben_key, None).await);
}

#[tokio::test]
async fn only_the_right_key_signs_in_over_tls() {
    local(only_the_right_key_signs_in(world(Mode::Tls).await)).await;
}

#[tokio::test]
async fn only_the_right_key_signs_in_behind_a_proxy() {
    local(only_the_right_key_signs_in(world(Mode::Proxy).await)).await;
}

#[tokio::test]
async fn a_signature_is_bound_to_its_connection() {
    let w = world(Mode::Tls).await;
    local(async {
        let c = w.connect().await;
        // Signed as if behind a proxy: no exporter.
        refused(c.sign_in_with(w.ben_device, &w.ben_key, Some(&[])).await);
        // Signed with another connection's exporter, as a relay would have to.
        let other = w.connect().await;
        let theirs = other.exporter.unwrap();
        refused(
            c.sign_in_with(w.ben_device, &w.ben_key, Some(&theirs))
                .await,
        );
    })
    .await;
}

#[tokio::test]
async fn a_nonce_is_used_once() {
    let w = world(Mode::Proxy).await;
    local(async {
        let c = w.connect().await;
        // Without a challenge there is nothing to sign.
        let mut request = c.gate.authenticate_request();
        request
            .get()
            .set_device_id(w.ben_device.as_uuid().as_bytes());
        refused(request.send().promise.await);
        // A challenge answered wrongly is spent: answering it rightly afterwards fails.
        let nonce = c.challenge().await.unwrap();
        let message = scribant_proto::signin::sign_in_message(c.org, w.ben_device, &nonce, &[]);
        let good: p256::ecdsa::Signature =
            p256::ecdsa::signature::Signer::sign(&w.ben_key, &message);
        for signature in [&b"not a signature"[..], good.to_der().as_bytes()] {
            let mut request = c.gate.authenticate_request();
            request
                .get()
                .set_device_id(w.ben_device.as_uuid().as_bytes());
            request.get().set_signature(signature);
            refused(request.send().promise.await);
        }
    })
    .await;
}

#[tokio::test]
async fn repeated_failures_close_the_connection() {
    let w = world(Mode::Proxy).await;
    local(async {
        let mut c = w.connect().await;
        for _ in 0..3 {
            let _ = c.sign_in_with(w.ben_device, &key(9), None).await;
        }
        assert!(
            common::wait_closed(&mut c.closed).await,
            "the connection stayed open"
        );
    })
    .await;
}

#[tokio::test]
async fn an_unknown_host_is_not_served() {
    let w = world(Mode::Proxy).await;
    let error = w.socket("nowhere.example").await.err().unwrap();
    assert!(error.contains("404"), "{error}");
}

#[tokio::test]
async fn hostile_frames_end_only_their_own_connection() {
    let w = world(Mode::Proxy).await;
    local(async {
        let hostile = [
            Message::Binary(vec![0xff; 64].into()),
            Message::Binary(Vec::new().into()),
            Message::Text("hello".into()),
            Message::Binary(vec![0; (1 << 20) + 1].into()),
        ];
        for frame in hostile {
            let (socket, _) = w.socket(&w.host).await.unwrap();
            socket.sink.unbounded_send(frame).unwrap();
            assert!(
                socket.closed().await,
                "the server kept a hostile connection"
            );
        }
        // The server still serves everyone else.
        let c = w.connect().await;
        let session = c.sign_in(&w).await;
        let mut get = objects(&session).await.get_request();
        get.get().set_id(w.space.as_uuid().as_bytes());
        assert!(get.send().promise.await.is_ok());
    })
    .await;
}

#[tokio::test]
async fn a_session_has_a_limit_on_calls_in_flight() {
    let w = world_with(Mode::Proxy, |c| c.max_calls_in_flight = 2).await;
    local(async {
        let c = w.connect().await;
        let session = c.sign_in(&w).await;
        let objects = objects(&session).await;
        let calls: Vec<_> = (0..20)
            .map(|_| {
                let mut get = objects.get_request();
                get.get().set_id(w.space.as_uuid().as_bytes());
                get.send().promise
            })
            .collect();
        let results = futures::future::join_all(calls).await;
        let overloaded = results
            .iter()
            .filter(|r| matches!(r, Err(e) if e.kind == capnp::ErrorKind::Overloaded))
            .count();
        assert!(overloaded > 0, "no call was refused");
        assert!(overloaded < 20, "every call was refused");
        // Once those are done, calls go through again.
        let mut get = objects.get_request();
        get.get().set_id(w.space.as_uuid().as_bytes());
        assert!(get.send().promise.await.is_ok());
    })
    .await;
}

#[tokio::test]
async fn the_server_pings() {
    let w = world_with(Mode::Proxy, |c| c.ping_interval_secs = 5).await;
    let (mut socket, _) = w.socket(&w.host).await.unwrap();
    let ping = tokio::time::timeout(Duration::from_secs(8), async {
        while let Some(m) = socket.stream.next().await {
            if matches!(m, Message::Ping(_)) {
                return;
            }
        }
    })
    .await;
    assert!(ping.is_ok(), "no ping");
}
