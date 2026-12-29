//! Import, export and templates from end to end (spec 8.4, phase 2 plan, step 13, decision
//! 0111): Ada, Bob and Cy, each on their own device, against a real server, a real PostgreSQL
//! in Docker and a stand-in for the preview converter.
//!
//! - **Import:** Ada imports a Word file offline. Once she is back online the document reaches
//!   the server with all its content, and its image arrives as a file beside it.
//! - **Export:** Bob, who has never opened it, exports it as Markdown and as Word. The two
//!   files hold what Ada's device holds, and the Word file carries the image. He exports it as
//!   PDF too, which the server makes.
//! - **Templates:** Bob, an editor, adds a template to the space from a built-in starter. Cy, a
//!   contributor, finds it among the space's templates and makes a document from it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use common::client::{Device, enrol, eventually, live, offline};
use common::proxy::Proxy;
use scribant_client_core::exchange::Format;
use scribant_docs::Document;
use scribant_formats::docx::{self, Picture};
use scribant_formats::markdown;
use scribant_model::{ObjectId, PrincipalId, builtin};
use scribant_store::{NewObject, PermissionContext};
use serde_json::{Value, json};
use uuid::Uuid;

/// What the server holds of a document, as Scribant Rich Text, read as `who`.
async fn on_server(w: &common::World, who: &PermissionContext, id: ObjectId) -> Option<Value> {
    let state = w.store.document_state(who, id).await.ok()?;
    let (snapshot, rest) = state.parts.split_first().unwrap();
    Document::merged(snapshot, rest.iter().map(Vec::as_slice))
        .unwrap()
        .0
        .rich_text()
        .ok()
}

fn png() -> Vec<u8> {
    let image = image::RgbImage::from_fn(64, 48, |x, y| {
        image::Rgb([x.to_le_bytes()[0], y.to_le_bytes()[0], 200])
    });
    let mut png = Vec::new();
    image::DynamicImage::ImageRgb8(image)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    png
}

/// The content a document's images show, with each file's id put back as `file`, so that two
/// copies of one document compare equal whatever their images became.
fn without_files(content: &Value) -> Value {
    let mut text = content.to_string();
    for file in scribant_formats::image_files(content) {
        text = text.replace(&file, "file");
    }
    serde_json::from_str(&text).unwrap()
}

/// A stand-in for the preview converter: it answers every request with a PDF, and keeps what
/// it was sent.
struct FakeConverter {
    socket: PathBuf,
    sent: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl FakeConverter {
    fn start() -> Self {
        use tokio::io::AsyncReadExt as _;
        // A short path, as a Unix socket needs; a version 7 id's last part is random.
        let id = Uuid::now_v7().simple().to_string();
        let socket = PathBuf::from("/tmp").join(format!("clx-{}.sock", &id[20..]));
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let sent = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&sent);
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let request = scribant_converter::protocol::read_request(&mut stream)
                    .await
                    .unwrap();
                let mut file = vec![0; usize::try_from(request.size).unwrap()];
                stream.read_exact(&mut file).await.unwrap();
                kept.lock().unwrap().push(file);
                // Larger than a part, so that it comes in several.
                let mut pdf = b"%PDF-1.7\n".to_vec();
                pdf.resize(1_200_000, b'x');
                let reply = scribant_converter::Reply::Made {
                    picture: png(),
                    pdf,
                    text: String::new(),
                }
                .encode()
                .unwrap();
                scribant_converter::protocol::write_all(&mut stream, &reply)
                    .await
                    .unwrap();
            }
        });
        Self { socket, sent }
    }
}

impl Drop for FakeConverter {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket);
    }
}

