//! Certificates from an ACME authority such as Let's Encrypt (spec 6.9, decision 0037).
//!
//! TLS still ends at the server, so sign-in keeps its binding to the TLS exporter
//! (decision 0010). The server orders one certificate covering every configured domain,
//! proves control of them with a TLS-ALPN-01 or HTTP-01 challenge, keeps the certificate,
//! its key and the ACME account in `state_dir`, and renews when a third of the
//! certificate's life is left. A restart serves the stored certificate at once. A failed
//! order is tried again later, while the current certificate keeps being served: a minute
//! later, then twice as long after each failure, up to six hours. The wait is kept in
//! `state_dir`, so a restart does not cut it short, and an upgrade of a misconfigured
//! install does not use up the authority's limit on failed validations. Beside it is why the
//! last order failed, which setup shows; and removing it has the server order again at once,
//! as `scribant retry-certificate` does once what was wrong is put right.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use anyhow::Context as _;
use axum::Router;
use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::routing::get;
use instant_acme::{
    Account, AccountCredentials, AuthorizationStatus, BodyWrapper, BytesResponse, ChallengeType,
    HttpClient, Identifier, NewAccount, NewOrder, Order, OrderStatus, RetryPolicy,
};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use rustls_pki_types::pem::PemObject as _;
use rustls_pki_types::{CertificateDer, PrivateKeyDer};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use tokio::sync::watch;

use crate::config::{AcmeConfig, Challenge};

/// The ALPN protocol of TLS-ALPN-01 (RFC 8737).
pub(crate) const ACME_TLS_ALPN: &[u8] = b"acme-tls/1";

/// The first wait after a failed order; it doubles up to [`MAX_RETRY`].
const FIRST_RETRY: Duration = Duration::from_mins(1);
const MAX_RETRY: Duration = Duration::from_hours(6);

/// How long to wait after `failures` failures in a row: [`FIRST_RETRY`], doubling each time,
/// at most [`MAX_RETRY`].
fn backoff(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(16);
    FIRST_RETRY.saturating_mul(1 << doublings).min(MAX_RETRY)
}

/// How often a server that waits after a failure looks for having been told to try again.
const LOOK: Duration = Duration::from_secs(2);

/// Failed orders in a row, when the next may be made, and why the last failed. Kept in
/// `state_dir` while orders fail, and removed when one succeeds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Retry {
    failures: u32,
    #[serde(with = "time::serde::rfc3339::option")]
    not_before: Option<OffsetDateTime>,
    #[serde(default)]
    reason: String,
}

impl Retry {
    /// One more failure at `now`, for `reason`: the next order waits for the back-off.
    fn failed(&self, now: OffsetDateTime, reason: String) -> (Self, Duration) {
        let failures = self.failures.saturating_add(1);
        let wait = backoff(failures);
        let not_before = time::Duration::try_from(wait).ok().map(|w| now + w);
        (
            Self {
                failures,
                not_before,
                reason,
            },
            wait,
        )
    }
}

/// The longest wait between checks of the certificate, so a clock change or a revoked
/// certificate is noticed within a day.
const MAX_CHECK: Duration = Duration::from_hours(12);

/// Files in `state_dir`.
const ACCOUNT_FILE: &str = "account.json";
const CERT_FILE: &str = "certificate.pem";
const KEY_FILE: &str = "certificate.key";
const RETRY_FILE: &str = "retry.json";

/// The certificates the server presents, and the answers to challenges in progress.
#[derive(Debug, Default)]
pub(crate) struct Certificates {
    /// The current certificate, by lower-case domain.
    current: RwLock<HashMap<String, Arc<CertifiedKey>>>,
    /// TLS-ALPN-01 challenge certificates, by domain.
    alpn: RwLock<HashMap<String, Arc<CertifiedKey>>>,
    /// HTTP-01 key authorizations, by token.
    http: RwLock<HashMap<String, String>>,
}

impl ResolvesServerCert for Certificates {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let name = hello.server_name()?.to_ascii_lowercase();
        let challenge = hello
            .alpn()
            .is_some_and(|mut protocols| protocols.any(|p| p == ACME_TLS_ALPN));
        let table = if challenge { &self.alpn } else { &self.current };
        table
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&name)
            .cloned()
    }
}

