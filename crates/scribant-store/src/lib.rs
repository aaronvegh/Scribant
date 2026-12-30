//! The only PostgreSQL access layer. Every query takes a permission context (spec 6.3).
//!
//! Used by: Server.
//!
//! Every operation runs in a transaction that names its org, and row-level security refuses
//! rows from any other org (spec 6.5). Writes to one org are serialised on the org's row, which
//! keeps tree changes such as moves free of races (spec 6.3, "Write ordering").
//!
//! Every operation checks access through `scribant-authz` before it changes or returns
//! anything (spec 4.14, decision 0008). The acting user's groups, org roles and grants are read
//! in the operation's own transaction, so changes take effect at once.

mod access;
mod annotations;
mod attachments;
mod audit;
pub mod backup;
mod backups;
mod console;
mod contacts;
mod context;
mod devices;
mod direct;
mod directory;
mod documents;
mod emergency;
mod enrolment;
mod error;
mod everyone;
mod feed;
mod field_grants;
mod files;
mod floor;
mod grants;
mod health;
mod home;
mod hosts;
mod jobs;
mod journal;
mod library;
mod links;
mod mail;
mod mail_domains;
mod messaging;
mod mutations;
mod notifications;
mod objects;
mod offboard;
mod outgoing;
mod people;
mod policies;
mod previews;
mod purge;
mod push;
mod query;
mod received;
mod reports;
mod rows;
mod search;
mod settings;
mod shared;
mod templates;
mod upgrades;
mod write;

use scribant_authz::OrgAction;
use scribant_model::{
    Clock, Manifest, Namespace, Object, ObjectId, OrgId, PrincipalId, RoleName, SystemClock,
    TypeDecl, TypeRef, TypeRegistry, builtin, validate_body,
};
use serde_json::json;
use sqlx::postgres::{PgPool, PgPoolOptions};
use sqlx::{Postgres, Row, Transaction};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use time::{Date, OffsetDateTime};

pub use annotations::DueAnnotation;
pub use audit::{AUDIT_PAGE, AUDIT_ROLE, AuditChain, AuditEntry, AuditQuery, install_audit};
pub use backups::{
    BACKUP_HOURS, BACKUP_RETRY, BackupBucket, BackupDue, BackupOutcome, BackupPlace, BackupRun,
    BackupSchedule, BackupStatus, BackupWork, BackupsKept, MAX_BACKUP_KEEP_DAYS, NewBackupSettings,
};
pub use console::{ConsolePerson, ConsoleSpace, PendingCode};
pub use contacts::{Contact, MAX_CONTACTS};
pub use context::PermissionContext;
pub use devices::{Device, DeviceState, EnrolledDevice, Revoked, SignInDevice, SignedIn};
pub use directory::{Directory, GroupEntry, NavEntry, Person};
pub use documents::{
    COMPACT_AFTER, DOCUMENTS_CHANNEL, DocumentListener, DocumentState, DocumentUpdate,
    DocumentUpdates, DocumentWake,
};
pub use emergency::{
    EMERGENCY_HOURS, EMERGENCY_HOURS_MAX, EMERGENCY_REASON_CHARS, EmergencyRequest, EmergencyState,
};
pub use enrolment::{
    ENROLMENT_CODE_HOURS, IssuedCode, NewEnrolment, OFFER_MINUTES, OrgSigningKey, PublicOrg,
};
pub use error::{Result, StoreError};
pub use everyone::ALL_MEMBERS;
pub use feed::{CursorCheck, EventHead, FeedEvent, Listener, Reader, Room, Scope, Wake};
pub use files::{
    BlobInfo, Content, DOWNLOAD_LIFETIME, Finished, NewBlob, NewThumbnail, NewUpload, PART_BYTES,
    Rendition, SealedFileKey, UPLOAD_LIFETIME, Upload, UploadTarget, VersionWork, parts_for,
};
pub use grants::{Grant, MAX_REASON_CHARS};
pub use health::{HealthNumbers, JobBacklog, Stored};
pub use home::{Home, HomeState};
pub use hosts::OrgHost;
pub use jobs::{
    EVENT_LOG_DAYS, JOBS_CHANNEL, Job, JobId, JobKind, JobListener, MAX_ATTEMPTS, ParkedJob,
    backoff,
};
pub use journal::{EVENTS_CHANNEL, Reach};
pub use library::FileVersion;
pub use links::LinkedObject;
pub use mail::{MAX_DELEGATES, Mailbox, MailboxEntry, RoleMailboxChange};
pub use mail_domains::{
    AddressTarget, DkimKey, MAX_DOMAIN_CHARS, MAX_LOCAL_PART_CHARS, MailAddress, MailDomain,
    NewDkimKey, NewMailDomain, check_local_part, check_mail_domain, split_address,
};
pub use messaging::{ActionClaim, Audience, MAX_AUDIENCE};
pub use mutations::{MAX_BATCH, Mutation, MutationResult, Operation, RESULT_DAYS};
pub use notifications::{
    MAX_RECIPIENTS, MAX_TEXT_CHARS, MAX_TITLE_CHARS, NOTIFICATION_DAYS, Notification, Reason,
    Remind,
};
pub use objects::{HistoryEntry, NewObject};
pub use offboard::Offboarded;
pub use outgoing::{
    BOUNCES_TO_STOP, Bounced, Delivered, OutgoingMail, OutgoingRecipient, OutgoingStatus,
    UNDELIVERABLE_DAYS, bounce_address, bounced_item, message_id_of,
};
pub use people::{MAX_GROUP_NESTING, MAX_NAME_CHARS};
pub use policies::{MAX_DEVICES_LIMIT, Policies, Policy, PolicyChange};
pub use previews::{CachedPreview, MAX_PREVIEW_URL, PREVIEW_DAYS};
pub use purge::Purged;
pub use push::{PushEnvironment, PushIdentity, PushTarget, PushTargets};
pub use received::{Named, QUARANTINE_DAYS, Quarantine, Received, ReceivedFile, ReceivedMail};
pub use search::{IndexChanges, IndexItem, SearchHit, SearchScope};
pub use settings::{MAX_SETTING_KEY_CHARS, MAX_SETTINGS_BYTES, StoredSetting};
pub use shared::SHARED_PAGE;
pub use upgrades::{
    HELPER_SEEN, Upgrade, UpgradeAsked, UpgradeOutcome, UpgradeProgress, UpgradeStatus, UpgradeStep,
};

