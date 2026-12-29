//! One subscriber: its scopes, its cursor, and the objects its client holds.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use scribant_model::{Object, ObjectId, PrincipalId};
use std::sync::Arc;

use scribant_store::{
    CursorCheck, Directory, EventHead, FeedEvent, PermissionContext, Reach, Reader, Scope, Store,
    StoreError,
};
use time::OffsetDateTime;
use tokio::sync::{mpsc, oneshot, watch};

use crate::{Delivery, Event, EventsError, Result};

/// Events read in one go.
const BATCH: u32 = 256;

/// A subscriber looks for new events at least this often, in case a notification was lost.
const POLL: Duration = Duration::from_secs(30);

/// How long after a grant lapses the subscriber looks again, and the shortest wait, so that a
/// small difference between the server's clock and the database's cannot make it spin.
const EXPIRY_MARGIN: Duration = Duration::from_millis(100);
const SHORTEST_WAIT: Duration = Duration::from_millis(250);

/// A change to an open subscription.
pub(crate) enum Control {
    Add(Scope, oneshot::Sender<Result<()>>),
    Remove(Scope, oneshot::Sender<Result<()>>),
}

/// Refuses scopes whose object the user cannot view, as not found (decision 0008).
pub(crate) async fn require_roots(reader: &mut Reader, scopes: &[Scope]) -> Result<()> {
    let roots: Vec<ObjectId> = scopes.iter().filter_map(|s| s.root()).collect();
    let viewable = reader.viewable(&roots).await?;
    match roots.into_iter().find(|r| !viewable.contains(r)) {
        Some(root) => Err(StoreError::NotFound(root).into()),
        None => Ok(()),
    }
}

pub(crate) async fn run(
    store: Store,
    ctx: PermissionContext,
    scopes: Vec<Scope>,
    cursor: u64,
    wake: watch::Receiver<Arc<crate::heads::Log>>,
    out: mpsc::Sender<Result<Delivery>>,
    commands: mpsc::Receiver<Control>,
) {
    let org = ctx.org();
    let mut subscriber = Subscriber {
        store,
        ctx,
        scopes: scopes.into_iter().collect(),
        cursor,
        known: BTreeMap::new(),
        left: BTreeMap::new(),
        expiry: None,
        directory: None,
        roots: None,
        principals: None,
        out,
    };
    if let Err(error) = subscriber.run(wake, commands).await {
        tracing::debug!(%error, %org, "subscription ended");
        // The client may already be gone, in which case there is nobody to tell.
        let _ = subscriber.out.send(Err(error)).await;
    }
}

struct Subscriber {
    store: Store,
    ctx: PermissionContext,
    scopes: BTreeSet<Scope>,
    /// Everything up to here has been delivered or left out.
    cursor: u64,
    /// The objects in the scopes that the client holds, with their ancestors as last seen:
    /// what it was sent, less what it was told to forget.
    known: BTreeMap<ObjectId, Vec<ObjectId>>,
    /// Objects that have moved out of every scope but are still viewable, until the cursor
    /// reaches the sequence number they were found at. The event that moved them is still
    /// delivered, so the client sees where they went.
    left: BTreeMap<ObjectId, u64>,
    /// When the next of the user's grants lapses.
    expiry: Option<OffsetDateTime>,
    /// The directory as last sent.
    directory: Option<Directory>,
    /// Each scope's root with its ancestors, as last read; `None` until read, or after the
    /// scopes change.
    roots: Option<BTreeMap<ObjectId, Vec<ObjectId>>>,
    /// The user and the groups they are in, as last read; `None` until read. A change to them
    /// reaches the whole org, so every subscriber reads them again before it matters.
    principals: Option<BTreeSet<PrincipalId>>,
    out: mpsc::Sender<Result<Delivery>>,
}

fn paths(objects: &[Object]) -> impl Iterator<Item = (ObjectId, Vec<ObjectId>)> + '_ {
    objects.iter().map(|o| (o.id, o.path.clone()))
}

