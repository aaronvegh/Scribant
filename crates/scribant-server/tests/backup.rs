//! `scribant backup` and `scribant restore` (spec 6.9, 6.11, decision 0039), with a real
//! PostgreSQL and `pg_dump`: a running server's database, file content and key are backed up,
//! nothing in the backup reads in the clear, and a restore elsewhere brings back the same
//! files and objects, after checking everything it can first.
//!
//! The tests need `pg_dump` and `pg_restore` of PostgreSQL 18 or newer: in `PG_BIN_DIR`, in
//! Homebrew's `postgresql@18`, or on `PATH`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::path::Path;
use std::sync::{Arc, Mutex};

use common::{
    ACCESS_KEY, BUCKET, Mode, SECRET_KEY, admin_url, empty_database, s3_secret, seaweedfs,
    world_with,
};
use futures::TryStreamExt as _;
use scribant_files::{Blobs, Files, UploadRequest};
use scribant_model::{Clock, SetClock};
use scribant_server::backup::{Place, Tools, backup, check, restore};
use scribant_server::backups::Service;
use scribant_server::secrets::{MasterKey, Passphrase};
use scribant_server::{Config, S3Config};
use scribant_store::{
    BackupBucket, BackupPlace, BackupSchedule, NewBackupSettings, Store, UploadTarget,
};
use sha2::{Digest as _, Sha256};

const NAME: &str = "Quarterly plan, not for anyone else";
const BODY_MARKER: &[u8] = b"THE-BODY-OF-THE-PLAN";

fn tools() -> Tools {
    if let Some(dir) = std::env::var_os("PG_BIN_DIR") {
        return Tools::in_dir(Some(Path::new(&dir)));
    }
    let brew = Path::new("/opt/homebrew/opt/postgresql@18/bin");
    Tools::in_dir(brew.exists().then_some(brew))
}

fn files_of(config: &Config, store: &Store) -> Files {
    let master = MasterKey::load(
        &config.master_key_file,
        &Passphrase::read(&config.master_key_passphrase_file).unwrap(),
    )
    .unwrap();
    let dir = config.files_dir.as_ref().unwrap();
    std::fs::create_dir_all(dir).unwrap();
    Files::new(
        store.clone(),
        Blobs::on_disk(dir).unwrap(),
        Arc::new(master),
    )
}

