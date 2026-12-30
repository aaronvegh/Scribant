//! `scribant install`: a server set up with one command (spec 6.9, decisions 0163 and 0188).
//!
//! It is run from the server's image, in an empty directory of the machine:
//!
//! ```sh
//! docker run --rm -it -v "$PWD:/install" -v /var/run/docker.sock:/var/run/docker.sock <image> install
//! ```
//!
//! It asks six questions: the server's address, its certificate, where files are kept, the
//! org's name and its first Owner's, whether an Owner may upgrade it from Admin, and that the
//! master key's passphrase, which it makes and shows once, was kept. Then it writes the install: `compose.yaml`, what `scribant init`
//! writes, `.env` with the images, and `config/first-org.toml`.
//!
//! Given Docker's socket, it then starts the server and creates the org, and the screen ends
//! with the first Owner's code as a QR code and a link (`first.rs`). Without the socket it
//! stops once the files are written, and says the two commands that do the rest.

use std::io::{BufRead as _, Write as _};
use std::net::{IpAddr, SocketAddr, ToSocketAddrs as _};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, bail, ensure};

use scribant_server::backup;
use scribant_server::secrets::Passphrase;

use crate::docker::Docker;
use crate::first::{self, FirstOrg};
use crate::init::{self, Init, StorageChoice, TlsChoice};

/// The package's Compose file, as this build has it.
pub(crate) const COMPOSE: &str = include_str!("../../../deploy/compose.yaml");

/// The passphrase's words: the 2048 English words of BIP-39, eleven bits each. From
/// trezor/python-mnemonic, under the MIT licence (`install/words.LICENSE`).
const WORDS: &str = include_str!("install/words.txt");

/// How many words a passphrase has: 88 bits, behind the key file's own slow hashing.
const PASSPHRASE_WORDS: usize = 8;

/// What `scribant install` is told.
#[derive(Debug, clap::Args)]
pub(crate) struct Install {
    /// The install directory, mounted from the machine.
    #[arg(long, default_value = "/install")]
    dir: PathBuf,
    /// Docker's socket. With it the installer starts the server itself.
    #[arg(long, default_value = "/var/run/docker.sock", hide = true)]
    socket: PathBuf,
    /// The install directory as the machine names it, when Docker cannot say.
    #[arg(long, env = "SCRIBANT_INSTALL_HOST_DIR", hide = true)]
    host_dir: Option<PathBuf>,
    /// The server's image, when Docker cannot say which this is.
    #[arg(long, env = "SCRIBANT_IMAGE", hide = true)]
    image: Option<String>,
    /// The converter's image, when it is not the server's with its name changed.
    #[arg(long, env = "SCRIBANT_CONVERTER_IMAGE", hide = true)]
    converter_image: Option<String>,
    /// The Compose project's name, when it is not the package's own: for tests, which run
    /// several installs on one machine.
    #[arg(long, env = "SCRIBANT_INSTALL_PROJECT", hide = true)]
    project: Option<String>,
    /// Leave files owned by whoever runs this, for tests.
    #[arg(long, hide = true)]
    keep_owners: bool,
    /// Restore a backup onto this machine, not set up a new server: the newest backup in the
    /// directory's `backups` folder, into a new install written around it.
    #[arg(long)]
    restore: bool,
}

/// Who answers the questions: a person at a terminal, or a test.
pub(crate) trait Console {
    /// Shows a line.
    fn say(&mut self, line: &str);
    /// Shows `prompt` and reads the answer, without its line ending.
    ///
    /// # Errors
    /// If there is no answer to read.
    fn ask(&mut self, prompt: &str) -> anyhow::Result<String>;
}

/// The command an install is upgraded with, written beside `compose.yaml` (decision 0189). It
/// runs `scribant upgrade` from the install's own image, with the directory and Docker's socket.
pub(crate) const UPGRADE: &str = r#"#!/bin/sh
# Upgrades this install: reads the signed feed of releases, takes a backup and checks it,
# fetches the new version and starts it. `./upgrade --help` says more.
set -eu
cd "$(dirname "$0")"
image=$(sed -n 's/^SCRIBANT_IMAGE=//p' .env 2>/dev/null | tail -n 1)
image=${image:-ghcr.io/aaronvegh/scribant-server:latest}
tty=
if [ -t 0 ] && [ -t 1 ]; then tty=--tty; fi
exec docker run --rm --interactive $tty \
    --volume "$PWD:/install" --volume /var/run/docker.sock:/var/run/docker.sock \
    "$image" upgrade "$@"
"#;

/// The terminal the installer was started in.
pub(crate) struct Terminal;

impl Console for Terminal {
    fn say(&mut self, line: &str) {
        println!("{line}");
    }

    fn ask(&mut self, prompt: &str) -> anyhow::Result<String> {
        print!("{prompt}");
        std::io::stdout().flush()?;
        let mut line = String::new();
        let read = std::io::stdin().lock().read_line(&mut line)?;
        ensure!(
            read > 0,
            "there was no answer to read: run the installer with `docker run -it`"
        );
        Ok(line.trim().to_owned())
    }
}

/// What the installer finds out about the machine: which a test stands in for.
pub(crate) trait Machine {
    /// The addresses a name has in DNS.
    fn resolve(&self, name: &str) -> Vec<IpAddr>;
    /// Whether a port of the machine is free, and whether `name` reaches the machine on it.
    /// `None` when that cannot be found out, as without Docker's socket.
    fn port(&self, name: &str, port: u16) -> Option<Port>;
    /// Reads a file the person named, in the install directory.
    ///
    /// # Errors
    /// If it is not there, or is outside the directory.
    fn file(&self, name: &str) -> anyhow::Result<Vec<u8>>;
}

/// What a check of a port found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Port {
    /// It is free, and the name reaches this machine on it.
    Reached,
    /// It is free, but nothing came back through the name.
    NotReached(String),
    /// Something else on the machine has it.
    Taken,
}

