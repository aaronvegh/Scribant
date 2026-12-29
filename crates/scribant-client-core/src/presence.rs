//! Presence on the client (spec 5.8, decision 0032): which containers the UI watches, what the
//! server says of them, and typing signals.
//!
//! Presence is never stored. The UI says which containers it shows; the engine asks the server
//! for their presence on every connection, so after a drop or a server restart it comes back
//! by itself. While offline nothing is shown, since nothing is known. Typing signals are sent at
//! most once every [`TYPING_EVERY`], as the server takes them.
//!
//! A document is watched the same way, and its presence holds everyone else's cursor
//! (decision 0108). The editor hands over its cursor on every move; the latest is sent at most
//! once every [`CURSOR_EVERY`], and again on every connection.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use std::rc::Rc;
use std::time::{Duration, Instant};

use capnp::capability::Rc as CapRc;
use scribant_model::{ObjectId, PrincipalId};
use scribant_proto::convert;
use scribant_proto::scribant_capnp::{presence as presence_capnp, presence_listener, session};

use crate::client::Account;
use crate::engine::Shared;
use crate::error::{ClientError, Result};
use crate::view::{Change, CursorView, PresenceEntryView, PresenceView};

/// How often the server takes a typing signal for one conversation (spec 5.8).
pub const TYPING_EVERY: Duration = Duration::from_secs(3);

/// How often the server takes a cursor for one document (decision 0108).
pub const CURSOR_EVERY: Duration = Duration::from_millis(50);

/// The editor's cursor in a document: Yjs relative positions, or none to take it away.
type Placing = Option<(Vec<u8>, Vec<u8>)>;

/// The cursor in one document: the latest the editor gave, and what has been sent.
#[derive(Default)]
struct Cursor {
    /// The latest, not yet sent.
    latest: Option<Placing>,
    /// The last sent and taken, to send again on the next connection.
    sent: Placing,
    /// When the last was sent.
    at: Option<Instant>,
    /// Whether a task is sending.
    sending: bool,
}

/// The account's presence, on the engine's thread.
pub(crate) struct State {
    /// The server's presence capability, while signed in.
    client: Option<presence_capnp::Client>,
    /// What the UI watches.
    watched: BTreeSet<ObjectId>,
    /// Whether the user is using this device.
    active: bool,
    /// What the server last said of each watched container.
    shown: BTreeMap<ObjectId, PresenceView>,
    /// When a typing signal was last sent for each container.
    typed: HashMap<ObjectId, Instant>,
    /// The user's cursor in each watched document.
    cursors: HashMap<ObjectId, Cursor>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            client: None,
            watched: BTreeSet::new(),
            active: true,
            shown: BTreeMap::new(),
            typed: HashMap::new(),
            cursors: HashMap::new(),
        }
    }
}

fn changed(shared: &Shared, container: ObjectId) {
    shared.changed(Change::Presence {
        account: shared.id().to_owned(),
        container: container.to_string(),
    });
}

async fn send_watch(client: &presence_capnp::Client, container: ObjectId) -> Result<()> {
    let mut request = client.watch_request();
    request.get().set_container(container.as_uuid().as_bytes());
    request.send().promise.await?;
    Ok(())
}

/// Brings this session online, and watches what the UI watches. A container the server
/// refuses, which the user can no longer view, is no longer watched.
pub(crate) async fn start(shared: &Rc<Shared>, session: &session::Client) -> Result<()> {
    let listener: presence_listener::Client = capnp_rpc::new_client(Listener {
        shared: Rc::clone(shared),
    });
    let mut request = session.presence_request();
    request.get().set_listener(listener);
    let client = request.send().promise.await?.get()?.get_presence()?;
    let (active, watched) = {
        let state = shared.presence();
        (state.active, state.watched.clone())
    };
    if !active {
        let mut request = client.set_active_request();
        request.get().set_active(false);
        request.send().promise.await?;
    }
    for container in watched {
        match send_watch(&client, container).await {
            Ok(()) => {}
            Err(ClientError::Refused(reason)) => {
                tracing::debug!(%container, %reason, "no longer watching a container's presence");
                shared.presence().watched.remove(&container);
                changed(shared, container);
            }
            Err(error) => return Err(error),
        }
    }
    let resend: Vec<ObjectId> = {
        let mut state = shared.presence();
        state.client = Some(client);
        let watched = state.watched.clone();
        state
            .cursors
            .iter_mut()
            .filter(|(document, c)| watched.contains(document) && c.sent.is_some())
            .map(|(document, c)| {
                // The new session knows nothing of it: send it again.
                if c.latest.is_none() {
                    c.latest = Some(c.sent.clone());
                }
                c.at = None;
                *document
            })
            .collect()
    };
    for document in resend {
        spawn_cursor(shared, document);
    }
    Ok(())
}

