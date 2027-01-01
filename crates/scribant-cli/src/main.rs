//! `scribant`: setup commands, run on the server's machine (spec 6.9, 10.1, decision 0011).
//!
//! - `scribant install` sets a server up with one command, from its image: it asks six
//!   questions, writes the install, and with Docker's socket starts it (decisions 0163, 0188).
//! - `scribant init` writes a Compose install's settings, secrets and master key (decision
//!   0040); `scribant prepare-database` makes the server's role and database.
//! - `scribant install-audit` installs or upgrades the audit schema, as a database
//!   administrator (decision 0009), at installation and at each upgrade.
//! - `scribant master-key create <file> --passphrase-file <file>` writes a new instance master
//!   key, locked with a passphrase (decision 0036); `scribant master-key change-passphrase`
//!   locks it with another.
//! - `scribant setup` creates an org, its signing key and its first Owner, and prints the
//!   Owner's enrolment code and the key's fingerprint. `scribant setup --first` creates the org
//!   the installer was told of, and shows the code as a QR code and a link.
//! - `scribant owner-code` issues a new code for an Owner, when no Owner can sign in.
//! - `scribant retry-certificate` has the server ask for its certificate again at once.
//! - `scribant upgrade` upgrades an install to the newest release its signed feed names, after
//!   a backup that `scribant backup-check` has checked (decision 0189).
//! - `scribant backups` is the backup service, which takes the instance's backups on the
//!   schedule set in the console (decision 0190).
//! - `scribant backup` writes a backup of the database, file content and locked master key to
//!   a directory or an S3 bucket; `scribant restore` puts one back into an empty install
//!   (decision 0039).
//!
//! - `scribant instance-jobs` lists the instance's own stopped background jobs (decision 0026).
//!
//! These read the server's configuration file and reach PostgreSQL directly: they are for
//! whoever runs the server, before anyone can sign in.
//!
//! The CLI is also a device of its own, with a software key (decision 0042):
//!
//! - `scribant enrol` enrols it in an org with a code, after checking the org key's
//!   fingerprint; `scribant accounts` lists the orgs it is enrolled in; `scribant leave`
//!   revokes it in one and removes that account's data and key.
//! - `scribant admin` runs an org's admin tasks from it, for an Owner or Admin (spec 10.1).
//! - `scribant mcp` serves the Model Context Protocol on stdio, so Claude, or another MCP
//!   client, takes part in Chat as the device's member (spec 8.7, decision 0063).

mod address;
mod admin;
mod device;
mod docker;
mod env_file;
mod first;
mod fixtures;
mod init;
mod init_mail;
mod init_mailgun;
mod install;
mod mcp;
mod measure;
mod probe;
mod upgrade;
mod upgrade_helper;

use std::path::{Path, PathBuf};

use anyhow::Context as _;
use clap::{Parser, Subcommand};
use scribant_model::{OrgId, PrincipalId, PublicKey};
use scribant_server::Config;
use scribant_server::backup::{self, Place, Summary, Tools};
use scribant_server::secrets::{MasterKey, Passphrase, new_code};
use scribant_store::{IssuedCode, Store};

