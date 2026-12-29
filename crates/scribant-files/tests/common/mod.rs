//! A real PostgreSQL for the file service's tests (CLAUDE.md: storage is never mocked), and a
//! key sealer like the server's.
//!
//! One PostgreSQL 18 container serves a whole test binary; each test gets a fresh database
//! owned by an ordinary role, so row-level security applies as in production.

#![allow(
    dead_code,
    unreachable_pub,
    missing_docs,
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test support code"
)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::rand::{SecureRandom as _, SystemRandom};
use scribant_files::{FilesError, KeySealer};
use scribant_model::OrgId;
use scribant_store::Store;
use sqlx::{Connection, PgConnection};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, ImageExt};
use testcontainers_modules::postgres::Postgres;
use tokio::sync::OnceCell;
use uuid::Uuid;

static SERVER: OnceCell<(ContainerAsync<Postgres>, String)> = OnceCell::const_new();
static NEXT_DB: AtomicU32 = AtomicU32::new(0);

/// The superuser URL of the shared server, without a database name.
/// Removes the container, and its volume, once this test process has ended. The container
/// lives in a `static`, which is never dropped, so testcontainers cannot remove it itself. The
/// reaper ignores interrupts, so a run stopped with Ctrl-C is cleaned up too.
fn reap_on_exit(container: &str) {
    let script = format!(
        "trap '' INT TERM HUP; while kill -0 {pid} 2>/dev/null; do sleep 1; done; docker rm -f -v {container} >/dev/null 2>&1",
        pid = std::process::id()
    );
    // Not waited for: it outlives this process, which is the point.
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

async fn server() -> &'static str {
    let (_, base) = SERVER
        .get_or_init(|| async {
            let container = Postgres::default()
                .with_tag("18-alpine")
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

/// A fresh database owned by `scribant`, with the audit schema installed as an administrator
/// would; returns (`scribant` URL, superuser URL).
pub async fn fresh_database() -> (String, String) {
    let (app, admin) = bare_database().await;
    scribant_store::install_audit(&admin, "scribant")
        .await
        .expect("installing the audit schema");
    (app, admin)
}

/// A fresh database owned by `scribant`, without the audit schema; returns (`scribant` URL,
/// superuser URL).
pub async fn bare_database() -> (String, String) {
    let base = server().await;
    let name = format!(
        "t{}_{}",
        std::process::id(),
        NEXT_DB.fetch_add(1, Ordering::SeqCst)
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
    (format!("{app}/{name}"), format!("{base}/{name}"))
}

/// A store on a fresh database; returns it with the superuser URL of the same database.
pub async fn store() -> (Store, String) {
    let (url, admin) = fresh_database().await;
    (
        Store::connect(&url).await.expect("connecting the store"),
        admin,
    )
}

/// AES-256-GCM with a fixed key, sealing org file keys as the server's master key does: a random
/// nonce, and the org and version bound as associated data.
pub struct TestSealer(LessSafeKey);

impl TestSealer {
    pub fn new() -> Self {
        Self(LessSafeKey::new(
            UnboundKey::new(&AES_256_GCM, &[7; 32]).unwrap(),
        ))
    }

    fn aad(org: OrgId, version: u32) -> Aad<Vec<u8>> {
        let mut aad = org.as_uuid().as_bytes().to_vec();
        aad.extend_from_slice(&version.to_be_bytes());
        Aad::from(aad)
    }
}

impl KeySealer for TestSealer {
    fn seal_file_key(
        &self,
        org: OrgId,
        version: u32,
        key: &[u8; 32],
    ) -> Result<Vec<u8>, FilesError> {
        let mut nonce = [0u8; NONCE_LEN];
        SystemRandom::new().fill(&mut nonce).unwrap();
        let mut buffer = key.to_vec();
        self.0
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Self::aad(org, version),
                &mut buffer,
            )
            .unwrap();
        let mut sealed = nonce.to_vec();
        sealed.extend_from_slice(&buffer);
        Ok(sealed)
    }

    fn open_file_key(
        &self,
        org: OrgId,
        version: u32,
        sealed: &[u8],
    ) -> Result<[u8; 32], FilesError> {
        let (nonce, body) = sealed
            .split_at_checked(NONCE_LEN)
            .ok_or(FilesError::Crypto("short"))?;
        let nonce: [u8; NONCE_LEN] = nonce.try_into().map_err(|_| FilesError::Crypto("nonce"))?;
        let mut buffer = body.to_vec();
        let plain = self
            .0
            .open_in_place(
                Nonce::assume_unique_for_key(nonce),
                Self::aad(org, version),
                &mut buffer,
            )
            .map_err(|_| FilesError::Crypto("does not open"))?;
        plain.try_into().map_err(|_| FilesError::Crypto("length"))
    }
}

/// The P-256 base point: a valid public key, standing in for an org's signing key where the
/// server never unseals it.
const BASE_POINT: &str = "046b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c2964fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5";

/// Creating orgs for tests: a fixed signing key, and an owner's code nobody uses.
pub trait CreateTestOrg {
    async fn create_test_org(
        &self,
        host: &str,
        name: &str,
        owner_name: &str,
    ) -> scribant_store::Result<scribant_store::NewOrg>;
}

impl CreateTestOrg for Store {
    async fn create_test_org(
        &self,
        host: &str,
        name: &str,
        owner_name: &str,
    ) -> scribant_store::Result<scribant_store::NewOrg> {
        let id = scribant_model::OrgId::generate();
        let point: Vec<u8> = (0..BASE_POINT.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&BASE_POINT[i..i + 2], 16).unwrap())
            .collect();
        let mut owner_code = [0u8; 32];
        owner_code[..16].copy_from_slice(id.as_uuid().as_bytes());
        owner_code[16..].copy_from_slice(id.as_uuid().as_bytes());
        self.create_org(&scribant_store::OrgSetup {
            id,
            host,
            name,
            owner_name,
            signing_key: scribant_store::OrgSigningKey {
                public_key: scribant_model::PublicKey::from_sec1(&point).unwrap(),
                sealed_key: vec![0],
            },
            owner_code,
        })
        .await
    }
}

/// A request the fake converter was sent, with its file.
pub type Sent = (scribant_converter::Request, Vec<u8>);

/// A stand-in for the preview converter on a Unix socket (decision 0110): it reads each
/// request and its file whole, keeps what it was sent, and answers with what `answer` makes of
/// it.
pub struct FakeConverter {
    pub socket: PathBuf,
    pub sent: Arc<std::sync::Mutex<Vec<Sent>>>,
}

impl FakeConverter {
    pub fn start(
        answer: impl Fn(&scribant_converter::Request) -> Vec<u8> + Send + 'static,
    ) -> Self {
        use tokio::io::AsyncReadExt as _;
        let socket = short_socket();
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let sent = Arc::new(std::sync::Mutex::new(Vec::new()));
        let kept = Arc::clone(&sent);
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let request = scribant_converter::protocol::read_request(&mut stream)
                    .await
                    .unwrap();
                let mut file = vec![0; usize::try_from(request.size).unwrap()];
                stream.read_exact(&mut file).await.unwrap();
                let reply = answer(&request);
                kept.lock().unwrap().push((request, file));
                scribant_converter::protocol::write_all(&mut stream, &reply)
                    .await
                    .unwrap();
            }
        });
        Self { socket, sent }
    }
}

impl Drop for FakeConverter {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket);
    }
}

/// A socket path short enough for a Unix socket, which macOS's temporary folder is not.
pub fn short_socket() -> PathBuf {
    // A version 7 id's last part is random.
    let id = Uuid::now_v7().simple().to_string();
    PathBuf::from("/tmp").join(format!("clc-{}.sock", &id[20..]))
}