/// Every byte under `dir`.
fn all_bytes(dir: &Path) -> Vec<u8> {
    let mut bytes = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            bytes.extend(all_bytes(&path));
        } else {
            bytes.extend(std::fs::read(&path).unwrap());
        }
    }
    bytes
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// A configuration like `config`, for another install: an empty database, and its own file
/// storage and key file.
async fn elsewhere(config: &Config, dir: &Path) -> Config {
    std::fs::create_dir_all(dir).unwrap();
    let mut other = config.clone();
    other.database_url = empty_database().await;
    other.files_dir = Some(dir.join("files"));
    other.search_dir = dir.join("search");
    other.master_key_file = dir.join("master.key");
    other
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Uploads a file to the space as Ben; returns it and its content.
async fn a_file(w: &common::World, files: &Files) -> (scribant_model::ObjectId, Vec<u8>) {
    let mut body = BODY_MARKER.to_vec();
    body.extend((0..10_000u32).flat_map(u32::to_le_bytes));
    let begun = files
        .begin_upload(
            &w.ben,
            w.ben_device,
            UploadRequest {
                target: UploadTarget::NewFile {
                    parent: w.space,
                    id: None,
                },
                name: NAME.into(),
                media_type: "text/plain".into(),
                size: body.len() as u64,
                sha256: Sha256::digest(&body).into(),
            },
        )
        .await
        .unwrap();
    files
        .put_part(w.ben.org(), begun.ticket.as_str(), 0, &body)
        .await
        .unwrap();
    let file = files
        .finish_upload(&w.ben, begun.upload.id)
        .await
        .unwrap()
        .file
        .id;
    (file, body)
}

/// The content of `file`, downloaded as Ben.
async fn content_of(w: &common::World, files: &Files, file: scribant_model::ObjectId) -> Vec<u8> {
    let (ticket, _, _) = files
        .download_ticket(
            &w.ben,
            w.ben_device,
            uuid::Uuid::now_v7(),
            file,
            None,
            scribant_store::Rendition::Content,
        )
        .await
        .unwrap();
    let download = files
        .open_download(w.ben.org(), ticket.as_str(), |size| Some(0..size))
        .await
        .unwrap();
    let chunks: Vec<_> = download.body.try_collect().await.unwrap();
    chunks.concat()
}

#[tokio::test]
async fn a_backup_goes_to_s3_and_restores_from_it() {
    let (_container, endpoint) = seaweedfs().await;
    let kept: Arc<Mutex<Option<Config>>> = Arc::default();
    let w = world_with(Mode::Proxy, |config| {
        *kept.lock().unwrap() = Some(config.clone());
    })
    .await;
    let mut config = kept.lock().unwrap().clone().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let bucket = S3Config {
        bucket: BUCKET.into(),
        region: "us-east-1".into(),
        endpoint: Some(endpoint),
        endpoint_ca: None,
        access_key_id: Some(ACCESS_KEY.into()),
        secret_access_key_file: Some(s3_secret(scratch.path())),
    };
    config.backup_s3 = Some(bucket.clone());
    let files = files_of(&config, &w.store);
    let (file, body) = a_file(&w, &files).await;

    let place = Place::S3(bucket);
    let taken = backup(&config, &admin_url(&config.database_url), &tools(), &place)
        .await
        .unwrap();
    let target = elsewhere(&config, &scratch.path().join("restored")).await;
    let restored = restore(
        &target,
        &admin_url(&target.database_url),
        &tools(),
        &place,
        None,
    )
    .await
    .unwrap();
    assert_eq!(restored, taken);
    let store = Store::connect(&target.database_url).await.unwrap();
    assert_eq!(content_of(&w, &files_of(&target, &store), file).await, body);
}

#[tokio::test]
async fn a_backup_restores_elsewhere_with_its_files_and_reveals_nothing() {
    let kept: Arc<Mutex<Option<Config>>> = Arc::default();
    let w = world_with(Mode::Proxy, |config| {
        *kept.lock().unwrap() = Some(config.clone());
    })
    .await;
    let config = kept.lock().unwrap().clone().unwrap();
    let org = w.ben.org();
    let scratch = tempfile::tempdir().unwrap();

    // A file, and an upload still in progress, on a running server.
    let files = files_of(&config, &w.store);
    let (file, body) = a_file(&w, &files).await;
    let draft = vec![5u8; 300];
    let pending = files
        .begin_upload(
            &w.ben,
            w.ben_device,
            UploadRequest {
                target: UploadTarget::NewFile {
                    parent: w.space,
                    id: None,
                },
                name: "draft.bin".into(),
                media_type: "application/octet-stream".into(),
                size: draft.len() as u64,
                sha256: Sha256::digest(&draft).into(),
            },
        )
        .await
        .unwrap();
    files
        .put_part(org, pending.ticket.as_str(), 0, &draft)
        .await
        .unwrap();

    // Backed up while the server runs. Nothing in it reads in the clear.
    let backups = scratch.path().join("backups");
    let place = Place::Dir(backups.clone());
    let admin = admin_url(&config.database_url);
    let taken = backup(&config, &admin, &tools(), &place).await.unwrap();
    assert_eq!(taken.orgs, 1);
    assert_eq!(taken.blobs, 2);
    let everything = all_bytes(&backups);
    assert!(!contains(&everything, NAME.as_bytes()), "the file's name");
    assert!(!contains(&everything, BODY_MARKER), "the file's content");
    assert!(!contains(&everything, w.host.as_bytes()), "the org's host");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&backups).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "the backup directory is private");
        let mode = std::fs::metadata(backups.join(&taken.name))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "the backup's own folder is private");
    }

    // The wrong passphrase opens nothing.
    let wrong = elsewhere(&config, &scratch.path().join("wrong")).await;
    let other_words = scratch.path().join("other-passphrase");
    std::fs::write(&other_words, "another passphrase, long enough").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&other_words, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    let wrong = Config {
        master_key_passphrase_file: other_words,
        ..wrong
    };
    let refused = restore(
        &wrong,
        &admin_url(&wrong.database_url),
        &tools(),
        &place,
        None,
    )
    .await
    .unwrap_err();
    assert!(format!("{refused:#}").contains("passphrase"), "{refused:#}");
    assert!(!wrong.master_key_file.exists(), "nothing was written");

    // A changed manifest is refused.
    let changed = scratch.path().join("changed");
    copy_dir(&backups, &changed);
    let manifest = changed.join(&taken.name).join("manifest.json");
    let text = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(&manifest, text.replacen("\"scribant\"", "\"intruder\"", 1)).unwrap();
    // Checked without being restored, as an upgrade checks the backup it has just taken
    // (decision 0189): the backup passes, and not with another passphrase, a changed manifest
    // or a dump cut short.
    assert_eq!(check(&config, &place, None).await.unwrap(), taken.name);
    let refused = check(&wrong, &place, None).await.unwrap_err();
    assert!(format!("{refused:#}").contains("passphrase"), "{refused:#}");
    let refused = check(&config, &Place::Dir(changed.clone()), None)
        .await
        .unwrap_err();
    assert!(format!("{refused:#}").contains("changed"), "{refused:#}");
    let cut = scratch.path().join("cut");
    copy_dir(&backups, &cut);
    let mut dump_files = Vec::new();
    let mut dirs = vec![cut.join(&taken.name).join("database")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                dump_files.push(path);
            }
        }
    }
    let largest = dump_files
        .iter()
        .max_by_key(|path| std::fs::metadata(path).unwrap().len())
        .expect("the dump's parts");
    let bytes = std::fs::read(largest).unwrap();
    std::fs::write(largest, &bytes[..bytes.len() / 2]).unwrap();
    let refused = check(&config, &Place::Dir(cut), None).await.unwrap_err();
    assert!(
        format!("{refused:#}").contains("database dump does not open"),
        "{refused:#}"
    );

    let target = elsewhere(&config, &scratch.path().join("tampered")).await;
    let refused = restore(
        &target,
        &admin_url(&target.database_url),
        &tools(),
        &Place::Dir(changed),
        None,
    )
    .await
    .unwrap_err();
    assert!(format!("{refused:#}").contains("changed"), "{refused:#}");

    // Restored elsewhere: the same file, the upload in progress, and a server that starts.
    let target = elsewhere(&config, &scratch.path().join("restored")).await;
    let target_admin = admin_url(&target.database_url);
    let restored = restore(&target, &target_admin, &tools(), &place, Some(&taken.name))
        .await
        .unwrap();
    assert_eq!(restored, taken);
    let store = Store::connect(&target.database_url).await.unwrap();
    assert_eq!(store.get(&w.ben, file).await.unwrap().id, file);
    let files = files_of(&target, &store);
    assert_eq!(content_of(&w, &files, file).await, body);
    assert_eq!(
        files.upload(&w.ben, pending.upload.id).await.unwrap().id,
        pending.upload.id
    );
    let server = scribant_server::Server::start(&target, store.clone())
        .await
        .unwrap();
    server.stop().await;

    // Stored content missing from file storage stops a backup, rather than leaving it out.
    let parts = config
        .files_dir
        .as_ref()
        .unwrap()
        .join(format!("orgs/{}/blobs", org.as_uuid()));
    let finished_blob = std::fs::read_dir(&parts)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| !p.ends_with(pending.upload.id.to_string()))
        .unwrap();
    std::fs::remove_file(finished_blob.join("0")).unwrap();
    let missing = backup(&config, &admin, &tools(), &place).await.unwrap_err();
    assert!(
        format!("{missing:#}").contains("missing parts"),
        "{missing:#}"
    );

    // A second restore into the same place is refused: it is not empty.
    let again = restore(&target, &target_admin, &tools(), &place, None)
        .await
        .unwrap_err();
    assert!(format!("{again:#}").contains("not empty"), "{again:#}");
}

