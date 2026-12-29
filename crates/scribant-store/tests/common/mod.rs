//! A real PostgreSQL for the store's tests (CLAUDE.md: storage is never mocked).
//!
//! One PostgreSQL 18 container serves a whole test binary. Each test gets a fresh database owned
//! by an ordinary role, `scribant`, so row-level security applies as it does in production.
//! A small reaper removes the container when the test process exits.

#![allow(
    dead_code,
    unreachable_pub,
    missing_docs,
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test support code"
)]

use std::sync::atomic::{AtomicU32, Ordering};

use scribant_model::{GrantId, Namespace, ObjectId, OrgId, PrincipalId, RoleName};
use scribant_store::{PermissionContext, Store};
use sqlx::postgres::{PgPool, PgPoolOptions};
use sqlx::{Connection, PgConnection, Row};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, ImageExt};
use testcontainers_modules::postgres::Postgres;
use tokio::sync::OnceCell;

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

/// A store on a fresh database.
pub async fn store() -> (Store, String) {
    let (url, _) = fresh_database().await;
    (
        Store::connect(&url).await.expect("connecting the store"),
        url,
    )
}

/// A store with one org, `acme.example`, the test types registered, and one restricted space.
/// `ctx` acts as Ada, the org's first Owner, who created the space and so owns it.
pub struct World {
    pub store: Store,
    pub url: String,
    /// The same database, as a superuser, to read what the store's role cannot.
    pub admin_url: String,
    /// The org's host name.
    pub host: String,
    pub ctx: PermissionContext,
    pub root: ObjectId,
    pub space: ObjectId,
}

/// Test types: a box that nests in spaces and in itself, and a note that lives in boxes.
pub const TEST_TYPES: &str = r#"
[type."test.box"]
version = 1
parents = ["coldline.space", "test.box"]
capabilities = { container = [], versioned = "full" }

[type."test.box".fields]
name = { kind = "text", required = true, max = 100, column = true }

[type."test.note"]
version = 1
parents = ["test.box"]
capabilities = { versioned = "edits" }
lifecycle = { states = ["draft", "review", "done"], initial = "draft", transitions = [["draft", "review"], ["review", "done"], ["review", "draft"]] }

[type."test.note".fields]
text     = { kind = "markdown" }
priority = { kind = "integer", min = 1, max = 5, column = true }
due      = { kind = "date", column = true }
related  = { kind = "ref", to = "test.note" }

[type."test.post"]
version = 1
parents = ["test.box"]

[type."test.post".fields]
body = { kind = "rich_text" }
link = { kind = "ref" }

[annotation."test.reaction"]
shared = true
keyed = true

[annotation."test.saved"]
shared = false

[annotation."test.saved".fields]
note   = { kind = "text", max = 100 }
remind = { kind = "ref" }

[annotation."test.pin"]
shared = true
per = "object"
verb = "edit"
on = ["test.note", "test.post"]
"#;

pub async fn world() -> World {
    let (url, admin_url) = fresh_database().await;
    let store = Store::connect(&url).await.expect("connecting the store");
    let host = format!("acme-{}.example", NEXT_DB.load(Ordering::SeqCst));
    let created = store
        .create_test_org(&host, "Acme", "Ada")
        .await
        .expect("creating org");
    let root = created.root;
    let ctx = PermissionContext::new(created.org, created.owner);
    let test: Namespace = "test".parse().unwrap();
    store
        .register_types(&ctx, &test, TEST_TYPES)
        .await
        .expect("registering test types");
    // Restricted, so that only the grants a test gives reach it: an open space gives All
    // Members Contributor (decision 0061), which `tests/everyone.rs` tests.
    let mut new = scribant_store::NewObject::new(
        "coldline.space".parse().unwrap(),
        root.id,
        serde_json::json!({ "name": "Engineering" }),
    );
    new.inherits = false;
    let space = store.create(&ctx, new).await.expect("creating space");
    World {
        store,
        url,
        admin_url,
        host,
        ctx,
        root: root.id,
        space: space.id,
    }
}

impl World {
    /// The org's audit actions, oldest first, read as a superuser.
    pub async fn audit_actions(&self, org: OrgId) -> Vec<String> {
        let mut admin = PgConnection::connect(&self.admin_url).await.unwrap();
        sqlx::query_scalar("SELECT action FROM audit.log WHERE org_id = $1 ORDER BY seq")
            .bind(org.as_uuid())
            .fetch_all(&mut admin)
            .await
            .unwrap()
    }

    pub async fn new_box(&self, parent: ObjectId, name: &str) -> scribant_model::Object {
        self.store
            .create(
                &self.ctx,
                scribant_store::NewObject::new(
                    "test.box".parse().unwrap(),
                    parent,
                    serde_json::json!({ "name": name }),
                ),
            )
            .await
            .expect("creating box")
    }

    pub async fn new_note(
        &self,
        parent: ObjectId,
        body: serde_json::Value,
    ) -> scribant_model::Object {
        self.store
            .create(
                &self.ctx,
                scribant_store::NewObject::new("test.note".parse().unwrap(), parent, body),
            )
            .await
            .expect("creating note")
    }

    /// A pool on the store's own role, for checks the store's API does not expose.
    pub async fn raw(&self) -> PgPool {
        PgPoolOptions::new()
            .max_connections(2)
            .connect(&self.url)
            .await
            .unwrap()
    }