/// The certificates as the SMTP gateway presents them (decision 0098): by name, as for HTTPS;
/// and, since a sending server often gives no name, the instance's certificate when it does
/// not. No challenge is answered here.
#[derive(Debug)]
pub(crate) struct ForMail(pub(crate) Arc<Certificates>);

impl ResolvesServerCert for ForMail {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let current = self
            .0
            .current
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        for_mail(&current, hello.server_name())
    }
}

/// The certificate for `name`, or, for a name it does not cover or no name, any: they are one
/// certificate, installed under each of its domains.
fn for_mail(
    current: &HashMap<String, Arc<CertifiedKey>>,
    name: Option<&str>,
) -> Option<Arc<CertifiedKey>> {
    name.and_then(|name| current.get(&name.to_ascii_lowercase()))
        .or_else(|| current.values().next())
        .cloned()
}

impl Certificates {
    fn install(&self, domains: &[String], key: CertifiedKey) {
        let key = Arc::new(key);
        let mut current = self.current.write().unwrap_or_else(PoisonError::into_inner);
        current.clear();
        for domain in domains {
            current.insert(domain.clone(), Arc::clone(&key));
        }
    }

    /// The answer to the HTTP-01 challenge `token`, while it is in progress.
    pub(crate) fn http_answer(&self, token: &str) -> Option<String> {
        self.http
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(token)
            .cloned()
    }
}

/// The HTTPS client that talks to the authority, trusting the system's roots or only
/// `directory_ca` (see [`crate::https`]).
struct Client(
    hyper_util::client::legacy::Client<
        hyper_rustls::HttpsConnector<hyper_util::client::legacy::connect::HttpConnector>,
        BodyWrapper<bytes::Bytes>,
    >,
);

impl Client {
    fn new(directory_ca: Option<&Path>) -> anyhow::Result<Self> {
        let connector = crate::https::connector(crate::https::client_config(directory_ca)?, false);
        Ok(Self(
            hyper_util::client::legacy::Client::builder(hyper_util::rt::TokioExecutor::new())
                .build(connector),
        ))
    }
}

