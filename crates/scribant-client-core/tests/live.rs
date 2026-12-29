//! Phase 1 step 12: live queries update under sync (spec 9.2).
//!
//! The client runs as the app runs it, against a real server and a real PostgreSQL in Docker.
//! A live query on a space the device keeps shows a change made on this device at once, as pending, then
//! final; shows a change made elsewhere when sync delivers it; sends nothing when nothing it
//! shows has changed; and stops when unwatched.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use std::time::Duration;

use common::client::{Device, enrol, eventually, live, open, server_space, settled};
use common::world;
use scribant_client_core::live::{LiveQuery, LiveResult, MAX_WATCHES};
use scribant_client_core::view::{Change, ObjectView};
use scribant_model::{ObjectId, builtin};
use scribant_store::NewObject;
use serde_json::json;

/// The names in a children result, sorted, and whether any is pending.
fn names(objects: &[ObjectView]) -> (Vec<String>, bool) {
    let mut names: Vec<String> = objects
        .iter()
        .map(|o| o.body["name"].as_str().unwrap_or_default().to_owned())
        .collect();
    names.sort();
    (names, objects.iter().any(|o| o.pending))
}

/// The live results delivered so far for `watch`.
fn delivered(device: &Device, watch: &str) -> Vec<LiveResult> {
    device
        .changes
        .lock()
        .unwrap()
        .iter()
        .filter_map(|c| match c {
            Change::Live {
                watch: w, result, ..
            } if w == watch => Some(result.clone()),
            _ => None,
        })
        .collect()
}

fn children(result: &LiveResult) -> &[ObjectView] {
    match result {
        LiveResult::Children(objects) => objects,
        other => panic!("not a children result: {other:?}"),
    }
}

/// Makes a folder named `name` in `parent` on the server, as another device would.
async fn server_folder(w: &common::World, parent: ObjectId, name: &str) -> ObjectId {
    w.store
        .create(
            &w.ada,
            NewObject::new(builtin::folder(), parent, json!({ "name": name })),
        )
        .await
        .unwrap()
        .id
}

#[tokio::test]
async fn live_queries_follow_local_changes_and_sync() {
    let w = world().await;
    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, w.server.addr(), &w.ada_code, w.ada.actor()).await;
    live(&account).await;
    // The device keeps what its user opened (decision 0184): the space is opened first.
    let existing = server_space(&w, "Existing").await;
    open(&account, existing).await;
    let space = existing.to_string();

    // The first result comes back with the watch.
    let watched = account
        .watch(LiveQuery::Children {
            parent: space.clone(),
            include_trashed: false,
        })
        .await
        .unwrap();
    assert!(names(children(&watched.result)).0.is_empty());
    let id = watched.id.clone();

    // A change made here shows at once, pending, then final once the server takes it.
    account.create_folder(&space, "Mine").await.unwrap();
    let pending = eventually("the pending folder to show", || async {
        delivered(&device, &id)
            .iter()
            .map(|r| names(children(r)))
            .find(|(n, pending)| n.contains(&"Mine".to_owned()) && *pending)
    })
    .await;
    assert_eq!(pending.0, ["Mine"]);
    settled(&account).await;
    eventually("the folder to be final", || async {
        delivered(&device, &id)
            .last()
            .map(|r| names(children(r)))
            .filter(|(n, pending)| n.len() == 1 && !*pending)
    })
    .await;

    // A change made elsewhere arrives by sync.
    server_folder(&w, existing, "Theirs").await;
    eventually("the other folder to arrive", || async {
        delivered(&device, &id)
            .last()
            .map(|r| names(children(r)).0)
            .filter(|n| n == &["Mine", "Theirs"])
    })
    .await;

    // A change that leaves the result alone sends nothing: an annotation on the space is not
    // part of its children.
    let sent = delivered(&device, &id).len();
    account
        .set_notification_level(&space, Some("mentions"))
        .await
        .unwrap();
    settled(&account).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        delivered(&device, &id).len(),
        sent,
        "the space's children did not change"
    );

    // Other queries: the account's counts, and one object.
    let account_watch = account.watch(LiveQuery::Account).await.unwrap();
    let LiveResult::Account(ref view) = account_watch.result else {
        panic!("not an account result");
    };
    assert_eq!(view.pending, 0);
    // The directory gave the user's name, and the org's key gives its fingerprint.
    assert_eq!(view.user_name, "Ada");
    assert_eq!(view.org_fingerprint.len(), 64);
    let object_watch = account
        .watch(LiveQuery::Object { id: space.clone() })
        .await
        .unwrap();
    assert!(
        matches!(object_watch.result, LiveResult::Object(Some(ref o)) if o.body["name"] == "Existing")
    );
    let mut patch = serde_json::Map::new();
    patch.insert("name".into(), "Renamed".into());
    account.update(&space, patch).await.unwrap();
    eventually("the renamed object", || async {
        delivered(&device, &object_watch.id)
            .iter()
            .find_map(|r| match r {
                LiveResult::Object(Some(o)) if o.body["name"] == "Renamed" => Some(()),
                _ => None,
            })
    })
    .await;
    eventually("the pending count to show", || async {
        delivered(&device, &account_watch.id)
            .iter()
            .find_map(|r| matches!(r, LiveResult::Account(v) if v.pending > 0).then_some(()))
    })
    .await;
    settled(&account).await;

    // Unwatched, it sends nothing more.
    account.unwatch(&id).await.unwrap();
    let sent = delivered(&device, &id).len();
    server_folder(&w, existing, "Later").await;
    eventually("the later folder to sync", || async {
        let now = account.children(&space, false).await.unwrap();
        (now.len() == 3).then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(delivered(&device, &id).len(), sent);

    // Ids are checked, and an account holds a bounded number of queries.
    assert!(
        account
            .watch(LiveQuery::Object { id: "nope".into() })
            .await
            .is_err()
    );
    for _ in 0..MAX_WATCHES {
        if account.watch(LiveQuery::Outbox).await.is_err() {
            break;
        }
    }
    assert!(account.watch(LiveQuery::Outbox).await.is_err());
}
