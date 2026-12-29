//! The instance's own backups (spec 6.9, decision 0190): when they are taken, where they go
//! and for how long they are kept, set by Owners and Admins; and what the backup service,
//! which runs beside the server, reads and records as it takes them.
//!
//! The settings are the instance's, not an org's. Those who manage an org's jobs may see and
//! set them: on a self-hosted instance that is the team that runs it. An instance that serves
//! orgs that do not run it turns this off in its configuration, and the server refuses.
//!
//! A bucket's secret access key is kept sealed with the master key, by the server, and is
//! never read back by an app: the store only ever holds it sealed.

use std::time::Duration;

use scribant_authz::OrgAction;
use serde_json::json;
use sqlx::postgres::PgRow;
use sqlx::{Postgres, Row as _, Transaction};
use time::{OffsetDateTime, PrimitiveDateTime, Time};
use uuid::Uuid;

use crate::Store;
use crate::access::Authz;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::journal::{self, Change, Reach};

/// The hours a schedule may leave between backups: each divides the day.
pub const BACKUP_HOURS: [u8; 8] = [1, 2, 3, 4, 6, 8, 12, 24];

/// The longest backups may be kept, in days.
pub const MAX_BACKUP_KEEP_DAYS: u16 = 3650;

/// How long after a failed backup the schedule tries again.
pub const BACKUP_RETRY: Duration = Duration::from_hours(1);

/// How many finished backups are remembered.
const RUNS_KEPT: i64 = 200;

/// The longest a failure's words are kept.
const MAX_ERROR_CHARS: usize = 1000;

/// When backups are taken and for how long they are kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupSchedule {
    /// A backup every this many hours, one of [`BACKUP_HOURS`]; 0 is no schedule.
    pub every_hours: u8,
    /// The hour of the day, in `time_zone`, the schedule counts from.
    pub at_hour: u8,
    /// The time zone `at_hour` is in, as `America/Toronto`.
    pub time_zone: String,
    /// A backup older than this many days is removed, but never the newest good one.
    pub keep_days: u16,
}

impl Default for BackupSchedule {
    fn default() -> Self {
        Self {
            every_hours: 0,
            at_hour: 3,
            time_zone: "UTC".to_owned(),
            keep_days: 14,
        }
    }
}

/// An S3 bucket backups go to, without its secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupBucket {
    /// The bucket, which must exist.
    pub bucket: String,
    /// Its region.
    pub region: String,
    /// The service's address, for other services than AWS.
    pub endpoint: Option<String>,
    /// The access key's id.
    pub access_key_id: String,
}

/// Where backups go.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum BackupPlace {
    /// The install's own backups folder.
    #[default]
    Folder,
    /// An S3 bucket.
    S3(BackupBucket),
}

impl BackupPlace {
    /// The place's kind, as stored and sent: `folder` or `s3`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Folder => "folder",
            Self::S3(_) => "s3",
        }
    }
}

/// New settings for backups.
#[derive(Debug, Clone)]
pub struct NewBackupSettings {
    /// When, and for how long they are kept.
    pub schedule: BackupSchedule,
    /// Where.
    pub place: BackupPlace,
    /// The bucket's secret access key, sealed with the master key. Without one, the secret
    /// already kept stays, which is allowed only while the bucket's service and key id do.
    pub sealed_secret: Option<Vec<u8>>,
}

/// One backup the service finished.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupRun {
    /// Whether a person asked for it, not the schedule.
    pub asked: bool,
    /// The kind of place it went to: `folder` or `s3`.
    pub place: String,
    /// When it began.
    pub started_at: OffsetDateTime,
    /// When it ended.
    pub finished_at: OffsetDateTime,
    /// Whether it was made, checked and found whole.
    pub good: bool,
    /// The backup's name, when one was made.
    pub name: Option<String>,
    /// Its database dump and file content, in bytes.
    pub bytes: Option<u64>,
    /// Why it failed, when it did.
    pub error: Option<String>,
}

