//! `scribant address`: the addresses an org is reached at, and moving it to a new one (spec
//! 5.2, decision 0199). Run on the server's machine, as `scribant owner-code` is.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, ensure};
use clap::Subcommand;
use scribant_model::OrgId;
use scribant_server::Config;
use scribant_server::config::Tls;
use scribant_store::{OrgHost, Store, StoreError};

/// What `scribant address` does.
#[derive(Subcommand)]
pub(crate) enum AddressCommand {
    /// The org's addresses, and how many devices use each.
    List {
        /// The server's configuration file.
        #[arg(long, env = "SCRIBANT_CONFIG")]
        config: PathBuf,
        /// An address of the org, without a port.
        #[arg(long)]
        host: String,
    },
    /// Moves the org to a new address. Its devices follow by themselves, and the address it
    /// had answers until `address remove`.
    Move {
        /// The server's configuration file.
        #[arg(long, env = "SCRIBANT_CONFIG")]
        config: PathBuf,
        /// An address of the org, without a port.
        #[arg(long)]
        host: String,
        /// The new address, without a port. The server's certificate must already name it.
        #[arg(long)]
        to: String,
    },
    /// Stops answering at an address the org has left.
    Remove {
        /// The server's configuration file.
        #[arg(long, env = "SCRIBANT_CONFIG")]
        config: PathBuf,
        /// The address to remove, without a port.
        #[arg(long)]
        host: String,
        /// Remove it even though devices still use it. They must be enrolled again.
        #[arg(long)]
        with_devices: bool,
    },
}

async fn org_at(store: &Store, host: &str) -> anyhow::Result<OrgId> {
    store
        .org_for_host(host)
        .await?
        .with_context(|| format!("no org at {host}"))
}

/// Refuses a new address that the server's certificate does not name, where the settings say
/// which it names. Nothing would be lost, as devices try an address before they use it, but
/// none could move.
fn certificate_names(config: &Config, to: &str) -> anyhow::Result<()> {
    let to = to.to_ascii_lowercase();
    match &config.tls {
        Tls::Acme(acme) => ensure!(
            acme.domains.contains(&to),
            "the server gets no certificate for {to}: add it to `domains` under [tls] in the \
             server's settings, start the server again, and check that https://{to} answers, \
             with its port if it has one"
        ),
        Tls::Builtin { cert, .. } => {
            let pem = std::fs::read(cert).with_context(|| format!("reading {}", cert.display()))?;
            if !scribant_server::own_tls::names(&pem)?.contains(&to) {
                println!(
                    "The server's certificate does not name {to} itself. If it does not cover \
                     it with a wildcard, devices stay where they are until one does."
                );
            }
        }
        Tls::Proxy => {}
    }
    Ok(())
}

fn table(hosts: &[OrgHost]) -> String {
    let width = hosts.iter().map(|h| h.host.len()).max().unwrap_or(0);
    hosts
        .iter()
        .map(|h| {
            let devices = match h.devices {
                1 => "1 device".to_owned(),
                n => format!("{n} devices"),
            };
            let main = if h.main { "  main address" } else { "" };
            format!("{:width$}  {devices}{main}", h.host)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

async fn show(store: &Store, org: OrgId) -> anyhow::Result<()> {
    println!("{}", table(&store.org_hosts(org).await?));
    Ok(())
}

async fn open(config: &Path) -> anyhow::Result<(Config, Store)> {
    crate::open(config).await
}

/// Runs `command`.
pub(crate) async fn run(command: &AddressCommand) -> anyhow::Result<()> {
    match command {
        AddressCommand::List { config, host } => {
            let (_, store) = open(config).await?;
            let org = org_at(&store, host).await?;
            show(&store, org).await?;
        }
        AddressCommand::Move { config, host, to } => {
            let (config, store) = open(config).await?;
            let org = org_at(&store, host).await?;
            certificate_names(&config, to)?;
            if store.move_org(org, to).await? {
                println!("The org's address is now {}.", to.to_ascii_lowercase());
                println!(
                    "Each device moves by itself when it is next connected. The address it had \
                     answers until you remove it.\n"
                );
            } else {
                println!("That is the org's address already.\n");
            }
            show(&store, org).await?;
        }
        AddressCommand::Remove {
            config,
            host,
            with_devices,
        } => {
            let (_, store) = open(config).await?;
            let org = org_at(&store, host).await?;
            match store.remove_org_host(org, host, *with_devices).await {
                Err(error @ StoreError::HostInUse { .. }) => {
                    return Err(anyhow::Error::from(error).context(
                        "not removed: wait until the devices have moved, or give --with-devices",
                    ));
                }
                other => other?,
            }
            println!("The server no longer answers at {host}.\n");
            show(&store, org).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{OrgHost, table};

    #[test]
    fn the_addresses_are_listed_with_their_devices() {
        let host = |host: &str, main, devices| OrgHost {
            host: host.into(),
            main,
            devices,
        };
        assert_eq!(
            table(&[
                host("hq.example", true, 3),
                host("old.hq.example", false, 1)
            ]),
            "hq.example      3 devices  main address\nold.hq.example  1 device"
        );
    }
}