/// Whether an event may have changed the directory as `known` showed it: a change to a person,
/// group or org role; one that may change who can see what anywhere in the org; a change to a
/// mailbox, which is an address in everyone's directory; or a change to a container in the
/// navigation tree that the user can view now, or could when the directory was last sent.
/// Nothing else is in the directory. An access change to another object, such as a mail item's
/// recipients, reaches only that object and what is below it; an annotation, such as a read
/// mark, leaves its object as it was; and a container the user cannot view, before or after,
/// is in neither tree. So none of them makes every subscriber read the whole directory again
/// (decision 0168).
fn changes_directory(event: &FeedEvent, known: Option<&Directory>) -> bool {
    if event.reach == Reach::Org
        || (event.reach == Reach::Subtree && event.object_id.is_none())
        || (event.object_id.is_none() && event.principal.is_some())
    {
        return true;
    }
    if matches!(event.kind.as_str(), "annotation_set" | "annotation_cleared") {
        return false;
    }
    if event.mailbox {
        return true;
    }
    event.navigation
        && (event.object.is_some()
            || known.is_none_or(|directory| {
                directory
                    .navigation
                    .iter()
                    .any(|entry| Some(entry.id) == event.object_id)
            }))
}

/// The objects whose subtrees `events` may have changed access to, or `None` if that may be
/// anywhere: after a lapsed grant, or a change that reaches the whole org, such as a group's
/// membership (decision 0166).
fn reached(lapsed: bool, events: &[FeedEvent]) -> Option<Vec<ObjectId>> {
    if lapsed {
        return None;
    }
    let mut roots = BTreeSet::new();
    for event in events {
        match (event.reach, event.object_id) {
            (Reach::None, _) => {}
            (Reach::Subtree, Some(id)) => {
                roots.insert(id);
            }
            (Reach::Subtree, None) | (Reach::Org, _) => return None,
        }
    }
    Some(roots.into_iter().collect())
}

/// How long to wait at `now` for a grant that lapses at `at`.
fn until(at: OffsetDateTime, now: OffsetDateTime) -> Duration {
    let wait = Duration::try_from(at - now).unwrap_or(Duration::ZERO);
    (wait + EXPIRY_MARGIN).max(SHORTEST_WAIT)
}

async fn sleep_for(wait: Option<Duration>) {
    match wait {
        Some(wait) => tokio::time::sleep(wait).await,
        None => std::future::pending().await,
    }
}

impl Subscriber {
    async fn run(
        &mut self,
        mut wake: watch::Receiver<Arc<crate::heads::Log>>,
        mut commands: mpsc::Receiver<Control>,
    ) -> Result<()> {
        let told = self.start().await?;
        self.drain(false).await?;
        if !told {
            self.send(Delivery::CaughtUp { seq: self.cursor }).await?;
        }
        loop {
            let now = self.store.now();
            let lapse = self.expiry.map(|at| until(at, now));
            tokio::select! {
                changed = wake.changed() => {
                    changed.map_err(|_| EventsError::Closed)?;
                    let log = Arc::clone(&wake.borrow_and_update());
                    if !self.pass(&log).await? {
                        self.drain(false).await?;
                    }
                }
                () = tokio::time::sleep(POLL) => self.drain(false).await?,
                () = sleep_for(lapse) => self.drain(true).await?,
                command = commands.recv() => match command {
                    Some(command) => self.command(command).await?,
                    None => return Ok(()),
                },
            }
        }
    }

    /// Moves the cursor past the org's new events without reading them, if the hub's log
    /// shows that none of them may concern this subscriber, and tells the client, whose
    /// writes show as final once its cursor reaches them; otherwise returns false, and the
    /// subscriber reads them (decision 0168).
    async fn pass(&mut self, log: &crate::heads::Log) -> Result<bool> {
        if log.latest <= self.cursor {
            return Ok(true);
        }
        let Some(mut heads) = log.after(self.cursor) else {
            return Ok(false);
        };
        if heads.any(|head| self.may_concern(head)) {
            return Ok(false);
        }
        self.cursor = log.latest;
        self.left.retain(|_, found_at| *found_at > log.latest);
        self.send(Delivery::Events {
            events: Vec::new(),
            up_to: log.latest,
        })
        .await?;
        Ok(true)
    }

