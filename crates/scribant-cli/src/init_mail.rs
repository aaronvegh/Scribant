//! `scribant init-mail`: turns on mail with the outside world in a Compose install (spec 6.8,
//! 6.9, decision 0101).
//!
//! It runs once, as root, in the image's `setup` service, after `init`, on a new install or one
//! that has run for a while. It adds:
//!
//! - `[smtp]`, `[mail]` and `[mail.relay]` to `config/server.toml`: the gateway listening on
//!   port 2525 in the container, its name, ClamAV, and the relay mail goes out through;
//! - `secrets/mail_relay_password`, readable only by the server;
//! - `compose.mail.yaml`: the host's port 25 to the gateway, and the relay's password as a
//!   secret;
//! - to `.env`, `COMPOSE_FILE`, so that Compose reads `compose.mail.yaml` too, and
//!   `COMPOSE_PROFILES=mail`, so that ClamAV runs.
//!
//! It never replaces anything, and checks everything before it writes.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, bail, ensure};
use scribant_server::Config;
use scribant_server::config::Tls;

use crate::init::{SCRIBANT_UID, write_new};

/// Where the gateway listens in the container: above 1024, as the server's other ports are.
const SMTP_LISTEN: &str = "0.0.0.0:2525";
/// The relay's password, as the server sees it.
const RELAY_PASSWORD: &str = "/run/secrets/mail_relay_password";
/// ClamAV in the Compose package's `mail` profile.
const CLAMAV: &str = "tcp:clamav:3310";

/// How the relay's TLS starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum RelayTlsChoice {
    /// `STARTTLS`, on port 587.
    Starttls,
    /// TLS from the first byte, on port 465.
    Implicit,
}

/// What `scribant init-mail` is told.
#[derive(Debug, clap::Args)]
pub(crate) struct InitMail {
    /// The install directory, where compose.yaml is.
    #[arg(long, default_value = "/install")]
    pub(crate) dir: PathBuf,
    /// The name the gateway greets with, which MX records point at, and which the server's
    /// certificate must name: the org's address by default.
    #[arg(long)]
    pub(crate) hostname: Option<String>,
    /// The host port mail comes in on. Other servers send only to port 25.
    #[arg(long, default_value_t = 25)]
    pub(crate) port: u16,
    /// The relay mail goes out through, such as smtp.mailgun.org. Without it, mail goes
    /// straight to each recipient's servers, from this host's port 25.
    #[arg(long)]
    pub(crate) relay_host: Option<String>,
    /// The relay's port.
    #[arg(long, default_value_t = 587)]
    pub(crate) relay_port: u16,
    /// How the relay's TLS starts.
    #[arg(long, value_enum, default_value_t = RelayTlsChoice::Starttls)]
    pub(crate) relay_tls: RelayTlsChoice,
    /// The name to sign in to the relay with.
    #[arg(long)]
    pub(crate) relay_username: Option<String>,
    /// A file in the install directory holding the relay's password. Delete it afterwards: the
    /// password is kept in secrets/.
    #[arg(long)]
    pub(crate) relay_password_file: Option<PathBuf>,
    /// A sender each domain's SPF record names with `include:`, such as mailgun.org for
    /// Mailgun. Give it once for each.
    #[arg(long)]
    pub(crate) spf_include: Vec<String>,
    /// Leave mail coming in unscanned, without ClamAV, for tests.
    #[arg(long, hide = true)]
    pub(crate) no_clamav: bool,
    /// Leave files owned by whoever runs this, for tests.
    #[arg(long, hide = true)]
    pub(crate) keep_owners: bool,
}

/// What `init-mail` made, for its report.
#[derive(Debug)]
pub(crate) struct MadeMail {
    /// The name the gateway greets with.
    pub(crate) hostname: String,
    /// Whether ClamAV runs.
    pub(crate) clamav: bool,
}

fn quoted(text: &str) -> String {
    toml::Value::String(text.to_owned()).to_string()
}

/// Everything `init-mail` writes, made and checked before any of it is.
struct Plan {
    settings: String,
    password: Option<String>,
    compose: String,
    env: String,
    hostname: String,
}

