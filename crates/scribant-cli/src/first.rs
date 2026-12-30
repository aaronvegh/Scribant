//! The first start of an install that `scribant install` wrote (spec 6.9, decision 0188).
//!
//! The installer writes the settings and, beside them, `first-org.toml`: the org the install
//! begins with. It cannot reach the data volume, so two things are left for the server's own
//! containers:
//!
//! - `scribant first-master-key`, which the image runs before the server each time it starts,
//!   makes the master key the first time: when there is none, the install is one the
//!   installer wrote, and the database holds no org yet. Any other install without its key
//!   is left to the server to refuse, as before.
//! - `scribant setup --first` creates that org and its first Owner, waits for the server to
//!   answer with its certificate, and shows the Owner's code as a QR code and a link.

use std::io::IsTerminal as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, bail, ensure};
use scribant_client_core::secrets::{MemorySecrets, SecretStore};
use scribant_client_core::{Client, ClientConfig, KeyVault, SoftwareVault};
use scribant_model::EnrolmentLink;
use scribant_server::secrets::{MasterKey, Passphrase};
use scribant_server::{Config, Tls};
use scribant_store::{Store, StoreError};

/// The file's name, in the settings' directory.
pub(crate) const FILE: &str = "first-org.toml";

/// The service's name in the Compose package, which its other containers reach it by.
const SERVICE: &str = "scribant";

/// How long a certificate from an ACME authority may take before the screen goes on without
/// it. Let's Encrypt answers in seconds when DNS and the port are right.
const CERTIFICATE_PATIENCE: Duration = Duration::from_mins(3);

/// The org an install begins with, as the installer was told.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct FirstOrg {
    /// The org address as the apps are given it: the host, and its port when that is not 443.
    pub(crate) address: String,
    /// The host name alone.
    pub(crate) host: String,
    /// The org's name.
    pub(crate) org: String,
    /// The first Owner's name.
    pub(crate) owner: String,
}

impl FirstOrg {
    /// Where it is, for the settings at `config`.
    fn beside(config: &Path) -> PathBuf {
        config.with_file_name(FILE)
    }

    /// The file's text.
    ///
    /// # Errors
    /// Never, in practice: the fields are plain text.
    pub(crate) fn to_toml(&self) -> anyhow::Result<String> {
        Ok(format!(
            "# Written by `scribant install`: the org this install begins with (decision 0188).\n\
             # `scribant setup --first` creates it. After that, nothing reads this file.\n{}",
            toml::to_string(self)?
        ))
    }

    /// Reads it, if the install has one.
    fn read(config: &Path) -> anyhow::Result<Option<Self>> {
        let path = Self::beside(config);
        match std::fs::read_to_string(&path) {
            Ok(text) => Ok(Some(
                toml::from_str(&text).with_context(|| format!("reading {}", path.display()))?,
            )),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
        }
    }
}

/// Makes the master key of a new install, the first time its server starts. Does nothing when
/// the key is there, or when the install is not one the installer wrote.
///
/// # Errors
/// If the key is missing though the database holds orgs, whose keys it sealed; or the
/// passphrase or the database cannot be read.
pub(crate) async fn master_key(config_path: &Path) -> anyhow::Result<()> {
    let config = Config::load(config_path)?;
    if config.master_key_file.exists() || FirstOrg::read(config_path)?.is_none() {
        return Ok(());
    }
    let store = Store::connect_with(&config.database_url, config.database_connections)
        .await
        .context("connecting to the database")?;
    let orgs = store.org_count().await?;
    ensure!(
        orgs == 0,
        "the master key, {}, is missing, and the database holds {orgs} org(s) whose keys it sealed. Put the key back from a backup; a new one would open nothing.",
        config.master_key_file.display()
    );
    let passphrase = Passphrase::read(&config.master_key_passphrase_file)?;
    MasterKey::create(&config.master_key_file, &passphrase)?;
    println!("made this new install's master key");
    Ok(())
}

/// One step's line: its name, dots to a common width, and how it went.
pub(crate) fn step(name: &str) {
    use std::io::Write as _;
    let dots = ".".repeat(29usize.saturating_sub(name.chars().count()).max(3));
    print!("{name} {dots} ");
    let _ = std::io::stdout().flush();
}

