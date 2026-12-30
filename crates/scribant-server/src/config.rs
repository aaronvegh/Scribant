//! Server configuration (decision 0010): a TOML file named with `--config`, with any single
//! value overridden by a `SCRIBANT_*` environment variable. Unknown keys and unknown
//! `SCRIBANT_*` variables are errors, so that a misspelt setting is never silently ignored.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

/// What can be wrong with the configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The file could not be read.
    #[error("cannot read {path}: {source}")]
    Read {
        /// The file.
        path: PathBuf,
        /// Why.
        source: std::io::Error,
    },
    /// The file or an override is not valid.
    #[error("invalid configuration: {0}")]
    Invalid(String),
}

/// How TLS is handled (spec 5.3, 6.9, decisions 0010 and 0037).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tls {
    /// The server ends TLS 1.3 itself with the team's own certificate, and sign-in signatures
    /// cover the TLS exporter.
    Builtin {
        /// The certificate chain, PEM.
        cert: PathBuf,
        /// The private key, PEM.
        key: PathBuf,
    },
    /// The server ends TLS 1.3 itself with a certificate it gets and renews from an ACME
    /// authority, such as Let's Encrypt; sign-in signatures cover the TLS exporter.
    Acme(AcmeConfig),
    /// A TLS proxy in front of the server ends TLS; the server listens in plain HTTP and must
    /// be reachable only through the proxy.
    Proxy,
}

/// How a certificate is got from an ACME authority (decision 0037).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcmeConfig {
    /// The domains the certificate covers, lower case: each org's address.
    pub domains: Vec<String>,
    /// Email addresses the authority may write to about the certificate.
    pub contact: Vec<String>,
    /// The authority's directory URL.
    pub directory: String,
    /// A PEM file of the root that the directory's own TLS chains to, for a private or test
    /// authority; the system's roots otherwise.
    pub directory_ca: Option<PathBuf>,
    /// How control of the domains is proved.
    pub challenge: Challenge,
    /// Where HTTP-01 answers are served, for `challenge = "http-01"`: port 80 of the domain
    /// must reach it.
    pub http_listen: Option<SocketAddr>,
    /// Where the account, the certificate and its key are kept, readable only by the
    /// server's user.
    pub state_dir: PathBuf,
}

/// How control of a domain is proved to an ACME authority.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Challenge {
    /// On the TLS listener itself (RFC 8737): needs the server to be reachable on port 443.
    TlsAlpn01,
    /// Over plain HTTP on port 80, which may be another web server passing
    /// `/.well-known/acme-challenge/` on to `http_listen`.
    Http01,
}

/// Let's Encrypt's production directory.
pub const LETS_ENCRYPT: &str = "https://acme-v02.api.letsencrypt.org/directory";

/// The `[tls]` table as written.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TlsTable {
    mode: String,
    cert: Option<PathBuf>,
    key: Option<PathBuf>,
    domains: Option<Vec<String>>,
    contact: Option<Vec<String>>,
    directory: Option<String>,
    directory_ca: Option<PathBuf>,
    challenge: Option<String>,
    http_listen: Option<SocketAddr>,
    state_dir: Option<PathBuf>,
}

impl TlsTable {
    /// The names of the ACME settings that are set.
    fn acme_settings(&self) -> Vec<&'static str> {
        [
            ("domains", self.domains.is_some()),
            ("contact", self.contact.is_some()),
            ("directory", self.directory.is_some()),
            ("directory_ca", self.directory_ca.is_some()),
            ("challenge", self.challenge.is_some()),
            ("http_listen", self.http_listen.is_some()),
            ("state_dir", self.state_dir.is_some()),
        ]
        .into_iter()
        .filter_map(|(name, set)| set.then_some(name))
        .collect()
    }

    fn acme(self) -> Result<AcmeConfig, String> {
        if self.cert.is_some() || self.key.is_some() {
            return Err("tls mode \"acme\" takes no `cert` or `key`".into());
        }
        let domains: Vec<String> = self
            .domains
            .unwrap_or_default()
            .iter()
            .map(|d| d.trim().trim_end_matches('.').to_ascii_lowercase())
            .collect();
        if domains.is_empty() {
            return Err("tls mode \"acme\" needs `domains`".into());
        }
        if let Some(bad) = domains.iter().find(|d| !is_domain(d)) {
            return Err(format!("{bad:?} in `domains` is not a domain name"));
        }
        let contact = self.contact.unwrap_or_default();
        if let Some(bad) = contact.iter().find(|c| !is_email(c)) {
            return Err(format!("{bad:?} in `contact` is not an email address"));
        }
        let directory = self.directory.unwrap_or_else(|| LETS_ENCRYPT.to_owned());
        if !directory.starts_with("https://") {
            return Err("`directory` must be an https:// URL".into());
        }
        let challenge = match self.challenge.as_deref() {
            None | Some("tls-alpn-01") => Challenge::TlsAlpn01,
            Some("http-01") => Challenge::Http01,
            Some(other) => {
                return Err(format!(
                    "`challenge` must be \"tls-alpn-01\" or \"http-01\", not {other:?}"
                ));
            }
        };
        match (challenge, self.http_listen) {
            (Challenge::Http01, None) => {
                return Err("`challenge = \"http-01\"` needs `http_listen`".into());
            }
            (Challenge::TlsAlpn01, Some(_)) => {
                return Err("`http_listen` is only for `challenge = \"http-01\"`".into());
            }
            _ => {}
        }
        let state_dir = self
            .state_dir
            .ok_or("tls mode \"acme\" needs `state_dir`")?;
        Ok(AcmeConfig {
            domains,
            contact,
            directory,
            directory_ca: self.directory_ca,
            challenge,
            http_listen: self.http_listen,
            state_dir,
        })
    }
}

/// A host name of dot-separated labels of letters, digits and hyphens.
fn is_domain(name: &str) -> bool {
    name.len() <= 253
        && name.contains('.')
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn is_email(address: &str) -> bool {
    address.split_once('@').is_some_and(|(local, domain)| {
        !local.is_empty() && !address.contains(char::is_whitespace) && is_domain(domain)
    })
}

impl<'de> Deserialize<'de> for Tls {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error as _;
        let table = TlsTable::deserialize(deserializer)?;
        let acme_settings = table.acme_settings();
        match table.mode.as_str() {
            "acme" => table.acme().map(Self::Acme).map_err(D::Error::custom),
            mode if !acme_settings.is_empty() => Err(D::Error::custom(format!(
                "tls mode {mode:?} takes no {}",
                acme_settings.join(", ")
            ))),
            "builtin" => match (table.cert, table.key) {
                (Some(cert), Some(key)) => Ok(Self::Builtin { cert, key }),
                _ => Err(D::Error::custom(
                    "tls mode \"builtin\" needs both `cert` and `key`",
                )),
            },
            "proxy" => match (table.cert, table.key) {
                (None, None) => Ok(Self::Proxy),
                _ => Err(D::Error::custom(
                    "tls mode \"proxy\" takes no `cert` or `key`",
                )),
            },
            other => Err(D::Error::custom(format!(
                "tls mode must be \"builtin\", \"acme\" or \"proxy\", not {other:?}"
            ))),
        }
    }
}

