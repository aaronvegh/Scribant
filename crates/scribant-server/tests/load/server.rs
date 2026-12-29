//! The instance under load: a real PostgreSQL in Docker (CLAUDE.md) and the real server
//! binary, in a process of its own, so that its memory and its log are its own. Its
//! configuration is a self-hosted instance's, with what is not set left to the defaults an
//! instance starts with: as many RPC workers as cores, and two database connections for each
//! (decision 0169).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use scribant_model::{EnrolmentCode, PrincipalId};
use scribant_server::secrets::{MasterKey, Passphrase};
use scribant_store::{PermissionContext, Store};
use sqlx::{Connection as _, PgConnection};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, ImageExt};
use testcontainers_modules::postgres::Postgres;

/// The org's address, as its people's devices know it; they connect to the server directly.
const HOST: &str = "acme.example";

pub struct Instance {
    /// The org's first Owner, acting on the store directly, to invite people.
    pub ada: PermissionContext,
    pub ada_code: EnrolmentCode,
    /// The server's store, for setting up only: the people act through their devices.
    pub store: Store,
    /// Where the devices connect.
    pub addr: SocketAddr,
    /// The certificate the devices are told to trust: the instance's own authority.
    pub roots: Vec<Vec<u8>>,
    /// A folder for this run: the server's files and log, and the devices.
    pub dir: PathBuf,
    /// The server's log, as it wrote it to standard error.
    pub log: PathBuf,
    server: Child,
    postgres: ContainerAsync<Postgres>,
}

