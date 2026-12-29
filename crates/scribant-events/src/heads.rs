//! What the hub reads of each org's new events, once for all its subscribers (decision 0168).
//!
//! Every event an org commits used to wake each of its subscribers to open a transaction and
//! read it, at a cost of the people connected times the events. Most events concern few of
//! them: a message in one channel, a mail item to a few people. So the hub reads each event's
//! head once, where it happened and what it may change, and each subscriber decides from that
//! whether to read the events itself or only to move its cursor past them.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

use scribant_model::OrgId;
use scribant_store::{EventHead, Store};
use tokio::sync::watch;

use crate::{Orgs, RELISTEN_AFTER};

/// Heads kept for each org. A subscriber further behind reads the events itself.
const KEPT: usize = 512;

/// Heads read in one go.
const BATCH: u32 = 256;

/// The org's latest events, as far as the hub has read them.
#[derive(Debug, Clone, Default)]
pub(crate) struct Log {
    /// The heads of every event after this one are here, up to `latest`. Before the first
    /// read, nothing is known.
    pub(crate) known_after: Option<u64>,
    /// The last event read.
    pub(crate) latest: u64,
    /// The heads, in order: the events after `known_after`, up to `latest`.
    pub(crate) heads: VecDeque<Arc<EventHead>>,
}

impl Log {
    /// The heads after `cursor`, if the log holds every one of them.
    pub(crate) fn after(&self, cursor: u64) -> Option<impl Iterator<Item = &EventHead>> {
        let known_after = self.known_after?;
        (known_after <= cursor).then(|| {
            self.heads
                .iter()
                .filter(move |h| h.seq > cursor)
                .map(AsRef::as_ref)
        })
    }
}

/// Each org's log, with a task reading it while anyone watches.
#[derive(Default)]
pub(crate) struct Heads(Mutex<HashMap<OrgId, watch::Sender<Arc<Log>>>>);

impl Heads {
    /// Watches `org`'s log, starting the task that reads it if nobody else watches it yet.
    pub(crate) fn watch(
        &self,
        store: &Store,
        orgs: &Orgs,
        org: OrgId,
    ) -> watch::Receiver<Arc<Log>> {
        // The map holds only senders, so a panic elsewhere cannot leave it inconsistent.
        let mut logs = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        logs.retain(|_, sender| sender.receiver_count() > 0);
        if let Some(sender) = logs.get(&org) {
            return sender.subscribe();
        }
        let (sender, receiver) = watch::channel(Arc::new(Log::default()));
        tokio::spawn(read(store.clone(), org, orgs.watch(org), sender.clone()));
        logs.insert(org, sender);
        receiver
    }
}

/// Reads `org`'s new events whenever it commits some, until nobody watches its log.
async fn read(
    store: Store,
    org: OrgId,
    mut commits: watch::Receiver<u64>,
    out: watch::Sender<Arc<Log>>,
) {
    let mut log = Log::default();
    loop {
        match catch_up(&store, org, &mut log).await {
            Ok(()) => {
                out.send_replace(Arc::new(log.clone()));
            }
            Err(error) => {
                tracing::warn!(%error, %org, "could not read the org's new events; reading again");
                tokio::select! {
                    () = tokio::time::sleep(RELISTEN_AFTER) => continue,
                    () = out.closed() => return,
                }
            }
        }
        tokio::select! {
            changed = commits.changed() => if changed.is_err() {
                return;
            },
            () = out.closed() => return,
        }
    }
}

/// Reads every event after the log's latest into it, keeping the last [`KEPT`].
async fn catch_up(store: &Store, org: OrgId, log: &mut Log) -> scribant_store::Result<()> {
    if log.known_after.is_none() {
        let seq = store.event_seq(org).await?;
        log.known_after = Some(seq);
        log.latest = seq;
    }
    loop {
        let heads = store.event_heads(org, log.latest, BATCH).await?;
        let full = heads.len() == BATCH as usize;
        for head in heads {
            log.latest = head.seq;
            log.heads.push_back(Arc::new(head));
        }
        while log.heads.len() > KEPT {
            if let Some(dropped) = log.heads.pop_front() {
                log.known_after = Some(dropped.seq);
            }
        }
        if !full {
            return Ok(());
        }
    }
}
