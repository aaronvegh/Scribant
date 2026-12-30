//! The helper that upgrades the server when an Owner asks for it in Admin (spec 6.9, decision
//! 0200), and how an upgrade says how far it is.
//!
//! The helper is a service of the package, off unless the install turns it on. It holds
//! Docker's socket, which is control of the machine, and the server never does. So it treats
//! the server as if someone else had taken it over: from the database it takes an id and a
//! version, and nothing else, and it can do one thing, which is what `./upgrade` does. That
//! reads the signed feed itself, from the settings the server cannot write, and installs only
//! a newer release the feed names.
//!
//! The upgrade runs in a container of its own, since starting the new version replaces the
//! helper too. It writes how far it is to a file in the install's directory, which the helper
//! before it and the helper after it both read, and record for Admin.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, bail, ensure};
use scribant_server::Config;
use scribant_server::releases::Version;
use scribant_store::{Store, UpgradeAsked, UpgradeOutcome, UpgradeProgress, UpgradeStep};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::docker::Docker;
use crate::init::give_to_owner_of;

/// How far the newest upgrade is, in the install's directory.
const FILE: &str = "upgrade-state.json";

/// How often the helper looks.
const LOOK_EVERY: Duration = Duration::from_secs(3);

/// An upgrade asked for longer ago than this, while the helper was away, is not begun: whoever
/// asked no longer expects it.
const STALE: Duration = Duration::from_mins(10);

/// What the helper is told.
#[derive(Debug, clap::Args)]
pub(crate) struct UpgradeHelper {
    /// The install directory, mounted from the machine.
    #[arg(long, default_value = "/install")]
    dir: PathBuf,
    /// Docker's socket.
    #[arg(long, default_value = "/var/run/docker.sock", hide = true)]
    socket: PathBuf,
}

/// Turning upgrades from Admin on or off.
#[derive(Debug, clap::Args)]
pub(crate) struct InitUpgrades {
    /// The install directory, mounted from the machine.
    #[arg(long, default_value = "/install")]
    dir: PathBuf,
    /// Turn it off.
    #[arg(long)]
    off: bool,
}

/// What the file holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct State {
    id: Uuid,
    progress: UpgradeProgress,
}

/// How an upgrade the helper runs says how far it is. For one run at a terminal it says
/// nothing.
pub(crate) struct Follow {
    dir: PathBuf,
    id: Option<Uuid>,
    progress: UpgradeProgress,
}

impl Follow {
    pub(crate) fn new(dir: &Path, id: Option<Uuid>) -> Self {
        let mut follow = Self {
            dir: dir.to_owned(),
            id,
            progress: began(),
        };
        follow.write();
        follow
    }

    /// A step begins.
    pub(crate) fn step(&mut self, step: UpgradeStep) {
        self.progress.step = step;
        self.write();
    }

    /// The backup was taken, and is good.
    pub(crate) fn backed_up(&mut self, name: &str) {
        self.progress.backup = Some(name.to_owned());
        self.progress.backup_at = Some(OffsetDateTime::now_utc());
    }

    /// The new version starts: the server is away from now.
    pub(crate) fn away(&mut self) {
        self.progress.away_from = Some(OffsetDateTime::now_utc());
        self.step(UpgradeStep::Start);
    }

    /// The upgrade ended. The first end said is the one that holds.
    pub(crate) fn end(&mut self, outcome: UpgradeOutcome, why: Option<&anyhow::Error>) {
        if self.progress.outcome.is_some() {
            return;
        }
        self.progress.finished_at = Some(OffsetDateTime::now_utc());
        self.progress.outcome = Some(outcome);
        self.progress.error = why.map(in_words);
        self.write();
    }

    /// Writes how far it is. An upgrade does not stop because this cannot be written.
    fn write(&mut self) {
        let Some(id) = self.id else { return };
        let state = State {
            id,
            progress: self.progress.clone(),
        };
        if let Err(error) = write(&self.dir, &state) {
            eprintln!("how far the upgrade is could not be written: {error:#}");
        }
    }
}

