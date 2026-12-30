//! The server learns of a new release from its signed feed, and tells its Owners and Admins
//! (spec 6.9, decision 0189): `scribant admin version`, against a real server that reads a feed
//! the test serves and signs. A feed signed by anyone else is not read at all.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use std::io::{Read as _, Write as _};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use base64::Engine as _;
use common::{admin, world_with};
use p256::ecdsa::signature::Signer as _;
use p256::ecdsa::{Signature, SigningKey};
use p256::pkcs8::EncodePublicKey as _;
use scribant_server::config::ReleasesConfig;

/// A feed with one release, far newer than any build.
fn feed() -> Vec<u8> {
    let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    serde_json::to_vec(&serde_json::json!({
        "format": 1,
        "releases": [{
            "version": "99.1.0",
            "published": "2026-12-23",
            "summary": "Upgrades with one command.",
            "changes": ["The server says when a release is waiting.", "Backups are checked."],
            "notes": "https://scribant.app/releases/99.1.0",
            "apps": "99.0.0",
            "server": format!("ghcr.io/aaronvegh/scribant-server@sha256:{digest}"),
            "converter": format!("ghcr.io/aaronvegh/scribant-converter@sha256:{digest}"),
        }]
    }))
    .unwrap()
}

/// What `cosign sign-blob` writes for `body`, with `key`.
fn signature(key: &SigningKey, body: &[u8]) -> Vec<u8> {
    let signature: Signature = key.sign(body);
    base64::engine::general_purpose::STANDARD
        .encode(signature.to_der().as_bytes())
        .into_bytes()
}

/// Serves the feed and its signature over plain HTTP on a port of this machine, and counts
/// what was asked for. Returns the feed's address.
fn serve(body: Vec<u8>, signature: Vec<u8>, asked: Arc<AtomicUsize>) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/releases.json", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = [0u8; 2048];
            let read = stream.read(&mut request).unwrap_or(0);
            let request = String::from_utf8_lossy(&request[..read]).into_owned();
            let (status, content) = if request.starts_with("GET /releases.json.sig ") {
                ("200 OK", signature.clone())
            } else if request.starts_with("GET /releases.json ") {
                ("200 OK", body.clone())
            } else {
                ("404 Not Found", Vec::new())
            };
            // Nothing about the instance is sent: no query, no body, no cookie.
            assert!(!request.contains('?') && !request.to_lowercase().contains("cookie"));
            let head = format!(
                "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                content.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&content);
            asked.fetch_add(1, Ordering::SeqCst);
        }
    });
    address
}

/// The public half of `key`, in a PEM file.
fn key_file(dir: &Path, key: &SigningKey) -> std::path::PathBuf {
    let path = dir.join(format!("releases-{}.pub", std::process::id()));
    let pem = key
        .verifying_key()
        .to_public_key_pem(p256::pkcs8::LineEnding::LF)
        .unwrap();
    std::fs::write(&path, pem).unwrap();
    path
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_server_tells_its_admins_of_a_release_its_signed_feed_names() {
    let ours = SigningKey::from_slice(&[7; 32]).unwrap();
    let body = feed();
    let asked = Arc::new(AtomicUsize::new(0));
    let address = serve(body.clone(), signature(&ours, &body), Arc::clone(&asked));
    let keys = std::env::temp_dir();
    let key = key_file(&keys, &ours);
    let w = world_with(|config| {
        config.releases = ReleasesConfig {
            enabled: true,
            feed: address,
            key_file: Some(key.clone()),
            delay_seconds: 0,
        };
    })
    .await;
    let ada = w.enrol("ada", &w.owner_code);

    // Once the server has read its feed, an Owner is told what waits.
    let mut said = String::new();
    for _ in 0..100 {
        said = admin(&ada, &["version"]).ok();
        if said.contains("is waiting") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    for line in [
        &format!("The server runs Scribant {}.", env!("CARGO_PKG_VERSION")),
        "Scribant 99.1.0 is waiting, published 2026-12-23:",
        "  Upgrades with one command.",
        "  - The server says when a release is waiting.",
        "  https://scribant.app/releases/99.1.0",
        "  It needs the Mac and iPhone apps at 99.0.0 or later.",
        "./upgrade",
    ] {
        assert!(said.contains(line), "{line:?} in:\n{said}");
    }
    let json = admin(&ada, &["--json", "version"]).json();
    assert_eq!(json["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(json["waiting"]["version"], "99.1.0");
    assert_eq!(json["waiting"]["changes"].as_array().unwrap().len(), 2);
    assert_eq!(json["waiting"]["apps"], "99.0.0");
    assert!(json["read_at"].is_string());

    // Without the helper there is nobody to upgrade the server; with it, an Owner asks for
    // what waits, and for nothing else (decision 0200).
    assert_eq!(json["can_upgrade"], false);
    let refused = admin(&ada, &["upgrade", "--to", "99.1.0"]).refused();
    assert!(refused.contains("not turned on"), "{refused}");
    w.store.upgrade_helper_looks().await.unwrap();
    let refused = admin(&ada, &["upgrade", "--to", "99.0.0"]).refused();
    assert!(refused.contains("not waiting"), "{refused}");
    admin(&ada, &["upgrade", "--to", "99.1.0"]).ok();
    let json = admin(&ada, &["--json", "version"]).json();
    assert_eq!(json["can_upgrade"], true);
    assert_eq!(json["upgrade"]["version"], "99.1.0");
    assert_eq!(json["upgrade"]["from"], env!("CARGO_PKG_VERSION"));
    assert!(json["upgrade"]["asked_by"].is_string());
    assert!(json["upgrade"]["outcome"].is_null());
    let said = admin(&ada, &["version"]).ok();
    assert!(said.contains("waiting to begin"), "{said}");

    // Someone who is no Owner or Admin is not told the server's version.
    let invited = admin(&ada, &["--json", "invite", "Ben"]).json();
    let ben = w.enrol("ben", invited["code"].as_str().unwrap());
    let refused = admin(&ben, &["version"]).refused();
    assert!(!refused.contains("99.1.0"), "{refused}");
    let _ = std::fs::remove_file(&key);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_feed_that_another_signed_is_not_read() {
    let ours = SigningKey::from_slice(&[7; 32]).unwrap();
    let theirs = SigningKey::from_slice(&[8; 32]).unwrap();
    let body = feed();
    let asked = Arc::new(AtomicUsize::new(0));
    let address = serve(body.clone(), signature(&theirs, &body), Arc::clone(&asked));
    let keys = std::env::temp_dir().join(format!("scribant-releases-{}", std::process::id()));
    std::fs::create_dir_all(&keys).unwrap();
    let key = key_file(&keys, &ours);
    let w = world_with(|config| {
        config.releases = ReleasesConfig {
            enabled: true,
            feed: address,
            key_file: Some(key.clone()),
            delay_seconds: 0,
        };
    })
    .await;
    let ada = w.enrol("ada", &w.owner_code);
    // The server fetched both files, and then a moment to have judged them.
    for _ in 0..100 {
        if asked.load(Ordering::SeqCst) >= 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        asked.load(Ordering::SeqCst) >= 2,
        "the feed was not fetched"
    );
    tokio::time::sleep(Duration::from_millis(500)).await;
    let said = admin(&ada, &["version"]).ok();
    assert!(said.contains("It has not read its releases feed"), "{said}");
    assert!(!said.contains("99.1.0"), "{said}");
    let _ = std::fs::remove_dir_all(&keys);
}
