//! A real PostgreSQL (CLAUDE.md: storage is never mocked), a server running in-process, and a
//! test client that signs in and syncs over a WebSocket as the client core will.
//!
//! One PostgreSQL 18 container serves a whole test binary. Each test gets a fresh database
//! owned by an ordinary role, `scribant`, with the audit schema installed as an administrator
//! would.

#![allow(
    dead_code,
    unreachable_pub,
    missing_docs,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::missing_panics_doc,
    clippy::too_many_lines,
    reason = "test support code"
)]

pub mod dns;

use std::cell::RefCell;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use capnp_rpc::RpcSystem;
use capnp_rpc::rpc_twoparty_capnp::Side;
use futures::{SinkExt, StreamExt};
use p256::ecdsa::signature::Signer as _;
use p256::ecdsa::{Signature, SigningKey};
use scribant_model::{
    DeviceId, EnrolmentCode, KeyKind, Namespace, ObjectId, Platform, PrincipalId, PublicKey,
};
use scribant_proto::convert;
use scribant_proto::scribant_capnp::{gate, objects, session, sync_handle, sync_listener};
use scribant_proto::signin::{
    EXPORTER_LABEL, EXPORTER_LEN, enrol_message, server_proof_message, sign_in_message,
};
use scribant_proto::wire::FrameVatNetwork;
use scribant_server::secrets::MasterKey;
use scribant_server::{Config, Server, Tls};
use scribant_store::{NewEnrolment, PermissionContext, Store};
use sqlx::{Connection as _, PgConnection};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, ImageExt};
use testcontainers_modules::postgres::Postgres;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::OnceCell;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

static POSTGRES: OnceCell<(ContainerAsync<Postgres>, String)> = OnceCell::const_new();
static NEXT: AtomicU32 = AtomicU32::new(0);

/// How long the client waits for anything.
/// Generous, since every wait ends as soon as what it waits for happens: CI runs three test
/// binaries at a time beside another runner's build, on a VM of six cores (decision 0095).
pub const PATIENCE: Duration = Duration::from_mins(1);

/// Removes the container once this test process has ended (see the store's tests).
fn reap_on_exit(container: &str) {
    let script = format!(
        "trap '' INT TERM HUP; while kill -0 {pid} 2>/dev/null; do sleep 1; done; docker rm -f -v {container} >/dev/null 2>&1",
        pid = std::process::id()
    );
    #[allow(
        clippy::zombie_processes,
        reason = "the reaper must outlive the test process"
    )]
    std::process::Command::new("sh")
        .arg("-c")
        .arg(script)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("starting the container reaper");
}

async fn postgres() -> &'static str {
    let (_, base) = POSTGRES
        .get_or_init(|| async {
            // Every test starts its own server, whose pool holds up to 16 connections, and the
            // tests run at once against this one database server: its default of 100 runs out,
            // and a server refused a connection answers 503.
            let container = Postgres::default()
                .with_tag("18-alpine")
                .with_cmd(["postgres", "-c", "max_connections=500"])
                .start()
                .await
                .expect("starting PostgreSQL in Docker");
            reap_on_exit(container.id());
            let host = container.get_host().await.expect("container host");
            let port = container
                .get_host_port_ipv4(5432)
                .await
                .expect("container port");
            let base = format!("postgres://postgres:postgres@{host}:{port}");
            let mut admin = PgConnection::connect(&format!("{base}/postgres"))
                .await
                .expect("connecting as superuser");
            sqlx::raw_sql("CREATE ROLE scribant LOGIN PASSWORD 'scribant'")
                .execute(&mut admin)
                .await
                .expect("creating role");
            (container, base)
        })
        .await;
    base
}

/// A new, empty database owned by the server's role, with nothing installed; returns the
/// server's URL for it.
#[allow(
    dead_code,
    reason = "not every test binary restores into an empty database"
)]
pub async fn empty_database() -> String {
    let base = postgres().await;
    let name = format!(
        "s{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    );
    let mut admin = PgConnection::connect(&format!("{base}/postgres"))
        .await
        .expect("connecting as superuser");
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "CREATE DATABASE {name} OWNER scribant"
    )))
    .execute(&mut admin)
    .await
    .expect("creating database");
    let app = base.replacen("postgres:postgres@", "scribant:scribant@", 1);
    format!("{app}/{name}")
}

/// The superuser's URL for the database at the server's `url`.
#[allow(dead_code, reason = "not every test binary needs the administrator")]
pub fn admin_url(url: &str) -> String {
    url.replacen("scribant:scribant@", "postgres:postgres@", 1)
}