/// The server's configuration.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Where to listen.
    #[serde(default = "default_listen")]
    pub listen: SocketAddr,
    /// The PostgreSQL URL, for the server's own role.
    pub database_url: String,
    /// Connections to PostgreSQL the server holds at most, shared by its RPC workers, event
    /// subscribers and job workers: by default two for each core, at least 16 and at most 80,
    /// which leaves room under PostgreSQL's default limit of 100 (decision 0169).
    #[serde(default = "default_database_connections")]
    pub database_connections: u32,
    /// How TLS is handled.
    pub tls: Tls,
    /// The file holding the instance master key, which seals each org's signing key (spec 6.5,
    /// decision 0011). Only the server's user may read it.
    pub master_key_file: PathBuf,
    /// The file holding the passphrase that unlocks the master key (decision 0036): a Docker
    /// secret, or a file on other storage than the key's. Only the server's user may read it.
    pub master_key_passphrase_file: PathBuf,
    /// The directory holding file content, encrypted (spec 5.9, decision 0031). Only the
    /// server's user should be able to read it; without the org keys it reveals nothing.
    /// Exactly one of this and `files_s3` is set.
    #[serde(default)]
    pub files_dir: Option<PathBuf>,
    /// The S3 bucket holding file content, encrypted, instead of `files_dir` (decision 0038).
    #[serde(default)]
    pub files_s3: Option<S3Config>,
    /// The S3 bucket `scribant backup --to-s3` writes to, and `scribant restore --from-s3`
    /// reads from (decision 0039). The server itself does not use it.
    #[serde(default)]
    pub backup_s3: Option<S3Config>,
    /// The directory holding each org's search index (spec 6.4, decision 0035). It holds
    /// content in the clear, so only the server's user may read it; it can be deleted, and is
    /// built again from PostgreSQL.
    pub search_dir: PathBuf,
    /// RPC worker threads; each runs connections on a single-threaded runtime (decision 0003).
    #[serde(default = "default_workers")]
    pub workers: usize,
    /// Background job workers on this node (spec 6.4, decision 0026). 0 runs no jobs here.
    #[serde(default = "default_job_workers")]
    pub job_workers: usize,
    /// Calls a session may have in flight before more are refused (spec 6.2).
    #[serde(default = "default_calls_in_flight")]
    pub max_calls_in_flight: usize,
    /// Seconds between WebSocket pings (spec 5.5).
    #[serde(default = "default_ping_secs")]
    pub ping_interval_secs: u64,
    /// Connections held open at once. Beyond it, new ones wait in the kernel's queue until one
    /// closes, so the server never runs out of file descriptors (decision 0081).
    #[serde(default = "default_max_connections")]
    pub max_connections: usize,
    /// Seconds a connection may take to send a request's headers, or sit idle between
    /// requests, before it is closed (decision 0081). A WebSocket is kept by its pings.
    #[serde(default = "default_header_timeout_secs")]
    pub header_timeout_secs: u64,
    /// The OpenTelemetry collector to export traces to, if any (spec 6.12).
    #[serde(default)]
    pub otlp_endpoint: Option<String>,
    /// The log filter, in `tracing` directive syntax.
    #[serde(default = "default_log")]
    pub log: String,
    /// Mail from outside, and mail domains (spec 6.8).
    #[serde(default)]
    pub mail: MailConfig,
    /// The SMTP gateway, which receives mail from the internet (decision 0098). The server runs
    /// it only when this section is present; it stands in for the `smtp` role (spec 6.9).
    #[serde(default)]
    pub smtp: Option<SmtpConfig>,
    /// The preview converter (decision 0110), which makes previews of PDFs, Office files and
    /// videos in a sandbox of its own. Without it, only images have previews.
    #[serde(default)]
    pub converter: Option<ConverterConfig>,
    /// The push relay's front (decision 0143): requests for its host name are passed to the
    /// relay, which runs beside the server on the instance. Only our instance sets it.
    #[serde(default)]
    pub push_front: Option<PushFrontConfig>,
    /// Push to phones, through a push relay (decision 0144). On, through our relay, unless
    /// set otherwise.
    #[serde(default)]
    pub push: PushConfig,
    /// Learning of new releases, from their signed feed (decision 0189). On, from our feed,
    /// unless set otherwise.
    #[serde(default)]
    pub releases: ReleasesConfig,
    /// The instance's own backups, as its orgs set them (decision 0190).
    #[serde(default)]
    pub backups: BackupsConfig,
    /// A demo, which ends (decision 0198). Only our demo servers set it.
    #[serde(default)]
    pub demo: Option<DemoConfig>,
}

/// A demo server (decision 0198).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DemoConfig {
    /// When it ends, such as `"2027-01-05T14:10:00Z"`. Every device is told, and at that time
    /// deletes what it holds of the org, whether or not it is online. What runs the demo
    /// stops the server.
    #[serde(with = "time::serde::rfc3339")]
    pub ends_at: time::OffsetDateTime,
}

/// Who sets the instance's backups (decision 0190).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BackupsConfig {
    /// Whether Owners and Admins see and set the instance's backups in the console: when
    /// they are taken, where they go and for how long they are kept. On, for a team that
    /// runs its own instance. Turn it off on an instance that serves orgs that do not run
    /// it: the settings are the instance's, not one org's.
    #[serde(default = "default_true")]
    pub console: bool,
}

impl Default for BackupsConfig {
    fn default() -> Self {
        Self { console: true }
    }
}

/// How the server learns of new releases (decision 0189).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ReleasesConfig {
    /// Whether this instance looks for new releases at all. Nothing about it is sent when
    /// it does.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// The feed's address. Its signature is at the same address with `.sig` after it.
    #[serde(default = "default_releases_feed")]
    pub feed: String,
    /// Check the feed with this public key, as PEM, and not ours: for a build of one's own.
    #[serde(default)]
    pub key_file: Option<PathBuf>,
    /// How long after it starts the server first reads the feed.
    #[serde(default = "default_releases_delay")]
    pub delay_seconds: u64,
}

impl Default for ReleasesConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            feed: default_releases_feed(),
            key_file: None,
            delay_seconds: default_releases_delay(),
        }
    }
}

fn default_releases_feed() -> String {
    crate::releases::OUR_FEED.to_owned()
}

const fn default_releases_delay() -> u64 {
    120
}

