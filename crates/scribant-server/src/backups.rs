//! The backup service (spec 6.9, decision 0190): `scribant backups`, which runs beside the
//! server and takes the instance's backups when its schedule says, or when an Owner or Admin
//! asks for one from the console.
//!
//! It is a process of its own because a backup reads every org's rows, as PostgreSQL's
//! administrator, and the server never holds the administrator's password (decision 0040).
//! The two meet only in the database: the server keeps the settings there, and the service
//! reads them and records what it did.
//!
//! Each time it looks, it takes a backup if one is due: writes it, checks it as
//! [`crate::backup::check`] does, and records it as good only if the check passes. Then it
//! tidies the place: backups older than the settings keep are removed, never the newest
//! complete one. It tidies again whenever the settings change, and every hour.

use std::future::Future;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Context as _;
use scribant_store::{BackupDue, BackupOutcome, BackupPlace, BackupWork, Store};
use time::OffsetDateTime;

use crate::backup::{self, Place, PlaceSecret, Tools};
use crate::config::{Config, S3Config};
use crate::secrets::{MasterKey, Passphrase};

/// How often the service looks for a backup to take.
const LOOK_EVERY: Duration = Duration::from_secs(30);

/// How often the place is tidied when nothing else has made it be.
const TIDY_EVERY: time::Duration = time::Duration::hours(1);

/// How long the service waits for a database that is not ready: the server makes its tables
/// when it first starts.
const WAIT_FOR_DATABASE: Duration = Duration::from_secs(5);

/// The backup service of one install.
#[derive(Debug)]
pub struct Service {
    config: Config,
    admin_url: String,
    tools: Tools,
    folder: PathBuf,
    store: Store,
    /// When the place was last tidied, and the settings it was tidied under.
    tidied: Option<(OffsetDateTime, Option<OffsetDateTime>)>,
}

/// What one look did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Looked {
    /// The backup taken, by its name, or why it failed; `None` if none was due.
    pub taken: Option<Result<String, String>>,
    /// The old backups removed.
    pub removed: Vec<String>,
}

impl Service {
    /// The service for the install that `config` describes, with `store` on its database.
    /// Backups that go to the install's folder are written in `folder`; `admin_url` is
    /// PostgreSQL's administrator.
    #[must_use]
    pub const fn new(
        config: Config,
        store: Store,
        admin_url: String,
        tools: Tools,
        folder: PathBuf,
    ) -> Self {
        Self {
            config,
            admin_url,
            tools,
            folder,
            store,
            tidied: None,
        }
    }

    /// Looks once: takes a backup if one is due, and tidies the place when it is time to.
    ///
    /// # Errors
    /// If the database cannot be read or written. A backup that fails is not an error: it is
    /// recorded, and told in what is returned.
    pub async fn look(&mut self) -> anyhow::Result<Looked> {
        let work = self.store.backup_work().await?;
        let mut looked = Looked::default();
        if let Some(due) = work.due {
            looked.taken = Some(self.take(due, &work).await?);
        }
        let now = self.store.now();
        let stale = self.tidied.is_none_or(|(at, under)| {
            under != work.changed_at || now - at >= TIDY_EVERY || now < at
        });
        if looked.taken.is_some() || stale {
            looked.removed = self.tidy(&work).await?;
            self.tidied = Some((now, work.changed_at));
        }
        Ok(looked)
    }

    /// Takes one backup and records how it ended.
    async fn take(
        &self,
        due: BackupDue,
        work: &BackupWork,
    ) -> anyhow::Result<Result<String, String>> {
        let started_at = self.store.backup_began().await?;
        tracing::info!(?due, place = work.place.kind(), "taking a backup");
        let result = self.back_up(work).await;
        match &result {
            Ok((name, _)) => tracing::info!(%name, "the backup is good"),
            Err(error) => tracing::error!(error = %format!("{error:#}"), "the backup failed"),
        }
        let result = result.map_err(|error| format!("{error:#}"));
        self.store
            .backup_finished(&BackupOutcome {
                due,
                place: work.place.kind(),
                started_at,
                result: result.clone(),
            })
            .await?;
        Ok(result.map(|(name, _)| name))
    }