/// What the place held when the service last listed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackupsKept {
    /// The complete backups there.
    pub count: u32,
    /// Their bytes.
    pub bytes: u64,
    /// When they were counted.
    pub at: OffsetDateTime,
}

/// Backups as the console shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupStatus {
    /// When, and for how long they are kept.
    pub schedule: BackupSchedule,
    /// Where.
    pub place: BackupPlace,
    /// When a backup was asked for that has not begun.
    pub asked_at: Option<OffsetDateTime>,
    /// When the backup service last looked; never, if it has not run.
    pub service_seen_at: Option<OffsetDateTime>,
    /// When the backup being taken began, if one is.
    pub running_since: Option<OffsetDateTime>,
    /// What the place holds.
    pub kept: Option<BackupsKept>,
    /// Why the place could not be listed or tidied, when it could not.
    pub place_error: Option<String>,
    /// The newest good backup.
    pub last_good: Option<BackupRun>,
    /// The newest backup, good or not.
    pub last: Option<BackupRun>,
    /// The time this was read, by the server's clock.
    pub now: OffsetDateTime,
}

/// Why a backup is due.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupDue {
    /// A person asked for one.
    Asked,
    /// The schedule's time came, or an hour passed since a failure.
    Scheduled,
}

/// What the backup service reads each time it looks.
#[derive(Debug, Clone)]
pub struct BackupWork {
    /// When, and for how long they are kept.
    pub schedule: BackupSchedule,
    /// Where.
    pub place: BackupPlace,
    /// The bucket's secret access key, sealed with the master key.
    pub sealed_secret: Option<Vec<u8>>,
    /// Whether a backup is due now, and why.
    pub due: Option<BackupDue>,
    /// When the settings last changed.
    pub changed_at: Option<OffsetDateTime>,
}

/// How a backup the service took ended.
#[derive(Debug, Clone)]
pub struct BackupOutcome {
    /// Why it was taken.
    pub due: BackupDue,
    /// The kind of place it went to.
    pub place: &'static str,
    /// When it began.
    pub started_at: OffsetDateTime,
    /// The backup's name and bytes, if it was made and checked, or why not.
    pub result: std::result::Result<(String, u64), String>,
}

/// The latest time at or before `local_now` that a schedule of a backup every `every` hours,
/// counted from `at` o'clock, names.
fn slot_before(local_now: PrimitiveDateTime, every: u8, at: u8) -> PrimitiveDateTime {
    let every = every.max(1);
    let hour = local_now.hour();
    let since = (u16::from(hour) + 24 - u16::from(at % every)) % u16::from(every);
    let top = local_now.replace_time(Time::from_hms(hour, 0, 0).unwrap_or(Time::MIDNIGHT));
    top - time::Duration::hours(i64::from(since))
}

/// Whether the schedule asks for a backup now. `last_started` is when the newest finished
/// backup began, in the schedule's time zone; `since_failure` is how long ago it ended, if it
/// failed.
fn scheduled_now(
    schedule: &BackupSchedule,
    local_now: PrimitiveDateTime,
    last_started: Option<PrimitiveDateTime>,
    since_failure: Option<Duration>,
) -> bool {
    if schedule.every_hours == 0 {
        return false;
    }
    // After a failure the time stays due, but not at once: the service would try without a
    // pause while whatever is wrong stays wrong.
    if let Some(since) = since_failure {
        return since >= BACKUP_RETRY;
    }
    let slot = slot_before(local_now, schedule.every_hours, schedule.at_hour);
    last_started.is_none_or(|last| last < slot)
}

fn refused(why: &str) -> StoreError {
    StoreError::SettingRefused(why.to_owned())
}

/// A name with no spaces or control characters, of at most `max` bytes.
fn plain(value: &str, max: usize) -> bool {
    !value.is_empty() && value.len() <= max && value.chars().all(|c| c.is_ascii_graphic())
}

