//! The background job queue (spec 6.4, decision 0026), against a real PostgreSQL.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    missing_docs,
    reason = "tests"
)]

mod common;

use std::time::Duration;

use common::{CreateTestOrg, World, world};
use scribant_model::{OrgId, RoleName};
use scribant_store::{JobId, JobKind, MAX_ATTEMPTS, PermissionContext, Store, StoreError, backoff};
use sqlx::{PgPool, Row};
use time::OffsetDateTime;

const LEASE: Duration = Duration::from_mins(1);

/// A transaction that sees every org's jobs, as the worker does.
async fn worker_tx(pool: &PgPool) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('coldline.jobs', 'worker', true)")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx
}

/// Makes every job that is not parked due now, with no lease.
async fn make_all_due(w: &World) {
    let pool = w.raw().await;
    let mut tx = worker_tx(&pool).await;
    sqlx::query("UPDATE jobs SET run_at = now() - interval '1 second', lease = NULL, leased_until = NULL WHERE NOT parked")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// Each job's kind, org, attempts and whether it is parked, ordered by kind.
async fn jobs(w: &World) -> Vec<(String, Option<uuid::Uuid>, i32, bool)> {
    let pool = w.raw().await;
    let mut tx = worker_tx(&pool).await;
    let rows = sqlx::query("SELECT kind, org_id, attempts, parked FROM jobs ORDER BY kind, org_id")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    rows.iter()
        .map(|r| {
            (
                r.get("kind"),
                r.get("org_id"),
                r.get("attempts"),
                r.get("parked"),
            )
        })
        .collect()
}

/// Claims due jobs, finishing every one that is not of `kind`, until one of `kind` comes.
async fn claim_kind(store: &Store, kind: &str) -> scribant_store::Job {
    loop {
        let job = store
            .claim_job(LEASE)
            .await
            .unwrap()
            .unwrap_or_else(|| panic!("no `{kind}` job due"));
        if job.kind.name() == kind {
            return job;
        }
        assert!(store.finish_job(&job).await.unwrap());
    }
}

#[tokio::test]
async fn the_instance_and_each_org_have_their_recurring_jobs() {
    let w = world().await;
    let org = w.ctx.org().as_uuid();
    assert_eq!(
        jobs(&w).await,
        vec![
            ("drop_event_partitions".into(), None, 0, false),
            ("purge_mutation_results".into(), Some(org), 0, false),
            ("purge_notifications".into(), Some(org), 0, false),
            ("purge_trash".into(), Some(org), 0, false),
        ]
    );
}

#[tokio::test]
async fn an_org_sees_only_its_own_jobs() {
    let w = world().await;
    let other = w
        .store
        .create_test_org("other.example", "Other", "Olu")
        .await
        .unwrap();
    for org in [w.ctx.org(), other.org] {
        // Its own recurring jobs, and neither the other org's nor the instance's.
        assert_eq!(
            w.count_in(org, "SELECT count(*) AS n FROM jobs").await,
            3,
            "{org}"
        );
        assert_eq!(
            w.count_in(org, "SELECT count(*) AS n FROM jobs WHERE org_id IS NULL")
                .await,
            0
        );
    }
}

#[tokio::test]
async fn a_job_is_claimed_by_one_worker_at_a_time() {
    let w = world().await;
    make_all_due(&w).await;
    let (one, two, three, four, five) = tokio::join!(
        w.store.claim_job(LEASE),
        w.store.claim_job(LEASE),
        w.store.claim_job(LEASE),
        w.store.claim_job(LEASE),
        w.store.claim_job(LEASE)
    );
    let mut claimed: Vec<JobId> = [one, two, three, four, five]
        .into_iter()
        .filter_map(|j| j.unwrap().map(|j| j.id))
        .collect();
    claimed.sort();
    claimed.dedup();
    // Four jobs are due; five workers claim at once; each job goes to one worker.
    assert_eq!(claimed.len(), 4);
    assert!(w.store.claim_job(LEASE).await.unwrap().is_none());
}

#[tokio::test]
async fn a_recurring_job_is_queued_again_when_it_finishes() {
    let w = world().await;
    make_all_due(&w).await;
    let job = claim_kind(&w.store, "purge_mutation_results").await;
    assert_eq!(job.attempts, 1);
    assert!(w.store.finish_job(&job).await.unwrap());
    let pool = w.raw().await;
    let mut tx = worker_tx(&pool).await;
    let row = sqlx::query("SELECT run_at - now() > interval '59 minutes' AS later, attempts, lease FROM jobs WHERE id = $1")
        .bind(job.id.as_uuid())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert!(row.get::<bool, _>("later"));
    assert_eq!(row.get::<i32, _>("attempts"), 0);
    assert!(row.get::<Option<uuid::Uuid>, _>("lease").is_none());
    // Finishing it again changes nothing: the lease is gone.
    assert!(!w.store.finish_job(&job).await.unwrap());
}

#[tokio::test]
async fn a_job_whose_lease_ran_out_goes_to_another_worker() {
    let w = world().await;
    make_all_due(&w).await;
    let first = claim_kind(&w.store, "purge_mutation_results").await;
    // The first worker stalls; its lease runs out.
    make_all_due(&w).await;
    let second = claim_kind(&w.store, "purge_mutation_results").await;
    assert_eq!(second.id, first.id);
    assert_eq!(second.attempts, 2);
    // The stalled worker can neither finish nor fail what is no longer its job.
    assert!(!w.store.finish_job(&first).await.unwrap());
    assert!(!w.store.fail_job(&first, "late").await.unwrap());
    assert!(w.store.finish_job(&second).await.unwrap());
}

#[tokio::test]
async fn a_failing_job_backs_off_then_parks_and_an_admin_runs_it_again() {
    let w = world().await;
    make_all_due(&w).await;
    let job = claim_kind(&w.store, "purge_mutation_results").await;
    assert!(w.store.fail_job(&job, "boom").await.unwrap());
    let pool = w.raw().await;
    let mut tx = worker_tx(&pool).await;
    let row = sqlx::query("SELECT extract(epoch FROM run_at - now())::float8 AS wait, last_error, parked FROM jobs WHERE id = $1")
        .bind(job.id.as_uuid())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let wait: f64 = row.get("wait");
    assert!((wait - backoff(1).as_secs_f64()).abs() < 2.0, "{wait}");
    assert_eq!(
        row.get::<Option<String>, _>("last_error").as_deref(),
        Some("boom")
    );
    assert!(!row.get::<bool, _>("parked"));

    // Nine more failures park it.
    for attempt in 2..=MAX_ATTEMPTS {
        make_all_due(&w).await;
        let again = claim_kind(&w.store, "purge_mutation_results").await;
        assert_eq!(again.attempts, attempt);
        assert!(w.store.fail_job(&again, "boom").await.unwrap());
    }
    make_all_due(&w).await;
    while let Some(other) = w.store.claim_job(LEASE).await.unwrap() {
        assert_ne!(other.id, job.id, "a parked job is never claimed");
        w.store.finish_job(&other).await.unwrap();
    }

    // Owners and Admins see it; a member does not.
    let parked = w.store.parked_jobs(&w.ctx).await.unwrap();
    assert_eq!(parked.len(), 1);
    assert_eq!(parked[0].id, job.id);
    assert_eq!(parked[0].kind, "purge_mutation_results");
    assert_eq!(parked[0].attempts, MAX_ATTEMPTS);
    assert_eq!(parked[0].last_error.as_deref(), Some("boom"));
    let member = w.store.create_user(&w.ctx, "Mo").await.unwrap();
    let member = PermissionContext::new(w.ctx.org(), member);
    assert!(matches!(
        w.store.parked_jobs(&member).await,
        Err(StoreError::Forbidden { .. })
    ));
    assert!(matches!(
        w.store.retry_job(&member, job.id).await,
        Err(StoreError::Forbidden { .. })
    ));

    // Running it again starts it from its first attempt, and is audited.
    w.store.retry_job(&w.ctx, job.id).await.unwrap();
    assert!(w.store.parked_jobs(&w.ctx).await.unwrap().is_empty());
    let again = claim_kind(&w.store, "purge_mutation_results").await;
    assert_eq!(again.attempts, 1);
    assert!(
        w.audit_actions(w.ctx.org())
            .await
            .contains(&"job_retried".to_owned())
    );
    assert!(matches!(
        w.store.retry_job(&w.ctx, job.id).await,
        Err(StoreError::NoSuchJob(_))
    ));
}

#[tokio::test]
async fn a_job_whose_workers_keep_stopping_is_parked() {
    let w = world().await;
    let org = w.ctx.org();
    for _ in 0..MAX_ATTEMPTS {
        make_all_due(&w).await;
        let job = claim_kind(&w.store, "purge_mutation_results").await;
        assert_eq!(job.kind, JobKind::PurgeMutationResults);
        // The worker stops without finishing; nothing records it.
    }
    make_all_due(&w).await;
    while let Some(job) = w.store.claim_job(LEASE).await.unwrap() {
        assert!(
            !(job.org == Some(org) && job.kind == JobKind::PurgeMutationResults),
            "the abandoned job is parked, not claimed"
        );
        w.store.finish_job(&job).await.unwrap();
    }
    let parked = w.store.parked_jobs(&w.ctx).await.unwrap();
    assert_eq!(parked.len(), 1);
    assert!(
        parked[0]
            .last_error
            .as_deref()
            .unwrap()
            .contains("stopped before finishing")
    );
}

#[tokio::test]
async fn a_job_of_an_unknown_kind_is_left_for_a_server_that_knows_it() {
    let w = world().await;
    let pool = w.raw().await;
    let mut tx = worker_tx(&pool).await;
    sqlx::query("INSERT INTO jobs (id, org_id, kind, run_at) VALUES (uuidv7(), NULL, 'from_the_future', now() - interval '1 hour')")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    make_all_due(&w).await;
    while let Some(job) = w.store.claim_job(LEASE).await.unwrap() {
        w.store.finish_job(&job).await.unwrap();
    }
    let mut tx = worker_tx(&pool).await;
    let row = sqlx::query("SELECT attempts, last_error, run_at > now() AS later FROM jobs WHERE kind = 'from_the_future'")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(row.get::<i32, _>("attempts"), 1);
    assert!(
        row.get::<String, _>("last_error")
            .contains("unknown job kind")
    );
    assert!(row.get::<bool, _>("later"));
}

#[tokio::test]
async fn a_missing_event_partition_made_by_many_writers_at_once_is_made_once() {
    let w = world().await;
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(16)
        .connect(&w.url)
        .await
        .unwrap();
    // Each round is a day with no partition yet, which every writer asks for at once, as the
    // first writes of a new day do.
    for round in 0..20 {
        let mut asks = tokio::task::JoinSet::new();
        for _ in 0..16 {
            let pool = pool.clone();
            asks.spawn(async move {
                sqlx::query(
                    "SELECT coldline_ensure_event_partition((now() AT TIME ZONE 'UTC')::date + $1)",
                )
                .bind(100 + round)
                .execute(&pool)
                .await
            });
        }
        while let Some(asked) = asks.join_next().await {
            asked.unwrap().unwrap();
        }
    }
}

#[tokio::test]
async fn old_event_partitions_are_dropped_and_dropping_again_changes_nothing() {
    let w = world().await;
    let pool = w.raw().await;
    for days_ago in [40, 31, 30, 29] {
        sqlx::query(
            "SELECT coldline_ensure_event_partition((now() AT TIME ZONE 'UTC')::date - $1)",
        )
        .bind(days_ago)
        .execute(&pool)
        .await
        .unwrap();
    }
    let partitions = || async {
        let names: Vec<String> = sqlx::query_scalar(
            "SELECT c.relname::text FROM pg_inherits i JOIN pg_class c ON c.oid = i.inhrelid \
             WHERE i.inhparent = 'events'::regclass ORDER BY 1",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        names
    };
    let day = |days_ago: i64| {
        let d = OffsetDateTime::now_utc().date() - time::Duration::days(days_ago);
        format!(
            "events_{:04}{:02}{:02}",
            d.year(),
            u8::from(d.month()),
            d.day()
        )
    };
    let before = partitions().await;
    assert!(before.contains(&day(40)) && before.contains(&day(31)));

    make_all_due(&w).await;
    let job = claim_kind(&w.store, "drop_event_partitions").await;
    w.store.run_job(&job).await.unwrap();
    w.store.run_job(&job).await.unwrap();
    assert!(w.store.finish_job(&job).await.unwrap());

    let after = partitions().await;
    assert!(!after.contains(&day(40)));
    assert!(!after.contains(&day(31)));
    // The window: the last 30 days and today stay.
    for kept in [30, 29, 1, 0] {
        assert!(after.contains(&day(kept)), "{}", day(kept));
    }
}

#[tokio::test]
async fn old_mutation_results_are_removed_and_removing_again_changes_nothing() {
    let w = world().await;
    let org = w.ctx.org();
    let pool = w.raw().await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
        .bind(org.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    for age in ["8 days", "7 days 1 minute", "6 days", "1 minute"] {
        sqlx::query("INSERT INTO mutation_results (org_id, mutation_id, actor, at, result) VALUES ($1, uuidv7(), $2, now() - $3::interval, '{}')")
            .bind(org.as_uuid())
            .bind(w.ctx.actor().as_uuid())
            .bind(age)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();

    make_all_due(&w).await;
    let job = claim_kind(&w.store, "purge_mutation_results").await;
    assert_eq!(job.org, Some(org));
    w.store.run_job(&job).await.unwrap();
    w.store.run_job(&job).await.unwrap();
    assert_eq!(
        w.count_in(org, "SELECT count(*) AS n FROM mutation_results")
            .await,
        2
    );
}

#[tokio::test]
async fn a_lapsed_grant_is_removed_and_recorded_once() {
    let w = world().await;
    let org: OrgId = w.ctx.org();
    let bob = w.store.create_user(&w.ctx, "Bob").await.unwrap();
    let bob_ctx = PermissionContext::new(org, bob);
    let viewer: RoleName = "coldline.viewer".parse().unwrap();
    let expires = OffsetDateTime::now_utc() + time::Duration::milliseconds(1500);
    let grant = w
        .store
        .grant(&w.ctx, w.space, bob, &viewer, Some(expires), None)
        .await
        .unwrap();
    w.store.get(&bob_ctx, w.space).await.unwrap();

    // Queued for the moment it lapses, and not claimable before.
    while let Some(job) = w.store.claim_job(LEASE).await.unwrap() {
        assert_ne!(job.kind, JobKind::LapseGrant(grant.id));
        w.store.finish_job(&job).await.unwrap();
    }
    tokio::time::sleep(Duration::from_millis(1700)).await;
    let job = claim_kind(&w.store, "lapse_grant").await;
    assert_eq!(job.kind, JobKind::LapseGrant(grant.id));
    assert_eq!(job.org, Some(org));

    w.store.run_job(&job).await.unwrap();
    w.store.run_job(&job).await.unwrap();
    assert!(w.store.finish_job(&job).await.unwrap());

    assert!(
        w.store
            .grants_on(&w.ctx, w.space)
            .await
            .unwrap()
            .iter()
            .all(|g| g.id != grant.id)
    );
    assert!(matches!(
        w.store.get(&bob_ctx, w.space).await,
        Err(StoreError::NotFound(_))
    ));
    let actions = w.audit_actions(org).await;
    assert_eq!(actions.iter().filter(|a| *a == "grant_lapsed").count(), 1);
    // The lapse is an access-changing event for the space, with no actor.
    assert_eq!(
        w.count_in(
            org,
            "SELECT count(*) AS n FROM events WHERE kind = 'grant_lapsed' AND actor IS NULL AND access = 'subtree'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn a_grant_revoked_before_it_lapses_needs_nothing_more() {
    let w = world().await;
    let bob = w.store.create_user(&w.ctx, "Bob").await.unwrap();
    let viewer: RoleName = "coldline.viewer".parse().unwrap();
    let expires = OffsetDateTime::now_utc() + time::Duration::milliseconds(800);
    let grant = w
        .store
        .grant(&w.ctx, w.space, bob, &viewer, Some(expires), None)
        .await
        .unwrap();
    w.store.revoke(&w.ctx, grant.id).await.unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    let job = claim_kind(&w.store, "lapse_grant").await;
    w.store.run_job(&job).await.unwrap();
    assert!(w.store.finish_job(&job).await.unwrap());
    assert!(
        !w.audit_actions(w.ctx.org())
            .await
            .contains(&"grant_lapsed".to_owned())
    );
}

#[tokio::test]
async fn a_lapse_run_early_is_refused_and_tried_again() {
    let w = world().await;
    let bob = w.store.create_user(&w.ctx, "Bob").await.unwrap();
    let viewer: RoleName = "coldline.viewer".parse().unwrap();
    let expires = OffsetDateTime::now_utc() + time::Duration::hours(1);
    w.store
        .grant(&w.ctx, w.space, bob, &viewer, Some(expires), None)
        .await
        .unwrap();
    make_all_due(&w).await;
    let job = claim_kind(&w.store, "lapse_grant").await;
    assert!(matches!(
        w.store.run_job(&job).await,
        Err(StoreError::JobNotDue)
    ));
}