/// The answers to the six questions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Answers {
    domain: String,
    tls: TlsChoice,
    contact: Option<String>,
    port: u16,
    http_bind: SocketAddr,
    cert: Option<String>,
    key: Option<String>,
    storage: StorageChoice,
    s3_bucket: Option<String>,
    s3_region: String,
    s3_endpoint: Option<String>,
    s3_access_key_id: Option<String>,
    s3_secret_file: Option<String>,
    org: String,
    owner: String,
    passphrase: String,
    /// Whether an Owner may upgrade the server from Admin (decision 0200).
    upgrades: bool,
    /// For a restore: no org is made, since the backup brings its own.
    restore: bool,
}

impl Answers {
    /// The org address the apps are given.
    fn address(&self) -> String {
        if self.port == 443 {
            self.domain.clone()
        } else {
            format!("{}:{}", self.domain, self.port)
        }
    }

    fn first_org(&self) -> FirstOrg {
        FirstOrg {
            address: self.address(),
            host: self.domain.clone(),
            org: self.org.clone(),
            owner: self.owner.clone(),
        }
    }

    fn init(&self, dir: &Path, keep_owners: bool) -> Init {
        Init {
            dir: dir.to_owned(),
            domain: self.domain.clone(),
            tls: self.tls,
            contact: self.contact.iter().cloned().collect(),
            port: self.port,
            http_bind: self.http_bind,
            cert: self.cert.as_ref().map(PathBuf::from),
            key: self.key.as_ref().map(PathBuf::from),
            storage: self.storage,
            s3_bucket: self.s3_bucket.clone(),
            s3_region: self.s3_region.clone(),
            s3_endpoint: self.s3_endpoint.clone(),
            s3_access_key_id: self.s3_access_key_id.clone(),
            s3_secret_file: self.s3_secret_file.as_ref().map(PathBuf::from),
            restore_passphrase_file: None,
            // The server makes the key, the first time it starts.
            data_dir: PathBuf::new(),
            keep_owners,
            passphrase: Some(self.passphrase.clone()),
        }
    }
}

/// A passphrase of words chosen by the system's randomness, joined with hyphens.
///
/// # Errors
/// If there is no randomness.
fn new_passphrase() -> anyhow::Result<String> {
    let words: Vec<&str> = WORDS.lines().collect();
    ensure!(words.len() == 2048, "the word list is not whole");
    // Forty-eight hex digits: three bytes a word, of which eleven bits are used.
    let random = scribant_server::secrets::random_secret()?;
    let mut chosen = Vec::with_capacity(PASSPHRASE_WORDS);
    for index in 0..PASSPHRASE_WORDS {
        let digits = random
            .get(index * 6..index * 6 + 6)
            .context("too little randomness")?;
        let number = usize::from_str_radix(digits, 16).context("randomness that is not hex")?;
        chosen.push(*words.get(number % 2048).context("the word list is short")?);
    }
    Ok(chosen.join("-"))
}

/// Asks until an answer passes `check`, which says what is wrong with one that does not.
fn ask_until<T>(
    console: &mut dyn Console,
    prompt: &str,
    mut check: impl FnMut(&str) -> Result<T, String>,
) -> anyhow::Result<T> {
    loop {
        let answer = console.ask(prompt)?;
        match check(&answer) {
            Ok(value) => return Ok(value),
            Err(why) => console.say(&format!("   ✗ {why}")),
        }
    }
}

/// One of a question's numbered choices.
fn choice(console: &mut dyn Console, count: u8) -> anyhow::Result<u8> {
    ask_until(console, "   › ", |answer| {
        answer
            .parse::<u8>()
            .ok()
            .filter(|n| (1..=count).contains(n))
            .ok_or_else(|| format!("Type a number from 1 to {count}."))
    })
}

/// An answer that may be left empty for `default`.
fn or_default(
    console: &mut dyn Console,
    prompt: &str,
    default: &str,
    mut check: impl FnMut(&str) -> Result<(), String>,
) -> anyhow::Result<String> {
    ask_until(console, &format!("   {prompt} [{default}] › "), |answer| {
        let answer = if answer.is_empty() { default } else { answer };
        check(answer).map(|()| answer.to_owned())
    })
}

fn not_empty(what: &str) -> impl FnMut(&str) -> Result<String, String> + '_ {
    move |answer| {
        if answer.is_empty() {
            Err(format!("{what} cannot be empty."))
        } else {
            Ok(answer.to_owned())
        }
    }
}

/// The first question: the server's address, which must be a name in DNS.
fn ask_address(console: &mut dyn Console, machine: &dyn Machine) -> anyhow::Result<String> {
    console.say("1. The server's address");
    console
        .say("   The name your team's apps connect to. Its DNS record must point at this machine.");
    let mut unresolved: Option<String> = None;
    loop {
        let typed = console.ask("   › ")?.to_ascii_lowercase();
        // The name again, with no record still, goes on without one: the record may be on
        // its way, or only this machine may not see it.
        let again = unresolved.as_deref() == Some(typed.as_str()) && !typed.is_empty();
        if typed.is_empty() {
            console.say("   ✗ Type the server's name, such as scribant.example.org.");
            continue;
        }
        if typed.contains(':') || typed.contains('/') {
            console.say("   ✗ Only the name: no https:// and no port. The port is asked next.");
            continue;
        }
        if let Some(why) = init::domain_refused(&typed) {
            console.say(&format!("   ✗ {why}"));
            continue;
        }
        let found = machine.resolve(&typed);
        if let Some(first) = found.first() {
            console.say(&format!("   ✓ {typed} is {first} in DNS."));
            return Ok(typed);
        }
        if again {
            console.say(&format!(
                "   ! Going on without a DNS record for {typed}. The apps cannot reach the server until it has one."
            ));
            return Ok(typed);
        }
        console.say(&format!(
            "   ✗ {typed} has no DNS record that this machine can see. Add an A or AAAA record that points at this machine, then type the name again. To go on without one, type the name twice."
        ));
        unresolved = Some(typed);
    }
}

