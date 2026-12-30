//! What the desk knows of its places, and what becomes of each.
//!
//! A place is being built, then ready, then taken for a day, then over, and is built again.
//! Each has one task that sees it through ([`Desk::keep`]). What the desk knows is written
//! down beside the place's folders at each step, so that a desk started again goes on: a demo
//! someone is in lasts as long as it was given.

use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::Context as _;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use tokio::net::TcpStream;
use tokio::sync::{Notify, Semaphore, watch};

use crate::making::{self, Org};
use crate::settings::Settings;

/// How long a place's server may take to answer once it is taken.
const PATIENCE: Duration = Duration::from_secs(45);
/// How long a place may take to stop its server.
const STOPPING: Duration = Duration::from_secs(60);
/// How often a demo's size is looked at.
const WEIGH: Duration = Duration::from_secs(30);
/// About how long a place takes to be built, for saying when the next is free.
const BUILDING: time::Duration = time::Duration::minutes(5);

/// What has become of a place.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
enum State {
    /// It is being emptied and built.
    Building,
    /// It waits for a visitor.
    Ready {
        org: Org,
        #[serde(with = "time::serde::rfc3339")]
        built_at: OffsetDateTime,
    },
    /// It is a visitor's.
    Taken {
        org: Org,
        #[serde(with = "time::serde::rfc3339")]
        ends_at: OffsetDateTime,
        /// The SHA-256 of the visitor's token, in hex.
        token: String,
        /// The address it was started from, to count how many one has. It is never written
        /// down.
        #[serde(skip)]
        from: Option<IpAddr>,
    },
    /// Its demo has ended, and its server is to stop.
    Over,
}

struct Place {
    n: u16,
    state: Mutex<State>,
    /// What the place's task waits on: its state was changed by a visitor.
    changed: Notify,
    /// Whether its port is passed on.
    open: watch::Sender<bool>,
}

/// A visitor's demo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Demo {
    /// The org's address, with its port.
    pub address: String,
    /// What it is joined with.
    pub org: Org,
    /// When it ends.
    pub ends_at: OffsetDateTime,
}

/// Why nobody can be given a demo now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unavailable {
    /// Every place is taken or kept; when the next is likely to be free.
    Full(OffsetDateTime),
    /// This address has as many as it may.
    Enough,
    /// The place did not start. It is built again.
    Failed,
}

/// The desk: its settings and its places.
pub struct Desk {
    settings: Settings,
    /// Where the certificate's chain and key are.
    certificate: (PathBuf, PathBuf),
    places: Vec<Place>,
    /// One place is built at a time: it is the heaviest thing the desk does.
    building: Semaphore,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn hashed(token: &str) -> String {
    digest(&SHA256, token.as_bytes())
        .as_ref()
        .iter()
        .fold(String::new(), |hex, byte| hex + &format!("{byte:02x}"))
}

/// The time until `at`; none once it has passed.
fn until(at: OffsetDateTime) -> Duration {
    Duration::try_from(at - OffsetDateTime::now_utc()).unwrap_or_default()
}

impl Desk {
    /// The desk, with what it knew of its places when it last ran.
    ///
    /// # Errors
    /// If the places' folders cannot be used.
    pub fn open(settings: Settings, certificate: (PathBuf, PathBuf)) -> anyhow::Result<Arc<Self>> {
        settings.check()?;
        let mut places = Vec::new();
        for n in 1..=settings.places {
            let folder = settings.folder(n);
            // The place's container starts once these are there.
            making::folder(&folder.join("config"))?;
            making::folder(&folder.join("data"))?;
            let state = match std::fs::read(folder.join("state.json")) {
                Ok(kept) => serde_json::from_slice(&kept).unwrap_or_else(|error| {
                    tracing::warn!(place = n, %error, "what was known of a place cannot be read; building it again");
                    State::Over
                }),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => State::Building,
                Err(e) => return Err(e).with_context(|| format!("place {n}")),
            };
            places.push(Place {
                n,
                open: watch::Sender::new(matches!(state, State::Taken { .. })),
                state: Mutex::new(state),
                changed: Notify::new(),
            });
        }
        Ok(Arc::new(Self {
            settings,
            certificate,
            places,
            building: Semaphore::new(1),
        }))
    }

    /// The desk's settings.
    #[must_use]
    pub const fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Each place's number, and whether its port is passed on.
    pub fn ports(&self) -> impl Iterator<Item = (u16, watch::Receiver<bool>)> + '_ {
        self.places.iter().map(|p| (p.n, p.open.subscribe()))
    }

    /// Writes down what becomes of `place`, and does it.
    fn set(&self, place: &Place, state: State) {
        let mut held = lock(&place.state);
        self.change(place, &mut held, state);
    }

