//! Phase 1 step 6, from the client: an upload cut off halfway resumes, after the network comes
//! back and after the app restarts, and a downloaded file is cached so that it reveals nothing
//! on disk (spec 5.9, 5.11, decision 0031).
//!
//! The client runs as the app runs it, against a real server and a real PostgreSQL in Docker.
//! A proxy between them cuts the network in the middle of a part.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use std::path::Path;

use common::client::{Device, enrol, eventually, live, offline, open, server_space};
use common::proxy::Proxy;
use common::world;
use scribant_client_core::Account;
use scribant_client_core::view::UploadStatus;
use sha2::{Digest as _, Sha256};

const PART: usize = 8 * 1024 * 1024;

fn content(n: usize) -> Vec<u8> {
    (0..n)
        .map(|i| (i.wrapping_mul(131) ^ (i >> 11)).to_le_bytes()[0])
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Every file under `dir`, with its contents.
fn files_under(dir: &Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(files_under(&path));
        } else if let Ok(bytes) = std::fs::read(&path) {
            out.push((path, bytes));
        }
    }
    out
}

/// Waits for the file named `name` in `space` to arrive by sync, and returns its id.
async fn arrived(account: &Account, space: &str, name: &str) -> (String, serde_json::Value) {
    eventually("the file to arrive", || async {
        account
            .children(space, false)
            .await
            .unwrap()
            .into_iter()
            .find(|o| o.type_name == "coldline.files.file" && o.body["name"] == name)
            .map(|o| (o.id, o.body))
    })
    .await
}

/// A copy is uploaded from the cache: its source, a photo the picker wrote to a temporary
/// folder, may go as soon as it is queued (decision 0150).
#[tokio::test]
async fn an_upload_of_a_copy_finishes_after_its_source_is_gone() {
    let w = world().await;
    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, w.server.addr(), &w.ada_code, w.ada.actor()).await;
    live(&account).await;
    let space = server_space(&w, "Files").await.to_string();
    // The device keeps it once it is opened (decision 0184).
    open(&account, space.parse().unwrap()).await;

    let body = content(PART + 1000);
    let folder = w.dir.join("picked");
    std::fs::create_dir_all(&folder).unwrap();
    let source = folder.join("IMG_0001.HEIC");
    std::fs::write(&source, &body).unwrap();
    let upload = account
        .upload_copy(&space, source.to_str().unwrap(), None)
        .await
        .unwrap();
    std::fs::remove_dir_all(&folder).unwrap();

    let views = account.uploads().await.unwrap();
    assert!(views.iter().any(|v| v.id == upload), "it is queued");
    eventually("the upload to finish", || async {
        account.uploads().await.unwrap().is_empty().then_some(())
    })
    .await;
    let (_file, file_body) = arrived(&account, &space, "IMG_0001.HEIC").await;
    assert_eq!(file_body["size"], body.len());
    assert_eq!(file_body["sha256"], hex(&Sha256::digest(&body)));
}

/// A folder made and a file put in it while offline both arrive: the file waits for its folder.
#[tokio::test]
async fn a_file_put_in_a_space_made_offline_follows_it() {
    let w = world().await;
    let proxy = Proxy::start(w.server.addr()).await;
    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, proxy.addr(), &w.ada_code, w.ada.actor()).await;
    live(&account).await;
    proxy.cut();
    offline(&account).await;

    let space = account.create_space("Plans", None, true).await.unwrap();
    let source = w.dir.join("plan.bin");
    std::fs::write(&source, content(1000)).unwrap();
    account
        .upload_file(&space, source.to_str().unwrap(), None)
        .await
        .unwrap();

    proxy.restore();
    live(&account).await;
    eventually("the upload to finish", || async {
        let uploads = account.uploads().await.unwrap();
        assert!(
            uploads.iter().all(|u| u.status != UploadStatus::Failed),
            "the upload was refused: {uploads:?}"
        );
        uploads.is_empty().then_some(())
    })
    .await;
    open(&account, space.parse().unwrap()).await;
    arrived(&account, &space, "plan.bin").await;
}