async fn fresh_database() -> String {
    let url = empty_database().await;
    scribant_store::install_audit(&admin_url(&url), "scribant")
        .await
        .expect("installing the audit schema");
    url
}

#[allow(dead_code, reason = "only the tests that use S3")]
pub const BUCKET: &str = "scribant";
#[allow(dead_code, reason = "only the tests that use S3")]
pub const ACCESS_KEY: &str = "scribanttest";
#[allow(dead_code, reason = "only the tests that use S3")]
pub const SECRET_KEY: &str = "a-test-secret-key-long-enough";

/// `SeaweedFS` with its S3 API, one identity and an empty bucket; returns it and its URL.
#[allow(dead_code, reason = "only the tests that use S3")]
pub async fn seaweedfs() -> (
    testcontainers::ContainerAsync<testcontainers::GenericImage>,
    String,
) {
    let identities = serde_json::json!({
        "identities": [{
            "name": "scribant",
            "credentials": [{ "accessKey": ACCESS_KEY, "secretKey": SECRET_KEY }],
            "actions": ["Admin", "Read", "Write", "List", "Tagging"]
        }]
    });
    let container = testcontainers::GenericImage::new("chrislusf/seaweedfs", "4.53")
        .with_exposed_port(testcontainers::core::IntoContainerPort::tcp(8333))
        .with_wait_for(testcontainers::core::WaitFor::message_on_stderr(
            "Starting S3 API Server",
        ))
        .with_copy_to("/etc/s3.json", identities.to_string().into_bytes())
        .with_cmd([
            "server",
            "-dir=/data",
            "-s3",
            "-s3.port=8333",
            "-s3.config=/etc/s3.json",
        ])
        .start()
        .await
        .expect("starting SeaweedFS in Docker");
    let made = weed(&container, &format!("s3.bucket.create -name {BUCKET}")).await;
    assert!(made.contains("created bucket"), "{made}");
    let port = container.get_host_port_ipv4(8333).await.unwrap();
    (container, format!("http://127.0.0.1:{port}"))
}