    /// Whether an event may be delivered to this subscriber, or change what its user can view
    /// in its scopes or what its directory holds. When unsure, it may.
    fn may_concern(&self, head: &EventHead) -> bool {
        // An event about someone else's private annotation is theirs alone.
        if head
            .private_to
            .is_some_and(|holder| holder != self.ctx.actor())
        {
            return false;
        }
        // One of the user's own annotations, wherever its object is (decision 0184).
        if head.annotation && head.holder == Some(self.ctx.actor()) && self.has_own() {
            return true;
        }
        match (head.reach, head.object_id) {
            (Reach::None, _) => {}
            (Reach::Org, _) | (Reach::Subtree, None) => return true,
            (Reach::Subtree, Some(changed)) => {
                if let Some(grantees) = &head.grantees {
                    if self.among(grantees) {
                        return true;
                    }
                } else {
                    let Some(roots) = &self.roots else {
                        return true;
                    };
                    if self.concerns_subtree(changed, &head.path, roots) {
                        return true;
                    }
                }
            }
        }
        if head.object_id.is_none() && head.principal.is_some() {
            return true;
        }
        if (head.mailbox || head.navigation) && !head.annotation {
            return true;
        }
        // Past here, the event changed nobody's access but the grantees', so the user can view
        // its object only if they could before, could view its container, which its grants
        // come from, or own it (spec 4.14). Only then is it theirs to be told of.
        head.object_id.is_some_and(|id| {
            self.held(id)
                || (self.in_scope(id, &head.path)
                    && (head.path.last().is_none_or(|parent| self.held(*parent))
                        || head.owner == Some(self.ctx.actor())))
        })
    }

    /// Whether the client holds `id`, or held it until it moved out of the scopes.
    fn held(&self, id: ObjectId) -> bool {
        self.known.contains_key(&id) || self.left.contains_key(&id)
    }

    /// Whether the user is among `grantees`, or may be, not having read who they are yet.
    fn among(&self, grantees: &[PrincipalId]) -> bool {
        self.principals
            .as_ref()
            .is_none_or(|mine| grantees.iter().any(|g| mine.contains(g)))
    }

    async fn send(&self, delivery: Delivery) -> Result<()> {
        self.out
            .send(Ok(delivery))
            .await
            .map_err(|_| EventsError::Closed)
    }

    fn scopes(&self) -> Vec<Scope> {
        self.scopes.iter().copied().collect()
    }

    fn in_scope(&self, id: ObjectId, path: &[ObjectId]) -> bool {
        self.scopes.iter().any(|s| s.contains(id, path))
    }

    /// Whether the subscriber keeps the user's own annotations' objects (decision 0184).
    fn has_own(&self) -> bool {
        self.scopes.contains(&Scope::Own)
    }

    /// Of the objects `events` are about, those in the own scope now: what the user holds an
    /// annotation on. Empty without the own scope.
    async fn own_among(
        &self,
        reader: &mut Reader,
        events: &[FeedEvent],
    ) -> Result<BTreeSet<ObjectId>> {
        if !self.has_own() {
            return Ok(BTreeSet::new());
        }
        let ids: Vec<ObjectId> = events
            .iter()
            .filter_map(|e| e.object.as_ref().map(|o| o.id))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        if ids.is_empty() {
            return Ok(BTreeSet::new());
        }
        Ok(reader.held_by_actor(&ids).await?)
    }

