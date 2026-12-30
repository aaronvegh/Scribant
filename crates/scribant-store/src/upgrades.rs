//! Upgrading the server from the console (spec 6.9, decision 0200): what an Owner asks for,
//! and what the helper, which runs beside the server and holds Docker's socket, records as it
//! does it.
//!
//! All the helper takes from here is an id and a version. It treats both as if anyone could
//! have written them.

use std::time::Duration;

use scribant_authz::OrgAction;
use scribant_model::{OrgId, PrincipalId};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::postgres::PgRow;
use sqlx::{Postgres, Row as _, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::access::Authz;
use crate::journal::{self, Change, Reach};
use crate::{PermissionContext, Result, Store, StoreError};

/// How lately the helper must have looked to be running. It looks every few seconds.
pub const HELPER_SEEN: Duration = Duration::from_mins(1);

/// The longest a failure's words are kept.
const MAX_ERROR_CHARS: usize = 1000;

/// What the helper is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpgradeStep {
    /// Taking a backup, and checking it.
    Backup,
    /// Fetching the release's images, and writing them into the install.
    Fetch,
    /// Starting the new version.
    Start,
    /// Going back to the version before, as the new one did not start.
    Back,
}

/// How an upgrade ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpgradeOutcome {
    /// The new version runs.
    Done,
    /// It stopped before it changed anything.
    Stopped,
    /// The new version did not start, and the one before runs again.
    Undone,
    /// Neither runs, until someone sees to it at the machine.
    Stuck,
}

macro_rules! words {
    ($type:ident, $what:literal, { $($variant:ident => $word:literal),* $(,)? }) => {
        impl $type {
            /// The word it is stored and sent as.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $word),* }
            }

            fn parse(word: &str) -> Result<Self> {
                match word {
                    $($word => Ok(Self::$variant),)*
                    other => Err(StoreError::Corrupt(format!(concat!($what, " `{}`"), other))),
                }
            }
        }
    };
}

words!(UpgradeStep, "upgrade step", {
    Backup => "backup", Fetch => "fetch", Start => "start", Back => "back",
});
words!(UpgradeOutcome, "upgrade outcome", {
    Done => "done", Stopped => "stopped", Undone => "undone", Stuck => "stuck",
});

/// How far an upgrade has come, as the helper records it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradeProgress {
    /// When it began.
    #[serde(with = "time::serde::rfc3339")]
    pub started_at: OffsetDateTime,
    /// What is being done, or was last.
    pub step: UpgradeStep,
    /// The backup taken first, once there is one.
    pub backup: Option<String>,
    /// When it was taken.
    #[serde(with = "time::serde::rfc3339::option")]
    pub backup_at: Option<OffsetDateTime>,
    /// From when the server was away.
    #[serde(with = "time::serde::rfc3339::option")]
    pub away_from: Option<OffsetDateTime>,
    /// When it ended, how, and why if it failed.
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
    /// How it ended.
    pub outcome: Option<UpgradeOutcome>,
    /// What went wrong.
    pub error: Option<String>,
}

/// An upgrade someone asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upgrade {
    /// Its id.
    pub id: Uuid,
    /// Who asked, if they are of the org that is looking.
    pub asked_by: Option<PrincipalId>,
    /// When.
    pub asked_at: OffsetDateTime,
    /// The version that ran.
    pub from: String,
    /// The version asked for.
    pub version: String,
    /// How far it has come, once the helper has begun.
    pub progress: Option<UpgradeProgress>,
}

/// Upgrades as the console shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpgradeStatus {
    /// Whether the helper runs, so that the server can be upgraded from the console.
    pub helper: bool,
    /// The newest upgrade asked for.
    pub last: Option<Upgrade>,
}

/// What the helper finds to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpgradeAsked {
    /// The upgrade's id.
    pub id: Uuid,
    /// The version asked for, as it was written.
    pub version: String,
    /// Whether the helper has begun it.
    pub started: bool,
    /// How long ago it was asked for.
    pub age: Duration,
}

