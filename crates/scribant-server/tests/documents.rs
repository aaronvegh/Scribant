//! Collaborative document sessions over a real server (spec 5.8, decision 0107): an editor's
//! updates reach the document's other sessions, a large one in parts; a viewer's are refused;
//! and a session ends once its user can no longer see the document.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use capnp::capability::Rc as CapRc;
use common::{Mode, World, objects as objects_of, world};
use scribant_docs::{Assembler, Document, PART_BYTES};
use scribant_model::{ObjectId, builtin};
use scribant_proto::scribant_capnp::{doc_listener, doc_session, objects};
use scribant_store::NewObject;
use serde_json::json;
use tokio::task::LocalSet;
use uuid::Uuid;
use yrs::{ReadTxn as _, Text as _, Transact as _, XmlFragment as _, XmlTextPrelim};

/// What a session's listener has been sent: each whole update, and whether it ended.
#[derive(Default)]
struct Heard {
    updates: Vec<Vec<u8>>,
    parts: usize,
    ended: bool,
    assembler: Assembler,
}

struct Listener(Rc<RefCell<Heard>>);

impl doc_listener::Server for Listener {
    async fn updated(
        self: CapRc<Self>,
        params: doc_listener::UpdatedParams,
    ) -> Result<(), capnp::Error> {
        let params = params.get()?;
        let mut heard = self.0.borrow_mut();
        heard.parts += 1;
        if let Some(update) = heard
            .assembler
            .push(params.get_part()?, params.get_more())
            .unwrap()
        {
            heard.updates.push(update);
        }
        Ok(())
    }

    async fn ended(
        self: CapRc<Self>,
        _params: doc_listener::EndedParams,
    ) -> Result<(), capnp::Error> {
        self.0.borrow_mut().ended = true;
        Ok(())
    }
}

/// An open session: what it was told on opening, and what it hears.
struct Opened {
    session: doc_session::Client,
    state_vector: Vec<u8>,
    editable: bool,
    heard: Rc<RefCell<Heard>>,
}

async fn open(
    objects: &objects::Client,
    id: ObjectId,
    state_vector: &[u8],
) -> Result<Opened, capnp::Error> {
    let heard = Rc::new(RefCell::new(Heard::default()));
    let listener: doc_listener::Client = capnp_rpc::new_client(Listener(Rc::clone(&heard)));
    let mut request = objects.open_doc_request();
    request.get().set_id(id.as_uuid().as_bytes());
    request.get().set_state_vector(state_vector);
    request.get().set_listener(listener);
    let response = request.send().promise.await?;
    let r = response.get()?;
    Ok(Opened {
        session: r.get_session()?,
        state_vector: r.get_state_vector()?.to_vec(),
        editable: r.get_editable(),
        heard,
    })
}

async fn send(session: &doc_session::Client, update: &[u8]) -> Result<(), capnp::Error> {
    for (part, more) in scribant_docs::parts(update) {
        let mut request = session.update_request();
        request.get().set_part(part);
        request.get().set_more(more);
        request.send().promise.await?;
    }
    Ok(())
}

/// An edit to `replica`: a new paragraph of `text`, as the editor would send it.
fn typed(replica: &Document, text: &str) -> Vec<u8> {
    let doc = replica.doc().unwrap();
    let fragment = doc.get_or_insert_xml_fragment(scribant_docs::FRAGMENT);
    let before = doc.transact().state_vector();
    {
        let mut txn = doc.transact_mut();
        let at = fragment.len(&txn);
        let node = fragment.insert(&mut txn, at, XmlTextPrelim::new(""));
        node.insert(&mut txn, 0, text);
    }
    doc.transact().encode_diff_v1(&before)
}