fn began() -> UpgradeProgress {
    UpgradeProgress {
        started_at: OffsetDateTime::now_utc(),
        step: UpgradeStep::Backup,
        backup: None,
        backup_at: None,
        away_from: None,
        finished_at: None,
        outcome: None,
        error: None,
    }
}

/// Whole, or not at all: written beside, then moved over.
fn write(dir: &Path, state: &State) -> anyhow::Result<()> {
    let new = dir.join(format!("{FILE}.new"));
    std::fs::write(&new, serde_json::to_vec(state)?)
        .with_context(|| format!("writing {}", new.display()))?;
    give_to_owner_of(dir, &new)?;
    std::fs::rename(&new, dir.join(FILE)).with_context(|| format!("writing {FILE}"))
}

/// What the file says of the upgrade `id`, if it is about that one.
fn read(dir: &Path, id: Uuid) -> anyhow::Result<Option<UpgradeProgress>> {
    let text = match std::fs::read(dir.join(FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("reading {FILE}")),
    };
    let state: State = serde_json::from_slice(&text).with_context(|| format!("reading {FILE}"))?;
    Ok((state.id == id).then_some(state.progress))
}

/// A failure as Admin shows it: what was being done, and the last thing said about it. Docker
/// says a great deal, and its last line is the one that matters.
fn in_words(why: &anyhow::Error) -> String {
    let first = |text: &str| text.lines().next().unwrap_or_default().trim().to_owned();
    let doing = first(&why.to_string());
    let root = why.root_cause().to_string();
    let last = root
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .unwrap_or_default();
    if last.is_empty() || last == doing || doing.ends_with('.') {
        doing
    } else {
        format!("{doing}: {last}")
    }
}

/// The container an upgrade runs in.
fn container(id: Uuid) -> String {
    format!("scribant-upgrade-{id}")
}

/// `progress`, ended now by `outcome` for `why`.
fn ended(progress: UpgradeProgress, outcome: UpgradeOutcome, why: &str) -> UpgradeProgress {
    UpgradeProgress {
        finished_at: Some(OffsetDateTime::now_utc()),
        outcome: Some(outcome),
        error: Some(why.to_owned()),
        ..progress
    }
}

/// How an upgrade ended whose container is gone and that did not say: the machine restarted,
/// or someone stopped it.
fn interrupted(progress: UpgradeProgress) -> UpgradeProgress {
    match progress.step {
        UpgradeStep::Backup | UpgradeStep::Fetch => {
            ended(progress, UpgradeOutcome::Stopped, "It was interrupted.")
        }
        UpgradeStep::Start | UpgradeStep::Back => ended(
            progress,
            UpgradeOutcome::Stuck,
            "It was interrupted while the server was starting. On the server's machine, in its folder, run: docker compose up -d",
        ),
    }
}

/// The helper at work.
struct Helper {
    dir: PathBuf,
    docker: Docker,
    store: Store,
}

impl Helper {
    /// Looks once: at what is asked for, and at how the upgrade under way goes.
    async fn look(&self) -> anyhow::Result<()> {
        let Some(asked) = self.store.upgrade_helper_looks().await? else {
            return Ok(());
        };
        if !asked.started {
            return self.begin(&asked).await;
        }
        // Whether it runs, before what it says: one that ends in between has said so.
        let running = Docker::runs(&container(asked.id))?;
        let progress = match read(&self.dir, asked.id)? {
            Some(progress) if progress.outcome.is_some() || running => progress,
            Some(progress) => interrupted(progress),
            None if running => return Ok(()),
            None => interrupted(began()),
        };
        self.store.upgrade_went(asked.id, &progress).await?;
        Ok(())
    }