impl ReleasesConfig {
    fn check(&self) -> Result<(), ConfigError> {
        let feed: http::Uri = self.feed.parse().map_err(|_| {
            ConfigError::Invalid(format!("releases.feed: {:?} is not a URL", self.feed))
        })?;
        // Plain HTTP will do: what is read is trusted for its signature, and nothing is sent.
        if !matches!(feed.scheme_str(), Some("https" | "http")) || feed.host().is_none() {
            return Err(ConfigError::Invalid(format!(
                "releases.feed: {:?} must be an https:// or http:// address",
                self.feed
            )));
        }
        Ok(())
    }
}

/// Our push relay, which every server uses unless told otherwise (spec 5.10, decision 0143).
pub const OUR_PUSH_RELAY: &str = "https://push.coldline.anilineapplications.com:8443";

/// How the server sends pushes to phones (decision 0144).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PushConfig {
    /// Whether this instance sends pushes at all. Each org may also turn them off.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// The relay's address: `https://`, or `http://` for a relay on the install's own network.
    #[serde(default = "default_push_relay")]
    pub relay: String,
    /// Trust only this certificate authority, as PEM, for the relay; the system's roots
    /// otherwise.
    #[serde(default)]
    pub ca_file: Option<PathBuf>,
}

impl Default for PushConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            relay: default_push_relay(),
            ca_file: None,
        }
    }
}

fn default_push_relay() -> String {
    OUR_PUSH_RELAY.to_owned()
}

const fn default_true() -> bool {
    true
}

impl PushConfig {
    fn check(&self) -> Result<(), ConfigError> {
        let relay: http::Uri = self.relay.parse().map_err(|_| {
            ConfigError::Invalid(format!("push.relay: {:?} is not a URL", self.relay))
        })?;
        if !matches!(relay.scheme_str(), Some("https" | "http"))
            || relay.host().is_none()
            || !matches!(relay.path(), "" | "/")
        {
            return Err(ConfigError::Invalid(format!(
                "push.relay: {:?} must be an https:// or http:// address with no path",
                self.relay
            )));
        }
        Ok(())
    }
}

/// The push relay's front (decision 0143).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PushFrontConfig {
    /// The relay's host name, which the instance's certificate must also hold.
    pub host: String,
    /// Where the relay listens, in plain HTTP on the instance's private network, such as
    /// `http://push:8080`.
    pub relay: String,
}

impl PushFrontConfig {
    fn check(&self) -> Result<(), ConfigError> {
        if !is_domain(&self.host) {
            return Err(ConfigError::Invalid(format!(
                "push_front.host: {:?} is not a host name",
                self.host
            )));
        }
        let relay: http::Uri = self.relay.parse().map_err(|_| {
            ConfigError::Invalid(format!("push_front.relay: {:?} is not a URL", self.relay))
        })?;
        if relay.scheme_str() != Some("http")
            || relay.host().is_none()
            || !matches!(relay.path(), "" | "/")
        {
            return Err(ConfigError::Invalid(format!(
                "push_front.relay: {:?} must be an http:// address with no path",
                self.relay
            )));
        }
        Ok(())
    }
}

/// Where the preview converter listens (decision 0110).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ConverterConfig {
    /// Its Unix socket, on a volume the two containers share.
    pub socket: PathBuf,
}

/// The SMTP gateway's settings (decision 0098).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SmtpConfig {
    /// Where to listen: port 25, on every address, by default.
    #[serde(default = "default_smtp_listen")]
    pub listen: SocketAddr,
    /// The name the gateway greets with, which the orgs' MX records point at.
    pub hostname: String,
    /// Where ClamAV's clamd listens, as `unix:/path/to/clamd.sock` or `tcp:host:port`. Without
    /// it, mail is not scanned, and its items say so.
    #[serde(default)]
    pub clamav: Option<String>,
}

impl SmtpConfig {
    fn check(&self) -> Result<(), ConfigError> {
        if !is_domain(&self.hostname) {
            return Err(ConfigError::Invalid(format!(
                "smtp.hostname: {:?} is not a host name",
                self.hostname
            )));
        }
        if let Some(clamav) = &self.clamav {
            clamav
                .parse::<scribant_smtp::clamav::ClamdAddress>()
                .map_err(|e| ConfigError::Invalid(format!("smtp.clamav: {e}")))?;
        }
        Ok(())
    }
}

fn default_smtp_listen() -> SocketAddr {
    SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 0], 25))
}

/// Settings for mail from outside, mail going out, and the orgs' mail domains (spec 6.8).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MailConfig {
    /// Other senders a domain's SPF record may name with `include:` to let the instance send,
    /// such as a relay mail goes out through. Each domain's records name them too.
    #[serde(default)]
    pub spf_include: Vec<String>,
    /// The DNS servers that checking a domain's records asks, as `ip:port`; the system's,
    /// from `/etc/resolv.conf`, when empty.
    #[serde(default)]
    pub nameservers: Vec<SocketAddr>,
    /// The name mail going out greets other servers with (decision 0099): this host's name,
    /// which its address's reverse DNS should give. `[smtp] hostname` when not set.
    #[serde(default)]
    pub hostname: Option<String>,
    /// The port mail sent directly goes to, at each recipient's MX host: 25, but for tests.
    #[serde(default = "default_direct_port")]
    pub direct_port: u16,
    /// A relay to send all mail going out through, such as Mailgun (decision 0099). Without
    /// it, mail goes straight to each recipient's servers, found by their MX records.
    #[serde(default)]
    pub relay: Option<RelayConfig>,
}

impl Default for MailConfig {
    fn default() -> Self {
        Self {
            spf_include: Vec::new(),
            nameservers: Vec::new(),
            hostname: None,
            direct_port: default_direct_port(),
            relay: None,
        }
    }
}

const fn default_direct_port() -> u16 {
    25
}

impl MailConfig {
    fn check(&self) -> Result<(), ConfigError> {
        if let Some(bad) = self.spf_include.iter().find(|i| !is_domain(i)) {
            return Err(ConfigError::Invalid(format!(
                "mail.spf_include: {bad:?} is not a domain"
            )));
        }
        if let Some(name) = &self.hostname
            && !is_domain(name)
        {
            return Err(ConfigError::Invalid(format!(
                "mail.hostname: {name:?} is not a host name"
            )));
        }
        if self.direct_port == 0 {
            return Err(ConfigError::Invalid(
                "mail.direct_port must not be 0".into(),
            ));
        }
        if let Some(relay) = &self.relay {
            relay.check()?;
        }
        Ok(())
    }
}

/// How mail going out reaches its relay (decision 0099).
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RelayTls {
    /// Plain at first, then TLS by `STARTTLS`, which the relay must offer: port 587.
    #[default]
    Starttls,
    /// TLS from the first byte: port 465.
    Implicit,
}

