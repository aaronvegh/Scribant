//! Files kept as a library (spec 8.4, Phase 2 step 12, decision 0109), against a real
//! PostgreSQL and a directory on disk:
//!
//! - **Folders and My files:** each member's My files is theirs alone until they share what is
//!   in it, and is never moved, trashed or shared whole; folders hold files and documents.
//! - **Versions:** a file's versions are listed, and an earlier one restores as a new version
//!   with its content, keeping the file's name.
//! - **Check-out:** a checked-out file refuses anyone else's new version, by upload or
//!   restore, even an upload begun before; its holder or a manager checks it in.
//! - **Who has access:** every grant that reaches a file, with the object it is on.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::path::PathBuf;
use std::sync::Arc;

use common::{CreateTestOrg as _, TestSealer};
use futures::TryStreamExt as _;
use scribant_files::{Blobs, Files, FilesError, PART_SIZE, UploadRequest};
use scribant_model::{DeviceId, KeyKind, ObjectId, OrgId, Platform, PublicKey, builtin};
use scribant_store::{
    Finished, NewEnrolment, NewObject, PermissionContext, Rendition, Store, StoreError,
    UploadTarget,
};
use serde_json::json;
use sha2::{Digest as _, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;

struct World {
    store: Store,
    files: Files,
    org: OrgId,
    root: ObjectId,
    ada: PermissionContext,
    ada_device: DeviceId,
    ben: PermissionContext,
    ben_device: DeviceId,
    space: ObjectId,
}

fn laptop(seed: u8) -> NewEnrolment {
    let signing = p256::ecdsa::SigningKey::from_slice(&[seed; 32]).unwrap();
    NewEnrolment {
        name: "MacBook".into(),
        platform: Platform::MacOs,
        key_kind: KeyKind::Hardware,
        public_key: PublicKey::from_sec1(signing.verifying_key().to_sec1_point(false).as_bytes())
            .unwrap(),
    }
}

async fn world() -> World {
    let (store, _) = common::store().await;
    let host = format!("library-{}.example", Uuid::now_v7());
    let created = store.create_test_org(&host, "Acme", "Ada").await.unwrap();
    let org = created.org;
    let ada = PermissionContext::new(org, created.owner);
    let mut owner_code = [0u8; 32];
    owner_code[..16].copy_from_slice(org.as_uuid().as_bytes());
    owner_code[16..].copy_from_slice(org.as_uuid().as_bytes());
    let ada_device = store.enrol(org, &owner_code, laptop(1)).await.unwrap().id;
    let issued = store.invite(&ada, "Ben", &[9; 32]).await.unwrap();
    let ben_device = store.enrol(org, &[9; 32], laptop(2)).await.unwrap().id;
    let ben = PermissionContext::new(org, issued.user);
    let space = store
        .create(&ada, {
            let mut new = NewObject::new(
                builtin::space(),
                created.root.id,
                json!({ "name": "Design" }),
            );
            new.inherits = false;
            new
        })
        .await
        .unwrap()
        .id;
    let dir: PathBuf = std::env::temp_dir().join(format!("scribant-library-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    let files = Files::new(
        store.clone(),
        Blobs::on_disk(&dir).unwrap(),
        Arc::new(TestSealer::new()),
    );
    World {
        store,
        files,
        org,
        root: created.root.id,
        ada,
        ada_device,
        ben,
        ben_device,
        space,
    }
}

fn request(target: UploadTarget, name: &str, body: &[u8]) -> UploadRequest {
    UploadRequest {
        target,
        name: name.into(),
        media_type: "application/octet-stream".into(),
        size: body.len() as u64,
        sha256: Sha256::digest(body).into(),
    }
}

impl World {
    /// Begins an upload and sends every part, leaving it to be finished.
    async fn begin(
        &self,
        ctx: &PermissionContext,
        device: DeviceId,
        target: UploadTarget,
        name: &str,
        body: &[u8],
    ) -> Result<Uuid, FilesError> {
        let begun = self
            .files
            .begin_upload(ctx, device, request(target, name, body))
            .await?;
        let parts: Vec<&[u8]> = if body.is_empty() {
            vec![&[][..]]
        } else {
            body.chunks(PART_SIZE).collect()
        };
        for (n, part) in parts.into_iter().enumerate() {
            self.files
                .put_part(
                    ctx.org(),
                    begun.ticket.as_str(),
                    u32::try_from(n).unwrap(),
                    part,
                )
                .await
                .unwrap();
        }
        Ok(begun.upload.id)
    }

    async fn upload(
        &self,
        ctx: &PermissionContext,
        device: DeviceId,
        target: UploadTarget,
        name: &str,
        body: &[u8],
    ) -> Result<Finished, FilesError> {
        let id = self.begin(ctx, device, target, name, body).await?;
        self.files.finish_upload(ctx, id).await
    }

    async fn new_file(&self, parent: ObjectId, name: &str, body: &[u8]) -> ObjectId {
        self.upload(
            &self.ada,
            self.ada_device,
            UploadTarget::NewFile { parent, id: None },
            name,
            body,
        )
        .await
        .unwrap()
        .file
        .id
    }

    async fn download(&self, ctx: &PermissionContext, device: DeviceId, file: ObjectId) -> Vec<u8> {
        let (ticket, _, _) = self
            .files
            .download_ticket(ctx, device, Uuid::now_v7(), file, None, Rendition::Content)
            .await
            .unwrap();
        let opened = self
            .files
            .open_download(self.org, ticket.as_str(), |size| Some(0..size))
            .await
            .unwrap();
        let chunks: Vec<bytes::Bytes> = opened.body.try_collect().await.unwrap();
        chunks.concat()
    }

    async fn version(&self, id: ObjectId) -> u64 {
        self.store.get(&self.ada, id).await.unwrap().version
    }
}

fn refused<T: std::fmt::Debug>(result: Result<T, StoreError>) -> StoreError {
    result.expect_err("refused")
}

fn files_refused<T: std::fmt::Debug>(result: Result<T, FilesError>) -> FilesError {
    result.expect_err("refused")
}

fn role(name: &str) -> scribant_model::RoleName {
    name.parse().unwrap()
}

#[tokio::test]
async fn my_files_is_its_owners_and_folders_hold_files_and_documents() {
    let w = world().await;
    let mine = w.store.my_files(&w.ada).await.unwrap();
    assert_eq!(mine.type_ref.name, builtin::my_files());
    assert_eq!(mine.owner, w.ada.actor());
    assert_eq!(mine.body["user"], json!(w.ada.actor().to_string()));
    assert_eq!(
        w.store.my_files(&w.ada).await.unwrap().id,
        mine.id,
        "made once"
    );
    let bens = w.store.my_files(&w.ben).await.unwrap();
    assert_ne!(bens.id, mine.id);
    // Nobody else sees it.
    assert!(matches!(
        w.store.get(&w.ben, mine.id).await,
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        w.store.get(&w.ada, bens.id).await,
        Err(StoreError::NotFound(_))
    ));

    // Folders in it and in a space, a folder in a folder; files and documents in folders.
    let folder = |parent: ObjectId, name: &'static str| {
        let store = w.store.clone();
        let ada = w.ada.clone();
        async move {
            store
                .create(
                    &ada,
                    NewObject::new(builtin::folder(), parent, json!({ "name": name })),
                )
                .await
                .unwrap()
                .id
        }
    };
    let drafts = folder(mine.id, "Drafts").await;
    let releases = folder(w.space, "Releases").await;
    let archive = folder(releases, "0.2 archive").await;
    let plan = w
        .store
        .create(
            &w.ada,
            NewObject::new(
                builtin::document(),
                archive,
                json!({ "title": "Release plan" }),
            ),
        )
        .await
        .unwrap();
    assert_eq!(plan.path.last(), Some(&archive));
    let private = w.new_file(drafts, "notes.bin", b"mine alone").await;
    let shared = w.new_file(drafts, "banner.bin", b"for Ben").await;
    let _in_releases = w.new_file(releases, "release.bin", b"release").await;

    // Ben sees what in My files is shared with him, one item at a time, and nothing else.
    w.store
        .grant(
            &w.ada,
            shared,
            w.ben.actor(),
            &role("coldline.viewer"),
            None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(w.download(&w.ben, w.ben_device, shared).await, b"for Ben");
    assert!(w.store.get(&w.ben, private).await.is_err());
    assert!(w.store.get(&w.ben, drafts).await.is_err());

    // My files itself stays put and private.
    let base = mine.version;
    for result in [
        w.store
            .grant(
                &w.ada,
                mine.id,
                w.ben.actor(),
                &role("coldline.viewer"),
                None,
                None,
            )
            .await
            .map(drop),
        w.store.trash(&w.ada, mine.id, base).await.map(drop),
        w.store
            .move_object(&w.ada, mine.id, base, w.space)
            .await
            .map(drop),
        w.store
            .set_inherits(&w.ada, mine.id, base, true, false)
            .await
            .map(drop),
        w.store
            .transfer_owner(&w.ada, mine.id, base, w.ben.actor())
            .await
            .map(drop),
    ] {
        assert!(matches!(result, Err(StoreError::MyFiles)), "{result:?}");
    }
    // And nobody makes one by a create.
    let made = w
        .store
        .create(
            &w.ada,
            NewObject::new(
                builtin::my_files(),
                w.root,
                json!({ "user": w.ada.actor().to_string() }),
            ),
        )
        .await;
    assert!(made.is_err(), "{made:?}");
    // A folder moves, with what is in it.
    let moved = w
        .store
        .move_object(&w.ada, drafts, w.version(drafts).await, releases)
        .await
        .unwrap();
    assert_eq!(moved.parent, Some(releases));
    assert_eq!(
        w.store.get(&w.ada, private).await.unwrap().path.last(),
        Some(&drafts)
    );
}

#[tokio::test]
async fn a_files_versions_are_listed_and_an_earlier_one_restored() {
    let w = world().await;
    w.store
        .grant(
            &w.ada,
            w.space,
            w.ben.actor(),
            &role("coldline.viewer"),
            None,
            None,
        )
        .await
        .unwrap();
    let file = w.new_file(w.space, "banner.bin", b"first draft").await;
    w.upload(
        &w.ada,
        w.ada_device,
        UploadTarget::NewVersion { file },
        "banner.bin",
        b"second draft, longer",
    )
    .await
    .unwrap();
    // Renamed since: a restore keeps the name it has now.
    w.store
        .update(
            &w.ada,
            file,
            w.version(file).await,
            json!({ "name": "banner-final.bin" }),
        )
        .await
        .unwrap();
    let versions = w.store.file_versions(&w.ben, file).await.unwrap();
    assert_eq!(
        versions.iter().map(|v| v.version).collect::<Vec<_>>(),
        [2, 1],
        "newest first"
    );
    assert_eq!(versions[1].size, 11);
    assert_eq!(versions[1].created_by, w.ada.actor());
    assert_eq!(
        versions[1].sha256,
        <[u8; 32]>::from(Sha256::digest(b"first draft"))
    );
    // A viewer cannot restore.
    assert!(w.store.restore_file_version(&w.ben, file, 1).await.is_err());
    // Nor can anyone restore the current version, or one that is not there.
    assert!(w.store.restore_file_version(&w.ada, file, 2).await.is_err());
    assert!(w.store.restore_file_version(&w.ada, file, 9).await.is_err());

    let restored = w.store.restore_file_version(&w.ada, file, 1).await.unwrap();
    assert_eq!(restored.body["file_version"], json!(3));
    assert_eq!(restored.body["size"], json!(11));
    assert_eq!(restored.body["name"], json!("banner-final.bin"));
    assert_eq!(w.download(&w.ben, w.ben_device, file).await, b"first draft");
    let versions = w.store.file_versions(&w.ada, file).await.unwrap();
    assert_eq!(versions.len(), 3, "the history keeps everything");
    assert_eq!(versions[0].restored_from, Some(1));
    assert_eq!(versions[0].name, "banner-final.bin");
    assert_eq!(versions[1].restored_from, None);
    // Someone who cannot see the file is told it is not there.
    let other = w.store.invite(&w.ada, "Cy", &[7; 32]).await.unwrap().user;
    let cy = PermissionContext::new(w.org, other);
    assert!(matches!(
        w.store.file_versions(&cy, file).await,
        Err(StoreError::NotFound(_))
    ));
}

#[tokio::test]
async fn a_checked_out_file_refuses_anyone_elses_new_version() {
    let w = world().await;
    w.store
        .grant(
            &w.ada,
            w.space,
            w.ben.actor(),
            &role("coldline.editor"),
            None,
            None,
        )
        .await
        .unwrap();
    let file = w.new_file(w.space, "walkthrough.bin", b"take one").await;
    let new_version = UploadTarget::NewVersion { file };
    // Ben begins an upload, then Ada checks the file out before he finishes.
    let begun = w
        .begin(
            &w.ben,
            w.ben_device,
            new_version,
            "walkthrough.bin",
            b"Ben's take",
        )
        .await
        .unwrap();
    let out = w.store.check_out_file(&w.ada, file).await.unwrap();
    assert_eq!(out.body["checked_out_by"], json!(w.ada.actor().to_string()));
    assert!(out.body["checked_out_at"].is_string());
    let again = w.store.check_out_file(&w.ada, file).await.unwrap();
    assert_eq!(
        again.version, out.version,
        "checking out again changes nothing"
    );

    let by_ada =
        |e: &StoreError| matches!(e, StoreError::CheckedOut { by } if *by == w.ada.actor());
    let finished = files_refused(w.files.finish_upload(&w.ben, begun).await);
    assert!(
        matches!(&finished, FilesError::Store(e) if by_ada(e)),
        "{finished:?}"
    );
    let started = files_refused(
        w.begin(
            &w.ben,
            w.ben_device,
            new_version,
            "walkthrough.bin",
            b"Ben's take",
        )
        .await,
    );
    assert!(
        matches!(&started, FilesError::Store(e) if by_ada(e)),
        "{started:?}"
    );
    let taken = refused(w.store.check_out_file(&w.ben, file).await);
    assert!(by_ada(&taken), "{taken:?}");
    // Ben may not check it in for her: that takes managing the file.
    assert!(w.store.check_in_file(&w.ben, file).await.is_err());
    // Renaming is not content, and stays open.
    w.store
        .update(
            &w.ben,
            file,
            w.version(file).await,
            json!({ "name": "walkthrough-v2.bin" }),
        )
        .await
        .unwrap();
    // Ada adds versions while she holds it.
    w.upload(
        &w.ada,
        w.ada_device,
        new_version,
        "walkthrough.bin",
        b"take two",
    )
    .await
    .unwrap();
    let restore = refused(w.store.restore_file_version(&w.ben, file, 1).await);
    assert!(by_ada(&restore), "{restore:?}");

    let checked_in = w.store.check_in_file(&w.ada, file).await.unwrap();
    assert!(checked_in.body.get("checked_out_by").is_none());
    assert!(checked_in.body.get("checked_out_at").is_none());
    w.upload(
        &w.ben,
        w.ben_device,
        new_version,
        "walkthrough.bin",
        b"Ben's take",
    )
    .await
    .unwrap();
    assert_eq!(w.download(&w.ada, w.ada_device, file).await, b"Ben's take");

    // Ben checks it out and goes away; Ada, who manages the space, checks it in for him.
    w.store.check_out_file(&w.ben, file).await.unwrap();
    let blocked = refused(w.store.restore_file_version(&w.ada, file, 1).await);
    assert!(matches!(blocked, StoreError::CheckedOut { by } if by == w.ben.actor()));
    w.store.check_in_file(&w.ada, file).await.unwrap();
    w.store.restore_file_version(&w.ada, file, 1).await.unwrap();
    assert_eq!(w.download(&w.ben, w.ben_device, file).await, b"take one");
}

#[tokio::test]
async fn who_has_access_names_where_each_grant_comes_from() {
    let w = world().await;
    let managers = w
        .store
        .create_group(&w.ada, "Release managers")
        .await
        .unwrap();
    let lena = w.store.invite(&w.ada, "Lena", &[5; 32]).await.unwrap().user;
    let cy = w.store.invite(&w.ada, "Cy", &[6; 32]).await.unwrap().user;
    w.store.add_to_group(&w.ada, managers, cy).await.unwrap();
    w.store
        .grant(
            &w.ada,
            w.space,
            w.ben.actor(),
            &role("coldline.editor"),
            None,
            None,
        )
        .await
        .unwrap();
    let releases = w
        .store
        .create(
            &w.ada,
            NewObject::new(builtin::folder(), w.space, json!({ "name": "Releases" })),
        )
        .await
        .unwrap()
        .id;
    w.store
        .grant(
            &w.ada,
            releases,
            managers,
            &role("coldline.manager"),
            None,
            None,
        )
        .await
        .unwrap();
    let file = w.new_file(releases, "plan.bin", b"plan").await;
    let until = OffsetDateTime::now_utc() + time::Duration::days(30);
    w.store
        .grant(
            &w.ada,
            file,
            lena,
            &role("coldline.commenter"),
            Some(until),
            Some("review"),
        )
        .await
        .unwrap();

    let seen = w.store.who_has_access(&w.ben, file).await.unwrap();
    let shown: Vec<_> = seen
        .iter()
        .map(|(g, capped)| (g.object, g.principal, g.role.as_str().to_owned(), *capped))
        .collect();
    assert_eq!(
        shown,
        [
            (w.space, w.ben.actor(), "coldline.editor".to_owned(), false),
            (releases, managers, "coldline.manager".to_owned(), false),
            (file, lena, "coldline.commenter".to_owned(), false),
        ],
        "outermost first, the object's own last"
    );
    let lenas = &seen[2].0;
    assert_eq!(lenas.granted_by, w.ada.actor());
    assert_eq!(lenas.reason.as_deref(), Some("review"));
    assert!(lenas.expires_at.is_some());

    // A folder that stops inheriting cuts off what is above it.
    w.store
        .set_inherits(&w.ada, releases, w.version(releases).await, false, false)
        .await
        .unwrap();
    let seen = w.store.who_has_access(&w.ada, file).await.unwrap();
    assert!(seen.iter().all(|(g, _)| g.object != w.space), "{seen:?}");
    // Someone who cannot see the file is told it is not there.
    assert!(matches!(
        w.store.who_has_access(&w.ben, file).await,
        Err(StoreError::NotFound(_))
    ));
}
