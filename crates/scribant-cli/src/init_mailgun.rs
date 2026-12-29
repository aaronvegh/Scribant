//! `scribant init-mailgun`: has Mailgun's delivery events marked in a Compose install whose
//! mail goes out through Mailgun (spec 6.8, decision 0102).
//!
//! It runs once, as root, in the image's `setup` service, after `init-mail`. It adds:
//!
//! - `[mail.relay.mailgun]` to `config/server.toml`, naming the signing key's secret;
//! - `secrets/mailgun_signing_key`, readable only by the server;
//! - `compose.mailgun.yaml`, which hands the server that secret;
//! - `compose.mailgun.yaml` to `.env`'s `COMPOSE_FILE`, as `init-mail` wrote it.
//!
//! Like `init-mail`, it never replaces anything, and checks everything before it writes.

use std::path::PathBuf;

use anyhow::{Context as _, ensure};
use scribant_server::Config;

use crate::init::{SCRIBANT_UID, write_new};
use crate::init_mail::{read_given, replace};

/// The signing key, as the server sees it.
const SIGNING_KEY: &str = "/run/secrets/mailgun_signing_key";

/// `COMPOSE_FILE` as `init-mail` writes it.
const COMPOSE_FILE: &str = "COMPOSE_FILE=compose.yaml:compose.override.yaml:compose.mail.yaml";

/// What `scribant init-mailgun` is told.
#[derive(Debug, clap::Args)]
pub(crate) struct InitMailgun {
    /// The install directory, where compose.yaml is.
    #[arg(long, default_value = "/install")]
    pub(crate) dir: PathBuf,
    /// A file in the install directory holding Mailgun's HTTP webhook signing key. Delete it
    /// afterwards: the key is kept in secrets/.
    #[arg(long)]
    pub(crate) signing_key_file: PathBuf,
    /// Leave files owned by whoever runs this, for tests.
    #[arg(long, hide = true)]
    pub(crate) keep_owners: bool,
}

const COMPOSE: &str = "# Written by `scribant init-mailgun`: Mailgun's delivery events (decision 0102).\n\
services:\n  scribant:\n    secrets:\n      - mailgun_signing_key\n\
secrets:\n  mailgun_signing_key:\n    file: ./secrets/mailgun_signing_key\n";

/// Everything it writes, made and checked before any of it is.
struct Plan {
    settings: String,
    key: String,
    env: String,
}

fn plan(choices: &InitMailgun) -> anyhow::Result<Plan> {
    let settings_file = choices.dir.join("config/server.toml");
    let settings = std::fs::read_to_string(&settings_file)
        .with_context(|| format!("reading {}: run `init` first", settings_file.display()))?;
    let config = Config::parse(&settings, Vec::<(String, String)>::new())
        .map_err(|e| anyhow::anyhow!("config/server.toml is not valid: {e}"))?;
    let relay = config
        .mail
        .relay
        .context("config/server.toml has no relay: run `init-mail` with --relay-host first")?;
    ensure!(
        relay.mailgun.is_none(),
        "config/server.toml has Mailgun's events already, and init-mailgun never replaces them"
    );
    for taken in [
        choices.dir.join("compose.mailgun.yaml"),
        choices.dir.join("secrets/mailgun_signing_key"),
    ] {
        ensure!(
            !taken.exists(),
            "{} exists, and init-mailgun never replaces it",
            taken.display()
        );
    }
    let env_file = choices.dir.join(".env");
    let env = std::fs::read_to_string(&env_file)
        .with_context(|| format!("reading {}: run `init-mail` first", env_file.display()))?;
    ensure!(
        env.lines().any(|line| line.trim_end() == COMPOSE_FILE),
        ".env's COMPOSE_FILE is not as init-mail wrote it: add compose.mailgun.yaml to it by hand"
    );
    let env = env
        .lines()
        .map(|line| {
            if line.trim_end() == COMPOSE_FILE {
                format!("{COMPOSE_FILE}:compose.mailgun.yaml\n")
            } else {
                format!("{line}\n")
            }
        })
        .collect();
    let key = read_given(&choices.dir, &choices.signing_key_file)?;
    let mut settings = settings;
    if !settings.ends_with('\n') {
        settings.push('\n');
    }
    settings
        .push_str("\n# Added by `scribant init-mailgun` (decision 0102).\n[mail.relay.mailgun]\n");
    settings.push_str("signing_key_file = \"");
    settings.push_str(SIGNING_KEY);
    settings.push_str("\"\n");
    Config::parse(&settings, Vec::<(String, String)>::new())
        .map_err(|e| anyhow::anyhow!("the settings would not be valid: {e}"))?;
    Ok(Plan { settings, key, env })
}

