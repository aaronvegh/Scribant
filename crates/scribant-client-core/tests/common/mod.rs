//! The harness the client's integration tests share: a real server and a real PostgreSQL in
//! Docker (CLAUDE.md), with TLS ended by the server, as a self-hosted instance with its own
//! certificate authority.

#![allow(
    dead_code,
    unreachable_pub,
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test harness, of which each test file uses part"
)]

pub mod client;
pub mod proxy;

use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};

use scribant_client_core::Endpoint;
use scribant_model::{EnrolmentCode, ObjectId};
use scribant_server::secrets::MasterKey;
use scribant_server::{Config, Server};
use scribant_store::{PermissionContext, Store};
use sqlx::{Connection as _, PgConnection};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, ImageExt};
use testcontainers_modules::postgres::Postgres;
use tokio::sync::OnceCell;

static POSTGRES: OnceCell<(ContainerAsync<Postgres>, String)> = OnceCell::const_new();
pub static NEXT: AtomicU32 = AtomicU32::new(0);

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

pub async fn fresh_database() -> String {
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
            let host = container.get_host().await.unwrap();
            let port = container.get_host_port_ipv4(5432).await.unwrap();
            let base = format!("postgres://postgres:postgres@{host}:{port}");
            let mut admin = PgConnection::connect(&format!("{base}/postgres"))
                .await
                .unwrap();
            sqlx::raw_sql("CREATE ROLE scribant LOGIN PASSWORD 'scribant'")
                .execute(&mut admin)
                .await
                .unwrap();
            (container, base)
        })
        .await;
    let name = format!(
        "c{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    );
    let mut admin = PgConnection::connect(&format!("{base}/postgres"))
        .await
        .unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "CREATE DATABASE {name} OWNER scribant"
    )))
    .execute(&mut admin)
    .await
    .unwrap();
    scribant_store::install_audit(&format!("{base}/{name}"), "scribant")
        .await
        .unwrap();
    format!(
        "{}/{name}",
        base.replacen("postgres:postgres@", "scribant:scribant@", 1)
    )
}

/// An org on a server of its own, with its first Owner, Ada, invited.
pub struct World {
    /// The server's store, to act as Ada or an admin from elsewhere.
    pub store: Store,
    /// The server.
    pub server: Server,
    /// Where the client connects: the server itself.
    pub endpoint: Endpoint,
    /// Ada, acting on the server directly.
    pub ada: PermissionContext,
    /// Ada's enrolment code.
    pub ada_code: EnrolmentCode,
    /// The org's root.
    pub root: ObjectId,
    /// A folder for this test's files.
    pub dir: std::path::PathBuf,
    /// The server's configuration, to start it again.
    pub config: Config,
}

impl World {
    /// Stops the server and starts it again, as a restarted node: it remembers nothing but
    /// what is in the database. It listens on a new port, returned.
    pub async fn restart(&mut self) -> SocketAddr {
        let started = Server::start(&self.config, self.store.clone())
            .await
            .unwrap();
        let old = std::mem::replace(&mut self.server, started);
        old.stop().await;
        self.server.addr()
    }
}

/// Sets up a new org on a new server.
pub async fn world() -> World {
    world_with(|_| {}).await
}

/// Sets up a new org on a new server, whose configuration `configure` changes first.
pub async fn world_with(configure: impl FnOnce(&mut Config)) -> World {
    let url = fresh_database().await;
    let store = Store::connect(&url).await.unwrap();
    let host = format!("acme-{}.example", NEXT.fetch_add(1, Ordering::SeqCst));
    let dir = std::env::temp_dir().join(format!(
        "scribant-client-test-{}-{}",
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
    // The instance's own certificate authority, which the client is told to trust.
    let generated = rcgen::generate_simple_self_signed(vec![host.clone()]).unwrap();
    let (cert, key) = (dir.join("cert.pem"), dir.join("key.pem"));
    std::fs::write(&cert, generated.cert.pem()).unwrap();
    std::fs::write(&key, generated.signing_key.serialize_pem()).unwrap();
    let mut config = Config::parse(
        &format!(
            "database_url = {url:?}\nmaster_key_file = \"{}\"\nmaster_key_passphrase_file = \"{}\"\nfiles_dir = \"{}\"\nsearch_dir = \"{}\"\nlisten = \"127.0.0.1:0\"\nworkers = 1\n[tls]\nmode = \"builtin\"\ncert = \"{}\"\nkey = \"{}\"\n",
            master_key_file.display(),
            passphrase_file.display(),
            dir.join("files").display(),
            dir.join("search").display(),
            cert.display(),
            key.display()
        ),
        Vec::new(),
    )
    .unwrap();
    config.workers = 1;
    configure(&mut config);
    let server = Server::start(&config, store.clone()).await.unwrap();
    let endpoint = Endpoint {
        host,
        port: server.addr().port(),
        connect_to: Some(SocketAddr::from(([127, 0, 0, 1], server.addr().port()))),
        extra_roots: vec![generated.cert.der().to_vec()],
    };
    World {
        ada: PermissionContext::new(created.org.org, created.org.owner),
        root: created.org.root.id,
        store,
        server,
        endpoint,
        ada_code: created.owner_code,
        dir,
        config,
    }
}
