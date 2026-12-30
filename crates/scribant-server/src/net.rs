//! Listening (spec 5.2, 5.3, 5.5): HTTP/1.1 with WebSocket upgrade at `/rpc`, file content at
//! `/files` (spec 5.9), health checks, and either TLS 1.3 ended here or plain HTTP behind a TLS proxy (decision 0010).

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use axum::Extension;
use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use futures::{SinkExt, StreamExt};
use hyper_util::rt::TokioIo;
use hyper_util::service::TowerToHyperService;
use scribant_model::OrgId;
use scribant_proto::signin::{EXPORTER_LABEL, EXPORTER_LEN};
use scribant_proto::wire::MAX_FRAME_BYTES;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpListener;
use tokio::sync::{Semaphore, mpsc, watch};
use tokio_rustls::TlsAcceptor;

use crate::rpc::{self, Shared};

/// How long a TLS handshake may take.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// Incoming frames a connection buffers before it stops reading its socket.
const INCOMING_FRAMES: usize = 64;

/// Unanswered pings after which a connection is dead (spec 5.5).
const MISSED_PINGS: u32 = 2;

/// What a connection knows about its transport.
#[derive(Clone, Copy)]
struct ConnInfo {
    exporter: Option<[u8; EXPORTER_LEN]>,
    /// Where the connection came from.
    peer: Option<SocketAddr>,
}

impl ConnInfo {
    /// A connection without TLS, from `peer`.
    fn plain(peer: SocketAddr) -> Self {
        Self {
            exporter: None,
            peer: Some(peer),
        }
    }
}

/// A WebSocket handed to a worker.
struct Job {
    socket: WebSocket,
    org: OrgId,
    host: String,
    exporter: Option<[u8; EXPORTER_LEN]>,
}

/// The RPC worker threads (decision 0003).
struct Workers {
    queues: Vec<mpsc::UnboundedSender<Job>>,
    next: AtomicUsize,
}

impl Workers {
    fn start(count: usize, shared: &Arc<Shared>, ping: Duration) -> std::io::Result<Self> {
        let mut queues = Vec::with_capacity(count);
        for n in 0..count {
            let (queue, mut jobs) = mpsc::unbounded_channel::<Job>();
            queues.push(queue);
            let shared = Arc::clone(shared);
            std::thread::Builder::new()
                .name(format!("rpc-worker-{n}"))
                .spawn(move || {
                    let runtime = match tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        Ok(runtime) => runtime,
                        Err(error) => {
                            tracing::error!(%error, "cannot start an RPC worker");
                            return;
                        }
                    };
                    let local = tokio::task::LocalSet::new();
                    local.block_on(&runtime, async move {
                        while let Some(job) = jobs.recv().await {
                            // Each connection is its own task, so a panic ends only it.
                            tokio::task::spawn_local(run_socket(Arc::clone(&shared), job, ping));
                        }
                    });
                    // The connections still open are dropped with the set, inside the runtime:
                    // a dropped database connection goes back to its pool through it.
                    let _inside = runtime.enter();
                    drop(local);
                })?;
        }
        Ok(Self {
            queues,
            next: AtomicUsize::new(0),
        })
    }

    fn dispatch(&self, job: Job) {
        let n = self.next.fetch_add(1, Ordering::Relaxed) % self.queues.len();
        if let Some(queue) = self.queues.get(n)
            && queue.send(job).is_err()
        {
            tracing::error!(worker = n, "an RPC worker has stopped");
        }
    }
}

