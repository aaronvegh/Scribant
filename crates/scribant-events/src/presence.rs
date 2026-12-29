//! Presence (spec 5.8, decision 0032): who is online, and who is typing in which conversation.
//!
//! Held in memory, never written down. A session joins while its client's app is running and
//! leaves when its connection does, so a restarted server knows nobody until clients connect
//! again, and then knows exactly who is connected. Each org's presence runs as one task: it
//! holds a [`state::State`], learns from the store which watched containers each online user
//! can view and post in, and works that out again whenever an event may have changed access
//! or one of their grants lapses. A watcher is shown a container only while they can view it,
//! and only the people who can view it too.
//!
//! It reads each event's head from the hub (decision 0168) and works access out again only
//! where the event can have changed it: for the watched containers at or below its object,
//! and for only the people it names when it names some. A change that may reach anywhere, or
//! a fall behind the heads the hub keeps, works out everyone's access to every watched
//! container. The store is read for several people at once.
//!
//! When the store cannot be read, presence holds back every change until it can, rather than
//! show anything worked out from access that may be out of date.

mod state;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use scribant_model::{ObjectId, OrgId, PrincipalId};
use scribant_store::{PermissionContext, Reach, Room, Store, StoreError};
use time::OffsetDateTime;
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio::task::JoinSet;
use tokio::time::Instant;

pub use state::{
    CURSOR_EVERY, Cursor, MAX_WATCHES, Online, Placed, Shown, TYPING_EVERY, TYPING_LASTS, Update,
};

use crate::Orgs;
use crate::heads::{Heads, Log};

/// How long presence waits to read the store again after it failed.
const RETRY_AFTER: Duration = Duration::from_secs(1);

/// How long after a grant lapses presence works access out again.
const LAPSE_MARGIN: Duration = Duration::from_millis(100);

/// How many people's access presence reads from the store at once, of the database connections
/// the server shares among everything it does.
const READS_AT_ONCE: usize = 4;

/// What can go wrong with presence.
#[derive(Debug, thiserror::Error)]
pub enum PresenceError {
    /// The store failed or refused.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The user is not an active member of the org.
    #[error("the user is not an active member of the org")]
    NotMember,
    /// The container does not exist, or the user cannot view it (decision 0008).
    #[error("no such container")]
    NotFound(ObjectId),
    /// The object is neither a container nor a collaborative document.
    #[error("only containers and documents have presence")]
    NotContainer,
    /// The session watches as many containers as it may.
    #[error("watching too many containers; at most {MAX_WATCHES}")]
    TooMany,
    /// Typing in a container the session does not watch.
    #[error("watch the container before typing in it")]
    NotWatched,
    /// Typing in a container the user may not post in.
    #[error("the user may not post here")]
    NotAllowed,
    /// Presence cannot read the store just now; try again shortly.
    #[error("presence is unavailable for a moment")]
    Unavailable,
    /// The org's presence has stopped.
    #[error("presence has ended")]
    Closed,
}

/// The result of a presence operation.
pub type Result<T, E = PresenceError> = std::result::Result<T, E>;

enum Command {
    Join(state::Key, PermissionContext, Arc<Outbox>),
    Leave(state::Key),
    Active(state::Key, bool),
    Watch(state::Key, ObjectId, oneshot::Sender<Result<()>>),
    Unwatch(state::Key, ObjectId),
    Typing(state::Key, ObjectId, bool, oneshot::Sender<Result<bool>>),
    Cursor(
        state::Key,
        ObjectId,
        Option<Cursor>,
        oneshot::Sender<Result<bool>>,
    ),
    OnlineIn(
        PermissionContext,
        ObjectId,
        oneshot::Sender<Result<Vec<PrincipalId>>>,
    ),
    InUse(PrincipalId, oneshot::Sender<bool>),
}

/// Changes waiting for one member, the latest for each container: presence is a state, so a
/// slow client skips what it had no time to show rather than holding the org's presence back.
#[derive(Default)]
struct Outbox {
    waiting: Mutex<BTreeMap<ObjectId, Update>>,
    ready: Notify,
}

