//! One account's engine: its own thread, connection, sync and outbox (spec 5.4, 5.6, 5.7, 9.1).
//!
//! Each account runs on its own thread, with a single-threaded Tokio runtime and a `LocalSet`,
//! because Cap'n Proto RPC objects are not `Send`. The thread owns the account's local store.
//! Everything else talks to it through an [`AccountHandle`], which is `Send`.
//!
//! The engine connects, signs in with the pinned org key, and syncs from its cursor with the
//! scopes it already holds (spec 5.4). The org root's container scope is added once the
//! directory names the root. While signed in it sends the outbox in batches. When the
//! connection drops it backs off, from 1 second up to 60, with random jitter (spec 5.13), and
//! connects again. When the server says the device is revoked, it wipes the account: the
//! database, its key and the device key (spec 5.3, 5.11).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use capnp::capability::Rc as CapRc;
use scribant_model::{Object, ObjectId, OrgId, builtin};
use scribant_proto::convert;
use scribant_proto::scribant_capnp::files as files_capnp;
use scribant_proto::scribant_capnp::{apps, objects, scope, session, sync_handle, sync_listener};
use tokio::sync::{Notify, mpsc, oneshot};

use crate::connection::{Connection, Endpoint, Standing};
use crate::error::{ClientError, Result};
use crate::keys::{DeviceKey, KeyVault};
use crate::secrets::SecretStore;
use crate::store::{AccountRecord, AnnotationUpdate, LocalStore, Scope};
use crate::view::{AccountView, Change, ConnectionView, UndoneView};

/// The shortest and longest wait before connecting again (spec 5.13).
const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_mins(1);

/// How long the server has to answer when the app comes back, before the connection is taken
/// for dead. On a working connection the answer takes a round trip.
const RESUME_CHECK: Duration = Duration::from_secs(5);
/// How long the org's new address may take to answer, and how soon it is tried again after it
/// did not (decision 0199).
const MOVE_TRY: Duration = Duration::from_secs(30);
const MOVE_AGAIN: Duration = Duration::from_mins(10);

/// What the engine needs to wipe the account (spec 5.11).
pub(crate) struct Wipe {
    pub(crate) folder: PathBuf,
    pub(crate) secrets: Arc<dyn SecretStore>,
    pub(crate) vault: Arc<dyn KeyVault>,
    pub(crate) database_secret: String,
    pub(crate) key_label: String,
    /// Where the account's sign-in details are kept for push, and its device (decision 0144).
    pub(crate) push: Option<(Arc<dyn crate::push::PushAccounts>, scribant_model::DeviceId)>,
}

impl Wipe {
    /// Deletes the account's database, its key and the device key. Each is tried even if an
    /// earlier one fails; the first failure is returned.
    pub(crate) fn run(&self) -> Result<()> {
        let results = [
            LocalStore::delete_files(&self.folder),
            self.secrets.delete(&self.database_secret),
            self.vault.delete(&self.key_label),
            self.push
                .as_ref()
                .map_or(Ok(()), |(push, device)| push.delete(*device)),
            match std::fs::remove_dir_all(&self.folder) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    Err(ClientError::Storage(e.to_string()))
                }
                _ => Ok(()),
            },
        ];
        results.into_iter().find(Result::is_err).unwrap_or(Ok(()))
    }
}

/// The account's state, shared by the engine's tasks on its thread.
pub struct Shared {
    id: String,
    store: RefCell<Option<LocalStore>>,
    status: RefCell<ConnectionView>,
    /// How far a snapshot has come, while one arrives (decision 0172).
    getting: Cell<Option<crate::view::Getting>>,
    on_change: Arc<dyn Fn(Change) + Send + Sync>,
    outbox_wake: Notify,
    /// The server's objects capability while signed in, for requests that need the server.
    online: RefCell<Option<objects::Client>>,
    /// The server's files capability while signed in.
    files: RefCell<Option<files_capnp::Client>>,
    /// The session itself while signed in, for calls on it such as search.
    session: RefCell<Option<session::Client>>,
    /// Wakes the upload sender: there is a new upload, or one to try again.
    uploads_wake: Notify,
    /// One download of each cache entry at a time.
    downloads: RefCell<crate::files::DownloadLocks>,
    /// Presence: what the UI watches, and what the server says (decision 0032).
    presence: RefCell<crate::presence::State>,
    /// Open collaborative documents and their sessions (decision 0107).
    documents: RefCell<crate::documents::State>,
    /// The UI's live queries (spec 9.2).
    live: RefCell<crate::live::Registry>,
    /// Wakes the live queries' runner: something they watch changed.
    live_wake: Notify,
    /// The notifications this run has marked read as already seen (decision 0145). Each is
    /// marked once: a mark the server refused leaves it unread, and marking it again would
    /// only be refused again, as often as the notifications change.
    seen_marked: RefCell<HashSet<String>>,
    /// The refused changes this run undid, newest last, at most [`UNDONE_KEPT`], for a caller
    /// with no screen, such as the CLI, to say why its change did not happen (decision 0148).
    undone: RefCell<std::collections::VecDeque<UndoneView>>,
    /// Wakes the session's scope keeper: what the device should keep may have changed.
    scopes_wake: Notify,
    /// Whether the keeper left a scope unasked for until the outbox's next answer: its place is
    /// one the server is still to make.
    scopes_waiting: Cell<bool>,
    /// Docs' Shared with me as the server last gave it (decision 0184).
    given: RefCell<Vec<Object>>,
    /// The scopes the server refused this session, as the user cannot see them.
    refused: RefCell<HashSet<Scope>>,
    /// What this session asked the server to keep, so that the account is live once all of it
    /// is held; none before the session knows (decision 0184).
    wanted: RefCell<Option<HashSet<Scope>>>,
    /// The scopes whose first snapshot is arriving, with how far each has come (decisions
    /// 0172 and 0184), so a screen can show something opened for the first time filling in.
    filling: RefCell<HashMap<Scope, crate::view::Getting>>,
    /// When the org's server ends, if it is a demo (decision 0198), as the directory last said.
    ends_at: tokio::sync::watch::Sender<Option<time::OffsetDateTime>>,
    /// The org's main address (decision 0199), as the directory last said.
    address: tokio::sync::watch::Sender<Option<String>>,
    wipe: Wipe,
}

impl Shared {
    /// Runs `f` with the store. Fails with [`ClientError::NoAccount`] once the account has been
    /// wiped.
    ///
    /// # Errors
    /// What `f` returns, or [`ClientError::NoAccount`].
    pub fn with_store<T>(&self, f: impl FnOnce(&mut LocalStore) -> Result<T>) -> Result<T> {
        let mut store = self.store.borrow_mut();
        let store = store.as_mut().ok_or(ClientError::NoAccount)?;
        f(store)
    }

    /// The account's record.
    ///
    /// # Errors
    /// If the store cannot be read, or holds no account.
    pub fn record(&self) -> Result<AccountRecord> {
        self.with_store(|s| s.account()?.ok_or(ClientError::NoAccount))
    }

    /// The account, as the UI lists it.
    ///
    /// # Errors
    /// If the store cannot be read.
    pub fn view(&self) -> Result<AccountView> {
        let record = self.record()?;
        let (cursor, (pending, _)) = self.with_store(|s| Ok((s.cursor()?, s.outbox_counts()?)))?;
        let org_fingerprint = scribant_model::PublicKey::from_sec1(&record.org_key)
            .map_err(|_| ClientError::Protocol("the pinned org key is not a key".into()))?
            .fingerprint_hex();
        Ok(AccountView {
            id: self.id.clone(),
            org_name: record.org_name,
            org_fingerprint,
            host: record.host,
            user: record.user.to_string(),
            user_name: record.user_name,
            device: record.device.to_string(),
            // A device that waits for approval says so from the moment it has enrolled.
            connection: if record.pending {
                ConnectionView::WaitingForApproval
            } else {
                self.status.borrow().clone()
            },
            cursor,
            pending,
            getting: self.getting.get(),
            ends_at: self.ends_at.borrow().map(crate::outbox::rfc3339),
        })
    }

    /// Tells the UI something changed, and runs again the live queries it touches.
    pub fn changed(&self, change: Change) {
        if self.live.borrow_mut().mark(&change) {
            self.live_wake.notify_one();
        }
        (self.on_change)(change);
    }

    /// Tells of `change`, which touched `touched`: it wakes only the live queries that read
    /// what it touched.
    pub(crate) fn changed_touching(&self, change: Change, touched: crate::touched::Touched) {
        if self.live.borrow_mut().mark_touching(&change, touched) {
            self.live_wake.notify_one();
        }
        (self.on_change)(change);
    }

    pub(crate) const fn live(&self) -> &RefCell<crate::live::Registry> {
        &self.live
    }

    pub(crate) const fn live_wake(&self) -> &Notify {
        &self.live_wake
    }

