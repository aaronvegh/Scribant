//! Phase 1 step 3: annotations on two users' devices (spec 8.1, decision 0028).
//!
//! Shared annotations reach everyone who can view the object, live; private ones reach only
//! their holder's devices. Annotations follow access: an object that appears on a device
//! brings the annotations on it the user may see, and one that vanishes takes them with it.
//! Changes made offline show at once, marked pending, and are sent on reconnect.
//!
//! The property tests in `scribant-events` cover every interleaving at the delivery layer; this
//! test runs the whole path, through the protocol and each device's local store.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::client::{Device, enrol, eventually, live, offline, settled, undone};
use common::proxy::Proxy;
use common::world;
use scribant_client_core::Account;
use scribant_client_core::view::{AnnotationView, Refusal};
use scribant_model::PrincipalId;
use serde_json::json;

const KINDS: &str = r#"
[annotation."test.reaction"]
shared = true
keyed = true

[annotation."test.saved"]
shared = false

[annotation."test.pin"]
shared = true
per = "object"
verb = "edit"
on = ["coldline.space"]
"#;

/// What `account` shows on `object`, less notifications, which have their own test.
async fn shown(account: &Account, object: &str) -> Vec<AnnotationView> {
    account
        .annotations(object)
        .await
        .unwrap()
        .into_iter()
        .filter(|a| a.kind != "coldline.notification")
        .collect()
}

/// What `account` shows on `object`, as (kind, holder, key), once nothing is pending.
async fn settled_on(account: &Account, object: &str) -> Vec<(String, Option<String>, String)> {
    shown(account, object)
        .await
        .iter()
        .filter(|a| !a.pending)
        .map(|a| (a.kind.clone(), a.holder.clone(), a.key.clone()))
        .collect()
}

fn entry(kind: &str, holder: Option<PrincipalId>, key: &str) -> (String, Option<String>, String) {
    (kind.into(), holder.map(|h| h.to_string()), key.into())
}