impl Outbox {
    fn put(&self, update: Update) {
        let container = match &update {
            Update::Changed { container, .. } | Update::Ended { container } => *container,
        };
        self.waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(container, update);
        self.ready.notify_one();
    }

    fn take(&self) -> Option<Update> {
        self.waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_first()
            .map(|(_, update)| update)
    }
}

/// Presence for every org on one server.
pub struct Presence {
    store: Store,
    orgs: Arc<Orgs>,
    heads: Arc<Heads>,
    running: Mutex<HashMap<OrgId, mpsc::WeakUnboundedSender<Command>>>,
    next_key: std::sync::atomic::AtomicU64,
}

impl Presence {
    pub(crate) fn new(store: Store, orgs: Arc<Orgs>, heads: Arc<Heads>) -> Self {
        Self {
            store,
            orgs,
            heads,
            running: Mutex::new(HashMap::new()),
            next_key: std::sync::atomic::AtomicU64::new(1),
        }
    }

    /// The org's presence task, started if it is not running.
    fn commands(&self, org: OrgId) -> mpsc::UnboundedSender<Command> {
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        running.retain(|_, weak| weak.strong_count() > 0);
        if let Some(sender) = running
            .get(&org)
            .and_then(mpsc::WeakUnboundedSender::upgrade)
        {
            return sender;
        }
        let (sender, commands) = mpsc::unbounded_channel();
        running.insert(org, sender.downgrade());
        let wake = self.heads.watch(&self.store, &self.orgs, org);
        tokio::spawn(run(self.store.clone(), wake, commands));
        sender
    }

    /// Brings `ctx`'s user online, for as long as the returned [`Member`] lives. It starts
    /// active.
    ///
    /// # Errors
    /// If the user is not an active member.
    pub async fn join(&self, ctx: PermissionContext) -> Result<Member> {
        let reader = self.store.reader(&ctx).await?;
        let active = reader.active();
        reader.finish().await?;
        if !active {
            return Err(PresenceError::NotMember);
        }
        let key = self
            .next_key
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let commands = self.commands(ctx.org());
        let outbox = Arc::new(Outbox::default());
        commands
            .send(Command::Join(key, ctx, Arc::clone(&outbox)))
            .map_err(|_| PresenceError::Closed)?;
        Ok(Member {
            key,
            commands,
            outbox,
        })
    }

    /// The users online now who can view `container`, for `@here` (spec 8.2). Needs `view`
    /// on it.
    ///
    /// # Errors
    /// If `ctx`'s user cannot view the container, which is reported as not found.
    pub async fn online_in(
        &self,
        ctx: PermissionContext,
        container: ObjectId,
    ) -> Result<Vec<PrincipalId>> {
        let (reply, answer) = oneshot::channel();
        self.commands(ctx.org())
            .send(Command::OnlineIn(ctx, container, reply))
            .map_err(|_| PresenceError::Closed)?;
        answer.await.map_err(|_| PresenceError::Closed)?
    }

    /// Whether `user` is using any of their devices now: a session of theirs is online and has
    /// not gone idle (spec 8.6). A phone is pushed to only when they are not (decision 0144).
    /// Nobody is, in an org with no one online.
    pub async fn in_use(&self, org: OrgId, user: PrincipalId) -> bool {
        let running = {
            let running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
            running
                .get(&org)
                .and_then(mpsc::WeakUnboundedSender::upgrade)
        };
        let Some(commands) = running else {
            return false;
        };
        let (reply, answer) = oneshot::channel();
        if commands.send(Command::InUse(user, reply)).is_err() {
            return false;
        }
        answer.await.unwrap_or(false)
    }
}

/// One session online. Dropping it takes the session offline.
pub struct Member {
    key: state::Key,
    commands: mpsc::UnboundedSender<Command>,
    outbox: Arc<Outbox>,
}

impl Member {
    /// Whether the user is using this session, or it is idle (spec 8.6).
    pub fn set_active(&self, active: bool) {
        let _ = self.commands.send(Command::Active(self.key, active));
    }