#[tokio::test]
async fn an_upload_cut_off_halfway_resumes_and_its_download_is_sealed_on_disk() {
    let w = world().await;
    let proxy = Proxy::start(w.server.addr()).await;
    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, proxy.addr(), &w.ada_code, w.ada.actor()).await;
    live(&account).await;
    let space = server_space(&w, "Files").await.to_string();
    // The device keeps it once it is opened (decision 0184).
    open(&account, space.parse().unwrap()).await;

    let body = content(2 * PART + 1000);
    let source = w.dir.join("plan.bin");
    std::fs::write(&source, &body).unwrap();

    // The network fails halfway through the second part.
    proxy.cut_after(u64::try_from(PART + PART / 2).unwrap());
    let upload = account
        .upload_file(&space, source.to_str().unwrap(), None)
        .await
        .unwrap();
    eventually("the network to fail", || async {
        proxy.is_cut().then_some(())
    })
    .await;
    offline(&account).await;
    let views = account.uploads().await.unwrap();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].id, upload);
    assert_eq!(views[0].status, UploadStatus::Sending);
    assert_eq!(
        views[0].sent,
        u64::try_from(PART).unwrap(),
        "only the first part arrived"
    );
    assert_eq!(views[0].media_type, "application/octet-stream");

    // The app quits while offline, and starts again; the upload carries on from its ticket.
    drop(account);
    drop(client);
    proxy.restore();
    let client = device.start();
    let account = client.accounts().await.unwrap().remove(0);
    let account = client.account(&account.id).unwrap();
    live(&account).await;
    eventually("the upload to finish", || async {
        account.uploads().await.unwrap().is_empty().then_some(())
    })
    .await;
    let (file, file_body) = arrived(&account, &space, "plan.bin").await;
    assert_eq!(file_body["size"], body.len());
    assert_eq!(file_body["sha256"], hex(&Sha256::digest(&body)));
    assert_eq!(file_body["file_version"], 1);

    // Downloaded once, into the cache, checked against its hash.
    let opened = account
        .open_file(&file, None, scribant_client_core::cache::Rendition::Content)
        .await
        .unwrap();
    assert_eq!(opened.size, u64::try_from(body.len()).unwrap());
    assert_eq!(opened.name, "plan.bin");
    let size = opened.size;
    assert_eq!(
        account
            .read_file(
                &file,
                None,
                scribant_client_core::cache::Rendition::Content,
                0..size
            )
            .await
            .unwrap(),
        body
    );
    let from = PART - 7;
    assert_eq!(
        account
            .read_file(
                &file,
                Some(1),
                scribant_client_core::cache::Rendition::Content,
                u64::try_from(from).unwrap()..u64::try_from(PART + 9).unwrap()
            )
            .await
            .unwrap(),
        body[from..PART + 9]
    );

    // Nothing on this device holds the content in the clear: not the cache, not the database.
    let on_disk = files_under(&device.data_dir);
    assert!(
        on_disk
            .iter()
            .any(|(p, _)| p.components().any(|c| c.as_os_str() == "cache"))
    );
    for (path, bytes) in &on_disk {
        for at in [0, PART / 2, PART + 3, body.len() - 64] {
            assert!(
                !bytes.windows(64).any(|w| w == &body[at..at + 64]),
                "{} holds the content",
                path.display()
            );
        }
    }

    // Served to the web view in ranges, as a media element asks.
    let served = account
        .serve_file(
            &file,
            None,
            scribant_client_core::cache::Rendition::Content,
            Some("bytes=100-199".into()),
        )
        .await
        .unwrap();
    assert_eq!(served.status, 206);
    assert_eq!(served.body, body[100..200]);
    assert!(
        served
            .headers
            .contains(&("Content-Range", format!("bytes 100-199/{size}")))
    );
    let whole = account
        .serve_file(
            &file,
            None,
            scribant_client_core::cache::Rendition::Content,
            None,
        )
        .await
        .unwrap();
    assert_eq!(whole.status, 206, "too large for one answer");
    assert_eq!(
        whole.body.len(),
        usize::try_from(scribant_client_core::files::MAX_ANSWER).unwrap()
    );
    let past = account
        .serve_file(
            &file,
            None,
            scribant_client_core::cache::Rendition::Content,
            Some(format!("bytes={size}-")),
        )
        .await
        .unwrap();
    assert_eq!(past.status, 416);

    // Offline, the cached file still opens; one never downloaded does not.
    proxy.cut();
    offline(&account).await;
    assert_eq!(
        account
            .read_file(
                &file,
                None,
                scribant_client_core::cache::Rendition::Content,
                0..10
            )
            .await
            .unwrap(),
        body[..10]
    );
    assert!(matches!(
        account
            .open_file(
                &file,
                None,
                scribant_client_core::cache::Rendition::Thumbnail
            )
            .await,
        Err(scribant_client_core::ClientError::Network(_))
    ));
}