/// A restore gives the tables to the role the server logs in as, which may not be the
/// backup's (decision 0164). When the backup's role is missing it stands in for the restore;
/// when it exists but is another role, the restore is refused before anything is written,
/// since that role may own more than the restore would give it.
#[tokio::test]
async fn a_restore_refuses_a_backup_whose_role_is_another_that_exists_here() {
    use sqlx::Connection as _;

    let kept: Arc<Mutex<Option<Config>>> = Arc::default();
    let _w = world_with(Mode::Proxy, |config| {
        *kept.lock().unwrap() = Some(config.clone());
    })
    .await;
    let config = kept.lock().unwrap().clone().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let place = Place::Dir(scratch.path().join("backups"));
    backup(&config, &admin_url(&config.database_url), &tools(), &place)
        .await
        .unwrap();

    // Another install in the same PostgreSQL, whose server logs in as a role of its own. The
    // backup's role, `scribant`, exists here too.
    let mut target = elsewhere(&config, &scratch.path().join("restored")).await;
    let target_admin = admin_url(&target.database_url);
    let role = format!("renamed_{}", std::process::id());
    let mut admin = sqlx::PgConnection::connect(&target_admin).await.unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "CREATE ROLE {role} LOGIN PASSWORD 'renamed'"
    )))
    .execute(&mut admin)
    .await
    .unwrap();
    target.database_url =
        target
            .database_url
            .replacen("scribant:scribant@", &format!("{role}:renamed@"), 1);

    let refused = restore(&target, &target_admin, &tools(), &place, None)
        .await
        .unwrap_err();
    assert!(
        format!("{refused:#}").contains(&format!(
            "the backup's tables belong to the role \"scribant\", which is not the server's role \"{role}\" but exists here"
        )),
        "{refused:#}"
    );
    let tables: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_tables WHERE schemaname NOT IN ('pg_catalog', 'information_schema')",
    )
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(tables, 0, "nothing is restored");
    let files = target.files_dir.as_ref().unwrap();
    assert!(
        !files.exists() || std::fs::read_dir(files).unwrap().next().is_none(),
        "no file is copied in"
    );
    assert!(!target.master_key_file.exists(), "no key is written");
}

