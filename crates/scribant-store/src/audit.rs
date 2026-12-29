//! The audit log (spec 6.12, decision 0009).
//!
//! The `audit` schema belongs to `coldline_audit`, a role that cannot log in. An administrator
//! installs and upgrades it with [`install_audit`]; the server's own role can only call
//! `audit.append`, inside the same transaction as the write and its event (spec 6.2). Each row
//! carries a hash of its contents and of the previous row, per org, so a gap or an edit anywhere
//! in the chain shows.
//!
//! The server reads the log for an Owner, an Admin or an Auditor (spec 4.11, 10.1), and only
//! through two functions of the schema, `audit.read` and `audit.checked` (decision 0192): it
//! still holds nothing on the table, and cannot change or delete a row.

use scribant_authz::OrgAction;
use serde_json::{Value, json};
use sqlx::postgres::PgPool;
use sqlx::{Connection, PgConnection, Postgres, Row, Transaction};
use time::OffsetDateTime;

use scribant_model::{ObjectId, OrgId, PrincipalId};

use crate::Store;
use crate::access::Authz;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::journal::{self, Change, Reach};

/// The role that owns the audit schema. It cannot log in.
pub const AUDIT_ROLE: &str = "coldline_audit";

/// The audit schema's versions, applied in order and never changed once released.
const VERSIONS: &[(i32, &str)] = &[
    (1, include_str!("../audit/0001_log.sql")),
    (2, include_str!("../audit/0002_read.sql")),
];

/// The version this build of the store needs.
const REQUIRED_VERSION: i32 = 2;

/// The most rows one read gives.
pub const AUDIT_PAGE: u32 = 1000;

