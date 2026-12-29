//! Keeping an org's index up to date from its event log (spec 6.4, decision 0035).
//!
//! The indexer reads the events after its cursor and indexes each object they name as it is
//! now: a missing one is removed. An event that may change access below its object (a move, a
//! grant, a change of inheritance) can change the boundary and path of everything below it
//! without events of their own, so that whole subtree is read again. When the events after
//! the cursor have been dropped, or there is no index yet, it is built from every object, and
//! follows the events from the moment that read began.

use std::collections::BTreeSet;
use std::sync::Arc;

use scribant_model::{ObjectId, OrgId};
use scribant_store::{IndexChanges, IndexItem, Store};

use crate::Result;
use crate::index::OrgIndex;

/// Events read in one batch.
const EVENTS: u32 = 1000;

/// Objects read in one page.
const PAGE: u32 = 500;

async fn apply(
    index: &Arc<OrgIndex>,
    clear: bool,
    upsert: Vec<IndexItem>,
    remove: Vec<ObjectId>,
    seq: Option<u64>,
) -> Result<()> {
    let index = Arc::clone(index);
    tokio::task::spawn_blocking(move || {
        let applied = index.apply(clear, &upsert, &remove, seq);
        if applied.is_err() {
            // Nothing half-applied may be committed by the next batch.
            if let Err(error) = index.roll_back() {
                tracing::error!(%error, "rolling back the search index");
            }
        }
        applied
    })
    .await
    .map_err(|e| crate::SearchError::Io(format!("the indexing task: {e}")))?
}

/// Builds the index from every object of `org`, then commits it at the event the read began
/// after. What changes during the read is indexed again from the events.
async fn rebuild(store: &Store, org: OrgId, index: &Arc<OrgIndex>) -> Result<u64> {
    let head = store.index_head(org).await?;
    tracing::info!(%org, head, "building the search index");
    let built = async {
        let mut after = None;
        let mut first = true;
        loop {
            let page = store.index_page(org, None, after, PAGE).await?;
            let full = page.len() == PAGE as usize;
            after = page.last().map(|i| i.object.id);
            apply(index, first, page, Vec::new(), None).await?;
            first = false;
            if !full {
                break;
            }
        }
        apply(index, false, Vec::new(), Vec::new(), Some(head)).await
    }
    .await;
    if let Err(error) = built {
        let _ = index.roll_back();
        return Err(error);
    }
    tracing::info!(%org, head, "search index built");
    Ok(head)
}

/// Every object below `root`, read again.
async fn subtree(store: &Store, org: OrgId, root: ObjectId, index: &Arc<OrgIndex>) -> Result<()> {
    let mut after = None;
    loop {
        let page = store.index_page(org, Some(root), after, PAGE).await?;
        let full = page.len() == PAGE as usize;
        after = page.last().map(|i| i.object.id);
        apply(index, false, page, Vec::new(), None).await?;
        if !full {
            return Ok(());
        }
    }
}

/// Brings `org`'s index up to its latest event, and returns that event's sequence number.
pub(crate) async fn catch_up(store: &Store, org: OrgId, index: &Arc<OrgIndex>) -> Result<u64> {
    let _one = index.indexing.lock().await;
    loop {
        let Some(seq) = index.seq() else {
            rebuild(store, org, index).await?;
            continue;
        };
        match store.index_changes(org, seq, EVENTS).await? {
            IndexChanges::Behind => {
                tracing::warn!(%org, seq, "the search index is behind the event log; building it again");
                rebuild(store, org, index).await?;
            }
            IndexChanges::Changes { up_to, .. } if up_to == seq => return Ok(seq),
            IndexChanges::Changes {
                up_to,
                objects,
                subtrees,
            } => {
                let ids: Vec<ObjectId> = objects.iter().copied().collect();
                let found = store.index_items(org, &ids).await?;
                let present: BTreeSet<ObjectId> = found.iter().map(|i| i.object.id).collect();
                let gone: Vec<ObjectId> = objects.difference(&present).copied().collect();
                let result = async {
                    apply(index, false, found, gone, None).await?;
                    for root in subtrees.iter().filter(|r| present.contains(r)) {
                        subtree(store, org, *root, index).await?;
                    }
                    apply(index, false, Vec::new(), Vec::new(), Some(up_to)).await
                }
                .await;
                if let Err(error) = result {
                    let _ = index.roll_back();
                    return Err(error);
                }
                tracing::debug!(%org, up_to, changed = objects.len(), "search index updated");
            }
        }
    }
}