/// Says what a check of the port found. `false` when the port is another's: the question
/// is asked again.
fn port_is_free(console: &mut dyn Console, machine: &dyn Machine, domain: &str, port: u16) -> bool {
    match machine.port(domain, port) {
        None => true,
        Some(Port::Reached) => {
            console.say(&format!(
                "   ✓ Port {port} is free, and {domain} reaches this machine on it."
            ));
            true
        }
        Some(Port::NotReached(why)) => {
            console.say(&format!(
                "   ! Port {port} is free, but {domain} did not reach this machine on it ({why})."
            ));
            console.say(
                "     If the DNS record or a firewall is not ready, the apps cannot connect, and Let's Encrypt gives no certificate, until it is.",
            );
            true
        }
        Some(Port::Taken) => {
            console.say(&format!(
                "   ✗ Port {port} is in use on this machine. If another web server has it, choose 2."
            ));
            false
        }
    }
}

fn a_port(answer: &str) -> Result<(), String> {
    answer
        .parse::<u16>()
        .ok()
        .filter(|p| *p != 0)
        .map(|_| ())
        .ok_or_else(|| "Type a port, from 1 to 65535.".to_owned())
}

/// What the second question settles.
struct Certificate {
    tls: TlsChoice,
    contact: Option<String>,
    port: u16,
    http_bind: SocketAddr,
    cert: Option<String>,
    key: Option<String>,
}

/// The second question: how the server gets its certificate, and the port it listens on.
fn ask_certificate(
    console: &mut dyn Console,
    machine: &dyn Machine,
    domain: &str,
) -> anyhow::Result<Certificate> {
    let everywhere: SocketAddr = SocketAddr::from(([0, 0, 0, 0], 80));
    loop {
        console.say("2. Its certificate");
        console.say("   1) Let's Encrypt, on port 443 (recommended)");
        console.say("   2) Let's Encrypt, behind another web server on this machine");
        console.say("   3) A certificate of your own");
        let picked = choice(console, 3)?;
        let contact = |console: &mut dyn Console| -> anyhow::Result<Option<String>> {
            ask_until(
                console,
                "   An email for Let's Encrypt's warnings › ",
                |answer| {
                    if answer.contains('@') && !answer.contains(char::is_whitespace) {
                        Ok(Some(answer.to_owned()))
                    } else {
                        Err("Type an email address: Let's Encrypt writes to it before a certificate runs out.".to_owned())
                    }
                },
            )
        };
        let certificate = match picked {
            1 => Certificate {
                tls: TlsChoice::TlsAlpn01,
                contact: contact(console)?,
                port: 443,
                http_bind: everywhere,
                cert: None,
                key: None,
            },
            2 => {
                let contact = contact(console)?;
                let port = or_default(console, "The port Scribant listens on", "8443", a_port)?;
                let bind = or_default(
                    console,
                    "Where the other web server sends Let's Encrypt's checks",
                    "127.0.0.1:8081",
                    |answer| {
                        answer.parse::<SocketAddr>().map(|_| ()).map_err(|_| {
                            "Type an address and a port, such as 127.0.0.1:8081.".to_owned()
                        })
                    },
                )?;
                console.say(&format!(
                    "   Have the other web server send http://{domain}/.well-known/acme-challenge/ there. The documentation shows how."
                ));
                Certificate {
                    tls: TlsChoice::Http01,
                    contact,
                    port: port.parse().context("a port")?,
                    http_bind: bind.parse().context("an address")?,
                    cert: None,
                    key: None,
                }
            }
            _ => {
                let (cert, key) = loop {
                    let cert = or_default(
                        console,
                        "The certificate's file, in this directory",
                        "cert.pem",
                        |_| Ok(()),
                    )?;
                    let key = or_default(console, "Its key's file", "key.pem", |_| Ok(()))?;
                    let read = machine
                        .file(&cert)
                        .and_then(|c| Ok((c, machine.file(&key)?)))
                        .and_then(|(c, k)| scribant_server::own_tls::read(&c, &k).map(|_| ()));
                    match read {
                        Ok(()) => break (cert, key),
                        Err(why) => console.say(&format!("   ✗ {why:#}")),
                    }
                };
                let port = or_default(console, "The port Scribant listens on", "443", a_port)?;
                Certificate {
                    tls: TlsChoice::Own,
                    contact: None,
                    port: port.parse().context("a port")?,
                    http_bind: everywhere,
                    cert: Some(cert),
                    key: Some(key),
                }
            }
        };
        if port_is_free(console, machine, domain, certificate.port) {
            return Ok(certificate);
        }
        console.say("");
    }
}

/// What the third question settles.
struct Files {
    storage: StorageChoice,
    bucket: Option<String>,
    region: String,
    endpoint: Option<String>,
    access_key_id: Option<String>,
    secret_file: Option<String>,
}