/// A relay that mail going out is sent through (decision 0099). TLS is always used, and its
/// certificate checked; the password goes only over it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RelayConfig {
    /// The relay's host name, which its certificate must name.
    pub host: String,
    /// Its port: 587 by default.
    #[serde(default = "default_relay_port")]
    pub port: u16,
    /// How TLS starts.
    #[serde(default)]
    pub tls: RelayTls,
    /// The name to sign in with, if the relay needs one; `password_file` with it.
    #[serde(default)]
    pub username: Option<String>,
    /// The file holding the password: a Docker secret. Only the server's user may read it.
    #[serde(default)]
    pub password_file: Option<PathBuf>,
    /// Trust only this certificate authority, as PEM, for the relay; the public roots
    /// otherwise.
    #[serde(default)]
    pub ca_file: Option<PathBuf>,
    /// Mailgun's delivery events, which mark recipients it could not reach (decision 0102).
    #[serde(default)]
    pub mailgun: Option<MailgunEvents>,
}

/// Mailgun's webhooks, posted to `/mail/relay/mailgun` (decision 0102).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MailgunEvents {
    /// The file holding Mailgun's HTTP webhook signing key: a Docker secret. Only the server's
    /// user may read it.
    pub signing_key_file: PathBuf,
}

const fn default_relay_port() -> u16 {
    587
}

impl RelayConfig {
    fn check(&self) -> Result<(), ConfigError> {
        if !is_domain(&self.host) && self.host.parse::<std::net::IpAddr>().is_err() {
            return Err(ConfigError::Invalid(format!(
                "mail.relay.host: {:?} is not a host",
                self.host
            )));
        }
        if self.port == 0 {
            return Err(ConfigError::Invalid("mail.relay.port must not be 0".into()));
        }
        if self.username.is_some() != self.password_file.is_some() {
            return Err(ConfigError::Invalid(
                "mail.relay: set `username` and `password_file` together".into(),
            ));
        }
        Ok(())
    }
}

/// An S3 bucket, at AWS or a service compatible with it (decision 0038).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct S3Config {
    /// The bucket, which must exist.
    pub bucket: String,
    /// The region.
    #[serde(default = "default_region")]
    pub region: String,
    /// The service's URL, for other services than AWS. `http://` is allowed, for a service
    /// on the same private network: what is stored is sealed already.
    #[serde(default)]
    pub endpoint: Option<String>,
    /// Trust only this certificate authority for `endpoint`; the system's roots otherwise.
    #[serde(default)]
    pub endpoint_ca: Option<PathBuf>,
    /// The access key's id. With `secret_access_key_file`, or neither, when credentials come
    /// from the environment or the instance's role.
    #[serde(default)]
    pub access_key_id: Option<String>,
    /// The file holding the secret access key, such as a Docker secret. Only the server's
    /// user may read it.
    #[serde(default)]
    pub secret_access_key_file: Option<PathBuf>,
}

fn default_region() -> String {
    "us-east-1".to_owned()
}

fn default_listen() -> SocketAddr {
    SocketAddr::from(([0, 0, 0, 0], 8443))
}

fn default_workers() -> usize {
    std::thread::available_parallelism().map_or(2, std::num::NonZero::get)
}

fn default_database_connections() -> u32 {
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    u32::try_from(cores.saturating_mul(2))
        .unwrap_or(u32::MAX)
        .clamp(16, 80)
}

const fn default_job_workers() -> usize {
    2
}

const fn default_calls_in_flight() -> usize {
    64
}

const fn default_ping_secs() -> u64 {
    30
}

const fn default_max_connections() -> usize {
    10_000
}

const fn default_header_timeout_secs() -> u64 {
    30
}

fn default_log() -> String {
    "info".to_owned()
}

/// The environment variables that override settings, and the keys they set.
const OVERRIDES: &[(&str, &[&str])] = &[
    ("SCRIBANT_LISTEN", &["listen"]),
    ("SCRIBANT_DATABASE_URL", &["database_url"]),
    ("SCRIBANT_MASTER_KEY_FILE", &["master_key_file"]),
    (
        "SCRIBANT_MASTER_KEY_PASSPHRASE_FILE",
        &["master_key_passphrase_file"],
    ),
    ("SCRIBANT_FILES_DIR", &["files_dir"]),
    ("SCRIBANT_FILES_S3_BUCKET", &["files_s3", "bucket"]),
    ("SCRIBANT_FILES_S3_REGION", &["files_s3", "region"]),
    ("SCRIBANT_FILES_S3_ENDPOINT", &["files_s3", "endpoint"]),
    (
        "SCRIBANT_FILES_S3_ENDPOINT_CA",
        &["files_s3", "endpoint_ca"],
    ),
    (
        "SCRIBANT_FILES_S3_ACCESS_KEY_ID",
        &["files_s3", "access_key_id"],
    ),
    (
        "SCRIBANT_FILES_S3_SECRET_ACCESS_KEY_FILE",
        &["files_s3", "secret_access_key_file"],
    ),
    ("SCRIBANT_BACKUP_S3_BUCKET", &["backup_s3", "bucket"]),
    ("SCRIBANT_BACKUP_S3_REGION", &["backup_s3", "region"]),
    ("SCRIBANT_BACKUP_S3_ENDPOINT", &["backup_s3", "endpoint"]),
    (
        "SCRIBANT_BACKUP_S3_ENDPOINT_CA",
        &["backup_s3", "endpoint_ca"],
    ),
    (
        "SCRIBANT_BACKUP_S3_ACCESS_KEY_ID",
        &["backup_s3", "access_key_id"],
    ),
    (
        "SCRIBANT_BACKUP_S3_SECRET_ACCESS_KEY_FILE",
        &["backup_s3", "secret_access_key_file"],
    ),
    ("SCRIBANT_SEARCH_DIR", &["search_dir"]),
    ("SCRIBANT_TLS_MODE", &["tls", "mode"]),
    ("SCRIBANT_TLS_CERT", &["tls", "cert"]),
    ("SCRIBANT_TLS_KEY", &["tls", "key"]),
    ("SCRIBANT_TLS_DIRECTORY", &["tls", "directory"]),
    ("SCRIBANT_TLS_DIRECTORY_CA", &["tls", "directory_ca"]),
    ("SCRIBANT_TLS_CHALLENGE", &["tls", "challenge"]),
    ("SCRIBANT_TLS_HTTP_LISTEN", &["tls", "http_listen"]),
    ("SCRIBANT_TLS_STATE_DIR", &["tls", "state_dir"]),
    ("SCRIBANT_DATABASE_CONNECTIONS", &["database_connections"]),
    ("SCRIBANT_WORKERS", &["workers"]),
    ("SCRIBANT_JOB_WORKERS", &["job_workers"]),
    ("SCRIBANT_CONVERTER_SOCKET", &["converter", "socket"]),
    ("SCRIBANT_MAX_CALLS_IN_FLIGHT", &["max_calls_in_flight"]),
    ("SCRIBANT_PING_INTERVAL_SECS", &["ping_interval_secs"]),
    ("SCRIBANT_MAX_CONNECTIONS", &["max_connections"]),
    ("SCRIBANT_HEADER_TIMEOUT_SECS", &["header_timeout_secs"]),
    ("SCRIBANT_OTLP_ENDPOINT", &["otlp_endpoint"]),
    ("SCRIBANT_LOG", &["log"]),
];