    pub(crate) fn seen_marked(&self) -> std::cell::RefMut<'_, HashSet<String>> {
        self.seen_marked.borrow_mut()
    }

    /// Takes the undone changes `about` names, by the change's id or its object's, or every
    /// one for `None`.
    pub(crate) fn take_undone(&self, about: Option<&str>) -> Vec<UndoneView> {
        let mut undone = self.undone.borrow_mut();
        let (taken, kept): (Vec<_>, Vec<_>) = undone
            .drain(..)
            .partition(|u| about.is_none_or(|a| u.change == a || u.object == a));
        *undone = kept.into();
        taken
    }

    fn account_changed(&self) {
        self.changed(Change::Account {
            account: self.id.clone(),
        });
    }

    /// The scope that keeps the place `id`: it and everything in it, such as a channel's
    /// messages, a folder's items, an issue's comments or a message's replies. The org's root
    /// is never kept whole.
    fn scope_for(&self, id: ObjectId) -> Result<Scope> {
        let directory = self.with_store(|s| s.directory())?;
        let root = directory
            .as_ref()
            .and_then(|d| d.root())
            .is_some_and(|r| r.parse() == Ok(id));
        Ok(if root {
            Scope::Object(id)
        } else {
            Scope::Container(id)
        })
    }

    /// Remembers that the user opened the place `id`, so the device keeps it while it is among
    /// the most recently opened, and asks for it if it does not yet (decision 0184).
    ///
    /// # Errors
    /// If the store cannot be read or written.
    pub(crate) fn opened(&self, id: ObjectId) -> Result<()> {
        let scope = self.scope_for(id)?;
        let new = self.with_store(|s| s.opened_scope(scope, time::OffsetDateTime::now_utc()))?;
        if new {
            self.scopes_wake.notify_one();
        }
        Ok(())
    }

    /// Whether the place `id` is on the device, and its name (decision 0184).
    ///
    /// # Errors
    /// If the store cannot be read.
    pub(crate) fn holding(&self, id: ObjectId) -> Result<crate::view::HoldingView> {
        use crate::view::{HoldingState, HoldingView};
        let scope = self.scope_for(id)?;
        let (held, name) = self.with_store(|s| {
            let directory = s.directory()?;
            let navigation = directory.map(|d| d.navigation).unwrap_or_default();
            let parents: HashMap<String, Option<String>> = navigation
                .iter()
                .map(|e| (e.id.clone(), e.parent.clone()))
                .collect();
            let object = s.object(id)?;
            let name = navigation
                .iter()
                .find(|e| e.id.parse() == Ok(id))
                .map(|e| e.name.clone())
                .filter(|n| !n.is_empty())
                .or_else(|| {
                    object.as_ref().and_then(|o| {
                        ["name", "title", "subject"]
                            .iter()
                            .find_map(|f| o.body.get(*f).and_then(|v| v.as_str()))
                            .map(str::to_owned)
                    })
                });
            let scopes = s.held_scopes()?;
            let held = match scope {
                // Held if it, or a container it is in, is a scope held.
                Scope::Container(_) => {
                    let mut at = Some(id.to_string());
                    let mut found = false;
                    while let Some(current) = at {
                        if current
                            .parse()
                            .is_ok_and(|c| scopes.contains(&Scope::Container(c)))
                        {
                            found = true;
                            break;
                        }
                        at = parents.get(&current).cloned().flatten();
                    }
                    found
                }
                Scope::Object(_) | Scope::Own => object.is_some(),
            };
            Ok((held, name))
        })?;
        let filling = self.filling.borrow().get(&scope).copied();
        let refused = self.refused.borrow().contains(&scope);
        let state = match filling {
            _ if refused && !held => HoldingState::Unavailable,
            Some(g) => HoldingState::Getting {
                received: g.received,
                total: g.total,
            },
            None if held => HoldingState::Held,
            None if self.online.borrow().is_some() => HoldingState::Getting {
                received: 0,
                total: None,
            },
            None => HoldingState::Missing,
        };
        Ok(HoldingView { name, state })
    }

    /// Docs' Shared with me as the server last gave it.
    pub(crate) fn shared_with_me(&self) -> std::cell::Ref<'_, Vec<Object>> {
        self.given.borrow()
    }

    /// Asks the server for Docs' Shared with me again, every page, while online; what it
    /// gives shows in Docs' listing (decision 0184).
    pub(crate) fn refresh_shared_with_me(self: &Rc<Self>) {
        let Some(objects) = self.online.borrow().clone() else {
            return;
        };
        let shared = Rc::clone(self);
        tokio::task::spawn_local(async move {
            match shared_with_me(&objects, shared.record().map(|r| r.org)).await {
                Ok(found) => {
                    *shared.given.borrow_mut() = found;
                    shared.changed(Change::Objects {
                        account: shared.id.clone(),
                    });
                }
                Err(error) => {
                    tracing::info!(account = %shared.id, %error, "Shared with me could not be read");
                }
            }
        });
    }

    fn set_getting(&self, getting: Option<crate::view::Getting>) {
        if self.getting.get() != getting {
            self.getting.set(getting);
            self.account_changed();
        }
    }

    /// A device with nothing yet, at cursor 0, is sent the whole org; until its first part
    /// comes, how large it is is not known (decision 0172).
    fn getting_from(&self, cursor: u64) {
        if cursor == 0 {
            self.set_getting(Some(crate::view::Getting {
                received: 0,
                total: None,
            }));
        }
    }

    fn set_status(&self, status: ConnectionView) {
        if *self.status.borrow() != status {
            *self.status.borrow_mut() = status;
            self.account_changed();
        }
    }

    /// The server's objects capability, while signed in.
    ///
    /// # Errors
    /// [`ClientError::Network`] when offline.
    pub fn online(&self) -> Result<objects::Client> {
        self.online.borrow().clone().ok_or_else(|| {
            ClientError::Network("this needs the server, and the device is offline".into())
        })
    }

    /// The account's local id.
    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    /// The account's folder.
    pub(crate) fn folder(&self) -> &std::path::Path {
        &self.wipe.folder
    }

    /// Where the account's server is.
    /// Takes back this device's request to join, while it waits for approval: the server
    /// removes it from the org's devices. The account is removed after.
    pub(crate) async fn withdraw(&self) -> Result<()> {
        let record = self.record()?;
        if !record.pending {
            return Err(ClientError::NotAllowed(
                "this device is not waiting for approval".into(),
            ));
        }
        let key = self
            .wipe
            .vault
            .find(&self.wipe.key_label)?
            .ok_or_else(|| ClientError::NotAllowed("this device's key is missing".into()))?;
        let connection = Connection::open(&self.endpoint()?).await?;
        connection
            .withdraw(&record.org_key()?, record.device, key.as_ref())
            .await
    }

    /// Keeps that this device has been approved: from now on it signs in.
    fn approved(&self) -> Result<()> {
        self.with_store(|s| {
            let mut record = s.account()?.ok_or(ClientError::NoAccount)?;
            record.pending = false;
            s.set_account(&record)
        })
    }

    pub(crate) fn endpoint(&self) -> Result<Endpoint> {
        let record = self.record()?;
        Ok(Endpoint {
            host: record.host,
            port: record.port,
            connect_to: record.connect_to,
            extra_roots: record.extra_roots,
        })
    }

    /// The session, while signed in.
    ///
    /// # Errors
    /// [`ClientError::Network`] when offline.
    pub(crate) fn session_online(&self) -> Result<session::Client> {
        self.session.borrow().clone().ok_or_else(|| {
            ClientError::Network("this needs the server, and the device is offline".into())
        })
    }

    /// The server's files capability, while signed in.
    pub(crate) fn files_online(&self) -> Result<files_capnp::Client> {
        self.files.borrow().clone().ok_or_else(|| {
            ClientError::Network("this needs the server, and the device is offline".into())
        })
    }

    /// Wakes the upload sender.
    pub(crate) fn wake_uploads(&self) {
        self.uploads_wake.notify_one();
    }

    /// Waits until [`Shared::wake_uploads`].
    pub(crate) async fn uploads_woken(&self) {
        self.uploads_wake.notified().await;
    }

    /// The lock for downloading `kind`.
    pub(crate) fn download_lock(
        &self,
        kind: crate::cache::EntryKind,
    ) -> Rc<tokio::sync::Mutex<()>> {
        let mut locks = self.downloads.borrow_mut();
        // Locks no download holds or waits for are dropped as others are taken.
        locks.retain(|_, lock| Rc::strong_count(lock) > 1);
        Rc::clone(locks.entry(kind).or_default())
    }

    /// The account's presence.
    pub(crate) fn documents(&self) -> std::cell::RefMut<'_, crate::documents::State> {
        self.documents.borrow_mut()
    }

    pub(crate) fn presence(&self) -> std::cell::RefMut<'_, crate::presence::State> {
        self.presence.borrow_mut()
    }

    /// Wakes the outbox sender: there is something new to send.
    pub fn wake_outbox(&self) {
        self.outbox_wake.notify_one();
    }

    /// Closes the database. Everything after this fails with [`ClientError::NoAccount`].
    pub fn close(&self) {
        drop(self.store.borrow_mut().take());
    }

    fn wipe(&self) -> Result<()> {
        // Close the database before deleting its files.
        self.close();
        self.wipe.run()
    }
}

/// A job run on the engine's thread with the account's state.
type Job = Box<dyn FnOnce(&Rc<Shared>) + Send>;

/// A job that runs as a task on the engine's thread, for work that waits on the server.
type AsyncJob =
    Box<dyn FnOnce(Rc<Shared>) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()>>> + Send>;

enum Command {
    Run(Job),
    Spawn(AsyncJob),
    Reconnect,
    Resumed,
    Stop,
}

/// A handle on one account's engine. Dropping the last handle stops the engine.
#[derive(Clone)]
pub struct AccountHandle {
    id: String,
    commands: mpsc::UnboundedSender<Command>,
}

impl std::fmt::Debug for AccountHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountHandle")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl AccountHandle {
    /// The account's local id.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Runs `f` on the engine's thread with the account's state, and returns its result.
    ///
    /// # Errors
    /// [`ClientError::NoAccount`] if the engine has stopped; otherwise what `f` returns.
    pub async fn call<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Rc<Shared>) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (reply, answer) = oneshot::channel();
        let job: Job = Box::new(move |shared| {
            let _ = reply.send(f(shared));
        });
        self.commands
            .send(Command::Run(job))
            .map_err(|_| ClientError::NoAccount)?;
        answer.await.map_err(|_| ClientError::NoAccount)?
    }

    /// Runs `f` as a task on the engine's thread, for work that waits on the server, and
    /// returns its result. `f` makes the future there, so neither it nor what it holds need be
    /// `Send`.
    ///
    /// # Errors
    /// [`ClientError::NoAccount`] if the engine has stopped; otherwise what the future returns.
    pub async fn call_async<T, F, Fut>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(Rc<Shared>) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = Result<T>> + 'static,
    {
        let (reply, answer) = oneshot::channel();
        let job: AsyncJob = Box::new(move |shared| {
            Box::pin(async move {
                let _ = reply.send(f(shared).await);
            })
        });
        self.commands
            .send(Command::Spawn(job))
            .map_err(|_| ClientError::NoAccount)?;
        answer.await.map_err(|_| ClientError::NoAccount)?
    }

    /// Connects again now, without waiting for the back-off.
    pub fn reconnect(&self) {
        let _ = self.commands.send(Command::Reconnect);
    }

    /// The app is in front again after a time when it could not run (spec 5.13). A connection
    /// that looks open may have died meanwhile: iOS closes a suspended app's sockets without
    /// telling it (decision 0006). So the server is asked something at once, and if no answer
    /// comes soon the connection is given up and made again; a wait to try again is cut short.
    pub fn resumed(&self) {
        let _ = self.commands.send(Command::Resumed);
    }

    /// Stops the engine, even while other handles remain.
    pub fn stop(&self) {
        let _ = self.commands.send(Command::Stop);
    }
}

