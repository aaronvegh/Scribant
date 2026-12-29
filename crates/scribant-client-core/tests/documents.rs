//! Collaborative documents from end to end (spec 5.8, phase 2 plan, step 11, decision 0107):
//! Ada and Bob, each on their own device, edit one document against a real server and a real
//! PostgreSQL in Docker, through the client core as the editor will.
//!
//! - **Both online:** each one's edits reach the other's editor.
//! - **One offline:** Bob's connection drops and his app restarts with no network. He keeps
//!   editing, and so does Ada; his edits stay on his device. Back online, everything merges:
//!   both devices and the server end with the same text.
//! - **A viewer:** Cy may only view. She sees every edit, her own are refused, and once she
//!   cannot see the document it leaves her device.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use std::sync::{Arc, Mutex};

use common::client::{Device, enrol, eventually, live, offline};
use common::proxy::Proxy;
use common::world;
use scribant_client_core::documents::{DocumentAccess, DocumentEvent, DocumentSink};
use scribant_client_core::{Account, ClientError};
use scribant_docs::Document;
use scribant_model::{ObjectId, PrincipalId, builtin};
use scribant_store::NewObject;
use serde_json::json;
use yrs::{ReadTxn as _, Text as _, Transact as _, XmlFragment as _, XmlTextPrelim};

/// An editor, as the Mac app's will be: a Yjs mirror of the document, filled when it opens and
/// kept up to date with what the core sends it.
struct Editor {
    account: Account,
    document: String,
    viewer: u64,
    mirror: Arc<Mutex<Document>>,
    events: Arc<Mutex<Vec<DocumentEvent>>>,
}

impl Editor {
    async fn open(account: &Account, document: ObjectId) -> Self {
        let mirror = Arc::new(Mutex::new(Document::new()));
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink: DocumentSink = {
            let mirror = Arc::clone(&mirror);
            let events = Arc::clone(&events);
            Arc::new(move |event| {
                if let DocumentEvent::Updated(update) = &event {
                    mirror.lock().unwrap().apply(update).unwrap();
                }
                events.lock().unwrap().push(event);
            })
        };
        let opened = account
            .open_document(&document.to_string(), sink)
            .await
            .unwrap();
        mirror.lock().unwrap().apply(&opened.state).unwrap();
        Self {
            account: account.clone(),
            document: document.to_string(),
            viewer: opened.viewer,
            mirror,
            events,
        }
    }

    /// Types a new paragraph at the end, as the person would, and hands the core the update.
    async fn type_paragraph(&self, text: &str) -> Result<(), ClientError> {
        let update = {
            let mirror = self.mirror.lock().unwrap();
            let doc = mirror.doc().unwrap();
            let fragment = doc.get_or_insert_xml_fragment(scribant_docs::FRAGMENT);
            let before = doc.transact().state_vector();
            {
                let mut txn = doc.transact_mut();
                let at = fragment.len(&txn);
                let node = fragment.insert(&mut txn, at, XmlTextPrelim::new(""));
                node.insert(&mut txn, 0, text);
            }
            doc.transact().encode_diff_v1(&before)
        };
        self.account
            .edit_document(&self.document, self.viewer, update)
            .await
    }

    fn shows(&self) -> String {
        self.mirror.lock().unwrap().xml().unwrap()
    }

    async fn access(&self, access: DocumentAccess) {
        eventually(&format!("access to be {access:?}"), || async {
            self.events
                .lock()
                .unwrap()
                .contains(&DocumentEvent::Access(access))
                .then_some(())
        })
        .await;
    }

    async fn close(self) {
        self.account
            .close_document(&self.document, self.viewer)
            .await
            .unwrap();
    }
}

/// Waits until `editor` shows every one of `texts`.
async fn shows_all(editor: &Editor, texts: &[&str]) {
    eventually(&format!("{texts:?} to show"), || async {
        let shown = editor.shows();
        texts.iter().all(|t| shown.contains(t)).then_some(())
    })
    .await;
}

/// What the server holds of a document, as XML.
async fn on_server(w: &common::World, id: ObjectId) -> String {
    let state = w.store.document_state(&w.ada, id).await.unwrap();
    let (snapshot, rest) = state.parts.split_first().unwrap();
    Document::merged(snapshot, rest.iter().map(Vec::as_slice))
        .unwrap()
        .0
        .xml()
        .unwrap()
}

