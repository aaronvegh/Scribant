//! Phase 2 step 12, from the client (spec 8.4, decision 0109): a file's versions restore, and a
//! checked-out file refuses another person's upload. Ada and Bob each run the client core on
//! their own device, against a real server and a real PostgreSQL in Docker.
//!
//! Along the way: Ada's My files arrives on her device and nobody else's; folders are made
//! through the outbox; and the sharing dialog's list says where each grant comes from.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::client::{Device, enrol, eventually, live, open};
use common::world;
use scribant_client_core::Account;
use scribant_client_core::view::UploadStatus;
use scribant_model::{PrincipalId, builtin};
use scribant_store::NewObject;
use serde_json::json;

/// Waits for an object of `type_name` named `name` in `parent` to arrive by sync.
async fn arrived(account: &Account, parent: &str, type_name: &str, name: &str) -> String {
    eventually(&format!("{name} to arrive"), || async {
        account
            .children(parent, false)
            .await
            .unwrap()
            .into_iter()
            .find(|o| o.type_name == type_name && o.body["name"] == name)
            .map(|o| o.id)
    })
    .await
}

/// Waits for `file`'s body to satisfy `check`.
async fn file_shows(
    account: &Account,
    file: &str,
    what: &str,
    check: impl Fn(&serde_json::Value) -> bool,
) {
    eventually(what, || async {
        account
            .object(file)
            .await
            .unwrap()
            .filter(|o| check(&o.body))
            .map(|_| ())
    })
    .await;
}