/// Starts an account's engine on its own thread. The receiver hears when the thread has ended,
/// with its store closed and its tasks dropped, or is disconnected if the thread panicked.
pub(crate) fn spawn(
    id: String,
    store: LocalStore,
    wipe: Wipe,
    on_change: Arc<dyn Fn(Change) + Send + Sync>,
) -> Result<(AccountHandle, std::sync::mpsc::Receiver<()>)> {
    let directory = store.directory()?;
    let ends_at = directory.as_ref().and_then(demo_end);
    let address = directory.and_then(|d| d.address);
    let (commands, receiver) = mpsc::unbounded_channel();
    let (ended_tx, ended) = std::sync::mpsc::channel();
    let thread_id = id.clone();
    std::thread::Builder::new()
        .name(format!("scribant-account-{id}"))
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    tracing::error!(%error, "starting an account's runtime");
                    return;
                }
            };
            let shared = Rc::new(Shared {
                id: thread_id,
                store: RefCell::new(Some(store)),
                status: RefCell::new(ConnectionView::Connecting),
                getting: Cell::new(None),
                on_change,
                outbox_wake: Notify::new(),
                online: RefCell::new(None),
                files: RefCell::new(None),
                session: RefCell::new(None),
                uploads_wake: Notify::new(),
                downloads: RefCell::new(crate::files::DownloadLocks::new()),
                presence: RefCell::new(crate::presence::State::default()),
                documents: RefCell::new(crate::documents::State::default()),
                live: RefCell::new(crate::live::Registry::default()),
                live_wake: Notify::new(),
                seen_marked: RefCell::new(HashSet::new()),
                undone: RefCell::new(std::collections::VecDeque::new()),
                scopes_wake: Notify::new(),
                scopes_waiting: Cell::new(false),
                refused: RefCell::new(HashSet::new()),
                given: RefCell::new(Vec::new()),
                wanted: RefCell::new(None),
                filling: RefCell::new(HashMap::new()),
                ends_at: tokio::sync::watch::Sender::new(ends_at),
                address: tokio::sync::watch::Sender::new(address),
                wipe,
            });
            // The device key is loaded here and never leaves this thread.
            let key = shared.wipe.vault.find(&shared.wipe.key_label);
            let local = tokio::task::LocalSet::new();
            local.block_on(&runtime, run(shared, key, receiver));
            drop(local);
            drop(runtime);
            let _ = ended_tx.send(());
        })
        .map_err(|e| ClientError::Storage(format!("starting an account's thread: {e}")))?;
    Ok((AccountHandle { id, commands }, ended))
}

/// How a session ended.
enum End {
    /// The connection or the subscription ended; connect again.
    Lost(String),
    /// The server does not hold the pinned org key.
    OrgKeyMismatch,
    /// Sign-in was refused.
    Refused(String),
    /// The server says this device is revoked.
    Revoked,
    /// The org was a demo, and its time came (decision 0198).
    DemoOver,
    /// The org moved to a new address, which this device now uses (decision 0199).
    Moved,
    /// Every handle has been dropped.
    Stopped,
}

async fn run(
    shared: Rc<Shared>,
    key: Result<Option<Box<dyn DeviceKey>>>,
    commands: mpsc::UnboundedReceiver<Command>,
) {
    // Refusals kept by an earlier version of the app, which showed them all, are undone as
    // they would be now (decision 0148).
    if let Err(error) = undo_unshown_refusals(&shared) {
        tracing::warn!(account = %shared.id, %error, "could not undo refused changes");
    }
    let reconnect = Rc::new(Notify::new());
    let resumed = Rc::new(Notify::new());
    let (stopped_tx, stopped) = tokio::sync::watch::channel(false);
    tokio::task::spawn_local(crate::live::run(Rc::clone(&shared)));
    // Jobs and reconnect requests run beside the connection.
    tokio::task::spawn_local(obey(
        Rc::clone(&shared),
        commands,
        Rc::clone(&reconnect),
        Rc::clone(&resumed),
        stopped_tx,
    ));
    let key = match key {
        Ok(Some(key)) => key,
        problem => {
            // Without its key the device cannot sign in; the user enrols it again.
            let reason = match problem {
                Err(error) => format!("this device's key cannot be read: {error}"),
                _ => "this device's key is missing".to_owned(),
            };
            tracing::error!(account = %shared.id, %reason);
            shared.set_status(ConnectionView::SignInRefused { reason });
            let mut stop = stopped.clone();
            let _ = stop.wait_for(|s| *s).await;
            return;
        }
    };
    let mut attempt: u32 = 0;
    let mut asked: u32 = 0;
    loop {
        let mut stop = stopped.clone();
        if away_too_long(&shared) {
            return;
        }
        if demo_ended(&shared) {
            removed(&shared, "demoEnded");
            return;
        }
        // Where the org approves each new device (spec 10.2), this one asks how it stands
        // until it is approved, and only then signs in. It holds nothing of the org yet.
        if shared.record().is_ok_and(|record| record.pending) {
            match waited(&shared, key.as_ref(), &mut stop, &reconnect, &mut asked).await {
                Waited::Approved => {}
                Waited::Again => continue,
                Waited::Over => return,
            }
        }
        // A snapshot cut off comes again whole in the next session.
        shared.set_getting(None);
        shared.set_status(ConnectionView::Connecting);
        let end = tokio::select! {
            end = session(&shared, key.as_ref(), &mut attempt, &resumed) => end,
            () = demo_over(&shared) => End::DemoOver,
            _ = stop.wait_for(|s| *s) => End::Stopped,
        };
        let end = refused_or_revoked(&shared, key.as_ref(), &mut stop, end).await;
        let (status, reason) = match end {
            End::Stopped => return,
            End::Revoked => {
                removed(&shared, "revoked");
                return;
            }
            End::DemoOver => {
                removed(&shared, "demoEnded");
                return;
            }
            // The new address has just been tried: there is nothing to wait for.
            End::Moved => continue,
            End::OrgKeyMismatch => {
                tracing::error!(account = %shared.id, "the server does not hold the pinned org key");
                (Some(ConnectionView::OrgKeyMismatch), String::new())
            }
            End::Refused(reason) => {
                tracing::warn!(account = %shared.id, %reason, "sign-in refused");
                (
                    Some(ConnectionView::SignInRefused { reason }),
                    String::new(),
                )
            }
            End::Lost(reason) => {
                tracing::info!(account = %shared.id, %reason, "disconnected");
                (None, reason)
            }
        };
        let wait = backoff(attempt);
        attempt = attempt.saturating_add(1);
        shared.set_status(status.unwrap_or(ConnectionView::Offline {
            reason,
            retry_in_seconds: wait.as_secs().max(1),
        }));
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = reconnect.notified() => {}
            () = demo_over(&shared) => {}
            _ = stop.wait_for(|s| *s) => return,
        }
    }
}

/// Does what the account's handles ask, until the last is dropped or one says to stop.
async fn obey(
    shared: Rc<Shared>,
    mut commands: mpsc::UnboundedReceiver<Command>,
    reconnect: Rc<Notify>,
    resumed: Rc<Notify>,
    stopped: tokio::sync::watch::Sender<bool>,
) {
    while let Some(command) = commands.recv().await {
        match command {
            Command::Run(job) => job(&shared),
            Command::Spawn(job) => {
                tokio::task::spawn_local(job(Rc::clone(&shared)));
            }
            Command::Reconnect => reconnect.notify_one(),
            Command::Resumed => {
                resumed.notify_one();
                reconnect.notify_one();
            }
            Command::Stop => break,
        }
    }
    stopped.send_replace(true);
}

/// The wait before attempt `attempt + 1`: doubling from 1 second to at most 60, then a random
/// point between half of that and all of it.
fn backoff(attempt: u32) -> Duration {
    let ceiling = FIRST_RETRY
        .saturating_mul(1u32.checked_shl(attempt.min(6)).unwrap_or(u32::MAX))
        .min(LAST_RETRY);
    let mut random = [0u8; 4];
    let fraction = if getrandom::fill(&mut random).is_ok() {
        f64::from(u32::from_le_bytes(random)) / f64::from(u32::MAX)
    } else {
        1.0
    };
    ceiling.mul_f64(0.5 + fraction / 2.0)
}

/// What the listener and the outbox tell the session.
enum Signal {
    Ended(String),
    Revoked,
    Directory,
    Lost(String),
}

fn lost(error: impl std::fmt::Display) -> End {
    End::Lost(error.to_string())
}

/// What ends a session among its signals, if anything: the directory changing does not.
fn ended(signal: Option<Signal>) -> Option<End> {
    match signal {
        Some(Signal::Directory) => None,
        Some(Signal::Revoked) => Some(End::Revoked),
        Some(Signal::Ended(reason) | Signal::Lost(reason)) => Some(End::Lost(reason)),
        None => Some(lost("the session's signals closed")),
    }
}

/// A session signed in and syncing, until something ends it.
struct Running<'a> {
    shared: &'a Rc<Shared>,
    session: &'a session::Client,
    handle: sync_handle::Client,
    resumed: &'a Notify,
    /// What the listener knows of the session.
    caught_up: Rc<Cell<bool>>,
    resyncing: Rc<RefCell<HashSet<Scope>>>,
}