/// Starts sending a document's latest cursor, unless that is under way: at most one every
/// [`CURSOR_EVERY`], and again after that if the server did not take it.
fn spawn_cursor(shared: &Rc<Shared>, document: ObjectId) {
    {
        let mut state = shared.presence();
        let Some(cursor) = state.cursors.get_mut(&document) else {
            return;
        };
        if cursor.sending {
            return;
        }
        cursor.sending = true;
    }
    let shared = Rc::clone(shared);
    tokio::task::spawn_local(async move {
        loop {
            let (client, wait) = {
                let state = shared.presence();
                let Some(cursor) = state.cursors.get(&document) else {
                    break;
                };
                let wait = cursor
                    .at
                    .map(|at| CURSOR_EVERY.saturating_sub(at.elapsed()))
                    .unwrap_or_default();
                (state.client.clone(), wait)
            };
            let Some(client) = client else { break };
            if !wait.is_zero() {
                tokio::time::sleep(wait).await;
            }
            let placing = {
                let mut state = shared.presence();
                let Some(cursor) = state.cursors.get_mut(&document) else {
                    break;
                };
                let Some(placing) = cursor.latest.take() else {
                    break;
                };
                cursor.at = Some(Instant::now());
                placing
            };
            let mut request = client.cursor_request();
            request.get().set_document(document.as_uuid().as_bytes());
            if let Some((anchor, head)) = &placing {
                request.get().set_anchor(anchor);
                request.get().set_head(head);
            }
            match request.send().promise.await {
                Ok(response) => {
                    let taken = response.get().is_ok_and(
                        scribant_proto::scribant_capnp::presence::cursor_results::Reader::get_taken,
                    );
                    let mut state = shared.presence();
                    if let Some(cursor) = state.cursors.get_mut(&document) {
                        if taken {
                            cursor.sent = placing;
                        } else if cursor.latest.is_none() {
                            // Too soon: send it again once the server takes one.
                            cursor.latest = Some(placing);
                        }
                    }
                }
                Err(error) => {
                    tracing::debug!(%error, "sending a cursor");
                    break;
                }
            }
        }
        if let Some(cursor) = shared.presence().cursors.get_mut(&document) {
            cursor.sending = false;
        }
    });
}

/// The session has ended: nothing is known of anyone's presence until the next.
pub(crate) fn stop(shared: &Shared) {
    let cleared: Vec<ObjectId> = {
        let mut state = shared.presence();
        state.client = None;
        state.typed.clear();
        for cursor in state.cursors.values_mut() {
            cursor.at = None;
        }
        std::mem::take(&mut state.shown).into_keys().collect()
    };
    for container in cleared {
        changed(shared, container);
    }
}

struct Listener {
    shared: Rc<Shared>,
}

fn object(data: &[u8]) -> Result<ObjectId, capnp::Error> {
    convert::uuid(data)
        .map(ObjectId::from_uuid)
        .map_err(|e| capnp::Error::failed(e.to_string()))
}

