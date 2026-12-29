//! Templates and PDF export (spec 8.4, Phase 2 step 13, decision 0111), against a real
//! PostgreSQL, a directory on disk and a stand-in for the preview converter:
//!
//! - **A space's templates** are made once, for anyone who can see the space; everyone in it
//!   sees them, only those who may edit the space add one, and the container goes only with
//!   its space.
//! - **A PDF** of a document is made by the converter from it as a Word file, read as the user
//!   who asks, with only the images they may see.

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

use common::{CreateTestOrg as _, FakeConverter, TestSealer};
use scribant_files::{Blobs, Files, FilesError, PART_SIZE, UploadRequest};
use scribant_model::{DeviceId, KeyKind, ObjectId, Platform, PublicKey, builtin};
use scribant_store::{NewEnrolment, NewObject, PermissionContext, Store, StoreError, UploadTarget};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

struct World {
    store: Store,
    dir: PathBuf,
    root: ObjectId,
    ada: PermissionContext,
    ada_device: DeviceId,
    /// A contributor in the space.
    ben: PermissionContext,
    /// An editor in the space.
    cleo: PermissionContext,
    /// Not in the space.
    dan: PermissionContext,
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
    let host = format!("templates-{}.example", Uuid::now_v7());
    let created = store.create_test_org(&host, "Acme", "Ada").await.unwrap();
    let org = created.org;
    let ada = PermissionContext::new(org, created.owner);
    let mut owner_code = [0u8; 32];
    owner_code[..16].copy_from_slice(org.as_uuid().as_bytes());
    owner_code[16..].copy_from_slice(org.as_uuid().as_bytes());
    let ada_device = store.enrol(org, &owner_code, laptop(1)).await.unwrap().id;
    let member = async |name: &str, seed: u8| {
        let issued = store.invite(&ada, name, &[seed; 32]).await.unwrap();
        store.enrol(org, &[seed; 32], laptop(seed)).await.unwrap();
        PermissionContext::new(org, issued.user)
    };
    let ben = member("Ben", 9).await;
    let cleo = member("Cleo", 10).await;
    let dan = member("Dan", 11).await;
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
    for (who, role) in [(&ben, "coldline.contributor"), (&cleo, "coldline.editor")] {
        store
            .grant(&ada, space, who.actor(), &role.parse().unwrap(), None, None)
            .await
            .unwrap();
    }
    let dir = std::env::temp_dir().join(format!("scribant-templates-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    World {
        store,
        dir,
        root: created.root.id,
        ada,
        ada_device,
        ben,
        cleo,
        dan,
        space,
    }
}

impl World {
    fn files(&self) -> Files {
        Files::new(
            self.store.clone(),
            Blobs::on_disk(&self.dir).unwrap(),
            Arc::new(TestSealer::new()),
        )
    }

    async fn version(&self, id: ObjectId) -> u64 {
        self.store.get(&self.ada, id).await.unwrap().version
    }

    fn document(parent: ObjectId, title: &str) -> NewObject {
        NewObject::new(builtin::document(), parent, json!({ "title": title }))
    }