async fn run_socket(shared: Arc<Shared>, job: Job, ping: Duration) {
    let (mut frames_in, incoming) = futures::channel::mpsc::channel::<Vec<u8>>(INCOMING_FRAMES);
    let (mut outgoing, connection) =
        rpc::serve(shared, (job.org, job.host), job.exporter, incoming);
    let rpc = tokio::task::spawn_local(connection);
    let (mut sink, mut stream) = job.socket.split();
    let mut ticker = tokio::time::interval(ping);
    ticker.tick().await;
    let mut unanswered = 0u32;
    loop {
        tokio::select! {
            frame = outgoing.next() => {
                let Some(frame) = frame else {
                    // The connection has ended; the peer may already be gone.
                    let _ = sink.send(Message::Close(None)).await;
                    break;
                };
                if sink.send(Message::Binary(frame.into())).await.is_err() { break }
            }
            message = stream.next() => match message {
                Some(Ok(Message::Binary(bytes))) => {
                    if frames_in.send(bytes.to_vec()).await.is_err() { break }
                }
                Some(Ok(Message::Pong(_))) => unanswered = 0,
                Some(Ok(Message::Ping(_))) => {}
                // Text frames break the protocol; Close, errors and the end of the stream end
                // the connection.
                _ => break,
            },
            _ = ticker.tick() => {
                if unanswered >= MISSED_PINGS { break }
                unanswered += 1;
                if sink.send(Message::Ping(Vec::new().into())).await.is_err() { break }
            }
        }
    }
    // Ending the incoming frames tells the RPC system the connection is gone.
    drop(frames_in);
    if let Err(error) = rpc.await {
        tracing::warn!(%error, "a connection task failed");
    }
}

#[derive(Clone)]
struct AppState {
    shared: Arc<Shared>,
    workers: Arc<Workers>,
}

/// The host name a request is for, without any port.
pub(crate) fn host(headers: &HeaderMap) -> Option<&str> {
    let host = headers.get(header::HOST)?.to_str().ok()?;
    Some(match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    })
}

