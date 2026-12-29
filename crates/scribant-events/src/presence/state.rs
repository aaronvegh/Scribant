//! Presence as pure state (decision 0032): who is online, who is typing where, and what each
//! watcher has been shown. It decides nothing about access itself; it is told, for each user
//! online, which watched containers they can view and post in, and shows each watcher only
//! what follows from that. Time is passed in, so the property tests drive it directly.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use scribant_model::{ObjectId, PrincipalId};

/// How often a user may say they are typing in one conversation (spec 5.8).
pub const TYPING_EVERY: Duration = Duration::from_secs(3);

/// How long a typing signal lasts unless it is renewed or withdrawn. Two signals' worth, so a
/// client renewing every [`TYPING_EVERY`] never flickers.
pub const TYPING_LASTS: Duration = Duration::from_secs(6);

/// The most containers one session may watch at once.
pub const MAX_WATCHES: usize = 256;

/// How often a session may move its cursor in one document (decision 0108): enough for the
/// others to follow it smoothly.
pub const CURSOR_EVERY: Duration = Duration::from_millis(50);

/// One session, as presence knows it.
pub(crate) type Key = u64;

/// Someone online in a container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Online {
    /// The user.
    pub user: PrincipalId,
    /// Whether any of their sessions is in use, rather than idle.
    pub active: bool,
}

/// Where someone's cursor is in a document: Yjs relative positions, which name items, never
/// words (decision 0108). The selection runs from `anchor` to `head`; they are the same for a
/// caret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    /// Where the selection starts.
    pub anchor: Vec<u8>,
    /// Where it ends, and the caret is.
    pub head: Vec<u8>,
}

/// Someone's cursor, as a watcher is shown it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    /// Whose.
    pub user: PrincipalId,
    /// Where.
    pub cursor: Cursor,
}

/// What a watcher is shown of one container.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shown {
    /// Everyone online who can view it, in id order.
    pub online: Vec<Online>,
    /// Everyone typing in it, in id order.
    pub typing: Vec<PrincipalId>,
    /// In a document, everyone's cursor but the watching session's own, in the order of their
    /// users' ids. Someone with the document open on two devices has two.
    pub cursors: Vec<Placed>,
}

/// A change for one watcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    /// The container's presence is now `shown`.
    Changed {
        /// The container.
        container: ObjectId,
        /// What the watcher may see of it.
        shown: Shown,
    },
    /// The watch has ended: the watcher can no longer view the container, or it is gone.
    Ended {
        /// The container.
        container: ObjectId,
    },
}

/// Why a typing signal was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TypingRefused {
    /// The session does not watch the container.
    NotWatched,
    /// The user may not post in it.
    NotAllowed,
}

struct Session {
    user: PrincipalId,
    active: bool,
    /// Each watched container, with what was last shown of it (none yet at first).
    watches: BTreeMap<ObjectId, Option<Shown>>,
}

struct Typing {
    session: Key,
    until: Instant,
}

struct Held {
    user: PrincipalId,
    cursor: Cursor,
    at: Instant,
}

/// Presence for one org.
#[derive(Default)]
pub(crate) struct State {
    sessions: BTreeMap<Key, Session>,
    /// For each user with a session: of the containers watched in the org, those they can
    /// view, each with whether they may post in it.
    rooms: BTreeMap<PrincipalId, BTreeMap<ObjectId, bool>>,
    typing: BTreeMap<(ObjectId, PrincipalId), Typing>,
    /// When each user last started typing in each container, for the rate limit. Each entry
    /// goes once it is [`TYPING_EVERY`] old, when the typing it started has lapsed.
    signalled: BTreeMap<(PrincipalId, ObjectId), Instant>,
    /// Each session's cursor in each document it watches.
    cursors: BTreeMap<(ObjectId, Key), Held>,
}

impl State {
    /// A session comes online.
    pub(crate) fn join(&mut self, key: Key, user: PrincipalId) {
        self.sessions.insert(
            key,
            Session {
                user,
                active: true,
                watches: BTreeMap::new(),
            },
        );
    }

    /// A session goes: what it was typing goes with it.
    pub(crate) fn leave(&mut self, key: Key) {
        let Some(session) = self.sessions.remove(&key) else {
            return;
        };
        self.typing.retain(|_, t| t.session != key);
        self.cursors.retain(|(_, k), _| *k != key);
        // The rate limit outlasts the session, so leaving and joining again does not lift it.
        if !self.sessions.values().any(|s| s.user == session.user) {
            self.rooms.remove(&session.user);
        }
    }

