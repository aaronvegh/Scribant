//! The CLI as a device of its own (decision 0042): its enrolled accounts, its software key in
//! files only its owner can read, and the waits a command needs before and after it talks to
//! the server.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, bail};
use clap::Args;
use scribant_client_core::live::{LiveQuery, LiveResult};
use scribant_client_core::secrets::SecretStore;
use scribant_client_core::secrets::file::FileSecrets;
use scribant_client_core::view::{
    AccountView, ConnectionView, DirectoryView, HoldingState, OutboxStatus, Refusal,
};
use scribant_client_core::{Account, Client, ClientConfig, KeyVault, SoftwareVault};

/// How long a command waits for the server before giving up.
const PATIENCE: Duration = Duration::from_secs(30);

/// Where the CLI's device keeps its accounts, and which one a command uses.
#[derive(Args, Debug, Clone)]
pub(crate) struct DeviceArgs {
    /// The CLI's own data directory: its accounts, local store and key. The default is
    /// `~/Library/Application Support/Scribant CLI` on macOS, and
    /// `$XDG_DATA_HOME/scribant-cli` (`~/.local/share/scribant-cli`) elsewhere.
    #[arg(long, env = "SCRIBANT_CLI_DIR", global = true)]
    data_dir: Option<PathBuf>,
    /// Which account, by org address or account id, when the CLI is enrolled in more than one.
    #[arg(long, env = "SCRIBANT_ACCOUNT", global = true)]
    account: Option<String>,
}

/// The default data directory.
fn default_dir() -> anyhow::Result<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        let home = home.context("HOME is not set; pass --data-dir")?;
        let support = home.join("Library/Application Support");
        return Ok(support.join("Scribant CLI"));
    }
    let data = match std::env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty()) {
        Some(data) => PathBuf::from(data),
        None => home
            .context("neither XDG_DATA_HOME nor HOME is set; pass --data-dir")?
            .join(".local/share"),
    };
    Ok(data.join("scribant-cli"))
}

/// The CLI's device: its client, with every account it has enrolled.
pub(crate) struct Device {
    pub(crate) client: Client,
    choice: Option<String>,
}

impl Device {
    /// Starts the client on the CLI's data directory, making it, private, if it is missing.
    pub(crate) fn open(args: &DeviceArgs) -> anyhow::Result<Self> {
        let dir = if let Some(dir) = &args.data_dir {
            dir.clone()
        } else {
            default_dir()?
        };
        let secrets: Arc<dyn SecretStore> = Arc::new(FileSecrets::open(dir.join("secrets"))?);
        let vault: Arc<dyn KeyVault> = Arc::new(SoftwareVault::new(Arc::clone(&secrets)));
        let client = Client::start(ClientConfig {
            data_dir: dir.join("client"),
            secrets,
            vault,
            on_change: Arc::new(|_| {}),
            push_accounts: None,
        })
        .with_context(|| format!("starting the client in {}", dir.display()))?;
        Ok(Self {
            client,
            choice: args.account.clone(),
        })
    }

    /// The account a command uses: the one named, or the only one.
    pub(crate) async fn account(&self) -> anyhow::Result<Account> {
        let accounts = self.client.accounts().await?;
        let chosen: Vec<&AccountView> = match &self.choice {
            Some(choice) => {
                let choice = choice.trim().to_ascii_lowercase();
                accounts
                    .iter()
                    .filter(|a| a.id == choice || a.host == choice)
                    .collect()
            }
            None => accounts.iter().collect(),
        };
        match chosen.as_slice() {
            [one] => Ok(self.client.account(&one.id)?),
            [] if accounts.is_empty() => {
                bail!("this CLI is not enrolled in any org: run `scribant enrol` first")
            }
            [] => bail!(
                "no account matches {:?}; `scribant accounts` lists them",
                self.choice.as_deref().unwrap_or_default()
            ),
            _ => bail!(
                "this CLI is enrolled in more than one org: choose one with --account (`scribant accounts` lists them)"
            ),
        }
    }
}

