//! Wakes the open sessions of a collaborative document when an update to it is stored, on any
//! node (spec 6.9, decision 0107).
//!
//! The store announces each stored update on its own channel. The hub listens once for the
//! whole server and wakes each session watching that document, which then reads the new
//! updates through the store as its user. Updates are never carried in the announcement: what
//! a session receives is always read with its user's access checked.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use scribant_model::{ObjectId, OrgId};
use scribant_store::{DocumentListener, DocumentWake, Store};
use tokio::sync::watch;

use crate::RELISTEN_AFTER;

/// The sessions waiting on each document, by the last update number announced.
#[derive(Default)]
pub struct Documents(Mutex<HashMap<(OrgId, ObjectId), watch::Sender<u64>>>);

impl Documents {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<(OrgId, ObjectId), watch::Sender<u64>>> {
        // The map holds only senders, so a panic elsewhere cannot leave it inconsistent.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Wakes whenever an update to `document` in `org` is stored, with the highest number
    /// announced; also, with no change, after the hub has had to listen again and may have
    /// missed some. Watch before reading the document, so that nothing stored between the two
    /// is missed.
    #[must_use]
    pub fn watch(&self, org: OrgId, document: ObjectId) -> watch::Receiver<u64> {
        let mut documents = self.lock();
        documents.retain(|_, sender| sender.receiver_count() > 0);
        documents
            .entry((org, document))
            .or_insert_with(|| watch::channel(0).0)
            .subscribe()
    }

    fn wake(&self, org: OrgId, document: ObjectId, n: u64) {
        if let Some(sender) = self.lock().get(&(org, document)) {
            sender.send_modify(|last| *last = (*last).max(n));
        }
    }

    fn wake_all(&self) {
        for sender in self.lock().values() {
            sender.send_modify(|_| {});
        }
    }
}

pub(crate) async fn listen(
    store: Store,
    mut listener: DocumentListener,
    documents: Arc<Documents>,
) {
    loop {
        match listener.recv().await {
            Ok(DocumentWake::Stored { org, document, n }) => documents.wake(org, document, n),
            Ok(DocumentWake::All) => documents.wake_all(),
            Err(error) => {
                tracing::warn!(%error, "the document listener failed; listening again");
                tokio::time::sleep(RELISTEN_AFTER).await;
                match store.listen_documents().await {
                    Ok(again) => listener = again,
                    Err(error) => tracing::warn!(%error, "could not listen for document updates"),
                }
                // Anything stored meanwhile was not announced.
                documents.wake_all();
            }
        }
    }
}
