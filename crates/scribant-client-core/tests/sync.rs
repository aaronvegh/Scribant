//! Phase 0 step 7: the client core works offline and catches up on reconnect (spec 5.4, 5.6,
//! 5.7, 5.11, 9.1).
//!
//! The client runs as the app runs it, through [`Client`], against a real server and a real
//! PostgreSQL in Docker (see `common`). A proxy between them is cut to take the client offline.
//! A test binary is unsigned and cannot use the keychain, so the database key and device key
//! are kept by `MemorySecrets` and `SoftwareVault`; the signed app uses the keychain and the
//! Secure Enclave.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    reason = "integration tests"
)]

mod common;

use common::client::{
    Device, enrol, eventually, live, name, names, offline, open, server_names, server_space,
    settled, sorted, status,
};
use common::proxy::Proxy;
use common::world;
use scribant_client_core::KeyVault as _;
use scribant_client_core::secrets::SecretStore as _;
use scribant_client_core::view::{Change, ObjectState, OutboxStatus};
use serde_json::json;

#[tokio::test]
async fn the_client_works_offline_and_catches_up_on_reconnect() {
    let w = world().await;
    let proxy = Proxy::start(w.server.addr()).await;
    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, proxy.addr(), &w.ada_code, w.ada.actor()).await;

    // Online: the directory arrives, with the root, and changes flow both ways.
    live(&account).await;
    let directory = account.directory().await.unwrap().unwrap();
    assert_eq!(directory.root(), Some(w.root.to_string().as_str()));
    // Acme is the org's open home space, made by the server at start (decision 0061).
    let plans = server_space(&w, "Plans").await;
    eventually("Plans to arrive", || async {
        (names(&account, w.root).await == sorted(&["Acme", "Plans"])).then_some(())
    })
    .await;
    // Opened, the device keeps it, and hears below when it goes to the trash (decision 0184).
    open(&account, plans).await;
    let roadmap = account.create_space("Roadmap", None, false).await.unwrap();
    settled(&account).await;
    assert_eq!(
        server_names(&w).await,
        sorted(&["Acme", "Plans", "Roadmap"])
    );
    let roadmap_view = account.object(&roadmap).await.unwrap().unwrap();
    assert!(!roadmap_view.pending);
    assert!(roadmap_view.version > 0);

    // Offline: changes are shown at once, marked pending, and queued.
    proxy.cut();
    offline(&account).await;
    let notes = account
        .create_space("Offline notes", Some("written on a train"), false)
        .await
        .unwrap();
    let mut patch = serde_json::Map::new();
    patch.insert("name".into(), json!("Roadmap 2027"));
    account.update(&roadmap, patch).await.unwrap();
    // A change to an object created offline, built on that create.
    let mut patch = serde_json::Map::new();
    patch.insert("description".into(), json!("still on the train"));
    account.update(&notes, patch).await.unwrap();
    assert_eq!(
        names(&account, w.root).await,
        sorted(&["Acme", "Offline notes", "Plans", "Roadmap 2027"])
    );
    let shown = account.object(&notes).await.unwrap().unwrap();
    assert!(shown.pending);
    assert_eq!(shown.version, 0);
    assert_eq!(shown.body["description"], "still on the train");
    assert!(account.object(&roadmap).await.unwrap().unwrap().pending);
    let outbox = account.outbox().await.unwrap();
    assert_eq!(outbox.len(), 3);
    assert!(outbox.iter().all(|e| e.status == OutboxStatus::Pending));
    assert_eq!(status(&account).await.pending, 3);

    // Meanwhile the org moves on without this device.
    server_space(&w, "Budget").await;
    w.store.trash(&w.ada, plans, 1).await.unwrap();

    // Back online, it catches up and sends what it queued.
    proxy.restore();
    account.reconnect();
    settled(&account).await;
    assert_eq!(
        names(&account, w.root).await,
        sorted(&["Acme", "Budget", "Offline notes", "Roadmap 2027"])
    );
    assert_eq!(
        server_names(&w).await,
        sorted(&["Acme", "Budget", "Offline notes", "Roadmap 2027"])
    );
    let notes_view = account.object(&notes).await.unwrap().unwrap();
    assert!(!notes_view.pending);
    assert_eq!(notes_view.body["description"], "still on the train");
    let trashed = account.object(&plans.to_string()).await.unwrap().unwrap();
    assert_eq!(trashed.state, ObjectState::Trashed);
    assert!(account.outbox().await.unwrap().is_empty());

    // Shut down as the app quits: when it returns, the account's thread has ended, with its
    // store closed, well inside the time it allows.
    let quitting = std::time::Instant::now();
    client.shutdown();
    assert!(quitting.elapsed() < std::time::Duration::from_secs(5));
    assert!(
        account.outbox().await.is_err(),
        "the account's thread has stopped"
    );

    // Started again with no network, as after a restart on a plane, it has everything.
    drop(account);
    drop(client);
    proxy.cut();
    let client = device.start();
    let accounts = client.accounts().await.unwrap();
    assert_eq!(accounts.len(), 1);
    let account = client.account(&accounts[0].id).unwrap();
    assert_eq!(
        names(&account, w.root).await,
        sorted(&["Acme", "Budget", "Offline notes", "Roadmap 2027"])
    );
    offline(&account).await;
    let cursor = status(&account).await.cursor;
    proxy.restore();
    account.reconnect();
    live(&account).await;
    server_space(&w, "After the restart").await;
    eventually("a change after the restart", || async {
        names(&account, w.root)
            .await
            .contains(&"After the restart".to_owned())
            .then_some(())
    })
    .await;
    assert!(status(&account).await.cursor > cursor);
}

