//! Light devices: enrolled and signed in like any other, each with its own connection and sync
//! subscription, holding the scopes the client core holds, and acting through the same calls;
//! but keeping nothing on disk. 200 client cores in one process wait on SQLite's one memory
//! lock far more than on the server, so most people are light, and a few run the whole core.
//!
//! Cap'n Proto's clients stay on the thread that made them, so the devices live on a few
//! threads of their own, each running many, and the test talks to each through a channel.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use capnp_rpc::RpcSystem;
use capnp_rpc::rpc_twoparty_capnp::Side;
use futures::{SinkExt as _, StreamExt as _};
use p256::ecdsa::signature::Signer as _;
use p256::ecdsa::{Signature, SigningKey};
use scribant_model::{DeviceId, MutationId, ObjectId, OrgId, builtin};
use scribant_proto::convert;
use scribant_proto::scribant_capnp::{
    action_result, apps, gate, presence, presence_listener, session, sync_handle, sync_listener,
};
use scribant_proto::signin::{EXPORTER_LABEL, EXPORTER_LEN, enrol_message, sign_in_message};
use scribant_proto::wire::FrameVatNetwork;
use sha2::Digest as _;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;

use super::people::PATIENCE;

/// How many threads the light devices share.
const THREADS: usize = 4;

/// Where a light device connects, and as whom.
#[derive(Clone)]
pub struct Instance {
    pub addr: std::net::SocketAddr,
    pub host: String,
    pub org: OrgId,
    pub roots: Vec<Vec<u8>>,
}

/// The threads the light devices run on.
pub struct Threads(Vec<mpsc::UnboundedSender<Job>>);

type Job = Box<dyn FnOnce() + Send>;

impl Threads {
    pub fn start() -> Self {
        Self(
            (0..THREADS)
                .map(|n| {
                    let (jobs, mut waiting) = mpsc::unbounded_channel::<Job>();
                    std::thread::Builder::new()
                        .name(format!("light-{n}"))
                        .spawn(move || {
                            let runtime = tokio::runtime::Builder::new_current_thread()
                                .enable_all()
                                .build()
                                .unwrap();
                            let local = tokio::task::LocalSet::new();
                            local.block_on(&runtime, async move {
                                while let Some(job) = waiting.recv().await {
                                    job();
                                }
                            });
                        })
                        .unwrap();
                    jobs
                })
                .collect(),
        )
    }

    fn run(&self, on: usize, job: Job) {
        self.0[on % self.0.len()].send(job).unwrap();
    }
}

enum Command {
    Act {
        app: &'static str,
        name: &'static str,
        input: String,
        answer: oneshot::Sender<Result<(), String>>,
    },
    Search {
        text: String,
        answer: oneshot::Sender<Result<(), String>>,
    },
    AddScope(ObjectId),
    /// Watches a container's presence, as the app does for the one it shows.
    Watch(ObjectId),
    Reconnect(oneshot::Sender<Result<(), String>>),
    Stop,
}

/// What the device and the test share.
#[derive(Default)]
struct Shared {
    /// The newest sequence number the device has applied, to resume from.
    cursor: AtomicU64,
    /// When each message reached the device.
    seen: Mutex<HashMap<String, Instant>>,
    /// Why the server ended the device's sync, if it did.
    ended: Mutex<Option<String>>,
    /// When each presence watch was sent and how long it took to be answered, and how many
    /// are not answered yet.
    watches: Mutex<Vec<(Instant, std::time::Duration)>>,
    watching: AtomicU64,
}

pub struct Device {
    index: usize,
    key: SigningKey,
    shared: Arc<Shared>,
    commands: Mutex<Option<mpsc::UnboundedSender<Command>>>,
}

impl Device {
    pub fn new(index: usize) -> Self {
        let seed = sha2::Sha256::digest(format!("light device {index}"));
        Self {
            index,
            key: SigningKey::from_slice(&seed).unwrap(),
            shared: Arc::default(),
            commands: Mutex::new(None),
        }
    }

    /// Enrols the device with `code`, signs in, and syncs `scopes`; returns when it has caught
    /// up.
    pub async fn enrol(
        &self,
        threads: &Threads,
        instance: &Instance,
        code: String,
        name: String,
        scopes: Vec<ObjectId>,
    ) -> Result<(), String> {
        let (commands, receiving) = mpsc::unbounded_channel();
        let (ready, readied) = oneshot::channel();
        let (shared, key, instance) =
            (Arc::clone(&self.shared), self.key.clone(), instance.clone());
        threads.run(
            self.index,
            Box::new(move || {
                tokio::task::spawn_local(run(
                    instance, key, code, name, scopes, shared, receiving, ready,
                ));
            }),
        );
        *self.commands.lock().unwrap() = Some(commands);
        readied.await.map_err(|_| "the device stopped".to_owned())?
    }