#[derive(Parser)]
#[command(
    name = "scribant",
    version,
    about = "Scribant: setup on the server, and an org's admin tasks from an enrolled device"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Sets a server up in the directory mounted at /install: asks six questions, writes the
    /// install, and, given Docker's socket, starts it and creates the org (decisions 0163,
    /// 0188). Runs once, as root, from the image.
    Install(Box<install::Install>),
    /// Upgrades the install in the directory mounted at /install to the newest release its
    /// signed feed names: backs up, checks the backup, fetches the release and starts it
    /// (decision 0189). Run from the image by the install's `upgrade` script.
    Upgrade(Box<upgrade::Upgrade>),
    /// Prints the package's `compose.yaml` as this build has it, for an upgrade to write.
    #[command(hide = true)]
    ComposeFile,
    /// Reads a releases feed from a file, with its signature beside it as `<file>.sig`, as a
    /// server reads it: nothing unless the signature is our release key's, or `--key`'s, and
    /// every release is within the feed's rules (decisions 0189, 0191). Says what it lists.
    #[command(hide = true)]
    FeedCheck {
        /// The feed.
        #[arg(long)]
        feed: PathBuf,
        /// Check it with this public key, as PEM, and not ours.
        #[arg(long)]
        key: Option<PathBuf>,
    },
    /// Waits for the server to be listening, as an upgrade does.
    #[command(hide = true)]
    ServerAnswers {
        /// The server's configuration file.
        #[arg(long, env = "SCRIBANT_CONFIG")]
        config: PathBuf,
    },
    /// Holds a port for a moment and says a token to whoever connects, for the installer to
    /// find out whether the port is free and the server's name reaches this machine.
    #[command(hide = true)]
    Probe {
        /// What to say.
        #[arg(long)]
        token: String,
    },
    /// Makes the master key of an install the installer wrote, the first time its server
    /// starts: when there is no key and the database holds no org. The image runs it before
    /// the server.
    #[command(hide = true)]
    FirstMasterKey {
        /// The server's configuration file.
        #[arg(long, env = "SCRIBANT_CONFIG")]
        config: PathBuf,
    },
    /// Writes a new Compose install: settings, secrets, ports and the master key (decision
    /// 0040). Runs once, as root, in the image's `setup` service.
    Init(Box<init::Init>),
    /// Turns on mail with the outside world in a Compose install: the SMTP gateway on port 25,
    /// ClamAV, and the relay mail goes out through (decision 0101). Runs once, as root, in the
    /// image's `setup` service, after `init`.
    InitMail(Box<init_mail::InitMail>),
    /// Has Mailgun's delivery events mark recipients it could not reach, in a Compose install
    /// whose mail goes out through Mailgun (decision 0102). Runs once, as root, in the image's
    /// `setup` service, after `init-mail`.
    InitMailgun(Box<init_mailgun::InitMailgun>),
    /// Lets an Owner upgrade the server from Admin, in an existing install (decision 0200). Run
    /// it in the `setup` service, as `init-mail`.
    InitUpgrades(upgrade_helper::InitUpgrades),
    /// Upgrades the server when an Owner asks for it in Admin: the package's `upgrades`
    /// service (decision 0200).
    #[command(hide = true)]
    UpgradeHelper(upgrade_helper::UpgradeHelper),
    /// Makes the server's role and empty database, if they are missing, from the database URL
    /// in the configuration. Connects as an administrator, from `SCRIBANT_ADMIN_DATABASE_URL`.
    PrepareDatabase {
        /// The server's configuration file.
        #[arg(long, env = "SCRIBANT_CONFIG")]
        config: PathBuf,
    },
    /// Installs or upgrades the audit log's schema (decision 0009). Connects as a database
    /// administrator, whose URL is read from `SCRIBANT_ADMIN_DATABASE_URL` so that its password
    /// never appears in a command line.
    InstallAudit {
        /// The role the server connects as, which may only append to the log.
        #[arg(long)]
        role: String,
    },
    /// The instance master key, which seals every org's signing key (spec 6.5).
    #[command(subcommand)]
    MasterKey(MasterKeyCommand),
    /// Creates an org reached at a host name, its signing key, and its first Owner.
    Setup {
        /// The server's configuration file.
        #[arg(long, env = "SCRIBANT_CONFIG")]
        config: PathBuf,
        /// The org address, such as scribant.example.org (spec 5.2).
        #[arg(long, required_unless_present = "first")]
        host: Option<String>,
        /// The org's name.
        #[arg(long, required_unless_present = "first")]
        org_name: Option<String>,
        /// The first Owner's name.
        #[arg(long, required_unless_present = "first")]
        owner_name: Option<String>,
        /// Create the org the installer was told of, wait for the server to answer, and show
        /// the Owner's code as a QR code and a link.
        #[arg(long, conflicts_with_all = ["host", "org_name", "owner_name"])]
        first: bool,
    },
    /// Has the server ask for its certificate again now, and says how that went: for when what
    /// kept it from getting one has been put right. By itself it waits longer after each failure.
    RetryCertificate {
        /// The server's configuration file.
        #[arg(long, env = "SCRIBANT_CONFIG")]
        config: PathBuf,
    },
    /// Issues a new enrolment code for an Owner, when no Owner can sign in.
    OwnerCode {
        /// The server's configuration file.
        #[arg(long, env = "SCRIBANT_CONFIG")]
        config: PathBuf,
        /// The org address.
        #[arg(long)]
        host: String,
        /// The Owner's user id, as `setup` printed it.
        #[arg(long)]
        owner: PrincipalId,
    },
    /// The addresses an org is reached at, and moving it to a new one (decision 0199).
    #[command(subcommand)]
    Address(address::AddressCommand),
    /// The instance's own background jobs that failed too often and stopped (decision 0026).
    /// An org's own are listed by `scribant admin jobs`.
    InstanceJobs {
        /// The server's configuration file.
        #[arg(long, env = "SCRIBANT_CONFIG")]
        config: PathBuf,
    },
    /// Enrols this CLI as a device in an org, with a software key kept in files only you can
    /// read (decision 0042).
    Enrol {
        #[command(flatten)]
        device: device::DeviceArgs,
        #[command(flatten)]
        choices: device::EnrolChoices,
    },
    /// The orgs this CLI is enrolled in.
    Accounts {
        #[command(flatten)]
        device: device::DeviceArgs,
    },
    /// Revokes this CLI's device in an org, and removes that account's data and key.
    Leave {
        #[command(flatten)]
        device: device::DeviceArgs,
    },
    /// An org's admin tasks, from this CLI's device. Needs an Owner or Admin (spec 10.1).
    Admin {
        #[command(flatten)]
        device: device::DeviceArgs,
        #[command(flatten)]
        admin: admin::AdminArgs,
    },
    /// Serves the Model Context Protocol on standard input and output, for Claude Code or
    /// another MCP client: Chat's tools, as the member this device is enrolled for (decision
    /// 0063).
    Mcp {
        #[command(flatten)]
        device: device::DeviceArgs,
    },
    /// Times each app's live queries on what this device holds, and what one change costs
    /// while every app is open (spec 9.4).
    Measure {
        #[command(flatten)]
        device: device::DeviceArgs,
        /// How many times each query runs.
        #[arg(long, default_value_t = 5)]
        rounds: usize,
        /// Times one reconnect instead: from signing in at the device's cursor to live, and
        /// whether the server sent a snapshot or the events since.
        #[arg(long)]
        sync: bool,
    },
    /// Backs up the database, file content and locked master key (decision 0039). Connects to
    /// PostgreSQL as an administrator, from `SCRIBANT_ADMIN_DATABASE_URL`.
    Backup {
        /// The server's configuration file.
        #[arg(long, env = "SCRIBANT_CONFIG")]
        config: PathBuf,
        /// The directory to write the backup in.
        #[arg(long, conflicts_with = "to_s3", required_unless_present = "to_s3")]
        to: Option<PathBuf>,
        /// Write it to the bucket in the configuration's `[backup_s3]` instead.
        #[arg(long)]
        to_s3: bool,
        /// The directory holding `pg_dump`, if it is not on `PATH`.
        #[arg(long)]
        pg_bin: Option<PathBuf>,
    },
    /// The backup service (decision 0190): runs beside the server and takes the instance's
    /// backups on the schedule set in the console, or when one is asked for there; checks
    /// each, and removes those older than the console says to keep. Connects to PostgreSQL as
    /// an administrator, from `SCRIBANT_ADMIN_DATABASE_URL`, which the server never holds.
    Backups {
        /// The server's configuration file.
        #[arg(long, env = "SCRIBANT_CONFIG")]
        config: PathBuf,
        /// The install's backups folder, where backups go unless the console names a bucket.
        #[arg(long, default_value = "/backups")]
        dir: PathBuf,
        /// The directory holding `pg_dump`, if it is not on `PATH`.
        #[arg(long)]
        pg_bin: Option<PathBuf>,
    },
    /// Checks a backup without restoring it: that it is complete, opens with the passphrase,
    /// and holds a database dump that opens whole (decision 0189). The newest, unless named.
    BackupCheck {
        /// The server's configuration file.
        #[arg(long, env = "SCRIBANT_CONFIG")]
        config: PathBuf,
        /// The directory holding the backup.
        #[arg(long, conflicts_with = "from_s3", required_unless_present = "from_s3")]
        from: Option<PathBuf>,
        /// Read it from the bucket in the configuration's `[backup_s3]` instead.
        #[arg(long)]
        from_s3: bool,
        /// Which backup; the newest complete one without.
        #[arg(long)]
        name: Option<String>,
    },
    /// Builds an org with three months of made-up history into an empty install, for trying
    /// the apps with a lot in them (decision 0071). Runs the server in this process on a clock
    /// of its own; stop the real server first. Prints the Owner's and Claude's enrolment codes.
    Fixtures(Box<fixtures::Args>),
    /// Restores a backup into an empty install: an empty database, empty file storage, and no
    /// master key file yet, or the backup's own. The backup's master key must open with the
    /// configuration's passphrase file. Connects as an administrator, from
    /// `SCRIBANT_ADMIN_DATABASE_URL`.
    Restore {
        /// The server's configuration file.
        #[arg(long, env = "SCRIBANT_CONFIG")]
        config: PathBuf,
        /// The directory holding the backup.
        #[arg(long, conflicts_with = "from_s3", required_unless_present = "from_s3")]
        from: Option<PathBuf>,
        /// Read it from the bucket in the configuration's `[backup_s3]` instead.
        #[arg(long)]
        from_s3: bool,
        /// Which backup, such as scribant-backup-20261114T230501.042Z; the newest complete one
        /// without.
        #[arg(long)]
        name: Option<String>,
        /// The directory holding `pg_restore`, if it is not on `PATH`.
        #[arg(long)]
        pg_bin: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum MasterKeyCommand {
    /// Writes a new master key, locked with a passphrase, to a file that only its owner may
    /// read. Never replaces one.
    Create {
        /// Where to write it; the server's `master_key_file`.
        file: PathBuf,
        /// The file holding the passphrase, of at least 16 characters; the server's
        /// `master_key_passphrase_file`. Keep it apart from the key and its backups.
        #[arg(long)]
        passphrase_file: PathBuf,
    },
    /// Locks the master key with a new passphrase. The key itself does not change.
    ChangePassphrase {
        /// The master key file.
        file: PathBuf,
        /// The file holding the passphrase it is locked with now.
        #[arg(long)]
        passphrase_file: PathBuf,
        /// The file holding the new passphrase, of at least 16 characters.
        #[arg(long)]
        new_passphrase_file: PathBuf,
    },
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    // The fixture runs the server in this process, which needs a multi-threaded runtime.
    let runtime = if matches!(cli.command, Command::Fixtures(_)) {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?
    } else {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
    };
    runtime.block_on(run(cli.command))
}

fn show_code(who: &str, user: PrincipalId, code: &impl std::fmt::Display, issued: &IssuedCode) {
    let expires = issued
        .expires_at
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| issued.expires_at.to_string());
    println!("{who}: {user}");
    println!("enrolment code: {code}");
    println!("code expires: {expires}");
}