    /// Runs `sql` (returning one bigint column `n`) inside a transaction scoped to `org`.
    pub async fn count_in(&self, org: OrgId, sql: &'static str) -> i64 {
        let pool = self.raw().await;
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
            .bind(org.to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        let n: i64 = sqlx::query(sql)
            .fetch_one(&mut *tx)
            .await
            .unwrap()
            .try_get("n")
            .unwrap();
        tx.commit().await.unwrap();
        n
    }

    /// A context for another user of the same org.
    pub fn ctx_as(&self, user: PrincipalId) -> PermissionContext {
        PermissionContext::new(self.ctx.org(), user)
    }

    /// The id of the explicit grant of `role` to `principal` on `object`.
    pub async fn grant_id(
        &self,
        object: ObjectId,
        principal: PrincipalId,
        role: &RoleName,
    ) -> GrantId {
        self.grant_where(
            "SELECT id FROM grants WHERE object_id = $1 AND principal_id = $2 AND role = $3 \
             AND field IS NULL",
            object,
            principal,
            role.as_str(),
        )
        .await
    }

    /// The id of the grant `field` gives `principal` on `object` (decision 0030).
    pub async fn field_grant_id(
        &self,
        object: ObjectId,
        field: &str,
        principal: PrincipalId,
    ) -> GrantId {
        self.grant_where(
            "SELECT id FROM grants WHERE object_id = $1 AND principal_id = $2 AND field = $3",
            object,
            principal,
            field,
        )
        .await
    }

    async fn grant_where(
        &self,
        sql: &'static str,
        object: ObjectId,
        principal: PrincipalId,
        third: &str,
    ) -> GrantId {
        let pool = self.raw().await;
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
            .bind(self.ctx.org().to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        let id: uuid::Uuid = sqlx::query_scalar(sql)
            .bind(object.as_uuid())
            .bind(principal.as_uuid())
            .bind(third)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        pool.close().await;
        GrantId::from_uuid(id)
    }

    /// Checks the stored access boundaries from first principles (spec 4.14): an object is a
    /// boundary exactly when it is the root, does not inherit, caps what it inherits (decision
    /// 0052), or has grants; and points at the
    /// nearest boundary at or above it.
    pub async fn check_boundaries(&self) {
        let org = self.ctx.org();
        assert_eq!(
            self.count_in(
                org,
                "SELECT count(*) AS n FROM objects o WHERE o.is_boundary <> \
                 (o.parent_id IS NULL OR NOT o.inherits OR o.inherits_capped OR EXISTS (SELECT 1 FROM grants g WHERE g.object_id = o.id))"
            )
            .await,
            0,
            "boundary flags"
        );
        assert_eq!(
            self.count_in(
                org,
                "SELECT count(*) AS n FROM objects o WHERE o.acl_root <> ( \
                 SELECT a.id FROM unnest(o.path || o.id) WITH ORDINALITY AS a (id, ord) \
                 JOIN objects b ON b.id = a.id WHERE b.is_boundary ORDER BY a.ord DESC LIMIT 1)"
            )
            .await,
            0,
            "acl_root is the nearest boundary"
        );
        assert_eq!(
            self.count_in(
                org,
                "SELECT count(*) AS n FROM access_entries e JOIN objects b ON b.id = e.boundary_id WHERE NOT b.is_boundary"
            )
            .await,
            0,
            "entries only at boundaries"
        );
        self.check_ancestors().await;
    }

    /// Checks that `object_ancestors` holds exactly each object's path (decision 0185).
    pub async fn check_ancestors(&self) {
        let org = self.ctx.org();
        assert_eq!(
            self.count_in(
                org,
                "SELECT count(*) AS n FROM object_ancestors x JOIN objects o ON o.id = x.object_id \
                 WHERE x.ancestor_id <> ALL (o.path)"
            )
            .await,
            0,
            "no ancestor that is not on the path"
        );
        assert_eq!(
            self.count_in(
                org,
                "SELECT count(*) AS n FROM objects o CROSS JOIN LATERAL unnest(o.path) AS a (id) \
                 WHERE NOT EXISTS (SELECT 1 FROM object_ancestors x WHERE x.object_id = o.id AND x.ancestor_id = a.id)"
            )
            .await,
            0,
            "every ancestor on the path"
        );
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

/// Adds `name` to the org, checked, and verified if `verified`.
#[allow(dead_code, reason = "not every test uses it")]
pub async fn mail_domain(w: &World, ctx: &PermissionContext, name: &str, verified: bool) {
    w.store
        .add_org_file_key(
            ctx.org(),
            &scribant_store::SealedFileKey {
                version: 1,
                sealed: vec![1; 60],
            },
        )
        .await
        .unwrap();
    w.store
        .add_mail_domain(
            ctx,
            &scribant_store::NewMailDomain {
                id: uuid::Uuid::now_v7(),
                name: name.to_owned(),
                dkim: scribant_store::NewDkimKey {
                    selector: "scribant-202612".into(),
                    public_key: vec![0x30, 1, 2, 3],
                    sealed: vec![7; 40],
                    key_version: 1,
                },
            },
        )
        .await
        .unwrap();
    w.store
        .record_mail_domain_check(ctx, name, &serde_json::json!({}), verified)
        .await
        .unwrap();
}
