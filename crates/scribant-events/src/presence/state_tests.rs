//! Presence against a reference model (decision 0032): whatever happens, a watcher is shown a
//! container only while they can view it, sees online only people who can view it too, and
//! sees typing only from people who may post there, within the rate limit and until it lapses,
//! and sees the cursors of everyone else who has it open (decision 0108).
//!
//! The model keeps a plain list of what has happened and works out what each watcher should
//! see from scratch after every step; the state under test works incrementally and tells each
//! watcher only what changed. After every step, what each watcher has been told must equal
//! what the model says they should see.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "tests"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use proptest::prelude::*;
use uuid::Uuid;

use super::*;

const USERS: u8 = 3;
const CONTAINERS: u8 = 3;

fn user(n: u8) -> PrincipalId {
    PrincipalId::from_uuid(Uuid::from_u128(0x100 + u128::from(n)))
}

fn container(n: u8) -> ObjectId {
    ObjectId::from_uuid(Uuid::from_u128(0x200 + u128::from(n)))
}

#[derive(Debug, Clone)]
enum Op {
    Join(u8),
    /// The nth session still open, modulo how many there are.
    Leave(usize),
    Active(usize, bool),
    Watch(usize, u8),
    Unwatch(usize, u8),
    Typing(usize, u8, bool),
    /// Places a session's cursor at a position, or takes it away.
    Cursor(usize, u8, Option<u8>),
    Wait(u64),
    /// Sets what a user may do in a container: nothing, view, or view and post.
    Access(u8, u8, u8),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        1 => (0..USERS).prop_map(Op::Join),
        1 => any::<usize>().prop_map(Op::Leave),
        1 => (any::<usize>(), any::<bool>()).prop_map(|(s, a)| Op::Active(s, a)),
        3 => (any::<usize>(), 0..CONTAINERS).prop_map(|(s, c)| Op::Watch(s, c)),
        1 => (any::<usize>(), 0..CONTAINERS).prop_map(|(s, c)| Op::Unwatch(s, c)),
        3 => (any::<usize>(), 0..CONTAINERS, any::<bool>()).prop_map(|(s, c, t)| Op::Typing(s, c, t)),
        3 => (any::<usize>(), 0..CONTAINERS, proptest::option::of(0..4_u8)).prop_map(|(s, c, p)| Op::Cursor(s, c, p)),
        2 => (0..8_000_u64).prop_map(Op::Wait),
        1 => (0..100_u64).prop_map(Op::Wait),
        3 => (0..USERS, 0..CONTAINERS, 0..3_u8).prop_map(|(u, c, a)| Op::Access(u, c, a)),
    ]
}

/// What has happened, kept plainly.
struct Model {
    /// Open sessions: key, user, active, watched containers.
    sessions: Vec<(Key, PrincipalId, bool, BTreeSet<ObjectId>)>,
    /// (user, container) → 0 nothing, 1 view, 2 view and post.
    access: BTreeMap<(PrincipalId, ObjectId), u8>,
    /// Typing taken: (container, user) → (session, until).
    typing: BTreeMap<(ObjectId, PrincipalId), (Key, Instant)>,
    /// When each user last started typing in each container.
    signalled: BTreeMap<(PrincipalId, ObjectId), Instant>,
    /// Cursors taken: (container, session) → (user, position, when).
    cursors: BTreeMap<(ObjectId, Key), (PrincipalId, u8, Instant)>,
}

impl Model {
    fn view(&self, u: PrincipalId, c: ObjectId) -> bool {
        self.access.get(&(u, c)).copied().unwrap_or(0) >= 1
    }

    fn post(&self, u: PrincipalId, c: ObjectId) -> bool {
        self.access.get(&(u, c)).copied().unwrap_or(0) >= 2
    }

    fn expected(&self, c: ObjectId, watcher: Key, now: Instant) -> Shown {
        let mut online: BTreeMap<PrincipalId, bool> = BTreeMap::new();
        for (_, u, active, _) in &self.sessions {
            if self.view(*u, c) {
                *online.entry(*u).or_default() |= *active;
            }
        }
        let typing = self
            .typing
            .iter()
            .filter(|((tc, u), (session, until))| {
                *tc == c
                    && *until > now
                    && self.post(*u, c)
                    && self
                        .sessions
                        .iter()
                        .any(|(k, _, _, w)| k == session && w.contains(&c))
            })
            .map(|((_, u), _)| *u)
            .collect();
        let mut cursors: Vec<(PrincipalId, Key, u8)> = self
            .cursors
            .iter()
            .filter(|((cc, k), (u, _, _))| *cc == c && *k != watcher && self.view(*u, c))
            .map(|((_, k), (u, p, _))| (*u, *k, *p))
            .collect();
        cursors.sort_unstable();
        Shown {
            online: online
                .into_iter()
                .map(|(user, active)| Online { user, active })
                .collect(),
            typing,
            cursors: cursors
                .into_iter()
                .map(|(user, _, p)| Placed {
                    user,
                    cursor: at(p),
                })
                .collect(),
        }
    }
}