/// Writes the settings. See the module's documentation.
///
/// # Errors
/// If the install's mail does not go out through a relay, has Mailgun's events already, or
/// was not set up by `init-mail`, or a file cannot be read or written. Every check is made
/// before anything is written.
pub(crate) fn init_mailgun(choices: &InitMailgun) -> anyhow::Result<()> {
    let plan = plan(choices)?;
    let scribant = (!choices.keep_owners).then_some(SCRIBANT_UID);
    write_new(
        &choices.dir.join("secrets/mailgun_signing_key"),
        format!("{}\n", plan.key).as_bytes(),
        0o600,
        scribant,
    )?;
    write_new(
        &choices.dir.join("compose.mailgun.yaml"),
        COMPOSE.as_bytes(),
        0o644,
        None,
    )?;
    replace(
        &choices.dir.join("config/server.toml"),
        plan.settings.as_bytes(),
        0o640,
        scribant,
    )?;
    replace(&choices.dir.join(".env"), plan.env.as_bytes(), 0o644, None)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

    use super::*;
    use crate::init_mail::tests::{choices, installed, mode};
    use crate::init_mail::{InitMail, init_mail};

    fn mailgun(dir: &std::path::Path) -> InitMailgun {
        std::fs::write(dir.join("signing-key.txt"), "key-0123456789abcdef\n").unwrap();
        InitMailgun {
            dir: dir.to_owned(),
            signing_key_file: "signing-key.txt".into(),
            keep_owners: true,
        }
    }

    fn mail_on(dir: &std::path::Path, mail: &InitMail) {
        std::fs::write(dir.join("relay-password.txt"), "relay password\n").unwrap();
        init_mail(mail).unwrap();
    }

    #[test]
    fn mailguns_events_are_added_once_with_the_key_kept_secret() {
        let dir = tempfile::tempdir().unwrap();
        installed(dir.path());
        mail_on(dir.path(), &choices(dir.path()));
        init_mailgun(&mailgun(dir.path())).unwrap();

        let settings = std::fs::read_to_string(dir.path().join("config/server.toml")).unwrap();
        let config = Config::parse(&settings, Vec::<(String, String)>::new()).unwrap();
        assert_eq!(
            config.mail.relay.unwrap().mailgun.unwrap().signing_key_file,
            std::path::Path::new(SIGNING_KEY)
        );
        let key = dir.path().join("secrets/mailgun_signing_key");
        assert_eq!(
            std::fs::read_to_string(&key).unwrap(),
            "key-0123456789abcdef\n"
        );
        assert_eq!(mode(&key), 0o600);
        let compose = std::fs::read_to_string(dir.path().join("compose.mailgun.yaml")).unwrap();
        assert!(compose.contains("file: ./secrets/mailgun_signing_key"));
        let env = std::fs::read_to_string(dir.path().join(".env")).unwrap();
        assert!(
            env.contains(
                "COMPOSE_FILE=compose.yaml:compose.override.yaml:compose.mail.yaml:compose.mailgun.yaml\n"
            ),
            "{env}"
        );
        assert!(env.contains("COMPOSE_PROFILES=mail\n"));

        // A second time is refused, and nothing is changed.
        let again = init_mailgun(&mailgun(dir.path())).unwrap_err().to_string();
        assert!(again.contains("events already"), "{again}");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("config/server.toml")).unwrap(),
            settings
        );
    }

    #[test]
    fn an_install_without_a_relay_or_init_mails_env_is_refused_untouched() {
        // No mail settings at all.
        let dir = tempfile::tempdir().unwrap();
        installed(dir.path());
        let error = init_mailgun(&mailgun(dir.path())).unwrap_err().to_string();
        assert!(error.contains("no relay"), "{error}");

        // Mail going out directly.
        let mut direct = choices(dir.path());
        direct.relay_host = None;
        direct.relay_username = None;
        direct.relay_password_file = None;
        init_mail(&direct).unwrap();
        let error = init_mailgun(&mailgun(dir.path())).unwrap_err().to_string();
        assert!(error.contains("no relay"), "{error}");
        assert!(!dir.path().join("compose.mailgun.yaml").exists());

        // `.env` changed by the operator since.
        let dir = tempfile::tempdir().unwrap();
        installed(dir.path());
        mail_on(dir.path(), &choices(dir.path()));
        let env = dir.path().join(".env");
        let edited = std::fs::read_to_string(&env)
            .unwrap()
            .replace("compose.mail.yaml", "compose.mail.yaml:compose.extra.yaml");
        std::fs::write(&env, &edited).unwrap();
        let error = init_mailgun(&mailgun(dir.path())).unwrap_err().to_string();
        assert!(error.contains("by hand"), "{error}");
        assert!(!dir.path().join("secrets/mailgun_signing_key").exists());
        assert!(!dir.path().join("compose.mailgun.yaml").exists());
        assert_eq!(std::fs::read_to_string(&env).unwrap(), edited);
    }
}
