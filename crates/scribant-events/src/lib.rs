//! The per-org event sequence, event log, cursors, and permission-filtered fan-out (spec 4.16, 6.4).
//!
//! Used by: Server.
//!
//! Every write to the store commits an event with the org's next sequence number and notifies
//! listeners (spec 6.2). A [`Hub`] listens once for the whole server and wakes the subscribers
//! of the org that wrote. Each [`Subscription`] then reads the new events through the store, as
//! its user, at a single moment of the org, and delivers only events on objects the user can
//! view at that moment (spec 4.16). When access may have changed, it works out which objects
//! in its scopes the user has gained or lost, and says so before anything else (spec 5.6).
//!
//! A subscription starts from the client's cursor. If replaying the events after it is enough,
//! it replays them. If access may have changed since only at some objects, it first asks the
//! client what it holds there ([`Delivery::Held`]), then replays them. If not (the cursor is 0
//! or too old, or access may have changed anywhere), it sends a fresh snapshot of each scope
//! instead. Either way it then sends [`Delivery::CaughtUp`] and continues live. With nothing
//! after the cursor, it sends that before working out what the client holds, which only later
//! events need.
//!
//! Every subscription also carries the directory scope (spec 5.6): it starts with a
//! [`Delivery::Directory`], and sends a new one whenever an event may have changed it and it
//! has changed (decision 0010).
//!
//! [`presence`] fans out who is online and typing, held in memory and shown only to those who
//! can view the conversation (spec 5.8, decision 0032). [`documents`] wakes the open sessions of
//! a collaborative document when an update to it is stored, on any node (decision 0107).

pub mod documents;
mod heads;
pub mod presence;
mod subscriber;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use scribant_model::{Annotation, AnnotationChange, Object, ObjectId, OrgId, PrincipalId};
use scribant_store::{Directory, Listener, PermissionContext, Store, StoreError, Wake};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;

pub use scribant_store::Scope;

use crate::subscriber::Control;

/// Deliveries a subscription buffers before it waits for its client (spec 5.5: a slow client
/// applies backpressure rather than piling up memory on the server).
const BUFFER: usize = 32;

/// How long the hub waits before listening again after its connection fails.
pub(crate) const RELISTEN_AFTER: Duration = Duration::from_secs(1);

/// What can go wrong with a subscription.
#[derive(Debug, thiserror::Error)]
pub enum EventsError {
    /// The store failed or refused.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The user is not an active member of the org.
    #[error("the user is not an active member of the org")]
    NotMember,
    /// The subscription or the hub has ended.
    #[error("the subscription has ended")]
    Closed,
}

/// The result of a subscription operation.
pub type Result<T, E = EventsError> = std::result::Result<T, E>;

/// One event, as delivered to a subscriber that can view its object (spec 4.16, 5.6).
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    /// Its sequence number in the org.
    pub seq: u64,
    /// What happened, such as `create`, `update`, `move` or `trash`.
    pub kind: String,
    /// Who did it.
    pub actor: Option<PrincipalId>,
    /// The object as it is now. Applying it is idempotent by its id and version (spec 5.6).
    pub object: Object,
    /// For an event about an annotation on the object, the annotation as it is now, or that
    /// it is gone (decision 0028). Applying it is idempotent by its id and version.
    pub annotation: Option<AnnotationChange>,
}

/// What a subscription delivers, in order.
#[derive(Debug, Clone, PartialEq)]
pub enum Delivery {
    /// Replace what the client holds of the directory with `directory`, as it was at `seq`.
    Directory {
        /// The sequence number it was read at.
        seq: u64,
        /// The directory.
        directory: Box<Directory>,
    },
    /// Replace what the client holds for `scope` with `objects`, the scope as it was at `seq`.
    Resync {
        /// The scope.
        scope: Scope,
        /// The sequence number the snapshot was taken at.
        seq: u64,
        /// Every object in the scope the user can view, live or in the trash.
        objects: Vec<Object>,
        /// The annotations on those objects the user may see: shared ones, and their own
        /// private ones (decision 0028).
        annotations: Vec<Annotation>,
    },
    /// Events up to and including `up_to`. Events on objects the user cannot view, or outside
    /// the subscription's scopes, are left out; `up_to` still moves the client's cursor past
    /// them, so that a write shows as final once the cursor reaches its sequence number.
    Events {
        /// The events.
        events: Vec<Event>,
        /// The sequence number the client has now seen everything up to.
        up_to: u64,
    },
    /// After the event at `seq`, the user can view objects in the scopes they could not
    /// before, `gained`, which the client fetches; and can no longer view `lost`, which the
    /// client deletes at once, with their cached bodies and files (spec 5.6).
    AccessChanged {
        /// The event that changed access, or the cursor when a grant lapsed.
        seq: u64,
        /// Objects the client should fetch.
        gained: Vec<ObjectId>,
        /// Objects the client must forget.
        lost: Vec<ObjectId>,
    },
    /// Access may have changed since the cursor at `roots` and below them: the client says
    /// which objects it holds there, each with its ancestors, through `reply`. It comes before
    /// the events after the cursor, which then bring the client up to date there as they would
    /// a client that stayed connected. A client that cannot say answers `None`, and is sent a
    /// snapshot instead (decision 0183).
    Held {
        /// The objects whose access may have changed.
        roots: Vec<ObjectId>,
        /// Where the answer goes.
        reply: HeldReply,
    },
    /// Catch-up is done: the client has everything up to `seq`, and what follows is live.
    CaughtUp {
        /// The sequence number caught up to.
        seq: u64,
    },
}