fn upgrade_of(row: &PgRow, org: OrgId) -> Result<Upgrade> {
    let theirs: Uuid = row.try_get("org_id")?;
    let started_at: Option<OffsetDateTime> = row.try_get("started_at")?;
    let step: Option<String> = row.try_get("step")?;
    let outcome: Option<String> = row.try_get("outcome")?;
    let finished_at: Option<OffsetDateTime> = row.try_get("finished_at")?;
    let asked_at: OffsetDateTime = row.try_get("asked_at")?;
    let progress = if started_at.is_none() && finished_at.is_none() {
        None
    } else {
        Some(UpgradeProgress {
            // One that ended before it began failed as it was asked for.
            started_at: started_at.unwrap_or(asked_at),
            step: step
                .as_deref()
                .map_or(Ok(UpgradeStep::Backup), UpgradeStep::parse)?,
            backup: row.try_get("backup")?,
            backup_at: row.try_get("backup_at")?,
            away_from: row.try_get("away_from")?,
            finished_at,
            outcome: outcome.as_deref().map(UpgradeOutcome::parse).transpose()?,
            error: row.try_get("error")?,
        })
    };
    Ok(Upgrade {
        id: row.try_get("id")?,
        asked_by: (theirs == org.as_uuid())
            .then(|| row.try_get("asked_by").map(PrincipalId::from_uuid))
            .transpose()?,
        asked_at,
        from: row.try_get("from_version")?,
        version: row.try_get("version")?,
        progress,
    })
}

/// Lets a transaction that has checked who asks read and write the upgrades, which are no
/// org's.
async fn as_instance(tx: &mut Transaction<'_, Postgres>) -> Result<()> {
    sqlx::query("SELECT set_config('coldline.jobs', 'worker', true)")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn helper_runs(tx: &mut Transaction<'_, Postgres>) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM upgrade_helper \
         WHERE seen_at > coldline_now() - make_interval(secs => $1))",
    )
    .bind(HELPER_SEEN.as_secs_f64())
    .fetch_one(&mut **tx)
    .await?)
}

