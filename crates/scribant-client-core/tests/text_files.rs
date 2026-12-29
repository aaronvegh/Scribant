//! Text and Markdown files edited in Docs' editor (decision 0115): opened as documents, saved
//! as new versions of the same file, written back as Markdown or text. An edit waits sealed in
//! the cache, a newer one replaces it while it waits, and a save after someone else's version
//! is refused until the file is opened again.
//!
//! The client runs as the app runs it, against a real server and a real PostgreSQL in Docker.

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
use scribant_client_core::cache::Rendition;
use scribant_client_core::view::TextFormat;
use serde_json::{Value, json};

/// Every file under `dir`, with its contents.
fn files_under(dir: &Path) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(files_under(&path));
        } else if let Ok(bytes) = std::fs::read(&path) {
            out.push(bytes);
        }
    }
    out
}

/// Waits for the file named `name` in `space` to arrive by sync, and returns its id.
async fn arrived(account: &Account, space: &str, name: &str) -> String {
    eventually("the file to arrive", || async {
        account
            .children(space, false)
            .await
            .unwrap()
            .into_iter()
            .find(|o| o.type_name == "coldline.files.file" && o.body["name"] == name)
            .map(|o| o.id)
    })
    .await
}

/// Waits for `file`'s version `version`, with no upload left, and returns its content.
async fn version(account: &Account, file: &str, version: u32) -> String {
    eventually("the version to arrive", || async {
        if !account.uploads().await.unwrap().is_empty() {
            return None;
        }
        let object = account.object(file).await.unwrap()?;
        (object.body["file_version"] == version).then_some(())
    })
    .await;
    let size = account
        .open_file(file, Some(version), Rendition::Content)
        .await
        .unwrap()
        .size;
    let bytes = account
        .read_file(file, Some(version), Rendition::Content, 0..size)
        .await
        .unwrap();
    String::from_utf8(bytes).unwrap()
}

fn doc(blocks: &[Value]) -> Value {
    json!({ "type": "doc", "content": blocks })
}

fn heading(text: &str) -> Value {
    json!({ "type": "heading", "attrs": { "level": 1 }, "content": [{ "type": "text", "text": text }] })
}

fn paragraph(text: &str) -> Value {
    json!({ "type": "paragraph", "content": [{ "type": "text", "text": text }] })
}