#[tokio::test]
async fn private_annotations_stay_private_and_shared_ones_follow_access() {
    let w = world().await;
    w.store
        .register_types(&w.ada, &"test".parse().unwrap(), KINDS)
        .await
        .unwrap();
    let ada_id = w.ada.actor();
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob_id: PrincipalId = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user;

    let server = w.endpoint.connect_to.unwrap();
    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let ada = enrol(&w, &ada_client, server, &w.ada_code, ada_id).await;
    let bob_route = Proxy::start(server).await;
    let bob_device = Device::new(&w);
    let bob_client = bob_device.start();
    let bob = enrol(&w, &bob_client, bob_route.addr(), &bob_code, bob_id).await;
    live(&ada).await;
    live(&bob).await;

    // Ada shares Engineering with Bob, who may comment; Personnel is restricted.
    let engineering = ada.create_space("Engineering", None, false).await.unwrap();
    ada.grant(&engineering, &bob_id.to_string(), "coldline.commenter")
        .await
        .unwrap();
    let personnel = ada.create_space("Personnel", None, true).await.unwrap();
    settled(&ada).await;
    eventually("Engineering to reach Bob", || async {
        bob.object(&engineering).await.unwrap().map(|_| ())
    })
    .await;

    // Bob reacts and saves: both show at once on his device, pending.
    bob.annotate(&engineering, "test.reaction", "+1", json!({}))
        .await
        .unwrap();
    bob.annotate(&engineering, "test.saved", "", json!({}))
        .await
        .unwrap();
    let pending = shown(&bob, &engineering).await;
    assert_eq!(pending.len(), 2);
    assert!(pending.iter().all(|a| a.pending));
    settled(&bob).await;
    assert_eq!(
        settled_on(&bob, &engineering).await,
        vec![
            entry("test.reaction", Some(bob_id), "+1"),
            entry("test.saved", Some(bob_id), ""),
        ]
    );

    // Ada saves it too and pins it. Each sees the shared ones; neither sees the other's
    // saved item.
    ada.annotate(&engineering, "test.saved", "", json!({}))
        .await
        .unwrap();
    ada.annotate(&engineering, "test.pin", "", json!({}))
        .await
        .unwrap();
    settled(&ada).await;
    let ada_sees = vec![
        entry("test.pin", None, ""),
        entry("test.reaction", Some(bob_id), "+1"),
        entry("test.saved", Some(ada_id), ""),
    ];
    eventually("Ada to see Bob's reaction", || async {
        (settled_on(&ada, &engineering).await == ada_sees).then_some(())
    })
    .await;
    let bob_sees = vec![
        entry("test.pin", None, ""),
        entry("test.reaction", Some(bob_id), "+1"),
        entry("test.saved", Some(bob_id), ""),
    ];
    eventually("Bob to see the pin", || async {
        (settled_on(&bob, &engineering).await == bob_sees).then_some(())
    })
    .await;

    // Bob may not pin: that needs `edit`. The unpin is undone, and nothing changes.
    bob.clear_annotation(&engineering, "test.pin", "", None)
        .await
        .unwrap();
    assert!(matches!(
        undone(&bob, &engineering).await,
        Refusal::Denied { .. }
    ));
    assert_eq!(settled_on(&bob, &engineering).await, bob_sees);
    assert!(bob.outbox().await.unwrap().is_empty());

    // Bob takes his reaction back, offline: it goes at once, and reaches Ada on reconnect.
    bob_route.cut();
    offline(&bob).await;
    bob.clear_annotation(&engineering, "test.reaction", "+1", None)
        .await
        .unwrap();
    assert!(
        shown(&bob, &engineering)
            .await
            .iter()
            .all(|a| a.kind != "test.reaction")
    );
    bob_route.restore();
    bob.reconnect();
    settled(&bob).await;
    eventually("Bob's reaction to leave Ada's device", || async {
        (settled_on(&ada, &engineering).await
            == vec![
                entry("test.pin", None, ""),
                entry("test.saved", Some(ada_id), ""),
            ])
        .then_some(())
    })
    .await;

    // Ada reacts on Personnel and saves it, before Bob can see it.
    ada.annotate(&personnel, "test.reaction", "eyes", json!({}))
        .await
        .unwrap();
    ada.annotate(&personnel, "test.saved", "", json!({}))
        .await
        .unwrap();
    settled(&ada).await;

    // A grant brings Personnel to Bob's device with the reaction, and not Ada's saved item.
    ada.grant(&personnel, &bob_id.to_string(), "coldline.viewer")
        .await
        .unwrap();
    settled(&ada).await;
    eventually("Personnel and its reaction to reach Bob", || async {
        (settled_on(&bob, &personnel).await == vec![entry("test.reaction", Some(ada_id), "eyes")])
            .then_some(())
    })
    .await;

    // A viewer may save it, privately, but not react.
    bob.annotate(&personnel, "test.saved", "", json!({}))
        .await
        .unwrap();
    bob.annotate(&personnel, "test.reaction", "+1", json!({}))
        .await
        .unwrap();
    assert!(matches!(
        undone(&bob, &personnel).await,
        Refusal::Denied { .. }
    ));
    eventually("Bob's save to settle", || async {
        (settled_on(&bob, &personnel).await
            == vec![
                entry("test.reaction", Some(ada_id), "eyes"),
                entry("test.saved", Some(bob_id), ""),
            ])
        .then_some(())
    })
    .await;

    // Removing the grant takes Personnel and its annotations off Bob's device.
    let grants = ada.grants(&personnel).await.unwrap();
    let bobs = grants
        .iter()
        .find(|g| g.principal == bob_id.to_string())
        .unwrap();
    ada.revoke(&personnel, &bobs.id).await.unwrap();
    settled(&ada).await;
    eventually("Personnel to vanish for Bob", || async {
        bob.object(&personnel)
            .await
            .unwrap()
            .is_none()
            .then_some(())
    })
    .await;
    assert!(settled_on(&bob, &personnel).await.is_empty());

    // Ada's view never held Bob's saved items, and still has her own.
    assert_eq!(
        settled_on(&ada, &personnel).await,
        vec![
            entry("test.reaction", Some(ada_id), "eyes"),
            entry("test.saved", Some(ada_id), ""),
        ]
    );
}