/// A newly created org.
#[derive(Debug, Clone)]
pub struct NewOrg {
    /// The org.
    pub org: OrgId,
    /// Its root object.
    pub root: Object,
    /// Its first Owner.
    pub owner: PrincipalId,
    /// The Owner's enrolment code.
    pub owner_code: IssuedCode,
}

/// What setting up an org needs (spec 6.9).
#[derive(Debug, Clone)]
pub struct OrgSetup<'a> {
    /// Its id, chosen by the caller, who seals the signing key for it.
    pub id: OrgId,
    /// The host name it is reached at (spec 5.2).
    pub host: &'a str,
    /// Its name.
    pub name: &'a str,
    /// Its first Owner's name.
    pub owner_name: &'a str,
    /// Its signing key (spec 5.2).
    pub signing_key: OrgSigningKey,
    /// The hash of the first Owner's enrolment code (spec 5.3).
    pub owner_code: [u8; 32],
}

/// The store: a pool of connections to one Scribant database.
#[derive(Debug, Clone)]
pub struct Store {
    pool: PgPool,
    /// Days whose event partition is known to exist (spec 6.3).
    partitions: Arc<Mutex<BTreeSet<Date>>>,
    /// Where every time the store writes or compares comes from (decision 0071).
    clock: Arc<dyn Clock>,
}

/// How the server's connections are made: from `url`, with PostgreSQL's JIT compiler off.
/// The store's queries are short, but those that read an org's objects with their permissions
/// are costed high enough that PostgreSQL compiled them first: on a copy of the large org a
/// reconnect's read of what the user can view took 306 ms, 275 of them compiling it (decision
/// 0184's measuring).
///
/// # Errors
/// If `url` is not a PostgreSQL URL.
fn connect_options(url: &str) -> Result<sqlx::postgres::PgConnectOptions> {
    let options: sqlx::postgres::PgConnectOptions = url.parse()?;
    Ok(options.options([("jit", "off")]))
}

impl Store {
    /// Connects to `url`, checks that the role cannot bypass row-level security, and runs any
    /// pending migrations.
    ///
    /// # Errors
    /// If the database cannot be reached, the role is unsafe, or a migration fails.
    pub async fn connect(url: &str) -> Result<Self> {
        Self::connect_with(url, 16).await
    }

