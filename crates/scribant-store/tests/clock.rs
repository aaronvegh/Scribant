//! The server's clock (decision 0071), against a real PostgreSQL: the store writes and compares
//! at its clock's time, never the database's.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    missing_docs,
    reason = "tests"
)]

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{CreateTestOrg, fresh_database};
use scribant_model::{Clock as _, SetClock};
use scribant_store::{NewObject, PermissionContext, Store};
use serde_json::json;
use sqlx::{Connection as _, PgConnection};
use time::macros::datetime;
use time::{Duration as Span, OffsetDateTime};

const LEASE: Duration = Duration::from_mins(1);

/// When each of `object`'s events happened, oldest first, read as a superuser.
async fn event_times(admin_url: &str, object: uuid::Uuid) -> Vec<OffsetDateTime> {
    let mut admin = PgConnection::connect(admin_url).await.unwrap();
    sqlx::query_scalar("SELECT at FROM events WHERE object_id = $1 ORDER BY seq")
        .bind(object)
        .fetch_all(&mut admin)
        .await
        .unwrap()
}

#[tokio::test]
async fn writes_take_the_clocks_time() {
    let (url, admin_url) = fresh_database().await;
    let start = datetime!(2026-08-03 09:00 UTC);
    let clock = Arc::new(SetClock::new(start));
    let store = Store::connect(&url)
        .await
        .unwrap()
        .with_clock(Arc::clone(&clock) as Arc<dyn scribant_model::Clock>);
    let org = store
        .create_test_org("clock.example", "Acme", "Ada")
        .await
        .unwrap();
    let ctx = PermissionContext::new(org.org, org.owner);

    let space = store
        .create(
            &ctx,
            NewObject::new(
                "coldline.space".parse().unwrap(),
                org.root.id,
                json!({ "name": "Engineering" }),
            ),
        )
        .await
        .unwrap();
    assert_eq!(space.created_at, start);
    assert_eq!(space.modified_at, start);

    clock.advance(Span::days(3));
    let renamed = store
        .update(&ctx, space.id, space.version, json!({ "name": "Platform" }))
        .await
        .unwrap();
    assert_eq!(renamed.created_at, start);
    assert_eq!(renamed.modified_at, start + Span::days(3));
    // Making the space records more than one event; renaming it, one.
    let times = event_times(&admin_url, space.id.as_uuid()).await;
    let (renaming, making) = times.split_last().unwrap();
    assert!(!making.is_empty() && making.iter().all(|at| *at == start));
    assert_eq!(*renaming, start + Span::days(3));
}

#[tokio::test]
async fn a_job_is_claimed_only_once_the_clock_passes_its_time() {
    let (url, _) = fresh_database().await;
    // The migrations queued the instance's first job at the database's own time, today; the
    // clock starts months before it.
    let clock = Arc::new(SetClock::new(datetime!(2026-08-03 09:00 UTC)));
    let store = Store::connect(&url)
        .await
        .unwrap()
        .with_clock(Arc::clone(&clock) as Arc<dyn scribant_model::Clock>);
    assert!(store.claim_job(LEASE).await.unwrap().is_none());
    let due = store.next_job_due().await.unwrap().unwrap();
    assert!(due > clock.now());

    clock.set(due - Span::seconds(1));
    assert!(store.claim_job(LEASE).await.unwrap().is_none());
    clock.set(due);
    let job = store.claim_job(LEASE).await.unwrap().unwrap();
    assert_eq!(job.kind.name(), "drop_event_partitions");
}

#[tokio::test]
async fn sql_outside_the_stores_transactions_cannot_read_the_clock() {
    let (url, _) = fresh_database().await;
    let _store = Store::connect(&url).await.unwrap();
    let mut conn = PgConnection::connect(&url).await.unwrap();
    let read: Result<OffsetDateTime, _> = sqlx::query_scalar("SELECT coldline_now()")
        .fetch_one(&mut conn)
        .await;
    assert!(read.is_err());
}