fn check_schedule(schedule: &BackupSchedule) -> Result<()> {
    if schedule.every_hours != 0 && !BACKUP_HOURS.contains(&schedule.every_hours) {
        return Err(refused(
            "backups are taken every 1, 2, 3, 4, 6, 8, 12 or 24 hours",
        ));
    }
    if schedule.at_hour > 23 {
        return Err(refused("the hour backups start at is from 0 to 23"));
    }
    if schedule.keep_days == 0 || schedule.keep_days > MAX_BACKUP_KEEP_DAYS {
        return Err(refused("backups are kept for 1 to 3650 days"));
    }
    Ok(())
}

fn check_bucket(bucket: &BackupBucket) -> Result<()> {
    if !plain(&bucket.bucket, 63) {
        return Err(refused("the bucket's name is not one"));
    }
    if !plain(&bucket.region, 64) {
        return Err(refused("the bucket's region is not one"));
    }
    if !plain(&bucket.access_key_id, 128) {
        return Err(refused("the access key's id is not one"));
    }
    if let Some(endpoint) = &bucket.endpoint {
        let parsed = url::Url::parse(endpoint).ok().filter(|url| {
            matches!(url.scheme(), "https" | "http")
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
        });
        if parsed.is_none() || endpoint.len() > 500 {
            return Err(refused(
                "the bucket's service is an https:// or http:// address",
            ));
        }
    }
    Ok(())
}

fn trimmed(error: &str) -> String {
    error.chars().take(MAX_ERROR_CHARS).collect()
}

fn unsigned(value: Option<i64>) -> Option<u64> {
    value.and_then(|v| u64::try_from(v).ok())
}

fn schedule_of(row: &PgRow) -> Result<BackupSchedule> {
    let small = |name: &str| -> Result<i32> { Ok(row.try_get(name)?) };
    Ok(BackupSchedule {
        every_hours: u8::try_from(small("every_hours")?).unwrap_or(0),
        at_hour: u8::try_from(small("at_hour")?).unwrap_or(0),
        time_zone: row.try_get("time_zone")?,
        keep_days: u16::try_from(small("keep_days")?).unwrap_or(1),
    })
}

fn place_of(row: &PgRow) -> Result<BackupPlace> {
    let kind: String = row.try_get("place")?;
    if kind != "s3" {
        return Ok(BackupPlace::Folder);
    }
    let text = |name: &str| -> Result<Option<String>> { Ok(row.try_get(name)?) };
    match (
        text("s3_bucket")?,
        text("s3_region")?,
        text("s3_access_key_id")?,
    ) {
        (Some(bucket), Some(region), Some(access_key_id)) => Ok(BackupPlace::S3(BackupBucket {
            bucket,
            region,
            endpoint: text("s3_endpoint")?,
            access_key_id,
        })),
        _ => Err(StoreError::Corrupt(
            "backups go to a bucket that is not named".into(),
        )),
    }
}

fn run_of(row: &PgRow) -> Result<BackupRun> {
    Ok(BackupRun {
        asked: row.try_get("asked")?,
        place: row.try_get("place")?,
        started_at: row.try_get("started_at")?,
        finished_at: row.try_get("finished_at")?,
        good: row.try_get("good")?,
        name: row.try_get("name")?,
        bytes: unsigned(row.try_get("bytes")?),
        error: row.try_get("error")?,
    })
}

