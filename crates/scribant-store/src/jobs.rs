//! The background job queue (spec 6.4, decision 0026).
//!
//! Jobs live in PostgreSQL. A worker claims the oldest due job with `FOR UPDATE SKIP LOCKED`
//! and holds it by a lease: a random id and a time the lease runs out. If the worker stops, the
//! lease runs out and another worker takes the job again, so jobs run at least once and every
//! handler is safe to run twice. A failure is retried with a growing delay; after
//! [`MAX_ATTEMPTS`] claims the job is parked, for an Owner or Admin to see and run again.
//!
//! A job belongs to one org, or to the instance. Only the worker's transactions see the jobs
//! of every org: they set `coldline.jobs` to `worker`, which one row-level security policy on
//! `jobs` allows. Every other table keeps its org isolation, so a job's handler works in a
//! transaction scoped to the job's org like any other store operation.

use std::fmt;
use std::time::Duration;

use scribant_authz::OrgAction;
use scribant_model::{GrantId, OrgId, PrincipalId, RoleName};
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::access::{self, Authz};
use crate::audit;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::journal::{self, Change, Reach};
use crate::mutations::RESULT_DAYS;
use crate::previews::PREVIEW_DAYS;
use crate::{Store, objects};

/// How many times a job may be claimed before it is parked (spec 6.4).
pub const MAX_ATTEMPTS: u32 = 10;

/// How many days of events the event log keeps (spec 5.6, 6.3).
pub const EVENT_LOG_DAYS: u32 = 30;

/// The channel a worker waits on. A new job notifies it, so that a waiting worker wakes at
/// once rather than at its next poll.
pub const JOBS_CHANNEL: &str = "scribant_jobs";

/// The longest a failed job waits before it is tried again.
const MAX_BACKOFF: Duration = Duration::from_hours(1);

/// The first delay after a failure; each later one doubles.
const FIRST_BACKOFF: Duration = Duration::from_secs(10);

/// What a parked job's error says when its workers kept stopping before they finished.
const ABANDONED: &str = "its worker stopped before finishing, too many times";

/// Notifications that a job was queued or released. A worker that has nothing to do waits on
/// one, and on the time the next job falls due.
pub struct JobListener(sqlx::postgres::PgListener);

impl JobListener {
    /// Waits for the next notification. After the connection is lost and reopened it returns
    /// at once, since notifications may have been missed.
    ///
    /// # Errors
    /// If the connection cannot be reopened.
    pub async fn wait(&mut self) -> Result<()> {
        self.0.try_recv().await?;
        Ok(())
    }
}

/// A job's id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JobId(Uuid);

impl JobId {
    /// The id as a UUID.
    #[must_use]
    pub const fn as_uuid(self) -> Uuid {
        self.0
    }

    /// The id from a UUID.
    #[must_use]
    pub const fn from_uuid(id: Uuid) -> Self {
        Self(id)
    }
}

