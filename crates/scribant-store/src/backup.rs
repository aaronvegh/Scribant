//! The database side of `scribant backup` and `scribant restore` (spec 6.9, 6.11, decision
//! 0039).
//!
//! A backup holds one snapshot open from start to end. `pg_dump` writes the database as that
//! snapshot sees it, and the list of blobs to copy comes from the same snapshot, so the copied
//! content is exactly what the dump refers to. A restore goes into an empty database only.
//!
//! Both connect as a database administrator. The tables force row-level security, so only a
//! superuser, or a role with `BYPASSRLS`, sees every org's rows; and only such a role can read
//! the audit log. The administrator's password is given to `pg_dump` and `pg_restore` in their
//! environment, never on a command line, where other users could see it.

use std::path::Path;

use sqlx::postgres::PgConnectOptions;
use sqlx::{Connection as _, PgConnection, Row as _};
use uuid::Uuid;

use crate::error::{Result, StoreError};

/// The newest migration this build knows. A backup from a database migrated further is from
/// a newer build, and this one cannot restore it.
#[must_use]
pub fn latest_migration() -> i64 {
    sqlx::migrate!("./migrations")
        .iter()
        .map(|m| m.version)
        .max()
        .unwrap_or(0)
}

/// A blob that the snapshot refers to: a file's content or thumbnail, or an upload's parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BlobName {
    /// Its org.
    pub org: Uuid,
    /// Its id, which names it in storage.
    pub id: Uuid,
    /// Its plaintext size.
    pub size: u64,
    /// Whether it is stored content, every part of which must be there, rather than an
    /// upload in progress, which may have only some.
    pub complete: bool,
}

/// What a backup records about the database it was taken from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseFacts {
    /// The role that owns the tables: the server's. A restore needs a role of this name.
    pub app_role: String,
    /// The newest migration applied.
    pub migration: i64,
    /// The audit schema's version.
    pub audit_version: i32,
    /// How many orgs it holds.
    pub orgs: u64,
}

/// How to reach the database as an administrator, split so that the password goes in the
/// environment.
#[derive(Clone)]
struct Admin {
    /// The URL without its password.
    url: String,
    password: Option<String>,
}

impl std::fmt::Debug for Admin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Admin")
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

impl Admin {
    fn parse(admin_url: &str) -> Result<Self> {
        let refused = |why: &str| StoreError::Backup(format!("the administrator's URL {why}"));
        let mut url = url::Url::parse(admin_url).map_err(|_| refused("is not a URL"))?;
        if !matches!(url.scheme(), "postgres" | "postgresql") {
            return Err(refused("must start postgres://"));
        }
        let password = url
            .password()
            .map(|p| {
                percent_encoding::percent_decode_str(p)
                    .decode_utf8()
                    .map(std::borrow::Cow::into_owned)
            })
            .transpose()
            .map_err(|_| refused("has a password that is not UTF-8"))?;
        url.set_password(None)
            .map_err(|()| refused("cannot hold a password"))?;
        Ok(Self {
            url: url.into(),
            password,
        })
    }

    /// Runs one of PostgreSQL's tools with `args`, connected as the administrator.
    async fn run(&self, tool: &Path, args: &[&std::ffi::OsStr]) -> Result<()> {
        let mut command = tokio::process::Command::new(tool);
        command
            .args(args)
            .arg("--no-password")
            .arg(format!("--dbname={}", self.url))
            .env_remove("PGPASSFILE")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        match &self.password {
            Some(password) => command.env("PGPASSWORD", password),
            None => command.env_remove("PGPASSWORD"),
        };
        let name = tool.display();
        let output = command
            .output()
            .await
            .map_err(|e| StoreError::Backup(format!("running {name}: {e}")))?;
        if output.status.success() {
            return Ok(());
        }
        let said = String::from_utf8_lossy(&output.stderr);
        Err(StoreError::Backup(format!(
            "{name} failed ({}): {}",
            output.status,
            said.trim()
        )))
    }
}

/// Connects as the administrator, who must see every row.
async fn connect_admin(admin_url: &str) -> Result<PgConnection> {
    let mut conn = PgConnection::connect(admin_url).await?;
    let row = sqlx::query(
        "SELECT rolsuper OR rolbypassrls AS sees_all FROM pg_roles WHERE rolname = current_user",
    )
    .fetch_one(&mut conn)
    .await?;
    if !row.try_get::<bool, _>("sees_all")? {
        return Err(StoreError::Backup(
            "the administrator must be a superuser or have BYPASSRLS, to see every org's rows and the audit log".into(),
        ));
    }
    Ok(conn)
}