fn at(position: u8) -> Cursor {
    Cursor {
        anchor: vec![position],
        head: vec![position],
    }
}

/// Tells the state what it would learn from the store, as the org's task does.
fn tell(state: &mut State, model: &Model, users: &[PrincipalId], containers: &BTreeSet<ObjectId>) {
    for u in users {
        let rooms: BTreeMap<ObjectId, bool> = containers
            .iter()
            .filter(|c| model.view(*u, **c))
            .map(|c| (*c, model.post(*u, *c)))
            .collect();
        state.set_rooms(*u, containers, &rooms);
    }
}

fn run(ops: Vec<Op>) {
    let start = Instant::now();
    let mut now = start;
    let mut state = State::default();
    let mut model = Model {
        sessions: Vec::new(),
        access: BTreeMap::new(),
        typing: BTreeMap::new(),
        signalled: BTreeMap::new(),
        cursors: BTreeMap::new(),
    };
    // What each watcher has been told of each container.
    let mut told: BTreeMap<(Key, ObjectId), Shown> = BTreeMap::new();
    let mut next_key: Key = 1;
    for op in ops {
        let pick = |i: usize, model: &Model| {
            (!model.sessions.is_empty()).then(|| i % model.sessions.len())
        };
        match op {
            Op::Join(u) => {
                let key = next_key;
                next_key += 1;
                state.join(key, user(u));
                model.sessions.push((key, user(u), true, BTreeSet::new()));
                let watched = state.watched();
                tell(&mut state, &model, &[user(u)], &watched);
            }
            Op::Leave(i) => {
                if let Some(i) = pick(i, &model) {
                    let (key, ..) = model.sessions.remove(i);
                    state.leave(key);
                    model.typing.retain(|_, (s, _)| *s != key);
                    model.cursors.retain(|(_, k), _| *k != key);
                    told.retain(|(k, _), _| *k != key);
                }
            }
            Op::Active(i, active) => {
                if let Some(i) = pick(i, &model) {
                    model.sessions[i].2 = active;
                    state.set_active(model.sessions[i].0, active);
                }
            }
            Op::Watch(i, c) => {
                if let Some(i) = pick(i, &model) {
                    let (key, u, ..) = model.sessions[i];
                    // The org's task refuses a container the user cannot view.
                    if model.view(u, container(c)) && state.watches(key) < MAX_WATCHES {
                        let newly = !state.watched().contains(&container(c));
                        state.watch(key, container(c));
                        model.sessions[i].3.insert(container(c));
                        let users: Vec<PrincipalId> = if newly {
                            state.users().into_iter().collect()
                        } else {
                            vec![u]
                        };
                        tell(&mut state, &model, &users, &BTreeSet::from([container(c)]));
                    }
                }
            }
            Op::Unwatch(i, c) => {
                if let Some(i) = pick(i, &model) {
                    let key = model.sessions[i].0;
                    state.unwatch(key, container(c));
                    model.sessions[i].3.remove(&container(c));
                    model
                        .typing
                        .retain(|(tc, _), (s, _)| !(*s == key && *tc == container(c)));
                    model.cursors.remove(&(container(c), key));
                    told.remove(&(key, container(c)));
                }
            }
            Op::Typing(i, c, typing) => {
                if let Some(i) = pick(i, &model) {
                    let (key, u, _, ref watches) = model.sessions[i];
                    let c = container(c);
                    let answer = state.typing(key, c, typing, now);
                    let expected = if !watches.contains(&c) {
                        Err(TypingRefused::NotWatched)
                    } else if !typing {
                        Ok(model
                            .typing
                            .remove(&(c, u))
                            .is_some_and(|(_, until)| until > now))
                    } else if !model.post(u, c) {
                        Err(TypingRefused::NotAllowed)
                    } else if model
                        .signalled
                        .get(&(u, c))
                        .is_some_and(|at| now.duration_since(*at) < TYPING_EVERY)
                    {
                        Ok(false)
                    } else {
                        model.signalled.insert((u, c), now);
                        model.typing.insert((c, u), (key, now + TYPING_LASTS));
                        Ok(true)
                    };
                    assert_eq!(answer, expected, "typing by {u:?} in {c:?}");
                }
            }
            Op::Cursor(i, c, position) => {
                if let Some(i) = pick(i, &model) {
                    let (key, u, _, ref watches) = model.sessions[i];
                    let c = container(c);
                    let answer = state.cursor(key, c, position.map(at), now);
                    let expected =
                        if !watches.contains(&c) {
                            Err(TypingRefused::NotWatched)
                        } else if let Some(p) = position {
                            if model.cursors.get(&(c, key)).is_some_and(|(_, _, when)| {
                                now.duration_since(*when) < CURSOR_EVERY
                            }) {
                                Ok(false)
                            } else {
                                model.cursors.insert((c, key), (u, p, now));
                                Ok(true)
                            }
                        } else {
                            Ok(model.cursors.remove(&(c, key)).is_some())
                        };
                    assert_eq!(answer, expected, "a cursor from {u:?} in {c:?}");
                }
            }
            Op::Wait(ms) => {
                now += Duration::from_millis(ms);
                state.expire(now);
            }
            Op::Access(u, c, a) => {
                model.access.insert((user(u), container(c)), a);
                if a < 2 {
                    model.typing.remove(&(container(c), user(u)));
                }
                // The org's task works everyone's access out again.
                let users: Vec<PrincipalId> = state.users().into_iter().collect();
                let watched = state.watched();
                tell(&mut state, &model, &users, &watched);
            }
        }
        // Watches whose user can no longer view their container end.
        let mut ending = BTreeSet::new();
        for (key, u, _, watches) in &mut model.sessions {
            let lost: Vec<ObjectId> = watches
                .iter()
                .filter(|c| model.access.get(&(*u, **c)).is_none_or(|a| *a < 1))
                .copied()
                .collect();
            for c in lost {
                watches.remove(&c);
                ending.insert((*key, c));
            }
        }
        for (key, c) in &ending {
            model
                .typing
                .retain(|(tc, _), (s, _)| !(s == key && tc == c));
            model.cursors.remove(&(*c, *key));
        }
        let mut ended = BTreeSet::new();
        for (key, update) in state.updates(now) {
            match update {
                Update::Changed {
                    container: c,
                    shown,
                } => {
                    let watcher = model
                        .sessions
                        .iter()
                        .find(|(k, ..)| *k == key)
                        .expect("an update for an open session");
                    assert!(
                        model.view(watcher.1, c),
                        "presence reached someone who cannot view the container"
                    );
                    for online in &shown.online {
                        assert!(model.view(online.user, c), "showed someone without access");
                    }
                    for placed in &shown.cursors {
                        assert!(model.view(placed.user, c), "showed a cursor without access");
                    }
                    for typing in &shown.typing {
                        assert!(
                            model.post(*typing, c),
                            "showed typing from someone who cannot post"
                        );
                    }
                    told.insert((key, c), shown);
                }
                Update::Ended { container: c } => {
                    ended.insert((key, c));
                    told.remove(&(key, c));
                }
            }
        }
        assert_eq!(ended, ending, "exactly the watches that lost access end");
        // What each watcher has been told is what they should see now.
        for (key, _, _, watches) in &model.sessions {
            for c in watches {
                assert_eq!(
                    told.get(&(*key, *c)),
                    Some(&model.expected(*c, *key, now)),
                    "session {key} watching {c:?}"
                );
            }
        }
        let open: BTreeSet<(Key, ObjectId)> = model
            .sessions
            .iter()
            .flat_map(|(k, _, _, w)| w.iter().map(move |c| (*k, *c)))
            .collect();
        assert!(
            told.keys().all(|k| open.contains(k)),
            "told only open watches"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn watchers_see_exactly_what_their_access_allows(ops in proptest::collection::vec(op(), 1..80)) {
        run(ops);
    }
}

#[test]
fn typing_is_rate_limited_and_lapses() {
    let now = Instant::now();
    let mut state = State::default();
    state.join(1, user(0));
    state.watch(1, container(0));
    state.set_rooms(
        user(0),
        &BTreeSet::from([container(0)]),
        &BTreeMap::from([(container(0), true)]),
    );
    assert_eq!(state.typing(1, container(0), true, now), Ok(true));
    assert_eq!(
        state.typing(1, container(0), true, now + Duration::from_secs(1)),
        Ok(false),
        "within three seconds"
    );
    assert_eq!(
        state.typing(1, container(0), true, now + TYPING_EVERY),
        Ok(true)
    );
    let shown = |state: &mut State, at| {
        state.expire(at);
        state.shown(container(0), at).typing
    };
    assert_eq!(
        shown(
            &mut state,
            (now + TYPING_EVERY + TYPING_LASTS)
                .checked_sub(Duration::from_millis(1))
                .unwrap()
        ),
        vec![user(0)]
    );
    assert!(
        shown(&mut state, now + TYPING_EVERY + TYPING_LASTS).is_empty(),
        "lapsed"
    );
}