fn show_key(key: &PublicKey) {
    let hex = key.fingerprint_hex();
    let groups: Vec<&str> = (0..hex.len())
        .step_by(4)
        .filter_map(|i| hex.get(i..i + 4))
        .collect();
    println!("signing key fingerprint: {}", groups.join(" "));
}

async fn open(config: &Path) -> anyhow::Result<(Config, Store)> {
    let config = Config::load(config)?;
    let store = Store::connect_with(&config.database_url, config.database_connections)
        .await
        .context("connecting to the database")?;
    Ok((config, store))
}

/// The administrator's database URL, from the environment so that its password never appears
/// in a command line.
fn admin_url() -> anyhow::Result<String> {
    std::env::var("SCRIBANT_ADMIN_DATABASE_URL")
        .context("set SCRIBANT_ADMIN_DATABASE_URL to an administrator's database URL")
}

/// Where backups are: a directory, or the configuration's `[backup_s3]` bucket.
fn place(config: &Config, dir: Option<PathBuf>, s3: bool) -> anyhow::Result<Place> {
    match (dir, s3) {
        (Some(dir), false) => Ok(Place::Dir(dir)),
        (None, true) => Ok(Place::S3(
            config
                .backup_s3
                .clone()
                .context("the configuration has no [backup_s3] bucket")?,
        )),
        _ => anyhow::bail!("give a directory or the S3 bucket, one of them"),
    }
}