    /// Starts watching `container`: its presence follows as [`Update::Changed`], until the
    /// watch is stopped or ends with [`Update::Ended`]. Watching again changes nothing.
    ///
    /// # Errors
    /// If the user cannot view it, it is not a container, or the session watches too many.
    pub async fn watch(&self, container: ObjectId) -> Result<()> {
        let (reply, answer) = oneshot::channel();
        self.commands
            .send(Command::Watch(self.key, container, reply))
            .map_err(|_| PresenceError::Closed)?;
        answer.await.map_err(|_| PresenceError::Closed)?
    }

    /// Stops watching `container`.
    pub fn unwatch(&self, container: ObjectId) {
        let _ = self.commands.send(Command::Unwatch(self.key, container));
    }

    /// Says the user is typing in a watched `container`, or has stopped. A signal within
    /// [`TYPING_EVERY`] of the last one is not taken, and the answer is `false`; a signal not
    /// renewed lapses after [`TYPING_LASTS`].
    ///
    /// # Errors
    /// If the session does not watch the container, or the user may not post in it.
    pub async fn typing(&self, container: ObjectId, typing: bool) -> Result<bool> {
        let (reply, answer) = oneshot::channel();
        self.commands
            .send(Command::Typing(self.key, container, typing, reply))
            .map_err(|_| PresenceError::Closed)?;
        answer.await.map_err(|_| PresenceError::Closed)?
    }

    /// Places the user's cursor in a watched document, or with `None` takes it away
    /// (decision 0108). A cursor within [`CURSOR_EVERY`] of the session's last one is not
    /// taken, and the answer is `false`; the client sends its latest again after that.
    ///
    /// # Errors
    /// If the session does not watch the document.
    pub async fn cursor(&self, document: ObjectId, cursor: Option<Cursor>) -> Result<bool> {
        let (reply, answer) = oneshot::channel();
        self.commands
            .send(Command::Cursor(self.key, document, cursor, reply))
            .map_err(|_| PresenceError::Closed)?;
        answer.await.map_err(|_| PresenceError::Closed)?
    }

    /// The next change to a watched container's presence.
    pub async fn next(&self) -> Update {
        loop {
            let ready = self.outbox.ready.notified();
            if let Some(update) = self.outbox.take() {
                return update;
            }
            ready.await;
        }
    }
}

impl Drop for Member {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Leave(self.key));
    }
}

/// One org's presence.
struct Org {
    store: Store,
    state: state::State,
    members: HashMap<state::Key, (PermissionContext, Arc<Outbox>)>,
    /// Each online user and the groups they are in, as last read: an event that names whom it
    /// reaches concerns them if it names any of these (decision 0168).
    principals: HashMap<PrincipalId, BTreeSet<PrincipalId>>,
    /// The event the org's access was last worked out after.
    seen: u64,
    /// When an online user's grant next lapses.
    lapse: Option<Instant>,
    /// Access could not be worked out; nothing is shown until it can be.
    unsure: Option<Instant>,
}

async fn run(
    store: Store,
    mut wake: watch::Receiver<Arc<Log>>,
    mut commands: mpsc::UnboundedReceiver<Command>,
) {
    let mut org = Org {
        store,
        state: state::State::default(),
        members: HashMap::new(),
        principals: HashMap::new(),
        seen: 0,
        lapse: None,
        unsure: None,
    };
    loop {
        let deadline = [
            org.state.next_lapse().map(Instant::from_std),
            org.lapse,
            org.unsure,
        ]
        .into_iter()
        .flatten()
        .min();
        tokio::select! {
            command = commands.recv() => {
                let Some(command) = command else { break };
                org.command(command).await;
            }
            changed = wake.changed() => {
                if changed.is_err() {
                    break;
                }
                let log = Arc::clone(&wake.borrow_and_update());
                org.on_events(&log).await;
            }
            () = sleep_until(deadline) => {
                let now = Instant::now();
                if org.lapse.is_some_and(|at| at <= now) || org.unsure.is_some_and(|at| at <= now) {
                    org.recompute_all().await;
                }
                org.state.expire(now.into_std());
            }
        }
        org.deliver();
    }
}