    async fn begin(&self, asked: &UpgradeAsked) -> anyhow::Result<()> {
        let began = began();
        let started = async {
            ensure!(
                asked.age < STALE,
                "It was asked for while the helper was not running. Ask again."
            );
            // Three numbers, or nothing is run: it goes on a command's line.
            let version: Version = asked
                .version
                .parse()
                .map_err(|_| anyhow::anyhow!("What was asked for is not a version."))?;
            // Recorded first, so that a helper stopped here never starts it twice.
            if !self.store.upgrade_went(asked.id, &began).await? {
                return Ok(());
            }
            tracing::info!(id = %asked.id, %version, "upgrading, as an Owner asked");
            self.docker
                .start_upgrade(
                    &self.dir,
                    &container(asked.id),
                    &[
                        "--yes",
                        "--to",
                        &version.to_string(),
                        "--follow",
                        &asked.id.to_string(),
                    ],
                )
                .context("The upgrade could not be started")
        }
        .await;
        if let Err(why) = started {
            tracing::error!(id = %asked.id, error = %format!("{why:#}"), "the upgrade did not begin");
            let ended = ended(began, UpgradeOutcome::Stopped, &in_words(&why));
            self.store.upgrade_went(asked.id, &ended).await?;
        }
        Ok(())
    }
}

/// Runs the helper until it is stopped.
///
/// # Errors
/// If the directory holds no install, or Docker cannot be driven.
pub(crate) async fn run(helper: &UpgradeHelper) -> anyhow::Result<()> {
    let config = Config::load(&helper.dir.join("config/server.toml"))?;
    let _telemetry =
        scribant_server::telemetry::init(&config.log, config.otlp_endpoint.as_deref())?;
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let mut stopping = std::pin::pin!(async move {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        }
    });
    let Some(docker) = Docker::find(&helper.dir, &helper.socket, None, None) else {
        bail!("the helper was not given Docker's socket, as compose.yaml gives it");
    };
    // The server makes the database's tables, and changes them after an upgrade.
    let mut said = false;
    let store = loop {
        match Store::connect_with(&config.database_url, 2).await {
            Ok(store) => break store,
            Err(error) if !said => {
                tracing::info!(%error, "waiting for the server to make its database");
                said = true;
            }
            Err(_) => {}
        }
        tokio::select! {
            () = &mut stopping => return Ok(()),
            () = tokio::time::sleep(LOOK_EVERY) => {}
        }
    };
    tracing::info!("an Owner can upgrade this server from Admin");
    let helper = Helper {
        dir: helper.dir.clone(),
        docker,
        store,
    };
    loop {
        if let Err(error) = helper.look().await {
            tracing::warn!(error = %format!("{error:#}"), "the upgrade helper could not look");
        }
        tokio::select! {
            () = &mut stopping => return Ok(()),
            () = tokio::time::sleep(LOOK_EVERY) => {}
        }
    }
}