async fn contents(account: &Account, file: &str) -> Vec<u8> {
    let opened = account
        .open_file(file, None, scribant_client_core::cache::Rendition::Content)
        .await
        .unwrap();
    account
        .read_file(
            file,
            None,
            scribant_client_core::cache::Rendition::Content,
            0..opened.size,
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn a_files_versions_restore_and_a_checked_out_file_refuses_another_persons_upload() {
    let w = world().await;
    let code = scribant_server::secrets::new_code().unwrap();
    let bob_id: PrincipalId = w
        .store
        .invite(&w.ada, "Bob", &code.hash())
        .await
        .unwrap()
        .user;
    let space = w
        .store
        .create(&w.ada, {
            let mut new = NewObject::new(builtin::space(), w.root, json!({ "name": "Platform" }));
            new.inherits = false;
            new
        })
        .await
        .unwrap()
        .id;
    w.store
        .grant(
            &w.ada,
            space,
            bob_id,
            &"coldline.editor".parse().unwrap(),
            None,
            None,
        )
        .await
        .unwrap();
    let addr = w.server.addr();
    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let ada = enrol(&w, &ada_client, addr, &w.ada_code, w.ada.actor()).await;
    let bob_device = Device::new(&w);
    let bob_client = bob_device.start();
    let bob = enrol(&w, &bob_client, addr, &code, bob_id).await;
    live(&ada).await;
    live(&bob).await;
    let space = space.to_string();
    // The device keeps it once it is opened (decision 0184).
    open(&bob, space.parse().unwrap()).await;

    // Ada's My files: made once, held on her device, and nobody else's.
    let mine = ada.my_files().await.unwrap();
    // The device keeps it once it is opened (decision 0184).
    open(&ada, mine.parse().unwrap()).await;
    assert_eq!(ada.my_files().await.unwrap(), mine);
    assert_ne!(bob.my_files().await.unwrap(), mine);
    assert!(bob.object(&mine).await.unwrap().is_none());
    let drafts = ada.create_folder(&mine, "Drafts").await.unwrap();
    arrived(&ada, &mine, builtin::folder().as_str(), "Drafts").await;

    // A folder in the space, and a file in it with two versions.
    let releases = ada.create_folder(&space, "Releases").await.unwrap();
    arrived(&bob, &space, builtin::folder().as_str(), "Releases").await;
    let source = w.dir.join("banner.bin");
    std::fs::write(&source, b"version one").unwrap();
    ada.upload_file(&releases, source.to_str().unwrap(), None)
        .await
        .unwrap();
    let file = arrived(&bob, &releases, builtin::file().as_str(), "banner.bin").await;
    std::fs::write(&source, b"version two, longer").unwrap();
    ada.upload_version(&file, source.to_str().unwrap(), None)
        .await
        .unwrap();
    file_shows(&bob, &file, "version 2 to reach Bob", |b| {
        b["file_version"] == 2
    })
    .await;
    let versions = bob.file_versions(&file).await.unwrap();
    assert_eq!(
        versions.iter().map(|v| v.version).collect::<Vec<_>>(),
        [2, 1]
    );
    assert_eq!(versions[1].size, 11);
    assert_eq!(versions[1].by, w.ada.actor().to_string());

    // Bob restores the first: a new version with its content.
    bob.restore_file_version(&file, 1).await.unwrap();
    file_shows(&ada, &file, "the restore to reach Ada", |b| {
        b["file_version"] == 3
    })
    .await;
    assert_eq!(contents(&ada, &file).await, b"version one");
    let versions = ada.file_versions(&file).await.unwrap();
    assert_eq!(versions[0].restored_from, Some(1));
    assert_eq!(versions[0].by, bob_id.to_string());

    // Ada checks it out; Bob sees who holds it, and his upload is refused.
    ada.check_out_file(&file).await.unwrap();
    file_shows(&bob, &file, "the check-out to reach Bob", |b| {
        b["checked_out_by"] == w.ada.actor().to_string()
    })
    .await;
    let bobs = w.dir.join("bobs.bin");
    std::fs::write(&bobs, b"Bob's version").unwrap();
    let upload = bob
        .upload_version(&file, bobs.to_str().unwrap(), None)
        .await
        .unwrap();
    let stopped = eventually("Bob's upload to be refused", || async {
        bob.uploads()
            .await
            .unwrap()
            .into_iter()
            .find(|u| u.id == upload && u.status == UploadStatus::Failed)
    })
    .await;
    assert!(
        stopped
            .error
            .as_deref()
            .unwrap_or_default()
            .contains("checked out"),
        "{stopped:?}"
    );
    assert!(bob.restore_file_version(&file, 2).await.is_err());
    assert!(bob.check_out_file(&file).await.is_err());
    assert!(bob.check_in_file(&file).await.is_err());

    // Checked in, Bob's upload goes through when he tries it again.
    ada.check_in_file(&file).await.unwrap();
    file_shows(&bob, &file, "the check-in to reach Bob", |b| {
        b.get("checked_out_by").is_none()
    })
    .await;
    bob.retry_upload(&upload).await.unwrap();
    file_shows(&ada, &file, "Bob's version to reach Ada", |b| {
        b["file_version"] == 4
    })
    .await;
    assert_eq!(contents(&ada, &file).await, b"Bob's version");

    // Who has access, and from where: Bob from the space; Lena on the file itself.
    let lena = w.store.invite(&w.ada, "Lena", &[4; 32]).await.unwrap().user;
    ada.grant(&file, &lena.to_string(), "coldline.commenter")
        .await
        .unwrap();
    let access = eventually("Lena's grant to be listed", || async {
        let access = bob.who_has_access(&file).await.unwrap();
        access
            .iter()
            .any(|a| a.grant.principal == lena.to_string())
            .then_some(access)
    })
    .await;
    let shown: Vec<_> = access
        .iter()
        .map(|a| {
            (
                a.grant.object.as_str(),
                a.grant.principal.clone(),
                a.grant.role.as_str(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (space.as_str(), bob_id.to_string(), "coldline.editor"),
            (file.as_str(), lena.to_string(), "coldline.commenter"),
        ]
    );
    // What is in My files stays Ada's.
    assert!(bob.who_has_access(&drafts).await.is_err());
}
