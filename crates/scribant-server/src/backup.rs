//! `scribant backup` and `scribant restore` (spec 6.9, 6.11, decision 0039).
//!
//! A backup is a folder, `scribant-backup-<UTC time to the millisecond>`, in a directory or an S3 bucket:
//!
//! - `database/`: the database, dumped by `pg_dump` from one snapshot and sealed in parts with
//!   a fresh data key, which the master key seals;
//! - `files/`: the blobs the snapshot refers to, copied as stored, sealed already;
//! - `master.key`: the master key file, locked with its passphrase;
//! - `manifest.json`: what the backup holds, with the size and hash of every part;
//! - `manifest.seal`: the manifest's hash, sealed with the master key. It is written last, so
//!   a backup without it is incomplete.
//!
//! Nothing in a backup can be read without the master key's passphrase, which is never in
//! one. A restore checks everything it can before it writes anything, goes only into an empty
//! database and empty file storage, and finishes by opening every org's signing key.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, bail, ensure};
use futures::{StreamExt as _, TryStreamExt as _};
use object_store::path::Path as ObjectPath;
use object_store::prefix::PrefixStore;
use object_store::{ObjectStore, ObjectStoreExt as _, PutPayload};
use scribant_files::{BlobRef, Blobs, DataKey, PART_SIZE, StoredPart, part_count, part_len};
use scribant_store::Store;
use scribant_store::backup::{BlobName, DatabaseFacts, Snapshot};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use uuid::Uuid;

use crate::config::{Config, S3Config};
use crate::secrets::{MasterKey, Passphrase};

/// The format line of a manifest.
const FORMAT: &str = "coldline-backup 1";

/// What every backup's name starts with.
const PREFIX: &str = "scribant-backup-";

/// How many blobs are copied at once.
const COPIES_AT_ONCE: usize = 8;

/// Where backups are kept.
#[derive(Clone, Debug)]
pub enum Place {
    /// A directory, made if it is missing, readable only by its owner.
    Dir(PathBuf),
    /// An S3 bucket.
    S3(S3Config),
    /// An S3 bucket whose secret access key is given here, not read from a file: the one set
    /// in the console (decision 0190).
    Bucket(S3Config, PlaceSecret),
}

/// A bucket's secret access key, which is never printed.
#[derive(Clone)]
pub struct PlaceSecret(zeroize::Zeroizing<String>);

impl PlaceSecret {
    /// The secret `text`.
    #[must_use]
    pub const fn new(text: zeroize::Zeroizing<String>) -> Self {
        Self(text)
    }
}

impl std::fmt::Debug for PlaceSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PlaceSecret(..)")
    }
}

impl Place {
    async fn open(&self) -> anyhow::Result<Arc<dyn ObjectStore>> {
        Ok(match self {
            Self::Dir(dir) => {
                private_dir(dir)?;
                Arc::new(
                    object_store::local::LocalFileSystem::new_with_prefix(dir)
                        .with_context(|| format!("using {}", dir.display()))?,
                )
            }
            Self::S3(s3) => crate::s3::open(s3).await?,
            Self::Bucket(s3, secret) => crate::s3::open_with(s3, Some(secret.0.as_str())).await?,
        })
    }
}

/// The programs that dump and restore PostgreSQL. They must be of the server's major version
/// or newer.
#[derive(Clone, Debug)]
pub struct Tools {
    /// `pg_dump`.
    pub pg_dump: PathBuf,
    /// `pg_restore`.
    pub pg_restore: PathBuf,
}

impl Tools {
    /// The tools in `dir`, or found on `PATH` without one.
    #[must_use]
    pub fn in_dir(dir: Option<&Path>) -> Self {
        let tool = |name: &str| dir.map_or_else(|| PathBuf::from(name), |d| d.join(name));
        Self {
            pg_dump: tool("pg_dump"),
            pg_restore: tool("pg_restore"),
        }
    }
}

