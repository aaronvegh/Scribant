//! Ending revoked devices' sessions at once (spec 5.3, 10.3, decision 0011).
//!
//! Each signed-in connection registers its device here. For each org with sessions on this
//! server, one task follows the org's events through the hub: when an event may have revoked a
//! device or disabled a user, it asks the store which of this server's devices may no longer
//! sign in, and tells their connections. A revocation committed on any node reaches every
//! node, because the hub listens to the database. A session registers with the org's sequence
//! number at its sign-in, so a revocation that commits while it signs in is not missed.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use scribant_events::Hub;
use scribant_model::{DeviceId, OrgId};
use scribant_store::Store;
use tokio::sync::{Notify, watch};

/// How long to wait before asking again after the store fails.
const RETRY_AFTER: Duration = Duration::from_secs(1);

struct Entry {
    id: u64,
    device: DeviceId,
    /// Every event up to here has been taken into account for this session.
    since: u64,
    revoked: watch::Sender<bool>,
}

#[derive(Default)]
struct OrgSessions {
    entries: Vec<Entry>,
    /// Wakes the org's task when a session registers.
    nudge: Arc<Notify>,
    running: bool,
}

#[derive(Default)]
struct Inner {
    orgs: HashMap<OrgId, OrgSessions>,
    next: u64,
}

/// The signed-in sessions on this server, by org.
pub(crate) struct Sessions {
    inner: Arc<Mutex<Inner>>,
    store: Store,
    runtime: tokio::runtime::Handle,
}

/// A session's place in [`Sessions`]. Dropping it removes the session.
pub(crate) struct Registration {
    inner: Arc<Mutex<Inner>>,
    org: OrgId,
    id: u64,
    revoked: watch::Receiver<bool>,
}

impl Registration {
    /// Becomes true when the device may no longer sign in.
    pub(crate) fn revoked(&self) -> watch::Receiver<bool> {
        self.revoked.clone()
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(org) = inner.orgs.get_mut(&self.org) {
            org.entries.retain(|e| e.id != self.id);
            // The org's task notices the empty list and ends.
            org.nudge.notify_one();
        }
    }
}

impl Sessions {
    /// Must be made inside the runtime that the org tasks are to run on.
    pub(crate) fn new(store: Store) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner::default())),
            store,
            runtime: tokio::runtime::Handle::current(),
        }
    }

    /// Registers `device`'s session in `org`, signed in when the org's last event was `since`.
    pub(crate) fn register(
        &self,
        hub: &Hub,
        org: OrgId,
        device: DeviceId,
        since: u64,
    ) -> Registration {
        let (revoked, receiver) = watch::channel(false);
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.next += 1;
        let id = inner.next;
        let sessions = inner.orgs.entry(org).or_default();
        sessions.entries.push(Entry {
            id,
            device,
            since,
            revoked,
        });
        if sessions.running {
            // The task checks the new session at once, in case a revocation came first.
            sessions.nudge.notify_one();
        } else {
            sessions.running = true;
            let nudge = Arc::clone(&sessions.nudge);
            self.runtime.spawn(follow(
                Arc::clone(&self.inner),
                self.store.clone(),
                hub.watch(org),
                nudge,
                org,
            ));
        }
        Registration {
            inner: Arc::clone(&self.inner),
            org,
            id,
            revoked: receiver,
        }
    }
}

/// Follows one org's events while it has sessions here.
async fn follow(
    inner: Arc<Mutex<Inner>>,
    store: Store,
    mut wake: watch::Receiver<u64>,
    nudge: Arc<Notify>,
    org: OrgId,
) {
    loop {
        // What to ask about, or stop if nobody is left.
        let asked: Vec<(u64, DeviceId, u64)> = {
            let mut guard = inner.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(sessions) = guard.orgs.get_mut(&org) else {
                return;
            };
            if sessions.entries.is_empty() {
                guard.orgs.remove(&org);
                return;
            }
            sessions
                .entries
                .iter()
                .filter(|e| !*e.revoked.borrow())
                .map(|e| (e.id, e.device, e.since))
                .collect()
        };
        if let Some(after) = asked.iter().map(|(_, _, since)| *since).min() {
            let devices: Vec<DeviceId> = asked.iter().map(|(_, d, _)| *d).collect();
            match store.revoked_among(org, after, &devices).await {
                Ok(found) => {
                    let mut guard = inner.lock().unwrap_or_else(PoisonError::into_inner);
                    if let Some(sessions) = guard.orgs.get_mut(&org) {
                        for entry in &mut sessions.entries {
                            if !asked.iter().any(|(id, _, _)| *id == entry.id) {
                                continue;
                            }
                            if found.devices.contains(&entry.device) {
                                tracing::info!(%org, device = %entry.device, "ending a revoked device's session");
                                entry.revoked.send_replace(true);
                            } else {
                                entry.since = entry.since.max(found.seq);
                            }
                        }
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, %org, "checking for revoked devices; trying again");
                    tokio::time::sleep(RETRY_AFTER).await;
                    continue;
                }
            }
        }
        tokio::select! {
            changed = wake.changed() => {
                if changed.is_err() {
                    // The hub has gone: the server is stopping.
                    return;
                }
            }
            () = nudge.notified() => {}
        }
    }
}