/// The database a URL names.
fn database_of(url: &str) -> Result<String> {
    let options: PgConnectOptions = url
        .parse()
        .map_err(|_| StoreError::Backup("a database URL that does not parse".into()))?;
    Ok(options
        .get_database()
        .unwrap_or_else(|| options.get_username())
        .to_owned())
}

/// One snapshot of the database, held open while a backup is taken.
#[derive(Debug)]
pub struct Snapshot {
    conn: PgConnection,
    id: String,
    admin: Admin,
}

impl Snapshot {
    /// Opens a snapshot of the server's database, as the administrator at `admin_url`, which
    /// must name the same database as `server_url`.
    ///
    /// # Errors
    /// If the URLs name different databases, the administrator cannot see every row, or the
    /// database holds no Scribant data.
    pub async fn begin(admin_url: &str, server_url: &str) -> Result<Self> {
        let (theirs, ours) = (database_of(admin_url)?, database_of(server_url)?);
        if theirs != ours {
            return Err(StoreError::Backup(format!(
                "the administrator's URL names database {theirs:?}, but the server uses {ours:?}"
            )));
        }
        let admin = Admin::parse(admin_url)?;
        let mut conn = connect_admin(admin_url).await?;
        sqlx::raw_sql("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut conn)
            .await?;
        let id: String = sqlx::query_scalar("SELECT pg_export_snapshot()")
            .fetch_one(&mut conn)
            .await?;
        Ok(Self { conn, id, admin })
    }

    /// What the backup records about the database.
    ///
    /// # Errors
    /// If the database holds no Scribant data.
    pub async fn facts(&mut self) -> Result<DatabaseFacts> {
        let app_role: Option<String> = sqlx::query_scalar(
            "SELECT tableowner::text FROM pg_tables WHERE schemaname = 'public' AND tablename = 'objects'",
        )
        .fetch_optional(&mut self.conn)
        .await?;
        let app_role = app_role
            .ok_or_else(|| StoreError::Backup("this database holds no Scribant data".into()))?;
        let migration: i64 = sqlx::query_scalar(
            "SELECT coalesce(max(version), 0) FROM _sqlx_migrations WHERE success",
        )
        .fetch_one(&mut self.conn)
        .await?;
        let audit_version: i32 =
            sqlx::query_scalar("SELECT coalesce(max(version), 0) FROM audit.versions")
                .fetch_one(&mut self.conn)
                .await?;
        let orgs: i64 = sqlx::query_scalar("SELECT count(*) FROM orgs")
            .fetch_one(&mut self.conn)
            .await?;
        Ok(DatabaseFacts {
            app_role,
            migration,
            audit_version,
            orgs: u64::try_from(orgs).unwrap_or(0),
        })
    }

    /// Every blob the snapshot refers to, in order: stored content, and uploads in progress.
    ///
    /// # Errors
    /// If the query fails.
    pub async fn blobs(&mut self) -> Result<Vec<BlobName>> {
        let rows = sqlx::query(
            "SELECT DISTINCT ON (org_id, id) org_id, id, size, complete FROM ( \
                 SELECT org_id, id, size, true AS complete FROM blobs \
                 UNION ALL SELECT org_id, id, size, false FROM uploads \
             ) named ORDER BY org_id, id, complete DESC",
        )
        .fetch_all(&mut self.conn)
        .await?;
        rows.iter()
            .map(|row| {
                let size: i64 = row.try_get("size")?;
                Ok(BlobName {
                    org: row.try_get("org_id")?,
                    id: row.try_get("id")?,
                    size: u64::try_from(size)
                        .map_err(|_| StoreError::Corrupt("a blob of negative size".into()))?,
                    complete: row.try_get("complete")?,
                })
            })
            .collect()
    }

    /// Writes the snapshot to `out` with `pg_dump`, in its custom format.
    ///
    /// # Errors
    /// If `pg_dump` fails.
    pub async fn dump(&self, pg_dump: &Path, out: &Path) -> Result<()> {
        let snapshot = format!("--snapshot={}", self.id);
        let file = format!("--file={}", out.display());
        let args: [&std::ffi::OsStr; 4] = [
            "--format=custom".as_ref(),
            "--no-sync".as_ref(),
            snapshot.as_ref(),
            file.as_ref(),
        ];
        self.admin.run(pg_dump, &args).await
    }

    /// Lets the snapshot go.
    ///
    /// # Errors
    /// If the connection fails.
    pub async fn end(mut self) -> Result<()> {
        sqlx::raw_sql("COMMIT").execute(&mut self.conn).await?;
        self.conn.close().await?;
        Ok(())
    }
}

/// Makes the server's role and its database if they are missing, as the administrator at
/// `admin_url`, at installation and before each start (decision 0040). The role is an
/// ordinary one that can log in with `password`; an existing role is given that password,
/// and refused if it is a superuser or bypasses row-level security. Nothing is put in the
/// database: migrations and the audit schema come after, and a restore needs it empty.
///
/// # Errors
/// If the administrator cannot connect, or the role is unsafe.
pub async fn prepare_database(
    admin_url: &str,
    role: &str,
    password: &str,
    database: &str,
) -> Result<()> {
    // CREATE DATABASE cannot run inside the database it makes, so this runs from the
    // maintenance database.
    let mut conn = maintenance(admin_url).await?;
    let unsafe_role: Option<bool> =
        sqlx::query_scalar("SELECT rolsuper OR rolbypassrls FROM pg_roles WHERE rolname = $1")
            .bind(role)
            .fetch_optional(&mut conn)
            .await?;
    let verb = match unsafe_role {
        Some(true) => return Err(StoreError::UnsafeRole(role.to_owned())),
        Some(false) => "ALTER",
        None => "CREATE",
    };
    let statement: String = sqlx::query_scalar(
        "SELECT format('%s ROLE %I LOGIN NOSUPERUSER NOBYPASSRLS PASSWORD %L', $1::text, $2::text, $3::text)",
    )
    .bind(verb)
    .bind(role)
    .bind(password)
    .fetch_one(&mut conn)
    .await?;
    sqlx::raw_sql(sqlx::AssertSqlSafe(statement))
        .execute(&mut conn)
        .await?;
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1)")
            .bind(database)
            .fetch_one(&mut conn)
            .await?;
    if !exists {
        let statement: String =
            sqlx::query_scalar("SELECT format('CREATE DATABASE %I OWNER %I', $1::text, $2::text)")
                .bind(database)
                .bind(role)
                .fetch_one(&mut conn)
                .await?;
        sqlx::raw_sql(sqlx::AssertSqlSafe(statement))
            .execute(&mut conn)
            .await?;
    }
    conn.close().await?;
    Ok(())
}

