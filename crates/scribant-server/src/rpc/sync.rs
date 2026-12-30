//! Sync (spec 5.6): a `scribant-events` subscription, delivered to the client's listener.
//!
//! Each delivery becomes one or more listener calls. Large snapshots and event batches are
//! split so that every message stays well under the frame limit, and every stream call is
//! awaited, so a slow client holds the subscription back instead of filling memory (spec 5.5).

use std::rc::Rc;

use capnp::Error;
use scribant_events::{Delivery, Event, EventsError, ScopeControl};
use scribant_model::{Annotation, Object, ObjectId};
use scribant_proto::convert::{self, BODY_INLINE_BYTES, len};
use scribant_proto::scribant_capnp::{sync_handle, sync_listener};
use scribant_store::{PermissionContext, Scope};
use tokio::sync::oneshot;

use super::Conn;
use super::convert::{read_scope, refused, write_directory, write_scope};

/// A rough upper bound on how much one message may hold, leaving room under the frame limit.
const MESSAGE_BUDGET: usize = 768 * 1024;

/// The encoded size of an object, besides its body, at most.
const OBJECT_OVERHEAD: usize = 1024;

/// Ids per `accessChanged` message.
const IDS_PER_MESSAGE: usize = 16 * 1024;

fn events_error(error: EventsError) -> Error {
    match error {
        EventsError::Store(error) => refused(error),
        EventsError::NotMember => Error::disconnected("not an active member".into()),
        EventsError::Closed => Error::disconnected("the subscription has ended".into()),
    }
}

/// Subscribes and starts delivering to `listener`.
pub(crate) async fn start(
    conn: &Rc<Conn>,
    ctx: PermissionContext,
    scopes: Vec<Scope>,
    cursor: u64,
    listener: sync_listener::Client,
) -> Result<SyncHandleImpl, Error> {
    let mut subscription = conn
        .shared
        .hub
        .subscribe(ctx, scopes, cursor)
        .await
        .map_err(events_error)?;
    let control = subscription.control();
    let ends_at = conn.shared.ends_at;
    let (stop, mut stopped) = oneshot::channel::<()>();
    let mut closed = conn.closed();
    let mut revoked = conn.revoked();
    let pump = conn.pump();
    tokio::task::spawn_local(async move {
        let _pump = pump;
        loop {
            tokio::select! {
                _ = &mut stopped => break,
                _ = closed.wait_for(|c| *c) => break,
                _ = revoked.wait_for(|r| *r) => {
                    // The client wipes this account's data and key (spec 5.3).
                    if let Err(error) = listener.device_revoked_request().send().promise.await {
                        tracing::debug!(%error, "telling a client its device is revoked");
                    }
                    break;
                }
                next = subscription.next() => {
                    let result = match next {
                        None => end(&listener, "the subscription has ended").await,
                        Some(Err(error)) => {
                            tracing::debug!(%error, "subscription failed");
                            end(&listener, "the subscription has ended; sync again").await
                        }
                        Some(Ok(delivery)) => deliver(&listener, delivery, ends_at).await.map(|()| true),
                    };
                    match result {
                        Ok(true) => {}
                        Ok(false) => break,
                        Err(error) => {
                            tracing::debug!(%error, "client stopped listening");
                            break;
                        }
                    }
                }
            }
        }
    });
    Ok(SyncHandleImpl {
        conn: Rc::clone(conn),
        control,
        _stop: stop,
    })
}

/// Tells the client the subscription has ended. Returns `Ok(false)`: nothing more follows.
async fn end(listener: &sync_listener::Client, reason: &str) -> Result<bool, Error> {
    let mut request = listener.ended_request();
    request.get().set_reason(reason);
    request.send().promise.await?;
    Ok(false)
}

fn inline_size(object: &Object) -> usize {
    let body = object.body.to_string().len();
    OBJECT_OVERHEAD + if body <= BODY_INLINE_BYTES { body } else { 0 }
}