/// Turns upgrades from Admin on for an install, or off.
///
/// # Errors
/// If the directory holds no install, or one whose `compose.yaml` has no helper.
pub(crate) fn init(choices: &InitUpgrades) -> anyhow::Result<()> {
    let dir = &choices.dir;
    let compose = std::fs::read_to_string(dir.join("compose.yaml")).with_context(|| {
        format!(
            "{} holds no install: run this in the directory with compose.yaml",
            dir.display()
        )
    })?;
    ensure!(
        choices.off || compose.lines().any(|line| line == "  upgrades:"),
        "this install's compose.yaml has no upgrades service: run ./upgrade first, which writes the release's own"
    );
    let env = dir.join(".env");
    let old = match std::fs::read_to_string(&env) {
        Ok(old) => old,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e).with_context(|| format!("reading {}", env.display())),
    };
    let new = dir.join(".env.new");
    std::fs::write(
        &new,
        crate::env_file::with_profile(&old, "upgrades", !choices.off),
    )
    .with_context(|| format!("writing {}", new.display()))?;
    give_to_owner_of(dir, &new)?;
    std::fs::rename(&new, &env).with_context(|| format!("writing {}", env.display()))?;
    if choices.off {
        println!("Upgrades from Admin are off. Stop the helper:");
        println!("    docker compose --profile upgrades rm --stop --force upgrades");
    } else {
        println!("Upgrades from Admin are on. Start the helper:");
        println!("    docker compose up -d");
        println!("An Owner then finds Upgrade in Admin, on the Health page, when a version waits.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;
    use crate::install::COMPOSE;

    #[test]
    fn how_far_an_upgrade_is_is_read_back_for_that_upgrade_alone() {
        let dir = tempfile::tempdir().unwrap();
        let id = Uuid::now_v7();
        assert_eq!(read(dir.path(), id).unwrap(), None);
        let mut follow = Follow::new(dir.path(), Some(id));
        follow.backed_up("scribant-backup-x");
        follow.away();
        let said = read(dir.path(), id).unwrap().unwrap();
        assert_eq!(said.step, UpgradeStep::Start);
        assert_eq!(said.backup.as_deref(), Some("scribant-backup-x"));
        assert!(said.away_from.is_some() && said.outcome.is_none());
        assert_eq!(read(dir.path(), Uuid::now_v7()).unwrap(), None);
        // The first end is the one that holds.
        follow.end(UpgradeOutcome::Undone, Some(&anyhow::anyhow!("It failed.")));
        follow.end(UpgradeOutcome::Stopped, None);
        let said = read(dir.path(), id).unwrap().unwrap();
        assert_eq!(said.outcome, Some(UpgradeOutcome::Undone));
        assert_eq!(said.error.as_deref(), Some("It failed."));
    }

    #[test]
    fn one_at_a_terminal_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        Follow::new(dir.path(), None).end(UpgradeOutcome::Done, None);
        assert!(!dir.path().join(FILE).exists());
    }

    #[test]
    fn a_failure_is_said_in_a_line() {
        let docker = anyhow::anyhow!(
            "docker compose run backup failed:\n Container x Creating\nerror: no space left on device\n"
        );
        assert_eq!(
            in_words(&docker.context("The backup could not be taken")),
            "The backup could not be taken: error: no space left on device"
        );
        assert_eq!(
            in_words(&anyhow::anyhow!(
                "The new version did not answer within 5 minutes."
            )),
            "The new version did not answer within 5 minutes."
        );
    }

    #[test]
    fn one_cut_off_says_whether_the_server_was_touched() {
        let at = |step| interrupted(UpgradeProgress { step, ..began() }).outcome;
        assert_eq!(at(UpgradeStep::Backup), Some(UpgradeOutcome::Stopped));
        assert_eq!(at(UpgradeStep::Fetch), Some(UpgradeOutcome::Stopped));
        assert_eq!(at(UpgradeStep::Start), Some(UpgradeOutcome::Stuck));
        assert_eq!(at(UpgradeStep::Back), Some(UpgradeOutcome::Stuck));
    }

    #[test]
    fn it_is_turned_on_and_off() {
        let dir = tempfile::tempdir().unwrap();
        let choices = |off| InitUpgrades {
            dir: dir.path().to_owned(),
            off,
        };
        assert!(init(&choices(false)).is_err());
        std::fs::write(dir.path().join("compose.yaml"), "services:\n  scribant:\n").unwrap();
        let old = init(&choices(false)).unwrap_err().to_string();
        assert!(old.contains("run ./upgrade first"), "{old}");
        std::fs::write(dir.path().join("compose.yaml"), COMPOSE).unwrap();
        std::fs::write(dir.path().join(".env"), "COMPOSE_PROFILES=mail\n").unwrap();
        let env = || std::fs::read_to_string(dir.path().join(".env")).unwrap();
        init(&choices(false)).unwrap();
        assert_eq!(env(), "COMPOSE_PROFILES=mail,upgrades\n");
        init(&choices(true)).unwrap();
        assert_eq!(env(), "COMPOSE_PROFILES=mail\n");
    }
}