/// What a backup or restore moved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    /// The backup's name.
    pub name: String,
    /// The orgs in it.
    pub orgs: u64,
    /// The blobs in it.
    pub blobs: usize,
    /// The bytes of blob content in it, as stored.
    pub blob_bytes: u64,
    /// The size of the database dump.
    pub database_bytes: u64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: String,
    name: String,
    created_at: String,
    server_version: String,
    database: Database,
    master_key: FileRecord,
    blobs: Vec<BlobRecord>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Database {
    app_role: String,
    migration: i64,
    audit_version: i32,
    orgs: u64,
    dump_id: Uuid,
    dump_size: u64,
    /// The dump's data key, sealed with the master key for this backup.
    sealed_key: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileRecord {
    size: u64,
    sha256: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BlobRecord {
    org: Uuid,
    id: Uuid,
    parts: Vec<PartRecord>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PartRecord {
    part: u32,
    size: u64,
    sha256: String,
}

impl PartRecord {
    fn from_stored(part: &StoredPart) -> Self {
        Self {
            part: part.part,
            size: part.size,
            sha256: hex(&part.sha256),
        }
    }

    fn to_stored(&self) -> anyhow::Result<StoredPart> {
        Ok(StoredPart {
            part: self.part,
            size: self.size,
            sha256: unhex(&self.sha256)?,
        })
    }
}

/// Takes a backup of the server that `config` describes into `to`, connecting to PostgreSQL
/// as the administrator at `admin_url`.
///
/// # Errors
/// If the master key does not open, the database or storage cannot be read, `pg_dump` fails,
/// or `to` cannot be written.
pub async fn backup(
    config: &Config,
    admin_url: &str,
    tools: &Tools,
    to: &Place,
) -> anyhow::Result<Summary> {
    let master = MasterKey::load(
        &config.master_key_file,
        &Passphrase::read(&config.master_key_passphrase_file)?,
    )?;
    let key_file = std::fs::read(&config.master_key_file)
        .with_context(|| format!("reading {}", config.master_key_file.display()))?;
    let source = crate::open_files(config).await?;
    let place = to.open().await?;
    let now = time::OffsetDateTime::now_utc();
    let name = format!(
        "{PREFIX}{}",
        now.format(time::macros::format_description!(
            "[year][month][day]T[hour][minute][second].[subsecond digits:3]Z"
        ))?
    );
    ensure!(
        place
            .head(&ObjectPath::from(format!("{name}/manifest.json")))
            .await
            .is_err(),
        "a backup named {name} is there already"
    );
    // The backup's own folder is private too, so it stays private when it is copied elsewhere.
    if let Place::Dir(dir) = to {
        private_dir(&dir.join(&name))?;
    }

    let work = WorkDir::new()?;
    let dump_path = work.path().join("database.dump");
    let (facts, names) = dump(config, admin_url, tools, &dump_path).await?;
    let database = seal_dump(&master, &place, &name, &dump_path, facts).await?;
    drop(work);
    let blobs = copy_out(&source, &place, &name, names).await?;
    place
        .put(
            &ObjectPath::from(format!("{name}/master.key")),
            PutPayload::from(key_file.clone()),
        )
        .await?;
    let manifest = Manifest {
        format: FORMAT.to_owned(),
        name: name.clone(),
        created_at: now.format(&time::format_description::well_known::Rfc3339)?,
        server_version: env!("CARGO_PKG_VERSION").to_owned(),
        database,
        master_key: FileRecord {
            size: key_file.len() as u64,
            sha256: hex(&Sha256::digest(&key_file)),
        },
        blobs,
    };
    write_manifest(&master, &place, &manifest).await?;
    tracing::info!(%name, "the backup is complete");
    Ok(summarise(&manifest))
}

/// Dumps the database to `out` from one snapshot, and lists the blobs that snapshot refers
/// to, so that the two agree.
async fn dump(
    config: &Config,
    admin_url: &str,
    tools: &Tools,
    out: &Path,
) -> anyhow::Result<(DatabaseFacts, Vec<BlobName>)> {
    let mut snapshot = Snapshot::begin(admin_url, &config.database_url).await?;
    let facts = snapshot.facts().await?;
    let names = snapshot.blobs().await?;
    let dumped = snapshot.dump(&tools.pg_dump, out).await;
    snapshot.end().await?;
    dumped?;
    tracing::info!(blobs = names.len(), "the database is dumped");
    Ok((facts, names))
}

/// Seals the dump at `path` into the backup under a fresh key, which the master key seals.
async fn seal_dump(
    master: &MasterKey,
    place: &Arc<dyn ObjectStore>,
    name: &str,
    path: &Path,
    facts: DatabaseFacts,
) -> anyhow::Result<Database> {
    let mut raw = zeroize::Zeroizing::new([0u8; 32]);
    getrandom::fill(raw.as_mut()).map_err(|e| anyhow::anyhow!("no randomness: {e}"))?;
    let sealed_key = hex(&master.seal_backup_key(name, &raw)?);
    let key = DataKey::from_bytes(*raw);
    let dump_id = Uuid::now_v7();
    let dump_size = std::fs::metadata(path)?.len();
    seal_file(
        &blobs_under(place, name, "database"),
        path,
        dump_id,
        &key,
        dump_size,
    )
    .await?;
    Ok(Database {
        app_role: facts.app_role,
        migration: facts.migration,
        audit_version: facts.audit_version,
        orgs: facts.orgs,
        dump_id,
        dump_size,
        sealed_key,
    })
}

/// Copies the blobs `names` from `source` into the backup, sealed as they are.
async fn copy_out(
    source: &Blobs,
    place: &Arc<dyn ObjectStore>,
    name: &str,
    names: Vec<BlobName>,
) -> anyhow::Result<Vec<BlobRecord>> {
    let files = blobs_under(place, name, "files");
    let mut blobs: Vec<BlobRecord> = futures::stream::iter(names)
        .map(|blob| {
            let files = &files;
            async move {
                let parts = source
                    .copy_parts(files, blob.org, blob.id, None)
                    .await
                    .with_context(|| format!("copying blob {} of org {}", blob.id, blob.org))?;
                // Stored content must be whole, or the backup could not restore it.
                ensure!(
                    !blob.complete
                        || parts
                            .iter()
                            .map(|p| p.part)
                            .eq(0..part_count(blob.size)),
                    "blob {} of org {} is missing parts in file storage; the backup stops rather than leave it out",
                    blob.id,
                    blob.org
                );
                anyhow::Ok(BlobRecord {
                    org: blob.org,
                    id: blob.id,
                    parts: parts.iter().map(PartRecord::from_stored).collect(),
                })
            }
        })
        .buffer_unordered(COPIES_AT_ONCE)
        .try_collect()
        .await?;
    blobs.sort_by_key(|b| (b.org, b.id));
    Ok(blobs)
}

/// Writes the manifest, then its seal, which marks the backup complete.
async fn write_manifest(
    master: &MasterKey,
    place: &Arc<dyn ObjectStore>,
    manifest: &Manifest,
) -> anyhow::Result<()> {
    let name = &manifest.name;
    let body = serde_json::to_vec_pretty(manifest)?;
    let seal = master.seal_backup_key(&manifest_context(name), &Sha256::digest(&body).into())?;
    place
        .put(
            &ObjectPath::from(format!("{name}/manifest.json")),
            PutPayload::from(body),
        )
        .await?;
    place
        .put(
            &ObjectPath::from(format!("{name}/manifest.seal")),
            PutPayload::from(hex(&seal).into_bytes()),
        )
        .await?;
    Ok(())
}

/// Restores the backup `name` from `from`, or the newest complete one there, into the server
/// that `config` describes: its database at `admin_url`, which must be empty, its file
/// storage, which must be empty, and its `master_key_file`, which must not exist yet or hold
/// the backup's key. The master key must open with the server's passphrase file.
///
/// Everything that can be checked is checked before anything is written: the key against the
/// passphrase, the manifest against its seal, the targets, and the whole database dump.
///
/// # Errors
/// If any check fails, saying which, or the restore fails partway, when the database, file
/// storage and key file must be emptied before trying again.
pub async fn restore(
    config: &Config,
    admin_url: &str,
    tools: &Tools,
    from: &Place,
    name: Option<&str>,
) -> anyhow::Result<Summary> {
    let place = from.open().await?;
    let name = match name {
        Some(name) => name.to_owned(),
        None => newest(&place).await?,
    };
    ensure!(
        is_backup_name(&name),
        "{name:?} is not the name of a backup"
    );
    let opened = open_backup(config, &place, &name).await?;
    let manifest = &opened.manifest;
    let target = check_target(config, admin_url, &opened.key_file).await?;
    let work = WorkDir::new()?;
    let dump_path = work.path().join("database.dump");
    let dump_key = DataKey::from_bytes(
        opened
            .master
            .open_backup_key(&name, &unhex_vec(&manifest.database.sealed_key)?)?,
    );
    open_file(
        &blobs_under(&place, &name, "database"),
        &dump_path,
        manifest.database.dump_id,
        dump_key,
        manifest.database.dump_size,
    )
    .await
    .context("the backup's database dump does not open")?;
    scribant_store::backup::check_restore_owners(
        admin_url,
        &tools.pg_restore,
        &dump_path,
        &target.app_role,
    )
    .await?;

    let partway = || {
        format!(
            "the restore of {name} stopped partway; empty the database and the file storage, and remove {}, before trying again",
            config.master_key_file.display()
        )
    };
    copy_in(&place, &name, manifest, &target.files)
        .await
        .with_context(partway)?;
    if !config.master_key_file.exists() {
        write_private(&config.master_key_file, &opened.key_file).with_context(partway)?;
    }
    let app_role = &target.app_role;
    scribant_store::backup::restore(admin_url, &tools.pg_restore, &dump_path, app_role)
        .await
        .with_context(partway)?;
    drop(work);
    // Brought up to this build: the audit schema, then the migrations, as on start.
    scribant_store::install_audit(admin_url, app_role)
        .await
        .with_context(partway)?;
    let store = Store::connect(&config.database_url)
        .await
        .with_context(partway)?;
    let orgs = store.served_orgs().await?;
    for org in &orgs {
        let stored = store.org_signing_key(*org).await?;
        opened
            .master
            .open_org_key(*org, &stored)
            .with_context(|| format!("org {org}'s signing key does not open after the restore"))?;
    }
    tracing::info!(%name, orgs = orgs.len(), "the restore is complete");
    Ok(summarise(manifest))
}

/// A backup whose master key opened with the server's passphrase, and whose manifest is the
/// one that key sealed.
/// Checks a backup without restoring it: that it is complete, that it opens with the
/// configuration's passphrase, that its manifest is the one that was sealed, that this build
/// reads it, and that its whole database dump opens. An upgrade takes a backup first, and goes
/// on only if this passes (decision 0189). Returns the backup's name.
///
/// It does not try the dump in a database: a restore into an empty install does that.
///
/// # Errors
/// If any check fails, saying which.
pub async fn check(config: &Config, from: &Place, name: Option<&str>) -> anyhow::Result<String> {
    let place = from.open().await?;
    let name = match name {
        Some(name) => name.to_owned(),
        None => newest(&place).await?,
    };
    ensure!(
        is_backup_name(&name),
        "{name:?} is not the name of a backup"
    );
    let opened = open_backup(config, &place, &name).await?;
    let manifest = &opened.manifest;
    let work = WorkDir::new()?;
    let dump_key = DataKey::from_bytes(
        opened
            .master
            .open_backup_key(&name, &unhex_vec(&manifest.database.sealed_key)?)?,
    );
    open_file(
        &blobs_under(&place, &name, "database"),
        &work.path().join("database.dump"),
        manifest.database.dump_id,
        dump_key,
        manifest.database.dump_size,
    )
    .await
    .context("the backup's database dump does not open")?;
    Ok(name)
}

/// The newest complete backup in the directory `dir`, by its name, if one is there.
#[must_use]
pub fn newest_in_dir(dir: &Path) -> Option<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| is_backup_name(name) && dir.join(name).join("manifest.seal").is_file())
        .collect();
    names.sort_by(|a, b| stamp_of(a).cmp(&stamp_of(b)));
    names.pop()
}

/// Checks that the master key of the backup `name` in the directory `dir` opens with
/// `passphrase`, as a restore will need it to: before an install is written for one.
///
/// # Errors
/// If the backup holds no key, or the passphrase does not open it.
pub fn key_opens(dir: &Path, name: &str, passphrase: &Passphrase) -> anyhow::Result<()> {
    let from = dir.join(name).join("master.key");
    let key_file = std::fs::read(&from).with_context(|| format!("reading {}", from.display()))?;
    let work = WorkDir::new()?;
    let copy = work.path().join("master.key");
    write_private(&copy, &key_file)?;
    MasterKey::load(&copy, passphrase)?;
    Ok(())
}

/// What a place holds once it has been tidied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    /// The complete backups there.
    pub count: u32,
    /// Their bytes.
    pub bytes: u64,
    /// The backups removed, oldest first.
    pub removed: Vec<String>,
}

