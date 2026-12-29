//! Collaborative documents in the client core (spec 5.8, 5.11, decisions 0013 and 0107).
//!
//! The core owns each document: it keeps every update it has made or been sent in the
//! account's encrypted database, so a document opens offline, and an edit made offline is
//! never lost. The editor holds a Yjs mirror, which it fills from [`Account::open_document`]
//! and edits through [`Account::edit_document`]; updates from elsewhere reach it as
//! [`DocumentEvent::Updated`].
//!
//! While signed in, the engine keeps a session open on the server for each open document, and
//! opens one for each document with edits the server has not yet stored. Each session starts
//! by exchanging state vectors: the server sends what the core lacks, and the core answers
//! with what the server lacks, which carries every edit made offline. There is no outbox for
//! documents: an edit counts as sent once the server has stored an update holding it.

use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use ts_rs::TS;

use capnp::capability::Rc as CapRc;
use rusqlite::{OptionalExtension as _, params};
use scribant_docs::{Assembler, Document, is_empty_update, parts};
use scribant_model::ObjectId;
use scribant_proto::scribant_capnp::{doc_listener, doc_session, objects};

use crate::client::{Account, parse_id};
use crate::document_notes::decode_snapshot;
use crate::engine::Shared;
use crate::error::{ClientError, Result};
use crate::store::{LocalStore, id_bytes, storage, write};

/// How many updates a document's local log holds before opening it merges them into one.
const MERGE_LOG_AT: usize = 200;

/// What the user may do with a document's content, as the server says when a session opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum DocumentAccess {
    /// Edit it.
    Edit,
    /// Add comments and suggest words, but not edit (decision 0108).
    Comment,
    /// Only read it.
    View,
}

/// What an open document's editor hears.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocumentEvent {
    /// An update made elsewhere, to apply to the editor's mirror.
    Updated(Vec<u8>),
    /// What the user may do with the document, as the server said when the session opened.
    Access(DocumentAccess),
    /// The server ended the session: the user can no longer see the document.
    Ended,
}

/// Where an open document's events go: the editor's channel.
pub type DocumentSink = Arc<dyn Fn(DocumentEvent) + Send + Sync>;

/// A document as [`Account::open_document`] opens it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedDocument {
    /// This editor's number, for editing and closing it.
    pub viewer: u64,
    /// The whole document as the core holds it, one Yjs v1 update, to fill the mirror.
    pub state: Vec<u8>,
    /// What the user may do with it, as the server last said; `None` until a session opens.
    pub access: Option<DocumentAccess>,
}

/// The account's open documents, on the engine's thread.
#[derive(Default)]
pub(crate) struct State {
    pub(crate) open: HashMap<ObjectId, Open>,
    next_viewer: u64,
    /// Counts connections, so that what a session of an earlier one says is not taken.
    connection: u64,
}

/// One open document.
pub(crate) struct Open {
    pub(crate) document: Document,
    viewers: Vec<(u64, DocumentSink)>,
    session: Option<doc_session::Client>,
    access: Option<DocumentAccess>,
    /// Held while an update is sent, so that one update's parts are never mixed with
    /// another's.
    sending: Rc<tokio::sync::Mutex<()>>,
}

impl Open {
    fn tell(&self, event: &DocumentEvent, except: Option<u64>) {
        for (viewer, sink) in &self.viewers {
            if Some(*viewer) != except {
                sink(event.clone());
            }
        }
    }
}

fn corrupt(id: ObjectId, error: &scribant_docs::DocError) -> ClientError {
    ClientError::Storage(format!("document {id}: {error}"))
}