#[tokio::test]
async fn a_document_imported_offline_exports_whole_and_a_template_makes_documents() {
    let converter = FakeConverter::start();
    let socket = converter.socket.clone();
    let w = common::world_with(move |config| {
        config.converter = Some(scribant_server::ConverterConfig { socket });
    })
    .await;
    let invite = |name: &'static str| {
        let store = w.store.clone();
        let ada = w.ada.clone();
        async move {
            let code = scribant_server::secrets::new_code().unwrap();
            let id: PrincipalId = store.invite(&ada, name, &code.hash()).await.unwrap().user;
            (code, id)
        }
    };
    let (bob_code, bob_id) = invite("Bob").await;
    let (cy_code, cy_id) = invite("Cy").await;
    let space = w
        .store
        .create(&w.ada, {
            let mut new = NewObject::new(builtin::space(), w.root, json!({ "name": "Planning" }));
            new.inherits = false;
            new
        })
        .await
        .unwrap()
        .id;
    for (who, role) in [(bob_id, "coldline.editor"), (cy_id, "coldline.contributor")] {
        w.store
            .grant(&w.ada, space, who, &role.parse().unwrap(), None, None)
            .await
            .unwrap();
    }

    let adas_route = Proxy::start(w.server.addr()).await;
    let route = Proxy::start(w.server.addr()).await;
    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let ada = enrol(
        &w,
        &ada_client,
        adas_route.addr(),
        &w.ada_code,
        w.ada.actor(),
    )
    .await;
    let bob_device = Device::new(&w);
    let bob_client = bob_device.start();
    let bob = enrol(&w, &bob_client, route.addr(), &bob_code, bob_id).await;
    let cy_device = Device::new(&w);
    let cy_client = cy_device.start();
    let cy = enrol(&w, &cy_client, route.addr(), &cy_code, cy_id).await;
    live(&ada).await;
    live(&bob).await;
    live(&cy).await;

    // A Word file, as another app would send it: a heading, marks, a list, a table and an
    // image.
    let original = json!({ "type": "doc", "content": [
        { "type": "heading", "attrs": { "level": 1 }, "content": [{ "type": "text", "text": "Launch" }] },
        { "type": "paragraph", "content": [
            { "type": "text", "text": "Ship it " },
            { "type": "text", "text": "soon", "marks": [{ "type": "bold" }] },
            { "type": "text", "text": "." },
        ] },
        { "type": "bulletList", "content": [
            { "type": "listItem", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Venue" }] }] },
            { "type": "listItem", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Invites" }] }] },
        ] },
        { "type": "table", "content": [
            { "type": "tableRow", "content": [
                { "type": "tableHeader", "attrs": { "colspan": 1, "rowspan": 1 }, "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Task" }] }] },
                { "type": "tableHeader", "attrs": { "colspan": 1, "rowspan": 1 }, "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Who" }] }] },
            ] },
            { "type": "tableRow", "content": [
                { "type": "tableCell", "attrs": { "colspan": 1, "rowspan": 1 }, "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Book" }] }] },
                { "type": "tableCell", "attrs": { "colspan": 1, "rowspan": 1 }, "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Bob" }] }] },
            ] },
        ] },
        { "type": "paragraph", "content": [
            { "type": "image", "attrs": { "file": Uuid::now_v7().to_string(), "alt": "The plan" } },
        ] },
    ] });
    let file = docx::export(&original, "Launch", &mut |_| {
        Some(Picture {
            bytes: png(),
            media_type: "image/png".into(),
        })
    })
    .unwrap();

    // Ada imports it offline. It is on her device at once.
    adas_route.cut();
    offline(&ada).await;
    let imported = ada
        .import_document(&space.to_string(), "Launch plan", Format::Docx, file)
        .await
        .unwrap();
    let id: ObjectId = imported.parse().unwrap();
    let on_device = String::from_utf8(
        ada.export_document(&imported, Format::Markdown)
            .await
            .unwrap(),
    )
    .unwrap();
    assert!(on_device.contains("# Launch") && on_device.contains("**soon**"));
    assert!(ada.document_unsent(&imported).await.unwrap());
    // A PDF needs the server.
    assert!(ada.export_document(&imported, Format::Pdf).await.is_err());

    // Back online, the document and its content reach the server, and the image arrives as a
    // file beside it.
    adas_route.restore();
    live(&ada).await;
    let content = eventually("the imported document on the server", || async {
        let content = on_server(&w, &w.ada, id).await?;
        (without_files(&content) == without_files(&original)).then_some(content)
    })
    .await;
    let images = scribant_formats::image_files(&content);
    assert_eq!(images.len(), 1);
    let image: ObjectId = images[0].parse().unwrap();
    let image = eventually("the image on the server", || async {
        w.store.get(&w.ada, image).await.ok()
    })
    .await;
    assert_eq!(image.parent, Some(space));
    assert_eq!(image.body["media_type"], "image/png");
    eventually("Ada's edits stored", || async {
        (!ada.document_unsent(&imported).await.unwrap()).then_some(())
    })
    .await;

    // Bob, who has never opened it, exports it: as Markdown, which is what Ada's device made,
    // and as Word, which carries the image.
    let markdown = String::from_utf8(
        bob.export_document(&imported, Format::Markdown)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(markdown, on_device);
    assert_eq!(
        without_files(&markdown::import(&markdown).unwrap()),
        without_files(&markdown::import(&on_device).unwrap())
    );
    let word = bob.export_document(&imported, Format::Docx).await.unwrap();
    let read = docx::import(&word).unwrap();
    assert_eq!(without_files(&read.content), without_files(&original));
    assert_eq!(read.images.len(), 1);
    assert_eq!(read.images[0].bytes, png());
    // And as PDF, which the server makes from the document as Bob may read it, sent in parts.
    let pdf = bob.export_document(&imported, Format::Pdf).await.unwrap();
    assert!(pdf.starts_with(b"%PDF-") && pdf.len() == 1_200_000);
    let sent = converter.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        without_files(&docx::import(&sent[0]).unwrap().content),
        without_files(&original)
    );

    // Bob, an editor, adds a template to the space from a starter.
    let bob_ctx = PermissionContext::new(w.ada.org(), bob_id);
    let folder = bob.templates_folder(&space.to_string()).await.unwrap();
    let weekly = bob
        .create_from_template(&folder, "Weekly sync", "starter:meeting-notes", "en")
        .await
        .unwrap();
    let weekly_id: ObjectId = weekly.parse().unwrap();
    eventually("the template on the server", || async {
        let content = on_server(&w, &bob_ctx, weekly_id).await?;
        content.to_string().contains("Agenda").then_some(())
    })
    .await;

    // Cy, a contributor, finds it among the space's templates, with the starters, and makes a
    // document from it, in the space she has open (decision 0184).
    common::client::open(&cy, space).await;
    let offered = eventually("the template to reach Cy", || async {
        let offered = cy.templates(&space.to_string()).await.unwrap();
        offered.iter().any(|t| t.id == weekly).then_some(offered)
    })
    .await;
    assert_eq!(offered[0].title, "Weekly sync");
    let starters: Vec<_> = offered.iter().filter_map(|t| t.starter.clone()).collect();
    assert_eq!(starters, ["meeting-notes", "project-brief", "spec"]);
    let monday = cy
        .create_from_template(&space.to_string(), "Monday", &weekly, "en")
        .await
        .unwrap();
    let monday_id: ObjectId = monday.parse().unwrap();
    let made = eventually("Cy's document on the server", || async {
        let content = on_server(&w, &bob_ctx, monday_id).await?;
        content.to_string().contains("Agenda").then_some(content)
    })
    .await;
    assert_eq!(Some(made), on_server(&w, &bob_ctx, weekly_id).await);
    let monday_object = w.store.get(&bob_ctx, monday_id).await.unwrap();
    assert_eq!(monday_object.parent, Some(space));
    assert_eq!(monday_object.body["title"], "Monday");
}