/// Creates the org the installer was told of and its first Owner, waits for the server to
/// answer with its certificate, and shows the Owner's code.
///
/// # Errors
/// If the install has no `first-org.toml`, the org is there already, or the database or the
/// master key cannot be used.
pub(crate) async fn setup(config_path: &Path) -> anyhow::Result<()> {
    let first = FirstOrg::read(config_path)?.with_context(|| {
        format!(
            "this install has no {FILE}: it was not written by `install`. Create its org with `setup --host <address> --org-name <name> --owner-name <name>`."
        )
    })?;
    let config = Config::load(config_path)?;
    let store = Store::connect_with(&config.database_url, config.database_connections)
        .await
        .context("connecting to the database")?;
    // The server makes the key as it first starts, which may be this moment.
    let key_by = tokio::time::Instant::now() + Duration::from_mins(1);
    while !config.master_key_file.exists() && tokio::time::Instant::now() < key_by {
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let master = MasterKey::load(
        &config.master_key_file,
        &Passphrase::read(&config.master_key_passphrase_file)?,
    )
    .context("opening the master key: start the server first, with `docker compose up -d`")?;

    step(&format!("Creating {}", first.org));
    let created = match scribant_server::setup::create_org(
        &store,
        &master,
        &first.host,
        &first.org,
        &first.owner,
    )
    .await
    {
        Ok(created) => created,
        Err(scribant_server::secrets::SecretsError::Store(StoreError::HostTaken(_))) => {
            println!("there already");
            bail!(
                "{} is set up at {} already. For a new code for its Owner, when no Owner can sign in: `docker compose run --rm scribant owner-code --host {} --owner <the Owner's id>`.",
                first.org,
                first.host,
                first.host
            );
        }
        Err(e) => {
            println!("failed");
            return Err(e.into());
        }
    };
    println!("done");

    let waited = answered(&config, &first).await;
    let link = EnrolmentLink::new(
        &first.address,
        created.signing_key.fingerprint(),
        created.owner_code.clone(),
    )
    .map_err(|_| anyhow::anyhow!("{} is not an org address", first.address))?;
    // To the hour above: a code made this moment for three days says 72, not 71.
    let hours = ((created.org.owner_code.expires_at - time::OffsetDateTime::now_utc())
        .whole_minutes()
        + 59)
        / 60;
    let hours = hours.max(1);
    println!();
    match waited {
        Ok(()) => println!("Scribant is running at https://{}", first.address),
        Err(why) => {
            println!(
                "Scribant has started, but does not answer at https://{} yet:",
                first.address
            );
            println!("    {why}");
            println!(
                "It keeps trying. `docker compose logs scribant` says what it is doing. The code below works once it answers."
            );
        }
    }
    println!();
    println!(
        "Join as {}'s first Owner: scan this with the Scribant app on your iPhone,",
        first.org
    );
    println!("or open the link below on your Mac.");
    println!();
    let link = link.to_string();
    if std::io::stdout().is_terminal() {
        for line in qr_lines(&link)? {
            println!("  {line}");
        }
        println!();
    }
    println!("  {link}");
    println!();
    println!("  It works once, in the next {hours} hours.");
    println!(
        "  The org's key: {}",
        grouped(&created.signing_key.fingerprint_hex().to_uppercase())
    );
    println!();
    // What comes next is in the app (spec 10.1): the console's Getting Started.
    println!("Once you are in, open Admin in the app. Getting Started leads you through backups,");
    println!("your phone, inviting your team, a mail domain and the policies.");
    println!();
    Ok(())
}

/// A fingerprint in groups of four, as a person compares it.
fn grouped(hex: &str) -> String {
    let groups: Vec<&str> = (0..hex.len())
        .step_by(4)
        .filter_map(|i| hex.get(i..i + 4))
        .collect();
    groups.join(" ")
}

/// Waits for the server to answer as the apps will reach it, and says why it has not if it
/// does not in time.
///
/// With a certificate from an ACME authority, that is the org's own answer over TLS, the
/// certificate judged as an app judges it: it is there once the authority has given it. A
/// team's own certificate may come from an authority this machine does not know, so there the
/// server only has to be listening: `init` checked the certificate and its key.
async fn answered(config: &Config, first: &FirstOrg) -> Result<(), String> {
    let acme = matches!(config.tls, Tls::Acme(_));
    step(if acme {
        "Getting the certificate"
    } else {
        "Waiting for the server"
    });
    let result = wait(config, first, acme).await;
    println!("{}", if result.is_ok() { "done" } else { "not yet" });
    result
}

async fn wait(config: &Config, first: &FirstOrg, acme: bool) -> Result<(), String> {
    let port = config.listen.port();
    let server = server_address(port).await;
    let client = if acme {
        Some(throwaway_client().map_err(|e| format!("{e:#}"))?)
    } else {
        None
    };
    let patience = if acme {
        CERTIFICATE_PATIENCE
    } else {
        Duration::from_mins(1)
    };
    let deadline = tokio::time::Instant::now() + patience;
    loop {
        let tried = match &client {
            Some((client, _)) => client
                .preview(&first.address, Vec::new(), Some(server))
                .await
                .map(|_| ())
                .map_err(|e| e.to_string()),
            None => tokio::net::TcpStream::connect(server)
                .await
                .map(|_| ())
                .map_err(|e| format!("nothing listens at {server}: {e}")),
        };
        match tried {
            Ok(()) => break Ok(()),
            Err(why) if tokio::time::Instant::now() >= deadline => break Err(why),
            Err(_) => tokio::time::sleep(Duration::from_secs(2)).await,
        }
    }
}

/// Waits for the server to be listening, as after an upgrade has started a new version.
///
/// # Errors
/// Why it is not, if it is not in five minutes: a new version may first change a large
/// database.
pub(crate) async fn listening(config: &Config) -> Result<(), String> {
    let server = server_address(config.listen.port()).await;
    let deadline = tokio::time::Instant::now() + Duration::from_mins(5);
    loop {
        match tokio::net::TcpStream::connect(server).await {
            Ok(_) => return Ok(()),
            Err(e) if tokio::time::Instant::now() >= deadline => {
                return Err(format!("nothing listened at {server} for 5 minutes: {e}"));
            }
            Err(_) => tokio::time::sleep(Duration::from_secs(2)).await,
        }
    }
}

/// Where the server listens, from one of the package's other containers: the service's name,
/// or this machine when the name is not known, as outside Compose.
async fn server_address(port: u16) -> SocketAddr {
    if let Ok(mut found) = tokio::net::lookup_host((SERVICE, port)).await
        && let Some(address) = found.next()
    {
        return address;
    }
    SocketAddr::from(([127, 0, 0, 1], port))
}

/// A client that only looks an org up: it keeps nothing, in a directory that goes with it.
fn throwaway_client() -> anyhow::Result<(Client, TempDir)> {
    let dir = TempDir::new()?;
    let secrets: Arc<dyn SecretStore> = Arc::new(MemorySecrets::default());
    let vault: Arc<dyn KeyVault> = Arc::new(SoftwareVault::new(Arc::clone(&secrets)));
    let client = Client::start(ClientConfig {
        data_dir: dir.0.clone(),
        secrets,
        vault,
        on_change: Arc::new(|_| {}),
        push_accounts: None,
    })
    .context("starting a client to look the org up")?;
    Ok((client, dir))
}

/// A directory of this process's own, removed when it is dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> anyhow::Result<Self> {
        let dir = std::env::temp_dir().join(format!(
            "scribant-first-{}-{}",
            std::process::id(),
            scribant_server::secrets::random_secret()?
                .get(..12)
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&dir).with_context(|| format!("making {}", dir.display()))?;
        Ok(Self(dir))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A QR code as lines of a terminal, black on white whatever the terminal's colours, two
/// modules to a character's height, with the quiet margin a camera needs.
///
/// # Errors
/// If `text` is too long for a QR code.
pub(crate) fn qr_lines(text: &str) -> anyhow::Result<Vec<String>> {
    const MARGIN: usize = 2;
    let modules = scribant_client_core::devices::qr_modules(text)
        .map_err(|e| anyhow::anyhow!("making the QR code: {e}"))?;
    let size = modules.len() + 2 * MARGIN;
    let dark = |x: usize, y: usize| -> bool {
        let (Some(x), Some(y)) = (x.checked_sub(MARGIN), y.checked_sub(MARGIN)) else {
            return false;
        };
        modules
            .get(y)
            .and_then(|row| row.get(x))
            .copied()
            .unwrap_or(false)
    };
    let mut lines = Vec::with_capacity(size.div_ceil(2));
    for y in (0..size).step_by(2) {
        // Black type on a white ground: the upper half block draws the upper module.
        let mut line = String::from("\x1b[30;47m");
        for x in 0..size {
            line.push(match (dark(x, y), dark(x, y + 1)) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            });
        }
        line.push_str("\x1b[0m");
        lines.push(line);
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

    use super::*;

    #[test]
    fn the_first_org_is_written_and_read_back_whatever_its_names_hold() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("server.toml");
        assert_eq!(FirstOrg::read(&config).unwrap(), None);
        let first = FirstOrg {
            address: "scribant.example.org:8443".into(),
            host: "scribant.example.org".into(),
            org: "North \"wind\" & Sons\nLtd".into(),
            owner: "Sam O'Rtiz = [x]".into(),
        };
        std::fs::write(FirstOrg::beside(&config), first.to_toml().unwrap()).unwrap();
        assert_eq!(FirstOrg::read(&config).unwrap(), Some(first));
    }

    #[test]
    fn a_qr_code_is_drawn_two_modules_to_a_line_with_its_margin() {
        let link = "scribant://enrol?address=scribant.example.org&fingerprint=00&code=7K3QD";
        let modules = scribant_client_core::devices::qr_modules(link).unwrap();
        let lines = qr_lines(link).unwrap();
        assert_eq!(lines.len(), (modules.len() + 4).div_ceil(2));
        let first = lines.first().unwrap();
        assert!(first.starts_with("\x1b[30;47m") && first.ends_with("\x1b[0m"));
        // The margin's first line holds no module.
        let drawn: String = first
            .trim_start_matches("\x1b[30;47m")
            .trim_end_matches("\x1b[0m")
            .to_owned();
        assert_eq!(drawn.chars().count(), modules.len() + 4);
        assert!(drawn.chars().all(|c| c == ' '), "{drawn:?}");
        // A finder pattern's corner is dark: the third line down begins with its top edge.
        let second: Vec<char> = lines
            .get(1)
            .unwrap()
            .trim_start_matches("\x1b[30;47m")
            .chars()
            .collect();
        assert_eq!(second.get(2), Some(&'█'), "{second:?}");
    }

    #[test]
    fn a_fingerprint_is_shown_in_fours() {
        assert_eq!(grouped("7C219E4B03AF"), "7C21 9E4B 03AF");
    }
}