impl Running<'_> {
    /// Keeps the scopes the device wants, each time they may have changed, and says the
    /// account is live once it holds them, until the session ends. While the server is asked
    /// for a scope, the session still hears that it ended, or that the app came back over a
    /// connection that may have died unseen.
    async fn run(
        self,
        keeping: Keeping,
        held: Vec<Scope>,
        mut signalled: mpsc::UnboundedReceiver<Signal>,
        mut closed: tokio::sync::watch::Receiver<bool>,
    ) -> End {
        let mut requested: HashSet<Scope> = held.into_iter().collect();
        loop {
            let pass = self.pass(keeping, &mut requested);
            tokio::pin!(pass);
            let interrupted = loop {
                tokio::select! {
                    kept = &mut pass => break kept.err().map(lost),
                    signal = signalled.recv() => if let Some(end) = ended(signal) {
                        break Some(end);
                    },
                    _ = closed.wait_for(|c| *c) => break Some(lost("the connection closed")),
                    () = self.resumed.notified() => if let Some(end) = self.check().await {
                        break Some(end);
                    },
                }
            };
            if let Some(end) = interrupted {
                return end;
            }
            tokio::select! {
                () = self.shared.scopes_wake.notified() => {}
                signal = signalled.recv() => if let Some(end) = ended(signal) {
                    return end;
                },
                _ = closed.wait_for(|c| *c) => return lost("the connection closed"),
                () = self.resumed.notified() => if let Some(end) = self.check().await {
                    return end;
                },
            }
        }
    }

    /// One pass of the keeper. What it keeps may then be held whole without a snapshot to
    /// say so: one refused, or every one held already, as after a reconnect.
    async fn pass(&self, keeping: Keeping, requested: &mut HashSet<Scope>) -> Result<()> {
        match keeping {
            Keeping::Root => add_root_scope(self.shared, &self.handle, requested).await?,
            Keeping::Scopes { attachments } => {
                keep_scopes(self.shared, &self.handle, requested, attachments).await?;
            }
        }
        live_if_whole(self.shared, self.caught_up.get(), &self.resyncing.borrow())
    }

    /// The app came back: the session ends if the server does not answer.
    async fn check(&self) -> Option<End> {
        (!answers(self.session).await)
            .then(|| lost("the server did not answer after the app came back"))
    }
}

/// A device refused at sign-in asks how it stands: one revoked while it was away is told so by
/// the server that holds the org's key, and wipes as if it had been connected (spec 5.11).
async fn refused_or_revoked(
    shared: &Shared,
    key: &dyn DeviceKey,
    stop: &mut tokio::sync::watch::Receiver<bool>,
    end: End,
) -> End {
    let End::Refused(reason) = end else {
        return end;
    };
    let standing = tokio::select! {
        standing = standing(shared, key) => standing,
        _ = stop.wait_for(|s| *s) => return End::Stopped,
    };
    match standing {
        Ok(Standing::Revoked) => End::Revoked,
        _ => End::Refused(reason),
    }
}

/// What came of a device asking how it stands while it waits for approval.
enum Waited {
    /// It was approved: sign in.
    Approved,
    /// It still waits, or the server could not be asked: ask again.
    Again,
    /// It was turned down and has wiped itself, or the account was stopped.
    Over,
}

/// Asks once how this waiting device stands, and waits before the next asking if it must:
/// often at first, when someone may be about to approve it, then less.
async fn waited(
    shared: &Shared,
    key: &dyn DeviceKey,
    stop: &mut tokio::sync::watch::Receiver<bool>,
    reconnect: &Notify,
    asked: &mut u32,
) -> Waited {
    shared.set_status(ConnectionView::WaitingForApproval);
    let standing = tokio::select! {
        standing = standing(shared, key) => standing,
        _ = stop.wait_for(|s| *s) => return Waited::Over,
    };
    match standing {
        Ok(Standing::Active) => {
            tracing::info!(account = %shared.id, "this device was approved");
            if let Err(error) = shared.approved() {
                tracing::error!(account = %shared.id, %error, "could not keep the approval");
            }
            Waited::Approved
        }
        Ok(Standing::Revoked) => {
            removed(shared, "turnedDown");
            Waited::Over
        }
        Ok(Standing::Pending) | Err(_) => {
            let wait = Duration::from_secs(if *asked < 24 { 5 } else { 30 });
            *asked = asked.saturating_add(1);
            tokio::select! {
                () = tokio::time::sleep(wait) => Waited::Again,
                () = reconnect.notified() => Waited::Again,
                _ = stop.wait_for(|s| *s) => Waited::Over,
            }
        }
    }
}

/// A device that has stayed away for longer than its org allows deletes what it holds of it,
/// key and all (spec 5.11, 10.2), and says so. Looked at before each try to connect, which a
/// device with no network makes again and again.
fn away_too_long(shared: &Shared) -> bool {
    let away = shared
        .with_store(|s| s.away_too_long(time::OffsetDateTime::now_utc()))
        .unwrap_or(false);
    if away {
        removed(shared, "awayTooLong");
    }
    away
}

/// When a demo's server ends, as its directory says (decision 0198).
fn demo_end(directory: &crate::view::DirectoryView) -> Option<time::OffsetDateTime> {
    let at = directory.ends_at.as_deref()?;
    time::OffsetDateTime::parse(at, &time::format_description::well_known::Rfc3339).ok()
}

/// Whether the org was a demo whose time has come.
fn demo_ended(shared: &Shared) -> bool {
    shared
        .ends_at
        .borrow()
        .is_some_and(|at| at <= time::OffsetDateTime::now_utc())
}

/// Waits until the org's time as a demo has come: for ever, for any other org. The device's
/// clock is read again each minute, since it goes on while the device sleeps.
async fn demo_over(shared: &Shared) {
    let mut ends_at = shared.ends_at.subscribe();
    while !demo_ended(shared) {
        let left = ends_at.borrow_and_update().map(|at| {
            Duration::try_from(at - time::OffsetDateTime::now_utc())
                .unwrap_or_default()
                .min(Duration::from_mins(1))
        });
        tokio::select! {
            () = async {
                match left {
                    Some(left) => tokio::time::sleep(left).await,
                    None => std::future::pending().await,
                }
            } => {}
            // The sender is the account's own, which outlives this.
            _ = ends_at.changed() => {}
        }
    }
}

/// Wipes the account, which the server has revoked or turned down, and says so.
fn removed(shared: &Shared, reason: &str) {
    tracing::warn!(account = %shared.id, reason, "this device may no longer sign in; wiping the account");
    if let Err(error) = shared.wipe() {
        tracing::error!(%error, "wiping a revoked account");
    }
    shared.changed(Change::AccountRemoved {
        account: shared.id.clone(),
        reason: reason.to_owned(),
    });
}

/// How this device stands with its org, asked on a connection of its own.
async fn standing(shared: &Shared, key: &dyn DeviceKey) -> Result<Standing> {
    let record = shared.record()?;
    let org_key = record.org_key()?;
    let connection = Connection::open(&shared.endpoint()?).await?;
    connection.standing(&org_key, record.device, key).await
}

/// Connects to the account's server and signs in as the device.
async fn sign_in(
    shared: &Shared,
    key: &dyn DeviceKey,
) -> Result<(AccountRecord, Endpoint, Connection, session::Client), End> {
    let record = shared.record().map_err(lost)?;
    let org_key = record.org_key().map_err(lost)?;
    let endpoint = shared.endpoint().map_err(lost)?;
    let connection = Connection::open(&endpoint).await.map_err(lost)?;
    let session = match connection.sign_in(&org_key, record.device, key).await {
        Ok(s) => s,
        Err(ClientError::OrgKeyMismatch) => return Err(End::OrgKeyMismatch),
        Err(ClientError::Refused(reason)) => return Err(End::Refused(reason)),
        Err(error) => return Err(lost(error)),
    };
    Ok((record, endpoint, connection, session))
}

/// Waits until the org has moved to an address other than the one this device uses, and the
/// device can sign in there; from then on it uses that one (decision 0199). The server there
/// proves that it holds the pinned org key, as at every sign-in, so a wrong address, or one that
/// does not answer yet, changes nothing: the device stays where it is, and tries again.
async fn moved(shared: &Shared, key: &dyn DeviceKey) {
    let mut address = shared.address.subscribe();
    loop {
        let told = address.borrow_and_update().clone();
        let again = match told {
            Some(to) => match move_to(shared, key, &to).await {
                Ok(true) => return,
                Ok(false) => false,
                Err(error) => {
                    tracing::warn!(account = %shared.id, to, %error, "the org's new address cannot be used yet");
                    true
                }
            },
            None => false,
        };
        tokio::select! {
            changed = address.changed() => if changed.is_err() {
                return std::future::pending().await;
            },
            () = tokio::time::sleep(MOVE_AGAIN), if again => {}
        }
    }
}

/// Signs in at `to` as this device, and keeps it as the org's address if that works. Says
/// whether the address changed.
async fn move_to(shared: &Shared, key: &dyn DeviceKey, to: &str) -> Result<bool> {
    let record = shared.record()?;
    if record.host.eq_ignore_ascii_case(to) {
        return Ok(false);
    }
    let endpoint = Endpoint {
        host: to.to_ascii_lowercase(),
        ..shared.endpoint()?
    };
    tokio::time::timeout(MOVE_TRY, async {
        let connection = Connection::open(&endpoint).await?;
        connection
            .sign_in(&record.org_key()?, record.device, key)
            .await
    })
    .await
    .map_err(|_| ClientError::Network(format!("{to} did not answer in time")))??;
    let record = shared.with_store(|s| {
        let mut record = s.account()?.ok_or(ClientError::NoAccount)?;
        record.host = endpoint.host;
        s.set_account(&record)?;
        Ok(record)
    })?;
    tracing::info!(account = %shared.id, to, "the org has moved, and this device with it");
    // The extension that words a push signs in at the same address.
    if let Some((push, _)) = &shared.wipe.push
        && let Err(error) = push.put(&crate::push::PushAccount {
            account: shared.id.clone(),
            record,
        })
    {
        tracing::warn!(%error, account = %shared.id, "keeping the account for push");
    }
    shared.account_changed();
    Ok(true)
}

