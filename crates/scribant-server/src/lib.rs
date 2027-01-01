//! The Scribant server: configuration, wiring, HTTP and WebSocket listeners (spec 5, 6).
//!
//! Used by: the `scribant-server` binary, and tests that run a server in-process.

mod acme;
mod apps;
pub mod backup;
pub mod backups;
pub mod config;
mod domains;
mod files_http;
#[cfg(feature = "fuzzing")]
pub mod fuzzing;
mod home;
mod https;
mod jobs;
mod mail_out;
mod net;
pub mod own_tls;
mod previews;
mod push_front;
mod push_out;
mod relay_events;
pub mod releases;
mod rpc;
mod s3;
pub mod secrets;
pub mod setup;
pub mod telemetry;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use scribant_events::Hub;
use scribant_files::{Blobs, Files};
use scribant_store::Store;
use tokio::sync::watch;

pub use acme::{CertificateState, certificate_state, retry_now};
pub use config::{AcmeConfig, Challenge, Config, ConverterConfig, MailConfig, S3Config, Tls};

/// Opens the directory that holds file content, making it if needed, readable only by the
/// server's user.
fn open_files_dir(dir: &std::path::Path) -> anyhow::Result<Blobs> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(dir)
        .map_err(|e| anyhow::anyhow!("files_dir {}: {e}", dir.display()))?;
    Blobs::on_disk(dir).map_err(|e| anyhow::anyhow!("files_dir {}: {e}", dir.display()))
}

/// Opens file storage: a directory, or an S3 bucket (decision 0038).
pub(crate) async fn open_files(config: &Config) -> anyhow::Result<Blobs> {
    match (&config.files_dir, &config.files_s3) {
        (Some(dir), _) => open_files_dir(dir),
        (None, Some(s3)) => Ok(Blobs::new(s3::open(s3).await?)),
        (None, None) => anyhow::bail!("`files_dir` or `files_s3` is needed"),
    }
}

/// What checks mail domains' DNS records, as the settings say (spec 6.8).
fn mail_dns(config: &Config) -> domains::MailDns {
    domains::MailDns {
        spf_include: config.mail.spf_include.clone(),
        nameservers: config.mail.nameservers.clone(),
    }
}

/// Keeps a certificate from an ACME authority current until `stopping` turns true, for a
/// service that is not this server: the demo servers' desk (decision 0198). Gives the files
/// the chain and its key are in once there is one, and the tasks that keep them.
///
/// # Errors
/// If the state directory cannot be used, or the challenge's address cannot be listened on.
pub async fn keep_certificate(
    acme: &config::AcmeConfig,
    stopping: &watch::Receiver<bool>,
) -> anyhow::Result<(PathBuf, PathBuf, Vec<tokio::task::JoinHandle<()>>)> {
    let (_, tasks) = keep_acme(acme, stopping).await?;
    let (chain, key) = acme::files(&acme.state_dir);
    Ok((chain, key, tasks))
}

/// Starts the tasks that keep `acme`'s certificate, and gives the certificates they serve.
async fn keep_acme(
    acme: &config::AcmeConfig,
    stopping: &watch::Receiver<bool>,
) -> anyhow::Result<(Arc<acme::Certificates>, Vec<tokio::task::JoinHandle<()>>)> {
    let mut tasks = Vec::new();
    let certs = Arc::new(acme::Certificates::default());
    let manager = acme::Acme::new(acme.clone(), Arc::clone(&certs))?;
    if let (Challenge::Http01, Some(addr)) = (acme.challenge, acme.http_listen) {
        let (bound, task) =
            acme::serve_http_challenges(addr, Arc::clone(&certs), stopping.clone()).await?;
        tracing::info!(addr = %bound, "answering HTTP-01 challenges");
        tasks.push(task);
    }
    tasks.push(tokio::spawn(manager.run(stopping.clone())));
    Ok((certs, tasks))
}

/// The push relay's front, if this instance has it (decision 0143).
fn relay_front(config: &Config) -> Option<Arc<push_front::PushFront>> {
    let front = config.push_front.as_ref()?;
    Some(Arc::new(push_front::PushFront::new(front)))
}