/// The sections added to the server's settings.
fn sections(choices: &InitMail, hostname: &str) -> anyhow::Result<String> {
    let mut text = String::from("\n# Added by `scribant init-mail` (decision 0101).\n[smtp]\n");
    writeln!(
        text,
        "listen = \"{SMTP_LISTEN}\"\nhostname = {}",
        quoted(hostname)
    )?;
    if !choices.no_clamav {
        writeln!(text, "clamav = \"{CLAMAV}\"")?;
    }
    text.push_str("\n[mail]\n");
    if !choices.spf_include.is_empty() {
        let quoted: Vec<String> = choices.spf_include.iter().map(|i| quoted(i)).collect();
        writeln!(text, "spf_include = [{}]", quoted.join(", "))?;
    }
    match (
        &choices.relay_host,
        &choices.relay_username,
        &choices.relay_password_file,
    ) {
        (Some(host), username, password) => {
            ensure!(
                username.is_some() == password.is_some(),
                "give --relay-username and --relay-password-file together"
            );
            write!(
                text,
                "\n[mail.relay]\nhost = {}\nport = {}\ntls = \"{}\"\n",
                quoted(host),
                choices.relay_port,
                match choices.relay_tls {
                    RelayTlsChoice::Starttls => "starttls",
                    RelayTlsChoice::Implicit => "implicit",
                }
            )?;
            if let Some(username) = username {
                writeln!(
                    text,
                    "username = {}\npassword_file = \"{RELAY_PASSWORD}\"",
                    quoted(username)
                )?;
            }
        }
        (None, None, None) => {}
        (None, _, _) => bail!("--relay-username and --relay-password-file are for --relay-host"),
    }
    Ok(text)
}

/// The Compose file that opens port 25 and hands the server the relay's password.
fn compose_yaml(choices: &InitMail, password: bool) -> String {
    let mut text = format!(
        "# Written by `scribant init-mail`: mail with the outside world (decision 0101).\n\
         services:\n  scribant:\n    ports:\n      - \"{}:2525\"\n",
        choices.port
    );
    if password {
        text.push_str(
            "    secrets:\n      - mail_relay_password\n\
             secrets:\n  mail_relay_password:\n    file: ./secrets/mail_relay_password\n",
        );
    }
    text
}

/// `.env` with the Compose files and profile added, refusing if it names either already.
fn env_with(existing: &str, clamav: bool) -> anyhow::Result<String> {
    for line in existing.lines() {
        let name = line.split('=').next().unwrap_or("").trim();
        ensure!(
            name != "COMPOSE_FILE" && name != "COMPOSE_PROFILES",
            ".env sets {name} already: add compose.mail.yaml to COMPOSE_FILE and `mail` to COMPOSE_PROFILES by hand"
        );
    }
    let mut text = existing.to_owned();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str("# Added by `scribant init-mail` (decision 0101).\n");
    text.push_str("COMPOSE_FILE=compose.yaml:compose.override.yaml:compose.mail.yaml\n");
    if clamav {
        text.push_str("COMPOSE_PROFILES=mail\n");
    }
    Ok(text)
}

/// Reads a file the operator named in the install directory.
pub(crate) fn read_given(dir: &Path, path: &Path) -> anyhow::Result<String> {
    ensure!(
        path.is_relative()
            && path
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_))),
        "{} must be a file in the install directory, named relative to it",
        path.display()
    );
    let text = std::fs::read_to_string(dir.join(path))
        .with_context(|| format!("reading {}", path.display()))?;
    let text = text
        .strip_suffix("\r\n")
        .or_else(|| text.strip_suffix('\n'))
        .unwrap_or(&text);
    ensure!(!text.is_empty(), "{} is empty", path.display());
    Ok(text.to_owned())
}

/// The one name the install's own certificate gives this host.
fn own_name(dir: &Path) -> anyhow::Result<String> {
    let file = dir.join("config/tls/cert.pem");
    let names = std::fs::read(&file)
        .map_err(anyhow::Error::from)
        .and_then(|pem| scribant_server::own_tls::names(&pem))
        .unwrap_or_default();
    match names.as_slice() {
        [name] => Ok(name.clone()),
        [] => bail!(
            "the certificate gives this host no name of its own: give the server's address, as `--hostname scribant.example.org`"
        ),
        several => bail!(
            "the certificate gives this host several names, {}: say which other mail servers know it by, as `--hostname {}`",
            several.join(", "),
            several[0]
        ),
    }
}

