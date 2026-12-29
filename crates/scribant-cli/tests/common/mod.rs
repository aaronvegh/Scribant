//! What the CLI's tests share: a real server on a real PostgreSQL in Docker, and the CLI run
//! as a person or a script would run it.

#![allow(
    dead_code,
    unreachable_pub,
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers; not every test uses each one"
)]

use std::path::{Path, PathBuf};
use std::process::Command;

use scribant_server::secrets::{MasterKey, Passphrase};
use scribant_server::{Config, Server};
use scribant_store::Store;
use serde_json::Value;
use sqlx::{Connection as _, PgConnection};
use testcontainers::ImageExt;
use testcontainers::runners::AsyncRunner;
use testcontainers_modules::postgres::Postgres;

pub const HOST: &str = "acme.example";

/// What a run of the CLI printed, and whether it succeeded.
pub struct Run {
    pub ok: bool,
    /// How it ended: an exit code, or the signal that ended it.
    pub status: std::process::ExitStatus,
    pub out: String,
    pub err: String,
}

impl Run {
    #[track_caller]
    pub fn ok(self) -> String {
        assert!(
            self.ok,
            "the command failed ({}):\n{}\n{}",
            self.status, self.out, self.err
        );
        self.out
    }

    #[track_caller]
    pub fn json(self) -> Value {
        serde_json::from_str(&self.ok()).unwrap()
    }

    #[track_caller]
    pub fn refused(self) -> String {
        assert!(!self.ok, "the command should have failed:\n{}", self.out);
        self.err
    }
}

/// Runs `scribant` with the CLI's data in `dir`.
pub fn cli(dir: &Path, args: &[&str]) -> Run {
    let output = tokio::task::block_in_place(|| {
        Command::new(env!("CARGO_BIN_EXE_scribant"))
            .args(args)
            .env("SCRIBANT_CLI_DIR", dir)
            .env_remove("SCRIBANT_ACCOUNT")
            .env_remove("SCRIBANT_CONFIG")
            .output()
            .unwrap()
    });
    Run {
        ok: output.status.success(),
        status: output.status,
        out: String::from_utf8(output.stdout).unwrap(),
        err: String::from_utf8(output.stderr).unwrap(),
    }
}

pub fn admin(dir: &Path, args: &[&str]) -> Run {
    let mut all = vec!["admin"];
    all.extend(args);
    cli(dir, &all)
}

pub struct World {
    pub admin_url: String,
    pub dir: PathBuf,
    pub ca: String,
    pub connect_to: String,
    pub fingerprint: String,
    pub owner_code: String,
    /// The server's store, to make what no CLI command makes.
    pub store: Store,
    /// The org, and Ada, its Owner, and its root.
    pub org: scribant_model::OrgId,
    pub ada: scribant_model::PrincipalId,
    pub root: scribant_model::ObjectId,
    _server: Server,
    _postgres: testcontainers::ContainerAsync<Postgres>,
}

impl World {
    /// Makes an open channel named `name` in the org's home space, as Ada through Chat, which
    /// no one has joined.
    pub async fn channel(&self, name: &str) -> scribant_model::ObjectId {
        use scribant_model::builtin;
        let ada = scribant_store::PermissionContext::new(self.org, self.ada);
        let home = self
            .store
            .children(&ada, self.root, false)
            .await
            .unwrap()
            .into_iter()
            .find(|o| o.type_ref.name == builtin::space())
            .unwrap()
            .id;
        let chat = scribant_store::PermissionContext::for_app(
            self.org,
            self.ada,
            builtin::CHAT_APP.parse().unwrap(),
        );
        self.store
            .create(
                &chat,
                scribant_store::NewObject::new(
                    builtin::chat_channel(),
                    home,
                    serde_json::json!({ "name": name, "kind": "open" }),
                ),
            )
            .await
            .unwrap()
            .id
    }

    /// Enrols a new CLI device, with its data in a new directory, using `code`.
    pub fn enrol(&self, name: &str, code: &str) -> PathBuf {
        let dir = self.dir.join(name);
        let address = format!("{HOST}:{}", self.connect_to.rsplit(':').next().unwrap());
        cli(
            &dir,
            &[
                "enrol",
                &address,
                "--code",
                code,
                "--name",
                name,
                "--fingerprint",
                &self.fingerprint,
                "--ca",
                &self.ca,
                "--connect-to",
                &self.connect_to,
            ],
        )
        .ok();
        dir
    }