impl LocalStore {
    /// Every update the device holds of a document, oldest first.
    fn document_log(&self, id: ObjectId) -> Result<Vec<Vec<u8>>> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT bytes FROM document_updates WHERE document = ?1 ORDER BY n")
            .map_err(storage)?;
        let rows = statement
            .query_map([id_bytes(id)], |r| r.get(0))
            .map_err(storage)?;
        rows.collect::<std::result::Result<_, _>>().map_err(storage)
    }

    /// The document as the device holds it. A long log is merged into one update first.
    pub(crate) fn load_document(&mut self, id: ObjectId) -> Result<Document> {
        let log = self.document_log(id)?;
        let (document, left_out) = match log.split_first() {
            None => (Document::new(), 0),
            Some((first, rest)) => Document::merged(first, rest.iter().map(Vec::as_slice))
                .map_err(|e| corrupt(id, &e))?,
        };
        if left_out > 0 {
            tracing::warn!(document = %id, left_out, "held updates could not be applied");
        }
        if log.len() > MERGE_LOG_AT {
            let whole = document.encode().map_err(|e| corrupt(id, &e))?;
            let tx = write(&mut self.conn)?;
            tx.execute(
                "DELETE FROM document_updates WHERE document = ?1",
                [id_bytes(id)],
            )
            .map_err(storage)?;
            tx.execute(
                "INSERT INTO document_updates (document, bytes) VALUES (?1, ?2)",
                params![id_bytes(id), whole],
            )
            .map_err(storage)?;
            tx.commit().map_err(storage)?;
        }
        Ok(document)
    }

    /// Keeps an update to a document. One the user made counts as an edit, and the number of
    /// edits so far is returned.
    pub(crate) fn keep_document_update(
        &mut self,
        id: ObjectId,
        bytes: &[u8],
        edit: bool,
    ) -> Result<u64> {
        let tx = write(&mut self.conn)?;
        tx.execute(
            "INSERT INTO document_updates (document, bytes) VALUES (?1, ?2)",
            params![id_bytes(id), bytes],
        )
        .map_err(storage)?;
        tx.execute(
            "INSERT INTO documents (id) VALUES (?1) ON CONFLICT DO NOTHING",
            [id_bytes(id)],
        )
        .map_err(storage)?;
        if edit {
            tx.execute(
                "UPDATE documents SET edits = edits + 1 WHERE id = ?1",
                [id_bytes(id)],
            )
            .map_err(storage)?;
        }
        let edits: i64 = tx
            .query_row(
                "SELECT edits FROM documents WHERE id = ?1",
                [id_bytes(id)],
                |r| r.get(0),
            )
            .map_err(storage)?;
        tx.commit().map_err(storage)?;
        u64::try_from(edits).map_err(storage)
    }

    /// How many edits the user has made to a document on this device.
    fn document_edits(&self, id: ObjectId) -> Result<u64> {
        let edits: Option<i64> = self
            .conn
            .query_row(
                "SELECT edits FROM documents WHERE id = ?1",
                [id_bytes(id)],
                |r| r.get(0),
            )
            .optional()
            .map_err(storage)?;
        u64::try_from(edits.unwrap_or(0)).map_err(storage)
    }

    /// Records that the server has stored the first `edits` edits.
    fn document_sent(&mut self, id: ObjectId, edits: u64) -> Result<()> {
        let edits = i64::try_from(edits).map_err(storage)?;
        self.conn
            .execute(
                "UPDATE documents SET sent = max(sent, ?2) WHERE id = ?1",
                params![id_bytes(id), edits],
            )
            .map_err(storage)?;
        Ok(())
    }

    /// The documents with edits the server has not yet stored.
    pub(crate) fn unsent_documents(&self) -> Result<Vec<ObjectId>> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT id FROM documents WHERE edits > sent")
            .map_err(storage)?;
        let rows = statement
            .query_map([], |r| r.get::<_, Vec<u8>>(0))
            .map_err(storage)?;
        let mut ids = Vec::new();
        for row in rows {
            let bytes = row.map_err(storage)?;
            let id = uuid::Uuid::from_slice(&bytes).map_err(storage)?;
            ids.push(ObjectId::from_uuid(id));
        }
        Ok(ids)
    }
}