impl presence_listener::Server for Listener {
    async fn changed(
        self: CapRc<Self>,
        params: presence_listener::ChangedParams,
    ) -> Result<(), capnp::Error> {
        let params = params.get()?;
        let container = object(params.get_container()?)?;
        let mut online = Vec::new();
        for entry in params.get_online()? {
            let user = convert::uuid(entry.get_user()?)
                .map(PrincipalId::from_uuid)
                .map_err(|e| capnp::Error::failed(e.to_string()))?;
            online.push(PresenceEntryView {
                user: user.to_string(),
                active: entry.get_active(),
            });
        }
        let mut typing = Vec::new();
        for user in params.get_typing()? {
            let user = convert::uuid(user?)
                .map(PrincipalId::from_uuid)
                .map_err(|e| capnp::Error::failed(e.to_string()))?;
            typing.push(user.to_string());
        }
        let mut cursors = Vec::new();
        for placed in params.get_cursors()? {
            let user = convert::uuid(placed.get_user()?)
                .map(PrincipalId::from_uuid)
                .map_err(|e| capnp::Error::failed(e.to_string()))?;
            cursors.push(CursorView {
                user: user.to_string(),
                anchor: BASE64.encode(placed.get_anchor()?),
                head: BASE64.encode(placed.get_head()?),
            });
        }
        {
            let mut state = self.shared.presence();
            // A change that crossed an unwatch on the way is not wanted.
            if !state.watched.contains(&container) {
                return Ok(());
            }
            state.shown.insert(
                container,
                PresenceView {
                    container: container.to_string(),
                    online,
                    typing,
                    cursors,
                },
            );
        }
        changed(&self.shared, container);
        Ok(())
    }

    async fn ended(
        self: CapRc<Self>,
        params: presence_listener::EndedParams,
    ) -> Result<(), capnp::Error> {
        let container = object(params.get()?.get_container()?)?;
        {
            let mut state = self.shared.presence();
            state.watched.remove(&container);
            state.shown.remove(&container);
            state.cursors.remove(&container);
        }
        changed(&self.shared, container);
        Ok(())
    }
}

fn parse_container(id: &str) -> Result<ObjectId> {
    id.parse()
        .map_err(|_| ClientError::NotAllowed(format!("{id:?} is not an object id")))
}

impl Account {
    /// Starts watching a container's presence: who is online who can view it, and who is
    /// typing there. [`Change::Presence`] follows each change; [`Account::presence`] reads it.
    /// Offline, the watch starts when the device connects.
    ///
    /// # Errors
    /// [`ClientError::Refused`] if the server refuses: the user cannot view it, or it is not a
    /// container.
    pub async fn watch_presence(&self, container: &str) -> Result<()> {
        let container = parse_container(container)?;
        self.handle
            .call_async(move |shared| async move {
                let client = {
                    let mut state = shared.presence();
                    if !state.watched.insert(container) {
                        return Ok(());
                    }
                    state.client.clone()
                };
                if let Some(client) = client
                    && let Err(error) = send_watch(&client, container).await
                {
                    shared.presence().watched.remove(&container);
                    return Err(error);
                }
                Ok(())
            })
            .await
    }

    /// Stops watching a container's presence.
    ///
    /// # Errors
    /// [`ClientError::NoAccount`] if the account has gone.
    pub async fn unwatch_presence(&self, container: &str) -> Result<()> {
        let container = parse_container(container)?;
        self.handle
            .call_async(move |shared| async move {
                let client = {
                    let mut state = shared.presence();
                    if !state.watched.remove(&container) {
                        return Ok(());
                    }
                    state.shown.remove(&container);
                    state.typed.remove(&container);
                    state.cursors.remove(&container);
                    state.client.clone()
                };
                if let Some(client) = client {
                    let mut request = client.unwatch_request();
                    request.get().set_container(container.as_uuid().as_bytes());
                    if let Err(error) = request.send().promise.await {
                        tracing::debug!(%error, "unwatching presence");
                    }
                }
                Ok(())
            })
            .await
    }

    /// A watched container's presence, as the server last said; none while offline, or before
    /// the server has said.
    ///
    /// # Errors
    /// [`ClientError::NoAccount`] if the account has gone.
    pub async fn presence(&self, container: &str) -> Result<Option<PresenceView>> {
        let container = parse_container(container)?;
        self.handle
            .call(move |shared| Ok(shared.presence().shown.get(&container).cloned()))
            .await
    }

