//! Presence over RPC (spec 5.8, decision 0032): a `scribant-events` presence member for the
//! session, delivering to the client's listener.
//!
//! The member lives while the client holds its `Presence` capability and the connection is
//! open; then the session goes offline. Each delivery is awaited, so a slow client is sent
//! the latest presence of each container once it is ready, rather than every change.

use std::rc::Rc;

use capnp::Error;
use scribant_events::presence::{Cursor, Member, PresenceError, Update};
use scribant_proto::scribant_capnp::{presence, presence_listener};
use scribant_store::{PermissionContext, StoreError};
use tokio::sync::oneshot;

use super::Conn;
use super::convert::{object_id, refused};

fn presence_refused(error: PresenceError) -> Error {
    match error {
        PresenceError::Store(error) => refused(error),
        PresenceError::NotFound(id) => refused(StoreError::NotFound(id)),
        PresenceError::NotMember | PresenceError::Closed => {
            Error::disconnected("the session has ended".into())
        }
        PresenceError::TooMany | PresenceError::Unavailable => Error::overloaded(error.to_string()),
        PresenceError::NotContainer | PresenceError::NotWatched | PresenceError::NotAllowed => {
            Error::failed(error.to_string())
        }
    }
}

/// Brings the session online and starts delivering to `listener`.
pub(crate) async fn start(
    conn: &Rc<Conn>,
    ctx: PermissionContext,
    listener: presence_listener::Client,
) -> Result<PresenceImpl, Error> {
    let member = Rc::new(
        conn.shared
            .hub
            .presence()
            .join(ctx)
            .await
            .map_err(presence_refused)?,
    );
    let (stop, mut stopped) = oneshot::channel::<()>();
    let mut closed = conn.closed();
    let mut revoked = conn.revoked();
    let pumping = Rc::clone(&member);
    tokio::task::spawn_local(async move {
        let member = pumping;
        loop {
            tokio::select! {
                _ = &mut stopped => break,
                _ = closed.wait_for(|c| *c) => break,
                _ = revoked.wait_for(|r| *r) => break,
                update = member.next() => {
                    if let Err(error) = deliver(&listener, update).await {
                        tracing::debug!(%error, "delivering presence");
                        break;
                    }
                }
            }
        }
    });
    Ok(PresenceImpl {
        conn: Rc::clone(conn),
        member,
        _stop: stop,
    })
}

async fn deliver(listener: &presence_listener::Client, update: Update) -> Result<(), Error> {
    match update {
        Update::Changed { container, shown } => {
            let mut request = listener.changed_request();
            let mut params = request.get();
            params.set_container(container.as_uuid().as_bytes());
            let mut online = params.reborrow().init_online(len(shown.online.len())?);
            for (i, entry) in shown.online.iter().enumerate() {
                let mut b = online.reborrow().get(len(i)?);
                b.set_user(entry.user.as_uuid().as_bytes());
                b.set_active(entry.active);
            }
            let mut typing = params.reborrow().init_typing(len(shown.typing.len())?);
            for (i, user) in shown.typing.iter().enumerate() {
                typing.set(len(i)?, user.as_uuid().as_bytes());
            }
            let mut cursors = params.init_cursors(len(shown.cursors.len())?);
            for (i, placed) in shown.cursors.iter().enumerate() {
                let mut b = cursors.reborrow().get(len(i)?);
                b.set_user(placed.user.as_uuid().as_bytes());
                b.set_anchor(&placed.cursor.anchor);
                b.set_head(&placed.cursor.head);
            }
            request.send().await
        }
        Update::Ended { container } => {
            let mut request = listener.ended_request();
            request.get().set_container(container.as_uuid().as_bytes());
            request.send().await
        }
    }
}

fn len(n: usize) -> Result<u32, Error> {
    u32::try_from(n).map_err(|_| Error::failed("too many entries".into()))
}

/// The session's `Presence` capability. Dropping it takes the session offline.
pub(crate) struct PresenceImpl {
    conn: Rc<Conn>,
    member: Rc<Member>,
    /// Stops the delivery task when the capability goes.
    _stop: oneshot::Sender<()>,
}

impl presence::Server for PresenceImpl {
    async fn set_active(
        self: Rc<Self>,
        params: presence::SetActiveParams,
        _results: presence::SetActiveResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        self.member.set_active(params.get()?.get_active());
        Ok(())
    }

    async fn watch(
        self: Rc<Self>,
        params: presence::WatchParams,
        _results: presence::WatchResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let container = object_id(params.get()?.get_container()?)?;
        self.member.watch(container).await.map_err(presence_refused)
    }

    async fn unwatch(
        self: Rc<Self>,
        params: presence::UnwatchParams,
        _results: presence::UnwatchResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let container = object_id(params.get()?.get_container()?)?;
        self.member.unwatch(container);
        Ok(())
    }

    async fn typing(
        self: Rc<Self>,
        params: presence::TypingParams,
        mut results: presence::TypingResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let container = object_id(params.get_container()?)?;
        let taken = self
            .member
            .typing(container, params.get_typing())
            .await
            .map_err(presence_refused)?;
        results.get().set_taken(taken);
        Ok(())
    }

    async fn cursor(
        self: Rc<Self>,
        params: presence::CursorParams,
        mut results: presence::CursorResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let document = object_id(params.get_document()?)?;
        let anchor = params.get_anchor()?;
        let cursor = if anchor.is_empty() {
            None
        } else {
            let head = params.get_head()?;
            for position in [anchor, head] {
                scribant_docs::check_cursor(position)
                    .map_err(|e| Error::failed(format!("malformed request: {e}")))?;
            }
            Some(Cursor {
                anchor: anchor.to_vec(),
                head: head.to_vec(),
            })
        };
        let taken = self
            .member
            .cursor(document, cursor)
            .await
            .map_err(presence_refused)?;
        results.get().set_taken(taken);
        Ok(())
    }
}