/// Forgets what the device holds of a document, in the transaction that forgets its object:
/// the user can no longer see it, or it has been purged (spec 5.6).
pub(crate) fn forget(tx: &rusqlite::Transaction<'_>, id: ObjectId) -> Result<()> {
    tx.execute(
        "DELETE FROM document_updates WHERE document = ?1",
        [id_bytes(id)],
    )
    .map_err(storage)?;
    tx.execute("DELETE FROM documents WHERE id = ?1", [id_bytes(id)])
        .map_err(storage)?;
    Ok(())
}

/// Opens a session for each open document, and for each with edits not yet stored, as the
/// engine signs in. Each runs on its own, so that one slow document holds up nothing else.
pub(crate) fn start(shared: &Rc<Shared>, objects: &objects::Client) {
    let open: Vec<ObjectId> = shared.documents().open.keys().copied().collect();
    let unsent = shared
        .with_store(|s| s.unsent_documents())
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "reading which documents have edits to send");
            Vec::new()
        });
    let mut ids = open;
    for id in unsent {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    for id in ids {
        spawn_sync(shared, objects.clone(), id);
    }
}

/// A document made on this device now exists on the server. If it is open, its session could
/// not start before now, so one starts: without it, what is typed from here on would wait for
/// the next connection. If it holds content not yet sent, such as a template's, a session
/// sends it.
pub(crate) fn created(shared: &Rc<Shared>, objects: &objects::Client, id: ObjectId) {
    let waiting = shared
        .documents()
        .open
        .get(&id)
        .is_some_and(|open| open.session.is_none());
    if waiting {
        spawn_sync(shared, objects.clone(), id);
        return;
    }
    match shared.with_store(|s| s.unsent_documents()) {
        Ok(unsent) if unsent.contains(&id) => spawn_sync(shared, objects.clone(), id),
        Ok(_) => {}
        Err(error) => tracing::warn!(%error, "reading which documents have edits to send"),
    }
}

/// The connection has ended: no document has a session until the next.
pub(crate) fn stop(shared: &Shared) {
    let mut state = shared.documents();
    state.connection += 1;
    for open in state.open.values_mut() {
        open.session = None;
    }
}

/// Forgets open documents the user can no longer see, and tells their editors.
pub(crate) fn lost(shared: &Shared, ids: &[ObjectId]) {
    let mut state = shared.documents();
    for id in ids {
        if let Some(open) = state.open.remove(id) {
            open.tell(&DocumentEvent::Ended, None);
        }
    }
}

fn spawn_sync(shared: &Rc<Shared>, objects: objects::Client, id: ObjectId) {
    let shared = Rc::clone(shared);
    tokio::task::spawn_local(async move {
        if let Err(error) = sync(&shared, &objects, id).await {
            tracing::debug!(document = %id, %error, "a document session did not start");
        }
    });
}

/// The document's state vector, and whether it is open.
fn state_vector(shared: &Shared, id: ObjectId) -> Result<Vec<u8>> {
    if let Some(open) = shared.documents().open.get(&id) {
        return open.document.state_vector().map_err(|e| corrupt(id, &e));
    }
    shared
        .with_store(|s| s.load_document(id))?
        .state_vector()
        .map_err(|e| corrupt(id, &e))
}

/// What a replica with `theirs` lacks of the document as the device holds it.
fn diff(shared: &Shared, id: ObjectId, theirs: &[u8]) -> Result<Vec<u8>> {
    if let Some(open) = shared.documents().open.get(&id) {
        return open.document.diff(theirs).map_err(|e| corrupt(id, &e));
    }
    shared
        .with_store(|s| s.load_document(id))?
        .diff(theirs)
        .map_err(|e| corrupt(id, &e))
}

fn sending_lock(shared: &Shared, id: ObjectId) -> Rc<tokio::sync::Mutex<()>> {
    shared
        .documents()
        .open
        .get(&id)
        .map_or_else(Rc::default, |open| Rc::clone(&open.sending))
}