/// One connection: sign in, sync, send the outbox, until something ends it.
async fn session(
    shared: &Rc<Shared>,
    key: &dyn DeviceKey,
    attempt: &mut u32,
    resumed: &Notify,
) -> End {
    let (record, endpoint, connection, session) = match sign_in(shared, key).await {
        Ok(signed_in) => signed_in,
        Err(end) => return end,
    };
    // Signed in: the next failure starts the back-off again from 1 second.
    *attempt = 0;
    shared.set_status(ConnectionView::CatchingUp);
    // Signed in: the time this device may stay away runs from here (spec 5.11).
    if let Err(error) = shared.with_store(|s| s.seen(time::OffsetDateTime::now_utc(), true)) {
        tracing::warn!(account = %shared.id, %error, "could not note the sign-in");
    }
    let (objects, files, apps) = capabilities(&session);
    let (signals, signalled) = mpsc::unbounded_channel();
    // What the listener knows of the session, which the keeper reads too.
    let resyncing: Rc<RefCell<HashSet<Scope>>> = Rc::default();
    let caught_up: Rc<Cell<bool>> = Rc::default();
    let listener = || {
        // A listener given up on leaves nothing behind for the next.
        resyncing.borrow_mut().clear();
        caught_up.set(false);
        Listener {
            shared: Rc::clone(shared),
            org: record.org,
            objects: objects.clone(),
            signals: signals.clone(),
            resyncing: Rc::clone(&resyncing),
            caught_up: Rc::clone(&caught_up),
        }
    };
    let keeping = match keeping(shared, &objects, &files).await {
        Ok(k) => k,
        Err(error) => return lost(error),
    };
    let (handle, held) = match subscribe(shared, &session, &objects, listener).await {
        Ok(subscribed) => subscribed,
        Err(error) => return lost(error),
    };
    // From here the session ends only through the loop below, which clears this again.
    *shared.online.borrow_mut() = Some(objects.clone());
    *shared.files.borrow_mut() = Some(files.clone());
    *shared.session.borrow_mut() = Some(session.clone());
    let objects_for_documents = objects.clone();
    let sender = tokio::task::spawn_local(send_outbox(
        Rc::clone(shared),
        record.org,
        Senders { objects, apps },
        signals,
    ));
    let uploads = tokio::task::spawn_local(crate::files::send_uploads(
        Rc::clone(shared),
        endpoint,
        files,
    ));
    if let Err(error) = crate::presence::start(shared, &session).await {
        sender.abort();
        uploads.abort();
        forget_session(shared);
        return lost(error);
    }
    crate::documents::start(shared, &objects_for_documents);
    let running = Running {
        shared,
        session: &session,
        handle,
        resumed,
        caught_up,
        resyncing,
    };
    let end = tokio::select! {
        end = running.run(keeping, held, signalled, connection.closed()) => end,
        () = moved(shared, key) => End::Moved,
    };
    sender.abort();
    uploads.abort();
    forget_session(shared);
    shared.wanted.borrow_mut().take();
    shared.refused.borrow_mut().clear();
    shared.filling.borrow_mut().clear();
    crate::presence::stop(shared);
    crate::documents::stop(shared);
    end
}

/// A place made here is one its maker works in: once the server has it, the device keeps it
/// as if opened (decision 0184). Opened before the server had it, it was refused as not
/// there, and is asked for again.
fn made_here(
    shared: &Shared,
    op: &crate::mutation::Op,
    outcome: &crate::mutation::Outcome,
) -> Result<()> {
    if !outcome.is_committed() {
        return Ok(());
    }
    let Some(place) = op.place_made() else {
        return Ok(());
    };
    shared
        .refused
        .borrow_mut()
        .retain(|s| !matches!(s, Scope::Container(id) | Scope::Object(id) if *id == place));
    shared.opened(place)?;
    shared.scopes_wake.notify_one();
    Ok(())
}

/// Lets go of what a session gave the rest of the engine, as it ends.
fn forget_session(shared: &Shared) {
    shared.online.borrow_mut().take();
    shared.files.borrow_mut().take();
    shared.session.borrow_mut().take();
}

/// Whether the server answers a question soon: asked when the app comes back, to find a
/// connection that died while it could not run. The question is one every session may ask.
async fn answers(session: &session::Client) -> bool {
    matches!(
        tokio::time::timeout(RESUME_CHECK, session.objects_request().send().promise).await,
        Ok(Ok(_))
    )
}

/// The session's capabilities the engine uses throughout, pipelined: the calls made on them
/// go out with the requests for them, so that signing in does not wait a round trip for each.
/// One the server does not give fails the first call made on it.
fn capabilities(session: &session::Client) -> (objects::Client, files_capnp::Client, apps::Client) {
    (
        session.objects_request().send().pipeline.get_objects(),
        session.files_request().send().pipeline.get_files(),
        apps_client(session),
    )
}

/// The session's apps, pipelined rather than awaited: a server older than this client may not
/// offer them, and that must not stop it syncing. An action sent to such a server waits for a
/// later connection ([`send_run`]).
fn apps_client(session: &session::Client) -> apps::Client {
    session.apps_request().send().pipeline.get_apps()
}

fn write_scope(mut b: scope::Builder<'_>, scope: Scope) {
    match scope {
        Scope::Container(id) => b.set_container(id.as_uuid().as_bytes()),
        Scope::Object(id) => b.set_object(id.as_uuid().as_bytes()),
        Scope::Own => b.set_own(()),
    }
}

/// Subscribes to the scopes the device holds, from its cursor, with a listener `listener`
/// makes. A scope the user can no longer see is refused, and with it the whole subscription:
/// the device lets go of each such scope and tries once more (decision 0184). Returns the
/// subscription and the scopes it holds.
async fn subscribe(
    shared: &Rc<Shared>,
    session: &session::Client,
    objects: &objects::Client,
    listener: impl Fn() -> Listener,
) -> Result<(sync_handle::Client, Vec<Scope>)> {
    let (cursor, held) = shared.with_store(|s| Ok((s.cursor()?, s.held_scopes()?)))?;
    tracing::info!(account = %shared.id, cursor, scopes = held.len(), "signed in; syncing");
    shared.getting_from(cursor);
    match start_sync(session, cursor, &held, listener()).await {
        Ok(handle) => Ok((handle, held)),
        Err(ClientError::Refused(error)) => {
            let Some(held) = drop_unseen(shared, objects, &held).await? else {
                return Err(ClientError::Refused(error));
            };
            let handle = start_sync(session, cursor, &held, listener()).await?;
            Ok((handle, held))
        }
        Err(error) => Err(error),
    }
}

async fn start_sync(
    session: &session::Client,
    cursor: u64,
    held: &[Scope],
    listener: Listener,
) -> Result<sync_handle::Client> {
    let listener: sync_listener::Client = capnp_rpc::new_client(listener);
    let mut request = session.sync_request();
    {
        let mut p = request.get();
        p.set_cursor(cursor);
        let mut scopes = p.reborrow().init_scopes(convert::len(held.len()));
        for (i, scope) in held.iter().enumerate() {
            write_scope(scopes.reborrow().get(convert::len(i)), *scope);
        }
        p.set_listener(listener);
    }
    let response = request.send().promise.await?;
    Ok(response.get()?.get_handle()?)
}

/// Adds the org root's container scope once the directory names the root and it is not yet
/// held or asked for (Phase 0 holds the whole tree the user can view; windows arrive with the
/// apps, spec 5.6).
async fn add_root_scope(
    shared: &Rc<Shared>,
    handle: &sync_handle::Client,
    requested: &mut HashSet<Scope>,
) -> Result<()> {
    let root =
        shared.with_store(|s| Ok(s.directory()?.and_then(|d| d.root().map(str::to_owned))))?;
    let Some(root) = root else { return Ok(()) };
    let root: ObjectId = root
        .parse()
        .map_err(|_| ClientError::Protocol("the directory's root is not an id".into()))?;
    let scope = Scope::Container(root);
    if requested.insert(scope) {
        let mut request = handle.add_scope_request();
        write_scope(request.get().init_scope(), scope);
        request.send().promise.await?;
    }
    Ok(())
}

/// What the device keeps, by what the server offers (decision 0184).
#[derive(Debug, Clone, Copy)]
enum Keeping {
    /// The org's root, from a server older than the `own` scope.
    Root,
    /// The scopes its screens need, the org's Attachments container among them.
    Scopes { attachments: ObjectId },
}

/// Docs' Shared with me from the server, every page.
async fn shared_with_me(objects: &objects::Client, org: Result<OrgId>) -> Result<Vec<Object>> {
    let org = org?;
    let types = [builtin::folder(), builtin::document(), builtin::file()];
    let mut found = Vec::new();
    let mut after: Option<ObjectId> = None;
    loop {
        let mut request = objects.shared_request();
        {
            let mut p = request.get();
            let mut list = p.reborrow().init_types(convert::len(types.len()));
            for (i, t) in types.iter().enumerate() {
                list.set(convert::len(i), t.as_str());
            }
            if let Some(after) = after {
                p.set_after(after.as_uuid().as_bytes());
            }
        }
        let response = request.send().promise.await?;
        let r = response.get()?;
        for o in r.get_objects()? {
            found.push(
                convert::read_object(org, o).map_err(|e| ClientError::Protocol(e.to_string()))?,
            );
        }
        let last = found.last().map(|o| o.id);
        if !r.get_more() || last.is_none() || last == after {
            return Ok(found);
        }
        after = last;
    }
}

/// Asks the server whether it offers the `own` scope: a server that does answers Shared with
/// me, which came with it, and an older one says it has no such call. Keeping scopes, a device
/// that held the root moves over first.
async fn keeping(
    shared: &Shared,
    objects: &objects::Client,
    files: &files_capnp::Client,
) -> Result<Keeping> {
    let mut request = objects.shared_request();
    request.get().init_types(0);
    // Both at once, so that signing in waits one round trip for them, not two.
    let (offered, attachments) = futures::join!(
        request.send().promise,
        crate::files::attachments_container(files)
    );
    match offered {
        Ok(_) => {}
        Err(error) if error.kind == capnp::ErrorKind::Unimplemented => {
            tracing::info!(account = %shared.id, "the server has no own scope; keeping the root");
            return Ok(Keeping::Root);
        }
        Err(error) => return Err(error.into()),
    }
    let attachments = attachments?;
    move_over(shared, attachments)?;
    Ok(Keeping::Scopes { attachments })
}