fn plan(choices: &InitMail) -> anyhow::Result<Plan> {
    let settings_file = choices.dir.join("config/server.toml");
    let settings = std::fs::read_to_string(&settings_file)
        .with_context(|| format!("reading {}: run `init` first", settings_file.display()))?;
    let config = Config::parse(&settings, Vec::<(String, String)>::new())
        .map_err(|e| anyhow::anyhow!("config/server.toml is not valid: {e}"))?;
    ensure!(
        config.smtp.is_none() && config.mail == scribant_server::config::MailConfig::default(),
        "config/server.toml has mail settings already, and init-mail never replaces them"
    );
    // ClamAV came to the package's compose.yaml with the gateway, and upgrading the image does
    // not bring it: an install from before has to copy the new file over first.
    if !choices.no_clamav {
        let compose_file = choices.dir.join("compose.yaml");
        let compose = std::fs::read_to_string(&compose_file)
            .with_context(|| format!("reading {}", compose_file.display()))?;
        ensure!(
            compose.lines().any(|line| line.trim_end() == "  clamav:"),
            "compose.yaml has no clamav service: it is from before mail. Copy the release's compose.yaml over it first (see Upgrade in the README)"
        );
    }
    for taken in [
        choices.dir.join("compose.mail.yaml"),
        choices.dir.join("secrets/mail_relay_password"),
    ] {
        ensure!(
            !taken.exists(),
            "{} exists, and init-mail never replaces it",
            taken.display()
        );
    }
    // The org's address, which the certificate names, unless another is given.
    let hostname = match (&choices.hostname, &config.tls) {
        (Some(name), _) => name.to_ascii_lowercase(),
        (None, Tls::Acme(acme)) => acme
            .domains
            .first()
            .cloned()
            .context("[tls] names no domain: give --hostname")?,
        (None, _) => own_name(&choices.dir)?,
    };
    let password = match &choices.relay_password_file {
        Some(file) => Some(read_given(&choices.dir, file)?),
        None => None,
    };
    let mut settings = settings;
    if !settings.ends_with('\n') {
        settings.push('\n');
    }
    settings.push_str(&sections(choices, &hostname)?);
    // The server's own parser has the last word.
    Config::parse(&settings, Vec::<(String, String)>::new())
        .map_err(|e| anyhow::anyhow!("the settings would not be valid: {e}"))?;
    let env_file = choices.dir.join(".env");
    let env = match std::fs::read_to_string(&env_file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e).with_context(|| format!("reading {}", env_file.display())),
    };
    Ok(Plan {
        compose: compose_yaml(choices, password.is_some()),
        env: env_with(&env, !choices.no_clamav)?,
        settings,
        password,
        hostname,
    })
}

/// Replaces `path`'s content with `bytes`, keeping its mode and owner: written beside it, then
/// renamed over it, so that it is never half written.
pub(crate) fn replace(
    path: &Path,
    bytes: &[u8],
    mode: u32,
    owner: Option<u32>,
) -> anyhow::Result<()> {
    let next = path.with_extension("init-mail");
    if next.exists() {
        std::fs::remove_file(&next).with_context(|| format!("removing {}", next.display()))?;
    }
    write_new(&next, bytes, mode, owner)?;
    std::fs::rename(&next, path).with_context(|| format!("writing {}", path.display()))
}