impl Store {
    /// Whether the server can be upgraded from the console, and the newest upgrade. For those
    /// who see the server's health (spec 10.1).
    ///
    /// # Errors
    /// If the actor is not an active Owner or Admin, or the database fails.
    pub async fn upgrade_status(&self, ctx: &PermissionContext) -> Result<UpgradeStatus> {
        let mut tx = self.begin(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        Authz::load(&mut tx, ctx, &registry, self.now())
            .await?
            .require_org(OrgAction::ManageJobs)?;
        as_instance(&mut tx).await?;
        let helper = helper_runs(&mut tx).await?;
        let last = sqlx::query("SELECT * FROM upgrades ORDER BY asked_at DESC, id DESC LIMIT 1")
            .fetch_optional(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(UpgradeStatus {
            helper,
            last: last.map(|row| upgrade_of(&row, ctx.org())).transpose()?,
        })
    }

    /// Asks the helper to upgrade the server from `from` to `version`. Audited.
    ///
    /// # Errors
    /// If the actor is not an active Owner; or [`StoreError::SettingRefused`] if the helper
    /// does not run, or an upgrade is under way.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn ask_for_upgrade(
        &self,
        ctx: &PermissionContext,
        from: &str,
        version: &str,
    ) -> Result<()> {
        let (mut tx, _) = self.org_write(ctx, OrgAction::UpgradeServer).await?;
        as_instance(&mut tx).await?;
        if !helper_runs(&mut tx).await? {
            return Err(StoreError::SettingRefused(
                "upgrades from Admin are not turned on for this server".into(),
            ));
        }
        let asked = sqlx::query(
            "INSERT INTO upgrades (id, org_id, asked_by, asked_at, from_version, version) \
             VALUES ($1, $2, $3, coldline_now(), $4, $5) ON CONFLICT DO NOTHING",
        )
        .bind(Uuid::now_v7())
        .bind(ctx.org().as_uuid())
        .bind(ctx.actor().as_uuid())
        .bind(from)
        .bind(version)
        .execute(&mut *tx)
        .await?;
        if asked.rows_affected() == 0 {
            return Err(StoreError::SettingRefused(
                "the server is being upgraded already".into(),
            ));
        }
        journal::record(
            &mut tx,
            ctx.org(),
            Some(ctx.actor()),
            Change {
                kind: "upgrade_asked",
                object: None,
                principal: None,
                reach: Reach::None,
                properties: None,
                details: json!({ "version": version, "from": from }),
            },
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// The helper looks: notes that it runs, and returns the upgrade that is not finished, if
    /// one is.
    ///
    /// # Errors
    /// If the database fails.
    pub async fn upgrade_helper_looks(&self) -> Result<Option<UpgradeAsked>> {
        let mut tx = self.begin_worker().await?;
        sqlx::query(
            "INSERT INTO upgrade_helper (seen_at) VALUES (coldline_now()) \
             ON CONFLICT (one) DO UPDATE SET seen_at = excluded.seen_at",
        )
        .execute(&mut *tx)
        .await?;
        let row = sqlx::query(
            "SELECT id, version, started_at IS NOT NULL AS started, \
               extract(epoch FROM coldline_now() - asked_at)::float8 AS age \
             FROM upgrades WHERE finished_at IS NULL",
        )
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        row.map(|row| {
            let age: f64 = row.try_get("age")?;
            Ok(UpgradeAsked {
                id: row.try_get("id")?,
                version: row.try_get("version")?,
                started: row.try_get("started")?,
                age: Duration::try_from_secs_f64(age).unwrap_or_default(),
            })
        })
        .transpose()
    }

    /// The helper records how far the upgrade `id` has come. Once it has ended, how it ended
    /// is audited, and it is changed no more. Says whether anything was recorded.
    ///
    /// # Errors
    /// If the database fails.
    #[tracing::instrument(skip(self, progress), fields(step = progress.step.as_str()))]
    pub async fn upgrade_went(&self, id: Uuid, progress: &UpgradeProgress) -> Result<bool> {
        let error: Option<String> = progress
            .error
            .as_deref()
            .map(|e| e.chars().take(MAX_ERROR_CHARS).collect());
        // An end has both its time and its outcome, or it is not one.
        let ended = progress.finished_at.zip(progress.outcome);
        let mut tx = self.begin_worker().await?;
        let row = sqlx::query(
            "SELECT org_id, version, from_version FROM upgrades \
             WHERE id = $1 AND finished_at IS NULL",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        let Some(row) = row else { return Ok(false) };
        let org = OrgId::from_uuid(row.try_get("org_id")?);
        // How it ended and its audit are one write.
        let (mut tx, _) = self.begin_write(org).await?;
        as_instance(&mut tx).await?;
        let recorded = sqlx::query(
            "UPDATE upgrades SET started_at = $2, step = $3, backup = $4, backup_at = $5, \
               away_from = $6, finished_at = $7, outcome = $8, error = $9 \
             WHERE id = $1 AND finished_at IS NULL",
        )
        .bind(id)
        .bind(progress.started_at)
        .bind(progress.step.as_str())
        .bind(progress.backup.as_deref())
        .bind(progress.backup_at)
        .bind(progress.away_from)
        .bind(ended.map(|(at, _)| at))
        .bind(ended.map(|(_, outcome)| outcome.as_str()))
        .bind(error.as_deref())
        .execute(&mut *tx)
        .await?;
        if recorded.rows_affected() == 0 {
            return Ok(false);
        }
        if let Some((_, outcome)) = ended {
            let version: String = row.try_get("version")?;
            let from: String = row.try_get("from_version")?;
            journal::record(
                &mut tx,
                org,
                None,
                Change {
                    kind: "upgrade_ended",
                    object: None,
                    principal: None,
                    reach: Reach::None,
                    properties: None,
                    details: json!({
                        "version": version,
                        "from": from,
                        "outcome": outcome.as_str(),
                        "error": error,
                    }),
                },
            )
            .await?;
        }
        tx.commit().await?;
        Ok(true)
    }
}