/// The output of a `weed shell` command, tried until the cluster answers.
#[allow(dead_code, reason = "only the tests that use S3")]
pub async fn weed(
    container: &testcontainers::ContainerAsync<testcontainers::GenericImage>,
    command: &str,
) -> String {
    let script = format!("echo '{command}' | weed shell");
    for _ in 0..60 {
        let mut run = container
            .exec(testcontainers::core::ExecCommand::new([
                "sh",
                "-c",
                script.as_str(),
            ]))
            .await
            .unwrap();
        let mut out = run.stdout_to_vec().await.unwrap();
        out.extend(run.stderr_to_vec().await.unwrap());
        let out = String::from_utf8_lossy(&out).into_owned();
        if !out.contains("connection refused") && !out.contains("no master") {
            return out;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    panic!("weed shell never answered {command:?}");
}

#[allow(dead_code, reason = "only the tests that use S3")]
/// The file of the S3 secret key, readable only by its owner, in `dir`.
pub fn s3_secret(dir: &std::path::Path) -> std::path::PathBuf {
    let secret = dir.join("s3-secret");
    std::fs::write(&secret, format!("{SECRET_KEY}\n")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    secret
}

pub const TEST_TYPES: &str = r#"
[type."test.box"]
version = 1
parents = ["coldline.space", "test.box"]
capabilities = { container = [] }

[type."test.box".fields]
name = { kind = "text", required = true, max = 100 }

[type."test.note"]
version = 1
parents = ["test.box"]

[type."test.note".fields]
text = { kind = "markdown" }
"#;

/// The transport a world's server uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// TLS 1.3 ended by the server.
    Tls,
    /// Plain HTTP, as behind a TLS proxy.
    Proxy,
}

/// One org with a space, Ada its Owner, and Ben, a member with one device; and a server.
pub struct World {
    pub store: Store,
    pub server: Option<Server>,
    pub host: String,
    pub mode: Mode,
    pub ada: PermissionContext,
    pub ben: PermissionContext,
    pub space: ObjectId,
    pub ben_device: DeviceId,
    pub ben_key: SigningKey,
    /// The org's signing key, as a client pins it at enrolment.
    pub org_key: PublicKey,
    /// Ada's first enrolment code, from setup.
    pub ada_code: EnrolmentCode,
    /// The server's certificate, in TLS mode.
    pub cert: Option<Vec<u8>>,
    /// The instance's master key, for making another org as `scribant setup` would.
    pub master: MasterKey,
    /// The database, as a superuser, to change what the server's role cannot.
    pub admin_url: String,
    _dir: TempDir,
}

/// A directory removed on drop.
pub struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn key(seed: u8) -> SigningKey {
    SigningKey::from_slice(&[seed; 32]).unwrap()
}

pub fn public(key: &SigningKey) -> PublicKey {
    PublicKey::from_sec1(key.verifying_key().to_sec1_point(false).as_bytes()).unwrap()
}

pub async fn world(mode: Mode) -> World {
    world_with(mode, |_| {}).await
}

pub async fn world_with(mode: Mode, adjust: impl FnOnce(&mut Config)) -> World {
    let url = fresh_database().await;
    let store = Store::connect(&url).await.unwrap();
    let host = format!("acme-{}.example", NEXT.fetch_add(1, Ordering::SeqCst));
    let dir = std::env::temp_dir().join(format!(
        "scribant-server-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let master_key_file = dir.join("master.key");
    let passphrase_file = dir.join("passphrase");
    std::fs::write(&passphrase_file, "a test passphrase, long enough").unwrap();
    std::fs::set_permissions(
        &passphrase_file,
        std::os::unix::fs::PermissionsExt::from_mode(0o600),
    )
    .unwrap();
    let master = MasterKey::create(
        &master_key_file,
        &scribant_server::secrets::Passphrase::read(&passphrase_file).unwrap(),
    )
    .unwrap();
    let created = scribant_server::setup::create_org(&store, &master, &host, "Acme", "Ada")
        .await
        .unwrap();
    let org = created.org;
    let ada = PermissionContext::new(org.org, org.owner);
    let test: Namespace = "test".parse().unwrap();
    store.register_types(&ada, &test, TEST_TYPES).await.unwrap();
    let space = store
        .create(&ada, {
            // Restricted, so only the test's own grants reach it: an open space
            // would also give All Members Contributor (decision 0061).
            let mut new = scribant_store::NewObject::new(
                "coldline.space".parse().unwrap(),
                org.root.id,
                serde_json::json!({ "name": "Engineering" }),
            );
            new.inherits = false;
            new
        })
        .await
        .unwrap();
    let ben_code = scribant_server::secrets::new_code().unwrap();
    let ben_id = store
        .invite(&ada, "Ben", &ben_code.hash())
        .await
        .unwrap()
        .user;
    store
        .grant(
            &ada,
            space.id,
            ben_id,
            &"coldline.editor".parse().unwrap(),
            None,
            None,
        )
        .await
        .unwrap();
    let ben_key = key(7);
    let device = store
        .enrol(
            org.org,
            &ben_code.hash(),
            NewEnrolment {
                name: "Ben's Mac".into(),
                platform: Platform::MacOs,
                key_kind: KeyKind::Hardware,
                public_key: public(&ben_key),
            },
        )
        .await
        .unwrap();

    let (tls, cert) = match mode {
        Mode::Proxy => (Tls::Proxy, None),
        Mode::Tls => {
            let generated = rcgen::generate_simple_self_signed(vec![host.clone()]).unwrap();
            let (cert_path, key_path) = (dir.join("cert.pem"), dir.join("key.pem"));
            std::fs::write(&cert_path, generated.cert.pem()).unwrap();
            std::fs::write(&key_path, generated.signing_key.serialize_pem()).unwrap();
            (
                Tls::Builtin {
                    cert: cert_path,
                    key: key_path,
                },
                Some(generated.cert.der().to_vec()),
            )
        }
    };
    let mut config = Config::parse(
        &format!(
            "database_url = {url:?}\nmaster_key_file = \"{}\"\nmaster_key_passphrase_file = \"{}\"\nfiles_dir = \"{}\"\nsearch_dir = \"{}\"\n[tls]\nmode = \"proxy\"\n",
            master_key_file.display(),
            passphrase_file.display(),
            dir.join("files").display(),
            dir.join("search").display()
        ),
        Vec::new(),
    )
    .unwrap();
    config.listen = SocketAddr::from(([127, 0, 0, 1], 0));
    config.tls = tls;
    config.workers = 2;
    adjust(&mut config);
    let server = Server::start(&config, store.clone()).await.unwrap();
    World {
        store,
        server: Some(server),
        host,
        mode,
        ada,
        ben: PermissionContext::new(org.org, ben_id),
        space: space.id,
        ben_device: device.id,
        ben_key,
        org_key: created.signing_key,
        ada_code: created.owner_code,
        cert,
        master,
        admin_url: admin_url(&url),
        _dir: TempDir(dir),
    }
}

impl World {
    pub fn addr(&self) -> SocketAddr {
        self.server.as_ref().unwrap().addr()
    }

    /// Opens a WebSocket to `/rpc` for `host`. Returns its frames, and the TLS exporter value
    /// in TLS mode.
    pub async fn socket(&self, host: &str) -> Result<(Socket, Option<[u8; EXPORTER_LEN]>), String> {
        let tcp = tokio::net::TcpStream::connect(self.addr()).await.unwrap();
        let mut request = format!("ws://{host}/rpc").into_client_request().unwrap();
        request.headers_mut().insert("host", host.parse().unwrap());
        match self.mode {
            Mode::Proxy => {
                let (ws, _) = tokio_tungstenite::client_async(request, tcp)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok((Socket::new(ws), None))
            }
            Mode::Tls => {
                let mut roots = rustls::RootCertStore::empty();
                roots
                    .add(rustls_pki_types::CertificateDer::from(
                        self.cert.clone().unwrap(),
                    ))
                    .unwrap();
                let config = rustls::ClientConfig::builder_with_provider(Arc::new(
                    rustls::crypto::ring::default_provider(),
                ))
                .with_protocol_versions(&[&rustls::version::TLS13])
                .unwrap()
                .with_root_certificates(roots)
                .with_no_client_auth();
                let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
                let name = rustls_pki_types::ServerName::try_from(host.to_owned()).unwrap();
                let tls = connector
                    .connect(name, tcp)
                    .await
                    .map_err(|e| e.to_string())?;
                let mut exporter = [0u8; EXPORTER_LEN];
                tls.get_ref()
                    .1
                    .export_keying_material(&mut exporter, EXPORTER_LABEL, None)
                    .unwrap();
                let (ws, _) = tokio_tungstenite::client_async(request, tls)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok((Socket::new(ws), Some(exporter)))
            }
        }
    }

    /// Connects and returns the Gate.
    pub async fn connect(&self) -> Connection {
        let (socket, exporter) = self.socket(&self.host).await.unwrap();
        Connection::start(socket, exporter, self.ben.org(), self.org_key.clone())
    }

    /// Connects to another org this server serves, at `host`, pinning its key.
    pub async fn connect_to(
        &self,
        host: &str,
        org: scribant_model::OrgId,
        org_key: PublicKey,
    ) -> Connection {
        let (socket, exporter) = self.socket(host).await.unwrap();
        Connection::start(socket, exporter, org, org_key)
    }
}

/// A WebSocket, as frames in and out.
pub struct Socket {
    pub sink: futures::channel::mpsc::UnboundedSender<Message>,
    pub stream: futures::channel::mpsc::UnboundedReceiver<Message>,
    /// Becomes true when the server closes the socket.
    pub closed: tokio::sync::watch::Receiver<bool>,
}

impl Socket {
    fn new<S>(ws: tokio_tungstenite::WebSocketStream<S>) -> Self
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let (mut sink, mut stream) = ws.split();
        let (to_server, mut outgoing) = futures::channel::mpsc::unbounded::<Message>();
        let (to_client, incoming) = futures::channel::mpsc::unbounded::<Message>();
        let (closed_tx, closed) = tokio::sync::watch::channel(false);
        tokio::spawn(async move {
            while let Some(message) = outgoing.next().await {
                if sink.send(message).await.is_err() {
                    break;
                }
            }
            let _ = sink.close().await;
        });
        tokio::spawn(async move {
            while let Some(Ok(message)) = stream.next().await {
                if matches!(message, Message::Close(_)) {
                    break;
                }
                // The test may have stopped reading; closing is still watched.
                let _ = to_client.unbounded_send(message);
            }
            closed_tx.send_replace(true);
        });
        Self {
            sink: to_server,
            stream: incoming,
            closed,
        }
    }

    /// Waits for the server to close the socket.
    pub async fn closed(mut self) -> bool {
        wait_closed(&mut self.closed).await
    }
}

/// Waits for a socket to close.
pub async fn wait_closed(closed: &mut tokio::sync::watch::Receiver<bool>) -> bool {
    tokio::time::timeout(PATIENCE, closed.wait_for(|c| *c))
        .await
        .is_ok_and(|r| r.is_ok())
}

/// A connection's RPC, running on the current `LocalSet`.
pub struct Connection {
    pub gate: gate::Client,
    pub closed: tokio::sync::watch::Receiver<bool>,
    pub exporter: Option<[u8; EXPORTER_LEN]>,
    pub org: scribant_model::OrgId,
    /// The org key the client pinned.
    pub org_key: PublicKey,
}

impl Connection {
    fn start(
        socket: Socket,
        exporter: Option<[u8; EXPORTER_LEN]>,
        org: scribant_model::OrgId,
        org_key: PublicKey,
    ) -> Self {
        let Socket {
            sink,
            stream,
            closed,
        } = socket;
        let incoming = stream.filter_map(|m| async move {
            match m {
                Message::Binary(bytes) => Some(bytes.to_vec()),
                _ => None,
            }
        });
        let (network, mut outgoing) = FrameVatNetwork::new(incoming, Side::Client);
        let mut rpc = RpcSystem::new(Box::new(network), None);
        let gate: gate::Client = rpc.bootstrap(Side::Server);
        tokio::task::spawn_local(async move {
            let _ = rpc.await;
        });
        tokio::task::spawn_local(async move {
            while let Some(frame) = outgoing.next().await {
                if sink.unbounded_send(Message::Binary(frame.into())).is_err() {
                    break;
                }
            }
        });
        Self {
            gate,
            closed,
            exporter,
            org,
            org_key,
        }
    }

    fn own_exporter(&self) -> &[u8] {
        self.exporter.as_ref().map_or(&[][..], |e| &e[..])
    }

    /// Asks for a challenge, and checks, as a client does, that the server holds the pinned
    /// org key (spec 5.2). Returns the nonce.
    pub async fn challenge(&self) -> Result<Vec<u8>, capnp::Error> {
        let client_nonce: [u8; 32] = std::array::from_fn(|i| u8::try_from(i).unwrap() ^ 0x5a);
        let mut request = self.gate.challenge_request();
        request.get().set_client_nonce(&client_nonce);
        let challenge = request.send().promise.await?;
        let c = challenge.get()?;
        let nonce = c.get_nonce()?.to_vec();
        assert_eq!(c.get_org_id()?, self.org.as_uuid().as_bytes());
        assert_eq!(c.get_tls_binding(), self.exporter.is_some());
        assert_eq!(
            c.get_org_key()?,
            self.org_key.as_bytes(),
            "the org key changed"
        );
        let proof = server_proof_message(self.org, &client_nonce, &nonce, self.own_exporter());
        assert!(
            self.org_key.verifies(&proof, c.get_org_signature()?),
            "the server did not prove it holds the org key"
        );
        Ok(nonce)
    }

    /// Enrols a new device with `code` and `key`.
    pub async fn enrol(
        &self,
        code: &str,
        key: &SigningKey,
        name: &str,
    ) -> Result<(DeviceId, PrincipalId), capnp::Error> {
        let nonce = self.challenge().await?;
        let signature: Signature = key.sign(&enrol_message(self.org, &nonce, self.own_exporter()));
        let mut request = self.gate.enrol_request();
        {
            let mut p = request.get();
            p.set_code(code);
            p.set_public_key(public(key).as_bytes());
            p.set_name(name);
            p.set_platform("macos");
            p.set_key_kind("hardware");
            p.set_signature(signature.to_der().as_bytes());
        }
        let response = request.send().promise.await?;
        let r = response.get()?;
        Ok((
            DeviceId::from_uuid(convert::uuid(r.get_device_id()?).unwrap()),
            PrincipalId::from_uuid(convert::uuid(r.get_user_id()?).unwrap()),
        ))
    }

    /// Signs in as `device` with `key`, using the right exporter unless told otherwise.
    pub async fn sign_in_with(
        &self,
        device: DeviceId,
        key: &SigningKey,
        exporter: Option<&[u8]>,
    ) -> Result<session::Client, capnp::Error> {
        let nonce = self.challenge().await?;
        let message = sign_in_message(
            self.org,
            device,
            &nonce,
            exporter.unwrap_or(self.own_exporter()),
        );
        let signature: Signature = key.sign(&message);
        let mut request = self.gate.authenticate_request();
        {
            let mut p = request.get();
            p.set_device_id(device.as_uuid().as_bytes());
            p.set_signature(signature.to_der().as_bytes());
            let mut client = p.init_client();
            client.set_platform("macos");
            client.set_version("test");
        }
        let response = request.send().promise.await?;
        let r = response.get()?;
        assert_eq!(
            r.get_server()?.get_device_id()?,
            device.as_uuid().as_bytes()
        );
        r.get_session()
    }

    pub async fn sign_in(&self, world: &World) -> session::Client {
        self.sign_in_with(world.ben_device, &world.ben_key, None)
            .await
            .unwrap()
    }
}

/// What a test listener has been sent.
#[derive(Debug, Default)]
pub struct Log {
    pub directories: Vec<(u64, Vec<String>)>,
    pub resyncs: Vec<(u64, Vec<ObjectId>, bool)>,
    pub events: Vec<(u64, String, ObjectId, u64)>,
    pub up_to: u64,
    pub caught_up: Option<u64>,
    pub ended: Option<String>,
    pub revoked: bool,
}

pub struct Listener(pub Rc<RefCell<Log>>);

impl sync_listener::Server for Listener {
    async fn directory(
        self: Rc<Self>,
        params: sync_listener::DirectoryParams,
    ) -> Result<(), capnp::Error> {
        let p = params.get()?;
        let names = p
            .get_directory()?
            .get_people()?
            .iter()
            .map(|person| person.get_name().unwrap().to_string().unwrap())
            .collect();
        self.0.borrow_mut().directories.push((p.get_seq(), names));
        Ok(())
    }

    async fn resync(
        self: Rc<Self>,
        params: sync_listener::ResyncParams,
    ) -> Result<(), capnp::Error> {
        let p = params.get()?;
        let mut ids = Vec::new();
        for o in p.get_objects()? {
            ids.push(ObjectId::from_uuid(convert::uuid(o.get_id()?).unwrap()));
        }
        self.0
            .borrow_mut()
            .resyncs
            .push((p.get_seq(), ids, p.get_more()));
        Ok(())
    }

    async fn events(
        self: Rc<Self>,
        params: sync_listener::EventsParams,
    ) -> Result<(), capnp::Error> {
        let p = params.get()?;
        let mut log = self.0.borrow_mut();
        for e in p.get_events()? {
            let o = e.get_object()?;
            log.events.push((
                e.get_seq(),
                e.get_kind()?.to_string().unwrap(),
                ObjectId::from_uuid(convert::uuid(o.get_id()?).unwrap()),
                o.get_version(),
            ));
        }
        log.up_to = p.get_up_to();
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
        self.0.borrow_mut().caught_up = Some(params.get()?.get_seq());
        Ok(())
    }

    async fn ended(
        self: Rc<Self>,
        params: sync_listener::EndedParams,
        _results: sync_listener::EndedResults,
    ) -> Result<(), capnp::Error> {
        self.0.borrow_mut().ended = Some(params.get()?.get_reason()?.to_string().unwrap());
        Ok(())
    }

    async fn device_revoked(
        self: Rc<Self>,
        _params: sync_listener::DeviceRevokedParams,
        _results: sync_listener::DeviceRevokedResults,
    ) -> Result<(), capnp::Error> {
        self.0.borrow_mut().revoked = true;
        Ok(())
    }
}

/// Starts syncing `scopes` from `cursor`; returns the handle and the log.
pub async fn sync(
    session: &session::Client,
    cursor: u64,
    container: ObjectId,
) -> (sync_handle::Client, Rc<RefCell<Log>>) {
    let log = Rc::new(RefCell::new(Log::default()));
    let listener: sync_listener::Client = capnp_rpc::new_client(Listener(Rc::clone(&log)));
    let mut request = session.sync_request();
    {
        let mut p = request.get();
        p.set_cursor(cursor);
        p.reborrow()
            .init_scopes(1)
            .get(0)
            .set_container(container.as_uuid().as_bytes());
        p.set_listener(listener);
    }
    let response = request.send().promise.await.unwrap();
    (response.get().unwrap().get_handle().unwrap(), log)
}

/// Waits until `done` holds for the log.
pub async fn until(log: &Rc<RefCell<Log>>, what: &str, done: impl Fn(&Log) -> bool) {
    let waited = tokio::time::timeout(PATIENCE, async {
        while !done(&log.borrow()) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(waited.is_ok(), "waiting for {what}: {:#?}", log.borrow());
}

pub async fn objects(session: &session::Client) -> objects::Client {
    session
        .objects_request()
        .send()
        .promise
        .await
        .unwrap()
        .get()
        .unwrap()
        .get_objects()
        .unwrap()
}

pub fn principal(id: PrincipalId) -> [u8; 16] {
    *id.as_uuid().as_bytes()
}