    /// Replays from the cursor if that is enough, first asking the client what it holds where
    /// access may have changed since; or sends a snapshot of each scope. Returns whether it has
    /// told the client it is caught up already.
    async fn start(&mut self) -> Result<bool> {
        let mut reader = self.store.reader(&self.ctx).await?;
        self.principals = Some(reader.principals().clone());
        let mut snapshots = Vec::new();
        self.directory_if_changed(&mut reader, &mut snapshots)
            .await?;
        // The directory goes at once, before what may take seconds to read: a device getting
        // the org shows its name and people while its snapshot is read (decision 0172).
        for directory in snapshots.drain(..) {
            self.send(directory).await?;
        }
        let mut check = reader.check_cursor(self.cursor).await?;
        let mut held = None;
        if let CursorCheck::Regions(roots) = &check {
            // The client answers over the network, so no transaction waits on it. What
            // changes meanwhile comes after the cursor, and the replay covers it.
            reader.finish().await?;
            held = self.ask_held(roots.clone()).await?;
            reader = self.store.reader(&self.ctx).await?;
            self.principals = Some(reader.principals().clone());
            // Access that changed elsewhere while the client answered could take away what it
            // holds there unseen, so then it gets a snapshot.
            let again = reader.check_cursor(self.cursor).await?;
            let covered = match &again {
                CursorCheck::Replay => true,
                CursorCheck::Regions(now) => now.iter().all(|r| roots.contains(r)),
                CursorCheck::Resync => false,
            };
            if held.is_none() || !covered {
                check = CursorCheck::Resync;
            }
        }
        let mut told = false;
        match check {
            CursorCheck::Replay => {
                // With nothing after the cursor, the client is caught up already, and is told
                // so before what it holds is worked out: that is needed only for later events,
                // and is read from this same moment before any of them is.
                if reader.head() == self.cursor {
                    self.send(Delivery::CaughtUp { seq: self.cursor }).await?;
                    told = true;
                }
                // Nothing has changed access since the cursor, so the client holds what is
                // visible now, less what was created since, which the replay delivers.
                let viewable = reader.viewable_in(&self.scopes()).await?;
                self.known.extend(paths(&viewable));
            }
            CursorCheck::Regions(roots) => {
                // The same, but where access may have changed, the client holds what it says
                // it does. The replay's access changes then work out what it gained and lost
                // there, as for a subscriber that stayed connected (decision 0183).
                let viewable = reader.viewable_in(&self.scopes()).await?;
                let within = |id: &ObjectId, path: &[ObjectId]| {
                    roots.contains(id) || path.iter().any(|p| roots.contains(p))
                };
                self.known
                    .extend(paths(&viewable).filter(|(id, path)| !within(id, path)));
                self.known.extend(held.unwrap_or_default());
            }
            CursorCheck::Resync => {
                for scope in self.scopes() {
                    let objects = reader.visible(&[scope]).await?;
                    let ids: Vec<ObjectId> = objects.iter().map(|o| o.id).collect();
                    let annotations = reader.annotations_on(&ids).await?;
                    self.known
                        .extend(paths(&reader.viewable_in(&[scope]).await?));
                    snapshots.push(Delivery::Resync {
                        scope,
                        seq: reader.head(),
                        objects,
                        annotations,
                    });
                }
                self.cursor = reader.head();
            }
        }
        self.expiry = reader.next_expiry().await?;
        reader.finish().await?;
        for snapshot in snapshots {
            self.send(snapshot).await?;
        }
        Ok(told)
    }

    /// Asks the client what it holds at or below `roots`; `None` if it cannot say.
    async fn ask_held(&self, roots: Vec<ObjectId>) -> Result<Option<crate::Held>> {
        let (reply, answer) = crate::HeldReply::new();
        self.send(Delivery::Held { roots, reply }).await?;
        answer.await.map_err(|_| EventsError::Closed)
    }

    /// Delivers everything after the cursor. With `lapsed`, a grant has lapsed, so the
    /// subscriber works out again what the user can view even if no event says so.
    async fn drain(&mut self, mut lapsed: bool) -> Result<()> {
        loop {
            let mut reader = self.store.reader(&self.ctx).await?;
            self.principals = Some(reader.principals().clone());
            let events = reader.events_after(self.cursor, BATCH).await?;
            let full = events.len() == BATCH as usize;
            let mut out = Vec::new();
            // One reader sees one moment, so working out access once covers every event in it.
            let mut settled = false;
            let lapsed_now = lapsed;
            // What the batch's access changes reach: each changed object and what is below it,
            // or, after a change that reaches the whole org or a lapsed grant, everything.
            let reached = reached(lapsed, &events);
            if lapsed {
                self.recompute(&mut reader, self.cursor, None, &mut out)
                    .await?;
                settled = true;
                lapsed = false;
            }
            let roots = if self.roots.is_none()
                || (!settled && events.iter().any(|e| e.reach == Reach::Subtree))
            {
                let roots: Vec<ObjectId> = self.scopes.iter().filter_map(|s| s.root()).collect();
                let paths = reader.paths(&roots).await?;
                self.roots = Some(paths.clone());
                paths
            } else {
                self.roots.clone().unwrap_or_default()
            };
            let mut pending = Vec::new();
            let mut up_to = self.cursor;
            let directory_changed = lapsed_now
                || events
                    .iter()
                    .any(|e| changes_directory(e, self.directory.as_ref()));
            // What the batch's changes of access gained and lost comes before any of its
            // events. An event before such a change carries its object as it is now, which the
            // change may have made viewable; were it delivered first, the object would count as
            // held, and the client would not fetch it with its annotations (decision 0183).
            if !settled
                && let Some(seq) = events
                    .iter()
                    .find(|e| self.concerns(e, &roots))
                    .map(|e| e.seq)
            {
                self.recompute(&mut reader, seq, reached.as_deref(), &mut out)
                    .await?;
            }
            // An object the user has just set an annotation on comes into their own scope.
            // If the client does not hold it, it is told it gained it, and fetches it with its
            // annotations, as for any gain (decision 0184).
            let own = self.own_among(&mut reader, &events).await?;
            let mut gained = Vec::new();
            for event in &events {
                if let Some(object) = &event.object
                    && own.contains(&object.id)
                    && !self.held(object.id)
                    && !self.in_scope(object.id, &object.path)
                    && !gained.contains(&object.id)
                {
                    gained.push(object.id);
                    self.known.insert(object.id, object.path.clone());
                }
            }
            if let Some(first) = events.first().filter(|_| !gained.is_empty()) {
                out.push(Delivery::AccessChanged {
                    seq: first.seq,
                    gained,
                    lost: Vec::new(),
                });
            }
            for event in events {
                up_to = event.seq;
                if let Some(event) = self.deliverable(event, &own) {
                    pending.push(event);
                }
            }
            // The directory comes before the events that end the batch, so that a client whose
            // cursor reaches them has it too.
            if directory_changed {
                self.directory_if_changed(&mut reader, &mut out).await?;
            }
            if up_to > self.cursor {
                out.push(Delivery::Events {
                    events: pending,
                    up_to,
                });
            }
            self.expiry = reader.next_expiry().await?;
            reader.finish().await?;
            self.cursor = up_to;
            self.left.retain(|_, found_at| *found_at > up_to);
            for delivery in out {
                self.send(delivery).await?;
            }
            if !full {
                return Ok(());
            }
        }
    }