impl fmt::Display for JobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// What a job does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobKind {
    /// Drop the event partitions older than the event log keeps (spec 6.3). The instance's;
    /// daily.
    DropEventPartitions,
    /// Remove mutation results older than [`RESULT_DAYS`] (spec 5.7). Each org's; hourly.
    PurgeMutationResults,
    /// Remove notifications older than [`crate::NOTIFICATION_DAYS`] (decision 0033). Each
    /// org's; daily.
    PurgeNotifications,
    /// Purge what has been in the trash for longer than the org's trash period (spec 4.7).
    /// Each org's; hourly. Run by the file service, which deletes the bytes of the files.
    PurgeTrash,
    /// Remove a grant once it has lapsed, and record the lapse (spec 4.10, decision 0008).
    /// Queued with the grant, for the moment it lapses.
    LapseGrant(GrantId),
    /// Remove an upload that was never finished, and its parts, once it expires (spec 5.9,
    /// decision 0031). Queued with the upload. Run by the file service.
    ExpireUpload(Uuid),
    /// Make the thumbnail of one version of a file (spec 5.9). Queued when the version is
    /// stored. Run by the file service.
    Thumbnail {
        /// The file.
        file: scribant_model::ObjectId,
        /// Its version.
        version: u32,
    },
    /// Delete a quarantined mail item nobody released in time (decision 0098). Queued with the
    /// item, for when its time is up.
    ExpireQuarantine(scribant_model::ObjectId),
    /// Send a mail item to its outside recipients, or try again for those still waiting
    /// (decision 0099). Queued with the item, and by each attempt for the next. Run by the
    /// server, which holds the DKIM keys and reaches the relay.
    SendMail {
        /// The item.
        item: scribant_model::ObjectId,
        /// Which attempt this is, from 0.
        attempt: u32,
    },
    /// Call the app that owns an annotation's kind, as its due time comes, acting for its
    /// holder (decision 0056). Queued when the annotation is set with a due time; does nothing
    /// if it has since been changed or cleared. Run by the server, which runs the apps.
    Due {
        /// The annotation.
        annotation: scribant_model::AnnotationId,
        /// The version that fell due.
        version: u64,
    },
    /// Merge a document's updates into a new snapshot, and make its next version (decision
    /// 0107). Queued by the first update after each snapshot, to run once editing pauses.
    CompactDocument {
        /// The document.
        document: scribant_model::ObjectId,
        /// The last update in the snapshot it follows.
        after: u64,
    },
    /// Send a notification that alerts to its holder's phones, through the push relay
    /// (decision 0144). Queued with the notification. Run by the server, which holds the
    /// relay's key and knows who is active.
    Push(scribant_model::AnnotationId),
}