/// Starts reading the releases feed, if this instance does (decision 0189).
fn watch_releases(
    config: &Config,
    stopping: &watch::Receiver<bool>,
) -> anyhow::Result<(releases::Watch, Option<tokio::task::JoinHandle<()>>)> {
    let known = releases::Watch::default();
    if !config.releases.enabled {
        return Ok((known, None));
    }
    let key = releases::key(config.releases.key_file.as_deref())?;
    let reading = tokio::spawn(known.clone().run(
        config.releases.feed.clone(),
        key,
        std::time::Duration::from_secs(config.releases.delay_seconds),
        stopping.clone(),
    ));
    Ok((known, Some(reading)))
}

/// A running server.
pub struct Server {
    addr: SocketAddr,
    shutdown: watch::Sender<bool>,
    task: tokio::task::JoinHandle<()>,
    jobs: jobs::Workers,
    indexing: tokio::task::JoinHandle<()>,
    /// Getting and renewing certificates, and answering HTTP-01 challenges.
    certificates: Vec<tokio::task::JoinHandle<()>>,
    /// The SMTP gateway, if it runs here: its address and its listener.
    smtp: Option<(SocketAddr, tokio::task::JoinHandle<()>)>,
    /// Reading the releases feed, if this instance does.
    releases: Option<tokio::task::JoinHandle<()>>,
}

/// Starts the SMTP gateway (decision 0098), listening until `stopping`.
async fn start_smtp(
    smtp: &crate::config::SmtpConfig,
    mail: &crate::config::MailConfig,
    tls: Option<Arc<rustls::ServerConfig>>,
    store: Store,
    files: Arc<Files>,
    mut stopping: watch::Receiver<bool>,
) -> anyhow::Result<(SocketAddr, tokio::task::JoinHandle<()>)> {
    let checker = scribant_smtp::checks::Checker::new(&mail.nameservers, smtp.hostname.clone())
        .map_err(|e| anyhow::anyhow!("smtp: {e}"))?;
    let clamd = smtp
        .clamav
        .as_deref()
        .map(str::parse::<scribant_smtp::clamav::ClamdAddress>)
        .transpose()
        .map_err(|e| anyhow::anyhow!("smtp.clamav: {e}"))?
        .map(scribant_smtp::clamav::Clamd::new);
    if clamd.is_none() {
        tracing::warn!("smtp.clamav is not set: mail coming in is not scanned for malware");
    }
    let delivery = Arc::new(scribant_smtp::delivery::Delivery::new(
        store, files, checker, clamd,
    ));
    let listener = tokio::net::TcpListener::bind(smtp.listen)
        .await
        .map_err(|e| anyhow::anyhow!("smtp.listen {}: {e}", smtp.listen))?;
    let addr = listener.local_addr()?;
    let settings = Arc::new(scribant_smtp::session::Settings::new(smtp.hostname.clone()));
    let starttls = tls.is_some();
    let task = tokio::spawn(async move {
        tokio::select! {
            () = scribant_smtp::listener::run(
                listener,
                delivery,
                settings,
                tls,
                scribant_smtp::listener::Limits::default(),
            ) => {}
            _ = stopping.wait_for(|stop| *stop) => {}
        }
    });
    tracing::info!(%addr, starttls, "the SMTP gateway is listening");
    Ok((addr, task))
}

/// How the server's TLS is set up: the acceptor it serves with, unless a proxy ends TLS; the
/// certificates ACME keeps, if it does; and the tasks that keep them.
async fn tls_acceptor(
    config: &Config,
    stopping: &watch::Receiver<bool>,
) -> anyhow::Result<(
    Option<tokio_rustls::TlsAcceptor>,
    Option<Arc<acme::Certificates>>,
    Vec<tokio::task::JoinHandle<()>>,
)> {
    let mut certificates = Vec::new();
    let mut acme_certs = None;
    let acceptor = match &config.tls {
        Tls::Builtin { cert, key } => Some(net::file_acceptor(cert, key)?),
        Tls::Acme(acme) => {
            let (certs, tasks) = keep_acme(acme, stopping).await?;
            certificates = tasks;
            acme_certs = Some(Arc::clone(&certs));
            Some(net::acme_acceptor(certs)?)
        }
        Tls::Proxy => None,
    };
    Ok((acceptor, acme_certs, certificates))
}