/// The third question: where file content is kept.
fn ask_files(console: &mut dyn Console, machine: &dyn Machine) -> anyhow::Result<Files> {
    console.say("3. Where files are kept");
    console.say("   1) On this machine, in a Docker volume");
    console.say("   2) In an S3 bucket of your own");
    if choice(console, 2)? == 1 {
        return Ok(Files {
            storage: StorageChoice::Volume,
            bucket: None,
            region: "us-east-1".into(),
            endpoint: None,
            access_key_id: None,
            secret_file: None,
        });
    }
    let bucket = ask_until(
        console,
        "   The bucket, which must exist › ",
        not_empty("The bucket's name"),
    )?;
    let region = or_default(console, "Its region", "us-east-1", |_| Ok(()))?;
    let endpoint = console.ask("   Its service's URL, or nothing for AWS › ")?;
    let access_key_id =
        console.ask("   The access key's id, or nothing if this machine has a role › ")?;
    let secret_file = if access_key_id.is_empty() {
        None
    } else {
        Some(ask_until(
            console,
            "   A file in this directory that holds the secret access key › ",
            |answer| {
                machine
                    .file(answer)
                    .map(|_| answer.to_owned())
                    .map_err(|e| format!("{e:#}"))
            },
        )?)
    };
    Ok(Files {
        storage: StorageChoice::S3,
        bucket: Some(bucket),
        region,
        endpoint: Some(endpoint).filter(|e| !e.is_empty()),
        access_key_id: Some(access_key_id).filter(|i| !i.is_empty()),
        secret_file,
    })
}

/// The fifth question: the passphrase, shown once, and its last word asked back.
fn ask_passphrase(console: &mut dyn Console) -> anyhow::Result<String> {
    let passphrase = new_passphrase()?;
    let last = passphrase.rsplit('-').next().unwrap_or_default().to_owned();
    console.say("6. The master key's passphrase");
    console.say("   Everything the server keeps is sealed with a key that this passphrase opens.");
    console
        .say("   No backup can be restored without it, and nobody, including us, can recover it.");
    console.say("");
    console.say(&format!("      {passphrase}"));
    console.say("");
    console.say("   Store it in a password manager now, apart from your backups.");
    ask_until(
        console,
        "   Type its last word to show you have it › ",
        |answer| {
            if answer.eq_ignore_ascii_case(&last) {
                Ok(())
            } else {
                Err(
                    "That is not its last word. It is the word after the last hyphen, above."
                        .to_owned(),
                )
            }
        },
    )?;
    Ok(passphrase)
}

/// Asks whether the server may be upgraded from Admin.
///
/// # Errors
/// If the answers stop coming.
fn ask_upgrades(console: &mut dyn Console) -> anyhow::Result<bool> {
    console.say("5. Upgrades");
    console.say(
        "   A new version is installed with ./upgrade, on this machine. An Owner can also do it",
    );
    console
        .say("   from Admin, in the app. That runs a small helper here that can control Docker.");
    console.say("   1) On this machine only");
    console.say("   2) From Admin too");
    Ok(choice(console, 2)? == 2)
}

/// Asks the six questions.
///
/// # Errors
/// If the answers stop coming.
pub(crate) fn ask(console: &mut dyn Console, machine: &dyn Machine) -> anyhow::Result<Answers> {
    let domain = ask_address(console, machine)?;
    console.say("");
    let certificate = ask_certificate(console, machine, &domain)?;
    console.say("");
    let files = ask_files(console, machine)?;
    console.say("");
    console.say("4. Your org");
    let org = ask_until(console, "   Its name › ", not_empty("The org's name"))?;
    let owner = ask_until(console, "   Your name › ", not_empty("Your name"))?;
    console.say("");
    let upgrades = ask_upgrades(console)?;
    console.say("");
    let passphrase = ask_passphrase(console)?;
    console.say("");
    Ok(Answers {
        domain,
        tls: certificate.tls,
        contact: certificate.contact,
        port: certificate.port,
        http_bind: certificate.http_bind,
        cert: certificate.cert,
        key: certificate.key,
        storage: files.storage,
        s3_bucket: files.bucket,
        s3_region: files.region,
        s3_endpoint: files.endpoint,
        s3_access_key_id: files.access_key_id,
        s3_secret_file: files.secret_file,
        org,
        owner,
        passphrase,
        upgrades,
        restore: false,
    })
}

/// Asks what a restore needs: where the server is, its certificate, where files are kept, and
/// the passphrase the backup was made under, which `opens` checks against the backup.
///
/// # Errors
/// If the answers stop coming.
pub(crate) fn ask_restore(
    console: &mut dyn Console,
    machine: &dyn Machine,
    opens: &dyn Fn(&str) -> Result<(), String>,
) -> anyhow::Result<Answers> {
    let domain = ask_address(console, machine)?;
    console.say("");
    let certificate = ask_certificate(console, machine, &domain)?;
    console.say("");
    let files = ask_files(console, machine)?;
    console.say("");
    console.say("4. The master key's passphrase");
    console.say("   The one the server was set up with. The backup opens with nothing else.");
    let passphrase = ask_until(console, "   The passphrase › ", |answer| {
        opens(answer).map(|()| answer.to_owned())
    })?;
    console.say("");
    Ok(Answers {
        domain,
        tls: certificate.tls,
        contact: certificate.contact,
        port: certificate.port,
        http_bind: certificate.http_bind,
        cert: certificate.cert,
        key: certificate.key,
        storage: files.storage,
        s3_bucket: files.bucket,
        s3_region: files.region,
        s3_endpoint: files.endpoint,
        s3_access_key_id: files.access_key_id,
        s3_secret_file: files.secret_file,
        org: String::new(),
        owner: String::new(),
        passphrase,
        upgrades: false,
        restore: true,
    })
}

/// Why a directory cannot take a new install, if it cannot.
fn occupied(dir: &Path) -> Option<String> {
    [
        "config/server.toml",
        "secrets",
        "compose.override.yaml",
        ".env",
        "upgrade",
    ]
        .iter()
        .map(|name| dir.join(name))
        .find(|path| path.exists())
        .map(|path| {
            format!(
                "{} is there already: this directory holds an install, and the installer never replaces one. Run it in an empty directory.",
                path.display()
            )
        })
}