/// Removes `database` and everything in it, if it is there, ending any connections to it, as
/// the administrator at `admin_url`: how a demo's place is emptied (decision 0198).
///
/// # Errors
/// If the administrator cannot connect, or the database cannot be removed.
pub async fn remove_database(admin_url: &str, database: &str) -> Result<()> {
    let mut conn = maintenance(admin_url).await?;
    let statement: String =
        sqlx::query_scalar("SELECT format('DROP DATABASE IF EXISTS %I WITH (FORCE)', $1::text)")
            .bind(database)
            .fetch_one(&mut conn)
            .await?;
    sqlx::raw_sql(sqlx::AssertSqlSafe(statement))
        .execute(&mut conn)
        .await?;
    conn.close().await?;
    Ok(())
}

/// How many bytes `database` takes, as the administrator at `admin_url`; none if it is not
/// there.
///
/// # Errors
/// If the administrator cannot connect.
pub async fn database_size(admin_url: &str, database: &str) -> Result<Option<u64>> {
    let mut conn = maintenance(admin_url).await?;
    let size: Option<i64> =
        sqlx::query_scalar("SELECT pg_database_size(oid) FROM pg_database WHERE datname = $1")
            .bind(database)
            .fetch_optional(&mut conn)
            .await?;
    conn.close().await?;
    Ok(size.and_then(|bytes| u64::try_from(bytes).ok()))
}

/// The administrator's connection to the maintenance database, from which others are made and
/// removed.
async fn maintenance(admin_url: &str) -> Result<PgConnection> {
    let options: PgConnectOptions = admin_url
        .parse()
        .map_err(|_| StoreError::Backup("the administrator's URL does not parse".into()))?;
    Ok(PgConnection::connect_with(&options.database("postgres")).await?)
}