    /// Adds the directory to `out` if it differs from what was last sent.
    async fn directory_if_changed(
        &mut self,
        reader: &mut Reader,
        out: &mut Vec<Delivery>,
    ) -> Result<()> {
        let directory = reader.directory().await?;
        if self.directory.as_ref() != Some(&directory) {
            out.push(Delivery::Directory {
                seq: reader.head(),
                directory: Box::new(directory.clone()),
            });
            self.directory = Some(directory);
        }
        Ok(())
    }

    /// Whether an event may have changed what the user can view in the scopes.
    fn concerns(&self, event: &FeedEvent, roots: &BTreeMap<ObjectId, Vec<ObjectId>>) -> bool {
        match event.reach {
            Reach::None => false,
            Reach::Org => true,
            Reach::Subtree => {
                let Some(changed) = event.object_id else {
                    return true;
                };
                match &event.grantees {
                    // Only their access changed (decision 0168).
                    Some(grantees) => self.among(grantees),
                    None => self.concerns_subtree(changed, &event.path, roots),
                }
            }
        }
    }

    /// Whether a change reaching `changed`, at `path`, and everything below it concerns a
    /// scope that overlaps that subtree, or anything the client holds there, wherever the
    /// object has moved since. `roots` are the scopes' roots with their ancestors. The own
    /// scope reaches anywhere: the user may hold an annotation on something there that they
    /// could not view before, such as a share's notification on an item since unshared.
    fn concerns_subtree(
        &self,
        changed: ObjectId,
        path: &[ObjectId],
        roots: &BTreeMap<ObjectId, Vec<ObjectId>>,
    ) -> bool {
        self.has_own()
            || self.scopes.iter().filter_map(|s| s.root()).any(|root| {
                root == changed
                    || path.contains(&root)
                    || roots.get(&root).is_none_or(|p| p.contains(&changed))
            })
            || self
                .known
                .iter()
                .any(|(id, known)| *id == changed || known.contains(&changed))
    }

    /// The event to deliver, if the user can view its object and it is, or was, in a scope.
    /// `own` is what of the batch's objects is in the own scope now.
    fn deliverable(&mut self, event: FeedEvent, own: &BTreeSet<ObjectId>) -> Option<Event> {
        let object = event.object?;
        let in_scope = self.in_scope(object.id, &object.path) || own.contains(&object.id);
        let held = self.known.contains_key(&object.id) || self.left.remove(&object.id).is_some();
        if !in_scope && !held {
            return None;
        }
        if in_scope {
            self.known.insert(object.id, object.path.clone());
        } else {
            self.known.remove(&object.id);
        }
        Some(Event {
            seq: event.seq,
            kind: event.kind,
            actor: event.actor,
            object,
            annotation: event.annotation,
        })
    }

