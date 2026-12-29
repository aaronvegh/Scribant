//! Comments, suggestions, versions and cursors in a document, from end to end (spec 5.8 and
//! 8.4, Phase 2 step 11, decision 0108): Ada, Bob and Cy, each on their own device, against a
//! real server and a real PostgreSQL in Docker, through the client core as the editor will.
//!
//! - **Comments:** Cy may only comment. She marks words and starts a thread on them; Bob
//!   replies, Ada resolves it, and everyone sees the thread with the words its mark covers.
//! - **Suggestions:** Cy cannot type, but suggests words of her own; Ada accepts them.
//! - **Versions:** the server makes a version of the document with its snapshot; Bob names it,
//!   Ada edits on and then restores it, and everyone's editor shows it again.
//! - **Cursors:** Ada's cursor reaches Cy, who has the document open.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use common::client::{Device, enrol, eventually, live};
use common::world;
use scribant_client_core::documents::{DocumentAccess, DocumentEvent, DocumentSink};
use scribant_client_core::{Account, ClientError};
use scribant_docs::Document;
use scribant_model::{ObjectId, PrincipalId, builtin};
use scribant_store::NewObject;
use serde_json::json;
use yrs::types::Attrs;
use yrs::updates::encoder::Encode as _;
use yrs::{
    Any, Assoc, IndexedSequence as _, Text as _, Transact as _, TransactionMut, XmlFragment as _,
    XmlOut, XmlTextPrelim, XmlTextRef,
};