/// Moves a device that held the org's root over to the scopes it keeps, before it syncs:
/// they are held already, the root having held them, and what lies in none goes. The server
/// then sends only the `own` scope's snapshot (decision 0184).
fn move_over(shared: &Shared, attachments: ObjectId) -> Result<()> {
    let user = shared.record()?.user;
    let moved = shared.with_store(|s| {
        let root = s.directory()?.and_then(|d| d.root().map(str::to_owned));
        let Some(root) = root.and_then(|r| r.parse::<ObjectId>().ok()) else {
            return Ok(None);
        };
        if !s.held_scopes()?.contains(&Scope::Container(root)) {
            return Ok(None);
        }
        let wanted = s.wanted_scopes(user, Some(attachments))?;
        s.move_to_scopes(&wanted)
            .map(|deleted| Some((wanted.len(), deleted)))
    })?;
    if let Some((scopes, deleted)) = moved {
        tracing::info!(account = %shared.id, scopes, deleted, "moved over from the org's root");
        shared.changed(Change::Objects {
            account: shared.id.clone(),
        });
    }
    Ok(())
}

/// Asks the server for the scopes the device should keep and not yet asked for, and lets go of
/// those it no longer needs, deleting what only they held (decision 0184).
async fn keep_scopes(
    shared: &Rc<Shared>,
    handle: &sync_handle::Client,
    requested: &mut HashSet<Scope>,
    attachments: ObjectId,
) -> Result<()> {
    let user = shared.record()?.user;
    // What to keep comes from the directory: until it has come, there is nothing to say, and
    // the device is not whole.
    let Some((mut wanted, named, unmade)) = shared.with_store(|s| {
        let Some(directory) = s.directory()? else {
            return Ok(None);
        };
        let named: HashSet<ObjectId> = directory
            .navigation
            .iter()
            .filter_map(|entry| entry.id.parse().ok())
            .collect();
        Ok(Some((
            s.wanted_scopes(user, Some(attachments))?,
            named,
            s.unmade()?,
        )))
    })?
    else {
        return Ok(());
    };
    // A place refused as not there, as when it was opened before the server had made it, is
    // asked for again once the directory names it: it is there now, and the user can see it.
    shared.refused.borrow_mut().retain(|scope| match scope {
        Scope::Container(id) | Scope::Object(id) => !named.contains(id),
        Scope::Own => true,
    });
    wanted.retain(|w| !shared.refused.borrow().contains(w));
    // A place just made here is asked for once the server has answered the change that makes it.
    // Asked for sooner, it was refused as not there, and that refusal, read after the change's
    // answer, had the device forget the place was opened: it stayed empty.
    let asking = wanted.len();
    wanted.retain(|w| match w {
        Scope::Container(id) | Scope::Object(id) => requested.contains(w) || !unmade.contains(id),
        Scope::Own => true,
    });
    if wanted.len() < asking {
        shared.scopes_waiting.set(true);
    }
    *shared.wanted.borrow_mut() = Some(wanted.clone());
    // Asked for all at once: the server takes them in turn, but none waits a round trip for
    // the answer to the one before.
    let asked: Vec<Scope> = wanted.difference(requested).copied().collect();
    let answers = futures::future::join_all(asked.iter().map(|scope| {
        let mut request = handle.add_scope_request();
        write_scope(request.get().init_scope(), *scope);
        request.send().promise
    }))
    .await;
    for (scope, answer) in asked.iter().zip(answers) {
        match answer {
            Ok(_) => {
                requested.insert(*scope);
            }
            // One the user cannot see is refused: it is not asked for again this session,
            // nor kept among what was opened.
            Err(error) if error.kind == capnp::ErrorKind::Failed => {
                tracing::info!(account = %shared.id, ?scope, %error, "a scope was refused");
                shared.refused.borrow_mut().insert(*scope);
                shared.with_store(|s| s.forget_opened(*scope))?;
                shared.changed(Change::Objects {
                    account: shared.id.clone(),
                });
            }
            Err(error) => return Err(error.into()),
        }
    }
    let refused = shared.refused.borrow().clone();
    wanted.retain(|w| !refused.contains(w));
    *shared.wanted.borrow_mut() = Some(wanted.clone());
    let dropped: Vec<Scope> = requested.difference(&wanted).copied().collect();
    for scope in dropped {
        let mut request = handle.remove_scope_request();
        write_scope(request.get().init_scope(), scope);
        request.send().promise.await?;
        requested.remove(&scope);
        shared.with_store(|s| s.drop_scope(scope))?;
        shared.changed(Change::Objects {
            account: shared.id.clone(),
        });
    }
    Ok(())
}

/// Of the scopes `held`, lets go of each whose object the user can no longer see, deleting
/// what only it held; returns those left, or none if every one is still in sight, so the
/// refusal was not about them.
async fn drop_unseen(
    shared: &Shared,
    objects: &objects::Client,
    held: &[Scope],
) -> Result<Option<Vec<Scope>>> {
    let mut left = Vec::new();
    let mut dropped = false;
    for scope in held {
        let root = match scope {
            Scope::Container(id) | Scope::Object(id) => *id,
            Scope::Own => {
                left.push(*scope);
                continue;
            }
        };
        let mut request = objects.get_request();
        request.get().set_id(root.as_uuid().as_bytes());
        match request.send().promise.await {
            Ok(_) => left.push(*scope),
            Err(error) if error.kind == capnp::ErrorKind::Failed => {
                tracing::info!(account = %shared.id, ?scope, %error, "a held scope is out of sight");
                shared.with_store(|s| {
                    s.drop_scope(*scope)?;
                    s.forget_opened(*scope)
                })?;
                dropped = true;
            }
            Err(error) => return Err(error.into()),
        }
    }
    if dropped {
        shared.changed(Change::Objects {
            account: shared.id.clone(),
        });
    }
    Ok(dropped.then_some(left))
}

/// Where the outbox goes: mutations to `Objects`, actions to `Apps` (decision 0054).
struct Senders {
    objects: objects::Client,
    apps: apps::Client,
}

/// How many undone changes an account keeps for [`Shared::take_undone`].
const UNDONE_KEPT: usize = 256;

/// Undoes the refused changes nothing shows refused, so the server's version shows again,
/// and says what was undone and why (decision 0148).
pub(crate) fn undo_unshown_refusals(shared: &Shared) -> Result<()> {
    let undone = shared.with_store(LocalStore::drop_unshown_refusals)?;
    if undone.is_empty() {
        return Ok(());
    }
    for entry in &undone {
        let op = &entry.mutation.op;
        let operation = match op {
            crate::mutation::Op::Act { name, .. } => name.clone(),
            other => other.name().to_owned(),
        };
        let refusal = entry
            .outcome
            .as_ref()
            .map_or(crate::view::Refusal::NotFound, crate::outbox::refusal);
        tracing::info!(
            account = %shared.id,
            change = %entry.mutation.id,
            object = %op.object(),
            operation,
            ?refusal,
            "a refused change was undone"
        );
        let undone = UndoneView {
            change: entry.mutation.id.to_string(),
            object: op.object().to_string(),
            operation,
            refusal,
        };
        {
            let mut kept = shared.undone.borrow_mut();
            if kept.len() == UNDONE_KEPT {
                kept.pop_front();
            }
            kept.push_back(undone.clone());
        }
        shared.changed(Change::Undone {
            account: shared.id.clone(),
            undone,
        });
    }
    shared.changed(Change::Outbox {
        account: shared.id.clone(),
    });
    Ok(())
}

/// Sends the outbox while connected: a batch at a time, recording each answer (spec 5.7).
/// A batch goes in its order: each run of mutations together, and each action on its own,
/// so that an action sees what came before it, such as a reply the message it answers.
async fn send_outbox(
    shared: Rc<Shared>,
    org: scribant_model::OrgId,
    senders: Senders,
    signals: mpsc::UnboundedSender<Signal>,
) {
    loop {
        let batch = match shared.with_store(|s| s.next_batch()) {
            Ok(batch) => batch,
            Err(error) => {
                let _ = signals.send(Signal::Lost(error.to_string()));
                return;
            }
        };
        if batch.is_empty() {
            shared.outbox_wake.notified().await;
            continue;
        }
        let recorded = async {
            let mut answered = 0;
            let mut sent = Sent::Answered(0);
            for run in batch.chunk_by(|a, b| !a.op.is_action() && !b.op.is_action()) {
                sent = send_run(&shared, org, &senders, run).await?;
                match sent {
                    Sent::Answered(n) => answered += n,
                    // What follows was read before it moved: it is read again.
                    Sent::Moved => {
                        answered += 1;
                        break;
                    }
                    Sent::NoApps => {}
                }
                if answered == 0 || sent == Sent::NoApps {
                    // An action the server could not complete waits for the next connection,
                    // with whatever follows it, to keep the order.
                    break;
                }
            }
            let finalised = shared.with_store(LocalStore::finalised)?;
            undo_unshown_refusals(&shared)?;
            // What the answers and the changes now final touched: they show as they are.
            let touched = shared.with_store(|s| {
                crate::touched::Touched::by_mutations(s, batch.iter().chain(&finalised))
            })?;
            Ok::<_, ClientError>((answered, sent, touched))
        }
        .await;
        match recorded {
            Ok((_, Sent::NoApps, _)) => {
                // The server is older than this client and runs no apps: the action waits,
                // with what follows it, for the next connection, as after the server is
                // upgraded. The rest of the session goes on.
                tracing::warn!("the server runs no apps; actions wait for a newer server");
                shared.changed(Change::Outbox {
                    account: shared.id.clone(),
                });
                shared.account_changed();
                return;
            }
            Ok((answered, sent @ (Sent::Answered(_) | Sent::Moved), touched)) => {
                // An upload may have waited for the place it goes into to be made, and so may
                // getting what the place holds.
                shared.wake_uploads();
                if shared.scopes_waiting.take() {
                    shared.scopes_wake.notify_one();
                }
                // A conversation moved renames what the outbox held, so everything is read
                // again, as it is rare.
                let touched = if sent == Sent::Moved {
                    crate::touched::Touched::everything()
                } else {
                    touched
                };
                shared.changed_touching(
                    Change::Outbox {
                        account: shared.id.clone(),
                    },
                    touched.clone(),
                );
                shared.changed_touching(
                    Change::Objects {
                        account: shared.id.clone(),
                    },
                    touched,
                );
                shared.account_changed();
                if answered == 0 {
                    // Nothing was answered: every mutation came back notApplied, which a
                    // server never does, or an action could not be completed. Stop rather
                    // than send the same batch forever; the connection starts again later.
                    let _ = signals.send(Signal::Lost("a batch was answered with nothing".into()));
                    return;
                }
            }
            Err(error) => {
                let _ = signals.send(Signal::Lost(error.to_string()));
                return;
            }
        }
    }
}