    /// Writes a backup and checks it, and returns its name and bytes.
    async fn back_up(&self, work: &BackupWork) -> anyhow::Result<(String, u64)> {
        let place = self.place(work)?;
        let summary = backup::backup(&self.config, &self.admin_url, &self.tools, &place).await?;
        backup::check(&self.config, &place, Some(&summary.name))
            .await
            .context("the backup was written, but does not pass its check")?;
        Ok((summary.name, summary.database_bytes + summary.blob_bytes))
    }

    /// Removes old backups from the place and records what it holds, or why it could not be
    /// tidied.
    async fn tidy(&self, work: &BackupWork) -> anyhow::Result<Vec<String>> {
        let tidied = match self.place(work) {
            Ok(place) => backup::tidy(&place, work.schedule.keep_days, self.store.now()).await,
            Err(error) => Err(error),
        };
        match tidied {
            Ok(kept) => {
                self.store
                    .backups_listed(Ok((kept.count, kept.bytes)))
                    .await?;
                Ok(kept.removed)
            }
            Err(error) => {
                let error = format!("{error:#}");
                tracing::warn!(%error, "the backups' place could not be tidied");
                self.store.backups_listed(Err(&error)).await?;
                Ok(Vec::new())
            }
        }
    }

    /// Where the settings say backups go.
    fn place(&self, work: &BackupWork) -> anyhow::Result<Place> {
        match &work.place {
            BackupPlace::Folder => Ok(Place::Dir(self.folder.clone())),
            BackupPlace::S3(bucket) => {
                let sealed = work
                    .sealed_secret
                    .as_deref()
                    .context("the bucket's secret access key is not kept")?;
                let master = MasterKey::load(
                    &self.config.master_key_file,
                    &Passphrase::read(&self.config.master_key_passphrase_file)?,
                )?;
                let secret = master
                    .open_place_secret(sealed)
                    .context("the bucket's secret access key does not open with this master key")?;
                Ok(Place::Bucket(
                    S3Config {
                        bucket: bucket.bucket.clone(),
                        region: bucket.region.clone(),
                        endpoint: bucket.endpoint.clone(),
                        endpoint_ca: None,
                        access_key_id: Some(bucket.access_key_id.clone()),
                        secret_access_key_file: None,
                    },
                    PlaceSecret::new(secret),
                ))
            }
        }
    }
}

/// Runs the backup service of the install that `config` describes until `stopping` ends.
/// It waits for the server to make the database's tables, then looks every half minute.
///
/// # Errors
/// If the configuration's database address is not one.
pub async fn run(
    config: Config,
    admin_url: String,
    tools: Tools,
    folder: PathBuf,
    stopping: impl Future<Output = ()>,
) -> anyhow::Result<()> {
    let mut stopping = std::pin::pin!(stopping);
    let mut said = false;
    let store = loop {
        let ready = async {
            let store = Store::connect_with(&config.database_url, 2).await?;
            store.backup_service_started().await?;
            Ok::<_, scribant_store::StoreError>(store)
        };
        match ready.await {
            Ok(store) => break store,
            Err(error) => {
                if !said {
                    tracing::info!(%error, "waiting for the server to make its database");
                    said = true;
                }
            }
        }
        tokio::select! {
            () = &mut stopping => return Ok(()),
            () = tokio::time::sleep(WAIT_FOR_DATABASE) => {}
        }
    };
    tracing::info!(folder = %folder.display(), "the backup service is running");
    let mut service = Service::new(config, store, admin_url, tools, folder);
    loop {
        if let Err(error) = service.look().await {
            tracing::warn!(error = %format!("{error:#}"), "the backup service could not look");
        }
        tokio::select! {
            () = &mut stopping => return Ok(()),
            () = tokio::time::sleep(LOOK_EVERY) => {}
        }
    }
}
