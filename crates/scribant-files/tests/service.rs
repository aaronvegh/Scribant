//! The file service end to end (spec 5.9, 6.5, decision 0031), against a real PostgreSQL and
//! a directory on disk: an interrupted upload resumes, a blob on disk reveals nothing without
//! the org key, the same content is stored once per org, permissions hold at every step, and
//! thumbnails and previews are made, by the preview converter for all but images (decision 0110).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::{CreateTestOrg as _, FakeConverter, TestSealer, short_socket};
use futures::TryStreamExt as _;
use scribant_files::{Blobs, Files, FilesError, OrgKey, PART_SIZE, UploadRequest};
use scribant_model::{DeviceId, KeyKind, ObjectId, OrgId, Platform, PublicKey, RoleName};
use scribant_store::{
    NewEnrolment, NewObject, PermissionContext, Rendition, Store, StoreError, UploadTarget,
};
use serde_json::json;
use sha2::{Digest as _, Sha256};
use sqlx::Connection as _;
use uuid::Uuid;

struct World {
    store: Store,
    admin_url: String,
    dir: PathBuf,
    org: OrgId,
    ada: PermissionContext,
    ada_device: DeviceId,
    ben: PermissionContext,
    ben_device: DeviceId,
    space: ObjectId,
}

fn key(seed: u8) -> PublicKey {
    let signing = p256::ecdsa::SigningKey::from_slice(&[seed; 32]).unwrap();
    PublicKey::from_sec1(signing.verifying_key().to_sec1_point(false).as_bytes()).unwrap()
}

fn laptop(seed: u8) -> NewEnrolment {
    NewEnrolment {
        name: "MacBook".into(),
        platform: Platform::MacOs,
        key_kind: KeyKind::Hardware,
        public_key: key(seed),
    }
}

fn temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("scribant-files-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn world() -> World {
    let (store, admin_url) = common::store().await;
    let host = format!("files-{}.example", Uuid::now_v7());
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
            // Restricted, so only the test's own grants reach it: an open space
            // would also give All Members Contributor (decision 0061).
            let mut new = NewObject::new(
                "coldline.space".parse().unwrap(),
                created.root.id,
                json!({ "name": "Design" }),
            );
            new.inherits = false;
            new
        })
        .await
        .unwrap();
    World {
        store,
        admin_url,
        dir: temp_dir(),
        org,
        ada,
        ada_device,
        ben,
        ben_device,
        space: space.id,
    }
}

impl World {
    /// A file service as a server starts it: over the store, the directory, and the sealer.
    fn files(&self) -> Files {
        Files::new(
            self.store.clone(),
            Blobs::on_disk(&self.dir).unwrap(),
            Arc::new(TestSealer::new()),
        )
    }

    /// Claims due jobs until one is the file service's, running the store's own on the way,
    /// and the org's hourly purge of its trash, which every org has waiting.
    async fn file_job(&self) -> scribant_store::Job {
        loop {
            let job = self.next_job().await;
            if matches!(job.kind, scribant_store::JobKind::PurgeTrash) {
                self.files().run_job(&job).await.unwrap();
            } else if job.kind.is_for_files() {
                return job;
            } else {
                self.store.run_job(&job).await.unwrap();
            }
            self.store.finish_job(&job).await.unwrap();
        }
    }

    async fn next_job(&self) -> scribant_store::Job {
        self.store
            .claim_job(std::time::Duration::from_mins(1))
            .await
            .unwrap()
            .expect("a job that is due")
    }

    async fn as_superuser(&self, sql: &str) {
        let mut admin = sqlx::PgConnection::connect(&self.admin_url).await.unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(&mut admin)
            .await
            .unwrap();
    }
}

fn content(len: usize, seed: u8) -> Vec<u8> {
    // Not compressible, and different for each seed.
    let mut out = Vec::with_capacity(len);
    let mut state = u64::from(seed).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    while out.len() < len {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        out.extend_from_slice(&state.to_le_bytes());
    }
    out.truncate(len);
    out
}

fn request(parent: ObjectId, name: &str, media_type: &str, body: &[u8]) -> UploadRequest {
    UploadRequest {
        target: UploadTarget::NewFile { parent, id: None },
        name: name.into(),
        media_type: media_type.into(),
        size: body.len() as u64,
        sha256: Sha256::digest(body).into(),
    }
}

fn parts(body: &[u8]) -> Vec<&[u8]> {
    if body.is_empty() {
        vec![&[][..]]
    } else {
        body.chunks(PART_SIZE).collect()
    }
}

async fn upload(
    files: &Files,
    ctx: &PermissionContext,
    device: DeviceId,
    req: UploadRequest,
    body: &[u8],
) -> scribant_store::Finished {
    let begun = files.begin_upload(ctx, device, req).await.unwrap();
    for (n, part) in parts(body).into_iter().enumerate() {
        files
            .put_part(
                ctx.org(),
                begun.ticket.as_str(),
                u32::try_from(n).unwrap(),
                part,
            )
            .await
            .unwrap();
    }
    files.finish_upload(ctx, begun.upload.id).await.unwrap()
}

async fn download(
    files: &Files,
    w: &World,
    ctx: &PermissionContext,
    device: DeviceId,
    file: ObjectId,
    version: Option<u32>,
    range: Option<std::ops::Range<u64>>,
) -> Result<Vec<u8>, FilesError> {
    let session = Uuid::now_v7();
    let (ticket, _, _) = files
        .download_ticket(ctx, device, session, file, version, Rendition::Content)
        .await?;
    let opened = files
        .open_download(w.org, ticket.as_str(), |size| {
            Some(range.clone().unwrap_or(0..size))
        })
        .await?;
    let chunks: Vec<bytes::Bytes> = opened.body.try_collect().await?;
    Ok(chunks.concat())
}

/// Every file under `dir`, with its contents.
fn stored_files(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                out.push((path, bytes));
            }
        }
    }
    out
}

/// A sealer with another master key: it opens nothing.
struct OtherSealer;
impl scribant_files::KeySealer for OtherSealer {
    fn seal_file_key(&self, _: OrgId, _: u32, _: &[u8; 32]) -> Result<Vec<u8>, FilesError> {
        Err(FilesError::Crypto("not this key"))
    }
    fn open_file_key(&self, _: OrgId, _: u32, _: &[u8]) -> Result<[u8; 32], FilesError> {
        Err(FilesError::Crypto("not this key"))
    }
}