impl HttpClient for Client {
    fn request(
        &self,
        request: http::Request<BodyWrapper<bytes::Bytes>>,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<BytesResponse, instant_acme::Error>> + Send>>
    {
        let response = self.0.request(request);
        Box::pin(async move {
            response
                .await
                .map(BytesResponse::from)
                .map_err(|e| instant_acme::Error::Other(Box::new(e)))
        })
    }
}

/// The served key and chain, made ready for rustls.
fn certified(chain_pem: &str, key_pem: &str) -> anyhow::Result<CertifiedKey> {
    let chain = CertificateDer::pem_slice_iter(chain_pem.as_bytes())
        .collect::<Result<Vec<_>, _>>()
        .context("reading the certificate chain")?;
    anyhow::ensure!(!chain.is_empty(), "the certificate chain is empty");
    let key = PrivateKeyDer::from_pem_slice(key_pem.as_bytes()).context("reading the key")?;
    let signing = rustls::crypto::ring::sign::any_supported_type(&key)
        .context("the certificate's key is of a kind rustls cannot use")?;
    Ok(CertifiedKey::new(chain, signing))
}

/// What the leaf certificate covers, and when it is valid.
struct Leaf {
    names: Vec<String>,
    not_before: OffsetDateTime,
    not_after: OffsetDateTime,
}

fn leaf(chain_pem: &str) -> anyhow::Result<Leaf> {
    let first = CertificateDer::pem_slice_iter(chain_pem.as_bytes())
        .next()
        .context("the certificate chain is empty")??;
    let (_, cert) =
        x509_parser::parse_x509_certificate(&first).context("parsing the certificate")?;
    let names = cert
        .subject_alternative_name()
        .ok()
        .flatten()
        .map(|san| {
            san.value
                .general_names
                .iter()
                .filter_map(|n| match n {
                    x509_parser::extensions::GeneralName::DNSName(d) => {
                        Some(d.to_ascii_lowercase())
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let time = |t: x509_parser::time::ASN1Time| {
        OffsetDateTime::from_unix_timestamp(t.timestamp()).context("a certificate date")
    };
    Ok(Leaf {
        names,
        not_before: time(cert.validity().not_before)?,
        not_after: time(cert.validity().not_after)?,
    })
}

/// When a certificate is due for renewal: once a third of its life is left.
fn renew_at(leaf: &Leaf) -> OffsetDateTime {
    leaf.not_after - (leaf.not_after - leaf.not_before) / 3
}

/// Writes `contents` to `dir/name` for the server's user only, replacing it whole.
fn write_private(dir: &Path, name: &str, contents: &str) -> anyhow::Result<()> {
    use std::io::Write as _;
    let path = dir.join(name);
    let beside = dir.join(format!("{name}.new"));
    let _ = std::fs::remove_file(&beside);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options
        .open(&beside)
        .with_context(|| format!("writing {}", beside.display()))?;
    file.write_all(contents.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&beside, &path).with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}

/// The account's credentials, with the directory they belong to.
#[derive(Serialize, Deserialize)]
struct StoredAccount {
    directory: String,
    credentials: AccountCredentials,
}

/// The files in `state_dir` that the certificate's chain and its key are kept in.
pub(crate) fn files(state_dir: &Path) -> (PathBuf, PathBuf) {
    (state_dir.join(CERT_FILE), state_dir.join(KEY_FILE))
}

/// Keeps the certificate for `config`'s domains current.
pub(crate) struct Acme {
    config: AcmeConfig,
    certs: Arc<Certificates>,
}

impl Acme {
    /// Makes `state_dir` if needed and serves any certificate stored there that still covers
    /// the domains, so a restart serves at once.
    ///
    /// # Errors
    /// If the directory cannot be made or a stored file cannot be read.
    pub(crate) fn new(config: AcmeConfig, certs: Arc<Certificates>) -> anyhow::Result<Self> {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder
            .create(&config.state_dir)
            .with_context(|| format!("tls state_dir {}", config.state_dir.display()))?;
        let acme = Self { config, certs };
        // One that lacks a name just added is served at the names it has, so that the others go
        // on working while another is ordered, however long that takes (decision 0199).
        if let Some((chain, key, names)) = acme.kept()? {
            match certified(&chain, &key) {
                Ok(served) => acme.certs.install(&names, served),
                Err(error) => tracing::warn!(%error, "the stored certificate cannot be used"),
            }
        }
        Ok(acme)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.config.state_dir.join(name)
    }

    /// The stored chain and key, if both are there and can be read, and which of the domains
    /// the chain covers.
    fn kept(&self) -> anyhow::Result<Option<(String, String, Vec<String>)>> {
        let (cert, key) = (self.path(CERT_FILE), self.path(KEY_FILE));
        if !cert.exists() || !key.exists() {
            return Ok(None);
        }
        let chain = std::fs::read_to_string(&cert)?;
        let key = std::fs::read_to_string(&key)?;
        match leaf(&chain) {
            Ok(l) => {
                let mut covered = self.config.domains.clone();
                covered.retain(|d| l.names.contains(d));
                Ok(Some((chain, key, covered)))
            }
            Err(error) => {
                tracing::warn!(%error, "the stored certificate cannot be read; ordering another");
                Ok(None)
            }
        }
    }

    /// The stored chain and key, if both are there and the chain covers every domain.
    fn stored(&self) -> anyhow::Result<Option<(String, String)>> {
        Ok(match self.kept()? {
            Some((chain, key, names)) if names.len() == self.config.domains.len() => {
                Some((chain, key))
            }
            Some(_) => {
                tracing::info!(
                    "the stored certificate does not cover every domain; ordering another"
                );
                None
            }
            None => None,
        })
    }

    /// The failures kept from before a restart. A file that cannot be read counts as none.
    fn retry(&self) -> Retry {
        let path = self.path(RETRY_FILE);
        if !path.exists() {
            return Retry::default();
        }
        match std::fs::read(&path)
            .map_err(anyhow::Error::from)
            .and_then(|b| Ok(serde_json::from_slice(&b)?))
        {
            Ok(retry) => retry,
            Err(error) => {
                tracing::warn!(%error, "the stored retry state cannot be read; ignoring it");
                Retry::default()
            }
        }
    }

    /// Keeps `retry`, or removes it once there are no failures to remember. A failure here is
    /// logged: the back-off still holds until the server restarts.
    fn keep_retry(&self, retry: &Retry) {
        let kept = if retry.failures == 0 {
            match std::fs::remove_file(self.path(RETRY_FILE)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
                _ => Ok(()),
            }
        } else {
            serde_json::to_string(retry)
                .map_err(anyhow::Error::from)
                .and_then(|json| write_private(&self.config.state_dir, RETRY_FILE, &json))
        };
        if let Err(error) = kept {
            tracing::warn!(error = %format!("{error:#}"), "keeping the retry state");
        }
    }

    /// When the stored certificate needs renewing; now if there is none.
    fn due(&self) -> anyhow::Result<OffsetDateTime> {
        Ok(match self.stored()? {
            Some((chain, _)) => renew_at(&leaf(&chain)?),
            None => OffsetDateTime::now_utc(),
        })
    }

    async fn account(&self) -> anyhow::Result<Account> {
        let builder = || -> anyhow::Result<_> {
            let client = Client::new(self.config.directory_ca.as_deref())?;
            Ok(Account::builder_with_http(Box::new(client)))
        };
        let path = self.path(ACCOUNT_FILE);
        if path.exists() {
            let stored: StoredAccount = serde_json::from_slice(&std::fs::read(&path)?)
                .with_context(|| format!("reading {}", path.display()))?;
            if stored.directory == self.config.directory {
                return Ok(builder()?.from_credentials(stored.credentials).await?);
            }
            tracing::info!("the ACME directory has changed; making a new account");
        }
        let contact: Vec<String> = self
            .config
            .contact
            .iter()
            .map(|c| format!("mailto:{c}"))
            .collect();
        let contact: Vec<&str> = contact.iter().map(String::as_str).collect();
        let (account, credentials) = builder()?
            .create(
                &NewAccount {
                    contact: &contact,
                    terms_of_service_agreed: true,
                    only_return_existing: false,
                },
                self.config.directory.clone(),
                None,
            )
            .await?;
        write_private(
            &self.config.state_dir,
            ACCOUNT_FILE,
            &serde_json::to_string(&StoredAccount {
                directory: self.config.directory.clone(),
                credentials,
            })?,
        )?;
        Ok(account)
    }

    /// Orders a certificate for every domain, answers its challenges, and stores and serves
    /// it.
    async fn order(&self) -> anyhow::Result<()> {
        let account = self.account().await?;
        let identifiers: Vec<Identifier> = self
            .config
            .domains
            .iter()
            .map(|d| Identifier::Dns(d.clone()))
            .collect();
        let mut order = account.new_order(&NewOrder::new(&identifiers)).await?;
        let mut answered = Vec::new();
        let result = async {
            let mut authorizations = order.authorizations();
            while let Some(authorization) = authorizations.next().await {
                let mut authorization = authorization?;
                match authorization.status {
                    AuthorizationStatus::Valid => continue,
                    AuthorizationStatus::Pending => {}
                    other => anyhow::bail!("an authorization is {other:?}"),
                }
                let kind = match self.config.challenge {
                    Challenge::TlsAlpn01 => ChallengeType::TlsAlpn01,
                    Challenge::Http01 => ChallengeType::Http01,
                };
                let wanted = format!("{kind:?}");
                let mut challenge = authorization
                    .challenge(kind)
                    .with_context(|| format!("the authority offers no {wanted} challenge"))?;
                let domain = challenge.identifier().to_string().to_ascii_lowercase();
                let answer = challenge.key_authorization();
                match self.config.challenge {
                    Challenge::TlsAlpn01 => {
                        let key = alpn_certificate(&domain, answer.digest().as_ref())?;
                        self.certs
                            .alpn
                            .write()
                            .unwrap_or_else(PoisonError::into_inner)
                            .insert(domain.clone(), Arc::new(key));
                        answered.push(Answer::Alpn(domain));
                    }
                    Challenge::Http01 => {
                        let token = challenge.token.clone();
                        self.certs
                            .http
                            .write()
                            .unwrap_or_else(PoisonError::into_inner)
                            .insert(token.clone(), answer.as_str().to_owned());
                        answered.push(Answer::Http(token));
                    }
                }
                challenge.set_ready().await?;
            }
            let status = order.poll_ready(&RetryPolicy::default()).await?;
            if status != OrderStatus::Ready {
                anyhow::bail!(
                    "{}",
                    refusal(&mut order)
                        .await
                        .unwrap_or_else(|| format!("the order is {status:?}"))
                );
            }
            let key = order.finalize().await?;
            let chain = order.poll_certificate(&RetryPolicy::default()).await?;
            Ok((chain, key))
        }
        .await;
        for answer in answered {
            match answer {
                Answer::Alpn(domain) => {
                    self.certs
                        .alpn
                        .write()
                        .unwrap_or_else(PoisonError::into_inner)
                        .remove(&domain);
                }
                Answer::Http(token) => {
                    self.certs
                        .http
                        .write()
                        .unwrap_or_else(PoisonError::into_inner)
                        .remove(&token);
                }
            }
        }
        let (chain, key) = result?;
        let served = certified(&chain, &key)?;
        write_private(&self.config.state_dir, KEY_FILE, &key)?;
        write_private(&self.config.state_dir, CERT_FILE, &chain)?;
        self.certs.install(&self.config.domains, served);
        tracing::info!(domains = ?self.config.domains, "certificate issued");
        Ok(())
    }

    /// Keeps the certificate current until `stopping` turns true.
    pub(crate) async fn run(self, mut stopping: watch::Receiver<bool>) {
        let mut retry = self.retry();
        loop {
            let wait = match self.due() {
                Ok(due) => {
                    // After failures, not before the back-off is over, even across a restart.
                    let due = retry.not_before.map_or(due, |n| due.max(n));
                    // Read after `due`, which is now itself when there is no certificate.
                    let left = due - OffsetDateTime::now_utc();
                    if left.is_positive() {
                        Duration::try_from(left).unwrap_or(MAX_CHECK).min(MAX_CHECK)
                    } else {
                        match self.order().await {
                            Ok(()) => {
                                retry = Retry::default();
                                self.keep_retry(&retry);
                                continue;
                            }
                            Err(error) => {
                                let error = format!("{error:#}");
                                let (next, wait) =
                                    retry.failed(OffsetDateTime::now_utc(), error.clone());
                                retry = next;
                                self.keep_retry(&retry);
                                tracing::error!(
                                    error,
                                    failures = retry.failures,
                                    ?wait,
                                    "ordering a certificate failed"
                                );
                                wait
                            }
                        }
                    }
                }
                Err(error) => {
                    let (next, wait) =
                        retry.failed(OffsetDateTime::now_utc(), format!("{error:#}"));
                    retry = next;
                    tracing::error!(%error, ?wait, "reading the stored certificate");
                    wait
                }
            };
            tokio::select! {
                _ = stopping.wait_for(|s| *s) => return,
                () = tokio::time::sleep(wait) => {}
                () = self.told_to_retry() => {
                    tracing::info!("told to order a certificate again");
                    retry = Retry::default();
                }
            }
        }
    }

    /// Returns once the kept failures have been removed, as [`retry_now`] does; never, if there
    /// are none kept.
    async fn told_to_retry(&self) {
        let path = self.path(RETRY_FILE);
        if !path.exists() {
            return std::future::pending().await;
        }
        while path.exists() {
            tokio::time::sleep(LOOK).await;
        }
    }
}

/// What the authority said of each name it could not check, such as what answered there instead
/// of this server.
async fn refusal(order: &mut Order) -> Option<String> {
    let mut said = Vec::new();
    let mut authorizations = order.authorizations();
    while let Some(Ok(mut authorization)) = authorizations.next().await {
        let Ok(state) = authorization.refresh().await else {
            continue;
        };
        for problem in state.challenges.iter().filter_map(|c| c.error.as_ref()) {
            said.push(
                problem
                    .detail
                    .clone()
                    .unwrap_or_else(|| problem.to_string()),
            );
        }
    }
    (!said.is_empty()).then(|| said.join("; "))
}

/// How the certificate stands, by what the server keeps in `state_dir`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CertificateState {
    /// There is one for every domain, good until then.
    Ready(OffsetDateTime),
    /// The last order failed.
    Failed {
        /// Why, as the authority or the connection to it said.
        reason: String,
        /// When the server orders again by itself.
        again: Option<OffsetDateTime>,
    },
    /// None yet, and no order has failed: one is being made, or the server does not run.
    Waiting,
}

/// How the certificate for `config`'s domains stands. A certificate that could not be renewed
/// says why, though it may still be good.
///
/// # Errors
/// If a stored certificate cannot be read.
pub fn certificate_state(config: &AcmeConfig) -> anyhow::Result<CertificateState> {
    let acme = Acme {
        config: config.clone(),
        certs: Arc::default(),
    };
    let retry = acme.retry();
    if retry.failures > 0 {
        return Ok(CertificateState::Failed {
            reason: retry.reason,
            again: retry.not_before,
        });
    }
    Ok(match acme.stored()? {
        Some((chain, _)) => CertificateState::Ready(leaf(&chain)?.not_after),
        None => CertificateState::Waiting,
    })
}

/// Has a running server order a certificate now, if it is waiting after a failure: the wait is
/// for a server left alone, and whoever asks has put right what was wrong.
///
/// # Errors
/// If what it keeps of the failures cannot be removed.
pub fn retry_now(config: &AcmeConfig) -> anyhow::Result<()> {
    let path = config.state_dir.join(RETRY_FILE);
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(e).with_context(|| format!("removing {}", path.display()))
        }
        _ => Ok(()),
    }
}

enum Answer {
    Alpn(String),
    Http(String),
}

/// The self-signed certificate, and its key, that answer a TLS-ALPN-01 challenge for
/// `domain` (RFC 8737), as PEM.
fn alpn_certificate_pem(domain: &str, digest: &[u8]) -> anyhow::Result<(String, String)> {
    let mut params = rcgen::CertificateParams::new(vec![domain.to_owned()])?;
    params
        .custom_extensions
        .push(rcgen::CustomExtension::new_acme_identifier(digest));
    let key = rcgen::KeyPair::generate()?;
    let cert = params.self_signed(&key)?;
    Ok((cert.pem(), key.serialize_pem()))
}

fn alpn_certificate(domain: &str, digest: &[u8]) -> anyhow::Result<CertifiedKey> {
    let (cert, key) = alpn_certificate_pem(domain, digest)?;
    certified(&cert, &key)
}

async fn http_answer(
    State(certs): State<Arc<Certificates>>,
    UrlPath(token): UrlPath<String>,
) -> Result<String, StatusCode> {
    certs.http_answer(&token).ok_or(StatusCode::NOT_FOUND)
}

/// Serves HTTP-01 answers on `addr` until `stopping` turns true; everything else is 404.
pub(crate) async fn serve_http_challenges(
    addr: SocketAddr,
    certs: Arc<Certificates>,
    mut stopping: watch::Receiver<bool>,
) -> anyhow::Result<(SocketAddr, tokio::task::JoinHandle<()>)> {
    let app = Router::new()
        .route("/.well-known/acme-challenge/{token}", get(http_answer))
        .with_state(certs);
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("tls http_listen {addr}"))?;
    let bound = listener.local_addr()?;
    let task = tokio::spawn(async move {
        let served = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = stopping.wait_for(|s| *s).await;
            })
            .await;
        if let Err(error) = served {
            tracing::warn!(%error, "the HTTP-01 listener failed");
        }
    });
    Ok((bound, task))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn mail_is_given_the_certificate_whatever_name_it_asks_for() {
        let made = rcgen::generate_simple_self_signed(vec!["scribant.example.org".into()]).unwrap();
        let key = certified(&made.cert.pem(), &made.signing_key.serialize_pem()).unwrap();
        let certs = Certificates::default();
        assert!(for_mail(&certs.current.read().unwrap(), None).is_none());
        certs.install(&["scribant.example.org".into(), "acme.example".into()], key);
        let current = certs.current.read().unwrap();
        let by_name = for_mail(&current, Some("ACME.example")).unwrap();
        for asked in [None, Some("mx.elsewhere.example")] {
            assert!(
                Arc::ptr_eq(&for_mail(&current, asked).unwrap(), &by_name),
                "{asked:?}"
            );
        }
    }