fn show_init_mail(choices: &init_mail::InitMail, made: &init_mail::MadeMail) {
    println!("Written: [smtp] and [mail] in config/server.toml, compose.mail.yaml and .env.");
    if let Some(file) = &choices.relay_password_file {
        println!(
            "The relay's password is in secrets/mail_relay_password, readable only by the server: delete {} now.",
            file.display()
        );
    }
    println!();
    println!(
        "The gateway greets other servers as {}, on this host's port {}.",
        made.hostname, choices.port
    );
    if made.clamav {
        println!(
            "ClamAV starts with it, and needs about 1.5 GB of memory. Until it has its signatures, a few minutes, mail is held back and its senders try again."
        );
    }
    println!();
    println!("Next:");
    println!("    docker compose up -d");
    println!(
        "Then add the org's mail domain from an Owner's device, and publish the records it prints:"
    );
    println!("    scribant admin domain add <domain>");
}

fn show_init_mailgun(choices: &init_mailgun::InitMailgun) {
    println!("Written: [mail.relay.mailgun] in config/server.toml, compose.mailgun.yaml and .env.");
    println!(
        "The signing key is in secrets/mailgun_signing_key, readable only by the server: delete {} now.",
        choices.signing_key_file.display()
    );
    println!();
    println!("Next:");
    println!("    docker compose up -d");
    println!(
        "Then, in Mailgun, under Sending, Webhooks, for the domain, add this URL for Permanent failure and Temporary failure:"
    );
    println!("    https://<the org's address>/mail/relay/mailgun");
}