async fn upgrade(
    State(state): State<AppState>,
    Extension(info): Extension<ConnInfo>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let Some(host) = host(&headers) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let org = match state.shared.store.org_for_host(host).await {
        Ok(Some(org)) => org,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(error) => {
            tracing::error!(%error, "looking up a host");
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let host = host.to_owned();
    ws.max_message_size(MAX_FRAME_BYTES)
        .max_frame_size(MAX_FRAME_BYTES)
        .on_upgrade(move |socket| async move {
            state.workers.dispatch(Job {
                socket,
                org,
                host,
                exporter: info.exporter,
            });
        })
}

/// `GET /.well-known/coldline` (spec 5.2): what a client needs before enrolling, all of it
/// public.
async fn well_known(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(host) = host(&headers) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let org = match state.shared.store.public_org(host).await {
        Ok(Some(org)) => org,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(error) => {
            tracing::error!(%error, "reading an org's public details");
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let host = host.to_ascii_lowercase();
    let body = serde_json::json!({
        "org_id": org.org,
        "name": org.name,
        "protocol_versions": [scribant_proto::PROTOCOL_VERSION],
        "websocket_url": format!("wss://{host}/rpc"),
        "files_url": format!("https://{host}/files"),
        "signing_key_fingerprint": org.signing_key.fingerprint_hex(),
    });
    (
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        body.to_string(),
    )
        .into_response()
}

async fn ready(State(state): State<AppState>) -> StatusCode {
    match state.shared.store.ping().await {
        Ok(()) => StatusCode::OK,
        Err(error) => {
            tracing::warn!(%error, "not ready");
            StatusCode::SERVICE_UNAVAILABLE
        }
    }
}

fn router(state: AppState) -> Router {
    let files = crate::files_http::routes(Arc::clone(&state.shared));
    let mailgun = state.shared.mailgun.clone();
    let push_front = state.shared.push_front.clone();
    let router = Router::new()
        .route("/rpc", get(upgrade))
        .route("/.well-known/coldline", get(well_known))
        .route("/healthz", get(|| async { "ok" }))
        .route("/readyz", get(ready))
        .with_state(state)
        .merge(files);
    let router = match mailgun {
        Some(mailgun) => router.merge(crate::relay_events::routes(mailgun)),
        None => router,
    };
    // The push relay's host name is passed to the relay, before any route (decision 0143).
    match push_front {
        Some(front) => router.layer(axum::middleware::from_fn_with_state(front, to_push_relay)),
        None => router,
    }
}

/// A request for the push relay's host name goes to the relay; any other goes on.
async fn to_push_relay(
    State(front): State<Arc<crate::push_front::PushFront>>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    if !front.is_for(host(request.headers())) {
        return next.run(request).await;
    }
    let peer = request
        .extensions()
        .get::<ConnInfo>()
        .and_then(|info| info.peer)
        .map(|peer| peer.ip());
    front.forward(request, peer).await
}

pub(crate) fn tls_builder()
-> anyhow::Result<rustls::ConfigBuilder<rustls::ServerConfig, rustls::WantsVerifier>> {
    Ok(rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])?)
}

/// TLS with the team's own certificate and key, read from PEM files.
pub(crate) fn file_acceptor(
    cert: &std::path::Path,
    key: &std::path::Path,
) -> anyhow::Result<TlsAcceptor> {
    let read = |path: &std::path::Path| {
        std::fs::read(path).with_context(|| format!("reading {}", path.display()))
    };
    let (certs, key) = crate::own_tls::read(&read(cert)?, &read(key)?)
        .with_context(|| format!("tls cert {} and key {}", cert.display(), key.display()))?;
    let mut config = tls_builder()?
        .with_no_client_auth()
        .with_single_cert(certs, key)?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(TlsAcceptor::from(Arc::new(config)))
}

/// The SMTP gateway's STARTTLS (decision 0098): the instance's certificate, as HTTPS has it,
/// with TLS 1.2 or later, since many mail servers do not speak 1.3 yet. `None` behind a TLS
/// proxy, which holds the certificate; the gateway then offers no STARTTLS.
pub(crate) fn smtp_tls(
    tls: &crate::config::Tls,
    acme: Option<&Arc<crate::acme::Certificates>>,
) -> anyhow::Result<Option<Arc<rustls::ServerConfig>>> {
    let builder = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])?
    .with_no_client_auth();
    let config = match (tls, acme) {
        (crate::config::Tls::Builtin { cert, key }, _) => {
            let read = |path: &std::path::Path| {
                std::fs::read(path).with_context(|| format!("reading {}", path.display()))
            };
            let (certs, key) =
                crate::own_tls::read(&read(cert)?, &read(key)?).with_context(|| {
                    format!("tls cert {} and key {}", cert.display(), key.display())
                })?;
            builder.with_single_cert(certs, key)?
        }
        (crate::config::Tls::Acme(_), Some(certs)) => {
            builder.with_cert_resolver(Arc::new(crate::acme::ForMail(Arc::clone(certs))))
        }
        _ => return Ok(None),
    };
    Ok(Some(Arc::new(config)))
}

/// TLS with certificates from ACME, which also answers TLS-ALPN-01 challenges.
pub(crate) fn acme_acceptor(certs: Arc<crate::acme::Certificates>) -> anyhow::Result<TlsAcceptor> {
    let mut config = tls_builder()?
        .with_no_client_auth()
        .with_cert_resolver(certs);
    config.alpn_protocols = vec![b"http/1.1".to_vec(), crate::acme::ACME_TLS_ALPN.to_vec()];
    Ok(TlsAcceptor::from(Arc::new(config)))
}

async fn serve_connection<S>(io: S, router: Router, info: ConnInfo, header_timeout: Duration)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let service = TowerToHyperService::new(router.layer(Extension(info)));
    // The header timeout runs from when the connection waits for a request, so it closes one
    // that never sends one, or sits idle after its last (hyper's timer).
    if let Err(error) = hyper::server::conn::http1::Builder::new()
        .timer(hyper_util::rt::TokioTimer::new())
        .header_read_timeout(header_timeout)
        .serve_connection(TokioIo::new(io), service)
        .with_upgrades()
        .await
    {
        tracing::debug!(%error, "HTTP connection ended");
    }
}

/// What the listener holds to, so that it never runs out of file descriptors (decision 0081).
pub(crate) struct Limits {
    /// Connections open at once; more wait in the kernel's queue.
    pub(crate) max_connections: usize,
    /// How long a request's headers, or an idle connection between requests, may take.
    pub(crate) header_timeout: Duration,
}