/// How old a backup that was never finished must be before it is removed: longer than any
/// backup takes, so one being written is left alone.
const UNFINISHED_DAYS: i64 = 2;

/// Removes from `place` the backups made more than `keep_days` before `now`, and those never
/// finished that are older than two days, and counts what is left. The newest complete backup
/// is never removed, however old. Only what is named as a backup is touched.
///
/// A backup's seal goes first, so that one half removed is an unfinished backup, never one
/// that looks whole.
///
/// # Errors
/// If the place cannot be listed or a backup cannot be removed.
pub async fn tidy(
    place: &Place,
    keep_days: u16,
    now: time::OffsetDateTime,
) -> anyhow::Result<Kept> {
    let store = place.open().await?;
    let listed = store.list_with_delimiter(None).await?;
    let mut backups = Vec::new();
    for name in listed
        .common_prefixes
        .iter()
        .filter_map(|p| p.filename().map(str::to_owned))
        .filter(|n| is_backup_name(n))
    {
        let Some(made) = made_at(&name) else { continue };
        let sealed = ObjectPath::from(format!("{name}/manifest.seal"));
        let complete = store.head(&sealed).await.is_ok();
        backups.push((made, name, complete));
    }
    backups.sort();
    let newest = backups
        .iter()
        .rev()
        .find(|(_, _, complete)| *complete)
        .map(|(_, name, _)| name.clone());
    let mut kept = Kept {
        count: 0,
        bytes: 0,
        removed: Vec::new(),
    };
    for (made, name, complete) in backups {
        let age = now - made;
        let old = if complete {
            age > time::Duration::days(i64::from(keep_days)) && newest.as_ref() != Some(&name)
        } else {
            age > time::Duration::days(UNFINISHED_DAYS)
        };
        if old {
            remove(place, &store, &name)
                .await
                .with_context(|| format!("removing {name}"))?;
            tracing::info!(%name, "an old backup is removed");
            kept.removed.push(name);
        } else if complete {
            kept.count += 1;
            let mut objects = store.list(Some(&ObjectPath::from(name)));
            while let Some(object) = objects.try_next().await? {
                kept.bytes += object.size;
            }
        }
    }
    Ok(kept)
}