/// What sending a run came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sent {
    /// This many were answered.
    Answered(usize),
    /// The server does not offer apps, being older than this client.
    NoApps,
    /// One action was answered, and the outbox moved what it held for a direct conversation
    /// to the one the people already had (spec 8.2).
    Moved,
}

/// Sends one run of a batch: one action, or mutations together.
async fn send_run(
    shared: &Rc<Shared>,
    org: scribant_model::OrgId,
    senders: &Senders,
    run: &[crate::mutation::Mutation],
) -> Result<Sent> {
    if let [action] = run
        && action.op.is_action()
    {
        let mut request = senders.apps.act_request();
        crate::wire::write_action(request.get(), action);
        let response = match request.send().promise.await {
            Ok(response) => response,
            Err(error) if error.kind == capnp::ErrorKind::Unimplemented => {
                tracing::debug!(id = %action.id, %error, "the server runs no apps");
                return Ok(Sent::NoApps);
            }
            Err(error) => return Err(error.into()),
        };
        let result = response.get()?.get_result()?;
        let Some(outcome) = crate::wire::action_outcome(org, result)? else {
            tracing::debug!(id = %action.id, "the server could not complete an action");
            return Ok(Sent::Answered(0));
        };
        tracing::debug!(id = %action.id, ?outcome, "action answered");
        shared.with_store(|s| s.record_outcome(action.id, &outcome))?;
        made_here(shared, &action.op, &outcome)?;
        if crate::chat::opened_elsewhere(&action.op, &outcome).is_some() {
            return Ok(Sent::Moved);
        }
        return Ok(Sent::Answered(1));
    }
    let mut request = senders.objects.mutate_request();
    {
        let mut list = request.get().init_batch(convert::len(run.len()));
        for (i, mutation) in run.iter().enumerate() {
            crate::wire::write_mutation(list.reborrow().get(convert::len(i)), mutation);
        }
    }
    let response = request.send().promise.await?;
    let results = response.get()?.get_results()?;
    if results.len() as usize != run.len() {
        return Err(ClientError::Protocol(
            "a batch's results do not match its mutations".into(),
        ));
    }
    let mut answered = 0;
    for (mutation, result) in run.iter().zip(results.iter()) {
        if let Some(outcome) = crate::wire::outcome(org, result)? {
            answered += 1;
            tracing::debug!(id = %mutation.id, op = mutation.op.name(), ?outcome, "mutation answered");
            shared.with_store(|s| s.record_outcome(mutation.id, &outcome))?;
            // A document made here with content, as from a template or an import, sends its
            // content once the server has it (decision 0111).
            if let crate::mutation::Op::Create {
                object, type_name, ..
            } = &mutation.op
                && matches!(outcome, crate::mutation::Outcome::Committed { .. })
                && type_name == scribant_model::builtin::document().as_str()
            {
                crate::documents::created(shared, &senders.objects, *object);
            }
            made_here(shared, &mutation.op, &outcome)?;
        }
    }
    Ok(Sent::Answered(answered))
}

/// Says the account is live once the server has caught it up (`caught_up`), no snapshot is
/// still arriving (`resyncing`), and it holds whole what it keeps: each scope it wants, or,
/// keeping the root, that (decision 0184).
fn live_if_whole(shared: &Shared, caught_up: bool, resyncing: &HashSet<Scope>) -> Result<()> {
    if !caught_up || !resyncing.is_empty() {
        return Ok(());
    }
    let (whole, cursor) = shared.with_store(|s| {
        let held = s.held_scopes()?;
        if let Some(wanted) = shared.wanted.borrow().as_ref() {
            let missing: Vec<&Scope> = wanted.iter().filter(|w| !held.contains(w)).collect();
            if !missing.is_empty() {
                tracing::debug!(account = %shared.id, ?missing, "caught up; waiting for scopes");
            }
            return Ok((missing.is_empty(), s.cursor()?));
        }
        // Without the directory, the device does not yet know what it is to hold.
        let Some(directory) = s.directory()? else {
            return Ok((false, s.cursor()?));
        };
        let root = directory.root().map(str::to_owned);
        let whole = match root.map(|r| r.parse::<ObjectId>()) {
            None => true,
            Some(Ok(root)) => held.contains(&Scope::Container(root)),
            Some(Err(_)) => {
                return Err(ClientError::Protocol(
                    "the directory's root is not an id".into(),
                ));
            }
        };
        Ok((whole, s.cursor()?))
    })?;
    if whole && *shared.status.borrow() != ConnectionView::Live {
        tracing::info!(account = %shared.id, cursor, "caught up; live");
        shared.set_status(ConnectionView::Live);
    }
    Ok(())
}

/// Receives the sync stream and applies it to the store (spec 5.6).
struct Listener {
    shared: Rc<Shared>,
    org: scribant_model::OrgId,
    objects: objects::Client,
    signals: mpsc::UnboundedSender<Signal>,
    /// Scopes whose snapshot is arriving in several parts.
    resyncing: Rc<RefCell<HashSet<Scope>>>,
    /// Whether the server has said this session is caught up.
    caught_up: Rc<Cell<bool>>,
}

fn failed(error: impl std::fmt::Display) -> capnp::Error {
    capnp::Error::failed(error.to_string())
}

impl Listener {
    fn read_scope(r: scope::Reader<'_>) -> Result<Scope, capnp::Error> {
        let id = |data: &[u8]| convert::uuid(data).map(ObjectId::from_uuid).map_err(failed);
        Ok(match r.which()? {
            scope::Which::Container(data) => Scope::Container(id(data?)?),
            scope::Which::Object(data) => Scope::Object(id(data?)?),
            scope::Which::Own(()) => Scope::Own,
        })
    }

    /// Says the account is live if it is now whole; until each snapshot it asked for is in, a
    /// read would miss what the member can see (spec 5.6).
    fn live_if_whole(&self) -> Result<(), capnp::Error> {
        live_if_whole(&self.shared, self.caught_up.get(), &self.resyncing.borrow()).map_err(failed)
    }

    /// What came of taking something the server sent. If it could not be read or kept, the
    /// device no longer holds what its cursor says, and the server sends nothing more on this
    /// subscription, so the session ends: the engine connects again and syncs from the cursor,
    /// which moved only with what was kept (spec 5.6, 5.13).
    fn kept(&self, result: Result<(), capnp::Error>) -> Result<(), capnp::Error> {
        if let Err(error) = &result {
            tracing::warn!(account = %self.shared.id, %error, "what the server sent was not kept");
            let _ = self.signals.send(Signal::Lost(format!(
                "what the server sent could not be kept: {error}"
            )));
        }
        result
    }

    fn objects_changed(&self) {
        self.shared.changed(Change::Objects {
            account: self.shared.id.clone(),
        });
    }

    /// Removes committed outbox entries the cursor has now reached, but for one that made a
    /// place the device is still to get (decision 0184).
    fn finalise(&self) -> Result<(), capnp::Error> {
        let refused = self.shared.refused.borrow().clone();
        if let Some(touched) = self
            .shared
            .with_store(|s| {
                let finalised = s.finalised_but_places_awaited(&refused)?;
                if finalised.is_empty() {
                    return Ok(None);
                }
                crate::touched::Touched::by_mutations(s, &finalised).map(Some)
            })
            .map_err(failed)?
        {
            self.shared.changed_touching(
                Change::Outbox {
                    account: self.shared.id.clone(),
                },
                touched,
            );
        }
        self.shared.account_changed();
        Ok(())
    }
}

impl sync_listener::Server for Listener {
    async fn directory(
        self: CapRc<Self>,
        params: sync_listener::DirectoryParams,
    ) -> Result<(), capnp::Error> {
        let result = async {
            let p = params.get()?;
            let directory = crate::wire::directory(p.get_directory()?).map_err(failed)?;
            let seq = p.get_seq();
            let replaced = self
                .shared
                .with_store(|s| {
                    let replaced = s.set_directory(seq, &directory)?;
                    let mut renamed = false;
                    if replaced && let Some(mut record) = s.account()? {
                        let user = record.user.to_string();
                        let user_name = directory
                            .people
                            .iter()
                            .find(|p| p.id == user)
                            .map(|p| p.name.clone())
                            .unwrap_or_default();
                        if record.org_name != directory.org_name || record.user_name != user_name {
                            record.org_name.clone_from(&directory.org_name);
                            record.user_name = user_name;
                            s.set_account(&record)?;
                            renamed = true;
                        }
                    }
                    Ok((replaced, renamed))
                })
                .map_err(failed)?;
            let (replaced, renamed) = replaced;
            if replaced {
                let address = directory.address.clone();
                self.shared.address.send_if_modified(|known| {
                    let new = *known != address;
                    *known = address;
                    new
                });
            }
            let ends_at = demo_end(&directory);
            let ends = replaced
                && self
                    .shared
                    .ends_at
                    .send_if_modified(|known| std::mem::replace(known, ends_at) != ends_at);
            if renamed || ends {
                self.shared.changed(Change::Account {
                    account: self.shared.id.clone(),
                });
            }
            if replaced {
                self.shared.changed(Change::Directory {
                    account: self.shared.id.clone(),
                });
                let _ = self.signals.send(Signal::Directory);
            }
            Ok(())
        }
        .await;
        self.kept(result)
    }