    /// Adds a job, parked, as one that failed too often would be.
    pub async fn parked_job(&self, org: Option<uuid::Uuid>, kind: &str) -> uuid::Uuid {
        let id = uuid::Uuid::now_v7();
        let mut admin = PgConnection::connect(&self.admin_url).await.unwrap();
        sqlx::query(
            "INSERT INTO jobs (id, org_id, kind, run_at, attempts, parked, last_error) \
             VALUES ($1, $2, $3, now(), 10, true, 'it broke')",
        )
        .bind(id)
        .bind(org)
        .bind(kind)
        .execute(&mut admin)
        .await
        .unwrap();
        id
    }
}

/// An empty install: a database with the audit schema, a master key, a certificate, and a
/// configuration file at `dir/server.toml`; no org, and no server running.
pub struct Install {
    pub store: Store,
    pub master: MasterKey,
    pub admin_url: String,
    pub dir: PathBuf,
    pub config: Config,
    pub cert: PathBuf,
    pub postgres: testcontainers::ContainerAsync<Postgres>,
}

pub async fn install() -> Install {
    let postgres = Postgres::default()
        .with_tag("18-alpine")
        .start()
        .await
        .expect("starting PostgreSQL in Docker");
    let host = postgres.get_host().await.unwrap();
    let port = postgres.get_host_port_ipv4(5432).await.unwrap();
    let base = format!("postgres://postgres:postgres@{host}:{port}");
    let mut root = PgConnection::connect(&format!("{base}/postgres"))
        .await
        .unwrap();
    for statement in [
        "CREATE ROLE scribant LOGIN PASSWORD 'scribant'",
        "CREATE DATABASE scribant OWNER scribant",
    ] {
        sqlx::raw_sql(statement).execute(&mut root).await.unwrap();
    }
    let admin_url = format!("{base}/scribant");
    scribant_store::install_audit(&admin_url, "scribant")
        .await
        .unwrap();
    let url = format!("postgres://scribant:scribant@{host}:{port}/scribant");
    let store = Store::connect(&url).await.unwrap();

    let dir = tempfile::tempdir().unwrap().keep();
    let passphrase = dir.join("passphrase");
    std::fs::write(&passphrase, "a test passphrase, long enough").unwrap();
    std::fs::set_permissions(
        &passphrase,
        std::os::unix::fs::PermissionsExt::from_mode(0o600),
    )
    .unwrap();
    let master_key = dir.join("master.key");
    let master = MasterKey::create(&master_key, &Passphrase::read(&passphrase).unwrap()).unwrap();
    let generated = rcgen::generate_simple_self_signed(vec![HOST.to_owned()]).unwrap();
    let (cert, key) = (dir.join("cert.pem"), dir.join("key.pem"));
    std::fs::write(&cert, generated.cert.pem()).unwrap();
    std::fs::write(&key, generated.signing_key.serialize_pem()).unwrap();
    let settings = format!(
        "database_url = {url:?}\nmaster_key_file = \"{}\"\nmaster_key_passphrase_file = \"{}\"\nfiles_dir = \"{}\"\nsearch_dir = \"{}\"\nlisten = \"127.0.0.1:0\"\nworkers = 1\n[tls]\nmode = \"builtin\"\ncert = \"{}\"\nkey = \"{}\"\n",
        master_key.display(),
        passphrase.display(),
        dir.join("files").display(),
        dir.join("search").display(),
        cert.display(),
        key.display()
    );
    std::fs::write(dir.join("server.toml"), &settings).unwrap();
    let config = Config::parse(&settings, Vec::new()).unwrap();
    Install {
        store,
        master,
        admin_url,
        dir,
        config,
        cert,
        postgres,
    }
}

pub async fn world() -> World {
    world_with(|_| {}).await
}

/// A world whose server runs with `adjust`'s changes to its configuration.
pub async fn world_with(adjust: impl FnOnce(&mut Config)) -> World {
    let Install {
        store,
        master,
        admin_url,
        dir,
        mut config,
        cert,
        postgres,
    } = install().await;
    adjust(&mut config);
    let created = scribant_server::setup::create_org(&store, &master, HOST, "Acme", "Ada")
        .await
        .unwrap();
    let server = Server::start(&config, store.clone()).await.unwrap();
    World {
        admin_url,
        ca: cert.to_str().unwrap().to_owned(),
        connect_to: format!("127.0.0.1:{}", server.addr().port()),
        fingerprint: created.signing_key.fingerprint_hex(),
        owner_code: created.owner_code.to_string(),
        org: created.org.org,
        ada: created.org.owner,
        root: created.org.root.id,
        store,
        dir,
        _server: server,
        _postgres: postgres,
    }
}