async fn until(heard: &Rc<RefCell<Heard>>, what: &str, done: impl Fn(&Heard) -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_mins(1);
    while !done(&heard.borrow()) {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn new_document(w: &World, parent: ObjectId, title: &str) -> ObjectId {
    w.store
        .create(
            &w.ada,
            NewObject::new(builtin::document(), parent, json!({ "title": title })),
        )
        .await
        .unwrap()
        .id
}

/// What the store holds of a document, as XML.
async fn stored(w: &World, id: ObjectId) -> String {
    let state = w.store.document_state(&w.ada, id).await.unwrap();
    let (snapshot, rest) = state.parts.split_first().unwrap();
    Document::merged(snapshot, rest.iter().map(Vec::as_slice))
        .unwrap()
        .0
        .xml()
        .unwrap()
}

#[tokio::test]
async fn an_editors_updates_reach_the_other_sessions_in_parts() {
    let w = world(Mode::Proxy).await;
    LocalSet::new()
        .run_until(async {
            // Ben edits on two devices' sessions at once.
            let doc = new_document(&w, w.space, "Plan").await;
            let one = objects_of(&w.connect().await.sign_in(&w).await).await;
            let two = objects_of(&w.connect().await.sign_in(&w).await).await;
            let first = open(&one, doc, &[]).await.unwrap();
            let second = open(&two, doc, &[]).await.unwrap();
            assert!(first.editable && second.editable);

            let replica = Document::new();
            let small = typed(&replica, "Hello, café ☕");
            send(&first.session, &small).await.unwrap();
            // Over 512 KiB: it crosses in parts, both ways.
            let big = typed(&replica, &"lorem ipsum ".repeat(PART_BYTES / 8));
            assert!(big.len() > PART_BYTES);
            send(&first.session, &big).await.unwrap();
            until(&second.heard, "both updates", |h| h.updates.len() == 2).await;
            assert!(second.heard.borrow().parts > 2);
            assert_eq!(
                second.heard.borrow().updates,
                vec![small.clone(), big.clone()]
            );
            assert_eq!(stored(&w, doc).await, replica.xml().unwrap());

            // An update stored from elsewhere reaches both; neither hears its own back.
            let from_ada = typed(&replica, "Ada was here");
            w.store
                .add_document_update(&w.ada, doc, Uuid::now_v7(), &from_ada)
                .await
                .unwrap();
            until(&first.heard, "Ada's update", |h| h.updates.len() == 1).await;
            until(&second.heard, "Ada's update", |h| h.updates.len() == 3).await;
            assert_eq!(first.heard.borrow().updates, vec![from_ada]);

            // A third session, opened with what the second holds, is sent only what it lacks:
            // nothing; and the server's state vector says it has everything.
            let held =
                Document::from_updates(second.heard.borrow().updates.iter().map(Vec::as_slice))
                    .unwrap();
            let third = open(&one, doc, &held.state_vector().unwrap())
                .await
                .unwrap();
            assert_eq!(third.state_vector, held.state_vector().unwrap());
            tokio::time::sleep(Duration::from_millis(200)).await;
            assert!(third.heard.borrow().updates.is_empty());
            // A fourth, holding nothing, is sent the whole document in parts.
            let fourth = open(&two, doc, &[]).await.unwrap();
            until(&fourth.heard, "the whole document", |h| {
                h.updates.len() == 1
            })
            .await;
            let whole =
                Document::from_updates([fourth.heard.borrow().updates[0].as_slice()]).unwrap();
            assert_eq!(whole.xml().unwrap(), replica.xml().unwrap());

            // Malformed input fails the call; the session goes on.
            assert!(open(&one, doc, &[0xff, 0xff]).await.is_err());
            assert!(send(&first.session, &[0xff; 9]).await.is_err());
            let more = typed(&replica, "still open");
            send(&first.session, &more).await.unwrap();
            until(&second.heard, "the next update", |h| h.updates.len() == 4).await;
        })
        .await;
}

#[tokio::test]
async fn a_viewers_updates_are_refused_and_their_session_ends_with_their_access() {
    let w = world(Mode::Proxy).await;
    LocalSet::new()
        .run_until(async {
            // A restricted space of Ada's, where Ben may only view one document.
            let board = w
                .store
                .create(&w.ada, {
                    let mut new = NewObject::new(
                        builtin::space(),
                        w.store.get(&w.ada, w.space).await.unwrap().parent.unwrap(),
                        json!({ "name": "Board" }),
                    );
                    new.inherits = false;
                    new
                })
                .await
                .unwrap()
                .id;
            let doc = new_document(&w, board, "Minutes").await;
            let hidden = new_document(&w, board, "Hidden").await;
            let grant = w
                .store
                .grant(
                    &w.ada,
                    doc,
                    w.ben.actor(),
                    &"coldline.viewer".parse().unwrap(),
                    None,
                    None,
                )
                .await
                .unwrap();
            let replica = Document::new();
            w.store
                .add_document_update(&w.ada, doc, Uuid::now_v7(), &typed(&replica, "Agenda"))
                .await
                .unwrap();

            let objects = objects_of(&w.connect().await.sign_in(&w).await).await;
            // What Ben cannot see does not exist.
            let refused = open(&objects, hidden, &[]).await.err().unwrap();
            assert!(refused.to_string().contains("no object"), "{refused}");
            let viewer = open(&objects, doc, &[]).await.unwrap();
            assert!(!viewer.editable);
            until(&viewer.heard, "the document", |h| h.updates.len() == 1).await;

            // Ben's update is refused, and nothing is stored.
            let mine = typed(&Document::new(), "Ben's note");
            let refused = send(&viewer.session, &mine).await.err().unwrap();
            assert!(refused.to_string().contains("not allowed"), "{refused}");
            assert_eq!(stored(&w, doc).await, replica.xml().unwrap());

            // He still hears Ada's edits.
            w.store
                .add_document_update(&w.ada, doc, Uuid::now_v7(), &typed(&replica, "Item 1"))
                .await
                .unwrap();
            until(&viewer.heard, "Ada's edit", |h| h.updates.len() == 2).await;

            // Once he cannot see it, the next edit ends his session instead of reaching him.
            w.store.revoke(&w.ada, grant.id).await.unwrap();
            w.store
                .add_document_update(&w.ada, doc, Uuid::now_v7(), &typed(&replica, "Secret"))
                .await
                .unwrap();
            until(&viewer.heard, "the session to end", |h| h.ended).await;
            assert_eq!(viewer.heard.borrow().updates.len(), 2);
        })
        .await;
}