/// Removes the backup `name`, its seal first.
async fn remove(place: &Place, store: &Arc<dyn ObjectStore>, name: &str) -> anyhow::Result<()> {
    match store
        .delete(&ObjectPath::from(format!("{name}/manifest.seal")))
        .await
    {
        Ok(()) | Err(object_store::Error::NotFound { .. }) => {}
        Err(error) => return Err(error.into()),
    }
    if let Place::Dir(dir) = place {
        // A directory keeps its empty folders when its files are deleted one by one.
        let folder = dir.join(name);
        return tokio::task::spawn_blocking(move || {
            std::fs::remove_dir_all(&folder)
                .with_context(|| format!("removing {}", folder.display()))
        })
        .await?;
    }
    let objects: Vec<_> = store
        .list(Some(&ObjectPath::from(name)))
        .try_collect()
        .await?;
    for object in objects {
        store.delete(&object.location).await?;
    }
    Ok(())
}

/// When the backup named `name` was made, as its name gives it.
fn made_at(name: &str) -> Option<time::OffsetDateTime> {
    time::PrimitiveDateTime::parse(
        stamp_of(name)?,
        time::macros::format_description!(
            "[year][month][day]T[hour][minute][second].[subsecond digits:3]Z"
        ),
    )
    .ok()
    .map(time::PrimitiveDateTime::assume_utc)
}