#[tokio::test]
async fn an_image_has_a_thumbnail_and_a_changed_source_stops_its_upload() {
    let w = world().await;
    let proxy = Proxy::start(w.server.addr()).await;
    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, proxy.addr(), &w.ada_code, w.ada.actor()).await;
    live(&account).await;
    let space = server_space(&w, "Pictures").await.to_string();
    // The device keeps it once it is opened (decision 0184).
    open(&account, space.parse().unwrap()).await;

    let picture = w.dir.join("sky.png");
    image::RgbImage::from_fn(1024, 512, |x, y| {
        image::Rgb([x.to_le_bytes()[0], y.to_le_bytes()[0], 200])
    })
    .save(&picture)
    .unwrap();
    account
        .upload_file(&space, picture.to_str().unwrap(), None)
        .await
        .unwrap();
    let (file, body) = arrived(&account, &space, "sky.png").await;
    assert_eq!(body["media_type"], "image/png");
    let thumbnail = eventually("the thumbnail", || async {
        account
            .open_file(
                &file,
                None,
                scribant_client_core::cache::Rendition::Thumbnail,
            )
            .await
            .ok()
    })
    .await;
    // Without transparency, a thumbnail is a JPEG.
    assert_eq!(thumbnail.media_type, "image/jpeg");
    let served = account
        .serve_file(
            &file,
            None,
            scribant_client_core::cache::Rendition::Thumbnail,
            None,
        )
        .await
        .unwrap();
    assert_eq!(served.status, 200);
    let small = image::load_from_memory(&served.body).unwrap();
    assert_eq!((small.width(), small.height()), (512, 256));

    // A new version, from a file that then changes before it is sent: the upload stops and
    // says why, and can be cancelled.
    proxy.cut();
    offline(&account).await;
    let notes = w.dir.join("notes.txt");
    std::fs::write(&notes, b"first").unwrap();
    let upload = account
        .upload_version(&file, notes.to_str().unwrap(), Some("text/plain"))
        .await
        .unwrap();
    std::fs::write(&notes, b"second, longer").unwrap();
    proxy.restore();
    live(&account).await;
    let stopped = eventually("the upload to stop", || async {
        account
            .uploads()
            .await
            .unwrap()
            .into_iter()
            .find(|u| u.status == UploadStatus::Failed)
    })
    .await;
    assert_eq!(stopped.id, upload);
    assert!(stopped.error.unwrap().contains("changed"));
    account.cancel_upload(&upload).await.unwrap();
    assert!(account.uploads().await.unwrap().is_empty());
}

/// A space opened, and a file put in it, the moment it is made: the device gets what it holds.
/// It once asked for the space before the server had made it, and now and then took the refusal
/// for the last word, so the space stayed empty. That was a race, so it is run many times.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_space_opened_as_it_is_made_fills_in() {
    let w = world().await;
    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, w.server.addr(), &w.ada_code, w.ada.actor()).await;
    live(&account).await;
    let source = w.dir.join("plan.bin");
    std::fs::write(&source, content(1000)).unwrap();
    for i in 0..40 {
        let space = account
            .create_space(&format!("Plans {i}"), None, false)
            .await
            .unwrap();
        account
            .upload_file(&space, source.to_str().unwrap(), None)
            .await
            .unwrap();
        open(&account, space.parse().unwrap()).await;
        arrived(&account, &space, "plan.bin").await;
    }
}