/// How often a peer that has gone silent is probed, so that its connection is closed.
const KEEPALIVE_IDLE: Duration = Duration::from_mins(1);
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(15);

/// The longest pause after a failed accept, and the first.
const ACCEPT_PAUSE_FIRST: Duration = Duration::from_millis(10);
const ACCEPT_PAUSE_MOST: Duration = Duration::from_secs(1);
/// A failing accept, or the connection limit, is logged at most this often.
const LOG_AT_MOST_EVERY: Duration = Duration::from_mins(1);

/// A run of failed accepts: such as running out of file descriptors, which fails every accept
/// at once until a connection closes. Each failure pauses the loop, doubling up to a second, and
/// the log hears of the run once a minute, with how many failures it did not log.
#[derive(Debug, Default)]
pub(crate) struct AcceptFailures {
    streak: u32,
    unlogged: u64,
    logged_at: Option<Instant>,
}

impl AcceptFailures {
    /// Records a failure at `now`; returns how long to pause, and whether to log it.
    pub(crate) fn failed(&mut self, now: Instant) -> (Duration, Option<u64>) {
        let pause = ACCEPT_PAUSE_FIRST
            .saturating_mul(1 << self.streak.min(10))
            .min(ACCEPT_PAUSE_MOST);
        self.streak = self.streak.saturating_add(1);
        let log = self
            .logged_at
            .is_none_or(|at| now.saturating_duration_since(at) >= LOG_AT_MOST_EVERY);
        if log {
            self.logged_at = Some(now);
            let unlogged = std::mem::take(&mut self.unlogged);
            (pause, Some(unlogged))
        } else {
            self.unlogged = self.unlogged.saturating_add(1);
            (pause, None)
        }
    }

    /// Records an accept that worked; returns how many failed in the run it ends, if any did.
    pub(crate) fn recovered(&mut self) -> Option<u32> {
        let streak = std::mem::take(&mut self.streak);
        self.unlogged = 0;
        self.logged_at = None;
        (streak > 0).then_some(streak)
    }
}

/// Probes a peer that has gone silent, so a connection whose other end vanished is closed, and
/// sends each message as soon as it is written: a reply is several small frames, and Nagle's
/// algorithm held all but the first until the client acknowledged it.
fn set_options(tcp: &tokio::net::TcpStream) {
    let keepalive = socket2::TcpKeepalive::new()
        .with_time(KEEPALIVE_IDLE)
        .with_interval(KEEPALIVE_INTERVAL);
    if let Err(error) = socket2::SockRef::from(tcp).set_tcp_keepalive(&keepalive) {
        tracing::debug!(%error, "no TCP keepalive");
    }
    if let Err(error) = tcp.set_nodelay(true) {
        tracing::debug!(%error, "no TCP_NODELAY");
    }
}

/// A running listener.
pub(crate) struct Listening {
    pub(crate) addr: SocketAddr,
    pub(crate) task: tokio::task::JoinHandle<()>,
}