    async fn resync(
        self: CapRc<Self>,
        params: sync_listener::ResyncParams,
    ) -> Result<(), capnp::Error> {
        let result = async {
            let p = params.get()?;
            let scope = Self::read_scope(p.get_scope()?)?;
            let mut objects: Vec<Object> = Vec::new();
            for o in p.get_objects()? {
                objects.push(convert::read_object(self.org, o).map_err(failed)?);
            }
            let mut annotations = Vec::new();
            for a in p.get_annotations()? {
                annotations.push(convert::read_annotation(a).map_err(failed)?);
            }
            let continuing = self.resyncing.borrow().contains(&scope);
            let count = u64::try_from(objects.len()).unwrap_or(u64::MAX);
            let received = match self.shared.getting.get() {
                Some(g) if continuing => g.received.saturating_add(count),
                _ => count,
            };
            let total = Some(u64::from(p.get_total())).filter(|t| *t > 0);
            // A scope's first snapshot fills a screen in as it arrives (decision 0184).
            let first = !continuing
                && !self
                    .shared
                    .with_store(|s| s.held_scopes())
                    .map_err(failed)?
                    .contains(&scope);
            crate::notifications::applying(&self.shared, |s| {
                if continuing {
                    s.apply_objects(&objects, &annotations)
                } else {
                    s.begin_resync(scope, &objects, &annotations)
                }
            })
            .map_err(failed)?;
            if p.get_more() {
                self.resyncing.borrow_mut().insert(scope);
                self.shared
                    .set_getting(Some(crate::view::Getting { received, total }));
                let mut filling = self.shared.filling.borrow_mut();
                if first || filling.contains_key(&scope) {
                    filling.insert(scope, crate::view::Getting { received, total });
                }
            } else {
                self.resyncing.borrow_mut().remove(&scope);
                self.shared.filling.borrow_mut().remove(&scope);
                if self.resyncing.borrow().is_empty() {
                    self.shared.set_getting(None);
                }
            }
            // The own scope brings the channels the user joined and the folders they starred,
            // whose scopes the device keeps.
            if scope == Scope::Own {
                self.shared.scopes_wake.notify_one();
            }
            self.objects_changed();
            self.live_if_whole()?;
            // A place made here may be what it brought.
            self.finalise()
        }
        .await;
        self.kept(result)
    }

    async fn events(
        self: CapRc<Self>,
        params: sync_listener::EventsParams,
    ) -> Result<(), capnp::Error> {
        let result = async {
            let p = params.get()?;
            let mut objects = Vec::new();
            let mut changes = Vec::new();
            for event in p.get_events()? {
                // An event about an annotation carries the change, not the object (decision 0028).
                if event.has_annotation() {
                    changes.push(
                        match convert::read_annotation_change(event.get_annotation()?)
                            .map_err(failed)?
                        {
                            convert::ReadChange::Set(annotation) => {
                                AnnotationUpdate::Set(annotation)
                            }
                            convert::ReadChange::Cleared(id) => AnnotationUpdate::Cleared(id),
                        },
                    );
                } else {
                    objects
                        .push(convert::read_object(self.org, event.get_object()?).map_err(failed)?);
                }
            }
            let up_to = p.get_up_to();
            // What they touch is read before they are applied: an annotation cleared is gone after.
            let touched = self
                .shared
                .with_store(|s| crate::touched::Touched::by_events(s, &objects, &changes))
                .map_err(failed)?;
            crate::notifications::applying(&self.shared, |s| {
                s.apply_events(&objects, &changes, up_to)?;
                // Still connected: noted for the org's time away (spec 5.11).
                s.seen(time::OffsetDateTime::now_utc(), false)
            })
            .map_err(failed)?;
            // What was cached of a file that was purged goes from the disk (spec 4.7, 5.11).
            if objects
                .iter()
                .any(|o| o.state == scribant_model::State::Purged)
            {
                crate::files::sweep_gone(&self.shared);
            }
            // A channel joined or left, or a folder starred, changes what the device keeps.
            if !changes.is_empty() {
                self.shared.scopes_wake.notify_one();
            }
            if !objects.is_empty() || !changes.is_empty() {
                self.shared.changed_touching(
                    Change::Objects {
                        account: self.shared.id.clone(),
                    },
                    touched,
                );
            }
            self.finalise()
        }
        .await;
        self.kept(result)
    }

    async fn access_changed(
        self: CapRc<Self>,
        params: sync_listener::AccessChangedParams,
    ) -> Result<(), capnp::Error> {
        let result = async {
            let p = params.get()?;
            let read = |list: capnp::data_list::Reader<'_>| -> Result<Vec<ObjectId>, capnp::Error> {
                let mut ids = Vec::new();
                for data in list {
                    ids.push(ObjectId::from_uuid(convert::uuid(data?).map_err(failed)?));
                }
                Ok(ids)
            };
            let lost = read(p.get_lost()?)?;
            let gained = read(p.get_gained()?)?;
            // Lost objects are deleted at once, with what is below them (spec 5.6).
            self.shared
                .with_store(|s| s.forget(&lost))
                .map_err(failed)?;
            crate::files::sweep_gone(&self.shared);
            crate::documents::lost(&self.shared, &lost);
            // A place kept whose own object the user can no longer see is let go, with what
            // only it held, and forgotten among those opened (decision 0184).
            let held = self.shared.with_store(|s| s.held_scopes()).map_err(failed)?;
            for scope in held {
                if let Scope::Container(id) | Scope::Object(id) = scope
                    && lost.contains(&id)
                {
                    self.shared.refused.borrow_mut().insert(scope);
                    self.shared
                        .with_store(|s| s.forget_opened(scope))
                        .map_err(failed)?;
                }
            }
            // A place given back may be kept again.
            {
                let mut refused = self.shared.refused.borrow_mut();
                for id in &gained {
                    refused.remove(&Scope::Container(*id));
                    refused.remove(&Scope::Object(*id));
                }
            }
            // Gained objects are fetched, with the annotations on them the user may see; one the
            // user cannot view after all is skipped.
            let mut fetched = Vec::new();
            let mut annotations = Vec::new();
            for id in gained {
                let mut request = self.objects.get_request();
                request.get().set_id(id.as_uuid().as_bytes());
                match request.send().promise.await {
                    Ok(response) => {
                        let object = response.get()?.get_object()?;
                        fetched.push(convert::read_object(self.org, object).map_err(failed)?);
                    }
                    Err(error) if error.kind == capnp::ErrorKind::Failed => {
                        tracing::debug!(%id, %error, "a gained object could not be fetched");
                        continue;
                    }
                    Err(error) => return Err(error),
                }
                let mut request = self.objects.annotations_request();
                request.get().set_id(id.as_uuid().as_bytes());
                match request.send().promise.await {
                    Ok(response) => {
                        for a in response.get()?.get_annotations()? {
                            annotations.push(convert::read_annotation(a).map_err(failed)?);
                        }
                    }
                    Err(error) if error.kind == capnp::ErrorKind::Failed => {
                        tracing::debug!(%id, %error, "a gained object's annotations could not be fetched");
                    }
                    Err(error) => return Err(error),
                }
            }
            crate::notifications::applying(&self.shared, |s| s.apply_objects(&fetched, &annotations))
                .map_err(failed)?;
            self.shared.scopes_wake.notify_one();
            self.objects_changed();
            self.finalise()
        }
        .await;
        self.kept(result)
    }

    async fn caught_up(
        self: CapRc<Self>,
        params: sync_listener::CaughtUpParams,
        _results: sync_listener::CaughtUpResults,
    ) -> Result<(), capnp::Error> {
        let result = async {
            let seq = params.get()?.get_seq();
            self.shared
                .with_store(|s| s.advance_cursor(seq))
                .map_err(failed)?;
            tracing::info!(account = %self.shared.id, seq, "caught up");
            self.caught_up.set(true);
            self.live_if_whole()?;
            self.finalise()
        }
        .await;
        self.kept(result)
    }

    async fn ended(
        self: CapRc<Self>,
        params: sync_listener::EndedParams,
        _results: sync_listener::EndedResults,
    ) -> Result<(), capnp::Error> {
        let reason = params.get()?.get_reason()?.to_string().unwrap_or_default();
        let _ = self.signals.send(Signal::Ended(reason));
        Ok(())
    }

    async fn held(
        self: CapRc<Self>,
        params: sync_listener::HeldParams,
        mut results: sync_listener::HeldResults,
    ) -> Result<(), capnp::Error> {
        let mut roots = Vec::new();
        for data in params.get()?.get_roots()? {
            roots.push(ObjectId::from_uuid(convert::uuid(data?).map_err(failed)?));
        }
        let held = self
            .shared
            .with_store(|s| s.held_within(&roots))
            .map_err(failed);
        let held = match held {
            Ok(held) => held,
            Err(error) => return self.kept(Err(error)),
        };
        let mut objects = results.get().init_objects(convert::len(held.len()));
        for (i, (id, path)) in held.iter().enumerate() {
            let mut object = objects.reborrow().get(convert::len(i));
            object.set_id(id.as_uuid().as_bytes());
            let mut ancestors = object.init_path(convert::len(path.len()));
            for (j, ancestor) in path.iter().enumerate() {
                ancestors.set(convert::len(j), ancestor.as_uuid().as_bytes());
            }
        }
        Ok(())
    }

    async fn device_revoked(
        self: CapRc<Self>,
        _params: sync_listener::DeviceRevokedParams,
        _results: sync_listener::DeviceRevokedResults,
    ) -> Result<(), capnp::Error> {
        let _ = self.signals.send(Signal::Revoked);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A session from a server older than any method it is asked for: every call is
    /// unimplemented, as `apps` is on a server from before Phase 1 step 13.
    struct OldSession;
    impl session::Server for OldSession {}

    #[tokio::test]
    async fn a_server_without_apps_is_still_used_and_actions_wait() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let session: session::Client = capnp_rpc::new_client(OldSession);
                // Asking for apps does not wait, so connecting does not fail.
                let apps = apps_client(&session);
                // An action then fails as unimplemented, which the sender takes as waiting.
                let error = apps
                    .act_request()
                    .send()
                    .promise
                    .await
                    .err()
                    .map(|e| e.kind);
                assert_eq!(error, Some(capnp::ErrorKind::Unimplemented));
            })
            .await;
    }

    #[test]
    fn back_off_doubles_to_a_minute_with_jitter() {
        for attempt in 0..20 {
            let wait = backoff(attempt);
            let ceiling = Duration::from_secs(1 << attempt.min(6)).min(LAST_RETRY);
            assert!(
                wait >= ceiling / 2 && wait <= ceiling,
                "{attempt}: {wait:?}"
            );
        }
    }
}