    fn send(&self, command: Command) -> Result<(), String> {
        self.commands
            .lock()
            .unwrap()
            .as_ref()
            .ok_or("the device is not running")?
            .send(command)
            .map_err(|_| "the device stopped".to_owned())
    }

    /// Runs `name` of `app` with `input`, as the client core sends an action from its outbox;
    /// returns once the server has answered.
    pub async fn act(
        &self,
        app: &'static str,
        name: &'static str,
        input: &serde_json::Value,
    ) -> Result<(), String> {
        let (answer, answered) = oneshot::channel();
        self.send(Command::Act {
            app,
            name,
            input: input.to_string(),
            answer,
        })?;
        answered
            .await
            .map_err(|_| "the device stopped".to_owned())?
    }

    pub async fn search(&self, text: String) -> Result<(), String> {
        let (answer, answered) = oneshot::channel();
        self.send(Command::Search { text, answer })?;
        answered
            .await
            .map_err(|_| "the device stopped".to_owned())?
    }

    /// Starts keeping a container, as the core does when its user joins a channel.
    pub fn add_scope(&self, container: ObjectId) -> Result<(), String> {
        self.send(Command::AddScope(container))
    }

    /// Shows a container: the device watches who is online in it.
    pub fn watch(&self, container: ObjectId) -> Result<(), String> {
        self.send(Command::Watch(container))
    }

    /// Drops the connection and makes another, catching up from where the device was.
    pub async fn reconnect(&self) -> Result<(), String> {
        let (answer, answered) = oneshot::channel();
        self.send(Command::Reconnect(answer))?;
        answered
            .await
            .map_err(|_| "the device stopped".to_owned())?
    }

    pub fn stop(&self) {
        if let Some(commands) = self.commands.lock().unwrap().take() {
            let _ = commands.send(Command::Stop);
        }
    }

    /// The newest sequence number the device has applied.
    pub fn cursor(&self) -> u64 {
        self.shared.cursor.load(Ordering::SeqCst)
    }

    /// When `message` reached the device, if it has.
    pub fn seen(&self, message: &str) -> Option<Instant> {
        self.shared.seen.lock().unwrap().remove(message)
    }

    /// Forgets messages that reached the device before `before`: nobody waits for them now.
    pub fn forget_seen(&self, before: Instant) {
        self.shared
            .seen
            .lock()
            .unwrap()
            .retain(|_, at| *at >= before);
    }

    /// When each presence watch was sent and how long it took to be answered, and how many
    /// still wait.
    pub fn watches(&self) -> (Vec<(Instant, std::time::Duration)>, u64) {
        (
            std::mem::take(&mut *self.shared.watches.lock().unwrap()),
            self.shared.watching.load(Ordering::SeqCst),
        )
    }

    /// Why the server ended the device's sync, if it did.
    pub fn ended(&self) -> Option<String> {
        self.shared.ended.lock().unwrap().clone()
    }
}