    fn change(&self, place: &Place, held: &mut State, state: State) {
        let path = self.settings.folder(place.n).join("state.json");
        // A desk that could not write it down still serves; started again, it builds anew.
        if let Err(error) = serde_json::to_vec(&state)
            .map_err(anyhow::Error::from)
            .and_then(|json| making::write(&path, &json))
        {
            tracing::error!(place = place.n, error = %format!("{error:#}"), "what became of a place could not be kept");
        }
        place
            .open
            .send_replace(matches!(state, State::Taken { .. }));
        *held = state;
    }

    /// Sees every place through, for as long as the desk runs.
    pub fn start(self: &Arc<Self>) -> Vec<tokio::task::JoinHandle<()>> {
        (0..self.places.len())
            .map(|i| {
                let desk = Arc::clone(self);
                tokio::spawn(async move {
                    if let Some(place) = desk.places.get(i) {
                        desk.keep(place).await;
                    }
                })
            })
            .collect()
    }

    async fn keep(&self, place: &Place) {
        let mut failures = 0u32;
        loop {
            let state = lock(&place.state).clone();
            match state {
                State::Building => {
                    let Ok(turn) = self.building.acquire().await else {
                        return;
                    };
                    let began = std::time::Instant::now();
                    let made = making::make(&self.settings, place.n).await;
                    drop(turn);
                    match made {
                        Ok(org) => {
                            failures = 0;
                            tracing::info!(place = place.n, took = ?began.elapsed(), "a place is ready");
                            let built_at = OffsetDateTime::now_utc();
                            self.set(place, State::Ready { org, built_at });
                        }
                        Err(error) => {
                            let wait = Duration::from_secs(30 << failures.min(6));
                            failures += 1;
                            tracing::error!(place = place.n, error = %format!("{error:#}"), ?wait, "a place could not be built");
                            tokio::time::sleep(wait).await;
                        }
                    }
                }
                State::Ready { built_at, .. } => {
                    let rebuild_at =
                        built_at + time::Duration::minutes(self.settings.fresh_minutes.into());
                    tokio::select! {
                        () = place.changed.notified() => {}
                        () = tokio::time::sleep(until(rebuild_at)) => {
                            let mut held = lock(&place.state);
                            if matches!(*held, State::Ready { .. }) {
                                self.change(place, &mut held, State::Building);
                            }
                        }
                    }
                }
                State::Taken { ends_at, .. } => {
                    tokio::select! {
                        () = place.changed.notified() => {}
                        () = tokio::time::sleep(until(ends_at).min(WEIGH)) => {}
                    }
                    if until(ends_at).is_zero() || self.too_large(place.n).await {
                        self.set(place, State::Over);
                    }
                }
                State::Over => {
                    self.stop(place.n).await;
                    self.set(place, State::Building);
                }
            }
        }
    }

    /// Whether a demo keeps more than one may.
    async fn too_large(&self, n: u16) -> bool {
        let most = self.settings.limits.megabytes.saturating_mul(1 << 20);
        match making::size(&self.settings, n).await {
            Ok(size) if size > most => {
                tracing::warn!(
                    place = n,
                    size,
                    "a demo keeps more than it may, and is ended"
                );
                true
            }
            Ok(_) => false,
            Err(error) => {
                tracing::warn!(place = n, error = %format!("{error:#}"), "a demo's size could not be read");
                false
            }
        }
    }