/// Installs or upgrades the audit schema, connecting as an administrator (a role that can
/// create roles and schemas), and lets `app_role` append to it and nothing more. Safe to run
/// again: it applies only what is missing. The setup CLI runs this at installation and upgrade.
///
/// # Errors
/// If the connection fails, `app_role` is the audit role itself, or a script fails.
pub async fn install_audit(admin_url: &str, app_role: &str) -> Result<()> {
    if app_role == AUDIT_ROLE {
        return Err(StoreError::AuditExposed(
            "the server's role must not be the audit role".into(),
        ));
    }
    let mut admin = PgConnection::connect(admin_url).await?;
    let mut tx = admin.begin().await?;
    create_audit_role(&mut tx).await?;
    sqlx::raw_sql("CREATE SCHEMA IF NOT EXISTS audit AUTHORIZATION coldline_audit")
        .execute(&mut *tx)
        .await?;
    sqlx::raw_sql(
        "SET LOCAL ROLE coldline_audit; \
         CREATE TABLE IF NOT EXISTS audit.versions (version integer PRIMARY KEY, applied_at timestamptz NOT NULL DEFAULT now()); \
         CREATE OR REPLACE FUNCTION audit.version() RETURNS integer LANGUAGE sql STABLE SECURITY DEFINER \
             SET search_path = pg_catalog AS $$ SELECT coalesce(max(version), 0) FROM audit.versions $$; \
         REVOKE ALL ON FUNCTION audit.version() FROM PUBLIC;",
    )
    .execute(&mut *tx)
    .await?;
    let applied: Vec<i32> = sqlx::query_scalar("SELECT version FROM audit.versions")
        .fetch_all(&mut *tx)
        .await?;
    for (version, script) in VERSIONS {
        if !applied.contains(version) {
            sqlx::raw_sql(*script).execute(&mut *tx).await?;
            sqlx::query("INSERT INTO audit.versions (version) VALUES ($1)")
                .bind(version)
                .execute(&mut *tx)
                .await?;
        }
    }
    sqlx::raw_sql("RESET ROLE").execute(&mut *tx).await?;
    for grant in [
        "SELECT format('GRANT USAGE ON SCHEMA audit TO %I', $1::text)",
        "SELECT format('GRANT EXECUTE ON FUNCTION audit.append(uuid, uuid, text, uuid, jsonb, bigint) TO %I', $1::text)",
        "SELECT format('GRANT EXECUTE ON FUNCTION audit.version() TO %I', $1::text)",
        "SELECT format('GRANT EXECUTE ON FUNCTION audit.read(uuid, bigint, integer, uuid, text, uuid, timestamptz, timestamptz, text) TO %I', $1::text)",
        "SELECT format('GRANT EXECUTE ON FUNCTION audit.checked(uuid) TO %I', $1::text)",
    ] {
        let statement: String = sqlx::query_scalar(grant)
            .bind(app_role)
            .fetch_one(&mut *tx)
            .await?;
        sqlx::raw_sql(sqlx::AssertSqlSafe(statement))
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Creates the audit role if it is missing. Roles belong to the whole cluster, so another
/// database may create it at the same moment.
pub(crate) async fn create_audit_role(conn: &mut PgConnection) -> Result<()> {
    sqlx::raw_sql(
        "DO $$ BEGIN \
             CREATE ROLE coldline_audit NOLOGIN; \
         EXCEPTION WHEN duplicate_object OR unique_violation THEN NULL; \
         END $$",
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// Refuses to run unless the audit schema is installed at the version this build needs, and
/// the server's role can append to it but holds nothing on its tables, and does not own it:
/// what it reads, it reads through the schema's functions.
pub(crate) async fn check(pool: &PgPool) -> Result<()> {
    let row = sqlx::query(
        "SELECT \
             to_regprocedure('audit.append(uuid, uuid, text, uuid, jsonb, bigint)') IS NOT NULL AS has_append, \
             to_regprocedure('audit.version()') IS NOT NULL AS has_version, \
             to_regclass('audit.log') IS NOT NULL AS has_log",
    )
    .fetch_one(pool)
    .await?;
    let installed = row.try_get::<bool, _>("has_append")?
        && row.try_get::<bool, _>("has_version")?
        && row.try_get::<bool, _>("has_log")?;
    if !installed {
        return Err(StoreError::AuditNotInstalled(
            "the audit schema is missing; an administrator must install it first".into(),
        ));
    }
    let version: i32 = sqlx::query_scalar("SELECT audit.version()")
        .fetch_one(pool)
        .await?;
    if version < REQUIRED_VERSION {
        return Err(StoreError::AuditNotInstalled(format!(
            "the audit schema is at version {version}; this server needs {REQUIRED_VERSION}"
        )));
    }
    let row = sqlx::query(
        "SELECT \
             has_table_privilege(current_user, 'audit.log', 'SELECT, INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER') AS log_access, \
             has_table_privilege(current_user, 'audit.heads', 'SELECT, INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER') AS heads_access, \
             (SELECT pg_get_userbyid(relowner) FROM pg_class WHERE oid = 'audit.log'::regclass) = current_user AS owns_log, \
             (SELECT pg_get_userbyid(nspowner) FROM pg_namespace WHERE nspname = 'audit') = current_user AS owns_schema, \
             has_schema_privilege(current_user, 'audit', 'CREATE') AS can_create, \
             has_function_privilege(current_user, 'audit.append(uuid, uuid, text, uuid, jsonb, bigint)', 'EXECUTE') AS can_append",
    )
    .fetch_one(pool)
    .await?;
    let exposed = row.try_get::<bool, _>("log_access")?
        || row.try_get::<bool, _>("heads_access")?
        || row.try_get::<bool, _>("owns_log")?
        || row.try_get::<bool, _>("owns_schema")?
        || row.try_get::<bool, _>("can_create")?;
    if exposed {
        return Err(StoreError::AuditExposed(
            "the server's role can read, change or own the audit log; it may only append".into(),
        ));
    }
    if !row.try_get::<bool, _>("can_append")? {
        return Err(StoreError::AuditNotInstalled(
            "the server's role may not append to the audit log".into(),
        ));
    }
    Ok(())
}

/// One audit row.
pub(crate) struct Record<'a> {
    pub(crate) org: OrgId,
    pub(crate) actor: Option<PrincipalId>,
    pub(crate) action: &'a str,
    pub(crate) object: Option<ObjectId>,
    pub(crate) details: Value,
    pub(crate) event_seq: Option<u64>,
}

/// Appends a row to the org's chain, in the caller's transaction.
pub(crate) async fn append(tx: &mut Transaction<'_, Postgres>, r: Record<'_>) -> Result<()> {
    let event_seq = r
        .event_seq
        .map(i64::try_from)
        .transpose()
        .map_err(|_| StoreError::Corrupt("event sequence out of range".into()))?;
    sqlx::query("SELECT audit.append($1, $2, $3, $4, $5, $6)")
        .bind(r.org.as_uuid())
        .bind(r.actor.map(|a| a.as_uuid()))
        .bind(r.action)
        .bind(r.object.map(|o| o.as_uuid()))
        .bind(r.details)
        .bind(event_seq)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// One row of the audit log, as an Owner, an Admin or an Auditor reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct AuditEntry {
    /// Its place in the org's chain, from 1.
    pub seq: u64,
    /// When it was written.
    pub at: OffsetDateTime,
    /// Who did it; nobody for what the server did itself.
    pub actor: Option<PrincipalId>,
    /// What was done, as the store names it: `grant`, `device_revoked`, `policy_changed`.
    pub action: String,
    /// What it was done to, if that is an object.
    pub object: Option<ObjectId>,
    /// What else is recorded of it. Never content.
    pub details: Value,
    /// The row's hash, which covers it and the row before it.
    pub hash: Vec<u8>,
}

/// Which rows of the audit log to read: every condition given must hold.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuditQuery {
    /// Only rows before this one; none for the newest.
    pub before: Option<u64>,
    /// At most this many, and never more than [`AUDIT_PAGE`]; 0 for 100.
    pub limit: u32,
    /// Only what this person did.
    pub actor: Option<PrincipalId>,
    /// Only this action.
    pub action: Option<String>,
    /// Only what was done to this object.
    pub object: Option<ObjectId>,
    /// Only rows written at or after this time.
    pub from: Option<OffsetDateTime>,
    /// Only rows written before this time.
    pub to: Option<OffsetDateTime>,
    /// Only rows whose action or details hold this text, whatever its case.
    pub text: Option<String>,
    /// The rows are being taken out of the org as an export: its first read is itself
    /// audited, with what was asked for (spec 10.4).
    pub export: bool,
}

/// How an org's audit chain stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditChain {
    /// How many rows it has.
    pub rows: u64,
    /// The newest row's hash, to keep somewhere else: a later check that gives another hash
    /// for the same row count means the log was rewritten.
    pub head: Option<Vec<u8>>,
    /// The first row that does not match its contents or the row before it; none if every
    /// row holds.
    pub broken_at: Option<u64>,
}

/// `text` as a pattern that finds it anywhere, with nothing in it read as a wildcard.
fn anywhere(text: &str) -> String {
    let mut pattern = String::with_capacity(text.len() + 2);
    pattern.push('%');
    for c in text.chars() {
        if matches!(c, '\\' | '%' | '_') {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern.push('%');
    pattern
}

fn seq(n: i64) -> Result<u64> {
    u64::try_from(n).map_err(|_| StoreError::Corrupt(format!("audit sequence {n}")))
}

impl Store {
    /// The org's audit log, newest first, a page at a time (spec 6.12, 10.1 "Audit"). Needs
    /// an Owner, an Admin or an Auditor. The first read of an export is audited.
    ///
    /// # Errors
    /// If the actor may not, or a row cannot be read.
    #[tracing::instrument(skip(self, query), fields(org = %ctx.org()))]
    pub async fn audit_log(
        &self,
        ctx: &PermissionContext,
        query: &AuditQuery,
    ) -> Result<Vec<AuditEntry>> {
        let mut tx = self.begin(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        Authz::load(&mut tx, ctx, &registry, self.now())
            .await?
            .require_org(OrgAction::ReadAudit)?;
        let before = query
            .before
            .map(i64::try_from)
            .transpose()
            .map_err(|_| StoreError::Corrupt("audit sequence out of range".into()))?;
        let limit = match query.limit {
            0 => 100,
            n => n.min(AUDIT_PAGE),
        };
        let text = query
            .text
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(anywhere);
        let rows = sqlx::query(
            "SELECT seq, at, actor, action, object_id, details, hash \
             FROM audit.read($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(ctx.org().as_uuid())
        .bind(before)
        .bind(i32::try_from(limit).unwrap_or(i32::MAX))
        .bind(query.actor.map(|a| a.as_uuid()))
        .bind(query.action.as_deref())
        .bind(query.object.map(|o| o.as_uuid()))
        .bind(query.from)
        .bind(query.to)
        .bind(text)
        .fetch_all(&mut *tx)
        .await?;
        let entries = rows
            .iter()
            .map(|row| {
                Ok(AuditEntry {
                    seq: seq(row.try_get("seq")?)?,
                    at: row.try_get("at")?,
                    actor: row
                        .try_get::<Option<uuid::Uuid>, _>("actor")?
                        .map(PrincipalId::from_uuid),
                    action: row.try_get("action")?,
                    object: row
                        .try_get::<Option<uuid::Uuid>, _>("object_id")?
                        .map(ObjectId::from_uuid),
                    details: row.try_get("details")?,
                    hash: row.try_get("hash")?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        tx.commit().await?;
        if query.export && query.before.is_none() {
            let (mut tx, _) = self.org_write(ctx, OrgAction::ReadAudit).await?;
            journal::record(
                &mut tx,
                ctx.org(),
                Some(ctx.actor()),
                Change {
                    kind: "audit_exported",
                    object: None,
                    principal: None,
                    reach: Reach::None,
                    properties: None,
                    details: json!({
                        "actor": query.actor,
                        "action": query.action,
                        "object": query.object,
                        "from": query.from.map(OffsetDateTime::unix_timestamp),
                        "to": query.to.map(OffsetDateTime::unix_timestamp),
                        "text": query.text,
                    }),
                },
            )
            .await?;
            tx.commit().await?;
        }
        Ok(entries)
    }

    /// Walks the org's audit chain from its first row (spec 6.12): how many rows it has, the
    /// newest one's hash, and the first row that does not hold, if any does not. Needs an
    /// Owner, an Admin or an Auditor.
    ///
    /// # Errors
    /// If the actor may not.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn audit_chain(&self, ctx: &PermissionContext) -> Result<AuditChain> {
        let mut tx = self.begin(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        Authz::load(&mut tx, ctx, &registry, self.now())
            .await?
            .require_org(OrgAction::ReadAudit)?;
        let row = sqlx::query("SELECT rows, head, broken_at FROM audit.checked($1)")
            .bind(ctx.org().as_uuid())
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(AuditChain {
            rows: seq(row.try_get("rows")?)?,
            head: row.try_get("head")?,
            broken_at: row
                .try_get::<Option<i64>, _>("broken_at")?
                .map(seq)
                .transpose()?,
        })
    }
}