/// A device's connection: its session and sync, and the tasks that carry it.
struct Connection {
    session: session::Client,
    apps: apps::Client,
    sync: sync_handle::Client,
    presence: presence::Client,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

#[allow(clippy::too_many_arguments, reason = "what a device starts with")]
async fn run(
    instance: Instance,
    key: SigningKey,
    code: String,
    name: String,
    mut scopes: Vec<ObjectId>,
    shared: Arc<Shared>,
    mut commands: mpsc::UnboundedReceiver<Command>,
    ready: oneshot::Sender<Result<(), String>>,
) {
    let started = async {
        let (gate, tasks, exporter) = open(&instance).await?;
        let nonce = challenge(&gate).await?;
        let signature: Signature = key.sign(&enrol_message(instance.org, &nonce, &exporter));
        let mut request = gate.enrol_request();
        {
            let mut p = request.get();
            p.set_code(code.as_str());
            p.set_public_key(key.verifying_key().to_sec1_point(false).as_bytes());
            p.set_name(format!("{name}'s Mac").as_str());
            p.set_platform("macos");
            p.set_key_kind("hardware");
            p.set_signature(signature.to_der().as_bytes());
        }
        let enrolled = request.send().promise.await.map_err(text)?;
        let device = DeviceId::from_uuid(
            convert::uuid(
                enrolled
                    .get()
                    .map_err(text)?
                    .get_device_id()
                    .map_err(text)?,
            )
            .map_err(text)?,
        );
        let connection = sign_in(
            &instance, &key, device, &scopes, &shared, gate, tasks, &exporter,
        )
        .await?;
        Ok::<_, String>((device, connection))
    }
    .await;
    let mut watching: Option<ObjectId> = None;
    let (device, mut connection) = match started {
        Ok(started) => {
            let _ = ready.send(Ok(()));
            started
        }
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    while let Some(command) = commands.recv().await {
        match command {
            Command::Act {
                app,
                name,
                input,
                answer,
            } => {
                let _ = answer.send(act(&connection.apps, app, name, &input).await);
            }
            Command::Search {
                text: words,
                answer,
            } => {
                let mut request = connection.session.search_request();
                {
                    let mut r = request.get().init_request();
                    r.set_text(words.as_str());
                    r.set_limit(20);
                }
                let _ = answer.send(request.send().promise.await.map(drop).map_err(text));
            }
            Command::AddScope(container) => {
                scopes.push(container);
                let mut request = connection.sync.add_scope_request();
                request
                    .get()
                    .init_scope()
                    .set_container(container.as_uuid().as_bytes());
                // Answered as the scope's objects come; the device does not wait for them.
                let promise = request.send().promise;
                tokio::task::spawn_local(async move {
                    let _ = promise.await;
                });
            }
            Command::Watch(container) => {
                watching = Some(container);
                start_watch(&connection.presence, container, &shared);
            }
            Command::Reconnect(answer) => {
                drop(connection);
                let reconnected = async {
                    let (gate, tasks, exporter) = open(&instance).await?;
                    let again = sign_in(
                        &instance, &key, device, &scopes, &shared, gate, tasks, &exporter,
                    )
                    .await?;
                    if let Some(container) = watching {
                        start_watch(&again.presence, container, &shared);
                    }
                    Ok::<_, String>(again)
                }
                .await;
                match reconnected {
                    Ok(again) => {
                        connection = again;
                        let _ = answer.send(Ok(()));
                    }
                    Err(error) => {
                        let _ = answer.send(Err(error));
                        return;
                    }
                }
            }
            Command::Stop => return,
        }
    }
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Opens TLS and a WebSocket to the server, and the RPC system over it.
async fn open(
    instance: &Instance,
) -> Result<
    (
        gate::Client,
        Vec<tokio::task::JoinHandle<()>>,
        [u8; EXPORTER_LEN],
    ),
    String,
> {
    let tcp = tokio::net::TcpStream::connect(instance.addr)
        .await
        .map_err(text)?;
    let mut roots = rustls::RootCertStore::empty();
    for root in &instance.roots {
        roots
            .add(rustls_pki_types::CertificateDer::from(root.clone()))
            .map_err(text)?;
    }
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])
    .map_err(text)?
    .with_root_certificates(roots)
    .with_no_client_auth();
    let name = rustls_pki_types::ServerName::try_from(instance.host.clone()).map_err(text)?;
    let tls = tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect(name, tcp)
        .await
        .map_err(text)?;
    let mut exporter = [0u8; EXPORTER_LEN];
    tls.get_ref()
        .1
        .export_keying_material(&mut exporter, EXPORTER_LABEL, None)
        .map_err(text)?;
    let mut request = format!("wss://{}/rpc", instance.host)
        .into_client_request()
        .map_err(text)?;
    request
        .headers_mut()
        .insert("host", instance.host.parse().map_err(text)?);
    let (ws, _) = tokio_tungstenite::client_async(request, tls)
        .await
        .map_err(text)?;
    let (mut sink, stream) = ws.split();
    let incoming = stream.filter_map(|m| async move {
        match m {
            Ok(Message::Binary(bytes)) => Some(bytes.to_vec()),
            _ => None,
        }
    });
    let (network, mut outgoing) = FrameVatNetwork::new(incoming, Side::Client);
    let mut rpc = RpcSystem::new(Box::new(network), None);
    let gate: gate::Client = rpc.bootstrap(Side::Server);
    let tasks = vec![
        tokio::task::spawn_local(async move {
            let _ = rpc.await;
        }),
        tokio::task::spawn_local(async move {
            while let Some(frame) = outgoing.next().await {
                if sink.send(Message::Binary(frame.into())).await.is_err() {
                    break;
                }
            }
            let _ = sink.close().await;
        }),
    ];
    Ok((gate, tasks, exporter))
}

/// Starts watching a container's presence, as the app does for the one it shows, without
/// waiting: the server's answer is timed apart from what the device waits for.
fn start_watch(presence: &presence::Client, container: ObjectId, shared: &Arc<Shared>) {
    let mut request = presence.watch_request();
    request.get().set_container(container.as_uuid().as_bytes());
    let promise = request.send().promise;
    let shared = Arc::clone(shared);
    shared.watching.fetch_add(1, Ordering::SeqCst);
    let sent = Instant::now();
    tokio::task::spawn_local(async move {
        let answered = promise.await.is_ok();
        shared.watching.fetch_sub(1, Ordering::SeqCst);
        if answered {
            shared.watches.lock().unwrap().push((sent, sent.elapsed()));
        }
    });
}

async fn challenge(gate: &gate::Client) -> Result<Vec<u8>, String> {
    let mut request = gate.challenge_request();
    request.get().set_client_nonce(&nonce());
    let challenge = request.send().promise.await.map_err(text)?;
    Ok(challenge
        .get()
        .map_err(text)?
        .get_nonce()
        .map_err(text)?
        .to_vec())
}

/// A nonce of the client's: two new UUIDs' worth, unlike any before.
fn nonce() -> [u8; 32] {
    let mut nonce = [0u8; 32];
    nonce[..16].copy_from_slice(MutationId::generate().as_uuid().as_bytes());
    nonce[16..].copy_from_slice(MutationId::generate().as_uuid().as_bytes());
    nonce
}

/// Signs in as `device` and syncs `scopes` from where the device was; returns once caught up.
#[allow(clippy::too_many_arguments, reason = "what signing in takes")]
async fn sign_in(
    instance: &Instance,
    key: &SigningKey,
    device: DeviceId,
    scopes: &[ObjectId],
    shared: &Arc<Shared>,
    gate: gate::Client,
    tasks: Vec<tokio::task::JoinHandle<()>>,
    exporter: &[u8],
) -> Result<Connection, String> {
    let nonce = challenge(&gate).await?;
    let signature: Signature = key.sign(&sign_in_message(instance.org, device, &nonce, exporter));
    let mut request = gate.authenticate_request();
    {
        let mut p = request.get();
        p.set_device_id(device.as_uuid().as_bytes());
        p.set_signature(signature.to_der().as_bytes());
        let mut client = p.init_client();
        client.set_platform("macos");
        client.set_version("load");
    }
    let response = request.send().promise.await.map_err(text)?;
    let session = response.get().map_err(text)?.get_session().map_err(text)?;

    let caught_up = Rc::new(tokio::sync::Notify::new());
    let listener: sync_listener::Client = capnp_rpc::new_client(Listener {
        shared: Arc::clone(shared),
        caught_up: Rc::clone(&caught_up),
        live: RefCell::new(false),
    });
    let mut request = session.sync_request();
    {
        let mut p = request.get();
        p.set_cursor(shared.cursor.load(Ordering::SeqCst));
        let mut list = p
            .reborrow()
            .init_scopes(u32::try_from(scopes.len() + 1).unwrap_or(0));
        list.reborrow().get(0).set_own(());
        for (at, container) in scopes.iter().enumerate() {
            list.reborrow()
                .get(u32::try_from(at + 1).unwrap_or(0))
                .set_container(container.as_uuid().as_bytes());
        }
        p.set_listener(listener);
    }
    let notified = caught_up.notified();
    let sync = request
        .send()
        .promise
        .await
        .map_err(text)?
        .get()
        .map_err(text)?
        .get_handle()
        .map_err(text)?;
    tokio::time::timeout(PATIENCE, notified)
        .await
        .map_err(|_| "the device never caught up".to_owned())?;

    // Online, as the app is once connected.
    let mut request = session.presence_request();
    request
        .get()
        .set_listener(capnp_rpc::new_client::<presence_listener::Client, _>(
            Presence,
        ));
    let presence = request
        .send()
        .promise
        .await
        .map_err(text)?
        .get()
        .map_err(text)?
        .get_presence()
        .map_err(text)?;
    let apps = session
        .apps_request()
        .send()
        .promise
        .await
        .map_err(text)?
        .get()
        .map_err(text)?
        .get_apps()
        .map_err(text)?;
    Ok(Connection {
        session,
        apps,
        sync,
        presence,
        tasks,
    })
}

async fn act(apps: &apps::Client, app: &str, name: &str, input: &str) -> Result<(), String> {
    let mut request = apps.act_request();
    {
        let mut p = request.get();
        p.set_id(MutationId::generate().as_uuid().as_bytes());
        p.set_app(app);
        p.set_name(name);
        p.set_input(input);
    }
    let response = request.send().promise.await.map_err(text)?;
    let result = response.get().map_err(text)?.get_result().map_err(text)?;
    match result.which().map_err(text)? {
        action_result::Which::Done(_) => Ok(()),
        action_result::Which::NotFound(()) => Err(format!("{name}: not found")),
        action_result::Which::Denied(why) => Err(format!(
            "{name}: denied {:?}",
            why.ok().and_then(|w| w.to_string().ok())
        )),
        action_result::Which::OutOfScope(why) => Err(format!(
            "{name}: out of scope {:?}",
            why.ok().and_then(|w| w.to_string().ok())
        )),
        action_result::Which::Invalid(why) => Err(format!(
            "{name}: invalid {:?}",
            why.ok().map(|w| w
                .iter()
                .filter_map(|t| t.ok()?.to_string().ok())
                .collect::<Vec<_>>())
        )),
        action_result::Which::Conflict(_) => Err(format!("{name}: conflict")),
        action_result::Which::Refused(why) => Err(format!(
            "{name}: refused {:?}",
            why.ok().and_then(|w| w.to_string().ok())
        )),
        action_result::Which::Failed(()) => {
            Err(format!("{name}: the server could not complete it"))
        }
    }
}

/// What the server sends the device: it notes when messages arrive, and where it is.
struct Listener {
    shared: Arc<Shared>,
    caught_up: Rc<tokio::sync::Notify>,
    /// Whether it has caught up once: after that, everything that arrives is new.
    live: RefCell<bool>,
}

impl Listener {
    fn arrived(&self, id: &[u8], kind: &str) {
        if kind != builtin::chat_message().as_str() {
            return;
        }
        if let Ok(id) = convert::uuid(id) {
            self.shared
                .seen
                .lock()
                .unwrap()
                .entry(ObjectId::from_uuid(id).to_string())
                .or_insert_with(Instant::now);
        }
    }