struct Opened {
    master: MasterKey,
    manifest: Manifest,
    key_file: Vec<u8>,
}

async fn open_backup(
    config: &Config,
    place: &Arc<dyn ObjectStore>,
    name: &str,
) -> anyhow::Result<Opened> {
    let read = |file: &str| {
        let path = ObjectPath::from(format!("{name}/{file}"));
        async move {
            anyhow::Ok(
                place
                    .get(&path)
                    .await
                    .with_context(|| format!("reading {path}"))?
                    .bytes()
                    .await?,
            )
        }
    };
    let key_file = read("master.key").await?.to_vec();
    let work = WorkDir::new()?;
    let key_copy = work.path().join("master.key");
    write_private(&key_copy, &key_file)?;
    let master = MasterKey::load(
        &key_copy,
        &Passphrase::read(&config.master_key_passphrase_file)?,
    )
    .context("the backup's master key does not open with this server's passphrase")?;
    drop(work);

    let body = read("manifest.json").await?;
    let seal = read("manifest.seal")
        .await
        .context("the backup is incomplete: it has no manifest.seal")?;
    let seal = unhex_vec(std::str::from_utf8(&seal)?.trim())?;
    let digest = master
        .open_backup_key(&manifest_context(name), &seal)
        .context("the backup's manifest is not the one its master key sealed")?;
    ensure!(
        digest == <[u8; 32]>::from(Sha256::digest(&body)),
        "the backup's manifest has been changed"
    );
    let manifest: Manifest = serde_json::from_slice(&body)?;
    ensure!(
        manifest.format == FORMAT,
        "unknown backup format {:?}",
        manifest.format
    );
    ensure!(manifest.name == name, "the manifest names another backup");
    ensure!(
        manifest.master_key.sha256 == hex(&Sha256::digest(&key_file)),
        "the backup's master key file is not the one it recorded"
    );
    let newest_known = scribant_store::backup::latest_migration();
    ensure!(
        manifest.database.migration <= newest_known,
        "the backup is from a newer build (migration {}); restore it with that build or a later one",
        manifest.database.migration
    );
    Ok(Opened {
        master,
        manifest,
        key_file,
    })
}