    /// Whether the user is using this device, or it has gone idle (spec 8.6). The UI says so
    /// after a while without input, and again when input comes.
    ///
    /// # Errors
    /// [`ClientError::NoAccount`] if the account has gone.
    pub async fn set_active(&self, active: bool) -> Result<()> {
        self.handle
            .call_async(move |shared| async move {
                let client = {
                    let mut state = shared.presence();
                    if state.active == active {
                        return Ok(());
                    }
                    state.active = active;
                    state.client.clone()
                };
                if let Some(client) = client {
                    let mut request = client.set_active_request();
                    request.get().set_active(active);
                    if let Err(error) = request.send().promise.await {
                        tracing::debug!(%error, "telling the server this device is idle or active");
                    }
                }
                Ok(())
            })
            .await
    }

    /// Says the user is typing in a watched container: the UI calls it on each keystroke, and
    /// it is sent at most once every [`TYPING_EVERY`]. Offline, nothing is sent.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if the container is not watched; [`ClientError::Refused`]
    /// if the user may not post there.
    pub async fn typing(&self, container: &str) -> Result<()> {
        self.send_typing(container, true).await
    }

    /// Says the user has stopped typing in a container, such as when the message is sent.
    ///
    /// # Errors
    /// [`ClientError::NoAccount`] if the account has gone.
    pub async fn stop_typing(&self, container: &str) -> Result<()> {
        self.send_typing(container, false).await
    }

    async fn send_typing(&self, container: &str, typing: bool) -> Result<()> {
        let container = parse_container(container)?;
        self.handle
            .call_async(move |shared| async move {
                let client = {
                    let mut state = shared.presence();
                    let now = Instant::now();
                    if typing && !state.watched.contains(&container) {
                        return Err(ClientError::NotAllowed(
                            "watch the container's presence before typing in it".into(),
                        ));
                    }
                    if typing {
                        if state
                            .typed
                            .get(&container)
                            .is_some_and(|at| now.duration_since(*at) < TYPING_EVERY)
                        {
                            return Ok(());
                        }
                        state.typed.insert(container, now);
                    } else if state.typed.remove(&container).is_none() {
                        return Ok(());
                    }
                    state.client.clone()
                };
                let Some(client) = client else {
                    return Ok(());
                };
                let mut request = client.typing_request();
                request.get().set_container(container.as_uuid().as_bytes());
                request.get().set_typing(typing);
                match request.send().promise.await {
                    Ok(response) => {
                        // Too soon for the server, whose clock for it started when the last
                        // signal reached it: the next keystroke sends again, so the signal is
                        // renewed before it lapses.
                        let taken = response.get().is_ok_and(
                            scribant_proto::scribant_capnp::presence::typing_results::Reader::get_taken,
                        );
                        if typing && !taken {
                            shared.presence().typed.remove(&container);
                        }
                        Ok(())
                    }
                    Err(error) => {
                        shared.presence().typed.remove(&container);
                        Err(error.into())
                    }
                }
            })
            .await
    }

    /// Places the user's cursor in a watched document, as the editor's Yjs relative positions:
    /// the selection from `anchor` to `head` (decision 0108). Empty `anchor` takes it away. The
    /// editor calls it on every move; the latest is sent at most once every [`CURSOR_EVERY`],
    /// and again on every connection. Offline, it waits.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if the document is not watched, or a position is not one.
    pub async fn set_cursor(&self, document: &str, anchor: &[u8], head: &[u8]) -> Result<()> {
        let document = parse_container(document)?;
        let placing = if anchor.is_empty() {
            None
        } else {
            for position in [anchor, head] {
                scribant_docs::check_cursor(position)
                    .map_err(|e| ClientError::NotAllowed(e.to_string()))?;
            }
            Some((anchor.to_vec(), head.to_vec()))
        };
        self.handle
            .call(move |shared| {
                {
                    let mut state = shared.presence();
                    if !state.watched.contains(&document) {
                        return Err(ClientError::NotAllowed(
                            "watch the document's presence before placing a cursor in it".into(),
                        ));
                    }
                    state.cursors.entry(document).or_default().latest = Some(placing);
                }
                spawn_cursor(shared, document);
                Ok(())
            })
            .await
    }
}