    fn reached(&self, seq: u64) {
        self.shared.cursor.fetch_max(seq, Ordering::SeqCst);
    }
}

impl sync_listener::Server for Listener {
    async fn directory(
        self: Rc<Self>,
        _params: sync_listener::DirectoryParams,
    ) -> Result<(), capnp::Error> {
        Ok(())
    }

    async fn resync(
        self: Rc<Self>,
        params: sync_listener::ResyncParams,
    ) -> Result<(), capnp::Error> {
        let p = params.get()?;
        for o in p.get_objects()? {
            self.arrived(o.get_id()?, o.get_type()?.to_str()?);
        }
        Ok(())
    }

    async fn events(
        self: Rc<Self>,
        params: sync_listener::EventsParams,
    ) -> Result<(), capnp::Error> {
        let p = params.get()?;
        for e in p.get_events()? {
            if e.has_object() {
                let o = e.get_object()?;
                self.arrived(o.get_id()?, o.get_type()?.to_str()?);
            }
        }
        self.reached(p.get_up_to());
        Ok(())
    }

    async fn access_changed(
        self: Rc<Self>,
        _params: sync_listener::AccessChangedParams,
    ) -> Result<(), capnp::Error> {
        Ok(())
    }

    async fn caught_up(
        self: Rc<Self>,
        params: sync_listener::CaughtUpParams,
        _results: sync_listener::CaughtUpResults,
    ) -> Result<(), capnp::Error> {
        self.reached(params.get()?.get_seq());
        if !self.live.replace(true) {
            self.caught_up.notify_one();
        }
        Ok(())
    }