/// Where a restore goes: the server's file storage, and the role its database URL names.
struct Target {
    files: Blobs,
    /// The role the restored tables are given to. It is the server's own, which may not be
    /// the backup's: a backup made before the rename names the old role (decision 0164).
    app_role: String,
}

/// Checks that the server can take the restore: an empty database with the server's role,
/// empty file storage, and no master key file or the backup's own.
async fn check_target(config: &Config, admin_url: &str, key_file: &[u8]) -> anyhow::Result<Target> {
    let (app_role, _, _) = scribant_store::backup::server_login(&config.database_url)?;
    scribant_store::backup::check_restore_target(admin_url, &app_role).await?;
    let target = crate::open_files(config).await?;
    ensure!(
        target.is_empty().await?,
        "the file storage is not empty; restore into empty storage"
    );
    match std::fs::read(&config.master_key_file) {
        Ok(existing) => ensure!(
            existing == key_file,
            "{} holds another master key; move it away first",
            config.master_key_file.display()
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            return Err(e).with_context(|| format!("reading {}", config.master_key_file.display()));
        }
    }
    Ok(Target {
        files: target,
        app_role,
    })
}

/// Copies the backup's blobs into `target`, each part checked against the manifest.
async fn copy_in(
    place: &Arc<dyn ObjectStore>,
    name: &str,
    manifest: &Manifest,
    target: &Blobs,
) -> anyhow::Result<()> {
    let files = blobs_under(place, name, "files");
    futures::stream::iter(&manifest.blobs)
        .map(|blob| {
            let files = &files;
            async move {
                let parts = blob
                    .parts
                    .iter()
                    .map(PartRecord::to_stored)
                    .collect::<anyhow::Result<Vec<_>>>()?;
                files
                    .copy_parts(target, blob.org, blob.id, Some(&parts))
                    .await
                    .with_context(|| format!("restoring blob {} of org {}", blob.id, blob.org))?;
                anyhow::Ok(())
            }
        })
        .buffer_unordered(COPIES_AT_ONCE)
        .try_collect::<Vec<()>>()
        .await?;
    Ok(())
}