/// What a client holds at or below some objects: each object's id, with its ancestors as the
/// client holds it.
pub type Held = Vec<(ObjectId, Vec<ObjectId>)>;

/// The answer to a [`Delivery::Held`], given once.
#[derive(Clone)]
pub struct HeldReply(Arc<Mutex<Option<oneshot::Sender<Option<Held>>>>>);

impl HeldReply {
    fn new() -> (Self, oneshot::Receiver<Option<Held>>) {
        let (sender, receiver) = oneshot::channel();
        (Self(Arc::new(Mutex::new(Some(sender)))), receiver)
    }

    /// Answers with what the client holds, or `None` if it cannot say. Only the first answer
    /// counts.
    pub fn answer(&self, held: Option<Held>) {
        let sender = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(sender) = sender {
            let _ = sender.send(held);
        }
    }
}

impl std::fmt::Debug for HeldReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HeldReply")
    }
}

impl PartialEq for HeldReply {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The subscribers waiting on each org.
#[derive(Default)]
struct Orgs(Mutex<HashMap<OrgId, watch::Sender<u64>>>);

impl Orgs {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<OrgId, watch::Sender<u64>>> {
        // The map holds only senders, so a panic elsewhere cannot leave it inconsistent.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn watch(&self, org: OrgId) -> watch::Receiver<u64> {
        let mut orgs = self.lock();
        orgs.retain(|_, sender| sender.receiver_count() > 0);
        orgs.entry(org)
            .or_insert_with(|| watch::channel(0).0)
            .subscribe()
    }

    fn wake(&self, org: OrgId, seq: u64) {
        if let Some(sender) = self.lock().get(&org) {
            sender.send_modify(|last| *last = (*last).max(seq));
        }
    }

    fn wake_all(&self) {
        for sender in self.lock().values() {
            sender.send_modify(|_| {});
        }
    }
}

/// Fan-out for one server: listens for committed events and wakes the subscribers of the org
/// that wrote (spec 6.4).
pub struct Hub {
    store: Store,
    orgs: Arc<Orgs>,
    /// Each org's new events, read once for all its subscribers (decision 0168).
    heads: Arc<heads::Heads>,
    presence: presence::Presence,
    documents: Arc<documents::Documents>,
    listener: JoinHandle<()>,
    documents_listener: JoinHandle<()>,
}

impl Hub {
    /// Starts listening. Must run inside a Tokio runtime.
    ///
    /// # Errors
    /// If the store cannot listen.
    pub async fn start(store: Store) -> Result<Self> {
        let listener = store.listen().await?;
        let orgs = Arc::new(Orgs::default());
        let task = tokio::spawn(listen(store.clone(), listener, Arc::clone(&orgs)));
        let documents = Arc::new(documents::Documents::default());
        let documents_listener = tokio::spawn(documents::listen(
            store.clone(),
            store.listen_documents().await?,
            Arc::clone(&documents),
        ));
        let heads = Arc::new(heads::Heads::default());
        Ok(Self {
            presence: presence::Presence::new(store.clone(), Arc::clone(&orgs), Arc::clone(&heads)),
            store,
            orgs,
            heads,
            documents,
            listener: task,
            documents_listener,
        })
    }

    /// Who is online and typing (spec 5.8, decision 0032).
    #[must_use]
    pub const fn presence(&self) -> &presence::Presence {
        &self.presence
    }

    /// The open sessions of collaborative documents, woken when an update is stored
    /// (decision 0107).
    #[must_use]
    pub fn documents(&self) -> &documents::Documents {
        &self.documents
    }