/// What the install names in `.env`: the images it runs, and the project's name when it is
/// not the package's own.
fn env_file(image: Option<&str>, converter: Option<&str>, project: Option<&str>) -> String {
    let mut text = String::from(
        "# Written by `scribant install`: the images this install runs (decision 0188).\n",
    );
    for (name, value) in [
        ("COMPOSE_PROJECT_NAME", project),
        ("SCRIBANT_IMAGE", image),
        ("SCRIBANT_CONVERTER_IMAGE", converter),
    ] {
        if let Some(value) = value {
            text.push_str(name);
            text.push('=');
            text.push_str(value);
            text.push('\n');
        }
    }
    text
}

/// The converter's image that goes with a server's: the same, with the converter's name.
fn converter_of(image: &str) -> Option<String> {
    image
        .contains("scribant-server")
        .then(|| image.replace("scribant-server", "scribant-converter"))
}

/// Writes the install into `dir`. Everything is checked before anything is written.
///
/// # Errors
/// If the directory holds an install, or a file cannot be read or written.
pub(crate) fn write(
    dir: &Path,
    answers: &Answers,
    image: Option<&str>,
    converter: Option<&str>,
    project: Option<&str>,
    keep_owners: bool,
) -> anyhow::Result<()> {
    if let Some(why) = occupied(dir) {
        bail!(why);
    }
    let compose = dir.join("compose.yaml");
    init::init(&answers.init(dir, keep_owners))?;
    // A compose.yaml put there by hand, as the documentation used to ask, is left as it is.
    if !compose.exists() {
        init::write_new(&compose, COMPOSE.as_bytes(), 0o644, None)?;
    }
    let env = dir.join(".env");
    let command = dir.join("upgrade");
    // A restore makes no org and no key: the backup brings both.
    if !answers.restore {
        init::write_new(
            &dir.join("config").join(first::FILE),
            answers.first_org().to_toml()?.as_bytes(),
            0o644,
            None,
        )?;
    }
    init::write_new(&command, UPGRADE.as_bytes(), 0o755, None)?;
    let converter = converter
        .map(str::to_owned)
        .or_else(|| image.and_then(converter_of));
    let mut named = env_file(image, converter.as_deref(), project);
    if answers.upgrades {
        named = crate::env_file::with_profile(&named, "upgrades", true);
    }
    init::write_new(&env, named.as_bytes(), 0o644, None)?;
    // These three are the person's own, to read and change: not root's, who wrote them.
    for theirs in [&compose, &env, &command] {
        init::give_to_owner_of(dir, theirs)?;
    }
    Ok(())
}

/// The machine the installer runs on.
struct Host<'a> {
    dir: &'a Path,
    docker: Option<&'a Docker>,
}

impl Machine for Host<'_> {
    fn resolve(&self, name: &str) -> Vec<IpAddr> {
        (name, 443)
            .to_socket_addrs()
            .map(|found| found.map(|a| a.ip()).collect())
            .unwrap_or_default()
    }

    fn port(&self, name: &str, port: u16) -> Option<Port> {
        let docker = self.docker?;
        let image = docker.image.as_deref()?;
        let token = scribant_server::secrets::random_secret().ok()?;
        let container = format!("scribant-install-check-{}", token.get(..12)?);
        // A container of this image holds the port for a moment and says the token to
        // whoever connects: the port is free if Docker can publish it, and the name reaches
        // this machine if the token comes back through it.
        let started = Command::new("docker")
            .args(["run", "--rm", "--detach", "--name", &container])
            .args(["--publish", &format!("{port}:{}", crate::probe::PORT)])
            .args([image, "probe", "--token", &token])
            .output()
            .ok()?;
        if !started.status.success() {
            let why = String::from_utf8_lossy(&started.stderr).to_ascii_lowercase();
            let _ = Command::new("docker")
                .args(["rm", "--force", &container])
                .output();
            return (why.contains("already allocated") || why.contains("address already in use"))
                .then_some(Port::Taken);
        }
        let reached = crate::probe::ask(name, port, &token);
        let _ = Command::new("docker")
            .args(["rm", "--force", &container])
            .output();
        Some(match reached {
            Ok(()) => Port::Reached,
            Err(why) => Port::NotReached(why),
        })
    }

    fn file(&self, name: &str) -> anyhow::Result<Vec<u8>> {
        let path = Path::new(name);
        ensure!(
            path.is_relative()
                && path
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_))),
            "{name} must be a file in this directory, named relative to it"
        );
        std::fs::read(self.dir.join(path)).with_context(|| format!("reading {name}"))
    }
}

/// Runs the installer. See the module's documentation.
///
/// # Errors
/// If the directory holds an install already, the answers stop coming, a file cannot be
/// written, or Docker cannot start the server.
pub(crate) fn run(install: &Install) -> anyhow::Result<()> {
    ensure!(
        install.dir.is_dir(),
        "{} is not there: mount the directory the server is to live in, with `-v \"$PWD:{}\"`",
        install.dir.display(),
        install.dir.display()
    );
    if let Some(why) = occupied(&install.dir) {
        bail!(why);
    }
    let docker = Docker::find(
        &install.dir,
        &install.socket,
        install.host_dir.as_deref(),
        install.image.as_deref(),
    );
    let place = docker.as_ref().map_or_else(
        || "the directory you mounted".to_owned(),
        |d| d.host_dir.display().to_string(),
    );
    let mut console = Terminal;
    console.say("");
    console.say(&format!("Scribant {}", env!("CARGO_PKG_VERSION")));
    let host = Host {
        dir: &install.dir,
        docker: docker.as_ref(),
    };
    if install.restore {
        return restore(install, docker.as_ref(), &place, &mut console, &host);
    }
    console.say(&format!(
        "This sets up a Scribant server in {place}. It asks six questions."
    ));
    console.say("");
    let answers = ask(&mut console, &host)?;

    first::step("Writing the settings");
    let image = docker
        .as_ref()
        .and_then(|d| d.image.clone())
        .or_else(|| install.image.clone());
    write(
        &install.dir,
        &answers,
        image.as_deref(),
        install.converter_image.as_deref(),
        install.project.as_deref(),
        install.keep_owners,
    )?;
    println!("done");

    let Some(docker) = docker else {
        println!();
        println!(
            "The installer was not given Docker's socket, so it stops here. In this directory, start the server, then create {}:",
            answers.org
        );
        println!();
        println!("    docker compose up -d");
        println!("    docker compose run --rm scribant setup --first");
        println!();
        kept(&place);
        return Ok(());
    };
    first::step("Starting the server");
    docker.compose(&install.dir, &["up", "--detach", "--quiet-pull"], false)?;
    println!("done");
    // The org, the certificate and the Owner's code are the server's own to show.
    docker.compose(
        &install.dir,
        &[
            "--progress",
            "quiet",
            "run",
            "--rm",
            "scribant",
            "setup",
            "--first",
        ],
        true,
    )?;
    kept(&place);
    Ok(())
}