fn summarise(manifest: &Manifest) -> Summary {
    Summary {
        name: manifest.name.clone(),
        orgs: manifest.database.orgs,
        blobs: manifest.blobs.len(),
        blob_bytes: manifest
            .blobs
            .iter()
            .flat_map(|b| &b.parts)
            .map(|p| p.size)
            .sum(),
        database_bytes: manifest.database.dump_size,
    }
}

/// The context the manifest's hash is sealed under: the backup's own, plus a suffix no
/// backup's name has.
fn manifest_context(name: &str) -> String {
    format!("{name}/manifest")
}

/// When the backup named `name` was made, as its name gives it, if it is a backup's name.
fn stamp_of(name: &str) -> Option<&str> {
    // The word before it is the product's name when the backup was made. The name is part of
    // what a manifest is sealed under, so a backup keeps it, and is still restored, whatever
    // the product is called since (decisions 0164, 0196).
    let (product, stamp) = name.split_once("-backup-")?;
    (!product.is_empty() && product.bytes().all(|b| b.is_ascii_lowercase())).then_some(stamp)
}

fn is_backup_name(name: &str) -> bool {
    stamp_of(name).is_some_and(|stamp| {
        stamp.len() == 20
            && stamp.bytes().enumerate().all(|(i, b)| match i {
                8 => b == b'T',
                15 => b == b'.',
                19 => b == b'Z',
                _ => b.is_ascii_digit(),
            })
    })
}

/// The newest complete backup in `place`.
async fn newest(place: &Arc<dyn ObjectStore>) -> anyhow::Result<String> {
    let listed = place.list_with_delimiter(None).await?;
    let mut names: Vec<String> = listed
        .common_prefixes
        .iter()
        .filter_map(|p| p.filename().map(str::to_owned))
        .filter(|n| is_backup_name(n))
        .collect();
    // By when each was made, whichever name it has.
    names.sort_by(|a, b| stamp_of(a).cmp(&stamp_of(b)));
    for name in names.into_iter().rev() {
        let sealed = ObjectPath::from(format!("{name}/manifest.seal"));
        if place.head(&sealed).await.is_ok() {
            return Ok(name);
        }
    }
    bail!("no complete backup was found there")
}

fn blobs_under(place: &Arc<dyn ObjectStore>, name: &str, part: &str) -> Blobs {
    Blobs::new(Arc::new(PrefixStore::new(
        Arc::clone(place),
        format!("{name}/{part}"),
    )))
}

/// Seals the file at `path` into `blobs`, as the blob `id` of the nil org.
async fn seal_file(
    blobs: &Blobs,
    path: &Path,
    id: Uuid,
    key: &DataKey,
    size: u64,
) -> anyhow::Result<()> {
    let blob = BlobRef {
        org: Uuid::nil(),
        id,
        key,
        size,
    };
    let mut file = tokio::fs::File::open(path).await?;
    let mut buffer = vec![0; PART_SIZE];
    for part in 0..part_count(size) {
        let len = part_len(size, part);
        file.read_exact(&mut buffer[..len]).await?;
        blobs.put_part(&blob, part, &buffer[..len]).await?;
    }
    buffer.fill(0);
    Ok(())
}