#[tokio::test]
async fn two_clients_one_offline_end_with_the_same_text_and_a_viewer_cannot_edit() {
    let w = world().await;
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

    // A restricted space with a document in it: Bob may edit, Cy may only view.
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
    let doc = w
        .store
        .create(
            &w.ada,
            NewObject::new(
                builtin::document(),
                space,
                json!({ "title": "Launch plan" }),
            ),
        )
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
    let cy_grant = w
        .store
        .grant(
            &w.ada,
            space,
            cy_id,
            &"coldline.viewer".parse().unwrap(),
            None,
            None,
        )
        .await
        .unwrap();

    // Ada and Cy reach the server one way, Bob another, which the test can cut.
    let route = Proxy::start(w.server.addr()).await;
    let bobs_route = Proxy::start(w.server.addr()).await;
    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let ada = enrol(&w, &ada_client, route.addr(), &w.ada_code, w.ada.actor()).await;
    let bob_device = Device::new(&w);
    let bob_client = bob_device.start();
    let bob = enrol(&w, &bob_client, bobs_route.addr(), &bob_code, bob_id).await;
    let cy_device = Device::new(&w);
    let cy_client = cy_device.start();
    let cy = enrol(&w, &cy_client, route.addr(), &cy_code, cy_id).await;
    live(&ada).await;
    live(&bob).await;
    live(&cy).await;

    // Both online: each one's edits reach the other.
    let ada_editor = Editor::open(&ada, doc).await;
    let bob_editor = Editor::open(&bob, doc).await;
    ada_editor.access(DocumentAccess::Edit).await;
    bob_editor.access(DocumentAccess::Edit).await;
    ada_editor
        .type_paragraph("Ada: goals for the launch")
        .await
        .unwrap();
    bob_editor
        .type_paragraph("Bob: a date in March")
        .await
        .unwrap();
    shows_all(&bob_editor, &["Ada: goals", "Bob: a date"]).await;
    shows_all(&ada_editor, &["Ada: goals", "Bob: a date"]).await;

    // Bob's connection drops. He keeps editing; so does Ada, whose edits cannot reach him.
    bobs_route.cut();
    offline(&bob).await;
    bob_editor
        .type_paragraph("Bob, offline: book the venue")
        .await
        .unwrap();
    bob_editor
        .type_paragraph("Bob, offline: draft the invite")
        .await
        .unwrap();
    ada_editor
        .type_paragraph("Ada, while Bob is away: the budget")
        .await
        .unwrap();
    assert!(bob.document_unsent(&doc.to_string()).await.unwrap());
    assert!(!bob_editor.shows().contains("the budget"));

    // His app quits and starts again with no network: the document opens, his edits in it.
    let bob_local = bob.view().await.unwrap().id;
    bob_editor.close().await;
    drop(bob);
    drop(bob_client);
    let bob_client = bob_device.start();
    let bob = bob_client.account(&bob_local).unwrap();
    let bob_editor = Editor::open(&bob, doc).await;
    assert!(bob_editor.shows().contains("book the venue"));
    assert!(bob_editor.shows().contains("draft the invite"));
    assert!(bob.document_unsent(&doc.to_string()).await.unwrap());
    bob_editor
        .type_paragraph("Bob, after restarting: the caterer")
        .await
        .unwrap();

    // Back online, everything merges, both ways.
    bobs_route.restore();
    bob.reconnect();
    live(&bob).await;
    let everything = [
        "Ada: goals",
        "Bob: a date",
        "book the venue",
        "draft the invite",
        "the budget",
        "the caterer",
    ];
    shows_all(&bob_editor, &everything).await;
    shows_all(&ada_editor, &everything).await;
    eventually("Bob's edits to be stored", || async {
        (!bob.document_unsent(&doc.to_string()).await.unwrap()).then_some(())
    })
    .await;
    // Both devices, both editors and the server hold the same document.
    let text = on_server(&w, doc).await;
    assert_eq!(ada_editor.shows(), text);
    assert_eq!(bob_editor.shows(), text);
    assert_eq!(ada.document_xml(&doc.to_string()).await.unwrap(), text);
    assert_eq!(bob.document_xml(&doc.to_string()).await.unwrap(), text);
    for t in everything {
        assert_eq!(text.matches(t).count(), 1, "{t} once");
    }

    // Cy may only view: she sees it all and hears new edits, but her own are refused.
    let cy_editor = Editor::open(&cy, doc).await;
    cy_editor.access(DocumentAccess::View).await;
    shows_all(&cy_editor, &everything).await;
    let refused = cy_editor.type_paragraph("Cy: my idea").await;
    assert!(
        matches!(refused, Err(ClientError::NotAllowed(_))),
        "{refused:?}"
    );
    ada_editor
        .type_paragraph("Ada: one more thing")
        .await
        .unwrap();
    shows_all(&cy_editor, &["one more thing"]).await;
    assert!(!on_server(&w, doc).await.contains("my idea"));

    // Once she cannot see it, it leaves her device, and her editor is told.
    w.store.revoke(&w.ada, cy_grant.id).await.unwrap();
    eventually("Cy's editor to hear the document is gone", || async {
        cy_editor
            .events
            .lock()
            .unwrap()
            .contains(&DocumentEvent::Ended)
            .then_some(())
    })
    .await;
    eventually("the document to leave Cy's device", || async {
        cy.document_xml(&doc.to_string())
            .await
            .unwrap()
            .is_empty()
            .then_some(())
    })
    .await;
}

/// A document made on this device and opened at once, before the server has it: its session
/// cannot start until it is there. What is typed after that still reaches the server, without
/// waiting for the next connection.
#[tokio::test]
async fn a_new_document_opened_before_the_server_has_it_sends_what_is_typed_later() {
    let w = world().await;
    let space = w
        .store
        .create(
            &w.ada,
            NewObject::new(builtin::space(), w.root, json!({ "name": "Planning" })),
        )
        .await
        .unwrap()
        .id;
    let route = Proxy::start(w.server.addr()).await;
    let device = Device::new(&w);
    let client = device.start();
    let ada = enrol(&w, &client, route.addr(), &w.ada_code, w.ada.actor()).await;
    live(&ada).await;

    // Made and opened with no connection: the server knows nothing of it.
    route.cut();
    offline(&ada).await;
    let id = ada
        .create_document(&space.to_string(), "Notes")
        .await
        .unwrap();
    let doc: ObjectId = id.parse().unwrap();
    let editor = Editor::open(&ada, doc).await;

    // Back online, the server takes the document. Nothing has been typed yet.
    route.restore();
    ada.reconnect();
    common::client::settled(&ada).await;
    assert!(!ada.document_unsent(&id).await.unwrap());

    editor
        .type_paragraph("Typed once it was there")
        .await
        .unwrap();
    eventually("what was typed to be stored", || async {
        (!ada.document_unsent(&id).await.unwrap()).then_some(())
    })
    .await;
    assert!(on_server(&w, doc).await.contains("Typed once it was there"));
}