    /// [`Store::connect`], holding at most `connections` connections at once: a server's
    /// workers, subscribers and jobs share them (decision 0169).
    ///
    /// # Errors
    /// As [`Store::connect`].
    pub async fn connect_with(url: &str, connections: u32) -> Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(connections)
            .connect_with(connect_options(url)?)
            .await?;
        Self::from_pool(pool).await
    }

    /// Uses an existing pool. Checks the role and the audit schema, and runs pending migrations,
    /// as [`Store::connect`].
    ///
    /// # Errors
    /// If the role is unsafe, the audit schema is missing or exposed to this role (decision
    /// 0009), or a migration fails.
    pub async fn from_pool(pool: PgPool) -> Result<Self> {
        let row = sqlx::query("SELECT current_user::text AS name, rolsuper, rolbypassrls FROM pg_roles WHERE rolname = current_user")
            .fetch_one(&pool)
            .await?;
        let (name, superuser, bypass): (String, bool, bool) = (
            row.try_get("name")?,
            row.try_get("rolsuper")?,
            row.try_get("rolbypassrls")?,
        );
        if superuser || bypass {
            return Err(StoreError::UnsafeRole(name));
        }
        audit::check(&pool).await?;
        floor::check(&pool).await?;
        // A database that a newer release has added to is still this one's to use, if the
        // release says so: the version before runs again when the new one does not start
        // (decision 0200).
        sqlx::migrate!("./migrations")
            .set_ignore_missing(true)
            .run(&pool)
            .await?;
        Ok(Self {
            pool,
            partitions: Arc::new(Mutex::new(BTreeSet::new())),
            clock: Arc::new(SystemClock),
        })
    }

    /// This store on `clock` instead of the system clock. Only `scribant fixtures` and tests
    /// use another clock; the running server never does (decision 0071).
    #[must_use]
    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = clock;
        self
    }

    /// The clock every time the store uses comes from.
    #[must_use]
    pub fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    /// The time now, by the store's clock.
    #[must_use]
    pub fn now(&self) -> OffsetDateTime {
        self.clock.now()
    }

    /// Checks that the database answers, for readiness probes.
    ///
    /// # Errors
    /// If it does not.
    pub async fn ping(&self) -> Result<()> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }

    /// Starts a transaction with its time, the clock's now, set for `coldline_now()` (decision
    /// 0071).
    async fn start(&self) -> Result<Transaction<'static, Postgres>> {
        let mut tx = self.begin_whole().await?;
        self.set_time(&mut tx).await?;
        Ok(tx)
    }

    /// Starts a read-only transaction that sees one moment, with its time set as
    /// [`Store::start`] sets it.
    async fn start_read_only(&self) -> Result<Transaction<'static, Postgres>> {
        let mut tx = self.begin_whole().await?;
        // First: the isolation level must be set before any query.
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
            .execute(&mut *tx)
            .await?;
        self.set_time(&mut tx).await?;
        Ok(tx)
    }

    /// Begins a transaction on a connection from the pool, even if the caller is cancelled
    /// meanwhile.
    ///
    /// sqlx's `begin` is not safe to cancel. Dropped after it has sent `BEGIN` and before the
    /// answer, it has not yet counted the transaction, so nothing rolls it back. The connection
    /// goes back to the pool inside an open transaction, and whatever later runs on it outside
    /// a transaction is never committed: a `pg_notify` among it is never delivered. A request
    /// whose client goes away is dropped this way. So the `BEGIN` runs in a task of its own,
    /// which always finishes it: if nobody is waiting for the transaction any more, dropping it
    /// rolls it back as usual.
    async fn begin_whole(&self) -> Result<Transaction<'static, Postgres>> {
        let pool = self.pool.clone();
        tokio::spawn(async move { pool.begin().await })
            .await
            .map_err(|_| sqlx::Error::WorkerCrashed)?
            .map_err(StoreError::from)
    }

    /// Sets the transaction's time, the clock's now, for `coldline_now()`.
    async fn set_time(&self, tx: &mut Transaction<'static, Postgres>) -> Result<()> {
        let now = self
            .now()
            .format(&time::format_description::well_known::Rfc3339)
            .map_err(|e| StoreError::Corrupt(format!("the clock's time: {e}")))?;
        sqlx::query("SELECT set_config('coldline.now', $1, true)")
            .bind(now)
            .execute(&mut **tx)
            .await?;
        Ok(())
    }

    /// Starts a transaction scoped to `org` by row-level security.
    async fn begin(&self, org: OrgId) -> Result<Transaction<'static, Postgres>> {
        let mut tx = self.start().await?;
        sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
            .bind(org.to_string())
            .execute(&mut *tx)
            .await?;
        Ok(tx)
    }

    /// Makes sure the event partitions around today exist (spec 6.3), in a short transaction of
    /// their own, so that the day's first write does not hold a lock on the event log.
    async fn ensure_partitions(&self) -> Result<()> {
        let today = self.now().date();
        let known = self
            .partitions
            .lock()
            .map_err(|_| StoreError::Corrupt("partition cache poisoned".into()))?
            .contains(&today);
        if known {
            return Ok(());
        }
        sqlx::query(
            "SELECT coldline_ensure_event_partition(d) FROM (SELECT $1::date + i AS d FROM generate_series(-1, 1) AS i) days",
        )
        .bind(today)
        .execute(&self.pool)
        .await?;
        self.partitions
            .lock()
            .map_err(|_| StoreError::Corrupt("partition cache poisoned".into()))?
            .insert(today);
        Ok(())
    }

    /// Starts a write: the transaction, scoped to `org`, holding the org's write lock, and its
    /// time.
    async fn begin_write(
        &self,
        org: OrgId,
    ) -> Result<(Transaction<'static, Postgres>, OffsetDateTime)> {
        self.ensure_partitions().await?;
        let mut tx = self.begin(org).await?;
        let now = Self::lock_org(&mut tx, org).await?;
        Ok((tx, now))
    }

    /// Takes the org's write lock for the rest of the transaction and returns the transaction's
    /// time, used for every timestamp the write sets.
    ///
    /// The lock serialises the org's writes, not the rows that merely refer to the org: a
    /// foreign key's check takes `FOR KEY SHARE` on the org's row, which `FOR UPDATE` would
    /// make wait for every write, and every write wait for it (claiming an action, say).
    async fn lock_org(tx: &mut Transaction<'_, Postgres>, org: OrgId) -> Result<OffsetDateTime> {
        let row =
            sqlx::query("SELECT coldline_now() AS now FROM orgs WHERE id = $1 FOR NO KEY UPDATE")
                .bind(org.as_uuid())
                .fetch_optional(&mut **tx)
                .await?
                .ok_or(StoreError::OrgNotFound)?;
        Ok(row.try_get("now")?)
    }

    /// Requires the actor to be an active user of the org.
    async fn require_member(
        tx: &mut Transaction<'_, Postgres>,
        ctx: &PermissionContext,
    ) -> Result<()> {
        if access::load_subject(tx, ctx.actor()).await?.active {
            Ok(())
        } else {
            Err(StoreError::Forbidden {
                action: "use the org".into(),
                object: None,
            })
        }
    }

    /// Builds the org's type registry: the built-in types plus every registered type, in the
    /// order they were registered.
    async fn load_registry(tx: &mut Transaction<'_, Postgres>) -> Result<TypeRegistry> {
        let mut registry = TypeRegistry::with_builtins()?;
        let rows = sqlx::query("SELECT owner, declaration FROM types ORDER BY seq")
            .fetch_all(&mut **tx)
            .await?;
        for row in rows {
            let owner: String = row.try_get("owner")?;
            let owner: Namespace = owner
                .parse()
                .map_err(|e| StoreError::Corrupt(format!("type owner: {e}")))?;
            let decl = TypeDecl::from_json(row.try_get("declaration")?)
                .map_err(|e| StoreError::Corrupt(format!("type declaration: {e}")))?;
            registry
                .register(&owner, decl)
                .map_err(|e| StoreError::Corrupt(format!("type registration: {e}")))?;
        }
        let rows = sqlx::query("SELECT owner, declaration FROM annotation_kinds ORDER BY seq")
            .fetch_all(&mut **tx)
            .await?;
        for row in rows {
            let owner: String = row.try_get("owner")?;
            let owner: Namespace = owner
                .parse()
                .map_err(|e| StoreError::Corrupt(format!("annotation kind owner: {e}")))?;
            let kind = scribant_model::AnnotationKind::from_json(row.try_get("declaration")?)
                .map_err(|e| StoreError::Corrupt(format!("annotation kind: {e}")))?;
            registry
                .register_kind(&owner, kind)
                .map_err(|e| StoreError::Corrupt(format!("annotation kind registration: {e}")))?;
        }
        Ok(registry)
    }

    /// How many orgs the instance holds. A new install's first start makes its master key only
    /// while there are none (decision 0188).
    ///
    /// They are counted by their addresses, which every org has from its creation and which
    /// are read without an org's context, as a sign-in looks one up. `orgs` itself shows a
    /// connection without a context nothing.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub async fn org_count(&self) -> Result<u64> {
        let orgs: i64 = sqlx::query_scalar("SELECT count(DISTINCT org_id) FROM org_hosts")
            .fetch_one(&self.pool)
            .await?;
        Ok(u64::try_from(orgs).unwrap_or(0))
    }

    /// Creates an org, its root object (spec 4.2), its signing key (spec 5.2), and its first
    /// Owner (spec 4.11) with an enrolment code (spec 5.3). The setup CLI calls this; there is
    /// no permission context yet, because the org and its people do not exist.
    ///
    /// # Errors
    /// If the org id or host name is taken, or the names are not valid.
    #[tracing::instrument(skip(self, setup), fields(org = %setup.id, host = setup.host))]
    pub async fn create_org(&self, setup: &OrgSetup<'_>) -> Result<NewOrg> {
        let (org, name, owner_name) = (setup.id, setup.name, setup.owner_name);
        let root = ObjectId::generate();
        let owner = PrincipalId::generate();
        let registry = TypeRegistry::with_builtins()?;
        let decl = registry
            .latest(&builtin::org())
            .ok_or_else(|| StoreError::UnknownType(builtin::org().to_string()))?
            .clone();
        let body = validate_body(&decl, &json!({ "name": name }))?.body;
        let owner_name = people::check_name(owner_name)?;
        let host = check_host(setup.host)?;

        self.ensure_partitions().await?;
        let mut tx = self.begin(org).await?;
        Self::insert_org(&mut tx, org, root, &host).await?;
        let now = Self::lock_org(&mut tx, org).await?;
        enrolment::insert_signing_key(&mut tx, org, &setup.signing_key, now).await?;
        people::insert_user(&mut tx, org, owner, owner_name, now, None).await?;
        people::insert_org_role(
            &mut tx,
            org,
            owner,
            scribant_authz::OrgRole::Owner,
            now,
            None,
        )
        .await?;
        let object = Object {
            id: root,
            org,
            type_ref: decl.type_ref.clone(),
            parent: None,
            path: Vec::new(),
            version: 1,
            created_at: now,
            created_by: owner,
            modified_at: now,
            modified_by: owner,
            owner,
            inherits: true,
            inherits_capped: false,
            retention_class: None,
            classification: None,
            state: scribant_model::State::Live,
            trash: None,
            lifecycle_state: None,
            legal_hold: false,
            body,
        };
        objects::insert(&mut tx, &object, root).await?;
        objects::write_fields(&mut tx, &decl, &object).await?;
        objects::record_history(
            &mut tx,
            &decl,
            &object,
            "create",
            json!({ "body": { "new": object.body } }),
        )
        .await?;
        journal::record(
            &mut tx,
            org,
            Some(owner),
            journal::Change {
                kind: "org_created",
                object: Some(&object),
                principal: Some(owner),
                reach: journal::Reach::None,
                properties: None,
                details: json!({ "host": host }),
            },
        )
        .await?;
        // All Members, holding the Owner, after the org's own event (decision 0061).
        everyone::all_members(&mut tx, org, now).await?;
        let owner_code =
            enrolment::insert_owner_code(&mut tx, org, owner, &setup.owner_code, now).await?;
        jobs::enqueue_org_jobs(&mut tx, org, now).await?;
        tx.commit().await?;
        tracing::info!(org = %org, "org created");
        Ok(NewOrg {
            org,
            root: object,
            owner,
            owner_code,
        })
    }

    /// Inserts the org's row and its host name.
    async fn insert_org(
        tx: &mut Transaction<'_, Postgres>,
        org: OrgId,
        root: ObjectId,
        host: &str,
    ) -> Result<()> {
        sqlx::query("INSERT INTO orgs (id, root_id) VALUES ($1, $2)")
            .bind(org.as_uuid())
            .bind(root.as_uuid())
            .execute(&mut **tx)
            .await?;
        let inserted =
            sqlx::query("INSERT INTO org_hosts (host, org_id, main) VALUES ($1, $2, true)")
                .bind(host)
                .bind(org.as_uuid())
                .execute(&mut **tx)
                .await;
        if let Err(sqlx::Error::Database(e)) = &inserted
            && e.is_unique_violation()
        {
            return Err(StoreError::HostTaken(host.to_owned()));
        }
        inserted?;
        Ok(())
    }

    /// The org's root object, which every active member may view (decision 0008).
    ///
    /// # Errors
    /// If the org is not found, or the actor is not an active user of it.
    pub async fn root(&self, ctx: &PermissionContext) -> Result<Object> {
        let mut tx = self.begin(ctx.org()).await?;
        Self::require_member(&mut tx, ctx).await?;
        let row = sqlx::query("SELECT root_id FROM orgs WHERE id = $1")
            .bind(ctx.org().as_uuid())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::OrgNotFound)?;
        let root = ObjectId::from_uuid(row.try_get("root_id")?);
        let object = objects::fetch(&mut tx, root).await?;
        tx.commit().await?;
        Ok(object)
    }

    /// Registers the types, roles and kinds of annotation declared in a plugin manifest under
    /// `owner`, its namespace (spec 4.4, 4.9, decision 0028). A kind already registered
    /// unchanged is left as it is. Either everything in the manifest is registered, or nothing is. Needs an
    /// Owner or Admin, who approve plugins (spec 4.11).
    ///
    /// # Errors
    /// If the actor may not, or a declaration or its registration is refused.
    #[tracing::instrument(skip(self, manifest), fields(org = %ctx.org()))]
    pub async fn register_types(
        &self,
        ctx: &PermissionContext,
        owner: &Namespace,
        manifest: &str,
    ) -> Result<(Vec<TypeRef>, Vec<RoleName>)> {
        let manifest = Manifest::parse(manifest)?;
        let (mut tx, now) = self.begin_write(ctx.org()).await?;
        let mut registry = Self::load_registry(&mut tx).await?;
        access::Authz::load(&mut tx, ctx, &registry, now)
            .await?
            .require_org(OrgAction::RegisterTypes)?;
        let mut registered = Vec::new();
        for decl in manifest.types {
            let type_ref = decl.type_ref.clone();
            let stored = decl.to_json();
            registry.register(owner, decl)?;
            sqlx::query(
                "INSERT INTO types (org_id, name, version, owner, declaration, registered_at, registered_by) VALUES ($1, $2, $3, $4, $5, $6, $7)",
            )
            .bind(ctx.org().as_uuid())
            .bind(type_ref.name.as_str())
            .bind(i32::try_from(type_ref.version).map_err(|_| StoreError::Corrupt("type version too large".into()))?)
            .bind(owner.as_str())
            .bind(stored)
            .bind(now)
            .bind(ctx.actor().as_uuid())
            .execute(&mut *tx)
            .await?;
            registered.push(type_ref);
        }
        let mut kinds = Vec::new();
        for kind in manifest.annotations {
            scribant_authz::kind_verb(&kind).map_err(StoreError::AnnotationRefused)?;
            let name = kind.name.clone();
            let known = registry.kind(&name).is_some();
            let stored = kind.to_json();
            registry.register_kind(owner, kind)?;
            if known {
                continue;
            }
            sqlx::query(
                "INSERT INTO annotation_kinds (org_id, name, owner, declaration, registered_at, registered_by) VALUES ($1, $2, $3, $4, $5, $6)",
            )
            .bind(ctx.org().as_uuid())
            .bind(name.as_str())
            .bind(owner.as_str())
            .bind(stored)
            .bind(now)
            .bind(ctx.actor().as_uuid())
            .execute(&mut *tx)
            .await?;
            kinds.push(name);
        }
        let mut catalog = access::load_catalog(&mut tx, &registry).await?;
        let mut roles = Vec::new();
        for role in manifest.roles {
            catalog.add_plugin_role(owner, &role, &registry)?;
            let verbs: Vec<&str> = role.verbs.iter().map(String::as_str).collect();
            let types: Option<Vec<&str>> = role
                .types
                .as_ref()
                .map(|t| t.iter().map(scribant_model::TypeName::as_str).collect());
            sqlx::query(
                "INSERT INTO roles (org_id, name, source, owner, verbs, types, created_at, created_by) \
                 VALUES ($1, $2, 'plugin', $3, $4, $5, $6, $7) \
                 ON CONFLICT (org_id, name) DO UPDATE SET verbs = EXCLUDED.verbs, types = EXCLUDED.types",
            )
            .bind(ctx.org().as_uuid())
            .bind(role.name.as_str())
            .bind(owner.as_str())
            .bind(verbs)
            .bind(types)
            .bind(now)
            .bind(ctx.actor().as_uuid())
            .execute(&mut *tx)
            .await?;
            roles.push(role.name);
        }
        check_granting_roles(&registry, &catalog, owner, &registered)?;
        // A changed plugin role changes what its holders may do everywhere it is granted.
        let reach = if roles.is_empty() {
            journal::Reach::None
        } else {
            journal::Reach::Org
        };
        let type_names: Vec<String> = registered.iter().map(ToString::to_string).collect();
        let role_names: Vec<&str> = roles.iter().map(RoleName::as_str).collect();
        let kind_names: Vec<&str> = kinds.iter().map(scribant_model::TypeName::as_str).collect();
        journal::record(
            &mut tx,
            ctx.org(),
            Some(ctx.actor()),
            journal::Change {
                kind: "types_registered",
                object: None,
                principal: None,
                reach,
                properties: None,
                details: json!({ "namespace": owner.as_str(), "types": type_names, "roles": role_names, "annotation_kinds": kind_names }),
            },
        )
        .await?;
        tx.commit().await?;
        Ok((registered, roles))
    }

    /// The org's type registry. Any active member may read it.
    ///
    /// # Errors
    /// If the actor is not an active user, or the stored types cannot be read.
    pub async fn registry(&self, ctx: &PermissionContext) -> Result<TypeRegistry> {
        let mut tx = self.begin(ctx.org()).await?;
        Self::require_member(&mut tx, ctx).await?;
        let registry = Self::load_registry(&mut tx).await?;
        tx.commit().await?;
        Ok(registry)
    }
}