impl Instance {
    pub async fn start() -> Self {
        let postgres = Postgres::default()
            .with_tag("18-alpine")
            .with_cmd(["postgres", "-c", "max_connections=200"])
            .start()
            .await
            .expect("starting PostgreSQL in Docker");
        reap_on_exit(postgres.id());
        let host = postgres.get_host().await.unwrap();
        let port = postgres.get_host_port_ipv4(5432).await.unwrap();
        let base = format!("postgres://postgres:postgres@{host}:{port}");
        let mut admin = PgConnection::connect(&format!("{base}/postgres"))
            .await
            .unwrap();
        for statement in [
            "CREATE ROLE scribant LOGIN PASSWORD 'scribant'",
            "CREATE DATABASE load OWNER scribant",
        ] {
            sqlx::raw_sql(statement).execute(&mut admin).await.unwrap();
        }
        scribant_store::install_audit(&format!("{base}/load"), "scribant")
            .await
            .unwrap();
        let url = format!("postgres://scribant:scribant@{host}:{port}/load");
        let store = Store::connect(&url).await.unwrap();

        let dir = std::env::temp_dir().join(format!("scribant-load-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let master_key = dir.join("master.key");
        let passphrase = dir.join("passphrase");
        std::fs::write(&passphrase, "a load test's passphrase, long enough").unwrap();
        std::fs::set_permissions(
            &passphrase,
            std::os::unix::fs::PermissionsExt::from_mode(0o600),
        )
        .unwrap();
        let master =
            MasterKey::create(&master_key, &Passphrase::read(&passphrase).unwrap()).unwrap();
        let created = scribant_server::setup::create_org(&store, &master, HOST, "Acme", "Ada")
            .await
            .unwrap();
        let generated = rcgen::generate_simple_self_signed(vec![HOST.to_owned()]).unwrap();
        let (cert, key) = (dir.join("cert.pem"), dir.join("key.pem"));
        std::fs::write(&cert, generated.cert.pem()).unwrap();
        std::fs::write(&key, generated.signing_key.serialize_pem()).unwrap();

        let addr = free_port();
        let config = dir.join("server.toml");
        std::fs::write(
            &config,
            format!(
                "listen = \"{addr}\"\ndatabase_url = {url:?}\nmaster_key_file = {:?}\nmaster_key_passphrase_file = {:?}\nfiles_dir = {:?}\nsearch_dir = {:?}\n[tls]\nmode = \"builtin\"\ncert = {:?}\nkey = {:?}\n",
                master_key.display().to_string(),
                passphrase.display().to_string(),
                dir.join("files").display().to_string(),
                dir.join("search").display().to_string(),
                cert.display().to_string(),
                key.display().to_string(),
            ),
        )
        .unwrap();
        let log = dir.join("server.log");
        // The server this test built, or another, such as a release build, named by LOAD_SERVER.
        let binary = std::env::var_os("LOAD_SERVER").map_or_else(
            || PathBuf::from(env!("CARGO_BIN_EXE_scribant-server")),
            PathBuf::from,
        );
        let mut command = Command::new(&binary);
        command
            .arg("--config")
            .arg(&config)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(&log).unwrap());
        // The server refuses a SCRIBANT_ variable it does not know; none of the test's are its.
        for (name, _) in std::env::vars().filter(|(k, _)| k.starts_with("SCRIBANT_")) {
            command.env_remove(name);
        }
        let server = command.spawn().expect("starting the server");
        let mut instance = Self {
            ada: PermissionContext::new(created.org.org, created.org.owner),
            ada_code: created.owner_code,
            store,
            addr,
            roots: vec![generated.cert.der().to_vec()],
            dir,
            log,
            server,
            postgres,
        };
        instance.listening().await;
        instance
    }

    /// The org's address, as a device is given it.
    pub fn address(&self) -> String {
        format!("{HOST}:{}", self.addr.port())
    }

    /// Where a light device connects, and to which org.
    pub fn for_light(&self) -> super::light::Instance {
        super::light::Instance {
            addr: self.addr,
            host: HOST.to_owned(),
            org: self.ada.org(),
            roots: self.roots.clone(),
        }
    }

    /// Waits until the server accepts connections; fails if it has stopped.
    async fn listening(&mut self) {
        let deadline = tokio::time::Instant::now() + Duration::from_mins(1);
        loop {
            if let Some(status) = self.server.try_wait().unwrap() {
                panic!(
                    "the server stopped as it started ({status}):\n{}",
                    std::fs::read_to_string(&self.log).unwrap_or_default()
                );
            }
            if tokio::net::TcpStream::connect(self.addr).await.is_ok() {
                return;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "the server never listened"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// Invites a person, as an Owner does: their user and enrolment code. Their own mailbox is
    /// made with them, as it is the first time they open Mail or are sent mail, so that the day
    /// starts as in an org already in use.
    pub async fn invite(&self, name: &str) -> (PrincipalId, EnrolmentCode) {
        let code = scribant_server::secrets::new_code().unwrap();
        let user = self
            .store
            .invite(&self.ada, name, &code.hash())
            .await
            .unwrap()
            .user;
        self.store.personal_mailbox(&self.ada, user).await.unwrap();
        (user, code)
    }

    /// The server process's id, to measure it.
    pub fn pid(&self) -> u32 {
        self.server.id()
    }

    /// Whether the server is still running.
    pub fn running(&mut self) -> bool {
        self.server.try_wait().unwrap().is_none()
    }

    /// What PostgreSQL's container uses, as Docker says: memory and processor.
    pub fn postgres_usage(&self) -> Option<String> {
        let out = Command::new("docker")
            .args([
                "stats",
                "--no-stream",
                "--format",
                "{{.MemUsage}}",
                self.postgres.id(),
            ])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        (out.status.success() && !text.is_empty()).then_some(text)
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

/// A port nothing listens on, for the server.
fn free_port() -> SocketAddr {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap()
}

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
    Command::new("sh")
        .arg("-c")
        .arg(script)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("starting the container reaper");
}

/// A process's resident memory now, and the most it has held, in KiB, where the system says.
/// Linux keeps the peak (`VmHWM`); elsewhere `ps` gives only what it holds now.
pub fn memory(pid: u32) -> Option<(u64, Option<u64>)> {
    if let Ok(status) = std::fs::read_to_string(format!("/proc/{pid}/status")) {
        let field = |name: &str| {
            status
                .lines()
                .find_map(|l| l.strip_prefix(name))
                .and_then(|v| v.trim().trim_end_matches("kB").trim().parse::<u64>().ok())
        };
        return Some((field("VmRSS:")?, field("VmHWM:")));
    }
    let out = Command::new("ps")
        .args(["-o", "rss=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    let now = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
    Some((now, None))
}