/// `SCRIBANT_*` variables that are not settings, read by the `scribant` commands themselves.
/// They are passed over rather than refused.
const NOT_SETTINGS: &[&str] = &[
    "SCRIBANT_ADMIN_DATABASE_URL",
    "SCRIBANT_CONFIG",
    // The `scribant` CLI's own device (decision 0042).
    "SCRIBANT_CLI_DIR",
    "SCRIBANT_ACCOUNT",
];

/// How the settings' variables began before the rename (decision 0164).
const OLD_PREFIX: &str = "COLDLINE_";

/// `old`, an old variable's name, as it is named now.
fn renamed(old: &str) -> String {
    old.strip_prefix(OLD_PREFIX)
        .map_or_else(|| old.to_owned(), |rest| format!("SCRIBANT_{rest}"))
}

/// Keys whose values are numbers, so that their overrides are read as numbers.
const NUMBERS: &[&str] = &[
    "database_connections",
    "workers",
    "job_workers",
    "max_calls_in_flight",
    "ping_interval_secs",
    "max_connections",
    "header_timeout_secs",
];

impl Config {
    /// Reads the file at `path`, then applies overrides from the environment.
    ///
    /// # Errors
    /// If the file cannot be read, or the result is not a valid configuration.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.to_owned(),
            source,
        })?;
        Self::parse(&text, std::env::vars())
    }

    /// Parses `text`, applying overrides from `env`.
    ///
    /// # Errors
    /// If the result is not a valid configuration, or `env` holds an unknown `SCRIBANT_*`
    /// variable.
    pub fn parse(
        text: &str,
        env: impl IntoIterator<Item = (String, String)>,
    ) -> Result<Self, ConfigError> {
        let mut table: toml::Table =
            toml::from_str(text).map_err(|e| ConfigError::Invalid(e.to_string()))?;
        let env: Vec<(String, String)> = env.into_iter().collect();
        // A setting under the name it had before the rename is refused, never passed over
        // (decision 0164).
        if let Some((old, _)) = env.iter().find(|(k, _)| k.starts_with(OLD_PREFIX)) {
            return Err(ConfigError::Invalid(format!(
                "{old} is named {} now",
                renamed(old)
            )));
        }
        let env: BTreeMap<String, String> = env
            .into_iter()
            .filter(|(k, _)| k.starts_with("SCRIBANT_") && !NOT_SETTINGS.contains(&k.as_str()))
            .collect();
        for (name, value) in &env {
            let Some((_, keys)) = OVERRIDES.iter().find(|(n, _)| n == name) else {
                return Err(ConfigError::Invalid(format!(
                    "unknown environment variable {name}"
                )));
            };
            set(&mut table, keys, value)?;
        }
        let config: Self = toml::Value::Table(table)
            .try_into()
            .map_err(|e: toml::de::Error| ConfigError::Invalid(e.to_string()))?;
        config.check()?;
        Ok(config)
    }

    fn check(&self) -> Result<(), ConfigError> {
        match (&self.files_dir, &self.files_s3) {
            (Some(_), Some(_)) => {
                return Err(ConfigError::Invalid(
                    "set `files_dir` or `files_s3`, not both".into(),
                ));
            }
            (None, None) => {
                return Err(ConfigError::Invalid(
                    "`files_dir` or `files_s3` is needed".into(),
                ));
            }
            (None, Some(s3)) => s3.check("files_s3")?,
            (Some(_), None) => {}
        }
        if let Some(s3) = &self.backup_s3 {
            s3.check("backup_s3")?;
        }
        self.mail.check()?;
        if let Some(smtp) = &self.smtp {
            smtp.check()?;
        }
        if let Some(front) = &self.push_front {
            front.check()?;
        }
        self.push.check()?;
        self.releases.check()?;
        if self.workers == 0 {
            return Err(ConfigError::Invalid("workers must be at least 1".into()));
        }
        if self.database_connections < 4 {
            return Err(ConfigError::Invalid(
                "database_connections must be at least 4".into(),
            ));
        }
        if self.max_calls_in_flight == 0 {
            return Err(ConfigError::Invalid(
                "max_calls_in_flight must be at least 1".into(),
            ));
        }
        if !(5..=60).contains(&self.ping_interval_secs) {
            // Above 60 s, common proxies close idle connections first (decision 0003).
            return Err(ConfigError::Invalid(
                "ping_interval_secs must be from 5 to 60".into(),
            ));
        }
        if self.max_connections == 0 {
            return Err(ConfigError::Invalid(
                "max_connections must be at least 1".into(),
            ));
        }
        if !(1..=300).contains(&self.header_timeout_secs) {
            return Err(ConfigError::Invalid(
                "header_timeout_secs must be from 1 to 300".into(),
            ));
        }
        Ok(())
    }

    /// How long a connection may take over a request's headers, or sit idle.
    #[must_use]
    pub const fn header_timeout(&self) -> Duration {
        Duration::from_secs(self.header_timeout_secs)
    }

    /// The ping interval.
    #[must_use]
    pub const fn ping_interval(&self) -> Duration {
        Duration::from_secs(self.ping_interval_secs)
    }
}

impl S3Config {
    fn check(&self, table: &str) -> Result<(), ConfigError> {
        let bad = |why: &str| Err(ConfigError::Invalid(format!("{table}: {why}")));
        if self.bucket.is_empty() {
            return bad("`bucket` is empty");
        }
        if let Some(endpoint) = &self.endpoint
            && !(endpoint.starts_with("https://") || endpoint.starts_with("http://"))
        {
            return bad("`endpoint` must be an https:// or http:// URL");
        }
        if self.endpoint_ca.is_some() && self.endpoint.is_none() {
            return bad("`endpoint_ca` is only for an `endpoint`");
        }
        if self.access_key_id.is_some() != self.secret_access_key_file.is_some() {
            return bad("set `access_key_id` and `secret_access_key_file` together");
        }
        Ok(())
    }
}