/// An editor: a Yjs mirror of the document, kept up to date with what the core sends it.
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

    /// Makes an edit in the mirror, as the person would, and hands the core the update.
    async fn edit(
        &self,
        f: impl FnOnce(&mut TransactionMut, &[XmlTextRef]) + Send,
    ) -> Result<(), ClientError> {
        let update = {
            let mirror = self.mirror.lock().unwrap();
            let doc = mirror.doc().unwrap();
            let fragment = doc.get_or_insert_xml_fragment(scribant_docs::FRAGMENT);
            let mut txn = doc.transact_mut();
            let texts: Vec<XmlTextRef> = fragment
                .successors(&txn)
                .filter_map(|n| match n {
                    XmlOut::Text(t) => Some(t),
                    _ => None,
                })
                .collect();
            f(&mut txn, &texts);
            txn.encode_update_v1()
        };
        self.account
            .edit_document(&self.document, self.viewer, update)
            .await
    }

    /// Types a paragraph on a copy of the mirror, for an edit that is to be refused: a real
    /// editor puts back what the core refuses, so the mirror never holds it.
    async fn attempt_paragraph(&self, text: &str) -> Result<(), ClientError> {
        let copy =
            Document::from_updates([self.mirror.lock().unwrap().encode().unwrap().as_slice()])
                .unwrap();
        let update = {
            let doc = copy.doc().unwrap();
            let fragment = doc.get_or_insert_xml_fragment(scribant_docs::FRAGMENT);
            let mut txn = doc.transact_mut();
            let at = fragment.len(&txn);
            let node = fragment.insert(&mut txn, at, XmlTextPrelim::new(""));
            node.insert(&mut txn, 0, text);
            txn.encode_update_v1()
        };
        self.account
            .edit_document(&self.document, self.viewer, update)
            .await
    }

    async fn type_paragraph(&self, text: &str) -> Result<(), ClientError> {
        let update = {
            let mirror = self.mirror.lock().unwrap();
            let doc = mirror.doc().unwrap();
            let fragment = doc.get_or_insert_xml_fragment(scribant_docs::FRAGMENT);
            let mut txn = doc.transact_mut();
            let at = fragment.len(&txn);
            let node = fragment.insert(&mut txn, at, XmlTextPrelim::new(""));
            node.insert(&mut txn, 0, text);
            txn.encode_update_v1()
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

    /// Where a position in the first paragraph is, as a Yjs relative position.
    fn position(&self, at: u32) -> Vec<u8> {
        let mirror = self.mirror.lock().unwrap();
        let doc = mirror.doc().unwrap();
        let fragment = doc.get_or_insert_xml_fragment(scribant_docs::FRAGMENT);
        let txn = doc.transact();
        let Some(XmlOut::Text(text)) = fragment.get(&txn, 0) else {
            panic!("no paragraph");
        };
        text.sticky_index(&txn, at, Assoc::After)
            .unwrap()
            .encode_v1()
    }
}

async fn shows(editor: &Editor, wanted: &str) {
    eventually(&format!("{wanted:?} to show"), || async {
        editor.shows().contains(wanted).then_some(())
    })
    .await;
}

/// A mark, as Tiptap's binding writes it.
fn mark(name: &str, fields: &[(&str, &str)]) -> Attrs {
    let map: HashMap<String, Any> = fields
        .iter()
        .map(|(k, v)| ((*k).to_owned(), Any::from(*v)))
        .collect();
    let mut attrs = Attrs::new();
    attrs.insert(name.into(), Any::Map(Arc::new(map)));
    attrs
}

/// Makes the compaction jobs due, so the server makes the document's next version now.
async fn compact_now(w: &common::World) {
    let pool = sqlx::PgPool::connect(&w.config.database_url).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('coldline.jobs', 'worker', true)")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE jobs SET run_at = now() WHERE kind = 'compact_document' AND NOT parked")
        .execute(&mut *tx)
        .await
        .unwrap();
    // The workers sleep until the job's old time unless told the queue changed.
    sqlx::query("SELECT pg_notify($1, '')")
        .bind(scribant_store::JOBS_CHANNEL)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn a_commenter_comments_and_suggests_and_a_named_version_is_restored() {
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
                json!({ "title": "Release plan" }),
            ),
        )
        .await
        .unwrap()
        .id;
    for (who, role) in [(bob_id, "coldline.editor"), (cy_id, "coldline.commenter")] {
        w.store
            .grant(&w.ada, space, who, &role.parse().unwrap(), None, None)
            .await
            .unwrap();
    }
    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let addr = w.server.addr();
    let ada = enrol(&w, &ada_client, addr, &w.ada_code, w.ada.actor()).await;
    let bob_device = Device::new(&w);
    let bob_client = bob_device.start();
    let bob = enrol(&w, &bob_client, addr, &bob_code, bob_id).await;
    let cy_device = Device::new(&w);
    let cy_client = cy_device.start();
    let cy = enrol(&w, &cy_client, addr, &cy_code, cy_id).await;
    live(&ada).await;
    live(&bob).await;
    live(&cy).await;
    let id = doc.to_string();

    let ada_editor = Editor::open(&ada, doc).await;
    ada_editor.access(DocumentAccess::Edit).await;
    ada_editor
        .type_paragraph("We freeze on Tuesday.")
        .await
        .unwrap();
    let cy_editor = Editor::open(&cy, doc).await;
    cy_editor.access(DocumentAccess::Comment).await;
    shows(&cy_editor, "We freeze on Tuesday.").await;

    // Cy marks "freeze" and starts a thread on it.
    let thread = ObjectId::generate().to_string();
    cy_editor
        .edit(|txn, t| t[0].format(txn, 3, 6, mark("comment--AbCdEf12", &[("id", &thread)])))
        .await
        .unwrap();
    cy.post_document_comment(
        &id,
        &thread,
        "Can it move to Wednesday?",
        Some("freeze"),
        None,
        &[],
    )
    .await
    .unwrap();
    // Bob replies, and Ada resolves it. He reads the thread where the app shows it, in the
    // document open, which the device then keeps (decision 0184).
    let _bob_editor = Editor::open(&bob, doc).await;
    let reply = ObjectId::generate().to_string();
    eventually("Bob to hold the thread", || async {
        bob.document_threads(&id)
            .await
            .unwrap()
            .iter()
            .any(|t| t.id == thread)
            .then_some(())
    })
    .await;
    bob.post_document_comment(&id, &reply, "Fine by me.", None, Some(&thread), &[])
        .await
        .unwrap();
    eventually("the reply to reach Ada", || async {
        let threads = ada.document_threads(&id).await.unwrap();
        (threads.len() == 1 && threads[0].comments.len() == 2).then_some(())
    })
    .await;
    ada.resolve_document_thread(&id, &thread, true)
        .await
        .unwrap();
    let seen = eventually("Cy to see it resolved", || async {
        let threads = cy.document_threads(&id).await.unwrap();
        threads
            .first()
            .filter(|t| t.resolved && t.comments.len() == 2)
            .cloned()
    })
    .await;
    assert_eq!(seen.quote.as_deref(), Some("freeze"));
    assert_eq!(
        seen.words.as_deref(),
        Some("freeze"),
        "the mark reached the server"
    );
    assert_eq!(seen.comments[0].author, cy_id.to_string());
    assert_eq!(seen.comments[0].text, "Can it move to Wednesday?");
    assert_eq!(seen.comments[1].author, bob_id.to_string());

    // Cy cannot type, but suggests words of her own; Ada sees and accepts them.
    let refused = cy_editor.attempt_paragraph("Cy's own words").await;
    assert!(
        matches!(refused, Err(ClientError::NotAllowed(_))),
        "{refused:?}"
    );
    let suggestion = ObjectId::generate().to_string();
    let by = cy_id.to_string();
    cy_editor
        .edit(|txn, t| {
            t[0].insert_with_attributes(
                txn,
                13,
                "Monday or ",
                mark("insertion", &[("id", &suggestion), ("by", &by)]),
            );
        })
        .await
        .unwrap();
    let waiting = eventually("Ada to see the suggestion", || async {
        let s = ada.document_suggestions(&id).await.unwrap();
        (s.len() == 1).then_some(s)
    })
    .await;
    assert_eq!(waiting[0].id, suggestion);
    assert!(waiting[0].insertion);
    assert_eq!(waiting[0].by, cy_id.to_string());
    assert_eq!(waiting[0].text, "Monday or ");
    // Cy cannot accept her own; Ada can.
    let refused = cy.resolve_suggestion(&id, &suggestion, true).await;
    assert!(
        matches!(refused, Err(ClientError::NotAllowed(_))),
        "{refused:?}"
    );
    ada.resolve_suggestion(&id, &suggestion, true)
        .await
        .unwrap();
    eventually("Cy's editor to show it accepted", || async {
        let shown = cy_editor.shows();
        (shown.contains("on Monday or Tuesday.") && !shown.contains("insertion")).then_some(())
    })
    .await;
    assert!(ada_editor.shows().contains("on Monday or Tuesday."));
    assert!(cy.document_suggestions(&id).await.unwrap().is_empty());

    // The server makes a version with its snapshot; Bob names it.
    compact_now(&w).await;
    let version = eventually("a version with everything so far", || async {
        let versions = ada.document_versions(&id).await.unwrap();
        let newest = versions.into_iter().next()?;
        ada.document_version_xml(&id, &newest.snapshot)
            .await
            .unwrap()
            .contains("Monday or Tuesday")
            .then_some(newest)
    })
    .await;
    assert!(version.editors.contains(&w.ada.actor().to_string()));
    bob.name_document_version(&id, version.version, Some("Sent to the team"))
        .await
        .unwrap();
    eventually("the name to reach Ada", || async {
        ada.document_versions(&id)
            .await
            .unwrap()
            .iter()
            .any(|v| v.version == version.version && v.name.as_deref() == Some("Sent to the team"))
            .then_some(())
    })
    .await;
    let then = ada
        .document_version_xml(&id, &version.snapshot)
        .await
        .unwrap();

    // Ada edits on, then restores the named version: everyone's editor shows it again, with
    // its comment.
    ada_editor
        .type_paragraph("A later paragraph.")
        .await
        .unwrap();
    shows(&cy_editor, "A later paragraph.").await;
    ada.restore_document_version(&id, &version.snapshot)
        .await
        .unwrap();
    assert_eq!(ada_editor.shows(), then);
    eventually("Cy's editor to show the restored version", || async {
        (cy_editor.shows() == then).then_some(())
    })
    .await;
    let restored = ada.document_threads(&id).await.unwrap();
    assert_eq!(restored[0].words.as_deref(), Some("freeze"));
    // Cy cannot restore one.
    let refused = cy.restore_document_version(&id, &version.snapshot).await;
    assert!(
        matches!(refused, Err(ClientError::NotAllowed(_))),
        "{refused:?}"
    );

    // Ada's cursor reaches Cy, who has the document open; not Ada herself.
    ada.watch_presence(&id).await.unwrap();
    cy.watch_presence(&id).await.unwrap();
    let at = ada_editor.position(4);
    ada.set_cursor(&id, &at, &at).await.unwrap();
    let encoded = BASE64.encode(&at);
    eventually("Ada's cursor to reach Cy", || async {
        let presence = cy.presence(&id).await.unwrap()?;
        presence
            .cursors
            .iter()
            .any(|c| {
                c.user == w.ada.actor().to_string() && c.anchor == encoded && c.head == encoded
            })
            .then_some(())
    })
    .await;
    let own = ada.presence(&id).await.unwrap();
    assert!(
        own.is_none_or(|p| p.cursors.is_empty()),
        "Ada is not shown her own"
    );
    // Taken away, it goes.
    ada.set_cursor(&id, &[], &[]).await.unwrap();
    eventually("Ada's cursor to go", || async {
        let presence = cy.presence(&id).await.unwrap()?;
        presence.cursors.is_empty().then_some(())
    })
    .await;
}