/// The role, password and database a server's URL names.
///
/// # Errors
/// If the URL does not parse, or has no password.
pub fn server_login(server_url: &str) -> Result<(String, String, String)> {
    let parsed = Admin::parse(server_url)?;
    let password = parsed
        .password
        .ok_or_else(|| StoreError::Backup("the server's database URL has no password".into()))?;
    let options: PgConnectOptions = server_url
        .parse()
        .map_err(|_| StoreError::Backup("the server's database URL does not parse".into()))?;
    Ok((
        options.get_username().to_owned(),
        password,
        database_of(server_url)?,
    ))
}

/// Checks that the database at `admin_url` can take a restore: it is empty, and a role
/// named `app_role` exists for the server.
///
/// # Errors
/// If not, saying why.
pub async fn check_restore_target(admin_url: &str, app_role: &str) -> Result<()> {
    let mut conn = connect_admin(admin_url).await?;
    check_target(&mut conn, app_role).await?;
    conn.close().await?;
    Ok(())
}

async fn check_target(conn: &mut PgConnection, app_role: &str) -> Result<()> {
    let used: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
                 WHERE n.nspname NOT IN ('pg_catalog', 'information_schema') \
                   AND n.nspname NOT LIKE 'pg\\_toast%' AND n.nspname NOT LIKE 'pg\\_temp%') \
              + (SELECT count(*) FROM pg_namespace \
                 WHERE nspname NOT IN ('public', 'pg_catalog', 'information_schema') \
                   AND nspname NOT LIKE 'pg\\_%')",
    )
    .fetch_one(&mut *conn)
    .await?;
    if used > 0 {
        return Err(StoreError::Backup(
            "the database is not empty; restore into a new, empty database".into(),
        ));
    }
    let role: Option<bool> =
        sqlx::query_scalar("SELECT rolsuper OR rolbypassrls FROM pg_roles WHERE rolname = $1")
            .bind(app_role)
            .fetch_optional(&mut *conn)
            .await?;
    match role {
        None => Err(StoreError::Backup(format!(
            "the backup's tables belong to the role {app_role:?}, which does not exist here; create it, as an ordinary role, first"
        ))),
        Some(true) => Err(StoreError::UnsafeRole(app_role.to_owned())),
        Some(false) => Ok(()),
    }
}

/// Restores `dump`, written by [`Snapshot::dump`], into the empty database at `admin_url`, in
/// one transaction. The audit role is made if it is missing; `app_role` must exist.
///
/// A backup made before the rename (decision 0164) names its tables' owner as the server's
/// role was then named, `coldline`. Such a role, missing here, is made for the restore, and
/// what it owns is then given to `app_role`, and the role removed. An owner that is not
/// `app_role` but exists here is refused, since it may own more than the restore makes. The
/// audit schema's grants to the server's role are made again by `install-audit`, as the
/// server starts.
///
/// # Errors
/// If the database is not empty, the role is missing, another role owns the backup's tables
/// and exists here, or `pg_restore` fails, in which case nothing is restored.
pub async fn restore(
    admin_url: &str,
    pg_restore: &Path,
    dump: &Path,
    app_role: &str,
) -> Result<()> {
    let admin = Admin::parse(admin_url)?;
    let owners = owners(pg_restore, dump).await?;
    let mut conn = connect_admin(admin_url).await?;
    check_target(&mut conn, app_role).await?;
    crate::audit::create_audit_role(&mut conn).await?;
    let stand_ins = stand_ins(&mut conn, owners, app_role).await?;
    for owner in &stand_ins {
        run_formatted(&mut conn, "CREATE ROLE %I NOLOGIN", &[owner]).await?;
    }
    conn.close().await?;
    let args: [&std::ffi::OsStr; 3] = [
        "--exit-on-error".as_ref(),
        "--single-transaction".as_ref(),
        dump.as_os_str(),
    ];
    let restored = admin.run(pg_restore, &args).await;
    let mut conn = connect_admin(admin_url).await?;
    for old in &stand_ins {
        if restored.is_ok() {
            run_formatted(&mut conn, "REASSIGN OWNED BY %I TO %I", &[old, app_role]).await?;
        }
        run_formatted(&mut conn, "DROP OWNED BY %I", &[old]).await?;
        run_formatted(&mut conn, "DROP ROLE %I", &[old]).await?;
    }
    conn.close().await?;
    restored
}