    /// Wakes whenever `org` commits events, with the latest sequence number known; also, with
    /// no change, after the hub has had to listen again and may have missed some. For work that
    /// follows an org's events without a subscription, such as ending revoked devices' sessions.
    #[must_use]
    pub fn watch(&self, org: OrgId) -> watch::Receiver<u64> {
        self.orgs.watch(org)
    }

    /// Subscribes `ctx`'s user to `scopes`, starting after `cursor`, the last sequence number
    /// their client has applied (0 if none).
    ///
    /// # Errors
    /// If the user is not an active member, or cannot view the object a scope is about, which
    /// is reported as not found (decision 0008).
    pub async fn subscribe(
        &self,
        ctx: PermissionContext,
        scopes: Vec<Scope>,
        cursor: u64,
    ) -> Result<Subscription> {
        let mut reader = self.store.reader(&ctx).await?;
        if !reader.active() {
            return Err(EventsError::NotMember);
        }
        subscriber::require_roots(&mut reader, &scopes).await?;
        reader.finish().await?;
        let wake = self.heads.watch(&self.store, &self.orgs, ctx.org());
        let (out, deliveries) = mpsc::channel(BUFFER);
        let (control, commands) = mpsc::channel(1);
        let task = tokio::spawn(subscriber::run(
            self.store.clone(),
            ctx,
            scopes,
            cursor,
            wake,
            out,
            commands,
        ));
        Ok(Subscription {
            deliveries,
            control,
            task,
        })
    }
}

impl Drop for Hub {
    fn drop(&mut self) {
        self.listener.abort();
        self.documents_listener.abort();
    }
}

async fn listen(store: Store, mut listener: Listener, orgs: Arc<Orgs>) {
    loop {
        match listener.recv().await {
            Ok(Wake::Org(org, seq)) => orgs.wake(org, seq),
            Ok(Wake::All) => orgs.wake_all(),
            Err(error) => {
                tracing::warn!(%error, "the event listener failed; listening again");
                tokio::time::sleep(RELISTEN_AFTER).await;
                match store.listen().await {
                    Ok(again) => listener = again,
                    Err(error) => tracing::warn!(%error, "could not listen for events"),
                }
                // Anything committed meanwhile was not notified.
                orgs.wake_all();
            }
        }
    }
}

/// One user's subscription. Dropping it ends it.
pub struct Subscription {
    deliveries: mpsc::Receiver<Result<Delivery>>,
    control: mpsc::Sender<Control>,
    task: JoinHandle<()>,
}

impl Subscription {
    /// The next delivery. After an error, or `None`, the subscription has ended and the client
    /// subscribes again from its cursor.
    pub async fn next(&mut self) -> Option<Result<Delivery>> {
        self.deliveries.recv().await
    }

    /// A handle for changing the subscription's scopes while something else reads it.
    #[must_use]
    pub fn control(&self) -> ScopeControl {
        ScopeControl {
            control: self.control.clone(),
        }
    }

    /// Adds a scope without ending the subscription (spec 5.6). Its snapshot follows as
    /// [`Delivery::Resync`].
    ///
    /// # Errors
    /// If the user cannot view the scope's object, or the subscription has ended.
    pub async fn add_scope(&self, scope: Scope) -> Result<()> {
        self.control().add_scope(scope).await
    }

    /// Removes a scope. Objects that fall only inside it are no longer kept up to date.
    ///
    /// # Errors
    /// If the subscription has ended.
    pub async fn remove_scope(&self, scope: Scope) -> Result<()> {
        self.control().remove_scope(scope).await
    }
}

/// Changes the scopes of a [`Subscription`]. It does not keep the subscription alive.
#[derive(Clone)]
pub struct ScopeControl {
    control: mpsc::Sender<Control>,
}

impl ScopeControl {
    /// See [`Subscription::add_scope`].
    ///
    /// # Errors
    /// If the user cannot view the scope's object, or the subscription has ended.
    pub async fn add_scope(&self, scope: Scope) -> Result<()> {
        self.command(|reply| Control::Add(scope, reply)).await
    }

    /// See [`Subscription::remove_scope`].
    ///
    /// # Errors
    /// If the subscription has ended.
    pub async fn remove_scope(&self, scope: Scope) -> Result<()> {
        self.command(|reply| Control::Remove(scope, reply)).await
    }

    async fn command(
        &self,
        make: impl FnOnce(oneshot::Sender<Result<()>>) -> Control,
    ) -> Result<()> {
        let (reply, answer) = oneshot::channel();
        self.control
            .send(make(reply))
            .await
            .map_err(|_| EventsError::Closed)?;
        answer.await.map_err(|_| EventsError::Closed)?
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.task.abort();
    }
}