    pub(crate) fn set_active(&mut self, key: Key, active: bool) {
        if let Some(session) = self.sessions.get_mut(&key) {
            session.active = active;
        }
    }

    /// The user of a session.
    pub(crate) fn user(&self, key: Key) -> Option<PrincipalId> {
        self.sessions.get(&key).map(|s| s.user)
    }

    /// Whether a session of `user`'s is online and not idle.
    pub(crate) fn in_use(&self, user: PrincipalId) -> bool {
        self.sessions.values().any(|s| s.user == user && s.active)
    }

    /// Every user online.
    pub(crate) fn users(&self) -> BTreeSet<PrincipalId> {
        self.sessions.values().map(|s| s.user).collect()
    }

    /// Every container some session watches.
    pub(crate) fn watched(&self) -> BTreeSet<ObjectId> {
        self.sessions
            .values()
            .flat_map(|s| s.watches.keys().copied())
            .collect()
    }

    /// How many containers a session watches.
    pub(crate) fn watches(&self, key: Key) -> usize {
        self.sessions.get(&key).map_or(0, |s| s.watches.len())
    }

    /// Whether a session watches a container.
    pub(crate) fn watching(&self, key: Key, container: ObjectId) -> bool {
        self.sessions
            .get(&key)
            .is_some_and(|s| s.watches.contains_key(&container))
    }

    /// Replaces what `user` can do in each of `containers`: `rooms` holds those they can view,
    /// with whether they may post. Containers not in `containers` are left as they were.
    pub(crate) fn set_rooms(
        &mut self,
        user: PrincipalId,
        containers: &BTreeSet<ObjectId>,
        rooms: &BTreeMap<ObjectId, bool>,
    ) {
        if !self.sessions.values().any(|s| s.user == user) {
            return;
        }
        let entry = self.rooms.entry(user).or_default();
        for container in containers {
            match rooms.get(container) {
                Some(post) => entry.insert(*container, *post),
                None => entry.remove(container),
            };
        }
        // Someone who may no longer post there is no longer typing there.
        let allowed = self.rooms.get(&user);
        self.typing
            .retain(|(c, u), _| *u != user || allowed.and_then(|r| r.get(c)) == Some(&true));
    }

    /// Whether `user` can view `container`, as presence was last told.
    pub(crate) fn can_view(&self, user: PrincipalId, container: ObjectId) -> bool {
        self.rooms
            .get(&user)
            .is_some_and(|r| r.contains_key(&container))
    }

    /// Starts a watch. The caller has made sure the session's user can view the container.
    pub(crate) fn watch(&mut self, key: Key, container: ObjectId) {
        if let Some(session) = self.sessions.get_mut(&key) {
            session.watches.entry(container).or_insert(None);
        }
    }

    pub(crate) fn unwatch(&mut self, key: Key, container: ObjectId) {
        if let Some(session) = self.sessions.get_mut(&key) {
            session.watches.remove(&container);
        }
        self.typing
            .retain(|(c, _), t| !(t.session == key && *c == container));
        self.cursors.remove(&(container, key));
        self.forget_unwatched();
    }

    /// A session places its cursor in a watched document, or takes it away. Returns whether it
    /// was taken: a move within [`CURSOR_EVERY`] of the last is not.
    pub(crate) fn cursor(
        &mut self,
        key: Key,
        document: ObjectId,
        cursor: Option<Cursor>,
        now: Instant,
    ) -> Result<bool, TypingRefused> {
        let Some(session) = self.sessions.get(&key) else {
            return Err(TypingRefused::NotWatched);
        };
        if !session.watches.contains_key(&document) {
            return Err(TypingRefused::NotWatched);
        }
        let user = session.user;
        let Some(cursor) = cursor else {
            return Ok(self.cursors.remove(&(document, key)).is_some());
        };
        if let Some(held) = self.cursors.get(&(document, key))
            && now.saturating_duration_since(held.at) < CURSOR_EVERY
        {
            return Ok(false);
        }
        self.cursors.insert(
            (document, key),
            Held {
                user,
                cursor,
                at: now,
            },
        );
        Ok(true)
    }

    /// Drops what is known of containers nobody watches any more.
    fn forget_unwatched(&mut self) {
        let watched = self.watched();
        for rooms in self.rooms.values_mut() {
            rooms.retain(|c, _| watched.contains(c));
        }
    }