    /// Uploads `body` as a new file in `parent`, as Ada.
    async fn upload(&self, files: &Files, parent: ObjectId, name: &str, body: &[u8]) -> ObjectId {
        let begun = files
            .begin_upload(
                &self.ada,
                self.ada_device,
                UploadRequest {
                    target: UploadTarget::NewFile { parent, id: None },
                    name: name.into(),
                    media_type: "image/png".into(),
                    size: body.len() as u64,
                    sha256: Sha256::digest(body).into(),
                },
            )
            .await
            .unwrap();
        for (n, part) in body.chunks(PART_SIZE).enumerate() {
            files
                .put_part(
                    self.ada.org(),
                    begun.ticket.as_str(),
                    u32::try_from(n).unwrap(),
                    part,
                )
                .await
                .unwrap();
        }
        files
            .finish_upload(&self.ada, begun.upload.id)
            .await
            .unwrap()
            .file
            .id
    }
}

/// Asserts the result is a refusal: not allowed, or not there for the actor.
fn forbidden<T: std::fmt::Debug>(result: Result<T, StoreError>) {
    match result {
        Err(StoreError::Forbidden { .. } | StoreError::NotFound(_)) => {}
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[tokio::test]
async fn a_spaces_templates_are_made_once_and_only_its_editors_add_to_them() {
    let w = world().await;

    // Asked for twice at once, by a contributor and the owner, the space gets one.
    let (first, second) = tokio::join!(
        w.store.templates(&w.ben, w.space),
        w.store.templates(&w.ada, w.space)
    );
    let templates = first.unwrap();
    assert_eq!(second.unwrap().id, templates.id);
    assert_eq!(templates.type_ref.name, builtin::templates());
    assert_eq!(templates.parent, Some(w.space));
    assert_eq!(
        w.store.templates(&w.cleo, w.space).await.unwrap().id,
        templates.id
    );
    // Whoever caused it to be made gets nothing for it; the space's owner owns it.
    assert_eq!(templates.owner, w.ada.actor());
    // Someone not in the space cannot see it, or have one made; nor has anything but a space
    // templates.
    forbidden(w.store.templates(&w.dan, w.space).await);
    forbidden(w.store.get(&w.dan, templates.id).await);
    let folder = w
        .store
        .create(
            &w.ada,
            NewObject::new(builtin::folder(), w.space, json!({ "name": "Drafts" })),
        )
        .await
        .unwrap()
        .id;
    assert!(w.store.templates(&w.ada, folder).await.is_err());

    // A contributor makes documents in the space, but adds no template.
    forbidden(
        w.store
            .create(&w.ben, World::document(templates.id, "Ben's template"))
            .await,
    );
    let bens = w
        .store
        .create(&w.ben, World::document(w.space, "Ben's notes"))
        .await
        .unwrap();
    // Nor moves one in.
    forbidden(
        w.store
            .move_object(&w.ben, bens.id, bens.version, templates.id)
            .await,
    );
    // An editor adds one, which everyone in the space sees, and only editors change.
    let brief = w
        .store
        .create(&w.cleo, World::document(templates.id, "Brief"))
        .await
        .unwrap();
    assert_eq!(w.store.get(&w.ben, brief.id).await.unwrap().id, brief.id);
    forbidden(
        w.store
            .update(&w.ben, brief.id, brief.version, json!({ "title": "Mine" }))
            .await,
    );
    w.store
        .update(
            &w.cleo,
            brief.id,
            brief.version,
            json!({ "title": "Project brief" }),
        )
        .await
        .unwrap();
    // And moves one in, which becomes a template.
    let notes = w
        .store
        .create(&w.cleo, World::document(w.space, "Notes"))
        .await
        .unwrap();
    let moved = w
        .store
        .move_object(&w.cleo, notes.id, notes.version, templates.id)
        .await
        .unwrap();
    assert_eq!(moved.parent, Some(templates.id));

    // The container goes only with its space: never moved or trashed on its own, even by the
    // owner, and nobody makes one by a create.
    let base = w.version(templates.id).await;
    let moved = w
        .store
        .move_object(&w.ada, templates.id, base, folder)
        .await;
    assert!(matches!(moved, Err(StoreError::Templates)), "{moved:?}");
    let trashed = w.store.trash(&w.ada, templates.id, base).await;
    assert!(matches!(trashed, Err(StoreError::Templates)), "{trashed:?}");
    let made = w
        .store
        .create(
            &w.ada,
            NewObject::new(
                builtin::templates(),
                w.space,
                json!({ "space": w.space.to_string() }),
            ),
        )
        .await;
    assert!(made.is_err(), "{made:?}");
    // Trashing the space takes it along; a space in the trash has none made.
    let space = w.version(w.space).await;
    w.store.trash(&w.ada, w.space, space).await.unwrap();
    let gone = w.store.get(&w.ada, templates.id).await.unwrap();
    assert_eq!(gone.state, scribant_model::State::Trashed);
    assert!(w.store.templates(&w.ada, w.space).await.is_err());
    let _ = w.root;
}

fn png() -> Vec<u8> {
    let image = image::RgbImage::from_fn(40, 30, |x, _| image::Rgb([x.to_le_bytes()[0], 40, 90]));
    let mut png = Vec::new();
    image::DynamicImage::ImageRgb8(image)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    png
}

fn made(pdf: &[u8]) -> Vec<u8> {
    scribant_converter::Reply::Made {
        picture: png(),
        pdf: pdf.to_vec(),
        text: String::new(),
    }
    .encode()
    .unwrap()
}

/// The words a document's content holds, in order.
fn words(node: &Value, out: &mut String) {
    if let Some(text) = node.get("text").and_then(Value::as_str) {
        out.push_str(text);
    }
    for child in node
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        words(child, out);
    }
}

#[tokio::test]
async fn a_document_exports_as_a_pdf_with_the_images_its_reader_may_see() {
    let w = world().await;
    let files = w.files();
    let shown = w.upload(&files, w.space, "chart.png", &png()).await;
    // An image in a folder Ben is shut out of.
    let private = w
        .store
        .create(&w.ada, {
            let mut new = NewObject::new(builtin::folder(), w.space, json!({ "name": "Board" }));
            new.inherits = false;
            new
        })
        .await
        .unwrap()
        .id;
    let hidden = w.upload(&files, private, "salaries.png", &png()).await;
    let document = w
        .store
        .create(&w.ada, World::document(w.space, "Launch plan"))
        .await
        .unwrap()
        .id;
    let content = json!({ "type": "doc", "content": [
        { "type": "heading", "attrs": { "level": 1 }, "content": [{ "type": "text", "text": "Launch" }] },
        { "type": "paragraph", "content": [{ "type": "text", "text": "Ship it." }] },
        { "type": "paragraph", "content": [
            { "type": "image", "attrs": { "file": shown.to_string(), "alt": "The chart" } },
            { "type": "image", "attrs": { "file": hidden.to_string(), "alt": "Pay" } },
        ] },
    ] });
    let update = scribant_docs::update_from_rich_text(&content).unwrap();
    w.store
        .add_document_update(&w.ada, document, Uuid::now_v7(), &update)
        .await
        .unwrap();

    // Without a converter there is no PDF.
    let none = files.document_pdf(&w.ben, document).await;
    assert!(matches!(none, Err(FilesError::Invalid(_))), "{none:?}");

    let fake = FakeConverter::start(|_| made(b"%PDF-1.7 the plan"));
    let files = w.files().with_converter(fake.socket.clone());
    let pdf = files.document_pdf(&w.ben, document).await.unwrap();
    assert_eq!(pdf, b"%PDF-1.7 the plan");
    let sent = fake.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0.kind, scribant_converter::Kind::Office);
    assert_eq!(sent[0].0.extension, "docx");
    // What was sent is the document as Ben may read it: its words, and only the image he may
    // see, with the other's description in its place.
    let read = scribant_formats::docx::import(&sent[0].1).unwrap();
    let mut text = String::new();
    words(&read.content, &mut text);
    assert!(
        text.contains("Launch") && text.contains("Ship it.") && text.contains("Pay"),
        "{text}"
    );
    assert_eq!(read.images.len(), 1);
    assert_eq!(read.images[0].bytes, png());

    // Someone who cannot see the document gets nothing, and the converter is not asked.
    let refused = files.document_pdf(&w.dan, document).await;
    assert!(
        matches!(
            refused,
            Err(FilesError::Store(
                StoreError::NotFound(_) | StoreError::Forbidden { .. }
            ))
        ),
        "{refused:?}"
    );
    assert_eq!(fake.sent.lock().unwrap().len(), 1);

    // What the converter sends that is not a PDF is not passed on.
    let taken = FakeConverter::start(|_| made(b"MZ\x90\x00"));
    let files = w.files().with_converter(taken.socket.clone());
    let bad = files.document_pdf(&w.ben, document).await;
    assert!(matches!(bad, Err(FilesError::Converter(_))), "{bad:?}");
}