fn nightly(keep_days: u16) -> NewBackupSettings {
    NewBackupSettings {
        schedule: BackupSchedule {
            every_hours: 24,
            at_hour: 3,
            time_zone: "UTC".into(),
            keep_days,
        },
        place: BackupPlace::Folder,
        sealed_secret: None,
    }
}

/// The folders in `dir`, in order.
fn folders(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn the_backup_service_takes_checks_and_tidies_backups() {
    let kept: Arc<Mutex<Option<Config>>> = Arc::default();
    let w = world_with(Mode::Proxy, |config| {
        *kept.lock().unwrap() = Some(config.clone());
    })
    .await;
    let config = kept.lock().unwrap().clone().unwrap();
    let files = files_of(&config, &w.store);
    a_file(&w, &files).await;
    let scratch = tempfile::tempdir().unwrap();
    let folder = scratch.path().join("backups");
    // A backup's name is from the machine's clock; the service's own is the store's.
    let clock = Arc::new(SetClock::new(time::OffsetDateTime::now_utc()));
    let store = w
        .store
        .clone()
        .with_clock(Arc::clone(&clock) as Arc<dyn Clock>);
    let mut service = Service::new(
        config.clone(),
        store.clone(),
        admin_url(&config.database_url),
        tools(),
        folder.clone(),
    );

    // With nothing set, the service only notes that it looked.
    let looked = service.look().await.unwrap();
    assert_eq!(looked.taken, None);
    let status = store.backup_status(&w.ada).await.unwrap();
    assert!(status.service_seen_at.is_some() && status.last.is_none());
    assert_eq!(status.kept.map(|k| k.count), Some(0));

    // A schedule: the first backup is taken at once, checked, and counted.
    store.set_backups(&w.ada, &nightly(2)).await.unwrap();
    let first = service.look().await.unwrap().taken.unwrap().unwrap();
    assert!(folder.join(&first).join("manifest.seal").exists());
    assert_eq!(
        check(&config, &Place::Dir(folder.clone()), Some(&first))
            .await
            .unwrap(),
        first
    );
    let status = store.backup_status(&w.ada).await.unwrap();
    let good = status.last_good.unwrap();
    assert_eq!(good.name.as_deref(), Some(first.as_str()));
    assert!(good.good && !good.asked && good.bytes.unwrap() > 0);
    let held = status.kept.unwrap();
    assert_eq!(held.count, 1);
    assert!(held.bytes >= good.bytes.unwrap());
    assert_eq!(service.look().await.unwrap().taken, None);

    // The next day's is taken when its time has come, and both are kept.
    clock.advance(time::Duration::days(1));
    let second = service.look().await.unwrap().taken.unwrap().unwrap();
    assert_ne!(second, first);
    assert_eq!(
        store
            .backup_status(&w.ada)
            .await
            .unwrap()
            .kept
            .unwrap()
            .count,
        2
    );

    // Beside them: one never finished, long ago and just now, and a folder that is no backup.
    let stamp = time::macros::format_description!(
        "[year][month][day]T[hour][minute][second].[subsecond digits:3]Z"
    );
    let unfinished = |at: time::OffsetDateTime| {
        let name = format!("scribant-backup-{}", at.format(stamp).unwrap());
        std::fs::create_dir_all(folder.join(&name).join("database")).unwrap();
        std::fs::write(folder.join(&name).join("master.key"), b"part of one").unwrap();
        name
    };
    // Three days on, both are older than the two days backups are kept. The new one is as
    // old by its name, and is kept all the same: the newest good backup always is. One being
    // written is left alone.
    clock.advance(time::Duration::days(3));
    let abandoned = unfinished(clock.now() - time::Duration::days(5));
    let being_written = unfinished(clock.now());
    std::fs::create_dir_all(folder.join("notes")).unwrap();
    let looked = service.look().await.unwrap();
    let third = looked.taken.unwrap().unwrap();
    assert_eq!(
        looked.removed,
        vec![abandoned.clone(), first.clone(), second.clone()]
    );
    let mut left = vec![being_written.clone(), third.clone(), "notes".to_owned()];
    left.sort();
    assert_eq!(folders(&folder), left);
    assert_eq!(
        store
            .backup_status(&w.ada)
            .await
            .unwrap()
            .kept
            .unwrap()
            .count,
        1
    );

    // A backup that cannot be taken is recorded with why, and the newest good one stays.
    let mut broken = Service::new(
        config.clone(),
        store.clone(),
        admin_url(&config.database_url).replace("postgres:postgres@", "postgres:wrong@"),
        tools(),
        folder.clone(),
    );
    clock.advance(time::Duration::minutes(10));
    store.ask_for_backup(&w.ada).await.unwrap();
    let failed = broken.look().await.unwrap().taken.unwrap();
    assert!(failed.is_err(), "the administrator's password is wrong");
    let status = store.backup_status(&w.ada).await.unwrap();
    let last = status.last.unwrap();
    assert!(!last.good && last.asked && last.error.is_some());
    assert_eq!(status.last_good.unwrap().name, Some(third.clone()));
    assert_eq!(status.asked_at, None);
    // Nothing is tried again for an hour, then the schedule tries.
    assert_eq!(service.look().await.unwrap().taken, None);
    clock.advance(time::Duration::hours(1));
    assert!(service.look().await.unwrap().taken.unwrap().is_ok());
}

#[tokio::test]
async fn the_backup_service_writes_to_the_bucket_set_in_the_console() {
    let (_container, endpoint) = seaweedfs().await;
    let kept: Arc<Mutex<Option<Config>>> = Arc::default();
    let w = world_with(Mode::Proxy, |config| {
        *kept.lock().unwrap() = Some(config.clone());
    })
    .await;
    let config = kept.lock().unwrap().clone().unwrap();
    let files = files_of(&config, &w.store);
    a_file(&w, &files).await;
    let scratch = tempfile::tempdir().unwrap();
    let master = MasterKey::load(
        &config.master_key_file,
        &Passphrase::read(&config.master_key_passphrase_file).unwrap(),
    )
    .unwrap();
    let mut service = Service::new(
        config.clone(),
        w.store.clone(),
        admin_url(&config.database_url),
        tools(),
        scratch.path().join("backups"),
    );
    let bucket = |secret: &str| NewBackupSettings {
        schedule: BackupSchedule::default(),
        place: BackupPlace::S3(BackupBucket {
            bucket: BUCKET.into(),
            region: "us-east-1".into(),
            endpoint: Some(endpoint.clone()),
            access_key_id: ACCESS_KEY.into(),
        }),
        sealed_secret: Some(master.seal_place_secret(secret).unwrap()),
    };

    // With the wrong secret the backup fails and says so; nothing is in the folder either.
    w.store
        .set_backups(&w.ada, &bucket("not the secret"))
        .await
        .unwrap();
    w.store.ask_for_backup(&w.ada).await.unwrap();
    assert!(service.look().await.unwrap().taken.unwrap().is_err());
    let status = w.store.backup_status(&w.ada).await.unwrap();
    assert!(status.last.unwrap().error.is_some());
    assert!(
        status.place_error.is_some(),
        "nor could the place be listed"
    );
    assert!(!scratch.path().join("backups").exists());

    // With the right one it is written there, and restores from there.
    w.store
        .set_backups(&w.ada, &bucket(SECRET_KEY))
        .await
        .unwrap();
    w.store.ask_for_backup(&w.ada).await.unwrap();
    let name = service.look().await.unwrap().taken.unwrap().unwrap();
    let status = w.store.backup_status(&w.ada).await.unwrap();
    assert_eq!(status.place_error, None);
    assert_eq!(status.kept.unwrap().count, 1);
    assert_eq!(status.last_good.unwrap().place, "s3");
    let read = S3Config {
        bucket: BUCKET.into(),
        region: "us-east-1".into(),
        endpoint: Some(endpoint),
        endpoint_ca: None,
        access_key_id: Some(ACCESS_KEY.into()),
        secret_access_key_file: Some(s3_secret(scratch.path())),
    };
    assert_eq!(
        check(&config, &Place::S3(read), Some(&name)).await.unwrap(),
        name
    );
}