/// Opens a session for one document: exchanges state vectors, sends what the server lacks, and
/// keeps the session if the document is open.
/// Returns the session and the server's state vector.
async fn sync(
    shared: &Rc<Shared>,
    objects: &objects::Client,
    id: ObjectId,
) -> Result<(doc_session::Client, Vec<u8>)> {
    let connection = shared.documents().connection;
    let ours = state_vector(shared, id)?;
    let listener: doc_listener::Client = capnp_rpc::new_client(Listener {
        shared: Rc::clone(shared),
        document: id,
        connection,
        assembler: RefCell::new(Assembler::default()),
    });
    let mut request = objects.open_doc_request();
    request.get().set_id(id.as_uuid().as_bytes());
    request.get().set_state_vector(&ours);
    request.get().set_listener(listener);
    let response = request.send().promise.await?;
    let response = response.get()?;
    let session = response.get_session()?;
    let theirs = response.get_state_vector()?.to_vec();
    let access = if response.get_editable() {
        DocumentAccess::Edit
    } else if response.get_commentable() {
        DocumentAccess::Comment
    } else {
        DocumentAccess::View
    };
    if access == DocumentAccess::View {
        // Edits made offline by someone who may only view, or to a document now in the trash,
        // would be refused every time: they stay on this device, and are not sent.
        drop_unsent(shared, id)?;
    } else {
        let sending = sending_lock(shared, id);
        let _sending = sending.lock().await;
        // Edits made while this was sent are sent too, before the session takes live edits.
        loop {
            let edits = shared.with_store(|s| s.document_edits(id))?;
            let missing = diff(shared, id, &theirs)?;
            if !is_empty_update(&missing).map_err(|e| corrupt(id, &e))? {
                match send(&session, &missing).await {
                    Ok(()) => {}
                    // Someone who may only comment changed more offline: that will never be
                    // taken, so it stays on this device.
                    Err(ClientError::Refused(reason)) if access == DocumentAccess::Comment => {
                        tracing::warn!(document = %id, %reason, "a contribution was refused");
                        drop_unsent(shared, id)?;
                        break;
                    }
                    Err(error) => return Err(error),
                }
            }
            shared.with_store(|s| s.document_sent(id, edits))?;
            if shared.with_store(|s| s.document_edits(id))? == edits {
                break;
            }
        }
    }
    let mut state = shared.documents();
    if state.connection != connection {
        return Ok((session, theirs));
    }
    if let Some(open) = state.open.get_mut(&id) {
        open.session = Some(session.clone());
        if open.access != Some(access) {
            open.access = Some(access);
            open.tell(&DocumentEvent::Access(access), None);
        }
    }
    Ok((session, theirs))
}

/// How long [`fetch`] waits for a document to arrive.
const FETCH_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