impl Server {
    /// Starts serving `store` as `config` says. Must run inside a multi-threaded Tokio runtime.
    ///
    /// # Errors
    /// If the master key or TLS files cannot be read, the files or search directories cannot
    /// be made, the address cannot be bound, or event fan-out or indexing cannot start.
    pub async fn start(config: &Config, store: Store) -> anyhow::Result<Self> {
        let passphrase = secrets::Passphrase::read(&config.master_key_passphrase_file)?;
        let master = Arc::new(secrets::MasterKey::load(
            &config.master_key_file,
            &passphrase,
        )?);
        drop(passphrase);
        let mut files = Files::new(
            store.clone(),
            open_files(config).await?,
            Arc::clone(&master) as Arc<dyn scribant_files::KeySealer>,
        );
        if let Some(converter) = &config.converter {
            files = files.with_converter(converter.socket.clone());
        }
        let files = Arc::new(files);
        let hub = Hub::start(store.clone()).await?;
        let (shutdown, stopping) = watch::channel(false);
        let hub = Arc::new(hub);
        let apps = Arc::new(apps::host(
            store.clone(),
            Arc::clone(&master) as Arc<dyn scribant_plugin_host::Sealer>,
            Arc::clone(&hub),
        )?);
        // Every org's home, before anyone connects (decision 0061).
        home::settle_all(&store, &apps).await;
        let mail = mail_out::Sender::from_config(config, &store, &files)?;
        let push = push_out::Pusher::from_config(&config.push, &store, &master, &hub)?;
        let jobs = jobs::Workers::start(
            &store,
            &files,
            &apps,
            mail.as_ref(),
            push.as_ref(),
            config.job_workers,
            &stopping,
        );
        let search = scribant_search::Search::new(store.clone(), &config.search_dir)
            .map_err(|e| anyhow::anyhow!("search_dir {}: {e}", config.search_dir.display()))?;
        let indexing = search.start(stopping.clone()).await?;
        let (acceptor, acme_certs, certificates) = tls_acceptor(config, &stopping).await?;
        let smtp = match &config.smtp {
            Some(smtp) => Some(
                start_smtp(
                    smtp,
                    &config.mail,
                    net::smtp_tls(&config.tls, acme_certs.as_ref())?,
                    store.clone(),
                    Arc::clone(&files),
                    stopping.clone(),
                )
                .await?,
            ),
            None => None,
        };
        let mailgun = relay_events::Mailgun::from_config(config, &store, &files)?;
        let (known, reading) = watch_releases(config, &stopping)?;
        let shared = Arc::new(rpc::Shared {
            releases: known,
            backups_in_console: config.backups.console,
            ends_at: config.demo.as_ref().map(|demo| demo.ends_at),
            mailgun,
            push_front: relay_front(config),
            sessions: rpc::Sessions::new(store.clone()),
            store,
            hub,
            max_calls_in_flight: config.max_calls_in_flight,
            keys: secrets::OrgKeys::new(master),
            files,
            search,
            apps,
            previews: previews::Fetcher::new(https::client_config(None)?),
            mail: mail_dns(config),
        });
        let listening = net::listen(
            config.listen,
            acceptor,
            shared,
            config.workers,
            config.ping_interval(),
            net::Limits {
                max_connections: config.max_connections,
                header_timeout: config.header_timeout(),
            },
            stopping,
        )
        .await?;
        tracing::info!(addr = %listening.addr, tls = ?config.tls, "listening");
        Ok(Self {
            addr: listening.addr,
            shutdown,
            task: listening.task,
            jobs,
            indexing,
            certificates,
            smtp,
            releases: reading,
        })
    }

    /// The address the SMTP gateway listens on, if it runs here.
    #[must_use]
    pub fn smtp_addr(&self) -> Option<SocketAddr> {
        self.smtp.as_ref().map(|(addr, _)| *addr)
    }

    /// The address it listens on.
    #[must_use]
    pub const fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Stops accepting connections, stops indexing, and stops the job workers once their jobs
    /// in progress finish.
    pub async fn stop(self) {
        self.shutdown.send_replace(true);
        if let Err(error) = self.task.await {
            tracing::warn!(%error, "the listener failed");
        }
        if let Err(error) = self.indexing.await {
            tracing::warn!(%error, "the indexer failed");
        }
        if let Some((_, task)) = self.smtp
            && let Err(error) = task.await
        {
            tracing::warn!(%error, "the SMTP gateway failed");
        }
        for task in self.certificates {
            if let Err(error) = task.await {
                tracing::warn!(%error, "the certificate task failed");
            }
        }
        if let Some(task) = self.releases
            && let Err(error) = task.await
        {
            tracing::warn!(%error, "reading the releases feed failed");
        }
        self.jobs.stopped().await;
    }
}