fn show_init(choices: &init::Init, made: &init::Made) {
    println!("Written: config/server.toml, secrets/, compose.override.yaml and backups/.");
    println!();
    println!("The master key's passphrase is:");
    println!();
    println!("    {}", made.passphrase);
    println!();
    println!(
        "Keep it somewhere safe, such as a password manager, and apart from backups: without it no backup can be restored. It is also in secrets/master_key_passphrase, readable only by the server."
    );
    println!();
    if made.made_key {
        println!("Next:");
        println!("    docker compose up -d");
        println!(
            "    docker compose run --rm scribant setup --host {} --org-name \"<org name>\" --owner-name \"<your name>\"",
            choices.domain
        );
    } else {
        println!("Next, restore the backup, which is in backups/, then start:");
        println!("    docker compose run --rm scribant restore --from /backups");
        println!("    docker compose up -d");
    }
}

fn show_summary(done: &str, summary: &Summary) {
    println!("{done} {}", summary.name);
    println!(
        "orgs: {}, blobs: {} ({} bytes), database: {} bytes",
        summary.orgs, summary.blobs, summary.blob_bytes, summary.database_bytes
    );
}

async fn prepare_database(config: &Path) -> anyhow::Result<()> {
    let config = Config::load(config)?;
    let (role, password, database) = scribant_store::backup::server_login(&config.database_url)?;
    scribant_store::backup::prepare_database(&admin_url()?, &role, &password, &database).await?;
    println!("database {database} is ready for {role}");
    Ok(())
}

/// Runs the backup service until the process is told to stop.
async fn backups_service(
    config: &Path,
    dir: PathBuf,
    pg_bin: Option<PathBuf>,
) -> anyhow::Result<()> {
    let config = Config::load(config)?;
    let _telemetry =
        scribant_server::telemetry::init(&config.log, config.otlp_endpoint.as_deref())?;
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let stopping = async move {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        }
    };
    scribant_server::backups::run(
        config,
        admin_url()?,
        Tools::in_dir(pg_bin.as_deref()),
        dir,
        stopping,
    )
    .await
}