impl JobKind {
    /// The kind as stored.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::DropEventPartitions => "drop_event_partitions",
            Self::PurgeMutationResults => "purge_mutation_results",
            Self::PurgeNotifications => "purge_notifications",
            Self::PurgeTrash => "purge_trash",
            Self::LapseGrant(_) => "lapse_grant",
            Self::ExpireUpload(_) => "expire_upload",
            Self::Thumbnail { .. } => "thumbnail",
            Self::Due { .. } => "annotation_due",
            Self::ExpireQuarantine(_) => "expire_quarantine",
            Self::SendMail { .. } => "send_mail",
            Self::CompactDocument { .. } => "compact_document",
            Self::Push(_) => "push",
        }
    }

    /// Whether the file service runs this job, rather than the store (decision 0031).
    #[must_use]
    pub const fn is_for_files(&self) -> bool {
        matches!(
            self,
            Self::ExpireUpload(_) | Self::Thumbnail { .. } | Self::PurgeTrash
        )
    }

    /// Whether the server's mail sender runs this job, rather than the store (decision 0099).
    #[must_use]
    pub const fn is_for_mail(&self) -> bool {
        matches!(self, Self::SendMail { .. })
    }

    /// Whether the server's push sender runs this job, rather than the store (decision 0144).
    #[must_use]
    pub const fn is_for_push(&self) -> bool {
        matches!(self, Self::Push(_))
    }

    /// Whether the server's apps run this job, rather than the store (decision 0056).
    #[must_use]
    pub const fn is_for_apps(&self) -> bool {
        matches!(self, Self::Due { .. })
    }

    /// The key that keeps the same work from being queued twice.
    fn key(&self) -> String {
        match self {
            Self::DropEventPartitions
            | Self::PurgeMutationResults
            | Self::PurgeNotifications
            | Self::PurgeTrash => String::new(),
            Self::LapseGrant(grant) => grant.to_string(),
            Self::ExpireUpload(upload) => upload.to_string(),
            Self::Thumbnail { file, version } => format!("{file}/{version}"),
            Self::ExpireQuarantine(item) => item.to_string(),
            Self::SendMail { item, attempt } => format!("{item}/{attempt}"),
            Self::CompactDocument { document, after } => format!("{document}/{after}"),
            Self::Push(notification) => notification.to_string(),
            Self::Due {
                annotation,
                version,
            } => format!("{annotation}/{version}"),
        }
    }

    fn payload(&self) -> Value {
        match self {
            Self::DropEventPartitions
            | Self::PurgeMutationResults
            | Self::PurgeNotifications
            | Self::PurgeTrash => json!({}),
            Self::LapseGrant(grant) => json!({ "grant": grant.as_uuid() }),
            Self::ExpireUpload(upload) => json!({ "upload": upload }),
            Self::Thumbnail { file, version } => {
                json!({ "file": file.as_uuid(), "version": version })
            }
            Self::Due {
                annotation,
                version,
            } => json!({ "annotation": annotation.as_uuid(), "version": version }),
            Self::ExpireQuarantine(item) => json!({ "item": item.as_uuid() }),
            Self::SendMail { item, attempt } => {
                json!({ "item": item.as_uuid(), "attempt": attempt })
            }
            Self::CompactDocument { document, after } => {
                json!({ "document": document.as_uuid(), "after": after })
            }
            Self::Push(notification) => json!({ "notification": notification.as_uuid() }),
        }
    }

    fn parse(name: &str, payload: &Value) -> std::result::Result<Self, String> {
        match name {
            "drop_event_partitions" => Ok(Self::DropEventPartitions),
            "purge_mutation_results" => Ok(Self::PurgeMutationResults),
            "purge_notifications" => Ok(Self::PurgeNotifications),
            "purge_trash" => Ok(Self::PurgeTrash),
            "lapse_grant" => payload
                .get("grant")
                .and_then(Value::as_str)
                .and_then(|g| Uuid::parse_str(g).ok())
                .map(|g| Self::LapseGrant(GrantId::from_uuid(g)))
                .ok_or_else(|| "a lapse_grant job without a grant".to_owned()),
            "expire_upload" => payload
                .get("upload")
                .and_then(Value::as_str)
                .and_then(|u| Uuid::parse_str(u).ok())
                .map(Self::ExpireUpload)
                .ok_or_else(|| "an expire_upload job without an upload".to_owned()),
            "thumbnail" => {
                let file = payload
                    .get("file")
                    .and_then(Value::as_str)
                    .and_then(|f| Uuid::parse_str(f).ok())
                    .map(scribant_model::ObjectId::from_uuid);
                let version = payload
                    .get("version")
                    .and_then(Value::as_u64)
                    .and_then(|v| u32::try_from(v).ok());
                match (file, version) {
                    (Some(file), Some(version)) => Ok(Self::Thumbnail { file, version }),
                    _ => Err("a thumbnail job without its file and version".to_owned()),
                }
            }
            "expire_quarantine" => payload
                .get("item")
                .and_then(Value::as_str)
                .and_then(|i| Uuid::parse_str(i).ok())
                .map(|i| Self::ExpireQuarantine(scribant_model::ObjectId::from_uuid(i)))
                .ok_or_else(|| "an expire_quarantine job without its item".to_owned()),
            "send_mail" => {
                let item = payload
                    .get("item")
                    .and_then(Value::as_str)
                    .and_then(|i| Uuid::parse_str(i).ok())
                    .map(scribant_model::ObjectId::from_uuid);
                let attempt = payload
                    .get("attempt")
                    .and_then(Value::as_u64)
                    .and_then(|a| u32::try_from(a).ok());
                match (item, attempt) {
                    (Some(item), Some(attempt)) => Ok(Self::SendMail { item, attempt }),
                    _ => Err("a send_mail job without its item and attempt".to_owned()),
                }
            }
            "annotation_due" => {
                let annotation = payload
                    .get("annotation")
                    .and_then(Value::as_str)
                    .and_then(|a| Uuid::parse_str(a).ok())
                    .map(scribant_model::AnnotationId::from_uuid);
                let version = payload.get("version").and_then(Value::as_u64);
                match (annotation, version) {
                    (Some(annotation), Some(version)) => Ok(Self::Due {
                        annotation,
                        version,
                    }),
                    _ => Err("an annotation_due job without its annotation and version".to_owned()),
                }
            }
            "compact_document" => {
                let document = payload
                    .get("document")
                    .and_then(Value::as_str)
                    .and_then(|d| Uuid::parse_str(d).ok())
                    .map(scribant_model::ObjectId::from_uuid);
                let after = payload.get("after").and_then(Value::as_u64);
                match (document, after) {
                    (Some(document), Some(after)) => Ok(Self::CompactDocument { document, after }),
                    _ => Err("a compact_document job without its document".to_owned()),
                }
            }
            "push" => payload
                .get("notification")
                .and_then(Value::as_str)
                .and_then(|n| Uuid::parse_str(n).ok())
                .map(|n| Self::Push(scribant_model::AnnotationId::from_uuid(n)))
                .ok_or_else(|| "a push job without its notification".to_owned()),
            other => Err(format!(
                "unknown job kind `{other}`; a newer server may run it"
            )),
        }
    }

    /// How often a recurring job runs again after it finishes. One-off jobs are removed.
    #[must_use]
    pub const fn every(&self) -> Option<Duration> {
        match self {
            Self::DropEventPartitions | Self::PurgeNotifications => Some(Duration::from_hours(24)),
            Self::PurgeMutationResults | Self::PurgeTrash => Some(Duration::from_hours(1)),
            Self::LapseGrant(_)
            | Self::ExpireUpload(_)
            | Self::Thumbnail { .. }
            | Self::ExpireQuarantine(_)
            | Self::SendMail { .. }
            | Self::CompactDocument { .. }
            | Self::Push(_)
            | Self::Due { .. } => None,
        }
    }
}

