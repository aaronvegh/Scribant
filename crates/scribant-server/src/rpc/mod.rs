//! The RPC interfaces of spec 5.5, and the connection that carries them.
//!
//! Each connection runs on one worker thread (decision 0003): its RPC objects are `Rc`, and
//! what they share with the rest of the server ([`Shared`]) is `Send + Sync`.

mod admin;
mod apps;
mod convert;
mod documents;
mod files;
mod gate;
mod notifications;
mod objects;
mod presence;
mod previews;
mod revocation;
mod search;
mod session;
mod sync;

use std::cell::RefCell;
use std::sync::Arc;
use std::time::Duration;

use capnp::Error;
use capnp_rpc::RpcSystem;
use capnp_rpc::rpc_twoparty_capnp::Side;
use futures::Stream;
use scribant_events::Hub;
use scribant_model::OrgId;
use scribant_proto::scribant_capnp::gate as gate_capnp;
use scribant_proto::wire::{FrameVatNetwork, OutgoingFrames};
use scribant_store::Store;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};

pub(crate) use gate::GateImpl;
pub(crate) use revocation::{Registration, Sessions};

use crate::secrets::OrgKeys;

/// How long a revoked session's listeners have to hear so, before the connection closes.
const REVOKED_GRACE: Duration = Duration::from_secs(5);

/// What every connection shares with the rest of the server.
pub(crate) struct Shared {
    /// The store.
    pub(crate) store: Store,
    /// Event fan-out.
    pub(crate) hub: Arc<Hub>,
    /// Calls a session may have in flight.
    pub(crate) max_calls_in_flight: usize,
    /// The orgs' signing keys.
    pub(crate) keys: OrgKeys,
    /// Signed-in sessions, to end when their device is revoked.
    pub(crate) sessions: Sessions,
    /// The file service (spec 5.9).
    pub(crate) files: Arc<scribant_files::Files>,
    /// Search (spec 4.15).
    pub(crate) search: scribant_search::Search,
    /// The apps the server runs (spec 7.8, decision 0053).
    pub(crate) apps: std::sync::Arc<scribant_plugin_host::PluginHost>,
    /// Fetches previews of external links (decision 0055).
    pub(crate) previews: crate::previews::Fetcher,
    /// Checks mail domains' DNS records (spec 6.8).
    pub(crate) mail: crate::domains::MailDns,
    /// Mailgun's delivery events, if it is the relay and they are set up (decision 0102).
    pub(crate) mailgun: Option<Arc<crate::relay_events::Mailgun>>,
    /// The push relay's front, on our instance alone (decision 0143).
    pub(crate) push_front: Option<Arc<crate::push_front::PushFront>>,
    /// What the releases feed last said (decision 0189).
    pub(crate) releases: crate::releases::Watch,
    /// Whether Owners and Admins see and set the instance's backups (decision 0190).
    pub(crate) backups_in_console: bool,
    /// When this server ends, if it is a demo (decision 0198).
    pub(crate) ends_at: Option<time::OffsetDateTime>,
}

/// What one connection knows about itself.
pub(crate) struct Conn {
    pub(crate) shared: Arc<Shared>,
    /// The org the connection was opened to, from its host name.
    pub(crate) org: OrgId,
    /// The host name it was opened to.
    pub(crate) host: String,
    /// The TLS exporter value, when TLS ends at this server (spec 5.3).
    pub(crate) exporter: Option<[u8; scribant_proto::signin::EXPORTER_LEN]>,
    calls: Arc<Semaphore>,
    /// Becomes true when the connection ends, so that its background tasks stop.
    closed: watch::Sender<bool>,
    /// Becomes true when the session's device is revoked (spec 5.3).
    revoked: watch::Sender<bool>,
    /// Sync subscriptions still delivering.
    pumps: watch::Sender<usize>,
    disconnector: RefCell<Option<capnp_rpc::Disconnector<Side>>>,
}

impl Conn {
    /// Starts a call, or refuses it if the session already has the most calls in flight
    /// (spec 6.2). The call holds the permit until it returns.
    pub(crate) fn begin_call(&self) -> Result<OwnedSemaphorePermit, Error> {
        if *self.revoked.borrow() {
            return Err(Error::disconnected("this device has been revoked".into()));
        }
        Arc::clone(&self.calls)
            .try_acquire_owned()
            .map_err(|_| Error::overloaded("too many calls in flight".into()))
    }

    /// Waits until the connection ends.
    pub(crate) fn closed(&self) -> watch::Receiver<bool> {
        self.closed.subscribe()
    }

    /// Becomes true when the session's device is revoked.
    pub(crate) fn revoked(&self) -> watch::Receiver<bool> {
        self.revoked.subscribe()
    }