    #[test]
    fn failures_back_off_from_a_minute_to_six_hours() {
        let waits: Vec<u64> = (1..=11).map(|n| backoff(n).as_secs() / 60).collect();
        assert_eq!(waits, [1, 2, 4, 8, 16, 32, 64, 128, 256, 360, 360]);
        assert_eq!(backoff(u32::MAX), MAX_RETRY);
    }

    #[test]
    fn a_failure_sets_when_the_next_order_may_be_made() {
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let (once, wait) = Retry::default().failed(now, "no route".into());
        assert_eq!((once.failures, wait), (1, FIRST_RETRY));
        assert_eq!(once.reason, "no route");
        assert_eq!(once.not_before, Some(now + time::Duration::minutes(1)));
        let (twice, wait) = once.failed(now, "no route".into());
        assert_eq!((twice.failures, wait), (2, FIRST_RETRY * 2));
    }

    #[test]
    fn a_name_just_added_leaves_the_others_served() {
        let dir = tempfile::tempdir().unwrap();
        let made = rcgen::generate_simple_self_signed(vec!["old.example".into()]).unwrap();
        std::fs::write(dir.path().join(CERT_FILE), made.cert.pem()).unwrap();
        std::fs::write(dir.path().join(KEY_FILE), made.signing_key.serialize_pem()).unwrap();
        let config = AcmeConfig {
            domains: vec!["old.example".into(), "new.example".into()],
            contact: Vec::new(),
            directory: "https://acme.example.org/directory".into(),
            directory_ca: None,
            challenge: crate::config::Challenge::TlsAlpn01,
            http_listen: None,
            state_dir: dir.path().to_owned(),
        };
        let certs = Arc::new(Certificates::default());
        let acme = Acme::new(config, Arc::clone(&certs)).unwrap();
        let served = certs.current.read().unwrap();
        assert_eq!(served.keys().collect::<Vec<_>>(), ["old.example"]);
        // Another, with both names, is still ordered at once.
        assert!(acme.stored().unwrap().is_none());
    }