/// Opens what [`seal_file`] sealed into a new private file at `path`.
async fn open_file(
    blobs: &Blobs,
    path: &Path,
    id: Uuid,
    key: DataKey,
    size: u64,
) -> anyhow::Result<()> {
    write_private(path, b"")?;
    let mut file = tokio::fs::OpenOptions::new().write(true).open(path).await?;
    let mut plain = blobs.read(Uuid::nil(), id, Arc::new(key), size, 0..size)?;
    while let Some(chunk) = plain.try_next().await? {
        file.write_all(&chunk).await?;
    }
    file.sync_all().await?;
    Ok(())
}

/// A directory only its owner can use, removed with what is in it when dropped. The plain
/// database dump lives here briefly.
struct WorkDir(PathBuf);

impl WorkDir {
    fn new() -> anyhow::Result<Self> {
        let dir = std::env::temp_dir().join(format!("scribant-backup-work-{}", Uuid::now_v7()));
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder
            .create(&dir)
            .with_context(|| format!("making {}", dir.display()))?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            tracing::warn!(%error, dir = %self.0.display(), "removing a work directory");
        }
    }
}

/// Makes `dir` if it is missing, readable only by its owner.
fn private_dir(dir: &Path) -> anyhow::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(dir)
        .with_context(|| format!("making {}", dir.display()))
}

/// Writes a new file that only its owner may read.
fn write_private(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    use std::io::Write as _;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options
        .open(path)
        .with_context(|| format!("writing {}", path.display()))?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn unhex_vec(text: &str) -> anyhow::Result<Vec<u8>> {
    ensure!(text.len().is_multiple_of(2), "odd-length hex");
    (0..text.len())
        .step_by(2)
        .map(|i| {
            text.get(i..i + 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                .context("not hex")
        })
        .collect()
}

fn unhex(text: &str) -> anyhow::Result<[u8; 32]> {
    unhex_vec(text)?
        .try_into()
        .map_err(|_| anyhow::anyhow!("a hash of the wrong length"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[tokio::test]
    async fn the_newest_backup_is_found_by_when_it_was_made_whatever_its_name() {
        let place: Arc<dyn ObjectStore> = Arc::new(object_store::memory::InMemory::new());
        for name in [
            "scribant-backup-20261205T031500.000Z",
            "earlier-backup-20261204T031500.000Z",
            // Newer, but not complete: it has no sealed manifest.
            "scribant-backup-20261206T031500.000Z",
        ] {
            let file = if name.contains("20261206") {
                "manifest"
            } else {
                "manifest.seal"
            };
            place
                .put(
                    &ObjectPath::from(format!("{name}/{file}")),
                    b"x".to_vec().into(),
                )
                .await
                .unwrap();
        }
        assert_eq!(
            newest(&place).await.unwrap(),
            "scribant-backup-20261205T031500.000Z"
        );
        place
            .put(
                &ObjectPath::from("earlier-backup-20261205T031501.000Z/manifest.seal"),
                b"x".to_vec().into(),
            )
            .await
            .unwrap();
        assert_eq!(
            newest(&place).await.unwrap(),
            "earlier-backup-20261205T031501.000Z"
        );
    }

    #[test]
    fn backup_names_are_recognised() {
        assert!(is_backup_name("scribant-backup-20261114T230501.042Z"));
        assert!(is_backup_name("earlier-backup-20261114T230501.042Z"));
        for bad in [
            "scribant-backup-20261114T230501Z",
            "scribant-backup-20261114T230501.042",
            "scribant-backup-20261114X230501.042Z",
            "scribant-backup-2026111aT230501.042Z",
            "scribant-backup-20261114T230501.042Z/manifest",
            "other-20261114T230501.042Z",
            "../scribant-backup-20261114T230501.042Z",
        ] {
            assert!(!is_backup_name(bad), "{bad}");
        }
    }

    #[test]
    fn hex_goes_both_ways() {
        let bytes = [0u8, 1, 0xab, 0xff];
        assert_eq!(hex(&bytes), "0001abff");
        assert_eq!(unhex_vec("0001abff").unwrap(), bytes);
        assert!(unhex_vec("0g").is_err());
        assert!(unhex_vec("abc").is_err());
        assert!(unhex(&"00".repeat(31)).is_err());
    }
}