/// Starts listening on `addr`, with TLS if `acceptor` is given.
pub(crate) async fn listen(
    addr: SocketAddr,
    acceptor: Option<TlsAcceptor>,
    shared: Arc<Shared>,
    workers: usize,
    ping: Duration,
    limits: Limits,
    mut shutdown: watch::Receiver<bool>,
) -> anyhow::Result<Listening> {
    let workers = Arc::new(Workers::start(workers, &shared, ping)?);
    let router = router(AppState { shared, workers });
    let listener = TcpListener::bind(addr).await?;
    let addr = listener.local_addr()?;
    let Limits {
        max_connections,
        header_timeout,
    } = limits;
    let open = Arc::new(Semaphore::new(max_connections));
    let task = tokio::spawn(async move {
        let mut failures = AcceptFailures::default();
        let mut full_logged: Option<Instant> = None;
        loop {
            // At the limit, the next connection waits in the kernel's queue until one closes.
            if open.available_permits() == 0
                && full_logged.is_none_or(|at| at.elapsed() >= LOG_AT_MOST_EVERY)
            {
                tracing::warn!(max_connections, "at the connection limit; new ones wait");
                full_logged = Some(Instant::now());
            }
            let permit = tokio::select! {
                permit = Arc::clone(&open).acquire_owned() => match permit {
                    Ok(permit) => permit,
                    Err(_) => break,
                },
                _ = shutdown.wait_for(|stop| *stop) => break,
            };
            let accepted = tokio::select! {
                accepted = listener.accept() => accepted,
                _ = shutdown.wait_for(|stop| *stop) => break,
            };
            let (tcp, peer) = match accepted {
                Ok(accepted) => {
                    if let Some(failed) = failures.recovered() {
                        tracing::info!(failed, "accepting connections again");
                    }
                    accepted
                }
                Err(error) => {
                    // Running out of file descriptors fails every accept at once: pause, and
                    // log the run once a minute, not each failure.
                    let (pause, log) = failures.failed(Instant::now());
                    if let Some(unlogged) = log {
                        tracing::warn!(%error, unlogged, "accepting a connection");
                    }
                    drop(permit);
                    tokio::select! {
                        () = tokio::time::sleep(pause) => {}
                        _ = shutdown.wait_for(|stop| *stop) => break,
                    }
                    continue;
                }
            };
            set_options(&tcp);
            let router = router.clone();
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                // Held while the connection is open.
                let _open = permit;
                let Some(acceptor) = acceptor else {
                    serve_connection(tcp, router, ConnInfo::plain(peer), header_timeout).await;
                    return;
                };
                let tls = match tokio::time::timeout(HANDSHAKE_TIMEOUT, acceptor.accept(tcp)).await
                {
                    Ok(Ok(tls)) => tls,
                    Ok(Err(error)) => {
                        tracing::debug!(%error, %peer, "TLS handshake failed");
                        return;
                    }
                    Err(_) => {
                        tracing::debug!(%peer, "TLS handshake timed out");
                        return;
                    }
                };
                // A TLS-ALPN-01 validation only needs the handshake (RFC 8737).
                if tls.get_ref().1.alpn_protocol() == Some(crate::acme::ACME_TLS_ALPN) {
                    return;
                }
                let mut exporter = [0u8; EXPORTER_LEN];
                if let Err(error) =
                    tls.get_ref()
                        .1
                        .export_keying_material(&mut exporter, EXPORTER_LABEL, None)
                {
                    tracing::warn!(%error, "no TLS exporter");
                    return;
                }
                serve_connection(
                    tls,
                    router,
                    ConnInfo {
                        exporter: Some(exporter),
                        peer: Some(peer),
                    },
                    header_timeout,
                )
                .await;
            });
        }
    });
    Ok(Listening { addr, task })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_accepts_pause_longer_each_time_and_log_once_a_minute() {
        let mut f = AcceptFailures::default();
        let start = Instant::now();
        let mut pauses = Vec::new();
        let mut logged = Vec::new();
        for i in 0..1_000u64 {
            let (pause, log) = f.failed(start + Duration::from_millis(i));
            pauses.push(pause);
            logged.extend(log);
        }
        assert_eq!(pauses[0], ACCEPT_PAUSE_FIRST);
        assert_eq!(pauses[1], ACCEPT_PAUSE_FIRST * 2);
        assert_eq!(pauses.last(), Some(&ACCEPT_PAUSE_MOST));
        assert!(pauses.windows(2).all(|w| w[0] <= w[1]));
        // A thousand failures in a second: logged once.
        assert_eq!(logged, [0]);
        // A minute on, logged again, with how many were not.
        let (_, log) = f.failed(start + LOG_AT_MOST_EVERY);
        assert_eq!(log, Some(999));
        assert_eq!(f.recovered(), Some(1_001));
        assert_eq!(f.recovered(), None);
        // A new run starts afresh.
        assert_eq!(
            f.failed(start + LOG_AT_MOST_EVERY),
            (ACCEPT_PAUSE_FIRST, Some(0))
        );
    }
}