fn set(table: &mut toml::Table, keys: &[&str], value: &str) -> Result<(), ConfigError> {
    let (last, parents) = keys
        .split_last()
        .ok_or_else(|| ConfigError::Invalid("empty override".into()))?;
    let mut current = table;
    for key in parents {
        current = current
            .entry((*key).to_owned())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()))
            .as_table_mut()
            .ok_or_else(|| ConfigError::Invalid(format!("`{key}` must be a table")))?;
    }
    let parsed = if NUMBERS.contains(last) {
        toml::Value::Integer(
            value
                .parse()
                .map_err(|_| ConfigError::Invalid(format!("`{last}` must be a number")))?,
        )
    } else {
        toml::Value::String(value.to_owned())
    };
    current.insert((*last).to_owned(), parsed);
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    const FILE: &str = r#"
database_url = "postgres://scribant@db/scribant"
master_key_file = "/etc/scribant/master.key"
master_key_passphrase_file = "/run/secrets/master_key_passphrase"
files_dir = "/var/lib/scribant/files"
search_dir = "/var/lib/scribant/search"
[tls]
mode = "builtin"
cert = "/etc/scribant/cert.pem"
key = "/etc/scribant/key.pem"
"#;

    fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn reads_a_file_with_defaults() {
        let config = Config::parse(FILE, env(&[("HOME", "/root")])).unwrap();
        assert_eq!(config.listen, default_listen());
        assert_eq!(config.ping_interval_secs, 30);
        assert_eq!(config.max_connections, 10_000);
        assert!((16..=80).contains(&config.database_connections));
        assert_eq!(config.header_timeout_secs, 30);
        assert!(matches!(config.tls, Tls::Builtin { .. }));
        assert_eq!(config.mail, MailConfig::default());
        assert_eq!(config.smtp, None);
    }

    #[test]
    fn only_a_demo_ends() {
        assert_eq!(Config::parse(FILE, env(&[])).unwrap().demo, None);
        let ends = |at: &str| Config::parse(&format!("{FILE}[demo]\nends_at = {at:?}\n"), env(&[]));
        assert_eq!(
            ends("2027-01-05T14:10:00Z").unwrap().demo,
            Some(DemoConfig {
                ends_at: time::macros::datetime!(2027-01-05 14:10 UTC)
            })
        );
        assert!(ends("tomorrow").is_err());
    }

    #[test]
    fn push_goes_through_our_relay_unless_told_otherwise() {
        let config = Config::parse(FILE, env(&[])).unwrap();
        assert_eq!(config.push, PushConfig::default());
        assert!(config.push.enabled);
        assert_eq!(config.push.relay, OUR_PUSH_RELAY);
        let config = Config::parse(
            &format!("{FILE}[push]\nrelay = \"http://push:8080\"\n"),
            env(&[]),
        )
        .unwrap();
        assert_eq!(config.push.relay, "http://push:8080");
        assert!(config.push.enabled);
        let config = Config::parse(&format!("{FILE}[push]\nenabled = false\n"), env(&[])).unwrap();
        assert!(!config.push.enabled);
        for bad in [
            "[push]\nrelay = \"push.example.com\"\n",
            "[push]\nrelay = \"ftp://push.example.com\"\n",
            "[push]\nrelay = \"https://push.example.com/v1\"\n",
            "[push]\nrelays = \"https://push.example.com\"\n",
        ] {
            assert!(
                Config::parse(&format!("{FILE}{bad}"), env(&[])).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn reads_the_push_relays_front() {
        let config = Config::parse(
            &format!(
                "{FILE}[push_front]\nhost = \"push.scribant.example\"\nrelay = \"http://push:8080\"\n"
            ),
            env(&[]),
        )
        .unwrap();
        assert_eq!(
            config.push_front,
            Some(PushFrontConfig {
                host: "push.scribant.example".to_owned(),
                relay: "http://push:8080".to_owned(),
            })
        );
        assert_eq!(Config::parse(FILE, env(&[])).unwrap().push_front, None);
        for bad in [
            "[push_front]\nhost = \"not a host\"\nrelay = \"http://push:8080\"\n",
            "[push_front]\nhost = \"push.scribant.example\"\nrelay = \"https://push:8080\"\n",
            "[push_front]\nhost = \"push.scribant.example\"\nrelay = \"http://push:8080/v1\"\n",
            "[push_front]\nhost = \"push.scribant.example\"\n",
        ] {
            assert!(
                Config::parse(&format!("{FILE}{bad}"), env(&[])).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn reads_smtp_settings() {
        let config = Config::parse(
            &format!(
                "{FILE}[smtp]\nhostname = \"mx.acme.example\"\nclamav = \"tcp:clamav:3310\"\n"
            ),
            env(&[]),
        )
        .unwrap();
        let smtp = config.smtp.unwrap();
        assert_eq!(smtp.listen, "[::]:25".parse().unwrap());
        assert_eq!(smtp.hostname, "mx.acme.example");
        assert_eq!(smtp.clamav.as_deref(), Some("tcp:clamav:3310"));
        for bad in [
            "[smtp]\n",
            "[smtp]\nhostname = \"not a host\"\n",
            "[smtp]\nhostname = \"mx.acme.example\"\nclamav = \"clamav:3310\"\n",
            "[smtp]\nhostname = \"mx.acme.example\"\nroles = [\"smtp\"]\n",
        ] {
            assert!(
                Config::parse(&format!("{FILE}{bad}"), env(&[])).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn reads_settings_for_mail_going_out() {
        let config = Config::parse(&format!("{FILE}[mail]\n"), env(&[])).unwrap();
        assert_eq!(config.mail.direct_port, 25);
        assert_eq!(config.mail.hostname, None);
        assert_eq!(config.mail.relay, None);
        let config = Config::parse(
            &format!(
                "{FILE}[mail]\nhostname = \"scribant.acme.example\"\ndirect_port = 2525\n\
                 [mail.relay]\nhost = \"smtp.mailgun.org\"\nusername = \"postmaster@acme.example\"\n\
                 password_file = \"/run/secrets/relay_password\"\n"
            ),
            env(&[]),
        )
        .unwrap();
        assert_eq!(
            config.mail.hostname.as_deref(),
            Some("scribant.acme.example")
        );
        assert_eq!(config.mail.direct_port, 2525);
        let relay = config.mail.relay.unwrap();
        assert_eq!(relay.host, "smtp.mailgun.org");
        assert_eq!(relay.port, 587);
        assert_eq!(relay.tls, RelayTls::Starttls);
        assert_eq!(
            relay.password_file.as_deref(),
            Some(std::path::Path::new("/run/secrets/relay_password"))
        );
        let config = Config::parse(
            &format!(
                "{FILE}[mail.relay]\nhost = \"127.0.0.1\"\nport = 465\ntls = \"implicit\"\nca_file = \"/ca.pem\"\n"
            ),
            env(&[]),
        )
        .unwrap();
        let relay = config.mail.relay.unwrap();
        assert_eq!((relay.port, relay.tls), (465, RelayTls::Implicit));
        assert_eq!(relay.mailgun, None);
        // Mailgun's events, added later in a table of their own, as `init-mailgun` adds them.
        let config = Config::parse(
            &format!(
                "{FILE}[mail.relay]\nhost = \"smtp.mailgun.org\"\n\n[smtp]\nhostname = \"mx.acme.example\"\n\n\
                 [mail.relay.mailgun]\nsigning_key_file = \"/run/secrets/mailgun_signing_key\"\n"
            ),
            env(&[]),
        )
        .unwrap();
        assert_eq!(
            config.mail.relay.unwrap().mailgun.unwrap().signing_key_file,
            std::path::Path::new("/run/secrets/mailgun_signing_key")
        );
        for bad in [
            "[mail]\nhostname = \"not a host\"\n",
            "[mail]\ndirect_port = 0\n",
            "[mail.relay]\nport = 587\n",
            "[mail.relay]\nhost = \"smtp.mailgun.org\"\nusername = \"x\"\n",
            "[mail.relay]\nhost = \"smtp.mailgun.org\"\ntls = \"none\"\n",
            "[mail.relay]\nhost = \"smtp.mailgun.org\"\npassword = \"x\"\n",
            "[mail.relay]\nhost = \"smtp.mailgun.org\"\n[mail.relay.mailgun]\nsigning_key = \"x\"\n",
        ] {
            assert!(
                Config::parse(&format!("{FILE}{bad}"), env(&[])).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn reads_mail_settings() {
        let config = Config::parse(
            &format!(
                "{FILE}[mail]\nspf_include = [\"mailgun.org\"]\nnameservers = [\"127.0.0.1:5353\", \"[::1]:53\"]\n"
            ),
            env(&[]),
        )
        .unwrap();
        assert_eq!(config.mail.spf_include, ["mailgun.org"]);
        assert_eq!(
            config.mail.nameservers,
            [
                SocketAddr::from(([127, 0, 0, 1], 5353)),
                "[::1]:53".parse().unwrap()
            ]
        );
        for bad in [
            "[mail]\nspf_include = [\"not a domain\"]\n",
            "[mail]\nnameservers = [\"127.0.0.1\"]\n",
            "[mail]\nrelay = \"x\"\n",
        ] {
            assert!(
                Config::parse(&format!("{FILE}{bad}"), env(&[])).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn the_environment_overrides_single_values() {
        let config = Config::parse(
            FILE,
            env(&[
                ("SCRIBANT_TLS_MODE", "proxy"),
                ("SCRIBANT_LISTEN", "127.0.0.1:9000"),
                ("SCRIBANT_WORKERS", "3"),
            ]),
        );
        // Switching to proxy mode while the file names a certificate is refused, not ignored.
        assert!(config.is_err());
        let config = Config::parse(
            "database_url = \"x\"\nmaster_key_file = \"k\"\nmaster_key_passphrase_file = \"p\"\nfiles_dir = \"f\"\nsearch_dir = \"s\"\n[tls]\nmode = \"proxy\"\n",
            env(&[
                ("SCRIBANT_LISTEN", "127.0.0.1:9000"),
                ("SCRIBANT_WORKERS", "3"),
            ]),
        )
        .unwrap();
        assert_eq!(config.listen.port(), 9000);
        assert_eq!(config.workers, 3);
        assert_eq!(config.tls, Tls::Proxy);
    }

    #[test]
    fn a_setting_under_its_old_name_is_refused_with_its_new_one() {
        let error = Config::parse(FILE, env(&[("COLDLINE_WORKERS", "3")])).unwrap_err();
        assert_eq!(
            error.to_string(),
            "invalid configuration: COLDLINE_WORKERS is named SCRIBANT_WORKERS now"
        );
        // The CLI's own variables too.
        assert!(Config::parse(FILE, env(&[("COLDLINE_CLI_DIR", "/x")])).is_err());
    }

    #[test]
    fn unknown_settings_are_errors() {
        assert!(Config::parse(&format!("{FILE}\nworkerz = 3\n"), env(&[])).is_err());
        assert!(Config::parse(FILE, env(&[("SCRIBANT_WORKERZ", "3")])).is_err());
        assert!(Config::parse(FILE, env(&[("SCRIBANT_WORKERS", "three")])).is_err());
        assert!(Config::parse(FILE, env(&[("SCRIBANT_PING_INTERVAL_SECS", "120")])).is_err());
        assert!(
            Config::parse(
                "master_key_file = \"k\"\nmaster_key_passphrase_file = \"p\"\nfiles_dir = \"f\"\nsearch_dir = \"s\"\n[tls]\nmode = \"proxy\"\n",
                env(&[])
            )
            .is_err(),
            "no database"
        );
        assert!(
            Config::parse(
                "database_url = \"x\"\nfiles_dir = \"f\"\nsearch_dir = \"s\"\n[tls]\nmode = \"proxy\"\n",
                env(&[])
            )
            .is_err(),
            "no master key"
        );
        assert!(
            Config::parse(
                "database_url = \"x\"\nmaster_key_file = \"k\"\nfiles_dir = \"f\"\nsearch_dir = \"s\"\n[tls]\nmode = \"proxy\"\n",
                env(&[])
            )
            .is_err(),
            "no passphrase"
        );
        assert!(
            Config::parse(
                "database_url = \"x\"\nmaster_key_file = \"k\"\nmaster_key_passphrase_file = \"p\"\nsearch_dir = \"s\"\n[tls]\nmode = \"proxy\"\n",
                env(&[])
            )
            .is_err(),
            "nowhere for files"
        );
        assert!(
            Config::parse(
                "database_url = \"x\"\nmaster_key_file = \"k\"\nmaster_key_passphrase_file = \"p\"\nfiles_dir = \"f\"\n[tls]\nmode = \"proxy\"\n",
                env(&[])
            )
            .is_err(),
            "nowhere for the search index"
        );
    }

    fn tls(table: &str) -> Result<Tls, ConfigError> {
        Config::parse(
            &format!(
                "database_url = \"x\"\nmaster_key_file = \"k\"\nmaster_key_passphrase_file = \"p\"\nfiles_dir = \"f\"\nsearch_dir = \"s\"\n[tls]\n{table}"
            ),
            env(&[]),
        )
        .map(|c| c.tls)
    }

    /// A configuration with `storage` for its file storage settings.
    fn storage(storage: &str) -> Result<Config, ConfigError> {
        Config::parse(
            &format!(
                "database_url = \"x\"\nmaster_key_file = \"k\"\nmaster_key_passphrase_file = \"p\"\nsearch_dir = \"s\"\n{storage}\n[tls]\nmode = \"proxy\"\n"
            ),
            [],
        )
    }

    #[test]
    fn backups_are_set_in_the_console_unless_the_instance_says_not() {
        let ours = storage("files_dir = \"f\"").unwrap();
        assert!(ours.backups.console);
        let hosted = storage("files_dir = \"f\"\n[backups]\nconsole = false").unwrap();
        assert!(!hosted.backups.console);
        assert!(
            storage("files_dir = \"f\"\n[backups]\nconsol = false").is_err(),
            "a setting that is not one"
        );
    }

    #[test]
    fn file_storage_is_a_directory_or_a_bucket() {
        let dir = storage("files_dir = \"f\"").unwrap();
        assert_eq!(dir.files_dir, Some(PathBuf::from("f")));
        assert_eq!(dir.files_s3, None);

        let s3 = storage("[files_s3]\nbucket = \"scribant\"").unwrap();
        let bucket = s3.files_s3.unwrap();
        assert_eq!(bucket.bucket, "scribant");
        assert_eq!(bucket.region, "us-east-1");
        assert_eq!(bucket.endpoint, None);

        let full = storage(
            "[files_s3]\nbucket = \"b\"\nregion = \"eu-west-1\"\nendpoint = \"http://s3:8333\"\nendpoint_ca = \"ca.pem\"\naccess_key_id = \"id\"\nsecret_access_key_file = \"/run/secrets/s3\"",
        )
        .unwrap()
        .files_s3
        .unwrap();
        assert_eq!(full.endpoint.as_deref(), Some("http://s3:8333"));
        assert_eq!(
            full.secret_access_key_file,
            Some(PathBuf::from("/run/secrets/s3"))
        );

        // From the environment.
        let env = Config::parse(
            "database_url = \"x\"\nmaster_key_file = \"k\"\nmaster_key_passphrase_file = \"p\"\nsearch_dir = \"s\"\n[tls]\nmode = \"proxy\"\n",
            [
                ("SCRIBANT_FILES_S3_BUCKET".to_owned(), "b".to_owned()),
                ("SCRIBANT_FILES_S3_ENDPOINT".to_owned(), "https://s3.example.org".to_owned()),
            ],
        )
        .unwrap()
        .files_s3
        .unwrap();
        assert_eq!(env.bucket, "b");
        assert_eq!(env.endpoint.as_deref(), Some("https://s3.example.org"));

        // A bucket for backups is checked the same way; the admin's URL is not a setting.
        let backups = Config::parse(
            "database_url = \"x\"\nmaster_key_file = \"k\"\nmaster_key_passphrase_file = \"p\"\nsearch_dir = \"s\"\nfiles_dir = \"f\"\n[backup_s3]\nbucket = \"backups\"\n[tls]\nmode = \"proxy\"\n",
            [(
                "SCRIBANT_ADMIN_DATABASE_URL".to_owned(),
                "postgres://admin@db/scribant".to_owned(),
            )],
        )
        .unwrap();
        assert_eq!(backups.backup_s3.unwrap().bucket, "backups");
        assert!(
            storage("files_dir = \"f\"\n[backup_s3]\nbucket = \"\"").is_err(),
            "an empty backup bucket"
        );

        for (settings, why) in [
            ("", "neither"),
            ("files_dir = \"f\"\n[files_s3]\nbucket = \"b\"", "both"),
            ("[files_s3]\nbucket = \"\"", "an empty bucket"),
            (
                "[files_s3]\nbucket = \"b\"\nendpoint = \"s3:8333\"",
                "an endpoint without a scheme",
            ),
            (
                "[files_s3]\nbucket = \"b\"\nendpoint_ca = \"ca.pem\"",
                "a CA without an endpoint",
            ),
            (
                "[files_s3]\nbucket = \"b\"\naccess_key_id = \"id\"",
                "an id without its secret",
            ),
            (
                "[files_s3]\nbucket = \"b\"\nsecret_access_key_file = \"s\"",
                "a secret without its id",
            ),
            (
                "[files_s3]\nbucket = \"b\"\nsecret_access_key = \"s\"",
                "a secret in the file",
            ),
        ] {
            assert!(storage(settings).is_err(), "{why}");
        }
    }

    #[test]
    fn acme_settings_are_checked() {
        let Tls::Acme(acme) = tls(
            "mode = \"acme\"\ndomains = [\"Scribant.Example.org.\"]\nstate_dir = \"/var/lib/scribant/acme\"\n",
        )
        .unwrap() else {
            panic!("not acme");
        };
        assert_eq!(acme.domains, ["scribant.example.org"]);
        assert_eq!(acme.directory, LETS_ENCRYPT);
        assert_eq!(acme.challenge, Challenge::TlsAlpn01);
        assert_eq!(acme.http_listen, None);
        let Tls::Acme(acme) = tls(
            "mode = \"acme\"\ndomains = [\"scribant.example.org\"]\ncontact = [\"ops@example.org\"]\nchallenge = \"http-01\"\nhttp_listen = \"127.0.0.1:8081\"\nstate_dir = \"a\"\ndirectory = \"https://acme.example.org/dir\"\ndirectory_ca = \"ca.pem\"\n",
        )
        .unwrap() else {
            panic!("not acme");
        };
        assert_eq!(acme.challenge, Challenge::Http01);
        assert_eq!(acme.http_listen, Some("127.0.0.1:8081".parse().unwrap()));
        assert_eq!(acme.contact, ["ops@example.org"]);
        assert_eq!(acme.directory_ca, Some(PathBuf::from("ca.pem")));
        for (table, why) in [
            ("mode = \"acme\"\nstate_dir = \"a\"\n", "no domains"),
            (
                "mode = \"acme\"\ndomains = []\nstate_dir = \"a\"\n",
                "empty domains",
            ),
            (
                "mode = \"acme\"\ndomains = [\"localhost\"]\nstate_dir = \"a\"\n",
                "not a domain",
            ),
            (
                "mode = \"acme\"\ndomains = [\"a b.example\"]\nstate_dir = \"a\"\n",
                "a space",
            ),
            (
                "mode = \"acme\"\ndomains = [\"x.example\"]\n",
                "no state_dir",
            ),
            (
                "mode = \"acme\"\ndomains = [\"x.example\"]\nstate_dir = \"a\"\nchallenge = \"http-01\"\n",
                "http-01 without http_listen",
            ),
            (
                "mode = \"acme\"\ndomains = [\"x.example\"]\nstate_dir = \"a\"\nhttp_listen = \"127.0.0.1:80\"\n",
                "http_listen without http-01",
            ),
            (
                "mode = \"acme\"\ndomains = [\"x.example\"]\nstate_dir = \"a\"\nchallenge = \"dns-01\"\n",
                "dns-01",
            ),
            (
                "mode = \"acme\"\ndomains = [\"x.example\"]\nstate_dir = \"a\"\ndirectory = \"http://acme\"\n",
                "plain http",
            ),
            (
                "mode = \"acme\"\ndomains = [\"x.example\"]\nstate_dir = \"a\"\ncontact = [\"nobody\"]\n",
                "bad contact",
            ),
            (
                "mode = \"acme\"\ndomains = [\"x.example\"]\nstate_dir = \"a\"\ncert = \"c\"\n",
                "a cert",
            ),
            (
                "mode = \"proxy\"\ndomains = [\"x.example\"]\n",
                "domains in proxy mode",
            ),
            (
                "mode = \"builtin\"\ncert = \"c\"\nkey = \"k\"\nstate_dir = \"a\"\n",
                "state_dir in builtin mode",
            ),
        ] {
            assert!(tls(table).is_err(), "{why}");
        }
    }
}