async fn backup_command(
    config: &Path,
    to: Option<PathBuf>,
    to_s3: bool,
    pg_bin: Option<PathBuf>,
) -> anyhow::Result<()> {
    let config = Config::load(config)?;
    let to = place(&config, to, to_s3)?;
    let tools = Tools::in_dir(pg_bin.as_deref());
    let summary = backup::backup(&config, &admin_url()?, &tools, &to).await?;
    show_summary("backed up to", &summary);
    println!(
        "The backup opens only with the master key's passphrase, which it does not hold. Keep the passphrase apart from it."
    );
    Ok(())
}

async fn restore_command(
    config: &Path,
    from: Option<PathBuf>,
    from_s3: bool,
    name: Option<String>,
    pg_bin: Option<PathBuf>,
) -> anyhow::Result<()> {
    let config = Config::load(config)?;
    let from = place(&config, from, from_s3)?;
    let tools = Tools::in_dir(pg_bin.as_deref());
    let summary = backup::restore(&config, &admin_url()?, &tools, &from, name.as_deref()).await?;
    show_summary("restored", &summary);
    println!("Every org's signing key opens. Start the server.");
    Ok(())
}

fn master_key(command: MasterKeyCommand) -> anyhow::Result<()> {
    match command {
        MasterKeyCommand::Create {
            file,
            passphrase_file,
        } => {
            MasterKey::create(&file, &Passphrase::read(&passphrase_file)?)?;
            println!("master key written to {}", file.display());
            println!(
                "Keep copies of the key file and of its passphrase somewhere safe, apart from each other: without both, no org's signing key can be opened."
            );
        }
        MasterKeyCommand::ChangePassphrase {
            file,
            passphrase_file,
            new_passphrase_file,
        } => {
            MasterKey::change_passphrase(
                &file,
                &Passphrase::read(&passphrase_file)?,
                &Passphrase::read(&new_passphrase_file)?,
            )?;
            println!(
                "master key at {} locked with the new passphrase",
                file.display()
            );
        }
    }
    Ok(())
}

/// The commands that set an install up from nothing (decisions 0163, 0188).
async fn run_install(command: Command) -> anyhow::Result<Option<Command>> {
    match command {
        Command::Install(choices) => install::run(&choices)?,
        Command::Upgrade(choices) => upgrade::run(&choices).await?,
        Command::InitUpgrades(choices) => upgrade_helper::init(&choices)?,
        Command::UpgradeHelper(helper) => upgrade_helper::run(&helper).await?,
        Command::ComposeFile => upgrade::compose_file(),
        Command::FeedCheck { feed, key } => upgrade::feed_check(&feed, key.as_deref())?,
        Command::ServerAnswers { config } => upgrade::server_answers(&config).await?,
        Command::BackupCheck {
            config,
            from,
            from_s3,
            name,
        } => {
            let config = Config::load(&config)?;
            let from = place(&config, from, from_s3)?;
            let name = backup::check(&config, &from, name.as_deref()).await?;
            println!("checked {name}");
            println!(
                "It is complete, opens with the passphrase, and its database dump opens whole."
            );
        }
        Command::Probe { token } => probe::serve(&token).await?,
        Command::FirstMasterKey { config } => first::master_key(&config).await?,
        Command::RetryCertificate { config } => first::retry_certificate(&config).await?,
        Command::InstallAudit { role } => {
            let url = admin_url()?;
            scribant_store::install_audit(&url, &role).await?;
            println!("audit schema installed; {role} may append to it");
        }
        other => return Ok(Some(other)),
    }
    Ok(None)
}

