//! The desk's settings, from its TOML file.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use scribant_server::config::Tls;
use serde::Deserialize;

/// The desk's settings.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// Where to listen, for plain HTTP from the site's web server.
    pub listen: SocketAddr,
    /// The site, as a browser names it: `https://site.example`. Only its pages may start or
    /// end a demo.
    pub origin: String,
    /// The address the Try page asks, on the site.
    #[serde(default = "path")]
    pub path: String,
    /// Whether the address a request came from is the last one in `X-Forwarded-For`, which
    /// the web server in front adds. Otherwise it is the connection's.
    #[serde(default)]
    pub forwarded_for: bool,
    /// The demos' host name, which the certificate covers.
    pub host: String,
    /// The first place's port, here and to the world; the next place's is one more.
    pub first_port: u16,
    /// How many places there are.
    pub places: u16,
    /// How many ready places are kept for whoever has the review key.
    #[serde(default)]
    pub reserved: usize,
    /// The file holding the review key, which may take a place that is kept. Without it,
    /// nobody may.
    #[serde(default)]
    pub review_key_file: Option<PathBuf>,
    /// The folder of the places' folders: `1`, `2` and so on, each with `config` and `data`.
    /// It is at the same path in each place's container.
    pub dir: PathBuf,
    /// Where a place's server answers, `{n}` being its number: `place-{n}:8443`.
    pub place: String,
    /// Where each place's server listens, in its container.
    #[serde(default = "place_listen")]
    pub place_listen: SocketAddr,
    /// The demo database server's host and port.
    pub database: String,
    /// The file holding its administrator's password.
    pub database_password_file: PathBuf,
    /// The certificate for `host`: `mode = "acme"`, or `mode = "builtin"` with files.
    pub tls: Tls,
    /// The made-up org's name.
    pub org_name: String,
    /// The name of the visitor, its Owner.
    pub owner_name: String,
    /// How long a demo lasts.
    #[serde(default = "minutes")]
    pub minutes: u32,
    /// How long a place that nobody takes is kept before it is built again, so that its
    /// history stays recent.
    #[serde(default = "minutes")]
    pub fresh_minutes: u32,
    /// The limits.
    #[serde(default)]
    pub limits: Limits,
    /// The `scribant` command, whose `fixtures` builds the org.
    #[serde(default = "scribant")]
    pub scribant: PathBuf,
}

/// How much is allowed.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Limits {
    /// Demos one address may have at once.
    pub at_once: usize,
    /// Demos one address may start one after another.
    pub burst: u32,
    /// Demos one address may start each hour, after its burst.
    pub per_hour: u32,
    /// What one demo may keep, its database and its files, in megabytes. One that keeps more
    /// is ended.
    pub megabytes: u64,
    /// Connections one demo may have at once.
    pub connections: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            at_once: 2,
            burst: 4,
            per_hour: 2,
            megabytes: 1024,
            connections: 64,
        }
    }
}

fn path() -> String {
    "/try/demo".to_owned()
}

fn place_listen() -> SocketAddr {
    SocketAddr::from(([0, 0, 0, 0], 8443))
}

const fn minutes() -> u32 {
    24 * 60
}

fn scribant() -> PathBuf {
    PathBuf::from("scribant")
}

impl Settings {
    /// Reads the settings at `path`.
    ///
    /// # Errors
    /// If the file cannot be read, or its settings cannot be used.
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let settings: Self =
            toml::from_str(&text).with_context(|| format!("reading {}", path.display()))?;
        settings.check()?;
        Ok(settings)
    }

    /// Refuses settings that cannot work.
    ///
    /// # Errors
    /// Saying which.
    pub fn check(&self) -> anyhow::Result<()> {
        let origin = self.origin.as_str();
        anyhow::ensure!(
            (origin.starts_with("https://") || origin.starts_with("http://"))
                && origin.matches('/').count() == 2,
            "origin must be the site as a browser names it, such as https://site.example, not {origin:?}"
        );
        anyhow::ensure!(self.path.starts_with('/'), "path must begin with /");
        anyhow::ensure!(self.places > 0, "there must be a place");
        anyhow::ensure!(
            self.first_port.checked_add(self.places - 1).is_some(),
            "the places' ports go past 65535"
        );
        anyhow::ensure!(
            self.reserved < usize::from(self.places),
            "every place is reserved"
        );
        anyhow::ensure!(
            self.dir.is_absolute(),
            "dir must be a whole path, as the places read it"
        );
        anyhow::ensure!(
            self.minutes > 0 && self.fresh_minutes > 0,
            "a demo must last"
        );
        anyhow::ensure!(
            !matches!(self.tls, Tls::Proxy),
            "tls must be \"acme\" or \"builtin\": TLS ends in each place"
        );
        Ok(())
    }

    /// The port of place `n`, from 1.
    #[must_use]
    pub const fn port(&self, n: u16) -> u16 {
        self.first_port + n - 1
    }

    /// Where place `n`'s server answers.
    #[must_use]
    pub fn server(&self, n: u16) -> String {
        self.place.replace("{n}", &n.to_string())
    }

    /// Place `n`'s folder.
    #[must_use]
    pub fn folder(&self, n: u16) -> PathBuf {
        self.dir.join(n.to_string())
    }

    /// The review key, if there is one.
    ///
    /// # Errors
    /// If its file cannot be read, or holds one too short to keep anyone out.
    pub fn review_key(&self) -> anyhow::Result<Option<String>> {
        let Some(path) = &self.review_key_file else {
            return Ok(None);
        };
        let key = read_secret(path)?;
        anyhow::ensure!(key.len() >= 16, "the review key is too short");
        Ok(Some(key))
    }

    /// The database server's administrator, at the database `name`.
    ///
    /// # Errors
    /// If the password's file cannot be read, or holds what a URL cannot.
    pub fn admin_url(&self, name: &str) -> anyhow::Result<String> {
        let password = read_secret(&self.database_password_file)?;
        anyhow::ensure!(
            !password.is_empty()
                && password
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._~-".contains(&b)),
            "the database's password may hold only letters, digits and ._~-"
        );
        Ok(format!(
            "postgres://postgres:{password}@{}/{name}",
            self.database
        ))
    }
}

fn read_secret(path: &Path) -> anyhow::Result<String> {
    Ok(std::fs::read_to_string(path)
        .with_context(|| format!("reading {}", path.display()))?
        .trim()
        .to_owned())
}