/// `install --restore`: a new install written around the newest backup in `backups`, the
/// backup restored into it, and the server started (decision 0190).
fn restore(
    install: &Install,
    docker: Option<&Docker>,
    place: &str,
    console: &mut dyn Console,
    host: &Host<'_>,
) -> anyhow::Result<()> {
    let backups = install.dir.join("backups");
    let Some(name) = backup::newest_in_dir(&backups) else {
        bail!(
            "no complete backup is in {place}/backups. Copy the backup's folder there, the one named scribant-backup- and its time, then run this again."
        );
    };
    console.say(&format!(
        "This restores a Scribant server in {place} from {name}, the newest backup in its backups folder. It asks four questions."
    ));
    console.say(
        "Give the address the server had: its devices look for it there, and nobody joins again.",
    );
    console.say("");
    let opens = |answer: &str| -> Result<(), String> {
        let passphrase =
            Passphrase::new(answer.to_owned()).map_err(|_| "Type the passphrase.".to_owned())?;
        backup::key_opens(&backups, &name, &passphrase)
            .map_err(|_| "The backup does not open with that passphrase.".to_owned())
    };
    let answers = ask_restore(console, host, &opens)?;

    first::step("Writing the settings");
    let image = docker
        .and_then(|d| d.image.clone())
        .or_else(|| install.image.clone());
    write(
        &install.dir,
        &answers,
        image.as_deref(),
        install.converter_image.as_deref(),
        install.project.as_deref(),
        install.keep_owners,
    )?;
    // The backup was copied here by a person, and is read by the server's user.
    if !install.keep_owners {
        give_tree(&backups.join(&name), init::SCRIBANT_UID)?;
    }
    println!("done");

    let Some(docker) = docker else {
        println!();
        println!(
            "The installer was not given Docker's socket, so it stops here. In this directory, restore the backup, then start the server:"
        );
        println!();
        println!("    docker compose run --rm scribant restore --from /backups --name {name}");
        println!("    docker compose up -d");
        println!();
        kept(place);
        return Ok(());
    };
    first::step("Restoring the backup");
    docker.compose(
        &install.dir,
        &[
            "--progress",
            "quiet",
            "run",
            "--rm",
            "--no-TTY",
            "scribant",
            "restore",
            "--from",
            "/backups",
            "--name",
            &name,
        ],
        false,
    )?;
    println!("done");
    first::step("Starting the server");
    docker.compose(&install.dir, &["up", "--detach", "--quiet-pull"], false)?;
    docker.compose(
        &install.dir,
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
    )?;
    println!("done");
    println!();
    println!(
        "The server is restored at {}. Devices enrolled before the backup connect as they were; nobody joins again.",
        answers.address()
    );
    println!(
        "A backup does not hold what was set in config/. If the server had mail with the outside world, turn it on again now, with `init-mail`: https://scribant.app/docs/running/mail/"
    );
    kept(place);
    Ok(())
}

/// Gives `path` and everything in it to `uid`.
fn give_tree(path: &Path, uid: u32) -> anyhow::Result<()> {
    init::set_owner(path, Some(uid))?;
    if path.is_dir() && !path.is_symlink() {
        for entry in
            std::fs::read_dir(path).with_context(|| format!("reading {}", path.display()))?
        {
            give_tree(&entry?.path(), uid)?;
        }
    }
    Ok(())
}