    /// Has a place stop its server, and waits until it has.
    async fn stop(&self, n: u16) {
        if let Err(error) = making::close(&self.settings, n) {
            tracing::error!(place = n, error = %format!("{error:#}"), "a demo's server could not be stopped");
        }
        let stopped = async {
            while making::running(&self.settings, n) {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        };
        if tokio::time::timeout(STOPPING, stopped).await.is_err() {
            tracing::error!(place = n, "a place did not say that its server stopped");
        }
    }

    /// How many places wait for a visitor.
    fn ready(&self) -> usize {
        self.places
            .iter()
            .filter(|p| matches!(*lock(&p.state), State::Ready { .. }))
            .count()
    }

    /// Whether a visitor would be given a demo now; or when one is likely to be free.
    ///
    /// # Errors
    /// [`Unavailable::Full`], saying when.
    pub fn free(&self) -> Result<(), Unavailable> {
        let (ready, reserved) = (self.ready(), self.settings.reserved);
        if ready > reserved {
            return Ok(());
        }
        let now = OffsetDateTime::now_utc();
        let mut coming: Vec<OffsetDateTime> = self
            .places
            .iter()
            .filter_map(|p| match &*lock(&p.state) {
                State::Ready { .. } => None,
                State::Taken { ends_at, .. } => Some(*ends_at + BUILDING),
                State::Building | State::Over => Some(now + BUILDING),
            })
            .collect();
        coming.sort_unstable();
        // The kept places are filled first.
        let next = coming.get(reserved - ready).copied();
        Err(Unavailable::Full(next.unwrap_or(now + BUILDING)))
    }

    /// Gives a visitor at `from` a demo, with the token it is asked for again by. `review`
    /// may take a place that is kept, and as many as it likes.
    ///
    /// # Errors
    /// If there is none to give; see [`Unavailable`].
    pub async fn take(&self, from: IpAddr, review: bool) -> Result<(Demo, String), Unavailable> {
        let mut random = [0u8; 32];
        if let Err(error) = getrandom::fill(&mut random) {
            tracing::error!(%error, "no token could be made");
            return Err(Unavailable::Failed);
        }
        let token = URL_SAFE_NO_PAD.encode(random);
        let (place, demo) = self.choose(from, review, &token)?;
        place.changed.notify_one();
        // The visitor is told once the server answers.
        let server = self.settings.server(place.n);
        let answers = async {
            while TcpStream::connect(&server).await.is_err() {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        };
        if tokio::time::timeout(PATIENCE, answers).await.is_err() {
            tracing::error!(place = place.n, "a demo's server did not start");
            self.set(place, State::Over);
            place.changed.notify_one();
            return Err(Unavailable::Failed);
        }
        tracing::info!(place = place.n, review, "a demo began");
        Ok((demo, token))
    }

    /// Takes a ready place, all at once: no two visitors are given the same.
    fn choose(
        &self,
        from: IpAddr,
        review: bool,
        token: &str,
    ) -> Result<(&Place, Demo), Unavailable> {
        // Every place's state is held, in order, while one is chosen.
        let mut held: Vec<_> = self.places.iter().map(|p| (p, lock(&p.state))).collect();
        let ready = held
            .iter()
            .filter(|(_, state)| matches!(**state, State::Ready { .. }))
            .count();
        let already = held
            .iter()
            .filter(
                |(_, state)| matches!(&**state, State::Taken { from: Some(by), .. } if *by == from),
            )
            .count();
        if !review && already >= self.settings.limits.at_once {
            return Err(Unavailable::Enough);
        }
        if ready == 0 || (!review && ready <= self.settings.reserved) {
            drop(held);
            return Err(match self.free() {
                Err(full) => full,
                // A review key finds none where a visitor would find one only if one has
                // just become ready.
                Ok(()) => Unavailable::Failed,
            });
        }
        // The one that has waited longest, whose history is the oldest.
        let oldest = held
            .iter_mut()
            .filter_map(|(place, state)| match &**state {
                State::Ready { org, built_at } => Some((*built_at, *place, org.clone(), state)),
                _ => None,
            })
            .min_by_key(|(built_at, ..)| *built_at);
        let Some((_, place, org, state)) = oldest else {
            return Err(Unavailable::Failed);
        };
        let ends_at =
            OffsetDateTime::now_utc() + time::Duration::minutes(self.settings.minutes.into());
        // To the second, as the app shows it and the server is told it.
        let ends_at = ends_at.replace_nanosecond(0).unwrap_or(ends_at);
        let (chain, key) = &self.certificate;
        if let Err(error) = making::open(&self.settings, place.n, ends_at, (chain, key)) {
            tracing::error!(place = place.n, error = %format!("{error:#}"), "a demo could not be opened");
            return Err(Unavailable::Failed);
        }
        let demo = self.demo(place, &org, ends_at);
        let theirs = State::Taken {
            org,
            ends_at,
            token: hashed(token),
            from: (!review).then_some(from),
        };
        self.change(place, state, theirs);
        Ok((place, demo))
    }

    fn demo(&self, place: &Place, org: &Org, ends_at: OffsetDateTime) -> Demo {
        Demo {
            address: format!("{}:{}", self.settings.host, self.settings.port(place.n)),
            org: org.clone(),
            ends_at,
        }
    }

    /// The demo `token` was given with, while it lasts.
    #[must_use]
    pub fn mine(&self, token: &str) -> Option<Demo> {
        let wanted = hashed(token);
        self.places
            .iter()
            .find_map(|place| match &*lock(&place.state) {
                State::Taken {
                    org,
                    ends_at,
                    token,
                    ..
                } if *token == wanted && !until(*ends_at).is_zero() => {
                    Some(self.demo(place, org, *ends_at))
                }
                _ => None,
            })
    }

    /// Ends the demo `token` was given with. Returns whether there was one.
    #[must_use]
    pub fn end(&self, token: &str) -> bool {
        let wanted = hashed(token);
        for place in &self.places {
            let mut held = lock(&place.state);
            if matches!(&*held, State::Taken { token, .. } if *token == wanted) {
                self.change(place, &mut held, State::Over);
                place.changed.notify_one();
                tracing::info!(place = place.n, "a visitor ended their demo");
                return true;
            }
        }
        false
    }
}