/// An annotation's size in a message: its value, always sent whole (at most 256 KiB, decision
/// 0028), and the rest.
fn annotation_size(annotation: &Annotation) -> usize {
    OBJECT_OVERHEAD + annotation.value.to_string().len()
}

/// The size of an event in a message: its annotation for one about an annotation, which goes
/// without its object, or its object.
fn event_size(event: &Event) -> usize {
    64 + match &event.annotation {
        Some(scribant_model::AnnotationChange::Set(a)) => annotation_size(a),
        Some(scribant_model::AnnotationChange::Cleared { .. }) => 64,
        None => inline_size(&event.object),
    }
}

/// A snapshot's items, each object followed by its annotations, so that a part never holds an
/// annotation whose object comes in a later part. Each object comes after those it is in, and
/// among objects as deep, the newest first: a device getting the org has its spaces, channels
/// and mailboxes at once, then what was said and sent lately, and the oldest last (decision
/// 0172).
enum Item<'a> {
    Object(&'a Object),
    Annotation(&'a Annotation),
}

fn snapshot_items<'a>(objects: &'a [Object], annotations: &'a [Annotation]) -> Vec<Item<'a>> {
    let mut by_object: std::collections::BTreeMap<ObjectId, Vec<&Annotation>> =
        std::collections::BTreeMap::new();
    for a in annotations {
        by_object.entry(a.object).or_default().push(a);
    }
    let mut ordered: Vec<&Object> = objects.iter().collect();
    ordered.sort_by(|a, b| {
        a.path
            .len()
            .cmp(&b.path.len())
            .then_with(|| b.id.cmp(&a.id))
    });
    let mut items = Vec::with_capacity(objects.len() + annotations.len());
    for object in ordered {
        items.push(Item::Object(object));
        for a in by_object.remove(&object.id).unwrap_or_default() {
            items.push(Item::Annotation(a));
        }
    }
    items
}

/// Splits `items` into runs whose estimated sizes fit the message budget.
fn runs<T>(items: &[T], size: impl Fn(&T) -> usize) -> Vec<&[T]> {
    let mut runs = Vec::new();
    let (mut start, mut used) = (0, 0);
    for (i, item) in items.iter().enumerate() {
        let s = size(item);
        if i > start && used + s > MESSAGE_BUDGET {
            runs.push(&items[start..i]);
            (start, used) = (i, 0);
        }
        used += s;
    }
    if start < items.len() || items.is_empty() {
        runs.push(&items[start..]);
    }
    runs
}

async fn deliver(
    listener: &sync_listener::Client,
    delivery: Delivery,
    ends_at: Option<time::OffsetDateTime>,
) -> Result<(), Error> {
    match delivery {
        Delivery::Directory { seq, directory } => {
            let mut request = listener.directory_request();
            let mut p = request.get();
            p.set_seq(seq);
            write_directory(p.init_directory(), &directory, ends_at);
            request.send().await
        }
        Delivery::Resync {
            scope,
            seq,
            objects,
            annotations,
        } => send_resync(listener, scope, seq, &objects, &annotations).await,
        Delivery::Events { events, up_to } => send_events(listener, &events, up_to).await,
        Delivery::AccessChanged { seq, gained, lost } => {
            let mut gained_parts = gained.chunks(IDS_PER_MESSAGE);
            let mut lost_parts = lost.chunks(IDS_PER_MESSAGE);
            let empty: &[ObjectId] = &[];
            let count = gained_parts.len().max(lost_parts.len());
            for _ in 0..count {
                let g = gained_parts.next().unwrap_or(empty);
                let l = lost_parts.next().unwrap_or(empty);
                let mut request = listener.access_changed_request();
                let mut p = request.get();
                p.set_seq(seq);
                {
                    let mut ids = p.reborrow().init_gained(len(g.len()));
                    for (i, id) in g.iter().enumerate() {
                        ids.set(len(i), id.as_uuid().as_bytes());
                    }
                }
                let mut ids = p.init_lost(len(l.len()));
                for (i, id) in l.iter().enumerate() {
                    ids.set(len(i), id.as_uuid().as_bytes());
                }
                request.send().await?;
            }
            Ok(())
        }
        Delivery::Held { roots, reply } => {
            let mut request = listener.held_request();
            {
                let mut list = request.get().init_roots(len(roots.len()));
                for (i, root) in roots.iter().enumerate() {
                    list.set(len(i), root.as_uuid().as_bytes());
                }
            }
            match request.send().promise.await {
                Ok(response) => match read_held(&response) {
                    Ok(held) => reply.answer(Some(held)),
                    Err(error) => {
                        reply.answer(None);
                        return Err(error);
                    }
                },
                // A client from before decision 0183 is sent a snapshot instead.
                Err(error) if error.kind == capnp::ErrorKind::Unimplemented => reply.answer(None),
                Err(error) => {
                    reply.answer(None);
                    return Err(error);
                }
            }
            Ok(())
        }
        Delivery::CaughtUp { seq } => {
            let mut request = listener.caught_up_request();
            request.get().set_seq(seq);
            request.send().promise.await?;
            Ok(())
        }
    }
}

/// What a client said it holds.
fn read_held(
    response: &capnp::capability::Response<sync_listener::held_results::Owned>,
) -> Result<scribant_events::Held, Error> {
    let id = |data: &[u8]| {
        uuid::Uuid::from_slice(data)
            .map(ObjectId::from_uuid)
            .map_err(|_| Error::failed("an id is not 16 bytes".into()))
    };
    let mut held = Vec::new();
    for object in response.get()?.get_objects()? {
        let mut path = Vec::new();
        for ancestor in object.get_path()? {
            path.push(id(ancestor?)?);
        }
        held.push((id(object.get_id()?)?, path));
    }
    Ok(held)
}

/// Sends a snapshot of `scope`, in parts that fit a message, each object followed by its
/// annotations.
async fn send_resync(
    listener: &sync_listener::Client,
    scope: Scope,
    seq: u64,
    objects: &[Object],
    annotations: &[Annotation],
) -> Result<(), Error> {
    let items = snapshot_items(objects, annotations);
    let parts = runs(&items, |item| match item {
        Item::Object(o) => inline_size(o),
        Item::Annotation(a) => annotation_size(a),
    });
    let final_part = parts.len().saturating_sub(1);
    let total = u32::try_from(objects.len()).unwrap_or(u32::MAX);
    for (n, part) in parts.into_iter().enumerate() {
        let mut request = listener.resync_request();
        let mut p = request.get();
        write_scope(p.reborrow().init_scope(), scope);
        p.set_seq(seq);
        p.set_more(n < final_part);
        p.set_total(total);
        let in_part: Vec<&Object> = part
            .iter()
            .filter_map(|i| match i {
                Item::Object(o) => Some(*o),
                Item::Annotation(_) => None,
            })
            .collect();
        let notes: Vec<&Annotation> = part
            .iter()
            .filter_map(|i| match i {
                Item::Annotation(a) => Some(*a),
                Item::Object(_) => None,
            })
            .collect();
        {
            let mut list = p.reborrow().init_objects(len(in_part.len()));
            for (i, object) in in_part.iter().enumerate() {
                convert::write_object(list.reborrow().get(len(i)), object, BODY_INLINE_BYTES);
            }
        }
        let mut list = p.init_annotations(len(notes.len()));
        for (i, a) in notes.iter().enumerate() {
            convert::write_annotation(list.reborrow().get(len(i)), a);
        }
        request.send().await?;
    }
    Ok(())
}

/// Sends events, in parts that fit a message.
async fn send_events(
    listener: &sync_listener::Client,
    events: &[Event],
    up_to: u64,
) -> Result<(), Error> {
    let parts = runs(events, event_size);
    let final_part = parts.len().saturating_sub(1);
    for (n, part) in parts.into_iter().enumerate() {
        let mut request = listener.events_request();
        let mut p = request.get();
        // A part that is not the last brings the cursor only to its own last event.
        let reached = if n < final_part {
            part.last().map_or(up_to, |e| e.seq)
        } else {
            up_to
        };
        p.set_up_to(reached);
        let mut list = p.init_events(len(part.len()));
        for (i, event) in part.iter().enumerate() {
            let mut e = list.reborrow().get(len(i));
            e.set_seq(event.seq);
            e.set_kind(event.kind.as_str());
            if let Some(actor) = event.actor {
                e.set_actor(actor.as_uuid().as_bytes());
            }
            match &event.annotation {
                // The object did not change: the client already holds it.
                Some(change) => convert::write_annotation_change(e.init_annotation(), change),
                None => convert::write_object(e.init_object(), &event.object, BODY_INLINE_BYTES),
            }
        }
        request.send().await?;
    }
    Ok(())
}

/// The client's handle on its subscription. Dropping it ends the subscription.
pub(crate) struct SyncHandleImpl {
    conn: Rc<Conn>,
    control: ScopeControl,
    _stop: oneshot::Sender<()>,
}

impl sync_handle::Server for SyncHandleImpl {
    async fn add_scope(
        self: Rc<Self>,
        params: sync_handle::AddScopeParams,
        _results: sync_handle::AddScopeResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let scope = read_scope(params.get()?.get_scope()?)?;
        self.control.add_scope(scope).await.map_err(events_error)
    }

    async fn remove_scope(
        self: Rc<Self>,
        params: sync_handle::RemoveScopeParams,
        _results: sync_handle::RemoveScopeResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let scope = read_scope(params.get()?.get_scope()?)?;
        self.control.remove_scope(scope).await.map_err(events_error)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use scribant_model::names::TypeRef;
    use scribant_model::{ObjectId, OrgId, PrincipalId, State};

    use super::*;

    fn object(id: ObjectId, path: &[ObjectId]) -> Object {
        let who = PrincipalId::from_uuid(uuid::Uuid::nil());
        let now = time::OffsetDateTime::now_utc();
        Object {
            id,
            org: OrgId::from_uuid(uuid::Uuid::nil()),
            type_ref: TypeRef {
                name: scribant_model::builtin::chat_message(),
                version: 1,
            },
            parent: path.last().copied(),
            path: path.to_vec(),
            version: 1,
            created_at: now,
            created_by: who,
            modified_at: now,
            modified_by: who,
            owner: who,
            inherits: true,
            inherits_capped: false,
            retention_class: None,
            classification: None,
            state: State::Live,
            trash: None,
            lifecycle_state: None,
            legal_hold: false,
            body: serde_json::json!({}),
        }
    }

    /// A snapshot sends what holds before what is held, and the newest first among equals
    /// (decision 0172).
    #[test]
    fn a_snapshot_sends_containers_first_and_the_newest_first() {
        let ids: Vec<ObjectId> = (0..5)
            .map(|_| ObjectId::from_uuid(uuid::Uuid::now_v7()))
            .collect();
        let (root, old_channel, new_channel, old_message, new_message) =
            (ids[0], ids[1], ids[2], ids[3], ids[4]);
        let objects = [
            object(old_message, &[root, old_channel]),
            object(new_message, &[root, new_channel]),
            object(old_channel, &[root]),
            object(root, &[]),
            object(new_channel, &[root]),
        ];
        let order: Vec<ObjectId> = snapshot_items(&objects, &[])
            .into_iter()
            .map(|i| match i {
                Item::Object(o) => o.id,
                Item::Annotation(a) => a.object,
            })
            .collect();
        assert_eq!(
            order,
            [root, new_channel, old_channel, new_message, old_message]
        );
    }
}
