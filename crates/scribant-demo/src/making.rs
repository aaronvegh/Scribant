//! Emptying a place and building its org again: a database, a master key, and the fixture's
//! small org, all of them new (decisions 0071, 0198).
//!
//! What a visitor's server wrote in `data` is not trusted: it is removed by its names, never
//! followed or read.

use std::io::Write as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use anyhow::{Context as _, bail};
use scribant_model::EnrolmentCode;
use scribant_server::secrets::{MasterKey, Passphrase, random_secret};
use scribant_store::backup::{database_size, prepare_database, remove_database};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::settings::Settings;

/// In `config`: the server's settings while the place is taken. The place runs its server
/// while this file is there.
pub const RUN: &str = "run.toml";
/// In `data`: there while the place runs its server.
pub const RUNNING: &str = "running";

/// What a built org is joined with.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Org {
    /// Its signing key's fingerprint, in hex.
    pub fingerprint: String,
    /// The Owner's enrolment code, which works once.
    pub code: String,
}

impl std::fmt::Debug for Org {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Org")
            .field("fingerprint", &self.fingerprint)
            .finish_non_exhaustive()
    }
}

/// Place `n`'s role and database, which share a name.
fn database(n: u16) -> String {
    format!("demo_{n}")
}

/// Makes a folder only its owner may open, if it is not there.
///
/// # Errors
/// If it cannot be made.
pub fn folder(path: &Path) -> anyhow::Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .with_context(|| format!("making {}", path.display()))
}

/// Writes `contents` to `path` whole or not at all, for its owner alone.
///
/// # Errors
/// If it cannot be written.
pub fn write(path: &Path, contents: &[u8]) -> anyhow::Result<()> {
    let partial = path.with_extension("partial");
    let _ = std::fs::remove_file(&partial);
    let written = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&partial)?;
        file.write_all(contents)?;
        file.sync_all()?;
        std::fs::rename(&partial, path)
    })();
    written.with_context(|| format!("writing {}", path.display()))
}

/// Removes everything in `folder`, but not the folder, which is mounted in the place. A link
/// is removed, not followed.
fn empty(folder: &Path) -> anyhow::Result<()> {
    let removing = || format!("emptying {}", folder.display());
    for entry in std::fs::read_dir(folder).with_context(removing)? {
        let entry = entry.with_context(removing)?;
        if entry.file_type().with_context(removing)?.is_dir() {
            std::fs::remove_dir_all(entry.path()).with_context(removing)?;
        } else {
            std::fs::remove_file(entry.path()).with_context(removing)?;
        }
    }
    Ok(())
}