/// A field that grants a role names one that exists, applies to its type, and is the
/// platform's or the declaring namespace's own (spec 4.12, decision 0030).
fn check_granting_roles(
    registry: &TypeRegistry,
    catalog: &scribant_authz::RoleCatalog,
    owner: &Namespace,
    registered: &[scribant_model::TypeRef],
) -> Result<()> {
    for type_ref in registered {
        let decl = registry
            .get(type_ref)
            .ok_or_else(|| StoreError::Corrupt(format!("{type_ref} was just registered")))?;
        for (field, _, granting) in decl.granting_fields() {
            let role = &granting.role;
            let own = role.is_in(owner) || role.is_in(&Namespace::builtin());
            if !own || catalog.get(role).is_none() || catalog.verbs_on(role, decl).is_empty() {
                return Err(StoreError::Declaration(
                    scribant_model::DeclError::Invalid {
                        path: format!("type.\"{}\".fields.{field}.grants", type_ref.name),
                        message: format!(
                            "`{role}` is not a role of the platform or of `{owner}` that applies to this type"
                        ),
                    },
                ));
            }
        }
    }
    Ok(())
}

/// Checks a host name, and returns it in lower case: at most 253 characters, in dot-separated
/// labels of 1 to 63 letters, digits and hyphens that neither start nor end with a hyphen.
///
/// # Errors
/// If it is not such a name.
pub fn check_host(host: &str) -> Result<String> {
    let host = host.to_ascii_lowercase();
    let label_ok = |label: &str| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    if host.is_empty() || host.len() > 253 || !host.split('.').all(label_ok) {
        return Err(StoreError::InvalidName(format!(
            "not a host name: {host:?}"
        )));
    }
    Ok(host)
}

#[cfg(test)]
mod tests {
    use super::connect_options;

    #[test]
    fn the_servers_connections_run_without_postgresqls_jit_compiler() {
        let options =
            connect_options("postgres://scribant:secret@localhost:5432/scribant").unwrap();
        assert_eq!(options.get_options(), Some("-c jit=off"));
        assert_eq!(options.get_database(), Some("scribant"));
        assert!(connect_options("not a url").is_err());
    }
}