#[tokio::test]
async fn text_and_markdown_files_are_edited_as_documents_and_saved_as_versions() {
    let w = world().await;
    let proxy = Proxy::start(w.server.addr()).await;
    let device = Device::new(&w);
    let client = device.start();
    let account = enrol(&w, &client, proxy.addr(), &w.ada_code, w.ada.actor()).await;
    live(&account).await;
    let space = server_space(&w, "Notes").await.to_string();
    // The device keeps it once it is opened (decision 0184).
    open(&account, space.parse().unwrap()).await;

    // Markdown opens formatted, and says what saving it would lose.
    let plan = w.dir.join("plan.md");
    std::fs::write(&plan, "# Plan\n\nShip it.\n\n<div>A box</div>\n").unwrap();
    account
        .upload_file(&space, plan.to_str().unwrap(), None)
        .await
        .unwrap();
    let file = arrived(&account, &space, "plan.md").await;
    version(&account, &file, 1).await;
    let opened = account.open_text_file(&file).await.unwrap();
    assert_eq!(opened.format, TextFormat::Markdown);
    assert_eq!(opened.version, 1);
    assert!(opened.unkept);
    assert_eq!(opened.content["content"][0]["type"], "heading");

    // A save is a new version of the same file, written as Markdown.
    let edited = doc(&[heading("Plan"), paragraph("Ship it on Friday.")]);
    let saved = account.save_text_file(&file, edited.clone()).await.unwrap();
    assert_eq!(saved.newer, None);
    assert_eq!(
        version(&account, &file, 2).await,
        "# Plan\n\nShip it on Friday.\n"
    );
    // It waited sealed: nothing on disk holds it in the clear.
    assert!(
        !files_under(&device.data_dir).iter().any(|f| f
            .windows(b"Ship it on Friday".len())
            .any(|w| w == b"Ship it on Friday")),
        "an edit is never kept in the clear"
    );

    // Offline, a newer edit replaces one waiting; what arrives is the last.
    proxy.cut();
    offline(&account).await;
    account
        .save_text_file(
            &file,
            doc(&[heading("Plan"), paragraph("Ship it on Monday.")]),
        )
        .await
        .unwrap();
    account
        .save_text_file(
            &file,
            doc(&[heading("Plan"), paragraph("Ship it on Tuesday.")]),
        )
        .await
        .unwrap();
    let waiting = account.uploads().await.unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].file.as_deref(), Some(file.as_str()));
    // Opened again before it is sent, the file shows the edit.
    let reopened = account.open_text_file(&file).await.unwrap();
    assert_eq!(
        reopened.content["content"][1]["content"][0]["text"],
        "Ship it on Tuesday."
    );
    proxy.restore();
    live(&account).await;
    assert_eq!(
        version(&account, &file, 3).await,
        "# Plan\n\nShip it on Tuesday.\n"
    );
    // Saving the same again makes no version.
    account
        .save_text_file(
            &file,
            doc(&[heading("Plan"), paragraph("Ship it on Tuesday.")]),
        )
        .await
        .unwrap();

    // Someone else's version: the next save is refused and names it, until the file is
    // opened again.
    let other = w.dir.join("other.md");
    std::fs::write(&other, "# Plan\n\nShipped.\n").unwrap();
    account
        .upload_version(&file, other.to_str().unwrap(), Some("text/markdown"))
        .await
        .unwrap();
    let theirs = version(&account, &file, 4).await;
    assert_eq!(theirs, "# Plan\n\nShipped.\n");
    let refused = account
        .save_text_file(&file, doc(&[heading("Plan"), paragraph("Mine.")]))
        .await
        .unwrap();
    assert_eq!(refused.newer, Some(4));
    assert!(account.uploads().await.unwrap().is_empty());
    let reloaded = account.open_text_file(&file).await.unwrap();
    assert_eq!(reloaded.version, 4);
    assert!(!reloaded.unkept);
    account
        .save_text_file(
            &file,
            doc(&[heading("Plan"), paragraph("Shipped, and done.")]),
        )
        .await
        .unwrap();
    assert_eq!(
        version(&account, &file, 5).await,
        "# Plan\n\nShipped, and done.\n"
    );

    // Plain text is a paragraph a line, and comes back as it went.
    let notes = w.dir.join("notes.txt");
    std::fs::write(&notes, "one\n\n  two, indented  \n").unwrap();
    account
        .upload_file(&space, notes.to_str().unwrap(), None)
        .await
        .unwrap();
    let notes = arrived(&account, &space, "notes.txt").await;
    version(&account, &notes, 1).await;
    let opened = account.open_text_file(&notes).await.unwrap();
    assert_eq!(opened.format, TextFormat::Plain);
    assert!(!opened.unkept);
    assert_eq!(opened.content["content"].as_array().map(Vec::len), Some(3));
    let mut content = opened.content.clone();
    content["content"]
        .as_array_mut()
        .unwrap()
        .push(paragraph("three"));
    account.save_text_file(&notes, content).await.unwrap();
    assert_eq!(
        version(&account, &notes, 2).await,
        "one\n\n  two, indented  \nthree\n"
    );

    // Other files are not edited as text.
    let picture = w.dir.join("data.csv");
    std::fs::write(&picture, "a,b\n").unwrap();
    account
        .upload_file(&space, picture.to_str().unwrap(), None)
        .await
        .unwrap();
    let csv = arrived(&account, &space, "data.csv").await;
    version(&account, &csv, 1).await;
    assert!(account.open_text_file(&csv).await.is_err());
}
