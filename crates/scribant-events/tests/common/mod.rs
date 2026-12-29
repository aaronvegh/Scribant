//! A real PostgreSQL for the fan-out tests (CLAUDE.md: storage is never mocked), and a client
//! that applies what a subscription delivers the way the client core will (spec 5.6).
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

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use scribant_authz::{Action, CoreVerb};
use scribant_events::{Delivery, Hub, Scope, Subscription};
use scribant_model::{
    Annotation, AnnotationChange, AnnotationId, Namespace, Object, ObjectId, PrincipalId,
};
use scribant_store::{PermissionContext, Store};
use sqlx::postgres::{PgPool, PgPoolOptions};
use sqlx::{Connection, PgConnection, Row};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, ImageExt};
use testcontainers_modules::postgres::Postgres;
use tokio::sync::OnceCell;
use uuid::Uuid;

static SERVER: OnceCell<(ContainerAsync<Postgres>, String)> = OnceCell::const_new();
static NEXT_DB: AtomicU32 = AtomicU32::new(0);

/// How long a client waits for its subscription to reach the head of the log.
/// Generous, since every wait ends as soon as what it waits for happens: CI runs three test
/// binaries at a time beside another runner's build, on a VM of six cores (decision 0095).
const PATIENCE: Duration = Duration::from_mins(1);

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
        "e{}_{}",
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

/// Test types: a box that nests in spaces and in itself, and a note that lives in boxes.
pub const TEST_TYPES: &str = r#"
[type."test.box"]
version = 1
parents = ["coldline.space", "test.box", "test.room"]
capabilities = { container = [], versioned = "full" }

[type."test.box".fields]
name = { kind = "text", required = true, max = 100 }
# Grants its members, as a private channel's do: a change to it alters only their access
# (decision 0168).
members = { kind = "list", of = { kind = "principal" }, grants = "coldline.contributor" }

[type."test.note"]
version = 1
parents = ["test.box", "test.room"]
capabilities = { versioned = "edits" }

[type."test.note".fields]
text = { kind = "markdown" }
# Grants each person or group it names, so that a change to it alters only their access
# (decision 0168).
to = { kind = "list", of = { kind = "principal" }, grants = "coldline.viewer" }

# A container whose snapshots hold only its two newest children (decision 0054).
[type."test.room"]
version = 1
parents = ["coldline.space"]
capabilities = { container = ["test.note", "test.box"], window = 2 }

[type."test.room".fields]
name = { kind = "text", required = true, max = 100 }

# A reaction, seen by everyone who can view the object (decision 0028).
[annotation."test.reaction"]
shared = true
keyed = true

[annotation."test.reaction".fields]
note = { kind = "text", max = 40 }

# A saved item, seen by its holder alone.
[annotation."test.saved"]
shared = false

[annotation."test.saved".fields]
note = { kind = "text", max = 40 }
"#;

/// One org, `acme.example`, with the test types and one space owned by Ada, its first Owner,
/// and three more members.
pub struct World {
    pub store: Store,
    pub hub: Hub,
    pub url: String,
    raw: PgPool,
    pub ada: PermissionContext,
    pub ben: PermissionContext,
    pub cy: PermissionContext,
    pub di: PermissionContext,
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
    let hub = Hub::start(store.clone()).await.expect("starting the hub");
    let raw = PgPoolOptions::new()
        .max_connections(2)
        .connect(&url)
        .await
        .unwrap();
    World {
        store,
        hub,
        url,
        raw,
        ada,
        ben: others[0].clone(),
        cy: others[1].clone(),
        di: others[2].clone(),
        root: created.root.id,
        space: space.id,
    }
}

impl World {
    pub async fn new_box(&self, ctx: &PermissionContext, parent: ObjectId, name: &str) -> Object {
        self.store
            .create(
                ctx,
                scribant_store::NewObject::new(
                    "test.box".parse().unwrap(),
                    parent,
                    serde_json::json!({ "name": name }),
                ),
            )
            .await
            .expect("creating box")
    }

    pub async fn new_note(&self, ctx: &PermissionContext, parent: ObjectId, text: &str) -> Object {
        self.store
            .create(
                ctx,
                scribant_store::NewObject::new(
                    "test.note".parse().unwrap(),
                    parent,
                    serde_json::json!({ "text": text }),
                ),
            )
            .await
            .expect("creating note")
    }