    #[test]
    fn the_back_off_is_kept_across_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let config = AcmeConfig {
            domains: vec!["scribant.example.org".into()],
            contact: Vec::new(),
            directory: "https://acme.example.org/directory".into(),
            directory_ca: None,
            challenge: crate::config::Challenge::TlsAlpn01,
            http_listen: None,
            state_dir: dir.path().to_owned(),
        };
        let acme = Acme::new(config.clone(), Arc::new(Certificates::default())).unwrap();
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let (retry, _) = Retry::default().failed(now, "404 there".into());
        acme.keep_retry(&retry);
        assert_eq!(
            certificate_state(&config).unwrap(),
            CertificateState::Failed {
                reason: "404 there".into(),
                again: Some(now + time::Duration::minutes(1)),
            }
        );

        let restarted = Acme::new(config.clone(), Arc::new(Certificates::default())).unwrap();
        assert_eq!(restarted.retry(), retry);
        retry_now(&config).unwrap();
        retry_now(&config).unwrap();
        assert_eq!(
            certificate_state(&config).unwrap(),
            CertificateState::Waiting
        );
        restarted.keep_retry(&Retry::default());
        assert_eq!(restarted.retry(), Retry::default());
        assert!(!dir.path().join(RETRY_FILE).exists());
    }

    #[test]
    fn renewal_is_due_with_a_third_of_the_life_left() {
        let start = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let leaf = Leaf {
            names: Vec::new(),
            not_before: start,
            not_after: start + time::Duration::days(90),
        };
        assert_eq!(renew_at(&leaf), start + time::Duration::days(60));
    }

    #[test]
    fn a_challenge_certificate_names_the_domain_and_carries_the_digest() {
        let digest = [7u8; 32];
        let (pem, _) = alpn_certificate_pem("scribant.example.org", &digest).unwrap();
        let der = CertificateDer::from_pem_slice(pem.as_bytes()).unwrap();
        let (_, cert) = x509_parser::parse_x509_certificate(&der).unwrap();
        let acme = cert
            .extensions()
            .iter()
            .find(|e| e.oid.to_id_string() == "1.3.6.1.5.5.7.1.31")
            .unwrap();
        assert!(acme.critical);
        // An OCTET STRING of the 32-byte digest.
        assert_eq!(&acme.value[..2], &[0x04, 32]);
        assert_eq!(&acme.value[2..], &digest);
        assert_eq!(leaf(&pem).unwrap().names, ["scribant.example.org"]);
        alpn_certificate("scribant.example.org", &digest).unwrap();
    }
}
