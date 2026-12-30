//! `scribant upgrade`: an install upgraded with one command (spec 6.9, decision 0189).
//!
//! It is run from the server's image, in the install's directory, by the `upgrade` script the
//! installer leaves there:
//!
//! ```sh
//! ./upgrade
//! ```
//!
//! It reads the releases feed, which is signed, and stops if there is nothing newer than what
//! runs. Otherwise it says what is new and asks. Then it takes a backup and checks it, pulls
//! the release's images by the digests the feed names, writes them into `.env`, starts the new
//! version and waits for it to answer. The settings it replaces are kept beside the new ones.
//! If the new version does not answer, it goes back to the one before (decision 0200).
//!
//! An Owner may also ask for it from Admin, where that is turned on: then the helper
//! ([`crate::upgrade_helper`]) runs it, never the server, which is not given Docker's socket.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, bail, ensure};
use scribant_server::Config;
use scribant_server::releases::{self, Release, Version};

use crate::docker::Docker;
use crate::first;
use crate::init::give_to_owner_of;
use crate::install::{COMPOSE, Console, Terminal, UPGRADE};
use crate::upgrade_helper::Follow;

/// Where a server's container sees its settings' directory.
const SETTINGS: &str = "/etc/scribant";

/// What a version that did not start had said, in the install's directory.
const LOG: &str = "upgrade.log";

/// What `scribant upgrade` is told.
#[derive(Debug, clap::Args)]
pub(crate) struct Upgrade {
    /// The install directory, mounted from the machine.
    #[arg(long, default_value = "/install")]
    dir: PathBuf,
    /// The feed to read: an address, or a file in the install directory with its signature
    /// beside it as `<file>.sig`, for a machine that cannot reach ours. The server's own
    /// setting, without.
    #[arg(long)]
    feed: Option<String>,
    /// Check the feed with this public key, a PEM file in the install directory, and not
    /// ours. The server's own setting, without.
    #[arg(long)]
    key: Option<PathBuf>,
    /// Upgrade without asking.
    #[arg(long)]
    yes: bool,
    /// Docker's socket.
    #[arg(long, default_value = "/var/run/docker.sock", hide = true)]
    socket: PathBuf,
    /// The install directory as the machine names it, when Docker cannot say.
    #[arg(long, env = "SCRIBANT_INSTALL_HOST_DIR", hide = true)]
    host_dir: Option<PathBuf>,
    /// The server's image, when Docker cannot say which this is.
    #[arg(long, env = "SCRIBANT_UPGRADE_IMAGE", hide = true)]
    image: Option<String>,
    /// Upgrade to this version and no other: the one an Owner read about and asked for.
    #[arg(long)]
    to: Option<Version>,
    /// The upgrade's id, when the helper runs it: how it goes is written for the helper.
    #[arg(long, hide = true)]
    follow: Option<uuid::Uuid>,
}

/// A file of the install the person named: in the directory, by a name relative to it.
fn within(dir: &Path, name: &Path) -> anyhow::Result<PathBuf> {
    ensure!(
        name.is_relative()
            && name
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_))),
        "{} must be a file in the install's directory, named relative to it",
        name.display()
    );
    Ok(dir.join(name))
}

/// The releases the feed names, read as the server reads them.
async fn read_feed(upgrade: &Upgrade, config: &Config) -> anyhow::Result<Vec<Release>> {
    // The server's key file is named as its container sees it, under its settings.
    let configured = config.releases.key_file.as_ref().map(|path| {
        path.strip_prefix(SETTINGS).map_or_else(
            |_| path.clone(),
            |rest| upgrade.dir.join("config").join(rest),
        )
    });
    let key_file = match &upgrade.key {
        Some(name) => Some(within(&upgrade.dir, name)?),
        None => configured,
    };
    let key = releases::key(key_file.as_deref())?;
    let feed = upgrade.feed.as_deref().unwrap_or(&config.releases.feed);
    let (body, signature) = if feed.starts_with("https://") || feed.starts_with("http://") {
        releases::fetch(feed).await?
    } else {
        let file = within(&upgrade.dir, Path::new(feed))?;
        let signature = within(&upgrade.dir, Path::new(&format!("{feed}.sig")))?;
        let read = |path: &Path| {
            std::fs::read(path).with_context(|| format!("reading {}", path.display()))
        };
        (read(&file)?, read(&signature)?)
    };
    Ok(releases::read(&body, &signature, &key)?)
}