async fn run(command: Command) -> anyhow::Result<()> {
    let Some(command) = run_install(command).await? else {
        return Ok(());
    };
    match command {
        Command::Install(_)
        | Command::Upgrade(_)
        | Command::InitUpgrades(_)
        | Command::UpgradeHelper(_)
        | Command::ComposeFile
        | Command::FeedCheck { .. }
        | Command::ServerAnswers { .. }
        | Command::BackupCheck { .. }
        | Command::Probe { .. }
        | Command::FirstMasterKey { .. }
        | Command::RetryCertificate { .. }
        | Command::InstallAudit { .. } => {}
        Command::Init(choices) => {
            let made = init::init(&choices)?;
            show_init(&choices, &made);
        }
        Command::InitMailgun(choices) => {
            init_mailgun::init_mailgun(&choices)?;
            show_init_mailgun(&choices);
        }
        Command::InitMail(choices) => {
            let made = init_mail::init_mail(&choices)?;
            show_init_mail(&choices, &made);
        }
        Command::PrepareDatabase { config } => prepare_database(&config).await?,
        Command::MasterKey(command) => master_key(command)?,
        Command::Setup {
            config,
            host,
            org_name,
            owner_name,
            first,
        } => match (host, org_name, owner_name) {
            _ if first => first::setup(&config).await?,
            (Some(host), Some(org_name), Some(owner_name)) => {
                setup_command(&config, &host, &org_name, &owner_name).await?;
            }
            _ => anyhow::bail!("give --host, --org-name and --owner-name, or --first"),
        },
        Command::OwnerCode {
            config,
            host,
            owner,
        } => {
            let (_, store) = open(&config).await?;
            let org: OrgId = store
                .org_for_host(&host)
                .await?
                .with_context(|| format!("no org at {host}"))?;
            let code = new_code()?;
            let issued = store
                .issue_owner_code_on_host(org, owner, &code.hash())
                .await?;
            show_code("owner", owner, &code, &issued);
        }
        Command::Address(command) => address::run(&command).await?,
        Command::Backup {
            config,
            to,
            to_s3,
            pg_bin,
        } => backup_command(&config, to, to_s3, pg_bin).await?,
        Command::Backups {
            config,
            dir,
            pg_bin,
        } => backups_service(&config, dir, pg_bin).await?,
        Command::Fixtures(args) => fixtures::command(&args).await?,
        Command::Restore {
            config,
            from,
            from_s3,
            name,
            pg_bin,
        } => restore_command(&config, from, from_s3, name, pg_bin).await?,
        Command::InstanceJobs { config } => instance_jobs(&config).await?,
        Command::Enrol { device, choices } => device::enrol_command(&device, &choices).await?,
        Command::Accounts { device } => device::accounts_command(&device).await?,
        Command::Leave { device } => device::leave_command(&device).await?,
        Command::Admin { device, admin } => {
            let device = device::Device::open(&device)?;
            admin::run(&device, &admin).await?;
        }
        Command::Mcp { device } => mcp::serve(&device).await?,
        Command::Measure {
            device,
            rounds,
            sync,
        } => measure::measure(&device, rounds, sync).await?,
    }
    Ok(())
}

async fn setup_command(
    config: &Path,
    host: &str,
    org_name: &str,
    owner_name: &str,
) -> anyhow::Result<()> {
    let (config, store) = open(config).await?;
    let master = MasterKey::load(
        &config.master_key_file,
        &Passphrase::read(&config.master_key_passphrase_file)?,
    )?;
    let created =
        scribant_server::setup::create_org(&store, &master, host, org_name, owner_name).await?;
    println!("org: {}", created.org.org);
    println!("host: {}", host.to_ascii_lowercase());
    show_key(&created.signing_key);
    show_code(
        "owner",
        created.org.owner,
        &created.owner_code,
        &created.org.owner_code,
    );
    println!(
        "Give the code to {owner_name} outside Scribant. Enrolling, they confirm the fingerprint above."
    );
    Ok(())
}

async fn instance_jobs(config: &Path) -> anyhow::Result<()> {
    let (_, store) = open(config).await?;
    let jobs = store.parked_instance_jobs().await?;
    if jobs.is_empty() {
        println!("no stopped instance jobs");
    }
    for job in jobs {
        let queued = job
            .created_at
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_else(|_| job.created_at.to_string());
        println!(
            "{}  {}  tried {} times  queued {queued}  {}",
            job.id.as_uuid(),
            job.kind,
            job.attempts,
            job.last_error.as_deref().unwrap_or("(no error recorded)")
        );
    }
    Ok(())
}