/// Writes the mail settings. See the module's documentation.
///
/// # Errors
/// If the install has no settings or has mail settings already, the choices do not fit
/// together, or a file cannot be read or written. Every check is made before anything is
/// written.
pub(crate) fn init_mail(choices: &InitMail) -> anyhow::Result<MadeMail> {
    let plan = plan(choices)?;
    let scribant = (!choices.keep_owners).then_some(SCRIBANT_UID);
    if let Some(password) = &plan.password {
        write_new(
            &choices.dir.join("secrets/mail_relay_password"),
            format!("{password}\n").as_bytes(),
            0o600,
            scribant,
        )?;
    }
    write_new(
        &choices.dir.join("compose.mail.yaml"),
        plan.compose.as_bytes(),
        0o644,
        None,
    )?;
    replace(
        &choices.dir.join("config/server.toml"),
        plan.settings.as_bytes(),
        0o640,
        scribant,
    )?;
    replace(&choices.dir.join(".env"), plan.env.as_bytes(), 0o644, None)?;
    Ok(MadeMail {
        hostname: plan.hostname,
        clamav: !choices.no_clamav,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

    use super::*;
    use crate::init::{Init, StorageChoice, TlsChoice, init};

    /// The package's compose.yaml, as an install has it.
    const COMPOSE: &str = include_str!("../../../deploy/compose.yaml");

    pub(crate) fn installed(dir: &Path) {
        std::fs::write(dir.join("compose.yaml"), COMPOSE).unwrap();
        init(&Init {
            dir: dir.to_owned(),
            domain: "scribant.example.org".into(),
            tls: TlsChoice::Http01,
            contact: Vec::new(),
            port: 8443,
            http_bind: "127.0.0.1:8081".parse().unwrap(),
            cert: None,
            key: None,
            storage: StorageChoice::Volume,
            s3_bucket: None,
            s3_region: "us-east-1".into(),
            s3_endpoint: None,
            s3_access_key_id: None,
            s3_secret_file: None,
            restore_passphrase_file: None,
            data_dir: dir.join("data"),
            keep_owners: true,
            passphrase: None,
        })
        .unwrap();
    }

    pub(crate) fn choices(dir: &Path) -> InitMail {
        InitMail {
            dir: dir.to_owned(),
            hostname: None,
            port: 25,
            relay_host: Some("smtp.mailgun.org".into()),
            relay_port: 587,
            relay_tls: RelayTlsChoice::Starttls,
            relay_username: Some("postmaster@scribant.example.org".into()),
            relay_password_file: Some("relay-password.txt".into()),
            spf_include: vec!["mailgun.org".into()],
            no_clamav: false,
            keep_owners: true,
        }
    }

    pub(crate) fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn mail_is_turned_on_once_with_the_relays_password_kept_secret() {
        let dir = tempfile::tempdir().unwrap();
        installed(dir.path());
        std::fs::write(dir.path().join(".env"), "SCRIBANT_IMAGE=ghcr.io/x/y:sha-1").unwrap();
        std::fs::write(dir.path().join("relay-password.txt"), "s3cret\n").unwrap();
        let made = init_mail(&choices(dir.path())).unwrap();
        assert_eq!(made.hostname, "scribant.example.org");

        let config = Config::load(&dir.path().join("config/server.toml")).unwrap();
        let smtp = config.smtp.unwrap();
        assert_eq!(smtp.listen, SMTP_LISTEN.parse().unwrap());
        assert_eq!(smtp.hostname, "scribant.example.org");
        assert_eq!(smtp.clamav.as_deref(), Some(CLAMAV));
        assert_eq!(config.mail.spf_include, ["mailgun.org"]);
        let relay = config.mail.relay.unwrap();
        assert_eq!((relay.host.as_str(), relay.port), ("smtp.mailgun.org", 587));
        assert_eq!(relay.password_file, Some(PathBuf::from(RELAY_PASSWORD)));
        // What init wrote is kept.
        assert_eq!(config.listen, "0.0.0.0:8443".parse().unwrap());
        assert_eq!(mode(&dir.path().join("config/server.toml")), 0o640);

        let secret = dir.path().join("secrets/mail_relay_password");
        assert_eq!(std::fs::read_to_string(&secret).unwrap(), "s3cret\n");
        assert_eq!(mode(&secret), 0o600);
        let compose = std::fs::read_to_string(dir.path().join("compose.mail.yaml")).unwrap();
        assert!(compose.contains("\"25:2525\""), "{compose}");
        assert!(
            compose.contains("file: ./secrets/mail_relay_password"),
            "{compose}"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join(".env")).unwrap(),
            "SCRIBANT_IMAGE=ghcr.io/x/y:sha-1\n# Added by `scribant init-mail` (decision 0101).\n\
             COMPOSE_FILE=compose.yaml:compose.override.yaml:compose.mail.yaml\nCOMPOSE_PROFILES=mail\n"
        );

        // A second time is refused, and nothing is changed.
        let before = std::fs::read_to_string(dir.path().join("config/server.toml")).unwrap();
        let again = init_mail(&choices(dir.path())).unwrap_err().to_string();
        assert!(again.contains("mail settings already"), "{again}");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("config/server.toml")).unwrap(),
            before
        );
    }

    #[test]
    fn an_own_certificate_names_the_host_unless_it_gives_several() {
        let named = |of: &[&str]| {
            let dir = tempfile::tempdir().unwrap();
            installed(dir.path());
            std::fs::write(dir.path().join("relay-password.txt"), "s3cret\n").unwrap();
            let file = dir.path().join("config/server.toml");
            let mut settings: toml::Table =
                std::fs::read_to_string(&file).unwrap().parse().unwrap();
            settings["tls"] = toml::toml! {
                mode = "builtin"
                cert = "/etc/scribant/tls/cert.pem"
                key = "/etc/scribant/tls/key.pem"
            }
            .into();
            std::fs::write(&file, settings.to_string()).unwrap();
            let of: Vec<String> = of.iter().map(|&name| name.to_owned()).collect();
            let cert = rcgen::generate_simple_self_signed(of).unwrap().cert;
            std::fs::create_dir_all(dir.path().join("config/tls")).unwrap();
            std::fs::write(dir.path().join("config/tls/cert.pem"), cert.pem()).unwrap();
            init_mail(&choices(dir.path()))
                .map(|made| made.hostname)
                .map_err(|e| e.to_string())
        };
        assert_eq!(named(&["mx.example.org"]).unwrap(), "mx.example.org");
        let several = named(&["mx.example.org", "other.example.org"]).unwrap_err();
        assert!(several.contains("--hostname mx.example.org"), "{several}");
        let wildcard = named(&["*.example.org"]).unwrap_err();
        assert!(
            wildcard.contains("--hostname scribant.example.org"),
            "{wildcard}"
        );
    }

    #[test]
    fn choices_that_do_not_fit_are_refused_before_anything_is_written() {
        let dir = tempfile::tempdir().unwrap();
        installed(dir.path());
        let before = std::fs::read_to_string(dir.path().join("config/server.toml")).unwrap();

        // The password's file is missing.
        let missing = init_mail(&choices(dir.path())).unwrap_err().to_string();
        assert!(missing.contains("relay-password.txt"), "{missing}");
        // A user name without a password.
        let mut half = choices(dir.path());
        half.relay_password_file = None;
        let half = init_mail(&half).unwrap_err().to_string();
        assert!(half.contains("together"), "{half}");
        // A password outside the install directory.
        let mut outside = choices(dir.path());
        outside.relay_password_file = Some("/etc/passwd".into());
        assert!(
            init_mail(&outside)
                .unwrap_err()
                .to_string()
                .contains("install directory")
        );
        // Compose's settings already set by the operator.
        std::fs::write(dir.path().join(".env"), "COMPOSE_PROFILES=other\n").unwrap();
        std::fs::write(dir.path().join("relay-password.txt"), "s3cret").unwrap();
        let env = init_mail(&choices(dir.path())).unwrap_err().to_string();
        assert!(env.contains("COMPOSE_PROFILES"), "{env}");
        // An install whose compose.yaml is from before ClamAV.
        std::fs::write(dir.path().join(".env"), "").unwrap();
        let old: String = COMPOSE
            .lines()
            .take_while(|l| !l.contains("Scans mail coming in"))
            .flat_map(|l| [l, "\n"])
            .collect();
        std::fs::write(dir.path().join("compose.yaml"), old).unwrap();
        let old = init_mail(&choices(dir.path())).unwrap_err().to_string();
        assert!(old.contains("no clamav service"), "{old}");

        assert_eq!(
            std::fs::read_to_string(dir.path().join("config/server.toml")).unwrap(),
            before
        );
        assert!(!dir.path().join("compose.mail.yaml").exists());
        assert!(!dir.path().join("secrets/mail_relay_password").exists());
    }

    #[test]
    fn without_a_relay_or_clamav_mail_goes_out_directly_unscanned() {
        let dir = tempfile::tempdir().unwrap();
        installed(dir.path());
        let made = init_mail(&InitMail {
            hostname: Some("MX.Example.org".into()),
            port: 2525,
            relay_host: None,
            relay_username: None,
            relay_password_file: None,
            spf_include: Vec::new(),
            no_clamav: true,
            ..choices(dir.path())
        })
        .unwrap();
        assert_eq!(made.hostname, "mx.example.org");
        assert!(!made.clamav);
        let config = Config::load(&dir.path().join("config/server.toml")).unwrap();
        assert_eq!(config.smtp.unwrap().clamav, None);
        assert_eq!(config.mail.relay, None);
        let compose = std::fs::read_to_string(dir.path().join("compose.mail.yaml")).unwrap();
        assert!(
            compose.contains("\"2525:2525\"") && !compose.contains("secrets"),
            "{compose}"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join(".env")).unwrap(),
            "# Added by `scribant init-mail` (decision 0101).\nCOMPOSE_FILE=compose.yaml:compose.override.yaml:compose.mail.yaml\n"
        );
    }
}