/// Brings the device's copy of a document up to date with the server's, and waits until all
/// of it has arrived: for a template, whose content a new document starts from (decision
/// 0111). Needs the device to be online.
pub(crate) async fn fetch(shared: &Rc<Shared>, id: ObjectId) -> Result<()> {
    let objects = shared.online()?;
    let (session, theirs) = sync(shared, &objects, id).await?;
    let arrived = async {
        loop {
            let held = shared.with_store(|s| s.load_document(id))?;
            if held.holds(&theirs).map_err(|e| corrupt(id, &e))? {
                return Ok::<_, ClientError>(());
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    };
    let result = tokio::time::timeout(FETCH_WAIT, arrived)
        .await
        .map_err(|_| ClientError::Network(format!("document {id} did not arrive")))?;
    drop(session);
    result
}

/// Counts a document's edits as sent though they were not: the server will never take them.
fn drop_unsent(shared: &Shared, id: ObjectId) -> Result<()> {
    let edits = shared.with_store(|s| s.document_edits(id))?;
    if shared.with_store(|s| s.unsent_documents())?.contains(&id) {
        tracing::warn!(document = %id, "edits the server will not take are not sent");
    }
    shared.with_store(|s| s.document_sent(id, edits))
}

/// Keeps an update the user made in an open document, passes it to the document's editors but
/// `from`, and sends it while a session is open. Someone who may only comment sends only a
/// contribution, checked here first (decision 0108).
async fn submit(
    shared: &Rc<Shared>,
    id: ObjectId,
    update: Vec<u8>,
    from: Option<u64>,
) -> Result<()> {
    let user = shared.view()?.user;
    let (session, sending) = {
        let mut state = shared.documents();
        let open = state
            .open
            .get_mut(&id)
            .filter(|o| from.is_none_or(|f| o.viewers.iter().any(|(v, _)| *v == f)))
            .ok_or_else(|| ClientError::NotAllowed("the document is not open there".into()))?;
        open.document
            .check_continues(&update)
            .map_err(|e| ClientError::NotAllowed(e.to_string()))?;
        match open.access {
            Some(DocumentAccess::View) => {
                return Err(ClientError::NotAllowed(
                    "you may only view this document".into(),
                ));
            }
            Some(DocumentAccess::Comment) => open
                .document
                .check_contribution(&update, &user)
                .map_err(|e| ClientError::NotAllowed(e.to_string()))?,
            Some(DocumentAccess::Edit) | None => {}
        }
        open.document
            .apply(&update)
            .map_err(|e| ClientError::NotAllowed(e.to_string()))?;
        open.tell(&DocumentEvent::Updated(update.clone()), from);
        let session = open.session.clone().filter(|_| {
            matches!(
                open.access,
                Some(DocumentAccess::Edit | DocumentAccess::Comment)
            )
        });
        (session, Rc::clone(&open.sending))
    };
    let edits = shared.with_store(|s| s.keep_document_update(id, &update, true))?;
    let Some(session) = session else {
        return Ok(());
    };
    let _sending = sending.lock().await;
    match send(&session, &update).await {
        Ok(()) => shared.with_store(|s| s.document_sent(id, edits)),
        // Kept, and sent on the next connection.
        Err(ClientError::Network(reason)) => {
            tracing::debug!(document = %id, %reason, "an edit waits to be sent");
            Ok(())
        }
        Err(error) => Err(error),
    }
}

/// Makes a change to an open document here, as an update to submit.
fn change(
    shared: &Shared,
    id: ObjectId,
    make: impl FnOnce(&mut Document) -> scribant_docs::Result<Vec<u8>>,
) -> Result<Vec<u8>> {
    let mut state = shared.documents();
    let open = state
        .open
        .get_mut(&id)
        .ok_or_else(|| ClientError::NotAllowed("open the document first".into()))?;
    if matches!(
        open.access,
        Some(DocumentAccess::View | DocumentAccess::Comment)
    ) {
        return Err(ClientError::NotAllowed(
            "you may not edit this document".into(),
        ));
    }
    // On a copy, so that `submit` applies it, tells the editors and keeps it like any edit.
    let mut copy = Document::from_updates([open
        .document
        .encode()
        .map_err(|e| corrupt(id, &e))?
        .as_slice()])
    .map_err(|e| corrupt(id, &e))?;
    make(&mut copy).map_err(|e| ClientError::NotAllowed(e.to_string()))
}

/// Sends one update in parts.
async fn send(session: &doc_session::Client, update: &[u8]) -> Result<()> {
    for (part, more) in parts(update) {
        let mut request = session.update_request();
        request.get().set_part(part);
        request.get().set_more(more);
        request.send().promise.await?;
    }
    Ok(())
}

/// Hears a session's updates from the server.
struct Listener {
    shared: Rc<Shared>,
    document: ObjectId,
    connection: u64,
    assembler: RefCell<Assembler>,
}

impl Listener {
    fn current(&self) -> bool {
        self.shared.documents().connection == self.connection
    }

    fn take(&self, update: &[u8]) -> Result<()> {
        let id = self.document;
        scribant_docs::check_update(update).map_err(|e| ClientError::Protocol(e.to_string()))?;
        self.shared
            .with_store(|s| s.keep_document_update(id, update, false))?;
        let mut state = self.shared.documents();
        if let Some(open) = state.open.get_mut(&id) {
            if let Err(error) = open.document.apply(update) {
                tracing::warn!(document = %id, %error, "an update from the server did not apply");
                if error == scribant_docs::DocError::Failed {
                    // Start again from what is held, which has the update in it.
                    drop(state);
                    let reloaded = self.shared.with_store(|s| s.load_document(id))?;
                    let mut state = self.shared.documents();
                    if let Some(open) = state.open.get_mut(&id) {
                        open.document = reloaded;
                    }
                }
                return Ok(());
            }
            open.tell(&DocumentEvent::Updated(update.to_vec()), None);
        }
        Ok(())
    }
}

impl doc_listener::Server for Listener {
    async fn updated(
        self: CapRc<Self>,
        params: doc_listener::UpdatedParams,
    ) -> Result<(), capnp::Error> {
        let params = params.get()?;
        let whole = self
            .assembler
            .borrow_mut()
            .push(params.get_part()?, params.get_more())
            .map_err(|e| capnp::Error::failed(e.to_string()))?;
        if let Some(update) = whole
            && self.current()
        {
            self.take(&update)
                .map_err(|e| capnp::Error::failed(e.to_string()))?;
        }
        Ok(())
    }

    async fn ended(
        self: CapRc<Self>,
        _params: doc_listener::EndedParams,
    ) -> Result<(), capnp::Error> {
        if self.current() {
            let mut state = self.shared.documents();
            if let Some(open) = state.open.get_mut(&self.document) {
                open.session = None;
                open.tell(&DocumentEvent::Ended, None);
            }
        }
        Ok(())
    }
}

impl Account {
    /// Opens a document for an editor, whose events go to `sink`. Returns the document as the
    /// device holds it, which opens offline too; while signed in, a session brings it up to
    /// date, and [`DocumentEvent::Editable`] says whether the user may edit it. The device
    /// keeps it among what was opened lately (decision 0184).
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] for an id that is not one; [`ClientError::Storage`] if what
    /// is held cannot be read.
    pub async fn open_document(
        &self,
        document: &str,
        sink: DocumentSink,
    ) -> Result<OpenedDocument> {
        let id = parse_id(document)?;
        self.handle
            .call_async(move |shared| async move {
                let opening = !shared.documents().open.contains_key(&id);
                if opening {
                    let loaded = shared.with_store(|s| s.load_document(id))?;
                    shared.documents().open.insert(
                        id,
                        Open {
                            document: loaded,
                            viewers: Vec::new(),
                            session: None,
                            access: None,
                            sending: Rc::default(),
                        },
                    );
                }
                let opened = {
                    let mut state = shared.documents();
                    state.next_viewer += 1;
                    let viewer = state.next_viewer;
                    let open = state
                        .open
                        .get_mut(&id)
                        .ok_or_else(|| ClientError::Storage("the document closed".into()))?;
                    open.viewers.push((viewer, sink));
                    OpenedDocument {
                        viewer,
                        state: open.document.encode().map_err(|e| corrupt(id, &e))?,
                        access: open.access,
                    }
                };
                if opening && let Ok(objects) = shared.online() {
                    spawn_sync(&shared, objects, id);
                }
                // The device keeps what was opened lately, with its comments and notes, and
                // hears when the user can no longer see it (decision 0184).
                shared.opened(id)?;
                Ok(opened)
            })
            .await
    }

    /// Takes an edit the user made in an open document, as the editor's Yjs v1 update. It is
    /// kept on the device at once, passed to the document's other editors, and sent to the
    /// server while signed in; offline, it is sent on the next connection.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if the document is not open in that editor, the update is
    /// not one, or the server has said the user may only view it; [`ClientError::Refused`] if
    /// the server refuses it.
    pub async fn edit_document(&self, document: &str, viewer: u64, update: Vec<u8>) -> Result<()> {
        let id = parse_id(document)?;
        scribant_docs::check_update(&update).map_err(|e| ClientError::NotAllowed(e.to_string()))?;
        self.handle
            .call_async(
                move |shared| async move { submit(&shared, id, update, Some(viewer)).await },
            )
            .await
    }

    /// Accepts or rejects a suggestion in an open document (decision 0108): accepting an
    /// insertion keeps its words and rejecting one removes them; accepting a deletion removes
    /// its words and rejecting one keeps them. Every editor of it hears the change.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if the document is not open, or the user may not edit it.
    pub async fn resolve_suggestion(
        &self,
        document: &str,
        suggestion: &str,
        accept: bool,
    ) -> Result<()> {
        let id = parse_id(document)?;
        let suggestion = suggestion.to_owned();
        self.handle
            .call_async(move |shared| async move {
                let update = change(&shared, id, |d| d.resolve_suggestion(&suggestion, accept))?;
                if is_empty_update(&update).unwrap_or(true) {
                    return Ok(());
                }
                submit(&shared, id, update, None).await
            })
            .await
    }

    /// Restores a version of an open document, by its snapshot as [`Account::document_versions`]
    /// gives it (decision 0108): its paragraphs replace the document's, with their comments and
    /// suggestions. Everything since stays in the history. Every editor of it hears the change.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if the document is not open, the user may not edit it, or
    /// the snapshot is not one of its versions.
    pub async fn restore_document_version(&self, document: &str, snapshot: &str) -> Result<()> {
        let id = parse_id(document)?;
        let snapshot = decode_snapshot(snapshot)?;
        self.handle
            .call_async(move |shared| async move {
                let update = change(&shared, id, |d| d.restore(&snapshot))?;
                submit(&shared, id, update, None).await
            })
            .await
    }

    /// Closes a document in one editor. Once no editor has it open its session ends; edits
    /// not yet stored are still sent, now if signed in, or on the next connection.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] for an id that is not one.
    pub async fn close_document(&self, document: &str, viewer: u64) -> Result<()> {
        let id = parse_id(document)?;
        self.handle
            .call_async(move |shared| async move {
                let closed = {
                    let mut state = shared.documents();
                    let Some(open) = state.open.get_mut(&id) else {
                        return Ok(());
                    };
                    open.viewers.retain(|(v, _)| *v != viewer);
                    if open.viewers.is_empty() {
                        state.open.remove(&id);
                        true
                    } else {
                        false
                    }
                };
                if closed
                    && shared.with_store(|s| s.unsent_documents())?.contains(&id)
                    && let Ok(objects) = shared.online()
                {
                    spawn_sync(&shared, objects, id);
                }
                Ok(())
            })
            .await
    }

    /// The document as the device holds it, as XML: everything the editor shows, with its
    /// formatting. For tests and Claude's tools.
    ///
    /// # Errors
    /// [`ClientError::Storage`] if what is held cannot be read.
    pub async fn document_xml(&self, document: &str) -> Result<String> {
        let id = parse_id(document)?;
        self.handle
            .call(move |shared| {
                if let Some(open) = shared.documents().open.get(&id) {
                    return open.document.xml().map_err(|e| corrupt(id, &e));
                }
                shared
                    .with_store(|s| s.load_document(id))?
                    .xml()
                    .map_err(|e| corrupt(id, &e))
            })
            .await
    }

    /// Whether the device holds edits to a document the server has not yet stored.
    ///
    /// # Errors
    /// [`ClientError::Storage`] if the database cannot be read.
    pub async fn document_unsent(&self, document: &str) -> Result<bool> {
        let id = parse_id(document)?;
        self.handle
            .call(move |shared| Ok(shared.with_store(|s| s.unsent_documents())?.contains(&id)))
            .await
    }
}