fn kept(place: &str) {
    println!(
        "Your settings and secrets are in {place}. Keep the directory: upgrades and backups use it."
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

    use std::collections::{HashMap, VecDeque};

    use super::*;

    /// Answers given in turn, and everything that was shown.
    struct Script {
        answers: VecDeque<String>,
        shown: Vec<String>,
    }

    impl Script {
        fn of(answers: &[&str]) -> Self {
            Self {
                answers: answers.iter().map(|a| (*a).to_owned()).collect(),
                shown: Vec::new(),
            }
        }

        fn text(&self) -> String {
            self.shown.join("\n")
        }
    }

    impl Console for Script {
        fn say(&mut self, line: &str) {
            self.shown.push(line.to_owned());
        }

        fn ask(&mut self, prompt: &str) -> anyhow::Result<String> {
            let mut answer = self
                .answers
                .pop_front()
                .with_context(|| format!("no answer left for {prompt:?}\n{}", self.text()))?;
            // The passphrase's last word, which only the screen knows.
            if answer == "<last word>" {
                answer = self
                    .shown
                    .iter()
                    .rev()
                    .find(|line| line.starts_with("      ") && line.contains('-'))
                    .and_then(|line| line.trim().rsplit('-').next())
                    .unwrap()
                    .to_owned();
            }
            self.shown.push(format!("{prompt}{answer}"));
            Ok(answer)
        }
    }

    /// A machine as a test says it is.
    #[derive(Default)]
    struct Pretend {
        names: HashMap<String, IpAddr>,
        ports: HashMap<u16, Port>,
        files: HashMap<String, Vec<u8>>,
    }

    impl Machine for Pretend {
        fn resolve(&self, name: &str) -> Vec<IpAddr> {
            self.names.get(name).copied().into_iter().collect()
        }

        fn port(&self, _name: &str, port: u16) -> Option<Port> {
            self.ports.get(&port).cloned()
        }

        fn file(&self, name: &str) -> anyhow::Result<Vec<u8>> {
            self.files
                .get(name)
                .cloned()
                .with_context(|| format!("reading {name}"))
        }
    }

    fn northwind() -> Pretend {
        let mut machine = Pretend::default();
        machine.names.insert(
            "scribant.northwind.example".into(),
            "203.0.113.24".parse().unwrap(),
        );
        machine.ports.insert(443, Port::Reached);
        machine
    }

    #[test]
    fn the_six_questions_as_drawn() {
        let mut script = Script::of(&[
            "scribant.northwind.example",
            "1",
            "ops@northwind.example",
            "1",
            "Northwind",
            "Sam Ortiz",
            "1",
            "<last word>",
        ]);
        let answers = ask(&mut script, &northwind()).unwrap();
        assert_eq!(answers.domain, "scribant.northwind.example");
        assert_eq!(answers.address(), "scribant.northwind.example");
        assert_eq!(answers.tls, TlsChoice::TlsAlpn01);
        assert_eq!(answers.contact.as_deref(), Some("ops@northwind.example"));
        assert_eq!(answers.storage, StorageChoice::Volume);
        assert_eq!(
            (answers.org.as_str(), answers.owner.as_str()),
            ("Northwind", "Sam Ortiz")
        );
        assert_eq!(answers.passphrase.split('-').count(), PASSPHRASE_WORDS);
        let shown = script.text();
        for line in [
            "1. The server's address",
            "   ✓ scribant.northwind.example is 203.0.113.24 in DNS.",
            "2. Its certificate",
            "   ✓ Port 443 is free, and scribant.northwind.example reaches this machine on it.",
            "3. Where files are kept",
            "4. Your org",
            "5. Upgrades",
            "6. The master key's passphrase",
            "   Store it in a password manager now, apart from your backups.",
        ] {
            assert!(shown.contains(line), "{line:?} in:\n{shown}");
        }
        assert!(
            shown.contains(&format!("      {}", answers.passphrase)),
            "{shown}"
        );
    }

    #[test]
    fn answers_that_will_not_do_are_asked_again() {
        let mut machine = northwind();
        machine.ports.insert(443, Port::Taken);
        machine
            .ports
            .insert(8443, Port::NotReached("timed out".into()));
        let mut script = Script::of(&[
            // The address: empty, a URL, not a name, a name with no record twice over.
            "",
            "https://scribant.northwind.example",
            "not a name",
            "new.northwind.example",
            "SCRIBANT.northwind.example",
            // The certificate: not a choice, then 443, which is another's; then behind it.
            "7",
            "1",
            "not an address",
            "ops@northwind.example",
            "2",
            "ops@northwind.example",
            "",
            "",
            // Files.
            "1",
            // The org: no name, then one.
            "",
            "Northwind",
            "Sam Ortiz",
            "1",
            "wrong",
            "<last word>",
        ]);
        let answers = ask(&mut script, &machine).unwrap();
        let shown = script.text();
        assert_eq!(answers.domain, "scribant.northwind.example", "{shown}");
        assert_eq!(answers.tls, TlsChoice::Http01);
        assert_eq!(
            (answers.port, answers.http_bind.to_string().as_str()),
            (8443, "127.0.0.1:8081")
        );
        assert_eq!(answers.address(), "scribant.northwind.example:8443");
        for line in [
            "✗ Type the server's name",
            "✗ Only the name",
            "✗ new.northwind.example has no DNS record",
            "✗ Type a number from 1 to 3.",
            "✗ Type an email address",
            "✗ Port 443 is in use on this machine",
            "! Port 8443 is free, but scribant.northwind.example did not reach this machine on it (timed out).",
            "✗ The org's name cannot be empty.",
            "✗ That is not its last word.",
        ] {
            assert!(shown.contains(line), "{line:?} in:\n{shown}");
        }
    }

    #[test]
    fn a_name_typed_twice_goes_on_without_its_record() {
        let mut script = Script::of(&[
            "soon.northwind.example",
            "soon.northwind.example",
            "1",
            "ops@northwind.example",
            "1",
            "Northwind",
            "Sam",
            "1",
            "<last word>",
        ]);
        let answers = ask(&mut script, &Pretend::default()).unwrap();
        assert_eq!(answers.domain, "soon.northwind.example");
        assert!(script.text().contains("! Going on without a DNS record"));
    }

    #[test]
    fn a_certificate_of_ones_own_is_checked_and_a_bucket_asked_about() {
        let fixtures =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../scribant-server/testdata/own-tls");
        let mut machine = northwind();
        for (name, file) in [
            ("cert.pem", "named.pem"),
            ("key.pem", "named.key"),
            ("bad.pem", "spelled-out.key"),
        ] {
            machine
                .files
                .insert(name.into(), std::fs::read(fixtures.join(file)).unwrap());
        }
        machine
            .files
            .insert("s3-secret".into(), b"secret\n".to_vec());
        let mut script = Script::of(&[
            "scribant.northwind.example",
            "3",
            // A key that will not do, then the pair by their default names.
            "",
            "bad.pem",
            "",
            "",
            "8443",
            "2",
            "",
            "northwind-files",
            "",
            "https://s3.example.net",
            "AKIA123",
            "missing",
            "s3-secret",
            "Northwind",
            "Sam",
            "1",
            "<last word>",
        ]);
        let answers = ask(&mut script, &machine).unwrap();
        let shown = script.text();
        assert_eq!(answers.tls, TlsChoice::Own, "{shown}");
        assert_eq!(
            (
                answers.cert.as_deref(),
                answers.key.as_deref(),
                answers.port
            ),
            (Some("cert.pem"), Some("key.pem"), 8443)
        );
        assert_eq!(answers.storage, StorageChoice::S3);
        assert_eq!(answers.s3_bucket.as_deref(), Some("northwind-files"));
        assert_eq!(answers.s3_region, "us-east-1");
        assert_eq!(
            answers.s3_endpoint.as_deref(),
            Some("https://s3.example.net")
        );
        assert_eq!(answers.s3_secret_file.as_deref(), Some("s3-secret"));
        assert!(
            shown.contains("✗ The bucket's name cannot be empty."),
            "{shown}"
        );
        assert!(shown.contains("✗ reading missing"), "{shown}");
    }

    #[test]
    fn a_passphrase_is_eight_of_the_words_and_never_the_same() {
        let words: Vec<&str> = WORDS.lines().collect();
        assert_eq!(words.len(), 2048);
        let (a, b) = (new_passphrase().unwrap(), new_passphrase().unwrap());
        assert_ne!(a, b);
        for word in a.split('-') {
            assert!(words.contains(&word), "{word}");
        }
        assert_eq!(a.split('-').count(), PASSPHRASE_WORDS);
        scribant_server::secrets::Passphrase::new(a).unwrap();
    }

    #[test]
    fn a_restore_asks_for_the_passphrase_the_backup_opens_with_and_makes_no_org() {
        let dir = tempfile::tempdir().unwrap();
        // The folder a person copied the backup into is there before the installer runs.
        std::fs::create_dir_all(
            dir.path()
                .join("backups/scribant-backup-20261224T030000.000Z"),
        )
        .unwrap();
        let mut script = Script::of(&[
            "scribant.northwind.example",
            "1",
            "ops@northwind.example",
            "1",
            "not-the-passphrase",
            "the-one-it-was-set-up-with",
        ]);
        let opens = |answer: &str| {
            if answer == "the-one-it-was-set-up-with" {
                Ok(())
            } else {
                Err("The backup does not open with that passphrase.".to_owned())
            }
        };
        let answers = ask_restore(&mut script, &northwind(), &opens).unwrap();
        assert!(answers.restore);
        assert_eq!(answers.passphrase, "the-one-it-was-set-up-with");
        let shown = script.text();
        for line in [
            "1. The server's address",
            "2. Its certificate",
            "3. Where files are kept",
            "4. The master key's passphrase",
            "The backup does not open with that passphrase.",
        ] {
            assert!(shown.contains(line), "{line:?} in:\n{shown}");
        }
        assert!(!shown.contains("Your org"), "{shown}");

        write(dir.path(), &answers, None, None, None, true).unwrap();
        let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();
        assert_eq!(
            read("secrets/master_key_passphrase").trim_end(),
            "the-one-it-was-set-up-with"
        );
        assert_eq!(read("compose.yaml"), COMPOSE);
        // No org is to be made, and no key: the backup brings both.
        assert!(!dir.path().join("config/first-org.toml").exists());
        assert!(
            dir.path()
                .join("backups/scribant-backup-20261224T030000.000Z")
                .is_dir()
        );
    }

    #[test]
    fn the_install_is_written_whole_and_only_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut script = Script::of(&[
            "scribant.northwind.example",
            "1",
            "ops@northwind.example",
            "1",
            "Northwind",
            "Sam Ortiz",
            "1",
            "<last word>",
        ]);
        let answers = ask(&mut script, &northwind()).unwrap();
        write(
            dir.path(),
            &answers,
            Some("ghcr.io/aaronvegh/scribant-server:0.5"),
            None,
            None,
            true,
        )
        .unwrap();
        let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();
        assert_eq!(read("compose.yaml"), COMPOSE);
        assert_eq!(read("upgrade"), UPGRADE);
        assert_eq!(
            std::os::unix::fs::PermissionsExt::mode(
                &std::fs::metadata(dir.path().join("upgrade"))
                    .unwrap()
                    .permissions()
            ) & 0o777,
            0o755
        );
        assert_eq!(
            read(".env"),
            "# Written by `scribant install`: the images this install runs (decision 0188).\n\
             SCRIBANT_IMAGE=ghcr.io/aaronvegh/scribant-server:0.5\n\
             SCRIBANT_CONVERTER_IMAGE=ghcr.io/aaronvegh/scribant-converter:0.5\n"
        );
        assert_eq!(
            read("secrets/master_key_passphrase").trim_end(),
            answers.passphrase
        );
        assert!(read("compose.override.yaml").contains("\"443:8443\""));
        let config = scribant_server::Config::load(&dir.path().join("config/server.toml")).unwrap();
        assert!(matches!(config.tls, scribant_server::Tls::Acme(_)));
        let first: FirstOrg = toml::from_str(&read("config/first-org.toml")).unwrap();
        assert_eq!(first, answers.first_org());
        assert_eq!(first.address, "scribant.northwind.example");
        // No master key is made here: the server makes it, the first time it starts.
        assert!(!dir.path().join("master.key").exists());

        let again = write(dir.path(), &answers, None, None, None, true).unwrap_err();
        assert!(format!("{again:#}").contains("never replaces"), "{again:#}");
    }

    #[test]
    fn a_project_of_its_own_is_named_in_the_env_file() {
        assert_eq!(
            env_file(
                Some("scribant-server:ci"),
                Some("scribant-converter:ci"),
                Some("scribant-test")
            ),
            "# Written by `scribant install`: the images this install runs (decision 0188).\n\
             COMPOSE_PROJECT_NAME=scribant-test\nSCRIBANT_IMAGE=scribant-server:ci\nSCRIBANT_CONVERTER_IMAGE=scribant-converter:ci\n"
        );
        assert_eq!(converter_of("example.com/other:1"), None);
    }
}