/// A claimed job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    /// Its id.
    pub id: JobId,
    /// Its org, or `None` for the instance's.
    pub org: Option<OrgId>,
    /// What it does.
    pub kind: JobKind,
    /// How many times it has been claimed, this time included.
    pub attempts: u32,
    lease: Uuid,
}

/// A job that has been parked after failing too often (spec 6.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParkedJob {
    /// Its id.
    pub id: JobId,
    /// Its org, or `None` for the instance's.
    pub org: Option<OrgId>,
    /// Its kind, as stored.
    pub kind: String,
    /// How many times it was claimed.
    pub attempts: u32,
    /// Its last failure.
    pub last_error: Option<String>,
    /// When it was queued.
    pub created_at: OffsetDateTime,
}

/// How many notifications one purge transaction removes.
const PURGE_BATCH: u32 = 500;

/// The delay before a job that has failed `attempts` times is tried again.
#[must_use]
pub fn backoff(attempts: u32) -> Duration {
    let doublings = attempts.saturating_sub(1).min(16);
    FIRST_BACKOFF
        .saturating_mul(1 << doublings)
        .min(MAX_BACKOFF)
}

/// Queues `kind` to run at `run_at`, in the caller's transaction, unless the same work is
/// already queued. `org` must be the transaction's org, or `None` in a worker's transaction.
pub(crate) async fn enqueue(
    tx: &mut Transaction<'_, Postgres>,
    org: Option<OrgId>,
    kind: &JobKind,
    run_at: OffsetDateTime,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO jobs (id, org_id, kind, key, payload, run_at, created_at) VALUES ($1, $2, $3, $4, $5, $6, coldline_now()) \
         ON CONFLICT DO NOTHING",
    )
    .bind(Uuid::now_v7())
    .bind(org.map(|o| o.as_uuid()))
    .bind(kind.name())
    .bind(kind.key())
    .bind(kind.payload())
    .bind(run_at)
    .execute(&mut **tx)
    .await?;
    sqlx::query("SELECT pg_notify($1, '')")
        .bind(JOBS_CHANNEL)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Queues an org's recurring jobs, when the org is created.
pub(crate) async fn enqueue_org_jobs(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    now: OffsetDateTime,
) -> Result<()> {
    enqueue(tx, Some(org), &JobKind::PurgeMutationResults, now).await?;
    enqueue(tx, Some(org), &JobKind::PurgeTrash, now).await?;
    enqueue(tx, Some(org), &JobKind::PurgeNotifications, now).await
}

fn count(value: i32) -> Result<u32> {
    u32::try_from(value).map_err(|_| StoreError::Corrupt("job attempts".into()))
}

fn seconds(d: Duration) -> f64 {
    d.as_secs_f64()
}

fn parked_row(row: &sqlx::postgres::PgRow) -> Result<ParkedJob> {
    Ok(ParkedJob {
        id: JobId(row.try_get("id")?),
        org: row
            .try_get::<Option<Uuid>, _>("org_id")?
            .map(OrgId::from_uuid),
        kind: row.try_get("kind")?,
        attempts: count(row.try_get("attempts")?)?,
        last_error: row.try_get("last_error")?,
        created_at: row.try_get("created_at")?,
    })
}