/// `scribant feed-check`: reads the feed in the file `feed`, with its signature beside it, as a
/// server does, and says what it lists.
///
/// # Errors
/// If a file cannot be read, the signature is not the key's, or the feed is not one.
pub(crate) fn feed_check(feed: &Path, key: Option<&Path>) -> anyhow::Result<()> {
    let mut signature = feed.as_os_str().to_owned();
    signature.push(".sig");
    let read =
        |path: &Path| std::fs::read(path).with_context(|| format!("reading {}", path.display()));
    let releases = releases::read(
        &read(feed)?,
        &read(Path::new(&signature))?,
        &releases::key(key)?,
    )?;
    println!(
        "The feed is signed by the release key and lists {} releases.",
        releases.len()
    );
    for release in &releases {
        let apps = release
            .apps
            .map(|apps| format!(", for apps at {apps} or later"))
            .unwrap_or_default();
        println!(
            "  {}, published {}{apps}: {}",
            release.version, release.published, release.summary
        );
    }
    Ok(())
}

/// `.env` with the release's images in it: the lines that name the images replaced, or added,
/// and every other line as it was.
fn env_with(old: &str, release: &Release) -> String {
    let mut lines: Vec<String> = old
        .lines()
        .filter(|line| {
            !line.starts_with("SCRIBANT_IMAGE=") && !line.starts_with("SCRIBANT_CONVERTER_IMAGE=")
        })
        .map(str::to_owned)
        .collect();
    lines.push(format!("SCRIBANT_IMAGE={}", release.server));
    lines.push(format!("SCRIBANT_CONVERTER_IMAGE={}", release.converter));
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

/// Writes `text` to a file of the install, keeping what was there beside it as
/// `<name>.before-<version>`. Says whether the file changed.
fn replace(dir: &Path, name: &str, text: &str, version: Version) -> anyhow::Result<bool> {
    let path = dir.join(name);
    let old = match std::fs::read_to_string(&path) {
        Ok(old) => Some(old),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };
    if old.as_deref() == Some(text) {
        return Ok(false);
    }
    // Each is the person's own, as the file it replaces was: the way back copies one over
    // the other.
    if let Some(old) = &old {
        let kept = dir.join(format!("{name}.before-{version}"));
        std::fs::write(&kept, old).with_context(|| format!("writing {}", kept.display()))?;
        give_to_owner_of(dir, &kept)?;
    }
    // Whole, or not at all: written beside, then moved over.
    let new = dir.join(format!("{name}.new"));
    std::fs::write(&new, text).with_context(|| format!("writing {}", new.display()))?;
    give_to_owner_of(dir, &new)?;
    std::fs::rename(&new, &path).with_context(|| format!("writing {}", path.display()))?;
    Ok(true)
}

/// The version an install runs: what its own image says it is.
fn running(docker: &Docker, dir: &Path) -> anyhow::Result<Version> {
    let said = docker.compose(
        dir,
        &[
            "run",
            "--rm",
            "--no-deps",
            "--no-TTY",
            "scribant",
            "--version",
        ],
        false,
    )?;
    said.split_whitespace()
        .last()
        .and_then(|word| word.parse().ok())
        .with_context(|| format!("the server's image did not say its version: {said:?}"))
}

/// What is new, as the person reads it before saying yes.
fn describe(console: &mut dyn Console, release: &Release, now: Version) {
    console.say("");
    console.say(&format!(
        "Scribant {} is here, published {}. This server runs {now}.",
        release.version, release.published
    ));
    console.say("");
    console.say(&format!("  {}", release.summary));
    for change in &release.changes {
        console.say(&format!("  - {change}"));
    }
    if let Some(notes) = &release.notes {
        console.say(&format!("  {notes}"));
    }
    if let Some(apps) = release.apps {
        console.say("");
        console.say(&format!(
            "  It needs the Mac and iPhone apps at {apps} or later. Update them first."
        ));
    }
    console.say("");
}

/// How to go on, said when neither version answered.
fn way_on(release: &Release, was: Version, backup: &str) -> String {
    let version = release.version;
    format!(
        "Scribant {version} did not start, and neither did {was} when this went back to it.\n\
         {LOG} has what they said, and so does `docker compose logs scribant`.\n\n\
         The settings are as they were before the upgrade. When what is wrong is put right,\n\
         start the server in this directory with `docker compose up -d`.\n\n\
         If {was} says the database is newer than it, restore the backup taken just now,\n\
         backups/{backup}, into a new install: see Restore in the documentation. Nothing in\n\
         that backup has been touched.\n"
    )
}

/// Takes a backup and checks it. Returns the backup's name.
fn back_up(docker: &Docker, dir: &Path) -> anyhow::Result<String> {
    first::step("Backing up");
    docker.compose(
        dir,
        &[
            "run", "--rm", "--no-TTY", "scribant", "backup", "--to", "/backups",
        ],
        false,
    )?;
    println!("done");
    first::step("Checking the backup");
    let checked = docker.compose(
        dir,
        &[
            "run",
            "--rm",
            "--no-TTY",
            "scribant",
            "backup-check",
            "--from",
            "/backups",
        ],
        false,
    )?;
    let backup = checked
        .lines()
        .find_map(|line| line.strip_prefix("checked "))
        .context("the backup's check did not say which backup it checked")?
        .trim()
        .to_owned();
    println!("done");
    Ok(backup)
}

/// Fetches the release's images. Returns the release's own Compose file, which its image
/// carries.
fn fetch(release: &Release) -> anyhow::Result<String> {
    first::step(&format!("Fetching {}", release.version));
    for image in [&release.server, &release.converter] {
        Docker::docker(&["pull", "--quiet", image])?;
    }
    let compose = Docker::docker(&["run", "--rm", &release.server, "compose-file"])
        .context("reading the release's compose.yaml from its image")?;
    ensure!(
        compose.contains("services:"),
        "the release's image did not give its compose.yaml"
    );
    println!("done");
    Ok(compose)
}

/// Writes the release into the install: its Compose file, its images in `.env`, and the
/// `upgrade` command.
fn write_release(dir: &Path, release: &Release, compose: &str) -> anyhow::Result<()> {
    let version = release.version;
    first::step("Writing the settings");
    // What was kept by an earlier try at this version is not this one's to go back to.
    for name in KEPT {
        let kept = dir.join(format!("{name}.before-{version}"));
        if kept.exists() {
            std::fs::remove_file(&kept).with_context(|| format!("removing {}", kept.display()))?;
        }
    }
    replace(dir, "compose.yaml", compose, version)?;
    let env = std::fs::read_to_string(dir.join(".env")).unwrap_or_default();
    if env.is_empty() {
        // Kept all the same, for the way back to be the same whatever the install.
        let kept = dir.join(format!(".env.before-{version}"));
        std::fs::write(&kept, "").context("writing .env's copy")?;
        give_to_owner_of(dir, &kept)?;
    }
    replace(dir, ".env", &env_with(&env, release), version)?;
    // An install from before the installer wrote this command gains it.
    let command = dir.join("upgrade");
    if !command.exists() {
        crate::init::write_new(&command, UPGRADE.as_bytes(), 0o755, None)?;
        give_to_owner_of(dir, &command)?;
    }
    println!("done");
    Ok(())
}

/// The files an upgrade replaces, each kept beside its replacement.
const KEPT: [&str; 2] = ["compose.yaml", ".env"];

/// Puts back the files an upgrade to `version` replaced. The copies stay.
fn put_back(dir: &Path, version: Version) -> anyhow::Result<()> {
    for name in KEPT {
        let kept = dir.join(format!("{name}.before-{version}"));
        // One the release left as it was has no copy.
        if !kept.exists() {
            continue;
        }
        let new = dir.join(format!("{name}.new"));
        std::fs::copy(&kept, &new).with_context(|| format!("reading {}", kept.display()))?;
        give_to_owner_of(dir, &new)?;
        std::fs::rename(&new, dir.join(name)).with_context(|| format!("putting {name} back"))?;
    }
    Ok(())
}

/// Starts what `.env` now names, and waits for the server to listen.
fn start(docker: &Docker, dir: &Path) -> anyhow::Result<()> {
    docker
        .compose(dir, &["up", "--detach", "--quiet-pull"], false)
        .context("The new version could not be started")?;
    docker
        .compose(
            dir,
            &[
                "--progress",
                "quiet",
                "run",
                "--rm",
                "--no-TTY",
                "scribant",
                "server-answers",
            ],
            false,
        )
        .context("The new version did not answer")?;
    Ok(())
}

/// Adds what the server has just said to the install's `upgrade.log`, under `heading`.
fn keep_log(docker: &Docker, dir: &Path, heading: &str) -> anyhow::Result<()> {
    let said = docker.compose(
        dir,
        &["logs", "--no-color", "--tail", "200", "scribant"],
        false,
    )?;
    log(dir, &format!("== {heading}\n{said}\n"))
}

/// Adds `text` to the install's `upgrade.log`.
fn log(dir: &Path, text: &str) -> anyhow::Result<()> {
    use std::io::Write as _;
    let path = dir.join(LOG);
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    file.write_all(text.as_bytes())?;
    give_to_owner_of(dir, &path)
}

/// Goes back to the version before, once the new one did not start for `why`. The settings
/// are put back whatever happens after.
fn go_back(
    docker: &Docker,
    dir: &Path,
    release: &Release,
    was: Version,
    backup: &str,
    follow: &mut Follow,
    why: anyhow::Error,
) -> anyhow::Error {
    use scribant_store::{UpgradeOutcome, UpgradeStep};
    let version = release.version;
    follow.step(UpgradeStep::Back);
    // The logs go with the containers, so they are kept first.
    if let Err(error) = keep_log(docker, dir, &format!("Scribant {version} did not start")) {
        println!("What it said could not be kept in {LOG}: {error:#}");
    }
    first::step(&format!("Going back to {was}"));
    let back = put_back(dir, version).and_then(|()| start(docker, dir));
    match back {
        Ok(()) => {
            println!("done");
            println!();
            println!("Scribant {version} did not start, so this server runs {was} again.");
            println!("What {version} said is in {LOG}.");
            follow.end(UpgradeOutcome::Undone, Some(&why));
        }
        Err(error) => {
            println!("failed");
            println!();
            // Said here, and kept: asked for from Admin, nobody reads this screen.
            let on = way_on(release, was, backup);
            println!("{on}");
            let kept =
                keep_log(docker, dir, &format!("Scribant {was} did not start")).and(log(dir, &on));
            if let Err(error) = kept {
                println!("What it said could not be kept in {LOG}: {error:#}");
            }
            follow.end(UpgradeOutcome::Stuck, Some(&error));
        }
    }
    why.context(format!("Scribant {version} did not start"))
}

/// Runs the upgrade. See the module's documentation.
///
/// # Errors
/// If the directory holds no install, Docker cannot be driven, the feed is not ours, or a
/// step fails. Nothing is changed before the backup is taken and checked.
pub(crate) async fn run(upgrade: &Upgrade) -> anyhow::Result<()> {
    let mut follow = Follow::new(&upgrade.dir, upgrade.follow);
    let result = steps(upgrade, &mut follow).await;
    if let Err(why) = &result {
        // Unless it has said already how it ended, it stopped before it changed anything.
        follow.end(scribant_store::UpgradeOutcome::Stopped, Some(why));
    }
    result
}

/// The upgrade's steps, each told to `follow`.
async fn steps(upgrade: &Upgrade, follow: &mut Follow) -> anyhow::Result<()> {
    use scribant_store::{UpgradeOutcome, UpgradeStep};
    let dir = &upgrade.dir;
    let settings = dir.join("config/server.toml");
    ensure!(
        settings.is_file() && dir.join("compose.yaml").is_file(),
        "{} holds no install: run this in the directory with compose.yaml, as `./upgrade`",
        dir.display()
    );
    let config = Config::load(&settings)?;
    let Some(docker) = Docker::find(
        dir,
        &upgrade.socket,
        upgrade.host_dir.as_deref(),
        upgrade.image.as_deref(),
    ) else {
        bail!(
            "the upgrade was not given Docker's socket. Run `./upgrade`, or upgrade by hand as the documentation says: back up, put the release's images in .env, and `docker compose up -d`."
        );
    };
    let mut console = Terminal;

    let releases = read_feed(upgrade, &config).await?;
    let was = running(&docker, dir)?;
    let found = match upgrade.to {
        // Only what the feed names, and only forward.
        Some(to) => {
            let found = releases.iter().find(|r| r.version == to && to > was);
            ensure!(
                found.is_some(),
                "The releases feed names no Scribant {to} newer than the {was} this server runs."
            );
            found
        }
        None => releases::newer(&releases, &was),
    };
    let Some(release) = found else {
        console.say(&format!(
            "This server runs Scribant {was}, the newest release. There is nothing to do."
        ));
        return Ok(());
    };
    let version = release.version;
    describe(&mut console, release, was);
    console.say("The upgrade takes a backup first. The server stops for a moment as the new version starts.");
    if !upgrade.yes {
        let answer = console.ask("Upgrade now? (y/n) › ")?;
        if !matches!(answer.to_ascii_lowercase().as_str(), "y" | "yes") {
            console.say("Nothing was changed.");
            return Ok(());
        }
    }
    console.say("");

    follow.step(UpgradeStep::Backup);
    let backup = back_up(&docker, dir).context("The backup could not be taken")?;
    follow.backed_up(&backup);
    follow.step(UpgradeStep::Fetch);
    let compose =
        fetch(release).with_context(|| format!("Scribant {version} could not be fetched"))?;
    if let Err(why) = write_release(dir, release, &compose) {
        // Half written is not a state to leave an install in.
        put_back(dir, version).context("the settings could not be put back")?;
        return Err(why.context("The new version's settings could not be written"));
    }
    follow.away();
    first::step(&format!("Starting {version}"));
    if let Err(why) = start(&docker, dir) {
        println!("failed");
        return Err(go_back(&docker, dir, release, was, &backup, follow, why));
    }
    follow.end(UpgradeOutcome::Done, None);
    println!("done");
    println!();
    println!("Scribant {version} is running.");
    println!(
        "The backup taken before it is backups/{backup}. The settings it replaced are beside the new ones, as .env.before-{version}."
    );
    Ok(())
}

/// Prints the package's Compose file as this build has it, for an upgrade to write.
pub(crate) fn compose_file() {
    print!("{COMPOSE}");
}

/// Waits for the server to be listening, as an upgrade does once it has started the new
/// version.
///
/// # Errors
/// If nothing listens in time.
pub(crate) async fn server_answers(config: &Path) -> anyhow::Result<()> {
    let config = Config::load(config)?;
    first::listening(&config)
        .await
        .map_err(|why| anyhow::anyhow!("the server does not answer: {why}"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

    use super::*;

    fn a_release() -> Release {
        Release {
            version: "0.5.0".parse().unwrap(),
            published: "2026-12-23".into(),
            summary: "Upgrades with one command.".into(),
            changes: vec!["One.".into()],
            notes: None,
            apps: None,
            server: format!("ghcr.io/x/scribant-server@sha256:{}", "a".repeat(64)),
            converter: format!("ghcr.io/x/scribant-converter@sha256:{}", "b".repeat(64)),
        }
    }

    #[test]
    fn the_images_are_named_in_env_and_its_other_lines_are_kept() {
        let release = a_release();
        let old = "# Written by `scribant install`.\nCOMPOSE_PROJECT_NAME=scribant-test\nSCRIBANT_IMAGE=ghcr.io/x/scribant-server:main\nSCRIBANT_CONVERTER_IMAGE=ghcr.io/x/scribant-converter:main\nCOMPOSE_PROFILES=mail\n";
        assert_eq!(
            env_with(old, &release),
            format!(
                "# Written by `scribant install`.\nCOMPOSE_PROJECT_NAME=scribant-test\nCOMPOSE_PROFILES=mail\nSCRIBANT_IMAGE={}\nSCRIBANT_CONVERTER_IMAGE={}\n",
                release.server, release.converter
            )
        );
        // An install with no .env, as one made by hand that follows `main`.
        assert_eq!(
            env_with("", &release),
            format!(
                "SCRIBANT_IMAGE={}\nSCRIBANT_CONVERTER_IMAGE={}\n",
                release.server, release.converter
            )
        );
    }

    #[test]
    fn a_file_replaced_is_kept_beside_the_new_one() {
        let dir = tempfile::tempdir().unwrap();
        let version: Version = "0.5.0".parse().unwrap();
        std::fs::write(dir.path().join("compose.yaml"), "old\n").unwrap();
        assert!(replace(dir.path(), "compose.yaml", "new\n", version).unwrap());
        let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();
        assert_eq!(read("compose.yaml"), "new\n");
        assert_eq!(read("compose.yaml.before-0.5.0"), "old\n");
        // The same again changes nothing, and keeps the copy of what was first there.
        assert!(!replace(dir.path(), "compose.yaml", "new\n", version).unwrap());
        assert_eq!(read("compose.yaml.before-0.5.0"), "old\n");
        // A file that was not there has nothing to keep.
        assert!(replace(dir.path(), ".env", "x\n", version).unwrap());
        assert!(!dir.path().join(".env.before-0.5.0").exists());
    }

    #[test]
    fn the_files_replaced_are_put_back() {
        let dir = tempfile::tempdir().unwrap();
        let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();
        std::fs::write(dir.path().join("compose.yaml"), COMPOSE).unwrap();
        std::fs::write(dir.path().join(".env"), "A=1\n").unwrap();
        // A copy an earlier try left, of a compose.yaml long gone.
        std::fs::write(dir.path().join("compose.yaml.before-0.5.0"), "old").unwrap();
        let release = a_release();
        write_release(dir.path(), &release, COMPOSE).unwrap();
        assert!(read(".env").contains(&release.server));
        assert!(!dir.path().join("compose.yaml.before-0.5.0").exists());
        put_back(dir.path(), release.version).unwrap();
        assert_eq!(read(".env"), "A=1\n");
        assert_eq!(read("compose.yaml"), COMPOSE);

        write_release(dir.path(), &release, "services: {}\n").unwrap();
        assert_eq!(read("compose.yaml"), "services: {}\n");
        put_back(dir.path(), release.version).unwrap();
        assert_eq!(read("compose.yaml"), COMPOSE);
    }

    #[test]
    fn when_neither_version_starts_it_says_how_to_go_on() {
        let text = way_on(&a_release(), "0.4.2".parse().unwrap(), "scribant-backup-x");
        for said in [
            "Scribant 0.5.0 did not start, and neither did 0.4.2",
            "upgrade.log",
            "docker compose up -d",
            "backups/scribant-backup-x",
        ] {
            assert!(text.contains(said), "{said:?} in:\n{text}");
        }
    }

    #[test]
    fn a_named_file_stays_in_the_install() {
        let dir = Path::new("/install");
        assert_eq!(
            within(dir, Path::new("feed.json")).unwrap(),
            dir.join("feed.json")
        );
        assert!(within(dir, Path::new("/etc/passwd")).is_err());
        assert!(within(dir, Path::new("../x")).is_err());
    }
}
