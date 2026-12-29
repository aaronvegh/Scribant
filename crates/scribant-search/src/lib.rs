//! Search (spec 4.15, 6.4, 8.6, decision 0035): one Tantivy index per org on local disk,
//! following the org's event log from a cursor kept in the index, and queries that return only
//! what the person searching can view.
//!
//! The index holds content, so it lives on the server, in a directory only the server's user
//! can read, one directory per org (spec 6.5). It can always be built again from PostgreSQL.
//! The index never decides access: it narrows the candidates, and `scribant-store`, through
//! `scribant-authz`, decides which of them the person sees.
//!
//! Used by: `scribant-server`.

mod index;
mod indexer;
mod query;
mod schema;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use scribant_model::OrgId;
use scribant_store::{PermissionContext, Store, StoreError, Wake};
use tokio::sync::{Notify, watch};
use tokio::task::JoinHandle;

use crate::index::{OrgIndex, org_dir};
pub use crate::query::{
    Hit, MAX_FILTER_VALUES, MAX_LIMIT, MAX_TEXT_CHARS, MAX_WORDS, Order, Page, Request, Segment,
};

/// How often the indexers look for orgs they do not know yet, and for events whose
/// notification was lost.
const POLL: Duration = Duration::from_secs(30);

/// How long an indexer waits after a failure before trying again.
const RETRY: Duration = Duration::from_secs(5);

/// What can go wrong.
#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The index failed.
    #[error("search index: {0}")]
    Index(#[from] tantivy::TantivyError),
    /// The index's files could not be read or written.
    #[error("search index files: {0}")]
    Io(String),
    /// The request cannot be run as it is.
    #[error("invalid search: {0}")]
    Invalid(String),
    /// The person is not an active member of the org.
    #[error("not an active member")]
    NotMember,
}

impl From<tantivy::directory::error::OpenDirectoryError> for SearchError {
    fn from(error: tantivy::directory::error::OpenDirectoryError) -> Self {
        Self::Io(error.to_string())
    }
}

/// A search result.
pub type Result<T, E = SearchError> = std::result::Result<T, E>;

/// How far an org's index has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// The last event the index's documents reflect.
    pub indexed: u64,
    /// The org's latest event.
    pub head: u64,
}

impl Progress {
    /// How many events the index has yet to take in.
    #[must_use]
    pub const fn behind(self) -> u64 {
        self.head.saturating_sub(self.indexed)
    }
}

struct Inner {
    store: Store,
    dir: PathBuf,
    indexes: Mutex<HashMap<OrgId, Arc<OrgIndex>>>,
    /// Indexes are opened one at a time: opening may remove an unusable index's files, which
    /// must not happen while another task is making them.
    opening: tokio::sync::Mutex<()>,
    /// Wakes each org's indexer.
    wakes: Mutex<HashMap<OrgId, Arc<Notify>>>,
}

/// Search for every org this server holds.
#[derive(Clone)]
pub struct Search {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Search {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Search")
            .field("dir", &self.inner.dir)
            .finish_non_exhaustive()
    }
}

impl Search {
    /// Search over `store`, with each org's index in a directory of its own under `dir`, which
    /// is made if needed, readable only by the server's user.
    ///
    /// # Errors
    /// If the directory cannot be made.
    pub fn new(store: Store, dir: &Path) -> Result<Self> {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder
            .create(dir)
            .map_err(|e| SearchError::Io(format!("{}: {e}", dir.display())))?;
        Ok(Self {
            inner: Arc::new(Inner {
                store,
                dir: dir.to_path_buf(),
                indexes: Mutex::new(HashMap::new()),
                opening: tokio::sync::Mutex::new(()),
                wakes: Mutex::new(HashMap::new()),
            }),
        })
    }

    /// `org`'s index, opened on first use.
    async fn index(&self, org: OrgId) -> Result<Arc<OrgIndex>> {
        if let Some(index) = self.opened(org) {
            return Ok(index);
        }
        let _one = self.inner.opening.lock().await;
        // Another task may have opened it while this one waited.
        if let Some(index) = self.opened(org) {
            return Ok(index);
        }
        let dir = org_dir(&self.inner.dir, org);
        let opened = tokio::task::spawn_blocking(move || OrgIndex::open(&dir))
            .await
            .map_err(|e| SearchError::Io(format!("opening the index: {e}")))??;
        let opened = Arc::new(opened);
        self.inner
            .indexes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(org, Arc::clone(&opened));
        Ok(opened)
    }