/// Lets a transaction that has checked who asks, or the backup service's own, read and write
/// the backup tables, which are no org's.
async fn as_instance(tx: &mut Transaction<'_, Postgres>) -> Result<()> {
    sqlx::query("SELECT set_config('coldline.jobs', 'worker', true)")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

impl Store {
    /// The instance's backups: their settings, the newest ones, and what the backup service
    /// last saw. For those who see the server's health (spec 10.1).
    ///
    /// # Errors
    /// If the actor is not an active Owner or Admin, or the database fails.
    pub async fn backup_status(&self, ctx: &PermissionContext) -> Result<BackupStatus> {
        let mut tx = self.begin(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        let authz = Authz::load(&mut tx, ctx, &registry, self.now()).await?;
        authz.require_org(OrgAction::ManageJobs)?;
        as_instance(&mut tx).await?;
        let settings = sqlx::query("SELECT *, coldline_now() AS now FROM backup_settings")
            .fetch_optional(&mut *tx)
            .await?;
        let last = sqlx::query(
            "SELECT asked, place, started_at, finished_at, good, name, bytes, error \
             FROM backup_runs ORDER BY started_at DESC, id DESC LIMIT 1",
        )
        .fetch_optional(&mut *tx)
        .await?;
        let last_good = sqlx::query(
            "SELECT asked, place, started_at, finished_at, good, name, bytes, error \
             FROM backup_runs WHERE good ORDER BY started_at DESC, id DESC LIMIT 1",
        )
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        let mut status = BackupStatus {
            schedule: BackupSchedule::default(),
            place: BackupPlace::Folder,
            asked_at: None,
            service_seen_at: None,
            running_since: None,
            kept: None,
            place_error: None,
            last_good: last_good.as_ref().map(run_of).transpose()?,
            last: last.as_ref().map(run_of).transpose()?,
            now: self.now(),
        };
        if let Some(row) = &settings {
            status.schedule = schedule_of(row)?;
            status.place = place_of(row)?;
            status.asked_at = row.try_get("asked_at")?;
            status.service_seen_at = row.try_get("worker_seen_at")?;
            status.running_since = row.try_get("running_since")?;
            status.place_error = row.try_get("place_error")?;
            status.now = row.try_get("now")?;
            let count: Option<i32> = row.try_get("kept_count")?;
            let at: Option<OffsetDateTime> = row.try_get("listed_at")?;
            if let (Some(count), Some(at)) = (count, at) {
                status.kept = Some(BackupsKept {
                    count: u32::try_from(count).unwrap_or(0),
                    bytes: unsigned(row.try_get("kept_bytes")?).unwrap_or(0),
                    at,
                });
            }
        }
        Ok(status)
    }

    /// Sets when backups are taken, where they go and for how long they are kept. Audited,
    /// without the bucket's secret.
    ///
    /// # Errors
    /// If the actor is not an active Owner or Admin; the schedule, time zone or bucket is not
    /// one; or a bucket is named with no secret, when none is kept for its service and key.
    #[tracing::instrument(skip(self, new), fields(org = %ctx.org()))]
    pub async fn set_backups(
        &self,
        ctx: &PermissionContext,
        new: &NewBackupSettings,
    ) -> Result<()> {
        check_schedule(&new.schedule)?;
        if let BackupPlace::S3(bucket) = &new.place {
            check_bucket(bucket)?;
        }
        let (mut tx, _) = self.org_write(ctx, OrgAction::ManageJobs).await?;
        as_instance(&mut tx).await?;
        let known: Option<i32> =
            sqlx::query_scalar("SELECT 1 FROM pg_timezone_names WHERE name = $1")
                .bind(&new.schedule.time_zone)
                .fetch_optional(&mut *tx)
                .await?;
        if known.is_none() {
            return Err(refused("the time zone is not one, such as America/Toronto"));
        }
        sqlx::query("INSERT INTO backup_settings DEFAULT VALUES ON CONFLICT DO NOTHING")
            .execute(&mut *tx)
            .await?;
        let before = sqlx::query("SELECT * FROM backup_settings FOR UPDATE")
            .fetch_one(&mut *tx)
            .await?;
        let bucket = match &new.place {
            BackupPlace::Folder => None,
            BackupPlace::S3(bucket) => Some(bucket),
        };
        // A secret already kept is used again only by the service and the key it was given
        // for, so that changing either never sends requests signed with it somewhere new.
        let secret = match (bucket, &new.sealed_secret) {
            (None, _) => None,
            (Some(_), Some(sealed)) => Some(sealed.clone()),
            (Some(bucket), None) => {
                let kept: Option<Vec<u8>> = before.try_get("s3_secret")?;
                let endpoint: Option<String> = before.try_get("s3_endpoint")?;
                let key: Option<String> = before.try_get("s3_access_key_id")?;
                match kept {
                    Some(kept)
                        if endpoint == bucket.endpoint
                            && key.as_deref() == Some(&bucket.access_key_id) =>
                    {
                        Some(kept)
                    }
                    _ => return Err(refused("the bucket's secret access key is needed")),
                }
            }
        };
        sqlx::query(
            "UPDATE backup_settings SET every_hours = $1, at_hour = $2, time_zone = $3, \
             keep_days = $4, place = $5, s3_bucket = $6, s3_region = $7, s3_endpoint = $8, \
             s3_access_key_id = $9, s3_secret = $10, changed_at = coldline_now(), \
             kept_count = CASE WHEN place = $5 AND s3_bucket IS NOT DISTINCT FROM $6 \
                 AND s3_endpoint IS NOT DISTINCT FROM $8 THEN kept_count END, \
             place_error = NULL",
        )
        .bind(i32::from(new.schedule.every_hours))
        .bind(i32::from(new.schedule.at_hour))
        .bind(&new.schedule.time_zone)
        .bind(i32::from(new.schedule.keep_days))
        .bind(new.place.kind())
        .bind(bucket.map(|b| b.bucket.as_str()))
        .bind(bucket.map(|b| b.region.as_str()))
        .bind(bucket.and_then(|b| b.endpoint.as_deref()))
        .bind(bucket.map(|b| b.access_key_id.as_str()))
        .bind(secret)
        .execute(&mut *tx)
        .await?;
        journal::record(
            &mut tx,
            ctx.org(),
            Some(ctx.actor()),
            Change {
                kind: "backups_changed",
                object: None,
                principal: None,
                reach: Reach::None,
                properties: None,
                details: json!({
                    "every_hours": new.schedule.every_hours,
                    "at_hour": new.schedule.at_hour,
                    "time_zone": new.schedule.time_zone,
                    "keep_days": new.schedule.keep_days,
                    "place": new.place.kind(),
                    "bucket": bucket.map(|b| b.bucket.as_str()),
                    "endpoint": bucket.and_then(|b| b.endpoint.as_deref()),
                    "new_secret": new.sealed_secret.is_some() && bucket.is_some(),
                }),
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Asks the backup service for a backup now. Asking again before it begins asks nothing
    /// more. Audited.
    ///
    /// # Errors
    /// If the actor is not an active Owner or Admin, or the database fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn ask_for_backup(&self, ctx: &PermissionContext) -> Result<()> {
        let (mut tx, _) = self.org_write(ctx, OrgAction::ManageJobs).await?;
        as_instance(&mut tx).await?;
        sqlx::query(
            "INSERT INTO backup_settings (asked_at) VALUES (coldline_now()) \
             ON CONFLICT (one) DO UPDATE SET asked_at = coalesce(backup_settings.asked_at, excluded.asked_at)",
        )
        .execute(&mut *tx)
        .await?;
        journal::record(
            &mut tx,
            ctx.org(),
            Some(ctx.actor()),
            Change {
                kind: "backup_asked",
                object: None,
                principal: None,
                reach: Reach::None,
                properties: None,
                details: json!({}),
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// The backup service starting: no backup is being taken, whatever a restored database or
    /// a service that was stopped says.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn backup_service_started(&self) -> Result<()> {
        let mut tx = self.begin_worker().await?;
        sqlx::query(
            "INSERT INTO backup_settings (worker_seen_at) VALUES (coldline_now()) \
             ON CONFLICT (one) DO UPDATE SET worker_seen_at = excluded.worker_seen_at, running_since = NULL",
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// What the backup service reads each time it looks: the settings, and whether a backup
    /// is due. It also notes that the service looked.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn backup_work(&self) -> Result<BackupWork> {
        let mut tx = self.begin_worker().await?;
        let row = sqlx::query(
            "INSERT INTO backup_settings (worker_seen_at) VALUES (coldline_now()) \
             ON CONFLICT (one) DO UPDATE SET worker_seen_at = excluded.worker_seen_at \
             RETURNING *, coldline_now() AS now, (coldline_now() AT TIME ZONE time_zone) AS local_now",
        )
        .fetch_one(&mut *tx)
        .await?;
        let schedule = schedule_of(&row)?;
        let last = sqlx::query(
            "SELECT (started_at AT TIME ZONE $1) AS local_started, good, finished_at \
             FROM backup_runs ORDER BY started_at DESC, id DESC LIMIT 1",
        )
        .bind(&schedule.time_zone)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        let now: OffsetDateTime = row.try_get("now")?;
        let asked: Option<OffsetDateTime> = row.try_get("asked_at")?;
        let (last_started, since_failure) = match &last {
            None => (None, None),
            Some(last) => {
                let good: bool = last.try_get("good")?;
                let finished: OffsetDateTime = last.try_get("finished_at")?;
                let since = Duration::try_from(now - finished).unwrap_or(Duration::ZERO);
                (
                    Some(last.try_get::<PrimitiveDateTime, _>("local_started")?),
                    (!good).then_some(since),
                )
            }
        };
        let due = if asked.is_some() {
            Some(BackupDue::Asked)
        } else if scheduled_now(
            &schedule,
            row.try_get("local_now")?,
            last_started,
            since_failure,
        ) {
            Some(BackupDue::Scheduled)
        } else {
            None
        };
        Ok(BackupWork {
            place: place_of(&row)?,
            sealed_secret: row.try_get("s3_secret")?,
            changed_at: row.try_get("changed_at")?,
            schedule,
            due,
        })
    }

    /// The backup service beginning a backup: whoever asked has been answered.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn backup_began(&self) -> Result<OffsetDateTime> {
        let mut tx = self.begin_worker().await?;
        let now: OffsetDateTime = sqlx::query_scalar(
            "UPDATE backup_settings SET running_since = coldline_now(), asked_at = NULL \
             RETURNING running_since",
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(now)
    }

    /// Records how a backup ended, and forgets all but the newest finished backups.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn backup_finished(&self, outcome: &BackupOutcome) -> Result<()> {
        let mut tx = self.begin_worker().await?;
        let (name, bytes, error) = match &outcome.result {
            Ok((name, bytes)) => (Some(name.as_str()), i64::try_from(*bytes).ok(), None),
            Err(error) => (None, None, Some(trimmed(error))),
        };
        sqlx::query(
            "INSERT INTO backup_runs (id, asked, place, started_at, finished_at, good, name, bytes, error) \
             VALUES ($1, $2, $3, $4, coldline_now(), $5, $6, $7, $8)",
        )
        .bind(Uuid::now_v7())
        .bind(outcome.due == BackupDue::Asked)
        .bind(outcome.place)
        .bind(outcome.started_at)
        .bind(outcome.result.is_ok())
        .bind(name)
        .bind(bytes)
        .bind(error)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE backup_settings SET running_since = NULL")
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "DELETE FROM backup_runs WHERE id NOT IN \
             (SELECT id FROM backup_runs ORDER BY started_at DESC, id DESC LIMIT $1)",
        )
        .bind(RUNS_KEPT)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Records what the backups' place holds, as the service last listed it: its complete
    /// backups and their bytes, or why it could not be listed or tidied.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn backups_listed(
        &self,
        listed: std::result::Result<(u32, u64), &str>,
    ) -> Result<()> {
        let mut tx = self.begin_worker().await?;
        match listed {
            Ok((count, bytes)) => {
                sqlx::query(
                    "UPDATE backup_settings SET kept_count = $1, kept_bytes = $2, \
                     listed_at = coldline_now(), place_error = NULL",
                )
                .bind(i32::try_from(count).unwrap_or(i32::MAX))
                .bind(i64::try_from(bytes).unwrap_or(i64::MAX))
                .execute(&mut *tx)
                .await?;
            }
            Err(error) => {
                sqlx::query("UPDATE backup_settings SET place_error = $1")
                    .bind(trimmed(error))
                    .execute(&mut *tx)
                    .await?;
            }
        }
        tx.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    fn every(every_hours: u8, at_hour: u8) -> BackupSchedule {
        BackupSchedule {
            every_hours,
            at_hour,
            ..BackupSchedule::default()
        }
    }

    #[test]
    fn a_schedules_time_is_the_latest_one_passed() {
        // Daily at three: before three, yesterday's.
        assert_eq!(
            slot_before(datetime!(2026-12-24 01:20), 24, 3),
            datetime!(2026-12-23 03:00)
        );
        assert_eq!(
            slot_before(datetime!(2026-12-24 03:00), 24, 3),
            datetime!(2026-12-24 03:00)
        );
        // Every six hours from three: three, nine, fifteen, twenty-one.
        assert_eq!(
            slot_before(datetime!(2026-12-24 10:59), 6, 3),
            datetime!(2026-12-24 09:00)
        );
        assert_eq!(
            slot_before(datetime!(2026-12-24 02:00), 6, 3),
            datetime!(2026-12-23 21:00)
        );
        // An hour to count from beyond the gap is the same schedule.
        assert_eq!(
            slot_before(datetime!(2026-12-24 10:59), 6, 15),
            datetime!(2026-12-24 09:00)
        );
        assert_eq!(
            slot_before(datetime!(2026-12-24 10:59), 1, 3),
            datetime!(2026-12-24 10:00)
        );
    }

    #[test]
    fn a_backup_is_due_once_for_each_time_and_again_an_hour_after_a_failure() {
        let daily = every(24, 3);
        let now = datetime!(2026-12-24 03:05);
        // No schedule asks for nothing.
        assert!(!scheduled_now(&every(0, 3), now, None, None));
        // The first backup is due as soon as there is a schedule.
        assert!(scheduled_now(&daily, now, None, None));
        // Yesterday's does not cover today's time, and today's does.
        assert!(scheduled_now(
            &daily,
            now,
            Some(datetime!(2026-12-23 03:00)),
            None
        ));
        assert!(!scheduled_now(
            &daily,
            now,
            Some(datetime!(2026-12-24 03:00)),
            None
        ));
        // One asked for just before the time does not stand in for it.
        assert!(scheduled_now(
            &daily,
            now,
            Some(datetime!(2026-12-24 02:55)),
            None
        ));
        // A failure is tried again after an hour, not before, whenever it began.
        let failed = Some(datetime!(2026-12-24 03:00));
        assert!(!scheduled_now(
            &daily,
            now,
            failed,
            Some(Duration::from_mins(5))
        ));
        assert!(scheduled_now(&daily, now, failed, Some(BACKUP_RETRY)));
        assert!(!scheduled_now(
            &daily,
            now,
            Some(datetime!(2026-12-23 03:00)),
            Some(Duration::from_mins(5))
        ));
    }

    #[test]
    fn settings_that_are_not_ones_are_refused() {
        assert!(check_schedule(&every(24, 3)).is_ok());
        assert!(check_schedule(&every(0, 3)).is_ok());
        assert!(check_schedule(&every(5, 3)).is_err());
        assert!(check_schedule(&every(24, 24)).is_err());
        let mut kept = every(24, 3);
        kept.keep_days = 0;
        assert!(check_schedule(&kept).is_err());

        let bucket = |endpoint: Option<&str>| BackupBucket {
            bucket: "backups".into(),
            region: "us-east-1".into(),
            endpoint: endpoint.map(str::to_owned),
            access_key_id: "AKIDEXAMPLE".into(),
        };
        assert!(check_bucket(&bucket(None)).is_ok());
        assert!(check_bucket(&bucket(Some("https://s3.example.org"))).is_ok());
        assert!(check_bucket(&bucket(Some("ftp://s3.example.org"))).is_err());
        assert!(check_bucket(&bucket(Some("https://me:secret@s3.example.org"))).is_err());
        let mut spaced = bucket(None);
        spaced.bucket = "my backups".into();
        assert!(check_bucket(&spaced).is_err());
    }
}