/// Checks that `dump` can be restored for `app_role` into the PostgreSQL at `admin_url`: each
/// role that owns what it holds is `app_role`, the audit role, or missing here (see
/// [`restore`]).
///
/// # Errors
/// If another role owns some of it and exists here, or the dump cannot be read.
pub async fn check_restore_owners(
    admin_url: &str,
    pg_restore: &Path,
    dump: &Path,
    app_role: &str,
) -> Result<()> {
    let owners = owners(pg_restore, dump).await?;
    let mut conn = connect_admin(admin_url).await?;
    stand_ins(&mut conn, owners, app_role).await?;
    conn.close().await?;
    Ok(())
}

/// The roles among `owners` that a restore makes for itself: those that are neither `app_role`
/// nor the audit role. Each must be missing here: a role of that name here is someone
/// else's, and what it owns can't be told from what the restore would give it.
async fn stand_ins(
    conn: &mut PgConnection,
    owners: std::collections::BTreeSet<String>,
    app_role: &str,
) -> Result<Vec<String>> {
    let mut stand_ins = Vec::new();
    for owner in owners {
        if owner == app_role || owner == crate::audit::AUDIT_ROLE {
            continue;
        }
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1)")
                .bind(&owner)
                .fetch_one(&mut *conn)
                .await?;
        if exists {
            return Err(StoreError::Backup(format!(
                "the backup's tables belong to the role {owner:?}, which is not the server's role {app_role:?} but exists here; restore into a PostgreSQL without it"
            )));
        }
        stand_ins.push(owner);
    }
    Ok(stand_ins)
}

/// Runs `statement` with its `%I`s filled by `names`, quoted as identifiers by PostgreSQL.
async fn run_formatted(conn: &mut PgConnection, statement: &str, names: &[&str]) -> Result<()> {
    let mut query = sqlx::query_scalar::<_, String>(match names.len() {
        1 => "SELECT format($1, $2::text)",
        _ => "SELECT format($1, $2::text, $3::text)",
    })
    .bind(statement);
    for name in names {
        query = query.bind(*name);
    }
    let formatted = query.fetch_one(&mut *conn).await?;
    sqlx::raw_sql(sqlx::AssertSqlSafe(formatted))
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// The roles that own what `dump` holds: the last word of each entry in its table of contents.
async fn owners(pg_restore: &Path, dump: &Path) -> Result<std::collections::BTreeSet<String>> {
    let output = tokio::process::Command::new(pg_restore)
        .arg("--list")
        .arg(dump)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|e| StoreError::Backup(format!("running {}: {e}", pg_restore.display())))?;
    if !output.status.success() {
        return Err(StoreError::Backup(format!(
            "{} could not list the backup: {}",
            pg_restore.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(owners_in(&String::from_utf8_lossy(&output.stdout)))
}

/// The owners named in a table of contents from `pg_restore --list`.
fn owners_in(list: &str) -> std::collections::BTreeSet<String> {
    list.lines()
        .filter(|line| !line.starts_with(';') && line.contains("; "))
        .filter_map(|line| line.split_whitespace().last())
        .filter(|owner| *owner != "-")
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn owners_are_read_from_the_table_of_contents() {
        let list = ";\n; Archive created at 2026-12-05 03:15:00 UTC\n;\n\
                    4; 2615 2200 SCHEMA - public pg_database_owner\n\
                    225; 1259 16390 TABLE public objects coldline\n\
                    226; 1259 16391 TABLE audit log coldline_audit\n\
                    3601; 0 16390 TABLE DATA public objects coldline\n";
        assert_eq!(
            owners_in(list).into_iter().collect::<Vec<_>>(),
            ["coldline", "coldline_audit", "pg_database_owner"]
        );
    }

    #[test]
    fn the_password_leaves_the_url() {
        let admin = Admin::parse("postgres://admin:p%40ss%20word@db:5432/scribant?sslmode=require")
            .unwrap();
        assert_eq!(
            admin.url,
            "postgres://admin@db:5432/scribant?sslmode=require"
        );
        assert_eq!(admin.password.as_deref(), Some("p@ss word"));
        assert!(!format!("{admin:?}").contains("p@ss"));
        let none = Admin::parse("postgres://admin@db/scribant").unwrap();
        assert_eq!(none.password, None);
        assert!(Admin::parse("mysql://admin@db/scribant").is_err());
    }

    #[test]
    fn databases_are_compared_by_name() {
        assert_eq!(
            database_of("postgres://admin:x@db:5432/scribant").unwrap(),
            "scribant"
        );
        assert_eq!(
            database_of("postgres://scribant:y@localhost/scribant").unwrap(),
            "scribant"
        );
    }
}
