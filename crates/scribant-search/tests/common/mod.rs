//! A real PostgreSQL for the search tests (CLAUDE.md: storage is never mocked), and an org to
//! search.
//!
//! One PostgreSQL 18 container serves a whole test binary. Each test gets a fresh database owned
//! by an ordinary role, `scribant`, with the audit schema installed as an administrator would.

#![allow(
    dead_code,
    unreachable_pub,
    missing_docs,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::missing_panics_doc,
    reason = "test support code"
)]

use std::sync::atomic::{AtomicU32, Ordering};

use scribant_model::{Namespace, ObjectId};
use scribant_store::{PermissionContext, Store};
use sqlx::{Connection, PgConnection};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, ImageExt};
use testcontainers_modules::postgres::Postgres;
use tokio::sync::OnceCell;

static SERVER: OnceCell<(ContainerAsync<Postgres>, String)> = OnceCell::const_new();
static NEXT_DB: AtomicU32 = AtomicU32::new(0);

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

/// A fresh database owned by `scribant`, with the audit schema; returns the `scribant` URL.
pub async fn fresh_database() -> String {
    let base = server().await;
    let name = format!(
        "s{}_{}",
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
    scribant_store::install_audit(&format!("{base}/{name}"), "scribant")
        .await
        .expect("installing the audit schema");
    let app = base.replacen("postgres:postgres@", "scribant:scribant@", 1);
    format!("{app}/{name}")
}

/// Test types: a box that nests in spaces and in itself, and a note in a box, with a searchable
/// title and body, a field that is not searchable, and a lifecycle.
pub const TEST_TYPES: &str = r#"
[type."test.box"]
version = 1
parents = ["coldline.space", "test.box"]
capabilities = { container = [] }

[type."test.box".fields]
name = { kind = "text", required = true, max = 100, searchable = true }

[type."test.note"]
version = 1
parents = ["test.box", "coldline.space"]
lifecycle = { states = ["open", "done"], initial = "open", transitions = [["open", "done"]] }

[type."test.note".fields]
title  = { kind = "text", required = true, max = 200, searchable = true }
body   = { kind = "rich_text", searchable = true }
secret = { kind = "text", max = 100 }
"#;

/// One org, `acme.example`, with the test types; Ada, its first Owner; Ben, Cy and Di; a group,
/// Reviewers, with Ben in it; and an open space, Engineering.
pub struct World {
    pub store: Store,
    pub ada: PermissionContext,
    pub ben: PermissionContext,
    pub cy: PermissionContext,
    pub di: PermissionContext,
    pub reviewers: scribant_model::PrincipalId,
    pub root: ObjectId,
    pub space: ObjectId,
}

pub async fn world() -> World {
    let url = fresh_database().await;
    let store = Store::connect(&url).await.expect("connecting the store");
    let created = store
        .create_test_org("acme.example", "Acme", "Ada")
        .await
        .expect("creating org");
    let ada = PermissionContext::new(created.org, created.owner);
    let test: Namespace = "test".parse().unwrap();
    store
        .register_types(&ada, &test, TEST_TYPES)
        .await
        .expect("registering test types");
    let mut others = Vec::new();
    for name in ["Ben", "Cy", "Di"] {
        let id = store.create_user(&ada, name).await.unwrap();
        others.push(PermissionContext::new(created.org, id));
    }
    let reviewers = store.create_group(&ada, "Reviewers").await.unwrap();
    store
        .add_to_group(&ada, reviewers, others[0].actor())
        .await
        .unwrap();
    let space = store
        .create(&ada, {
            // Restricted, so only the test's own grants reach it: an open space
            // would also give All Members Contributor (decision 0061).
            let mut new = scribant_store::NewObject::new(
                "coldline.space".parse().unwrap(),
                created.root.id,
                serde_json::json!({ "name": "Engineering" }),
            );
            new.inherits = false;
            new
        })
        .await
        .expect("creating space");
    World {
        store,
        ada,
        ben: others[0].clone(),
        cy: others[1].clone(),
        di: others[2].clone(),
        reviewers,
        root: created.root.id,
        space: space.id,
    }
}

/// A rich-text document of one paragraph.
pub fn doc(text: &str) -> serde_json::Value {
    serde_json::json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": text }] }] })
}

/// Creates a note in `parent` as `ctx`.
pub async fn note(
    w: &World,
    ctx: &PermissionContext,
    parent: ObjectId,
    title: &str,
    body: &str,
) -> scribant_model::Object {
    w.store
        .create(
            ctx,
            scribant_store::NewObject::new(
                "test.note".parse().unwrap(),
                parent,
                serde_json::json!({ "title": title, "body": doc(body) }),
            ),
        )
        .await
        .unwrap()
}

/// Creates a box in `parent` as `ctx`.
pub async fn boxed(
    w: &World,
    ctx: &PermissionContext,
    parent: ObjectId,
    name: &str,
) -> scribant_model::Object {
    w.store
        .create(
            ctx,
            scribant_store::NewObject::new(
                "test.box".parse().unwrap(),
                parent,
                serde_json::json!({ "name": name }),
            ),
        )
        .await
        .unwrap()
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