impl Store {
    /// Listens for queued jobs.
    ///
    /// # Errors
    /// If the database cannot be reached.
    pub async fn listen_jobs(&self) -> Result<JobListener> {
        let mut listener = sqlx::postgres::PgListener::connect_with(&self.pool).await?;
        listener.listen(JOBS_CHANNEL).await?;
        Ok(JobListener(listener))
    }

    /// A transaction for the job worker, which sees the jobs of every org and no org's other
    /// rows.
    pub(crate) async fn begin_worker(&self) -> Result<Transaction<'static, Postgres>> {
        let mut tx = self.start().await?;
        sqlx::query("SELECT set_config('coldline.jobs', 'worker', true)")
            .execute(&mut *tx)
            .await?;
        Ok(tx)
    }

    /// Claims the oldest job that is due, holding it for `lease`, or returns `None` if no job
    /// is due. A job claimed more than [`MAX_ATTEMPTS`] times, because its workers kept stopping
    /// before they finished, is parked instead. A job of a kind this server does not know is
    /// failed at once, for a server that knows it to run.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn claim_job(&self, lease: Duration) -> Result<Option<Job>> {
        // Bounded, so that a queue full of jobs to park or refuse cannot hold a worker forever.
        for _ in 0..64 {
            let mut tx = self.begin_worker().await?;
            let token = Uuid::now_v7();
            let row = sqlx::query(
                "WITH next AS ( \
                   SELECT id FROM jobs \
                   WHERE NOT parked AND run_at <= coldline_now() AND (leased_until IS NULL OR leased_until < coldline_now()) \
                   ORDER BY run_at, id LIMIT 1 FOR UPDATE SKIP LOCKED) \
                 UPDATE jobs j SET \
                   attempts = j.attempts + 1, \
                   parked = j.attempts + 1 > $3, \
                   lease = CASE WHEN j.attempts + 1 > $3 THEN NULL ELSE $1 END, \
                   leased_until = CASE WHEN j.attempts + 1 > $3 THEN NULL ELSE coldline_now() + make_interval(secs => $2) END, \
                   last_error = CASE WHEN j.attempts + 1 > $3 THEN $4 ELSE j.last_error END \
                 FROM next WHERE j.id = next.id \
                 RETURNING j.id, j.org_id, j.kind, j.payload, j.attempts, j.parked",
            )
            .bind(token)
            .bind(seconds(lease))
            .bind(i32::try_from(MAX_ATTEMPTS).unwrap_or(i32::MAX))
            .bind(ABANDONED)
            .fetch_optional(&mut *tx)
            .await?;
            tx.commit().await?;
            let Some(row) = row else {
                return Ok(None);
            };
            let id = JobId(row.try_get("id")?);
            if row.try_get::<bool, _>("parked")? {
                tracing::warn!(job = %id, "job parked: {ABANDONED}");
                continue;
            }
            let name: String = row.try_get("kind")?;
            let payload: Value = row.try_get("payload")?;
            let org = row
                .try_get::<Option<Uuid>, _>("org_id")?
                .map(OrgId::from_uuid);
            let attempts = count(row.try_get("attempts")?)?;
            match JobKind::parse(&name, &payload) {
                Ok(kind) => {
                    return Ok(Some(Job {
                        id,
                        org,
                        kind,
                        attempts,
                        lease: token,
                    }));
                }
                Err(error) => {
                    self.fail_lease(id, token, attempts, &name, &error).await?;
                }
            }
        }
        Ok(None)
    }

    /// Wakes every server's job workers, as queuing a job does: for a clock that was moved on,
    /// so that jobs it made due run now (decision 0071).
    ///
    /// # Errors
    /// If the database fails.
    pub async fn wake_jobs(&self) -> Result<()> {
        sqlx::query("SELECT pg_notify($1, '')")
            .bind(JOBS_CHANNEL)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// The jobs, not parked, that are due by the clock or running now: how many of each kind,
    /// most first. Empty when there are none.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn jobs_due_or_running(&self) -> Result<Vec<(String, u64)>> {
        let mut tx = self.begin_worker().await?;
        let rows: Vec<(String, i64)> = sqlx::query_as(
            "SELECT kind, count(*) FROM jobs WHERE NOT parked \
             AND (run_at <= coldline_now() OR leased_until IS NOT NULL) \
             GROUP BY kind ORDER BY count(*) DESC, kind",
        )
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(rows
            .into_iter()
            .map(|(kind, n)| (kind, u64::try_from(n).unwrap_or(0)))
            .collect())
    }

    /// When the next job falls due: the earliest time a job that is not parked may be
    /// claimed, or `None` if there are none.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn next_job_due(&self) -> Result<Option<OffsetDateTime>> {
        let mut tx = self.begin_worker().await?;
        let due: Option<OffsetDateTime> = sqlx::query_scalar(
            "SELECT min(coalesce(leased_until, run_at)) FROM jobs WHERE NOT parked",
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(due)
    }

    /// Runs one of the store's own jobs: every kind in [`JobKind`]. Each is safe to run twice.
    ///
    /// # Errors
    /// If the job fails; the caller then calls [`Store::fail_job`].
    #[tracing::instrument(skip(self, job), fields(job = %job.id, kind = job.kind.name()))]
    pub async fn run_job(&self, job: &Job) -> Result<()> {
        match (&job.kind, job.org) {
            (JobKind::DropEventPartitions, None) => self.drop_event_partitions().await,
            (JobKind::PurgeMutationResults, Some(org)) => self.purge_mutation_results(org).await,
            (JobKind::LapseGrant(grant), Some(org)) => self.lapse_grant(org, *grant).await,
            (JobKind::ExpireQuarantine(item), Some(org)) => {
                self.expire_quarantine(org, *item).await
            }
            (JobKind::CompactDocument { document, after }, Some(org)) => {
                self.compact_document(org, *document, *after).await
            }
            (JobKind::PurgeNotifications, Some(org)) => {
                // In batches, each its own transaction, until none are left.
                loop {
                    let removed = self.purge_notifications(org, PURGE_BATCH).await?;
                    if removed < u64::from(PURGE_BATCH) {
                        tracing::info!(org = %org, "old notifications removed");
                        return Ok(());
                    }
                }
            }
            (kind, org) => Err(StoreError::Corrupt(format!(
                "a `{}` job {}",
                kind.name(),
                if org.is_some() {
                    "for an org"
                } else {
                    "without an org"
                }
            ))),
        }
    }

    /// Marks a claimed job done. A recurring job is queued again for its next run; any other is
    /// removed. Returns `false`, and changes nothing, if the lease ran out and another worker
    /// has taken the job.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn finish_job(&self, job: &Job) -> Result<bool> {
        let mut tx = self.begin_worker().await?;
        let done = match job.kind.every() {
            Some(every) => sqlx::query(
                "UPDATE jobs SET run_at = coldline_now() + make_interval(secs => $3), attempts = 0, \
                 lease = NULL, leased_until = NULL, last_error = NULL \
                 WHERE id = $1 AND lease = $2",
            )
            .bind(job.id.0)
            .bind(job.lease)
            .bind(seconds(every))
            .execute(&mut *tx)
            .await?
            .rows_affected(),
            None => sqlx::query("DELETE FROM jobs WHERE id = $1 AND lease = $2")
                .bind(job.id.0)
                .bind(job.lease)
                .execute(&mut *tx)
                .await?
                .rows_affected(),
        };
        tx.commit().await?;
        Ok(done == 1)
    }

    /// Records a claimed job's failure. It runs again after [`backoff`], or is parked once it
    /// has been claimed [`MAX_ATTEMPTS`] times. `error` must name ids and kinds only, never
    /// content (spec 6.12). Returns `false`, and changes nothing, if the lease ran out and
    /// another worker has taken the job.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn fail_job(&self, job: &Job, error: &str) -> Result<bool> {
        self.fail_lease(job.id, job.lease, job.attempts, job.kind.name(), error)
            .await
    }

    async fn fail_lease(
        &self,
        id: JobId,
        lease: Uuid,
        attempts: u32,
        kind: &str,
        error: &str,
    ) -> Result<bool> {
        let error: String = error.chars().take(2000).collect();
        let mut tx = self.begin_worker().await?;
        let done = sqlx::query(
            "UPDATE jobs SET lease = NULL, leased_until = NULL, last_error = $3, \
             parked = attempts >= $4, run_at = coldline_now() + make_interval(secs => $5) \
             WHERE id = $1 AND lease = $2",
        )
        .bind(id.0)
        .bind(lease)
        .bind(&error)
        .bind(i32::try_from(MAX_ATTEMPTS).unwrap_or(i32::MAX))
        .bind(seconds(backoff(attempts)))
        .execute(&mut *tx)
        .await?
        .rows_affected();
        tx.commit().await?;
        if attempts >= MAX_ATTEMPTS {
            tracing::warn!(job = %id, kind, "job parked after {MAX_ATTEMPTS} attempts: {error}");
        } else {
            tracing::warn!(job = %id, kind, attempts, "job failed: {error}");
        }
        Ok(done == 1)
    }

    /// Checks that the actor may see the server's health: its version and the release that
    /// waits, its jobs, its backups (spec 10.1). Those who manage the org's jobs may.
    ///
    /// # Errors
    /// If the actor is not an active Owner or Admin, or the database fails.
    pub async fn may_see_health(&self, ctx: &PermissionContext) -> Result<()> {
        let mut tx = self.begin(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, self.now()).await?;
        authz.require_org(OrgAction::ManageJobs)?;
        tx.commit().await?;
        Ok(())
    }

    /// The org's parked jobs, for its Owners and Admins (spec 6.4, 10.1).
    ///
    /// # Errors
    /// If the actor is not an active Owner or Admin, or the database fails.
    pub async fn parked_jobs(&self, ctx: &PermissionContext) -> Result<Vec<ParkedJob>> {
        let mut tx = self.begin(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, self.now()).await?;
        authz.require_org(OrgAction::ManageJobs)?;
        let rows = sqlx::query(
            "SELECT id, org_id, kind, attempts, last_error, created_at FROM jobs \
             WHERE parked ORDER BY created_at, id",
        )
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        rows.iter().map(parked_row).collect()
    }

    /// The instance's own parked jobs, for whoever runs the server, on its machine.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn parked_instance_jobs(&self) -> Result<Vec<ParkedJob>> {
        let mut tx = self.begin_worker().await?;
        let rows = sqlx::query(
            "SELECT id, org_id, kind, attempts, last_error, created_at FROM jobs \
             WHERE parked AND org_id IS NULL ORDER BY created_at, id",
        )
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        rows.iter().map(parked_row).collect()
    }

    /// Runs one of the org's parked jobs again, from its first attempt, and audits it.
    ///
    /// # Errors
    /// If the actor is not an active Owner or Admin, the org has no such parked job, or the
    /// database fails.
    pub async fn retry_job(&self, ctx: &PermissionContext, id: JobId) -> Result<()> {
        let mut tx = self.begin(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, self.now()).await?;
        authz.require_org(OrgAction::ManageJobs)?;
        let kind: Option<String> = sqlx::query_scalar(
            "UPDATE jobs SET parked = false, attempts = 0, run_at = coldline_now() \
             WHERE id = $1 AND parked RETURNING kind",
        )
        .bind(id.0)
        .fetch_optional(&mut *tx)
        .await?;
        let kind = kind.ok_or(StoreError::NoSuchJob(id))?;
        audit::append(
            &mut tx,
            audit::Record {
                org: ctx.org(),
                actor: Some(ctx.actor()),
                action: "job_retried",
                object: None,
                details: json!({ "job": id.0, "kind": kind }),
                event_seq: None,
            },
        )
        .await?;
        sqlx::query("SELECT pg_notify($1, '')")
            .bind(JOBS_CHANNEL)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    async fn drop_event_partitions(&self) -> Result<()> {
        let mut tx = self.begin_worker().await?;
        let dropped: i32 = sqlx::query_scalar(
            "SELECT coldline_drop_event_partitions((coldline_now() AT TIME ZONE 'UTC')::date - $1)",
        )
        .bind(i32::try_from(EVENT_LOG_DAYS).unwrap_or(i32::MAX))
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        tracing::info!(dropped, "old event partitions dropped");
        Ok(())
    }

    async fn purge_mutation_results(&self, org: OrgId) -> Result<()> {
        let mut tx = self.begin(org).await?;
        let removed = sqlx::query(
            "DELETE FROM mutation_results WHERE at <= coldline_now() - make_interval(days => $1)",
        )
        .bind(i32::try_from(RESULT_DAYS).unwrap_or(i32::MAX))
        .execute(&mut *tx)
        .await?
        .rows_affected();
        // App actions' results are kept as long (decision 0053).
        let actions = sqlx::query(
            "DELETE FROM action_results WHERE at <= coldline_now() - make_interval(days => $1)",
        )
        .bind(i32::try_from(RESULT_DAYS).unwrap_or(i32::MAX))
        .execute(&mut *tx)
        .await?
        .rows_affected();
        // Link previews are fetched again after a week (decision 0055).
        let previews = sqlx::query(
            "DELETE FROM link_previews WHERE fetched_at <= coldline_now() - make_interval(days => $1)",
        )
        .bind(PREVIEW_DAYS)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        tx.commit().await?;
        tracing::info!(org = %org, removed, actions, previews, "old mutation and action results, and link previews, removed");
        Ok(())
    }

    /// Removes a lapsed grant and records the lapse, with no actor (decision 0008). A grant
    /// that is gone already, because it was revoked or an earlier run removed it, needs nothing.
    async fn lapse_grant(&self, org: OrgId, grant: GrantId) -> Result<()> {
        let (mut tx, now) = self.begin_write(org).await?;
        let row = sqlx::query(
            "SELECT object_id, principal_id, role, expires_at FROM grants WHERE id = $1 FOR UPDATE",
        )
        .bind(grant.as_uuid())
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            tx.commit().await?;
            return Ok(());
        };
        let expires: Option<OffsetDateTime> = row.try_get("expires_at")?;
        if expires.is_none_or(|e| e > now) {
            return Err(StoreError::JobNotDue);
        }
        let object = scribant_model::ObjectId::from_uuid(row.try_get("object_id")?);
        let principal = PrincipalId::from_uuid(row.try_get("principal_id")?);
        let role: String = row.try_get("role")?;
        let role: RoleName = role
            .parse()
            .map_err(|e| StoreError::Corrupt(format!("grant role: {e}")))?;
        sqlx::query("DELETE FROM grants WHERE id = $1")
            .bind(grant.as_uuid())
            .execute(&mut *tx)
            .await?;
        access::refresh(&mut tx, object).await?;
        let object = objects::fetch(&mut tx, object).await?;
        journal::record(
            &mut tx,
            org,
            None,
            Change {
                kind: "grant_lapsed",
                object: Some(&object),
                principal: Some(principal),
                reach: Reach::Subtree,
                properties: None,
                details: json!({ "grant": grant, "role": role.as_str(), "expired_at": expires }),
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_up_to_an_hour() {
        assert_eq!(backoff(1), Duration::from_secs(10));
        assert_eq!(backoff(2), Duration::from_secs(20));
        assert_eq!(backoff(3), Duration::from_secs(40));
        assert_eq!(backoff(9), Duration::from_secs(2560));
        assert_eq!(backoff(10), Duration::from_hours(1));
        assert_eq!(backoff(u32::MAX), Duration::from_hours(1));
        assert_eq!(backoff(0), Duration::from_secs(10));
    }

    #[test]
    fn kinds_round_trip() {
        for kind in [
            JobKind::DropEventPartitions,
            JobKind::PurgeTrash,
            JobKind::PurgeMutationResults,
            JobKind::PurgeNotifications,
            JobKind::LapseGrant(GrantId::generate()),
            JobKind::ExpireUpload(Uuid::now_v7()),
            JobKind::Due {
                annotation: scribant_model::AnnotationId::generate(),
                version: 3,
            },
            JobKind::Thumbnail {
                file: scribant_model::ObjectId::generate(),
                version: 3,
            },
            JobKind::ExpireQuarantine(scribant_model::ObjectId::generate()),
            JobKind::SendMail {
                item: scribant_model::ObjectId::generate(),
                attempt: 4,
            },
        ] {
            assert_eq!(JobKind::parse(kind.name(), &kind.payload()), Ok(kind));
        }
        assert!(JobKind::parse("lapse_grant", &json!({})).is_err());
        assert!(JobKind::parse("from_the_future", &json!({})).is_err());
    }
}