/// The bytes the files under `folder` hold, links not followed. What goes while it is counted
/// is not counted.
fn held(folder: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| match entry.metadata() {
            Ok(m) if m.is_dir() => held(&entry.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

/// What place `n` keeps, in bytes: its database and its files.
///
/// # Errors
/// If the database cannot be asked.
pub async fn size(settings: &Settings, n: u16) -> anyhow::Result<u64> {
    let database = database_size(&settings.admin_url("postgres")?, &database(n)).await?;
    let data = settings.folder(n).join("data");
    let files = tokio::task::spawn_blocking(move || held(&data)).await?;
    Ok(files + database.unwrap_or(0))
}

/// The settings of place `n`'s server: `run` is what it has only while it is taken, its
/// certificate's files and when it ends.
fn server_settings(
    settings: &Settings,
    n: u16,
    password: &str,
    run: Option<OffsetDateTime>,
) -> anyhow::Result<String> {
    let folder = settings.folder(n);
    let (config, data) = (folder.join("config"), folder.join("data"));
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    let mut table = serde_json::json!({
        "listen": settings.place_listen.to_string(),
        "database_url": format!("postgres://{name}:{password}@{}/{name}", settings.database, name = database(n)),
        // One person's org: little of each is enough, and ten places share the machine.
        "database_connections": 8,
        "workers": 1,
        "job_workers": 1,
        "max_connections": 256,
        "log": "warn",
        "master_key_file": text(data.join("master.key")),
        "master_key_passphrase_file": text(config.join("passphrase")),
        "files_dir": text(data.join("files")),
        "search_dir": text(data.join("search")),
        "tls": {
            "mode": "builtin",
            "cert": text(config.join("certificate.pem")),
            "key": text(config.join("certificate.key")),
        },
        // It reaches nothing outside, so it does not try.
        "push": { "enabled": false },
        "releases": { "enabled": false },
        // The settings are the instance's, which the visitor does not run.
        "backups": { "console": false },
    });
    if let (Some(ends_at), Some(table)) = (run, table.as_object_mut()) {
        table.insert(
            "demo".into(),
            serde_json::json!({
                "ends_at": ends_at.format(&time::format_description::well_known::Rfc3339)?,
            }),
        );
    }
    Ok(toml::to_string(&table)?)
}

/// Empties place `n`, and builds its org.
///
/// # Errors
/// If any of it fails; the place is then half built, and is emptied when it is tried again.
pub async fn make(settings: &Settings, n: u16) -> anyhow::Result<Org> {
    let place = settings.folder(n);
    let (config, data) = (place.join("config"), place.join("data"));
    folder(&config)?;
    folder(&data)?;
    let name = database(n);
    remove_database(&settings.admin_url("postgres")?, &name).await?;
    empty(&config)?;
    empty(&data)?;

    let password = random_secret()?;
    let admin = settings.admin_url(&name)?;
    prepare_database(&admin, &name, &password, &name).await?;
    scribant_store::install_audit(&admin, &name).await?;
    let passphrase = config.join("passphrase");
    write(&passphrase, random_secret()?.as_bytes())?;
    let key = data.join("master.key");
    tokio::task::spawn_blocking(move || {
        anyhow::Ok(MasterKey::create(&key, &Passphrase::read(&passphrase)?)?)
    })
    .await??;
    write(&config.join("password"), password.as_bytes())?;
    let build = config.join("build.toml");
    write(
        &build,
        server_settings(settings, n, &password, None)?.as_bytes(),
    )?;

    // The command prints a code: its output is read here and never logged.
    let output = tokio::process::Command::new(&settings.scribant)
        .arg("fixtures")
        .arg("--config")
        .arg(&build)
        .args(["--scale", "small", "--host", &settings.host])
        .args(["--org-name", &settings.org_name])
        .args(["--owner-name", &settings.owner_name])
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .with_context(|| format!("running {}", settings.scribant.display()))?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        let last: Vec<&str> = said.lines().rev().take(8).collect();
        bail!(
            "the org could not be built: {}",
            last.into_iter().rev().collect::<Vec<_>>().join(" / ")
        );
    }
    read_org(
        &String::from_utf8_lossy(&output.stdout),
        &settings.owner_name,
    )
}

/// What the fixture's command printed of the org it built.
fn read_org(printed: &str, owner: &str) -> anyhow::Result<Org> {
    let field = |label: &str| {
        printed
            .lines()
            .find_map(|line| line.strip_prefix(label))
            .map(str::trim)
            .with_context(|| format!("the fixture did not print {label:?}"))
    };
    let fingerprint: String = field("signing key fingerprint:")?
        .split_whitespace()
        .collect();
    anyhow::ensure!(
        fingerprint.len() == 64 && fingerprint.bytes().all(|b| b.is_ascii_hexdigit()),
        "the fixture printed a fingerprint that is not one"
    );
    let code = field(&format!("owner ({owner}) enrolment code:"))?;
    let code = EnrolmentCode::parse(code)
        .map_err(|_| anyhow::anyhow!("the fixture printed a code that is not one"))?;
    Ok(Org {
        fingerprint,
        code: code.to_string(),
    })
}

/// Has place `n` run its server until `ends_at`, with the certificate in `chain` and `key`.
///
/// # Errors
/// If there is no certificate yet, or the place's files cannot be written.
pub fn open(
    settings: &Settings,
    n: u16,
    ends_at: OffsetDateTime,
    (chain, key): (&Path, &Path),
) -> anyhow::Result<()> {
    let config = settings.folder(n).join("config");
    for (from, to) in [(chain, "certificate.pem"), (key, "certificate.key")] {
        let pem = std::fs::read(from)
            .with_context(|| format!("there is no certificate at {}", from.display()))?;
        write(&config.join(to), &pem)?;
    }
    let password = std::fs::read_to_string(config.join("password"))?;
    let run = server_settings(settings, n, &password, Some(ends_at))?;
    write(&config.join(RUN), run.as_bytes())
}

/// Has place `n` stop its server.
///
/// # Errors
/// If the file that has it run cannot be removed.
pub fn close(settings: &Settings, n: u16) -> anyhow::Result<()> {
    match std::fs::remove_file(settings.folder(n).join("config").join(RUN)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(e).context("having a place stop its server")
        }
        _ => Ok(()),
    }
}

/// Whether place `n` still runs its server, as it says.
#[must_use]
pub fn running(settings: &Settings, n: u16) -> bool {
    settings
        .folder(n)
        .join("data")
        .join(RUNNING)
        .symlink_metadata()
        .is_ok()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    const PRINTED: &str = "host: demo.example\n\
        signing key fingerprint: 4da0 0ec6 79de 0436 528d 05f8 734b fc0c 5abf b9ab 4f00 d909 740d 39e8 b5e9 ca35\n\
        owner (Ada) enrolment code: 7K3QD-M0XWE-4RT9B-HZ2NV\n\
        Claude enrolment code: 7K3QD-M0XWE-4RT9B-HZ2NW\n";

    #[test]
    fn the_org_is_read_from_what_the_fixture_prints() {
        let org = read_org(PRINTED, "Ada").unwrap();
        assert_eq!(org.code, "7K3QD-M0XWE-4RT9B-HZ2NV");
        assert!(org.fingerprint.starts_with("4da00ec679de0436"));
        // A code is not shown where an org is logged.
        assert!(!format!("{org:?}").contains("7K3QD"));
        assert!(read_org(PRINTED, "Bob").is_err());
        assert!(read_org(&PRINTED.replace("ca35", "ca3"), "Ada").is_err());
    }

    #[test]
    fn a_link_left_in_a_place_is_removed_and_not_followed() {
        let root = std::env::temp_dir().join(format!("scribant-demo-empty-{}", std::process::id()));
        let (data, outside) = (root.join("data"), root.join("outside"));
        folder(&data.join("files/deeper")).unwrap();
        folder(&outside).unwrap();
        std::fs::write(outside.join("kept"), b"kept").unwrap();
        std::fs::write(data.join("files/deeper/one"), b"12345").unwrap();
        std::os::unix::fs::symlink(&outside, data.join("link")).unwrap();
        std::os::unix::fs::symlink(&outside, data.join("files/link")).unwrap();
        assert!(held(&data) < 1000);
        empty(&data).unwrap();
        assert_eq!(std::fs::read_dir(&data).unwrap().count(), 0);
        assert_eq!(std::fs::read(outside.join("kept")).unwrap(), b"kept");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