    /// The last sequence number committed in the org.
    pub async fn head(&self) -> u64 {
        let reader = self.store.reader(&self.ada).await.unwrap();
        let head = reader.head();
        reader.finish().await.unwrap();
        head
    }

    pub async fn can_view(&self, ctx: &PermissionContext, id: ObjectId) -> bool {
        matches!(
            self.store.can(ctx, id, &Action::Core(CoreVerb::View)).await,
            Ok(true)
        )
    }

    /// A pool on the store's own role, for reading what the store's API does not expose.
    pub fn raw(&self) -> PgPool {
        self.raw.clone()
    }

    /// Every object in the org, with its ancestors and version, read past the permission
    /// checks so that the test can work out on its own what each user should hold.
    pub async fn all_objects(&self) -> BTreeMap<ObjectId, (Vec<ObjectId>, u64)> {
        let pool = self.raw();
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
            .bind(self.ada.org().to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        let rows = sqlx::query("SELECT id, path, version FROM objects")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        rows.iter()
            .map(|row| {
                let path: Vec<Uuid> = row.get("path");
                let version: i64 = row.get("version");
                (
                    ObjectId::from_uuid(row.get("id")),
                    (
                        path.into_iter().map(ObjectId::from_uuid).collect(),
                        u64::try_from(version).unwrap(),
                    ),
                )
            })
            .collect()
    }

    /// The objects `ctx`'s user holds an annotation on, private or shared: their own scope,
    /// before access (decision 0184).
    pub async fn own(&self, ctx: &PermissionContext) -> BTreeSet<ObjectId> {
        let pool = self.raw();
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
            .bind(self.ada.org().to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        let ids: Vec<Uuid> =
            sqlx::query_scalar("SELECT object_id FROM annotations WHERE holder = $1")
                .bind(ctx.actor().as_uuid())
                .fetch_all(&mut *tx)
                .await
                .unwrap();
        tx.commit().await.unwrap();
        ids.into_iter().map(ObjectId::from_uuid).collect()
    }

    /// What `ctx`'s user should hold for `scopes`: every object in them they can view, worked
    /// out object by object with `can()`, not with the subscription's own query.
    pub async fn expected(
        &self,
        ctx: &PermissionContext,
        scopes: &[Scope],
    ) -> BTreeMap<ObjectId, (Vec<ObjectId>, u64)> {
        let own = if scopes.contains(&Scope::Own) {
            self.own(ctx).await
        } else {
            BTreeSet::new()
        };
        let mut expected = BTreeMap::new();
        for (id, (path, version)) in self.all_objects().await {
            if (own.contains(&id) || scopes.iter().any(|s| s.contains(id, &path)))
                && self.can_view(ctx, id).await
            {
                expected.insert(id, (path, version));
            }
        }
        expected
    }
}

/// A client: what it holds, applied from its subscription the way the client core will.
pub struct Client {
    pub ctx: PermissionContext,
    pub scopes: Vec<Scope>,
    pub subscription: Option<Subscription>,
    pub cursor: u64,
    /// Object id to (ancestors, version), as delivered.
    pub held: BTreeMap<ObjectId, (Vec<ObjectId>, u64)>,
    /// Everything delivered since the last [`Client::take`], but the directory.
    pub log: Vec<Delivery>,
    /// The directory, as last delivered.
    pub directory: Option<scribant_store::Directory>,
    /// Objects gained that could not be fetched, because a later change had already taken
    /// them away again; the client forgets them when it is told.
    pub unfetchable: Vec<ObjectId>,
    /// The annotations held, on held objects (decision 0028).
    pub annotations: BTreeMap<AnnotationId, Annotation>,
    /// Every annotation ever delivered to this client, in snapshots, events or fetches.
    pub seen: Vec<Annotation>,
    /// Whether it says what it holds where access changed, as a client from before decision
    /// 0183 cannot.
    pub answers_held: bool,
    caught_up: bool,
    /// Snapshots of added scopes still to come.
    awaiting: usize,
}

impl Client {
    pub fn new(ctx: PermissionContext, scopes: Vec<Scope>) -> Self {
        Self {
            ctx,
            scopes,
            subscription: None,
            cursor: 0,
            held: BTreeMap::new(),
            log: Vec::new(),
            directory: None,
            unfetchable: Vec::new(),
            annotations: BTreeMap::new(),
            seen: Vec::new(),
            answers_held: true,
            caught_up: false,
            awaiting: 0,
        }
    }

    /// Subscribes from the client's cursor.
    pub async fn connect(&mut self, hub: &Hub) -> scribant_events::Result<()> {
        if self.cursor == 0 {
            self.held.clear();
            self.annotations.clear();
        }
        self.caught_up = false;
        self.awaiting = 0;
        self.subscription = None;
        self.subscription = Some(
            hub.subscribe(self.ctx.clone(), self.scopes.clone(), self.cursor)
                .await?,
        );
        Ok(())
    }

    /// Adds a scope to the open subscription; its snapshot arrives with the next sync.
    pub async fn add_scope(&mut self, scope: Scope) -> scribant_events::Result<()> {
        self.subscription
            .as_ref()
            .expect("connected")
            .add_scope(scope)
            .await?;
        self.scopes.push(scope);
        self.awaiting += 1;
        Ok(())
    }

    pub fn disconnect(&mut self) {
        self.subscription = None;
    }

    pub fn take(&mut self) -> Vec<Delivery> {
        self.seen.clear();
        std::mem::take(&mut self.log)
    }

    /// Applies deliveries until the client has caught up and its cursor reaches `head`.
    pub async fn sync_to(&mut self, world: &World, head: u64) {
        while !(self.caught_up && self.cursor >= head && self.awaiting == 0) {
            let subscription = self.subscription.as_mut().expect("connected");
            let delivery = tokio::time::timeout(PATIENCE, subscription.next())
                .await
                .unwrap_or_else(|_| {
                    panic!(
                        "no delivery within {PATIENCE:?}: cursor {} of {head}, caught up {}",
                        self.cursor, self.caught_up
                    )
                })
                .expect("subscription ended")
                .expect("subscription failed");
            if let Delivery::Directory { directory, .. } = delivery {
                self.directory = Some(*directory);
                continue;
            }
            self.apply(world, &delivery).await;
            self.log.push(delivery);
        }
    }

    fn in_scope(&self, id: ObjectId, path: &[ObjectId]) -> bool {
        self.scopes.iter().any(|s| s.contains(id, path)) || self.own(id)
    }

    /// Forgets what no scope holds any more, after the scopes change.
    pub fn forget_outside_scopes(&mut self) {
        let held: Vec<(ObjectId, Vec<ObjectId>)> = self
            .held
            .iter()
            .map(|(id, (path, _))| (*id, path.clone()))
            .collect();
        for (id, path) in held {
            if !self.in_scope(id, &path) {
                self.held.remove(&id);
            }
        }
        self.prune();
    }

    /// Whether `id` is in the own scope, by the annotations held on it (decision 0184).
    fn own(&self, id: ObjectId) -> bool {
        let me = self.ctx.actor();
        self.scopes.contains(&Scope::Own)
            && self
                .annotations
                .values()
                .any(|a| a.object == id && a.holder == Some(me))
    }

    /// Before a scope's snapshot: forgets what it replaces. The own scope's replaces the
    /// objects held only for it; another's keeps those, which the own scope still holds.
    fn forget_for_resync(&mut self, scope: &Scope) {
        if *scope == Scope::Own {
            let me = self.ctx.actor();
            let own: BTreeSet<ObjectId> = self
                .annotations
                .values()
                .filter(|a| a.holder == Some(me))
                .map(|a| a.object)
                .collect();
            let scopes = self.scopes.clone();
            self.held.retain(|id, (path, _)| {
                !own.contains(id) || scopes.iter().any(|s| s.contains(*id, path))
            });
        } else {
            let own: Vec<ObjectId> = self
                .held
                .keys()
                .copied()
                .filter(|id| self.own(*id))
                .collect();
            self.held
                .retain(|id, (path, _)| own.contains(id) || !scope.contains(*id, path));
        }
    }

    async fn apply(&mut self, world: &World, delivery: &Delivery) {
        match delivery {
            Delivery::Directory { .. } => unreachable!("kept apart in `sync_to`"),
            Delivery::Held { roots, reply } => {
                let held: Vec<_> = self
                    .held
                    .iter()
                    .filter(|(id, (path, _))| {
                        roots.contains(id) || path.iter().any(|p| roots.contains(p))
                    })
                    .map(|(id, (path, _))| (*id, path.clone()))
                    .collect();
                reply.answer(self.answers_held.then_some(held));
            }
            Delivery::Resync {
                scope,
                seq,
                objects,
                annotations,
            } => {
                self.forget_for_resync(scope);
                self.prune();
                for o in objects {
                    self.held.insert(o.id, (o.path.clone(), o.version));
                }
                for a in annotations {
                    self.keep(a);
                }
                self.cursor = self.cursor.max(*seq);
                if self.caught_up {
                    self.awaiting = self.awaiting.saturating_sub(1);
                }
            }
            Delivery::Events { events, up_to } => {
                for event in events {
                    // The annotation first: whether its object is in the own scope may hang
                    // on it.
                    match &event.annotation {
                        Some(AnnotationChange::Set(a)) => self.keep(a),
                        Some(AnnotationChange::Cleared { id, .. }) => {
                            self.annotations.remove(id);
                        }
                        None => {}
                    }
                    self.place(&event.object);
                }
                self.prune();
                self.cursor = *up_to;
            }
            Delivery::AccessChanged { gained, lost, .. } => {
                for id in lost {
                    self.held.remove(id);
                }
                self.prune();
                for id in gained {
                    // The client fetches what it gains (spec 5.6).
                    match world.store.get(&self.ctx, *id).await {
                        Ok(o) => {
                            self.held.insert(o.id, (o.path.clone(), o.version));
                        }
                        Err(scribant_store::StoreError::NotFound(_)) => {
                            self.unfetchable.push(*id);
                            continue;
                        }
                        Err(e) => panic!("fetching {id}: {e}"),
                    }
                    // With its annotations (decision 0028).
                    match world.store.annotations(&self.ctx, *id).await {
                        Ok(found) => {
                            for a in &found {
                                self.keep(a);
                            }
                        }
                        Err(scribant_store::StoreError::NotFound(_)) => {}
                        Err(e) => panic!("fetching annotations on {id}: {e}"),
                    }
                }
            }
            Delivery::CaughtUp { seq } => {
                self.caught_up = true;
                self.cursor = self.cursor.max(*seq);
            }
        }
    }

    /// Holds an annotation, unless a newer version is held.
    fn keep(&mut self, a: &Annotation) {
        self.seen.push(a.clone());
        match self.annotations.get(&a.id) {
            Some(held) if held.version >= a.version => {}
            _ => {
                self.annotations.insert(a.id, a.clone());
            }
        }
    }

    /// Forgets annotations on objects no longer held.
    pub fn prune(&mut self) {
        let held = &self.held;
        self.annotations.retain(|_, a| held.contains_key(&a.object));
    }

    /// Applies an object from an event: it and everything the client holds below it take
    /// its new place in the tree, and whatever is now outside every scope is dropped.
    fn place(&mut self, o: &Object) {
        let mut prefix = o.path.clone();
        prefix.push(o.id);
        for (path, _) in self.held.values_mut() {
            if let Some(at) = path.iter().position(|a| *a == o.id) {
                let mut moved = prefix.clone();
                moved.extend_from_slice(&path[at + 1..]);
                *path = moved;
            }
        }
        match self.held.get_mut(&o.id) {
            Some(held) if held.1 > o.version => {}
            _ => {
                self.held.insert(o.id, (o.path.clone(), o.version));
            }
        }
        let held: Vec<(ObjectId, Vec<ObjectId>)> = self
            .held
            .iter()
            .map(|(id, (path, _))| (*id, path.clone()))
            .collect();
        for (id, path) in held {
            if !self.in_scope(id, &path) {
                self.held.remove(&id);
            }
        }
    }

    /// The ids of the objects delivered in events since the last take.
    pub fn delivered(&self) -> Vec<ObjectId> {
        delivered(&self.log)
    }

    pub fn user(&self) -> PrincipalId {
        self.ctx.actor()
    }
}

/// The ids of the objects delivered in events.
pub fn delivered(log: &[Delivery]) -> Vec<ObjectId> {
    log.iter()
        .flat_map(|d| match d {
            Delivery::Events { events, .. } => events.iter().map(|e| e.object.id).collect(),
            _ => Vec::new(),
        })
        .collect()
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