async fn sleep_until(deadline: Option<Instant>) {
    match deadline {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

impl Org {
    /// The context of some member, for reads that are not about one user.
    fn any_ctx(&self) -> Option<PermissionContext> {
        self.members.values().next().map(|(ctx, _)| ctx.clone())
    }

    fn ctx_of(&self, user: PrincipalId) -> Option<PermissionContext> {
        self.members
            .values()
            .find(|(ctx, _)| ctx.actor() == user)
            .map(|(ctx, _)| ctx.clone())
    }

    async fn command(&mut self, command: Command) {
        match command {
            Command::Join(key, ctx, outbox) => {
                let first = self.members.is_empty();
                let actor = ctx.actor();
                self.members.insert(key, (ctx, outbox));
                self.state.join(key, actor);
                if first {
                    self.recompute_all().await;
                } else {
                    let watched = self.state.watched();
                    self.recompute(&[actor], &watched).await;
                }
            }
            Command::Leave(key) => {
                let user = self.state.user(key);
                self.members.remove(&key);
                self.state.leave(key);
                if let Some(user) = user
                    && !self.state.users().contains(&user)
                {
                    self.principals.remove(&user);
                }
            }
            Command::Active(key, active) => self.state.set_active(key, active),
            Command::Watch(key, container, reply) => {
                let _ = reply.send(self.watch(key, container).await);
            }
            Command::Unwatch(key, container) => self.state.unwatch(key, container),
            Command::Typing(key, container, typing, reply) => {
                let answer = if self.unsure.is_some() {
                    Err(PresenceError::Unavailable)
                } else {
                    self.state
                        .typing(key, container, typing, Instant::now().into_std())
                        .map_err(|refused| match refused {
                            state::TypingRefused::NotWatched => PresenceError::NotWatched,
                            state::TypingRefused::NotAllowed => PresenceError::NotAllowed,
                        })
                };
                let _ = reply.send(answer);
            }
            Command::Cursor(key, document, cursor, reply) => {
                let answer = if self.unsure.is_some() {
                    Err(PresenceError::Unavailable)
                } else {
                    self.state
                        .cursor(key, document, cursor, Instant::now().into_std())
                        .map_err(|_| PresenceError::NotWatched)
                };
                let _ = reply.send(answer);
            }
            Command::OnlineIn(ctx, container, reply) => {
                let _ = reply.send(self.online_in(ctx, container).await);
            }
            Command::InUse(user, reply) => {
                let _ = reply.send(self.state.in_use(user));
            }
        }
    }

    async fn watch(&mut self, key: state::Key, container: ObjectId) -> Result<()> {
        let Some(user) = self.state.user(key) else {
            return Err(PresenceError::Closed);
        };
        if self.state.watching(key, container) {
            return Ok(());
        }
        if self.state.watches(key) >= MAX_WATCHES {
            return Err(PresenceError::TooMany);
        }
        let ctx = self.ctx_of(user).ok_or(PresenceError::Closed)?;
        let mut reader = self.store.reader(&ctx).await?;
        let rooms = if reader.active() {
            reader.rooms(&[container]).await?
        } else {
            BTreeMap::new()
        };
        reader.finish().await?;
        match rooms.get(&container) {
            None => return Err(PresenceError::NotFound(container)),
            Some(room) if !room.has_presence() => return Err(PresenceError::NotContainer),
            Some(_) => {}
        }
        let newly = !self.state.watched().contains(&container);
        self.state.watch(key, container);
        if newly {
            // Everyone else online: can they view it too?
            let users: Vec<PrincipalId> = self.state.users().into_iter().collect();
            self.recompute(&users, &BTreeSet::from([container])).await;
        } else {
            self.recompute(&[user], &BTreeSet::from([container])).await;
        }
        Ok(())
    }

    async fn online_in(
        &mut self,
        ctx: PermissionContext,
        container: ObjectId,
    ) -> Result<Vec<PrincipalId>> {
        let can = |rooms: &BTreeMap<ObjectId, scribant_store::Room>| {
            rooms.get(&container).is_some_and(|r| r.container)
        };
        let mut reader = self.store.reader(&ctx).await?;
        let viewable = reader.active() && can(&reader.rooms(&[container]).await?);
        reader.finish().await?;
        if !viewable {
            return Err(PresenceError::NotFound(container));
        }
        let users: Vec<PrincipalId> = self.state.users().into_iter().collect();
        Ok(self
            .read(&users, &[container])
            .await?
            .into_iter()
            .filter(|(_, access)| can(&access.rooms))
            .map(|(user, _)| user)
            .collect())
    }

    /// After the org commits events: works access out again where they may have changed it.
    async fn on_events(&mut self, log: &Log) {
        if self.unsure.is_some() {
            // Everyone's access is worked out again when the store can be read.
            return;
        }
        if self.members.is_empty() {
            // Nobody's access is held; whoever joins next has theirs read then.
            self.seen = self.seen.max(log.latest);
            return;
        }
        let Some(heads) = log.after(self.seen) else {
            // Fallen behind the heads kept, or none read yet.
            self.recompute_all().await;
            return;
        };
        let mut reached = Vec::new();
        for head in heads {
            match (head.reach, head.object_id) {
                (Reach::None, _) => {}
                (Reach::Org, _) | (Reach::Subtree, None) => {
                    self.recompute_all().await;
                    return;
                }
                (Reach::Subtree, Some(object)) => reached.push((object, head.grantees.clone())),
            }
        }
        if !reached.is_empty() && !self.recompute_reached(&reached).await {
            return;
        }
        self.seen = self.seen.max(log.latest);
    }

    /// Works access out again after changes of subtree reach: for each, on the watched
    /// containers at or below its object, for everyone, or for only the people it names when
    /// it names some. Whether it read all it had to.
    async fn recompute_reached(
        &mut self,
        reached: &[(ObjectId, Option<Vec<PrincipalId>>)],
    ) -> bool {
        let watched: Vec<ObjectId> = self.state.watched().into_iter().collect();
        if watched.is_empty() {
            return true;
        }
        let Some(ctx) = self.any_ctx() else {
            return true;
        };
        let paths = async {
            let mut reader = self.store.reader(&ctx).await?;
            let paths = reader.paths(&watched).await?;
            reader.finish().await?;
            Ok::<_, StoreError>(paths)
        }
        .await;
        let paths = match paths {
            Ok(paths) => paths,
            Err(error) => {
                self.failed(&error);
                return false;
            }
        };
        let mut for_everyone = BTreeSet::new();
        let mut for_some = BTreeSet::new();
        let mut named = BTreeSet::new();
        for (object, grantees) in reached {
            // A container no longer there, or below the object, may have changed. Grants reach
            // down the tree, never up.
            let below: Vec<ObjectId> = watched
                .iter()
                .copied()
                .filter(|c| c == object || paths.get(c).is_none_or(|path| path.contains(object)))
                .collect();
            if below.is_empty() {
                continue;
            }
            match grantees {
                None => for_everyone.extend(below),
                Some(grantees) => {
                    for_some.extend(below);
                    named.extend(grantees.iter().copied());
                }
            }
        }
        let users = self.state.users();
        if !for_everyone.is_empty() {
            let everyone: Vec<PrincipalId> = users.iter().copied().collect();
            if self.recompute(&everyone, &for_everyone).await.is_none() {
                return false;
            }
        }
        for_some.retain(|c| !for_everyone.contains(c));
        if !for_some.is_empty() && !named.is_empty() {
            // Those the events name, or who may be: a user whose groups are not known yet.
            let concerned: Vec<PrincipalId> = users
                .iter()
                .copied()
                .filter(|user| {
                    self.principals
                        .get(user)
                        .is_none_or(|theirs| theirs.iter().any(|p| named.contains(p)))
                })
                .collect();
            if !concerned.is_empty() && self.recompute(&concerned, &for_some).await.is_none() {
                return false;
            }
        }
        true
    }

    async fn recompute_all(&mut self) {
        let users: Vec<PrincipalId> = self.state.users().into_iter().collect();
        let watched = self.state.watched();
        self.lapse = None;
        if let Some(head) = self.recompute(&users, &watched).await {
            // Everyone's access was read after `head`: nothing before it is news, and nothing
            // worked out before the store failed is held any longer.
            self.seen = self.seen.max(head);
            self.unsure = None;
        }
    }

    /// Works out what each of `users` can do in each of `containers`. The earliest moment it
    /// read at, or `None` if the store could not be read.
    async fn recompute(
        &mut self,
        users: &[PrincipalId],
        containers: &BTreeSet<ObjectId>,
    ) -> Option<u64> {
        let ids: Vec<ObjectId> = containers.iter().copied().collect();
        let learnt = match self.read(users, &ids).await {
            Ok(learnt) => learnt,
            Err(error) => {
                self.failed(&error);
                return None;
            }
        };
        let mut head: Option<u64> = None;
        for (user, access) in learnt {
            let rooms: BTreeMap<ObjectId, bool> = access
                .rooms
                .iter()
                .filter(|(_, room)| room.has_presence())
                .map(|(id, room)| (*id, room.post))
                .collect();
            self.state.set_rooms(user, containers, &rooms);
            self.principals.insert(user, access.principals);
            if let Some(lapse) = access.lapse {
                // A little after, so that the store's clock has passed it too.
                let wait = Duration::try_from(lapse - self.store.now()).unwrap_or(Duration::ZERO)
                    + LAPSE_MARGIN;
                let at = Instant::now() + wait;
                self.lapse = Some(self.lapse.map_or(at, |l| l.min(at)));
            }
            head = Some(head.map_or(access.head, |h| h.min(access.head)));
        }
        Some(head.unwrap_or(self.seen))
    }

    /// Reads each of `users`' access to `ids` from the store, several at once.
    async fn read(
        &self,
        users: &[PrincipalId],
        ids: &[ObjectId],
    ) -> Result<Vec<(PrincipalId, Access)>, StoreError> {
        let mut waiting = users
            .iter()
            .filter_map(|user| self.ctx_of(*user).map(|ctx| (*user, ctx)));
        let ids: Arc<[ObjectId]> = ids.into();
        let mut reads = JoinSet::new();
        let mut learnt = Vec::with_capacity(users.len());
        loop {
            while reads.len() < READS_AT_ONCE {
                let Some((user, ctx)) = waiting.next() else {
                    break;
                };
                let (store, ids) = (self.store.clone(), Arc::clone(&ids));
                reads.spawn(async move { (user, Access::read(&store, &ctx, &ids).await) });
            }
            let Some(done) = reads.join_next().await else {
                return Ok(learnt);
            };
            match done {
                Ok((user, access)) => learnt.push((user, access?)),
                Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
                Err(_) => {}
            }
        }
    }

    fn failed(&mut self, error: &StoreError) {
        tracing::warn!(%error, "presence could not read access; holding back until it can");
        self.unsure = Some(Instant::now() + RETRY_AFTER);
    }

    fn deliver(&mut self) {
        if self.unsure.is_some() {
            return;
        }
        for (key, update) in self.state.updates(Instant::now().into_std()) {
            if let Some((_, outbox)) = self.members.get(&key) {
                outbox.put(update);
            }
        }
    }
}

/// One user's access to some containers, read at one moment.
struct Access {
    /// The containers they can view, of those asked about.
    rooms: BTreeMap<ObjectId, Room>,
    /// The user and the groups they are in.
    principals: BTreeSet<PrincipalId>,
    /// When their next grant lapses.
    lapse: Option<OffsetDateTime>,
    /// The event it was read after.
    head: u64,
}

impl Access {
    async fn read(
        store: &Store,
        ctx: &PermissionContext,
        ids: &[ObjectId],
    ) -> Result<Self, StoreError> {
        let mut reader = store.reader(ctx).await?;
        let rooms = if reader.active() {
            reader.rooms(ids).await?
        } else {
            BTreeMap::new()
        };
        let principals = reader.principals().clone();
        let lapse = reader.next_expiry().await?;
        let head = reader.head();
        reader.finish().await?;
        Ok(Self {
            rooms,
            principals,
            lapse,
            head,
        })
    }
}