    fn opened(&self, org: OrgId) -> Option<Arc<OrgIndex>> {
        self.inner
            .indexes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&org)
            .map(Arc::clone)
    }

    /// How far `org`'s index has got: the event its documents reflect, and the org's latest
    /// (spec 10.1 "Health"). An index not yet built has taken none in.
    ///
    /// # Errors
    /// If the index cannot be opened or the org's latest event read.
    pub async fn progress(&self, org: OrgId) -> Result<Progress> {
        let index = self.index(org).await?;
        let head = self.inner.store.index_head(org).await?;
        Ok(Progress {
            indexed: index.seq().unwrap_or(0),
            head,
        })
    }

    /// Brings `org`'s index up to the org's latest event, building it first if there is none,
    /// and returns that event's sequence number.
    ///
    /// # Errors
    /// If the store or the index fails.
    pub async fn catch_up(&self, org: OrgId) -> Result<u64> {
        let index = self.index(org).await?;
        indexer::catch_up(&self.inner.store, org, &index).await
    }

    /// Removes `org`'s index, so that it is built again from PostgreSQL on its next use.
    ///
    /// # Errors
    /// If its files cannot be removed.
    pub async fn forget(&self, org: OrgId) -> Result<()> {
        let _one = self.inner.opening.lock().await;
        let index = self
            .inner
            .indexes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&org);
        if let Some(index) = index {
            // Wait for any catch-up in progress, then let the writer go before the files.
            let one = index.indexing.lock().await;
            drop(one);
            drop(index);
        }
        let dir = org_dir(&self.inner.dir, org);
        tokio::task::spawn_blocking(move || {
            if dir.exists() {
                std::fs::remove_dir_all(&dir)
                    .map_err(|e| SearchError::Io(format!("{}: {e}", dir.display())))
            } else {
                Ok(())
            }
        })
        .await
        .map_err(|e| SearchError::Io(format!("removing the index: {e}")))?
    }

    /// Searches `ctx`'s org as `ctx`'s user: only what they can view now is returned. An
    /// index not built yet is built first.
    ///
    /// # Errors
    /// [`SearchError::Invalid`] for a request too large; [`SearchError::NotMember`] for a
    /// disabled user; or if the store or the index fails.
    pub async fn query(&self, ctx: &PermissionContext, request: &Request) -> Result<Page> {
        let index = self.index(ctx.org()).await?;
        if index.seq().is_none() {
            indexer::catch_up(&self.inner.store, ctx.org(), &index).await?;
        }
        query::run(&self.inner.store, &index, ctx, request).await
    }

    /// Keeps every served org's index up to date until `stopping` turns true: woken by each
    /// commit, and every [`POLL`] in case a notification was lost or a new org was added.
    ///
    /// # Errors
    /// If the store cannot listen for events.
    pub async fn start(&self, stopping: watch::Receiver<bool>) -> Result<JoinHandle<()>> {
        let listener = self.inner.store.listen().await?;
        let search = self.clone();
        Ok(tokio::spawn(search.supervise(listener, stopping)))
    }

    fn wake(&self, org: OrgId) -> (Arc<Notify>, bool) {
        let mut wakes = self
            .inner
            .wakes
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(notify) = wakes.get(&org) {
            return (Arc::clone(notify), false);
        }
        let notify = Arc::new(Notify::new());
        wakes.insert(org, Arc::clone(&notify));
        (notify, true)
    }

    /// Starts `org`'s indexer if it is not running, and wakes it.
    fn follow(&self, org: OrgId, stopping: &watch::Receiver<bool>) {
        let (notify, new) = self.wake(org);
        if new {
            tokio::spawn(
                self.clone()
                    .index_org(org, Arc::clone(&notify), stopping.clone()),
            );
        }
        notify.notify_one();
    }

    async fn supervise(
        self,
        mut listener: scribant_store::Listener,
        mut stopping: watch::Receiver<bool>,
    ) {
        let mut poll = tokio::time::interval(POLL);
        // For the indexers it starts; `stopping` itself is awaited below.
        let indexers = stopping.clone();
        loop {
            // What woke it, decided before any further waiting.
            enum Woken {
                Stop,
                Tick,
                Event(scribant_store::Result<Wake>),
            }
            let woken = tokio::select! {
                _ = stopping.wait_for(|s| *s) => Woken::Stop,
                _ = poll.tick() => Woken::Tick,
                wake = listener.recv() => Woken::Event(wake),
            };
            match woken {
                Woken::Stop => return,
                Woken::Tick => match self.inner.store.served_orgs().await {
                    Ok(orgs) => {
                        for org in orgs {
                            self.follow(org, &indexers);
                        }
                    }
                    Err(error) => tracing::warn!(%error, "listing orgs to index"),
                },
                Woken::Event(Ok(Wake::Org(org, _))) => self.follow(org, &indexers),
                Woken::Event(Ok(Wake::All)) => {
                    let orgs: Vec<OrgId> = self
                        .inner
                        .wakes
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .keys()
                        .copied()
                        .collect();
                    for org in orgs {
                        self.follow(org, &indexers);
                    }
                }
                Woken::Event(Err(error)) => {
                    tracing::warn!(%error, "listening for events to index");
                    tokio::time::sleep(RETRY).await;
                }
            }
        }
    }

    async fn index_org(self, org: OrgId, notify: Arc<Notify>, mut stopping: watch::Receiver<bool>) {
        loop {
            tokio::select! {
                _ = stopping.wait_for(|s| *s) => return,
                () = notify.notified() => {}
            }
            if let Err(error) = self.catch_up(org).await {
                tracing::error!(%org, %error, "indexing");
                tokio::select! {
                    _ = stopping.wait_for(|s| *s) => return,
                    () = tokio::time::sleep(RETRY) => notify.notify_one(),
                }
            }
        }
    }
}