/// Lower-case hex, as the body holds a hash.
fn hex_of(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

#[tokio::test]
async fn an_upload_interrupted_halfway_resumes() {
    let w = world().await;
    let body = content(2 * PART_SIZE + 12_345, 1);
    let files = w.files();
    let begun = files
        .begin_upload(
            &w.ada,
            w.ada_device,
            request(w.space, "film.mov", "video/quicktime", &body),
        )
        .await
        .unwrap();
    let chunks = parts(&body);
    files
        .put_part(w.org, begun.ticket.as_str(), 0, chunks[0])
        .await
        .unwrap();
    // A part cut off halfway never arrived; the connection, and the server, go away.
    assert!(matches!(
        files
            .put_part(w.org, begun.ticket.as_str(), 1, &chunks[1][..1000])
            .await,
        Err(FilesError::Invalid(_))
    ));
    drop(files);

    // A new server, and the client asks what arrived.
    let files = w.files();
    let status = files.upload(&w.ada, begun.upload.id).await.unwrap();
    assert_eq!(status.parts, vec![0]);
    assert!(matches!(
        files.finish_upload(&w.ada, begun.upload.id).await,
        Err(FilesError::Incomplete(2))
    ));
    for n in [2u32, 1] {
        files
            .put_part(w.org, begun.ticket.as_str(), n, chunks[n as usize])
            .await
            .unwrap();
    }
    // Sending a part again replaces it.
    files
        .put_part(w.org, begun.ticket.as_str(), 1, chunks[1])
        .await
        .unwrap();
    let finished = files.finish_upload(&w.ada, begun.upload.id).await.unwrap();
    assert!(!finished.deduplicated);
    let file = finished.file;
    assert_eq!(file.body["name"], "film.mov");
    assert_eq!(file.body["size"], json!(body.len()));
    assert_eq!(file.body["file_version"], 1);
    let hex = hex_of(&Sha256::digest(&body));
    assert_eq!(file.body["sha256"], json!(hex));

    // It downloads whole, and by ranges across parts.
    let whole = download(&files, &w, &w.ada, w.ada_device, file.id, None, None)
        .await
        .unwrap();
    assert_eq!(whole, body);
    let start = PART_SIZE as u64 - 10;
    let range = start..start + 100_000;
    let piece = download(
        &files,
        &w,
        &w.ada,
        w.ada_device,
        file.id,
        None,
        Some(range.clone()),
    )
    .await
    .unwrap();
    assert_eq!(
        piece,
        body[usize::try_from(range.start).unwrap()..usize::try_from(range.end).unwrap()]
    );
    // The ticket is spent with its upload.
    assert!(matches!(
        files
            .put_part(w.org, begun.ticket.as_str(), 0, chunks[0])
            .await,
        Err(FilesError::NoTicket)
    ));
}

#[tokio::test]
async fn a_blob_on_disk_reveals_nothing_without_the_org_key() {
    let w = world().await;
    let files = w.files();
    let mut body = b"Quarterly figures: CONFIDENTIAL. ".repeat(4000);
    body.extend_from_slice(&content(100_000, 2));
    let finished = upload(
        &files,
        &w.ada,
        w.ada_device,
        request(w.space, "figures.txt", "text/plain", &body),
        &body,
    )
    .await;
    let hash = Sha256::digest(&body);
    let hex = hex_of(&hash);

    let stored = stored_files(&w.dir);
    assert_eq!(stored.len(), 1, "one part");
    let (path, bytes) = &stored[0];
    // Nothing of the content, its hash or its name is on disk.
    let text = path.to_string_lossy();
    assert!(!text.contains(&hex) && !text.contains("figures"));
    assert!(text.contains(&finished.blob.to_string()));
    for window in body.windows(16).step_by(997) {
        assert!(!bytes.windows(16).any(|b| b == window), "plaintext on disk");
    }
    assert!(!bytes.windows(32).any(|b| b == hash.as_slice()));

    // The database holds the data key only wrapped; with another org key, it does not open.
    let mut admin = sqlx::PgConnection::connect(&w.admin_url).await.unwrap();
    let (wrapped, version): (Vec<u8>, i32) =
        sqlx::query_as("SELECT data_key, key_version FROM blobs WHERE id = $1")
            .bind(finished.blob)
            .fetch_one(&mut admin)
            .await
            .unwrap();
    let other = OrgKey::generate(u32::try_from(version).unwrap()).unwrap();
    assert!(
        other
            .unwrap(w.org.as_uuid(), finished.blob, &wrapped)
            .is_err()
    );
    let sealed: Vec<u8> = sqlx::query_scalar("SELECT sealed FROM org_file_keys")
        .fetch_one(&mut admin)
        .await
        .unwrap();
    assert!(sealed.len() > 32, "the org key is stored sealed");

    // A server with another master key cannot read it either.
    let stranger = Files::new(
        w.store.clone(),
        Blobs::on_disk(&w.dir).unwrap(),
        Arc::new(OtherSealer),
    );
    assert!(
        download(
            &stranger,
            &w,
            &w.ada,
            w.ada_device,
            finished.file.id,
            None,
            None
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn the_same_content_is_stored_once_in_an_org() {
    let w = world().await;
    let files = w.files();
    let body = content(PART_SIZE + 7, 3);
    let first = upload(
        &files,
        &w.ada,
        w.ada_device,
        request(w.space, "a.bin", "application/octet-stream", &body),
        &body,
    )
    .await;
    let second = upload(
        &files,
        &w.ada,
        w.ada_device,
        request(w.space, "b.bin", "application/octet-stream", &body),
        &body,
    )
    .await;
    assert!(second.deduplicated);
    assert_eq!(first.blob, second.blob);
    assert_ne!(first.file.id, second.file.id);
    // Only one copy is on disk: two parts.
    assert_eq!(stored_files(&w.dir).len(), 2);
    assert_eq!(
        download(&files, &w, &w.ada, w.ada_device, second.file.id, None, None)
            .await
            .unwrap(),
        body
    );
}

#[tokio::test]
async fn permissions_hold_at_every_step() {
    let w = world().await;
    let files = w.files();
    let body = content(5000, 4);

    // Ben cannot see the space, so cannot upload into it.
    assert!(matches!(
        files
            .begin_upload(
                &w.ben,
                w.ben_device,
                request(w.space, "x", "text/plain", &body)
            )
            .await,
        Err(FilesError::Store(StoreError::NotFound(_)))
    ));
    // A bad name or type is refused at once, and so is a file over the org's limit.
    assert!(matches!(
        files
            .begin_upload(
                &w.ada,
                w.ada_device,
                request(w.space, "", "text/plain", &body)
            )
            .await,
        Err(FilesError::Store(StoreError::Body(_)))
    ));
    assert!(matches!(
        files
            .begin_upload(
                &w.ada,
                w.ada_device,
                request(w.space, "x", "not a type", &body)
            )
            .await,
        Err(FilesError::Store(StoreError::Body(_)))
    ));
    let mut huge = request(w.space, "x", "text/plain", &body);
    huge.size = 6 * 1024 * 1024 * 1024;
    assert!(matches!(
        files.begin_upload(&w.ada, w.ada_device, huge).await,
        Err(FilesError::Store(StoreError::UploadRefused(_)))
    ));

    // Content that does not match its hash ends the upload.
    let mut wrong = request(w.space, "x.txt", "text/plain", &body);
    wrong.sha256 = [0; 32];
    let begun = files
        .begin_upload(&w.ada, w.ada_device, wrong)
        .await
        .unwrap();
    files
        .put_part(w.org, begun.ticket.as_str(), 0, &body)
        .await
        .unwrap();
    assert!(matches!(
        files.finish_upload(&w.ada, begun.upload.id).await,
        Err(FilesError::Mismatch(_))
    ));
    assert!(files.upload(&w.ada, begun.upload.id).await.is_err());
    assert!(stored_files(&w.dir).is_empty());

    // Only its uploader can see, finish or cancel an upload; a ticket is not a guess.
    let begun = files
        .begin_upload(
            &w.ada,
            w.ada_device,
            request(w.space, "x.txt", "text/plain", &body),
        )
        .await
        .unwrap();
    assert!(files.upload(&w.ben, begun.upload.id).await.is_err());
    assert!(files.finish_upload(&w.ben, begun.upload.id).await.is_err());
    assert!(matches!(
        files.put_part(w.org, &"0".repeat(64), 0, &body).await,
        Err(FilesError::NoTicket)
    ));
    assert!(matches!(
        files.put_part(w.org, "not hex", 0, &body).await,
        Err(FilesError::NoTicket)
    ));
    // Another org's host does not find it.
    assert!(matches!(
        files
            .put_part(OrgId::generate(), begun.ticket.as_str(), 0, &body)
            .await,
        Err(FilesError::NoTicket)
    ));
    files
        .put_part(w.org, begun.ticket.as_str(), 0, &body)
        .await
        .unwrap();
    let file = files
        .finish_upload(&w.ada, begun.upload.id)
        .await
        .unwrap()
        .file;

    // Ben cannot get a ticket for what he cannot view; once he can, he can download, and
    // the ticket stops working when he loses access, or the session ends, or his device is
    // revoked.
    assert!(
        download(&files, &w, &w.ben, w.ben_device, file.id, None, None)
            .await
            .is_err()
    );
    let viewer: RoleName = "coldline.viewer".parse().unwrap();
    let grant = w
        .store
        .grant(&w.ada, file.id, w.ben.actor(), &viewer, None, None)
        .await
        .unwrap();
    assert_eq!(
        download(&files, &w, &w.ben, w.ben_device, file.id, None, None)
            .await
            .unwrap(),
        body
    );
    let session = Uuid::now_v7();
    let (ticket, _, _) = files
        .download_ticket(
            &w.ben,
            w.ben_device,
            session,
            file.id,
            None,
            Rendition::Content,
        )
        .await
        .unwrap();
    w.store.revoke(&w.ada, grant.id).await.unwrap();
    assert!(matches!(
        files
            .open_download(w.org, ticket.as_str(), |s| Some(0..s))
            .await,
        Err(FilesError::NoTicket)
    ));
    w.store
        .grant(&w.ada, file.id, w.ben.actor(), &viewer, None, None)
        .await
        .unwrap();
    assert!(
        files
            .open_download(w.org, ticket.as_str(), |s| Some(0..s))
            .await
            .is_ok()
    );
    files.end_session(w.org, session).await.unwrap();
    assert!(matches!(
        files
            .open_download(w.org, ticket.as_str(), |s| Some(0..s))
            .await,
        Err(FilesError::NoTicket)
    ));
    let (ticket, _, _) = files
        .download_ticket(
            &w.ben,
            w.ben_device,
            Uuid::now_v7(),
            file.id,
            None,
            Rendition::Content,
        )
        .await
        .unwrap();
    w.store.revoke_device(&w.ada, w.ben_device).await.unwrap();
    assert!(matches!(
        files
            .open_download(w.org, ticket.as_str(), |s| Some(0..s))
            .await,
        Err(FilesError::NoTicket)
    ));

    // Nobody sets a file's system fields, nor makes a file except by uploading one; its name
    // can change.
    assert!(matches!(
        w.store
            .update(&w.ada, file.id, file.version, json!({ "size": 1 }))
            .await,
        Err(StoreError::Body(_))
    ));
    assert!(matches!(
        w.store
            .create(
                &w.ada,
                NewObject::new(
                    "coldline.files.file".parse().unwrap(),
                    w.space,
                    json!({ "name": "fake", "size": 1, "media_type": "text/plain", "sha256": "0".repeat(64), "file_version": 1 })
                )
            )
            .await,
        Err(StoreError::Body(_))
    ));
    let renamed = w
        .store
        .update(
            &w.ada,
            file.id,
            file.version,
            json!({ "name": "notes.txt" }),
        )
        .await
        .unwrap();
    assert_eq!(renamed.body["name"], "notes.txt");
}

#[tokio::test]
async fn a_new_version_keeps_the_old_one() {
    let w = world().await;
    let files = w.files();
    let one = content(3000, 5);
    let two = content(4000, 6);
    let first = upload(
        &files,
        &w.ada,
        w.ada_device,
        request(w.space, "doc.bin", "application/octet-stream", &one),
        &one,
    )
    .await;
    let mut again = request(w.space, "doc.bin", "application/octet-stream", &two);
    again.target = UploadTarget::NewVersion {
        file: first.file.id,
    };
    let second = upload(&files, &w.ada, w.ada_device, again, &two).await;
    assert_eq!(second.file.id, first.file.id);
    assert_eq!(second.file.body["file_version"], 2);
    assert_eq!(second.file.body["size"], 4000);
    assert_eq!(
        download(&files, &w, &w.ada, w.ada_device, first.file.id, None, None)
            .await
            .unwrap(),
        two
    );
    assert_eq!(
        download(
            &files,
            &w,
            &w.ada,
            w.ada_device,
            first.file.id,
            Some(1),
            None
        )
        .await
        .unwrap(),
        one
    );
    // Only a file has versions.
    let mut bad = request(w.space, "x", "text/plain", &one);
    bad.target = UploadTarget::NewVersion { file: w.space };
    assert!(files.begin_upload(&w.ada, w.ada_device, bad).await.is_err());
}

#[tokio::test]
async fn an_image_gets_a_thumbnail_and_an_abandoned_upload_is_removed() {
    let w = world().await;
    let files = w.files();
    let image = image::RgbImage::from_fn(1200, 600, |x, y| {
        image::Rgb([x.to_le_bytes()[0], y.to_le_bytes()[0], 90])
    });
    let mut png = Vec::new();
    image::DynamicImage::ImageRgb8(image)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let finished = upload(
        &files,
        &w.ada,
        w.ada_device,
        request(w.space, "photo.png", "image/png", &png),
        &png,
    )
    .await;
    let job = w.file_job().await;
    assert!(matches!(
        job.kind,
        scribant_store::JobKind::Thumbnail { .. }
    ));
    files.run_job(&job).await.unwrap();
    assert!(w.store.finish_job(&job).await.unwrap());
    // Running it again changes nothing.
    files.run_job(&job).await.unwrap();

    let file = w.store.get(&w.ada, finished.file.id).await.unwrap();
    assert_eq!(file.body["thumbnail"], true);
    assert_eq!(
        (file.body["width"].clone(), file.body["height"].clone()),
        (json!(1200), json!(600))
    );
    let (ticket, served, _) = files
        .download_ticket(
            &w.ada,
            w.ada_device,
            Uuid::now_v7(),
            file.id,
            None,
            Rendition::Thumbnail,
        )
        .await
        .unwrap();
    assert_eq!(served.media_type, "image/jpeg");
    let opened = files
        .open_download(w.org, ticket.as_str(), |s| Some(0..s))
        .await
        .unwrap();
    let thumb: Vec<bytes::Bytes> = opened.body.try_collect().await.unwrap();
    let thumb = image::load_from_memory(&thumb.concat()).unwrap();
    assert_eq!((thumb.width(), thumb.height()), (512, 256));

    // An upload left unfinished is removed with its parts when it expires.
    let body = content(PART_SIZE + 1, 7);
    let begun = files
        .begin_upload(
            &w.ada,
            w.ada_device,
            request(w.space, "left.bin", "application/octet-stream", &body),
        )
        .await
        .unwrap();
    files
        .put_part(w.org, begun.ticket.as_str(), 0, &body[..PART_SIZE])
        .await
        .unwrap();
    let before = stored_files(&w.dir).len();
    w.as_superuser(&format!(
        "UPDATE uploads SET expires_at = now() - interval '1 second' WHERE id = '{}'; \
         UPDATE jobs SET run_at = now() - interval '1 second' WHERE kind = 'expire_upload' AND key = '{}'",
        begun.upload.id, begun.upload.id
    ))
    .await;
    let job = w.file_job().await;
    assert!(matches!(job.kind, scribant_store::JobKind::ExpireUpload(_)));
    files.run_job(&job).await.unwrap();
    assert_eq!(stored_files(&w.dir).len(), before - 1);
    assert!(files.upload(&w.ada, begun.upload.id).await.is_err());
}

fn png_of(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbImage::from_fn(width, height, |x, _| {
        image::Rgb([x.to_le_bytes()[0], 40, 90])
    });
    let mut png = Vec::new();
    image::DynamicImage::ImageRgb8(image)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    png
}

fn made(picture: Vec<u8>, pdf: &[u8]) -> Vec<u8> {
    scribant_converter::Reply::Made {
        picture,
        pdf: pdf.to_vec(),
        text: String::new(),
    }
    .encode()
    .unwrap()
}

async fn served(
    files: &Files,
    w: &World,
    file: ObjectId,
    rendition: Rendition,
) -> Option<(String, Vec<u8>)> {
    let (ticket, content, _) = files
        .download_ticket(&w.ada, w.ada_device, Uuid::now_v7(), file, None, rendition)
        .await
        .ok()?;
    let opened = files
        .open_download(w.org, ticket.as_str(), |s| Some(0..s))
        .await
        .unwrap();
    let bytes: Vec<bytes::Bytes> = opened.body.try_collect().await.unwrap();
    Some((content.media_type, bytes.concat()))
}

const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

#[tokio::test]
async fn the_converter_makes_a_pdf_and_an_office_file_a_thumbnail_and_the_office_file_a_preview() {
    let w = world().await;
    let fake = FakeConverter::start(|request| {
        let pdf: &[u8] = match request.kind {
            scribant_converter::Kind::Office => b"%PDF-1.7 the document",
            // A PDF for anything else is not kept.
            _ => b"%PDF-1.7 not wanted",
        };
        made(png_of(800, 1000), pdf)
    });
    let files = w.files().with_converter(fake.socket.clone());

    // A PDF, larger than a part, is sent whole: its first page becomes the thumbnail.
    let report = content(PART_SIZE + 100, 3);
    let pdf = upload(
        &files,
        &w.ada,
        w.ada_device,
        request(w.space, "report.pdf", "application/pdf", &report),
        &report,
    )
    .await;
    let job = w.file_job().await;
    files.run_job(&job).await.unwrap();
    assert!(w.store.finish_job(&job).await.unwrap());
    {
        let sent = fake.sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0.kind, scribant_converter::Kind::Pdf);
        assert_eq!(sent[0].0.extension, "pdf");
        assert_eq!(sent[0].1, report);
    }
    let body = w.store.get(&w.ada, pdf.file.id).await.unwrap().body;
    assert_eq!(body["thumbnail"], true);
    assert_eq!(
        (body["width"].clone(), body["height"].clone()),
        (json!(800), json!(1000))
    );
    let (media_type, thumb) = served(&files, &w, pdf.file.id, Rendition::Thumbnail)
        .await
        .unwrap();
    assert_eq!(media_type, "image/jpeg");
    let thumb = image::load_from_memory(&thumb).unwrap();
    assert_eq!(
        (thumb.width(), thumb.height()),
        (410, 512),
        "decoded again, at most 512 a side"
    );
    assert!(
        served(&files, &w, pdf.file.id, Rendition::Preview)
            .await
            .is_none()
    );

    // An Office file also keeps the PDF made of it, as its preview.
    let letter = content(4000, 4);
    let docx = upload(
        &files,
        &w.ada,
        w.ada_device,
        request(w.space, "letter.docx", DOCX, &letter),
        &letter,
    )
    .await;
    let job = w.file_job().await;
    files.run_job(&job).await.unwrap();
    assert!(w.store.finish_job(&job).await.unwrap());
    assert_eq!(fake.sent.lock().unwrap()[1].0.extension, "docx");
    let (media_type, preview) = served(&files, &w, docx.file.id, Rendition::Preview)
        .await
        .unwrap();
    assert_eq!(media_type, "application/pdf");
    assert_eq!(preview, b"%PDF-1.7 the document");
    assert!(
        served(&files, &w, docx.file.id, Rendition::Thumbnail)
            .await
            .is_some()
    );
    // Someone who cannot view the file cannot have its preview either.
    assert!(
        files
            .download_ticket(
                &w.ben,
                w.ben_device,
                Uuid::now_v7(),
                docx.file.id,
                None,
                Rendition::Preview
            )
            .await
            .is_err()
    );
    // Running the job again sends nothing.
    files.run_job(&job).await.unwrap();
    assert_eq!(fake.sent.lock().unwrap().len(), 2);

    // A second version gets its own preview; restoring the first brings back its preview,
    // with nothing sent again.
    let redraft = content(5000, 9);
    let mut again = request(w.space, "letter.docx", DOCX, &redraft);
    again.target = UploadTarget::NewVersion { file: docx.file.id };
    upload(&files, &w.ada, w.ada_device, again, &redraft).await;
    let job = w.file_job().await;
    files.run_job(&job).await.unwrap();
    assert!(w.store.finish_job(&job).await.unwrap());
    assert_eq!(fake.sent.lock().unwrap().len(), 3);
    w.store
        .restore_file_version(&w.ada, docx.file.id, 1)
        .await
        .unwrap();
    let (_, restored) = served(&files, &w, docx.file.id, Rendition::Preview)
        .await
        .unwrap();
    assert_eq!(restored, b"%PDF-1.7 the document");
    let current = w.store.get(&w.ada, docx.file.id).await.unwrap().body;
    assert_eq!(current["file_version"], 3);
    assert_eq!(current["thumbnail"], true);
    assert_eq!(fake.sent.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn what_the_converter_sends_is_checked_and_without_one_only_images_have_previews() {
    let w = world().await;
    // A converter taken over by a file: what it sends is not a picture, and its PDF is not one.
    let fake =
        FakeConverter::start(|_| made(b"<script>not a picture</script>".to_vec(), b"MZ\x90\x00"));
    let files = w.files().with_converter(fake.socket.clone());
    let letter = content(4000, 5);
    let docx = upload(
        &files,
        &w.ada,
        w.ada_device,
        request(w.space, "letter.docx", DOCX, &letter),
        &letter,
    )
    .await;
    let job = w.file_job().await;
    files.run_job(&job).await.unwrap();
    assert!(w.store.finish_job(&job).await.unwrap());
    assert_eq!(fake.sent.lock().unwrap().len(), 1);
    let body = w.store.get(&w.ada, docx.file.id).await.unwrap().body;
    assert_ne!(body["thumbnail"], true);
    assert!(
        served(&files, &w, docx.file.id, Rendition::Thumbnail)
            .await
            .is_none()
    );
    assert!(
        served(&files, &w, docx.file.id, Rendition::Preview)
            .await
            .is_none()
    );

    // A file the converter could make nothing of has no preview, and the job is done.
    let fake = FakeConverter::start(|_| {
        scribant_converter::Reply::NotMade("not a document".into())
            .encode()
            .unwrap()
    });
    let files = w.files().with_converter(fake.socket.clone());
    let clip = content(2000, 6);
    upload(
        &files,
        &w.ada,
        w.ada_device,
        request(w.space, "clip.mp4", "video/mp4", &clip),
        &clip,
    )
    .await;
    let job = w.file_job().await;
    files.run_job(&job).await.unwrap();
    assert_eq!(
        fake.sent.lock().unwrap()[0].0.kind,
        scribant_converter::Kind::Video
    );
    assert!(w.store.finish_job(&job).await.unwrap());

    // A converter that is down fails the job, to be tried again.
    let down = w.files().with_converter(short_socket());
    let deck = content(3000, 7);
    upload(
        &down,
        &w.ada,
        w.ada_device,
        request(w.space, "deck.pdf", "application/pdf", &deck),
        &deck,
    )
    .await;
    let job = w.file_job().await;
    assert!(matches!(
        down.run_job(&job).await,
        Err(FilesError::Converter(_))
    ));
    // With no converter at all, it has no preview, and that is not a failure; nor is a socket
    // whose folder is missing, as in an install from before previews.
    w.files()
        .with_converter(short_socket().join("converter.sock"))
        .run_job(&job)
        .await
        .unwrap();
    w.files().run_job(&job).await.unwrap();
    assert!(w.store.finish_job(&job).await.unwrap());

    // A file no preview is made of queues no job; nor does one too large to convert.
    let zip = content(100, 8);
    upload(
        &files,
        &w.ada,
        w.ada_device,
        request(w.space, "a.zip", "application/zip", &zip),
        &zip,
    )
    .await;
    assert!(
        w.store
            .claim_job(std::time::Duration::from_mins(1))
            .await
            .unwrap()
            .is_none_or(|job| !job.kind.is_for_files())
    );
}

/// Types for a conversation between Ada and Ben whose posts carry files, as Chat's messages do.
const POSTS: &str = r#"
[type."att.conversation"]
version = 1
parents = ["coldline.space"]
capabilities = { container = ["att.post"] }

[type."att.conversation".fields]
members = { kind = "list", of = { kind = "principal" }, grants = "coldline.contributor" }

[type."att.post"]
version = 1
parents = ["att.conversation"]

[type."att.post".fields]
body      = { kind = "rich_text" }
files     = { kind = "list", of = { kind = "file" }, max = 20 }
forwarded = { kind = "ref", passes_attachments = true }
"#;

fn showing(file: ObjectId) -> serde_json::Value {
    json!({
        "type": "doc",
        "content": [{ "type": "paragraph", "content": [
            { "type": "text", "text": "see " },
            { "type": "image", "attrs": { "file": file.to_string(), "alt": "plan" } },
        ]}],
    })
}

fn words(text: &str) -> serde_json::Value {
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": text }] }] })
}

/// An upload into the Attachments container, as a file to attach with the id the client chose.
fn attachment(container: ObjectId, id: ObjectId, name: &str, body: &[u8]) -> UploadRequest {
    UploadRequest {
        target: UploadTarget::NewFile {
            parent: container,
            id: Some(id),
        },
        ..request(container, name, "text/plain", body)
    }
}

#[tokio::test]
async fn a_file_to_attach_is_made_with_the_id_its_client_chose_and_is_its_uploaders_alone() {
    let w = world().await;
    let files = w.files();
    let container = w.store.attachments_container(&w.ada).await.unwrap().id;
    let chosen = ObjectId::generate();
    let body = content(3000, 7);

    // Ben may not claim the id while Ada's upload holds it.
    let begun = files
        .begin_upload(
            &w.ada,
            w.ada_device,
            attachment(container, chosen, "plan.txt", &body),
        )
        .await
        .unwrap();
    assert!(matches!(
        files
            .begin_upload(
                &w.ben,
                w.ben_device,
                attachment(container, chosen, "x.txt", &body)
            )
            .await,
        Err(FilesError::Store(StoreError::BadObjectId(_)))
    ));
    // Nor may Ada begin a second upload of the same file while the first is under way.
    assert!(matches!(
        files
            .begin_upload(
                &w.ada,
                w.ada_device,
                attachment(container, chosen, "plan.txt", &body)
            )
            .await,
        Err(FilesError::Store(StoreError::UploadRefused(_)))
    ));
    files
        .put_part(w.org, begun.ticket.as_str(), 0, &body)
        .await
        .unwrap();
    let finished = files.finish_upload(&w.ada, begun.upload.id).await.unwrap();
    assert_eq!(
        finished.file.id, chosen,
        "made with the id the client chose"
    );
    assert_eq!(finished.file.parent, Some(container));

    // Only Ada sees it until it is attached.
    assert!(w.store.get(&w.ada, chosen).await.is_ok());
    assert!(matches!(
        w.store.get(&w.ben, chosen).await,
        Err(StoreError::NotFound(_))
    ));
    // An id that is taken, or not a v7 id, is refused.
    for taken in [
        chosen,
        ObjectId::from_uuid(Uuid::from_u128(0x0192_0000_0000_4000_8000_0000_0000_0001)),
    ] {
        assert!(matches!(
            files
                .begin_upload(
                    &w.ada,
                    w.ada_device,
                    attachment(container, taken, "again.txt", &body)
                )
                .await,
            Err(FilesError::Store(StoreError::BadObjectId(_)))
        ));
    }
}

#[tokio::test]
async fn the_files_a_body_names_are_attached_to_it_or_nothing_is_written() {
    let w = world().await;
    let files = w.files();
    let ns: scribant_model::Namespace = "att".parse().unwrap();
    w.store.register_types(&w.ada, &ns, POSTS).await.unwrap();
    let container = w.store.attachments_container(&w.ada).await.unwrap().id;
    let talk = w
        .store
        .create(
            &w.ada,
            NewObject::new(
                "att.conversation".parse().unwrap(),
                w.space,
                json!({ "members": [w.ben.actor().to_string()] }),
            ),
        )
        .await
        .unwrap();
    let mut made = Vec::new();
    for (seed, name) in [(1, "plan.txt"), (2, "photo.txt"), (3, "extra.txt")] {
        let body = content(1000, seed);
        let id = ObjectId::generate();
        upload(
            &files,
            &w.ada,
            w.ada_device,
            attachment(container, id, name, &body),
            &body,
        )
        .await;
        made.push(id);
    }
    let [plan, photo, extra] = made[..] else {
        unreachable!()
    };
    let sees = async |who: &PermissionContext, id: ObjectId| w.store.get(who, id).await.is_ok();
    assert!(!sees(&w.ben, plan).await);

    // A file in a file field, and one shown as an image, are attached as the post is made.
    let post = w
        .store
        .create(
            &w.ada,
            NewObject::new(
                "att.post".parse().unwrap(),
                talk.id,
                json!({ "body": showing(photo), "files": [plan.to_string()] }),
            ),
        )
        .await
        .unwrap();
    assert!(sees(&w.ben, plan).await, "a reader opens the attachment");
    assert!(sees(&w.ben, photo).await, "a reader sees the image");
    // As Viewer: Ben can download it, but not change it.
    assert!(
        files
            .download_ticket(
                &w.ben,
                w.ben_device,
                Uuid::now_v7(),
                plan,
                None,
                Rendition::Content
            )
            .await
            .is_ok()
    );

    // An edit attaches what it adds and lets go of what it drops.
    let post = w
        .store
        .update(
            &w.ada,
            post.id,
            post.version,
            json!({ "files": [extra.to_string()] }),
        )
        .await
        .unwrap();
    assert!(
        !sees(&w.ben, plan).await,
        "a dropped file is no longer shared"
    );
    assert!(sees(&w.ben, extra).await);
    assert!(sees(&w.ben, photo).await, "the image is still in the words");
    let post = w
        .store
        .update(
            &w.ada,
            post.id,
            post.version,
            json!({ "body": words("never mind") }),
        )
        .await
        .unwrap();
    assert!(
        !sees(&w.ben, photo).await,
        "taking the image out unattaches it"
    );
    let _ = post;

    // Ben may view Ada's extra file, but not share it: naming it refuses his post whole.
    let refused = w
        .store
        .create(
            &w.ben,
            NewObject::new(
                "att.post".parse().unwrap(),
                talk.id,
                json!({ "body": showing(extra) }),
            ),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(&refused, StoreError::NotShareable { file, name } if *file == extra && name == "extra.txt"),
        "{refused:?}"
    );
    let posts = w.store.children(&w.ben, talk.id, false).await.unwrap();
    assert_eq!(posts.len(), 1, "nothing of Ben's was posted");
    // A file he was never shown is not found at all.
    assert!(matches!(
        w.store
            .create(
                &w.ben,
                NewObject::new(
                    "att.post".parse().unwrap(),
                    talk.id,
                    json!({ "files": [plan.to_string()] }),
                ),
            )
            .await,
        Err(StoreError::Reference { .. })
    ));

    // A forward of Ada's post passes on what it attaches: Ben may attach the extra file,
    // though he may not share it, and Cy, who reads only the forward, can then open it.
    let cy_id = w.store.create_user(&w.ada, "Cy").await.unwrap();
    let cy = PermissionContext::new(w.org, cy_id);
    let elsewhere = w
        .store
        .create(
            &w.ada,
            NewObject::new(
                "att.conversation".parse().unwrap(),
                w.space,
                json!({ "members": [w.ben.actor().to_string(), cy_id.to_string()] }),
            ),
        )
        .await
        .unwrap();
    assert!(!sees(&cy, extra).await);
    let forward = w
        .store
        .create(
            &w.ben,
            NewObject::new(
                "att.post".parse().unwrap(),
                elsewhere.id,
                json!({ "forwarded": post.id.to_string(), "files": [extra.to_string()] }),
            ),
        )
        .await
        .unwrap();
    assert!(
        sees(&cy, extra).await,
        "the forward's reader opens what it carries"
    );
    // Only what the forwarded post attaches: Ben may not pass on anything else by naming it.
    w.store
        .grant(
            &w.ada,
            photo,
            w.ben.actor(),
            &"coldline.viewer".parse().unwrap(),
            None,
            None,
        )
        .await
        .unwrap();
    let photo_shown = w
        .store
        .update(
            &w.ben,
            forward.id,
            forward.version,
            json!({ "files": [extra.to_string(), photo.to_string()] }),
        )
        .await;
    assert!(
        matches!(photo_shown, Err(StoreError::NotShareable { file, .. }) if file == photo),
        "Ben sees the photo, but it is not on Ada's post, so it is not his to pass on"
    );
}

/// Secrets an org keeps, such as DKIM keys (spec 6.8), are sealed under the org's key, which is
/// made the first time it is needed, and open again from a new service that has only the
/// store and the sealer, as after a restart.
#[tokio::test]
async fn a_secret_sealed_under_the_org_key_opens_after_a_restart() {
    let w = world().await;
    let thing = Uuid::now_v7();
    let (version, sealed) = w
        .files()
        .seal_secret(w.org, "dkim", thing, b"private key")
        .await
        .unwrap();
    assert_eq!(version, 1);
    assert!(!sealed.windows(11).any(|s| s == b"private key"));
    let again = w.files();
    assert_eq!(
        *again
            .open_secret(w.org, version, "dkim", thing, &sealed)
            .await
            .unwrap(),
        b"private key"
    );
    assert!(
        again
            .open_secret(w.org, version, "dkim", Uuid::now_v7(), &sealed)
            .await
            .is_err()
    );
    assert!(matches!(
        again.open_secret(w.org, 2, "dkim", thing, &sealed).await,
        Err(FilesError::Key(_))
    ));
    // The same key seals the next secret.
    let (next, _) = again
        .seal_secret(w.org, "dkim", Uuid::now_v7(), b"another")
        .await
        .unwrap();
    assert_eq!(next, 1);
}

#[tokio::test]
async fn mail_from_outside_is_sealed_readable_by_its_recipient_and_kept_once() {
    let w = world().await;
    let files = w.files();
    // Content past one part, so it is stored in several.
    let pdf = content(PART_SIZE + 1000, 7);
    let original = files
        .seal_received(
            w.org,
            "message.eml",
            "message/rfc822",
            b"From: g@outside.example\r\n\r\nhi",
        )
        .await
        .unwrap();
    let invoice = files
        .seal_received(w.org, "invoice.pdf", "application/pdf", &pdf)
        .await
        .unwrap();
    // Ben's address on a verified domain.
    w.store
        .add_mail_domain(
            &w.ada,
            &scribant_store::NewMailDomain {
                id: Uuid::now_v7(),
                name: "acme.example".into(),
                dkim: scribant_store::NewDkimKey {
                    selector: "scribant-202612".into(),
                    public_key: vec![0x30, 1, 2, 3],
                    sealed: vec![7; 40],
                    key_version: 1,
                },
            },
        )
        .await
        .unwrap();
    w.store
        .record_mail_domain_check(&w.ada, "acme.example", &json!({}), true)
        .await
        .unwrap();
    w.store
        .add_mail_address(
            &w.ada,
            "ben@acme.example",
            scribant_store::AddressTarget::User(w.ben.actor()),
        )
        .await
        .unwrap();
    let message =
        |original: scribant_store::ReceivedFile, attachments| scribant_store::ReceivedMail {
            from: scribant_store::Named {
                address: "grace@outside.example".parse().unwrap(),
                name: None,
            },
            to: vec![],
            cc: vec![],
            reply_to: Vec::new(),
            recipients: vec!["ben@acme.example".parse().unwrap()],
            subject: "Invoice".into(),
            body: scribant_model::rich_text::from_plain("Attached.").0,
            message_id: None,
            answers: vec![],
            checks: String::new(),
            quarantine: None,
            original,
            html: None,
            remote_images: Vec::new(),
            attachments,
            more_attachments: 0,
            automatic: false,
        };
    let received = files
        .receive_mail(w.org, message(original.clone(), vec![invoice.clone()]))
        .await
        .unwrap();
    let attached: ObjectId = received.item.body["attachments"][0]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    // Ben reads it back whole; on disk it is sealed; Ada, whom it did not reach, cannot.
    assert_eq!(
        download(&files, &w, &w.ben, w.ben_device, attached, None, None)
            .await
            .unwrap(),
        pdf
    );
    assert!(
        stored_files(&w.dir)
            .iter()
            .all(|(_, bytes)| !bytes.windows(64).any(|s| s == &pdf[..64]))
    );
    assert!(
        download(&files, &w, &w.ada, w.ada_device, attached, None, None)
            .await
            .is_err()
    );

    // The same content again is kept once: the new blobs are removed.
    let before = stored_files(&w.dir).len();
    let again_original = files
        .seal_received(
            w.org,
            "message.eml",
            "message/rfc822",
            b"From: g@outside.example\r\n\r\nhi",
        )
        .await
        .unwrap();
    let again_invoice = files
        .seal_received(w.org, "invoice.pdf", "application/pdf", &pdf)
        .await
        .unwrap();
    let again = files
        .receive_mail(w.org, message(again_original, vec![again_invoice]))
        .await
        .unwrap();
    assert_eq!(again.duplicates.len(), 2);
    assert_eq!(stored_files(&w.dir).len(), before);

    // Refused mail leaves no blob behind.
    let refused_original = files
        .seal_received(w.org, "message.eml", "message/rfc822", b"another message")
        .await
        .unwrap();
    let mut refused = message(refused_original, vec![]);
    refused.recipients = vec!["nobody@acme.example".parse().unwrap()];
    assert!(matches!(
        files.receive_mail(w.org, refused).await,
        Err(FilesError::Store(StoreError::MailRefused(_)))
    ));
    assert_eq!(stored_files(&w.dir).len(), before);
}

/// The text kept of each version of `file`, oldest first: `None` until it has been read.
async fn texts(w: &World, file: ObjectId) -> Vec<Option<String>> {
    let pool = sqlx::PgPool::connect(&w.admin_url).await.unwrap();
    sqlx::query_scalar("SELECT text FROM file_versions WHERE file_id = $1 ORDER BY version")
        .bind(file.as_uuid())
        .fetch_all(&pool)
        .await
        .unwrap()
}

/// Decision 0114: the job that makes a preview reads the text too, once: a PDF's from the
/// converter, plain text here; a file with no text keeps none, and an image is never sent.
#[tokio::test]
async fn the_preview_job_reads_a_files_text_once() {
    let w = world().await;
    let fake = FakeConverter::start(|request| {
        let text = match request.kind {
            scribant_converter::Kind::Pdf => "Quarterly numbers\0 for the board",
            _ => "",
        };
        scribant_converter::Reply::Made {
            picture: png_of(80, 100),
            pdf: Vec::new(),
            text: text.into(),
        }
        .encode()
        .unwrap()
    });
    let files = w.files().with_converter(fake.socket.clone());

    // A PDF: its text comes with its picture, NUL and all taken out.
    let report = content(3000, 3);
    let pdf = upload(
        &files,
        &w.ada,
        w.ada_device,
        request(w.space, "report.pdf", "application/pdf", &report),
        &report,
    )
    .await;
    let job = w.file_job().await;
    files.run_job(&job).await.unwrap();
    assert!(w.store.finish_job(&job).await.unwrap());
    assert_eq!(
        texts(&w, pdf.file.id).await,
        [Some("Quarterly numbers for the board".to_owned())]
    );
    assert_eq!(
        w.store.get(&w.ada, pdf.file.id).await.unwrap().body["thumbnail"],
        true
    );
    files.run_job(&job).await.unwrap();
    assert_eq!(fake.sent.lock().unwrap().len(), 1, "read once");

    // Plain text is read here, never sent; only its start is kept.
    let mut notes = "The keeper’s log. ".repeat(70_000).into_bytes();
    notes.truncate(1_200_000);
    let txt = upload(
        &files,
        &w.ada,
        w.ada_device,
        request(w.space, "log.txt", "text/plain", &notes),
        &notes,
    )
    .await;
    let job = w.file_job().await;
    files.run_job(&job).await.unwrap();
    assert!(w.store.finish_job(&job).await.unwrap());
    let kept = texts(&w, txt.file.id).await.remove(0).unwrap();
    assert!(kept.starts_with("The keeper’s log. The keeper’s log."));
    assert!(kept.len() <= scribant_model::preview::MAX_TEXT);
    assert!(kept.len() > scribant_model::preview::MAX_TEXT - 4);
    assert_eq!(fake.sent.lock().unwrap().len(), 1);

    // An image is decoded here, and has no text to read.
    let picture = png_of(20, 20);
    let png = upload(
        &files,
        &w.ada,
        w.ada_device,
        request(w.space, "pic.png", "image/png", &picture),
        &picture,
    )
    .await;
    let job = w.file_job().await;
    files.run_job(&job).await.unwrap();
    assert!(w.store.finish_job(&job).await.unwrap());
    assert_eq!(texts(&w, png.file.id).await, [None]);
    assert_eq!(fake.sent.lock().unwrap().len(), 1);
}

/// Claims jobs until the org's trash purge comes up, running the others on the way.
async fn purge_job(w: &World, files: &Files) -> scribant_store::Job {
    loop {
        let job = w.next_job().await;
        if matches!(job.kind, scribant_store::JobKind::PurgeTrash) {
            return job;
        }
        if job.kind.is_for_files() {
            files.run_job(&job).await.unwrap();
        } else {
            w.store.run_job(&job).await.unwrap();
        }
        w.store.finish_job(&job).await.unwrap();
    }
}

/// Spec 4.7: what has been in the trash for longer than the org's trash period is purged. Its
/// body, its history and its files go, with the bytes nothing else holds, and a tombstone
/// stays. A file a post carried goes with the last post that carries it. A legal hold keeps
/// what it is on.
#[tokio::test]
async fn the_trash_is_emptied_after_its_period_and_the_bytes_go_with_it() {
    let w = world().await;
    let files = w.files();
    let ns: scribant_model::Namespace = "att".parse().unwrap();
    w.store.register_types(&w.ada, &ns, POSTS).await.unwrap();
    let container = w.store.attachments_container(&w.ada).await.unwrap().id;
    let talk = w
        .store
        .create(
            &w.ada,
            NewObject::new(
                "att.conversation".parse().unwrap(),
                w.space,
                json!({ "members": [w.ben.actor().to_string()] }),
            ),
        )
        .await
        .unwrap();
    let binary = "application/octet-stream";

    // A report with two versions, and a copy whose content is its first version's.
    let (one, two) = (content(3000, 21), content(4000, 22));
    let report = upload(
        &files,
        &w.ada,
        w.ada_device,
        request(w.space, "report.bin", binary, &one),
        &one,
    )
    .await
    .file
    .id;
    let mut again = request(w.space, "report.bin", binary, &two);
    again.target = UploadTarget::NewVersion { file: report };
    upload(&files, &w.ada, w.ada_device, again, &two).await;
    let copy = upload(
        &files,
        &w.ada,
        w.ada_device,
        request(w.space, "copy.bin", binary, &one),
        &one,
    )
    .await
    .file
    .id;
    // Another file, on which a legal hold will be.
    let kept_body = content(500, 23);
    let held = upload(
        &files,
        &w.ada,
        w.ada_device,
        request(w.space, "held.bin", binary, &kept_body),
        &kept_body,
    )
    .await
    .file
    .id;

    // Two posts: the first carries a plan and a photo, the second the photo too.
    let mut carried = Vec::new();
    for (seed, name) in [(24, "plan.bin"), (25, "photo.bin")] {
        let body = content(1000, seed);
        let id = ObjectId::generate();
        let mut req = attachment(container, id, name, &body);
        req.media_type = binary.into();
        upload(&files, &w.ada, w.ada_device, req, &body).await;
        carried.push(id);
    }
    let [plan, photo] = carried[..] else {
        unreachable!()
    };
    let post = async |files: Vec<ObjectId>| {
        let files: Vec<String> = files.iter().map(ToString::to_string).collect();
        w.store
            .create(
                &w.ada,
                NewObject::new(
                    "att.post".parse().unwrap(),
                    talk.id,
                    json!({ "body": words("see these"), "files": files }),
                ),
            )
            .await
            .unwrap()
    };
    let first = post(vec![plan, photo]).await;
    let second = post(vec![photo]).await;
    // The first post is edited once, so it has a history.
    let first = w
        .store
        .update(
            &w.ada,
            first.id,
            first.version,
            json!({ "body": words("see") }),
        )
        .await
        .unwrap();

    let mut admin = sqlx::PgConnection::connect(&w.admin_url).await.unwrap();
    let count = async |admin: &mut sqlx::PgConnection, sql: &'static str| -> i64 {
        sqlx::query_scalar(sql).fetch_one(admin).await.unwrap()
    };
    let states = async |admin: &mut sqlx::PgConnection, ids: &[ObjectId]| -> Vec<String> {
        let mut found = Vec::new();
        for id in ids {
            found.push(
                sqlx::query_scalar("SELECT state FROM objects WHERE id = $1")
                    .bind(id.as_uuid())
                    .fetch_one(&mut *admin)
                    .await
                    .unwrap(),
            );
        }
        found
    };

    // The report, the held file and the first post go to the trash. Nothing is due yet.
    for id in [report, held, first.id] {
        let version = w.store.get(&w.ada, id).await.unwrap().version;
        w.store.trash(&w.ada, id, version).await.unwrap();
    }
    let job = purge_job(&w, &files).await;
    files.run_job(&job).await.unwrap();
    assert_eq!(
        states(&mut admin, &[report, held, first.id]).await,
        ["trashed", "trashed", "trashed"]
    );
    let on_disk = stored_files(&w.dir).len();
    let blobs = count(&mut admin, "SELECT count(*) FROM blobs").await;

    // Thirty-one days on, with a hold on one of them.
    w.as_superuser(&format!(
        "UPDATE objects SET trashed_at = trashed_at - interval '31 days' WHERE state = 'trashed'; \
         UPDATE objects SET legal_hold = true WHERE id = '{held}'"
    ))
    .await;
    files.run_job(&job).await.unwrap();
    assert_eq!(
        states(
            &mut admin,
            &[report, first.id, plan, held, photo, copy, second.id]
        )
        .await,
        [
            "purged", "purged", "purged", "trashed", "live", "live", "live"
        ]
    );
    // Tombstones: no body, and who trashed each and when it was purged.
    assert_eq!(
        count(
            &mut admin,
            "SELECT count(*) FROM objects WHERE state = 'purged' AND body = '{}'::jsonb \
             AND purged_at IS NOT NULL AND trashed_by IS NOT NULL AND trash_root IS NOT NULL"
        )
        .await,
        3
    );
    // Their versions, their history and their links are gone.
    for sql in [
        "SELECT count(*) FROM file_versions v JOIN objects o ON o.id = v.file_id WHERE o.state = 'purged'",
        "SELECT count(*) FROM object_versions v JOIN objects o ON o.id = v.object_id WHERE o.state = 'purged'",
        "SELECT count(*) FROM links l JOIN objects o ON o.id IN (l.source_id, l.target_id) WHERE o.state = 'purged'",
        "SELECT count(*) FROM object_fields f JOIN objects o ON o.id = f.object_id WHERE o.state = 'purged'",
    ] {
        assert_eq!(count(&mut admin, sql).await, 0, "{sql}");
    }
    // The report's second version and the plan were held by nothing else: their blobs and
    // their bytes are gone. Its first version's content is the copy's, and stays.
    assert_eq!(
        count(&mut admin, "SELECT count(*) FROM blobs").await,
        blobs - 2
    );
    assert_eq!(stored_files(&w.dir).len(), on_disk - 2);
    assert_eq!(
        download(&files, &w, &w.ada, w.ada_device, copy, None, None)
            .await
            .unwrap(),
        one
    );
    // The photo is still the second post's, for its readers too.
    assert!(
        download(&files, &w, &w.ben, w.ben_device, photo, None, None)
            .await
            .is_ok()
    );
    // Each purge is audited, and what is purged does not come back.
    assert_eq!(
        count(
            &mut admin,
            "SELECT count(*) FROM audit.log WHERE action = 'purge'"
        )
        .await,
        3
    );
    assert!(
        w.store
            .restore(&w.ada, first.id, first.version + 2)
            .await
            .is_err()
    );
    assert!(w.store.restore(&w.ada, report, 5).await.is_err());

    // Running it again changes nothing. The hold lifted, the held file goes; and the second
    // post takes the photo with it, now that nothing else carries it.
    files.run_job(&job).await.unwrap();
    assert_eq!(
        count(&mut admin, "SELECT count(*) FROM blobs").await,
        blobs - 2
    );
    w.store
        .trash(&w.ada, second.id, second.version)
        .await
        .unwrap();
    w.as_superuser(&format!(
        "UPDATE objects SET trashed_at = trashed_at - interval '31 days' WHERE state = 'trashed'; \
         UPDATE objects SET legal_hold = false WHERE id = '{held}'"
    ))
    .await;
    files.run_job(&job).await.unwrap();
    assert_eq!(
        states(&mut admin, &[held, second.id, photo, copy]).await,
        ["purged", "purged", "purged", "live"]
    );
    assert_eq!(
        count(&mut admin, "SELECT count(*) FROM blobs").await,
        blobs - 4
    );
    assert_eq!(stored_files(&w.dir).len(), on_disk - 4);

    // A shorter trash period takes what a longer one would keep.
    let version = w.store.get(&w.ada, copy).await.unwrap().version;
    w.store.trash(&w.ada, copy, version).await.unwrap();
    w.as_superuser(
        "UPDATE objects SET trashed_at = trashed_at - interval '8 days' WHERE state = 'trashed'",
    )
    .await;
    files.run_job(&job).await.unwrap();
    assert_eq!(states(&mut admin, &[copy]).await, ["trashed"]);
    w.store
        .set_policy(&w.ada, scribant_store::Policy::TrashDays(7))
        .await
        .unwrap();
    files.run_job(&job).await.unwrap();
    assert_eq!(states(&mut admin, &[copy]).await, ["purged"]);
    assert_eq!(
        count(&mut admin, "SELECT count(*) FROM blobs").await,
        blobs - 5
    );
    assert!(matches!(
        w.store
            .set_policy(&w.ada, scribant_store::Policy::TrashDays(5))
            .await,
        Err(scribant_store::StoreError::PolicyRefused(_))
    ));
}
