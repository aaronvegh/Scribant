//! The numbers the console's Health shows of the org's own data (spec 10.1): the jobs that
//! wait, and what is stored. The server's version, its backups and its stopped jobs are read
//! where they are kept; how far the search index is behind is the index's own to say.

use scribant_authz::OrgAction;
use sqlx::Row;
use time::OffsetDateTime;

use crate::Store;
use crate::access::Authz;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};

/// The jobs of one kind that are due or running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobBacklog {
    /// The kind, as the queue names it: `send_mail`, `thumbnail`.
    pub kind: String,
    /// How many are due or running.
    pub waiting: u64,
    /// When the one that has waited longest was due.
    pub oldest_due_at: OffsetDateTime,
}

/// What the org has stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stored {
    /// How many pieces of file content are kept, content that files share counted once.
    pub contents: u64,
    /// Their bytes, before they are sealed.
    pub content_bytes: u64,
    /// The bytes of the whole database on disk, every org of the instance together.
    pub database_bytes: u64,
}

/// The org's health in numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthNumbers {
    /// The org's jobs that are due or running, the longest list first. Stopped jobs are
    /// [`Store::parked_jobs`].
    pub jobs: Vec<JobBacklog>,
    /// What is stored.
    pub stored: Stored,
}

impl Store {
    /// The org's health in numbers, for its Owners and Admins (spec 10.1 "Health").
    ///
    /// # Errors
    /// If the actor may not, or a row cannot be read.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn health_numbers(&self, ctx: &PermissionContext) -> Result<HealthNumbers> {
        let mut tx = self.begin(ctx.org()).await?;
        let registry = Self::load_registry(&mut tx).await?;
        Authz::load(&mut tx, ctx, &registry, self.now())
            .await?
            .require_org(OrgAction::ManageJobs)?;

        let count = |n: i64, what: &str| {
            u64::try_from(n).map_err(|_| StoreError::Corrupt(format!("{n} {what}")))
        };
        let mut jobs = Vec::new();
        for row in sqlx::query(
            "SELECT kind, count(*) AS waiting, min(run_at) AS oldest FROM jobs \
             WHERE NOT parked AND (run_at <= coldline_now() OR leased_until IS NOT NULL) \
             GROUP BY kind ORDER BY count(*) DESC, kind",
        )
        .fetch_all(&mut *tx)
        .await?
        {
            jobs.push(JobBacklog {
                kind: row.try_get("kind")?,
                waiting: count(row.try_get("waiting")?, "jobs")?,
                oldest_due_at: row.try_get("oldest")?,
            });
        }
        let row = sqlx::query(
            "SELECT count(*) AS contents, coalesce(sum(size), 0)::bigint AS bytes, \
               pg_database_size(current_database()) AS database FROM blobs",
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(HealthNumbers {
            jobs,
            stored: Stored {
                contents: count(row.try_get("contents")?, "contents")?,
                content_bytes: count(row.try_get("bytes")?, "bytes")?,
                database_bytes: count(row.try_get("database")?, "bytes")?,
            },
        })
    }
}