    /// Works out what the user can view in the scopes now, and tells the client what it has
    /// gained and lost since it was last told. With `within`, only those objects and what is
    /// below them, which is all that changes reaching only them can have changed (decision
    /// 0166): what the client holds elsewhere stays as it is.
    async fn recompute(
        &mut self,
        reader: &mut Reader,
        seq: u64,
        within: Option<&[ObjectId]>,
        out: &mut Vec<Delivery>,
    ) -> Result<()> {
        let scopes = self.scopes();
        // What the client holds there, by where it was last seen: it may have moved since, so
        // each is looked for by its id as well as below the changed objects.
        let held: Option<Vec<ObjectId>> = within.map(|roots| {
            self.known
                .iter()
                .filter(|(id, path)| roots.contains(id) || path.iter().any(|p| roots.contains(p)))
                .map(|(id, _)| *id)
                .collect()
        });
        let region: Option<Vec<ObjectId>> = within.zip(held.as_ref()).map(|(roots, held)| {
            let mut all: BTreeSet<ObjectId> = roots.iter().copied().collect();
            all.extend(held.iter().copied());
            all.into_iter().collect()
        });
        // What the client may hold, having read back past a window, and of that, what a
        // snapshot would send it (decision 0054). It is told it lost anything it may hold; it
        // fetches only what a snapshot would send, and reads the rest back when it needs it.
        let (viewable, snapshot) = match &region {
            Some(region) => (
                reader.viewable_within(&scopes, region).await?,
                reader.visible_within(&scopes, region).await?,
            ),
            None => (
                reader.viewable_in(&scopes).await?,
                reader.visible(&scopes).await?,
            ),
        };
        let visible: BTreeMap<ObjectId, Vec<ObjectId>> = paths(&viewable).collect();
        let windowed: BTreeSet<ObjectId> = snapshot.iter().map(|o| o.id).collect();
        let gone: Vec<ObjectId> = match &held {
            Some(held) => held
                .iter()
                .filter(|id| !visible.contains_key(id))
                .copied()
                .collect(),
            None => self
                .known
                .keys()
                .filter(|id| !visible.contains_key(id))
                .copied()
                .collect(),
        };
        // Of those, the ones still viewable have only moved out of the scopes.
        let moved = reader.viewable(&gone).await?;
        let lost: Vec<ObjectId> = gone.into_iter().filter(|id| !moved.contains(id)).collect();
        for id in moved {
            self.left.insert(id, reader.head());
        }
        let gained: Vec<ObjectId> = visible
            .keys()
            .filter(|id| !self.known.contains_key(id) && windowed.contains(id))
            .copied()
            .collect();
        match held {
            Some(held) => {
                for id in held {
                    self.known.remove(&id);
                }
                self.known.extend(visible);
            }
            None => self.known = visible,
        }
        if !gained.is_empty() || !lost.is_empty() {
            out.push(Delivery::AccessChanged { seq, gained, lost });
        }
        Ok(())
    }

    async fn command(&mut self, command: Control) -> Result<()> {
        // The scopes change, and with them the roots to read again.
        self.roots = None;
        match command {
            Control::Add(scope, reply) => {
                let added = self.add(scope).await;
                let snapshot = match added {
                    Ok(snapshot) => {
                        // The client may have stopped waiting for the answer.
                        let _ = reply.send(Ok(()));
                        snapshot
                    }
                    Err(error) => {
                        let _ = reply.send(Err(error));
                        return Ok(());
                    }
                };
                self.send(snapshot).await
            }
            Control::Remove(scope, reply) => {
                self.scopes.remove(&scope);
                let own = if self.has_own() {
                    let ids: Vec<ObjectId> = self.known.keys().copied().collect();
                    let mut reader = self.store.reader(&self.ctx).await?;
                    let own = reader.held_by_actor(&ids).await?;
                    reader.finish().await?;
                    own
                } else {
                    BTreeSet::new()
                };
                let scopes = self.scopes.clone();
                self.known.retain(|id, path| {
                    own.contains(id) || scopes.iter().any(|s| s.contains(*id, path))
                });
                let _ = reply.send(Ok(()));
                Ok(())
            }
        }
    }

    async fn add(&mut self, scope: Scope) -> Result<Delivery> {
        let mut reader = self.store.reader(&self.ctx).await?;
        require_roots(&mut reader, &[scope]).await?;
        let objects = reader.visible(&[scope]).await?;
        let ids: Vec<ObjectId> = objects.iter().map(|o| o.id).collect();
        let annotations = reader.annotations_on(&ids).await?;
        let viewable = reader.viewable_in(&[scope]).await?;
        let seq = reader.head();
        reader.finish().await?;
        self.scopes.insert(scope);
        self.known.extend(paths(&viewable));
        Ok(Delivery::Resync {
            scope,
            seq,
            objects,
            annotations,
        })
    }
}