/// Waits until the account is signed in and live, or fails with why it is not.
pub(crate) async fn live(account: &Account) -> anyhow::Result<AccountView> {
    let deadline = tokio::time::Instant::now() + PATIENCE;
    let mut host = None;
    loop {
        let view = match account.view().await {
            Ok(view) => view,
            // The server said this device is revoked, and the account wiped itself (spec
            // 5.11): there is nothing left here to sign in with.
            Err(scribant_client_core::ClientError::NoAccount) => bail!(
                "{} has revoked this device, and its account is removed from this machine; enrol again with a new code",
                host.as_deref().unwrap_or("the server")
            ),
            Err(error) => return Err(error.into()),
        };
        host = Some(view.host.clone());
        match &view.connection {
            ConnectionView::Live => return Ok(view),
            ConnectionView::OrgKeyMismatch => bail!(
                "the server at {} does not hold the org key this device enrolled with; do not use it, and tell the org's admins",
                view.host
            ),
            ConnectionView::SignInRefused { .. } => bail!(
                "{} refused this device's sign-in: it may have been revoked",
                view.host
            ),
            ConnectionView::WaitingForApproval => bail!(
                "this device waits for approval: an Owner or Admin of {} approves it in Admin, under Devices, or with `scribant admin approve {}`",
                view.host,
                view.device
            ),
            ConnectionView::Offline { reason, .. } if tokio::time::Instant::now() >= deadline => {
                bail!("cannot reach {}: {reason}", view.host)
            }
            _ if tokio::time::Instant::now() >= deadline => {
                bail!("timed out signing in to {}", view.host)
            }
            _ => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
}

/// Opens the place `id` as a screen does, by watching whether it is on the device, and waits
/// until the device holds it: a channel not joined, or a folder not opened lately, is not kept
/// until it is opened (decision 0184).
pub(crate) async fn hold(account: &Account, id: &str) -> anyhow::Result<()> {
    let query = LiveQuery::Holding { id: id.to_owned() };
    let watch = account.watch(query.clone()).await?;
    let deadline = tokio::time::Instant::now() + PATIENCE;
    let held = loop {
        let LiveResult::Holding(view) = account.read(query.clone()).await? else {
            break Err(anyhow::anyhow!(
                "whether {id} is on this device could not be read"
            ));
        };
        match view.state {
            HoldingState::Held => break Ok(()),
            HoldingState::Unavailable => {
                break Err(anyhow::anyhow!("there is no {id} that you can read"));
            }
            HoldingState::Missing => {
                break Err(anyhow::anyhow!(
                    "{id} is not on this device, which is offline"
                ));
            }
            HoldingState::Getting { .. } if tokio::time::Instant::now() >= deadline => {
                break Err(anyhow::anyhow!("timed out getting {id} from the server"));
            }
            HoldingState::Getting { .. } => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    };
    account.unwatch(&watch.id).await?;
    held
}

/// The directory, once it has arrived.
pub(crate) async fn directory(account: &Account) -> anyhow::Result<DirectoryView> {
    let deadline = tokio::time::Instant::now() + PATIENCE;
    loop {
        if let Some(directory) = account.directory().await? {
            return Ok(directory);
        }
        if tokio::time::Instant::now() >= deadline {
            bail!("timed out waiting for the org's directory");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Waits until every change this command made has been answered, and fails if any was
/// refused, saying why. The core undoes most refused changes itself (decision 0148); the
/// rest are discarded here, so they are not tried again.
pub(crate) async fn settled(account: &Account) -> anyhow::Result<()> {
    let deadline = tokio::time::Instant::now() + PATIENCE;
    loop {
        let entries = account.outbox().await?;
        if entries.iter().all(|e| e.status != OutboxStatus::Pending) {
            let refused: Vec<_> = entries
                .iter()
                .filter(|e| e.status == OutboxStatus::Refused)
                .collect();
            let mut why: Vec<String> = account
                .take_undone(None)
                .await?
                .into_iter()
                .map(|u| {
                    format!(
                        "{} {}: {}",
                        u.operation,
                        u.object,
                        refusal(Some(&u.refusal))
                    )
                })
                .collect();
            if refused.is_empty() && why.is_empty() {
                return Ok(());
            }
            for entry in refused {
                why.push(format!(
                    "{} {}: {}",
                    entry.operation,
                    entry.object,
                    refusal(entry.refusal.as_ref())
                ));
                account.discard(&entry.id).await?;
            }
            bail!("the server refused:\n  {}", why.join("\n  "));
        }
        if tokio::time::Instant::now() >= deadline {
            bail!("timed out waiting for the server to answer");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Why the server refused a change, in words.
pub(crate) fn refusal(refusal: Option<&Refusal>) -> String {
    match refusal {
        Some(Refusal::Denied { verb }) => format!("not allowed ({verb})"),
        Some(Refusal::Invalid { errors }) => errors.join("; "),
        Some(Refusal::NotFound) => "not found".into(),
        Some(Refusal::Conflict { .. }) => "changed by someone else first".into(),
        Some(Refusal::Blocked { by }) => format!("an earlier change ({by}) was refused"),
        Some(Refusal::Refused { reason }) => reason.clone(),
        None => "refused".into(),
    }
}

/// `scribant enrol`'s choices.
#[derive(Args, Debug)]
pub(crate) struct EnrolChoices {
    /// The org address, such as scribant.example.org, with `:port` if it is not 443.
    pub(crate) address: String,
    /// The enrolment code from the invitation.
    #[arg(long)]
    pub(crate) code: String,
    /// What to call this device, such as "Ada's build machine".
    #[arg(long)]
    pub(crate) name: String,
    /// The org key's fingerprint, as the admin gave it. Without it, the CLI shows the
    /// fingerprint and asks, which needs a terminal.
    #[arg(long)]
    pub(crate) fingerprint: Option<String>,
    /// A PEM file of certificates to trust besides the system's, for a server whose
    /// certificate comes from the org's own authority.
    #[arg(long)]
    pub(crate) ca: Option<PathBuf>,
    /// Connect to this address and port instead of looking the org address up.
    #[arg(long)]
    pub(crate) connect_to: Option<SocketAddr>,
}

fn same_fingerprint(a: &str, b: &str) -> bool {
    let clean = |s: &str| -> String {
        s.chars()
            .filter(char::is_ascii_hexdigit)
            .map(|c| c.to_ascii_lowercase())
            .collect()
    };
    !clean(a).is_empty() && clean(a) == clean(b)
}

fn grouped(fingerprint: &str) -> String {
    let hex: Vec<char> = fingerprint
        .chars()
        .filter(char::is_ascii_hexdigit)
        .collect();
    hex.chunks(4)
        .map(|c| c.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Reads the certificates in a PEM file.
fn roots(ca: Option<&PathBuf>) -> anyhow::Result<Vec<Vec<u8>>> {
    use rustls_pki_types::CertificateDer;
    use rustls_pki_types::pem::PemObject as _;
    let Some(path) = ca else {
        return Ok(Vec::new());
    };
    let read = || format!("reading {}", path.display());
    let mut out = Vec::new();
    for cert in CertificateDer::pem_file_iter(path).with_context(read)? {
        out.push(cert.with_context(read)?.to_vec());
    }
    if out.is_empty() {
        bail!("{} holds no certificate", path.display());
    }
    Ok(out)
}

/// Enrols the CLI in an org, after the user confirms the org key's fingerprint.
pub(crate) async fn enrol(device: &Device, choices: &EnrolChoices) -> anyhow::Result<AccountView> {
    use scribant_client_core::EnrolRequest;
    let extra_roots = roots(choices.ca.as_ref())?;
    let preview = device
        .client
        .preview(&choices.address, extra_roots.clone(), choices.connect_to)
        .await
        .with_context(|| format!("reaching {}", choices.address))?;
    match &choices.fingerprint {
        Some(given) if same_fingerprint(given, &preview.fingerprint) => {}
        Some(_) => bail!(
            "{} holds a key with the fingerprint\n    {}\nwhich is not the one given. Do not enrol; tell the org's admins.",
            choices.address,
            grouped(&preview.fingerprint)
        ),
        None => {
            if !std::io::IsTerminal::is_terminal(&std::io::stdin()) {
                bail!(
                    "pass --fingerprint, as the org's admin gave it, to enrol without a terminal"
                );
            }
            println!("{} at {}", preview.name, preview.host);
            println!("org key fingerprint: {}", grouped(&preview.fingerprint));
            print!("Is this the fingerprint your admin gave you? [y/N] ");
            std::io::Write::flush(&mut std::io::stdout())?;
            let mut answer = String::new();
            std::io::stdin().read_line(&mut answer)?;
            if !matches!(answer.trim(), "y" | "Y" | "yes" | "Yes") {
                bail!("not enrolled");
            }
        }
    }
    Ok(device
        .client
        .enrol(EnrolRequest {
            address: choices.address.clone(),
            fingerprint: preview.fingerprint,
            code: choices.code.clone(),
            device_name: choices.name.clone(),
            extra_roots,
            connect_to: choices.connect_to,
        })
        .await?)
}

/// `scribant enrol`.
pub(crate) async fn enrol_command(args: &DeviceArgs, choices: &EnrolChoices) -> anyhow::Result<()> {
    let device = Device::open(args)?;
    let view = enrol(&device, choices).await?;
    println!(
        "enrolled in {} at {} as device {}",
        view.org_name, view.host, view.device
    );
    println!("account: {}", view.id);
    if view.connection == ConnectionView::WaitingForApproval {
        println!(
            "It waits for approval: an Owner or Admin approves it in Admin, under Devices, or with `scribant admin approve {}`. Until then its commands say so.",
            view.device
        );
    }
    Ok(())
}

/// `scribant accounts`.
pub(crate) async fn accounts_command(args: &DeviceArgs) -> anyhow::Result<()> {
    let device = Device::open(args)?;
    let accounts = device.client.accounts().await?;
    if accounts.is_empty() {
        println!("not enrolled in any org");
    }
    for a in accounts {
        println!(
            "{}  {}  {}  user {}  device {}",
            a.id, a.host, a.org_name, a.user, a.device
        );
    }
    Ok(())
}

/// `scribant leave`: revokes this device in the org first, so that it is never left
/// enrolled with its key gone, then removes the account's data and key.
pub(crate) async fn leave_command(args: &DeviceArgs) -> anyhow::Result<()> {
    let device = Device::open(args)?;
    let account = device.account().await?;
    let view = live(&account).await?;
    account.revoke_device(&view.device).await?;
    device.client.remove(&view.id).await?;
    println!(
        "left {} at {}: device {} is revoked, and its data and key are removed",
        view.org_name, view.host, view.device
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn fingerprints_compare_ignoring_spaces_and_case() {
        assert!(same_fingerprint("ee10 5A21", "ee105a21"));
        assert!(!same_fingerprint("ee10 5a21", "ee105a22"));
        assert!(!same_fingerprint("", ""));
        assert_eq!(grouped("ee105a213aa3"), "ee10 5a21 3aa3");
    }
}
