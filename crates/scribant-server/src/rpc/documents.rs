//! Collaborative document sessions over RPC (spec 5.8, decision 0107).
//!
//! `Objects.openDoc` reads the document as its user, needing `view`, and answers the client's
//! state vector: the listener is sent what the client lacks, and the result carries the
//! server's state vector, which the client answers with what the server lacks. While the
//! session is open, every update stored by anyone else, on any node, is read through the store
//! as the session's user and sent on; one that falls inside a new snapshot is sent as the whole
//! document. Each update the client sends is stored as one update, with `edit` checked in the
//! transaction that stores it. Dropping the session, closing the connection or revoking the
//! device ends it, and so does the user losing `view`.

use std::cell::RefCell;
use std::rc::Rc;

use capnp::Error;
use scribant_docs::{Assembler, Document, check_state_vector, is_empty_update, parts};
use scribant_model::ObjectId;
use scribant_proto::scribant_capnp::{doc_listener, doc_session, objects};
use scribant_store::{DocumentUpdates, PermissionContext, StoreError};
use tokio::sync::{oneshot, watch};
use uuid::Uuid;

use super::Conn;
use super::convert::{object_id, refused};

/// Opens `params`' document for `ctx`'s user, and starts sending it to the listener.
pub(crate) async fn open(
    conn: &Rc<Conn>,
    ctx: PermissionContext,
    params: objects::OpenDocParams,
    mut results: objects::OpenDocResults,
) -> Result<(), Error> {
    let params = params.get()?;
    let id = object_id(params.get_id()?)?;
    let theirs = params.get_state_vector()?.to_vec();
    if !theirs.is_empty() {
        check_state_vector(&theirs)
            .map_err(|e| Error::failed(format!("malformed request: {e}")))?;
    }
    let listener = params.get_listener()?;
    // Before reading, so that nothing stored between the two is missed.
    let wake = conn.shared.hub.documents().watch(ctx.org(), id);
    let state = conn
        .shared
        .store
        .document_state(&ctx, id)
        .await
        .map_err(refused)?;
    let document = merged(id, &state.parts)?;
    let missing = if theirs.is_empty() {
        document.encode()
    } else {
        document.diff(&theirs)
    }
    .map_err(|e| failed(id, &e))?;
    let ours = document.state_vector().map_err(|e| failed(id, &e))?;
    drop(document);

    let session = Uuid::now_v7();
    let (stop, stopped) = oneshot::channel::<()>();
    let pump = Pump {
        conn: Rc::clone(conn),
        ctx: ctx.clone(),
        document: id,
        session,
        listener,
        last: state.upto,
    };
    tokio::task::spawn_local(pump.run(missing, wake, stopped));

    let mut out = results.get();
    out.set_state_vector(&ours);
    out.set_editable(state.editable);
    out.set_commentable(state.commentable);
    let session: doc_session::Client = capnp_rpc::new_client(DocSessionImpl {
        conn: Rc::clone(conn),
        ctx,
        document: id,
        session,
        assembler: RefCell::new(Assembler::default()),
        _stop: stop,
    });
    out.set_session(session);
    Ok(())
}

/// The document as stored: its snapshot, then each update after it.
fn merged(id: ObjectId, stored: &[Vec<u8>]) -> Result<Document, Error> {
    let (snapshot, updates) = stored
        .split_first()
        .ok_or_else(|| refused(StoreError::Corrupt(format!("document {id} has no content"))))?;
    let (document, left_out) = Document::merged(snapshot, updates.iter().map(Vec::as_slice))
        .map_err(|e| failed(id, &e))?;
    if left_out > 0 {
        tracing::warn!(document = %id, left_out, "stored updates could not be applied");
    }
    Ok(document)
}

fn failed(id: ObjectId, error: &scribant_docs::DocError) -> Error {
    refused(StoreError::Corrupt(format!("document {id}: {error}")))
}

/// Sends a session's listener what it lacks, then what others store.
struct Pump {
    conn: Rc<Conn>,
    ctx: PermissionContext,
    document: ObjectId,
    session: Uuid,
    listener: doc_listener::Client,
    /// The last update the listener holds.
    last: u64,
}

impl Pump {
    async fn run(
        mut self,
        missing: Vec<u8>,
        mut wake: watch::Receiver<u64>,
        mut stopped: oneshot::Receiver<()>,
    ) {
        let mut closed = self.conn.closed();
        let mut revoked = self.conn.revoked();
        if !is_empty_update(&missing).unwrap_or(false)
            && let Err(error) = self.send(&missing).await
        {
            tracing::debug!(%error, "sending a document");
            return;
        }
        loop {
            tokio::select! {
                _ = &mut stopped => return,
                _ = closed.wait_for(|c| *c) => return,
                _ = revoked.wait_for(|r| *r) => return,
                changed = wake.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    match self.catch_up().await {
                        Ok(true) => {}
                        Ok(false) => {
                            let _ = self.listener.ended_request().send().await;
                            return;
                        }
                        Err(error) => {
                            tracing::debug!(%error, "delivering document updates");
                            return;
                        }
                    }
                }
            }
        }
    }

    /// Sends what has been stored since the last update sent. Returns `false` once the user
    /// can no longer see the document.
    async fn catch_up(&mut self) -> Result<bool, Error> {
        let store = &self.conn.shared.store;
        match store
            .document_updates(&self.ctx, self.document, self.last)
            .await
        {
            Ok(DocumentUpdates::Updates(updates)) => {
                for update in updates {
                    if update.session != self.session {
                        self.send(&update.bytes).await?;
                    }
                    self.last = update.n;
                }
                Ok(true)
            }
            Ok(DocumentUpdates::Compacted) => {
                // Some it lacks are inside the snapshot now: send the whole document, which it
                // merges with what it holds.
                let state = match store.document_state(&self.ctx, self.document).await {
                    Ok(state) => state,
                    Err(StoreError::NotFound(_)) => return Ok(false),
                    Err(error) => return Err(refused(error)),
                };
                let whole = merged(self.document, &state.parts)?
                    .encode()
                    .map_err(|e| failed(self.document, &e))?;
                self.send(&whole).await?;
                self.last = state.upto;
                Ok(true)
            }
            Err(StoreError::NotFound(_)) => Ok(false),
            Err(error) => Err(refused(error)),
        }
    }

    /// Sends one update, in parts.
    async fn send(&self, update: &[u8]) -> Result<(), Error> {
        for (part, more) in parts(update) {
            let mut request = self.listener.updated_request();
            request.get().set_part(part);
            request.get().set_more(more);
            request.send().await?;
        }
        Ok(())
    }
}

/// One open document session. Dropping it stops its pump.
struct DocSessionImpl {
    conn: Rc<Conn>,
    ctx: PermissionContext,
    document: ObjectId,
    session: Uuid,
    assembler: RefCell<Assembler>,
    _stop: oneshot::Sender<()>,
}

impl doc_session::Server for DocSessionImpl {
    async fn update(
        self: Rc<Self>,
        params: doc_session::UpdateParams,
        _results: doc_session::UpdateResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        // Parts are taken in the order they were sent, before anything is awaited.
        let whole = self
            .assembler
            .borrow_mut()
            .push(params.get_part()?, params.get_more())
            .map_err(|e| Error::failed(format!("malformed request: {e}")))?;
        let Some(update) = whole else {
            return Ok(());
        };
        self.conn
            .shared
            .store
            .add_document_update(&self.ctx, self.document, self.session, &update)
            .await
            .map_err(refused)?;
        Ok(())
    }
}