    /// A session says its user is typing in `container`, or has stopped. Returns whether the
    /// signal was taken: one starting to type again within [`TYPING_EVERY`] is not.
    pub(crate) fn typing(
        &mut self,
        key: Key,
        container: ObjectId,
        typing: bool,
        now: Instant,
    ) -> Result<bool, TypingRefused> {
        let Some(session) = self.sessions.get(&key) else {
            return Err(TypingRefused::NotWatched);
        };
        if !session.watches.contains_key(&container) {
            return Err(TypingRefused::NotWatched);
        }
        let user = session.user;
        if !typing {
            // Whether it stopped anything: one that had lapsed already did not.
            return Ok(self
                .typing
                .remove(&(container, user))
                .is_some_and(|t| t.until > now));
        }
        if self.rooms.get(&user).and_then(|r| r.get(&container)) != Some(&true) {
            return Err(TypingRefused::NotAllowed);
        }
        if let Some(last) = self.signalled.get(&(user, container))
            && now.saturating_duration_since(*last) < TYPING_EVERY
        {
            return Ok(false);
        }
        self.signalled.insert((user, container), now);
        self.typing.insert(
            (container, user),
            Typing {
                session: key,
                until: now + TYPING_LASTS,
            },
        );
        Ok(true)
    }

    /// Forgets typing signals that have lapsed by `now`.
    pub(crate) fn expire(&mut self, now: Instant) {
        self.typing.retain(|_, t| t.until > now);
        self.signalled
            .retain(|_, at| now.saturating_duration_since(*at) < TYPING_EVERY);
    }

    /// When the next typing signal lapses.
    pub(crate) fn next_lapse(&self) -> Option<Instant> {
        self.typing.values().map(|t| t.until).min()
    }

    /// What anyone watching `container` sees of it at `now`.
    fn shown(&self, container: ObjectId, now: Instant) -> Shown {
        let mut online: BTreeMap<PrincipalId, bool> = BTreeMap::new();
        for session in self.sessions.values() {
            if self.can_view(session.user, container) {
                *online.entry(session.user).or_default() |= session.active;
            }
        }
        let typing = self
            .typing
            .iter()
            .filter(|((c, _), t)| *c == container && t.until > now)
            .map(|((_, user), _)| *user)
            .filter(|user| self.rooms.get(user).and_then(|r| r.get(&container)) == Some(&true))
            .collect();
        let mut cursors: Vec<Placed> = self
            .cursors
            .range((container, Key::MIN)..=(container, Key::MAX))
            .filter(|(_, held)| self.can_view(held.user, container))
            .map(|(_, held)| Placed {
                user: held.user,
                cursor: held.cursor.clone(),
            })
            .collect();
        cursors.sort_by_key(|p| p.user);
        Shown {
            online: online
                .into_iter()
                .map(|(user, active)| Online { user, active })
                .collect(),
            typing,
            cursors,
        }
    }

    /// What has changed for each watcher since it was last told: a watch whose user can no
    /// longer view its container ends, and every other one hears its container's presence
    /// when that differs from what it was last shown.
    pub(crate) fn updates(&mut self, now: Instant) -> Vec<(Key, Update)> {
        let mut out = Vec::new();
        let mut cache: BTreeMap<ObjectId, Shown> = BTreeMap::new();
        let keys: Vec<Key> = self.sessions.keys().copied().collect();
        for key in keys {
            let Some(session) = self.sessions.get(&key) else {
                continue;
            };
            let user = session.user;
            let containers: Vec<ObjectId> = session.watches.keys().copied().collect();
            for container in containers {
                if !self.can_view(user, container) {
                    if let Some(session) = self.sessions.get_mut(&key) {
                        session.watches.remove(&container);
                    }
                    self.typing
                        .retain(|(c, _), t| !(t.session == key && *c == container));
                    self.cursors.remove(&(container, key));
                    out.push((key, Update::Ended { container }));
                    continue;
                }
                let mut shown = cache
                    .entry(container)
                    .or_insert_with(|| self.shown(container, now))
                    .clone();
                // Not the watcher's own cursor: their editor shows it already.
                if let Some(own) = self.cursors.get(&(container, key))
                    && let Some(i) = shown
                        .cursors
                        .iter()
                        .position(|p| p.user == own.user && p.cursor == own.cursor)
                {
                    shown.cursors.remove(i);
                }
                if let Some(session) = self.sessions.get_mut(&key)
                    && let Some(last) = session.watches.get_mut(&container)
                    && last.as_ref() != Some(&shown)
                {
                    *last = Some(shown.clone());
                    out.push((key, Update::Changed { container, shown }));
                }
            }
        }
        // A watch that ended may have taken typing with it; those who still watch hear so on
        // the next pass, which the caller makes after any change.
        if out.iter().any(|(_, u)| matches!(u, Update::Ended { .. })) {
            self.forget_unwatched();
            out.extend(self.updates(now));
        }
        out
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