    async fn ended(
        self: Rc<Self>,
        params: sync_listener::EndedParams,
        _results: sync_listener::EndedResults,
    ) -> Result<(), capnp::Error> {
        *self.shared.ended.lock().unwrap() =
            Some(params.get()?.get_reason()?.to_string().unwrap_or_default());
        Ok(())
    }

    async fn device_revoked(
        self: Rc<Self>,
        _params: sync_listener::DeviceRevokedParams,
        _results: sync_listener::DeviceRevokedResults,
    ) -> Result<(), capnp::Error> {
        *self.shared.ended.lock().unwrap() = Some("revoked".into());
        Ok(())
    }

    async fn held(
        self: Rc<Self>,
        _params: sync_listener::HeldParams,
        mut results: sync_listener::HeldResults,
    ) -> Result<(), capnp::Error> {
        // It keeps nothing: the server sends again whatever it asks about.
        results.get().init_objects(0);
        Ok(())
    }
}

/// Presence, which the device takes and lets go.
struct Presence;

impl presence_listener::Server for Presence {
    async fn changed(
        self: Rc<Self>,
        _params: presence_listener::ChangedParams,
    ) -> Result<(), capnp::Error> {
        Ok(())
    }

    async fn ended(
        self: Rc<Self>,
        _params: presence_listener::EndedParams,
    ) -> Result<(), capnp::Error> {
        Ok(())
    }
}