#[tokio::test]
async fn a_conflict_is_undone_and_the_server_version_shows() {
    let w = world().await;
    let proxy = Proxy::start(w.server.addr()).await;
    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, proxy.addr(), &w.ada_code, w.ada.actor()).await;
    live(&account).await;
    let plans = server_space(&w, "Plans").await;
    // The device keeps it once it is opened (decision 0184).
    open(&account, plans).await;

    // Both rename it from the same version: the server takes the first and refuses the other.
    proxy.cut();
    offline(&account).await;
    let mut patch = serde_json::Map::new();
    patch.insert("name".into(), json!("Ada's plans"));
    account.update(&plans.to_string(), patch).await.unwrap();
    w.store
        .update(&w.ada, plans, 1, json!({ "name": "Team plans" }))
        .await
        .unwrap();
    proxy.restore();
    account.reconnect();

    // A rename is not shown as refused anywhere: it is undone, and the server's name shows
    // (decision 0148).
    eventually("the server's name", || async {
        let o = account.object(&plans.to_string()).await.unwrap()?;
        (name(&o) == "Team plans" && !o.pending).then_some(())
    })
    .await;
    settled(&account).await;
    assert!(account.outbox().await.unwrap().is_empty());
    assert_eq!(
        w.store.get(&w.ada, plans).await.unwrap().body["name"],
        "Team plans"
    );
}

#[tokio::test]
async fn revoking_the_device_wipes_the_account() {
    let w = world().await;
    let proxy = Proxy::start(w.server.addr()).await;
    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, proxy.addr(), &w.ada_code, w.ada.actor()).await;
    let view = live(&account).await;
    let folder = device.data_dir.join("accounts").join(&view.id);
    assert!(folder.exists());

    let devices = w.store.devices(&w.ada, w.ada.actor()).await.unwrap();
    w.store.revoke_device(&w.ada, devices[0].id).await.unwrap();

    eventually("the account to be wiped", || async {
        client.accounts().await.unwrap().is_empty().then_some(())
    })
    .await;
    assert!(device.changes.lock().unwrap().iter().any(|c| matches!(
        c,
        Change::AccountRemoved { reason, .. } if reason == "revoked"
    )));
    assert!(!folder.exists());
    assert!(
        device
            .secrets
            .get(&format!("coldline.database.{}", view.id))
            .unwrap()
            .is_none()
    );
    assert!(
        device
            .vault
            .find(&format!("coldline.device.{}", view.id))
            .unwrap()
            .is_none()
    );
    // Nothing is left to start.
    drop(account);
    drop(client);
    assert!(device.start().accounts().await.unwrap().is_empty());
}

#[tokio::test]
async fn removing_an_account_deletes_it_from_this_device() {
    let w = world().await;
    let proxy = Proxy::start(w.server.addr()).await;
    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, proxy.addr(), &w.ada_code, w.ada.actor()).await;
    let view = live(&account).await;
    client.remove(&view.id).await.unwrap();
    assert!(client.accounts().await.unwrap().is_empty());
    assert!(!device.data_dir.join("accounts").join(&view.id).exists());
    assert!(
        device
            .vault
            .find(&format!("coldline.device.{}", view.id))
            .unwrap()
            .is_none()
    );
}

/// Spec 4.7: what is purged from the trash goes from each device that held it, which is sent
/// its tombstone as it is sent any change.
#[tokio::test]
async fn what_is_purged_from_the_trash_goes_from_the_device() {
    use sqlx::Connection as _;

    let w = world().await;
    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, w.server.addr(), &w.ada_code, w.ada.actor()).await;
    live(&account).await;
    let plans = server_space(&w, "Plans").await;
    eventually("Plans to arrive", || async {
        names(&account, w.root)
            .await
            .contains(&"Plans".to_owned())
            .then_some(())
    })
    .await;
    open(&account, plans).await;
    w.store.trash(&w.ada, plans, 1).await.unwrap();
    eventually("Plans to be in the trash here", || async {
        let held = account.object(&plans.to_string()).await.unwrap()?;
        (held.state == ObjectState::Trashed).then_some(())
    })
    .await;

    // A month on, the purge takes it, and the device lets go of its copy.
    let admin_url = w
        .config
        .database_url
        .replacen("scribant:scribant@", "postgres:postgres@", 1);
    let mut admin = sqlx::PgConnection::connect(&admin_url).await.unwrap();
    sqlx::raw_sql(
        "UPDATE objects SET trashed_at = trashed_at - interval '31 days' WHERE state = 'trashed'",
    )
    .execute(&mut admin)
    .await
    .unwrap();
    let purged = w.store.purge_trash(w.ada.org(), 100).await.unwrap();
    assert_eq!((purged.objects, purged.more), (1, false));
    eventually("the purged space to go from the device", || async {
        account
            .object(&plans.to_string())
            .await
            .unwrap()
            .is_none()
            .then_some(())
    })
    .await;
}