    /// Counts a sync subscription as delivering until the guard is dropped.
    pub(crate) fn pump(&self) -> PumpGuard {
        self.pumps.send_modify(|n| *n += 1);
        PumpGuard(self.pumps.clone())
    }

    /// Follows `registration` until the connection ends. If the device is revoked first, the
    /// session refuses further calls, its subscriptions tell their listeners
    /// (`deviceRevoked`), and the connection closes (spec 5.3).
    pub(crate) fn watch_revocation(self: &std::rc::Rc<Self>, registration: Registration) {
        let conn = std::rc::Rc::clone(self);
        let mut revoked = registration.revoked();
        let mut closed = self.closed();
        tokio::task::spawn_local(async move {
            let _registration = registration;
            tokio::select! {
                _ = revoked.wait_for(|r| *r) => {}
                _ = closed.wait_for(|c| *c) => return,
            }
            conn.revoked.send_replace(true);
            let mut pumps = conn.pumps.subscribe();
            let _ = tokio::time::timeout(REVOKED_GRACE, pumps.wait_for(|n| *n == 0)).await;
            conn.disconnect();
        });
    }

    /// Ends the connection.
    pub(crate) fn disconnect(&self) {
        let disconnector = self.disconnector.borrow_mut().take();
        if let Some(disconnector) = disconnector {
            tokio::task::spawn_local(async move {
                if let Err(error) = disconnector.await {
                    tracing::debug!(%error, "disconnecting");
                }
            });
        }
    }
}

/// Marks a sync subscription as delivering; see [`Conn::pump`].
pub(crate) struct PumpGuard(watch::Sender<usize>);

impl Drop for PumpGuard {
    fn drop(&mut self) {
        self.0.send_modify(|n| *n = n.saturating_sub(1));
    }
}

/// The capability a connection starts with. Without fuzzing it holds nothing, so it is `Copy`.
#[derive(Clone)]
#[cfg_attr(not(feature = "fuzzing"), derive(Copy))]
pub(crate) enum Bootstrap {
    /// The Gate, as every real connection.
    Gate,
    /// A signed-in session, for fuzzing as an enrolled device (decision 0003).
    #[cfg(feature = "fuzzing")]
    Session(scribant_store::PermissionContext, scribant_model::DeviceId),
}

/// Runs one connection's RPC over `incoming` frames, bootstrapped with a [`GateImpl`]. Returns
/// the outgoing frames and the future that runs the connection; it ends when the connection
/// does. Must run on a `LocalSet`.
pub(crate) fn serve(
    shared: Arc<Shared>,
    (org, host): (OrgId, String),
    exporter: Option<[u8; scribant_proto::signin::EXPORTER_LEN]>,
    incoming: impl Stream<Item = Vec<u8>> + 'static,
) -> (OutgoingFrames, impl Future<Output = ()>) {
    serve_with(shared, (org, host), exporter, incoming, Bootstrap::Gate)
}

/// [`serve`], starting with `bootstrap`.
pub(crate) fn serve_with(
    shared: Arc<Shared>,
    (org, host): (OrgId, String),
    exporter: Option<[u8; scribant_proto::signin::EXPORTER_LEN]>,
    incoming: impl Stream<Item = Vec<u8>> + 'static,
    bootstrap: Bootstrap,
) -> (OutgoingFrames, impl Future<Output = ()>) {
    let (network, outgoing) = FrameVatNetwork::new(incoming, Side::Server);
    let calls = Arc::new(Semaphore::new(shared.max_calls_in_flight));
    let conn = std::rc::Rc::new(Conn {
        shared,
        org,
        host,
        exporter,
        calls,
        closed: watch::channel(false).0,
        revoked: watch::channel(false).0,
        pumps: watch::channel(0).0,
        disconnector: RefCell::new(None),
    });
    let client = match bootstrap {
        Bootstrap::Gate => {
            let gate: gate_capnp::Client =
                capnp_rpc::new_client(GateImpl::new(std::rc::Rc::clone(&conn)));
            gate.client
        }
        #[cfg(feature = "fuzzing")]
        Bootstrap::Session(ctx, device) => {
            let session: scribant_proto::scribant_capnp::session::Client = capnp_rpc::new_client(
                session::SessionImpl::new(std::rc::Rc::clone(&conn), ctx, device),
            );
            session.client
        }
    };
    let mut rpc = RpcSystem::new(Box::new(network), Some(client));
    rpc.set_background_error_handler(|error| tracing::debug!(%error, "rpc background error"));
    *conn.disconnector.borrow_mut() = Some(rpc.get_disconnector());
    let run = async move {
        if let Err(error) = rpc.await {
            tracing::debug!(%error, "connection ended");
        }
        conn.closed.send_replace(true);
        conn.disconnector.borrow_mut().take();
    };
    (outgoing, run)
}
