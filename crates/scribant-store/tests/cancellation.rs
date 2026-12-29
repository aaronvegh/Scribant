//! A store call dropped part-way, as a request is when its client goes away, against a real
//! PostgreSQL: it must never leave a pooled connection inside a transaction. Whatever later ran
//! on that connection outside a transaction would never be committed, and a `pg_notify` among
//! it never delivered.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    missing_docs,
    reason = "tests"
)]

mod common;

use std::time::Duration;

use common::world;
use sqlx::{Connection as _, PgConnection};

/// How many of the store's connections are inside a transaction with nothing running.
async fn left_in_a_transaction(admin_url: &str) -> i64 {
    let mut admin = PgConnection::connect(admin_url).await.unwrap();
    sqlx::query_scalar(
        "SELECT count(*) FROM pg_stat_activity \
         WHERE datname = current_database() AND pid <> pg_backend_pid() \
         AND state = 'idle in transaction'",
    )
    .fetch_one(&mut admin)
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_dropped_call_leaves_no_transaction_open() {
    let w = world().await;
    // Calls dropped after delays up to a couple of milliseconds: some before `BEGIN` is sent,
    // some while its answer is on the way, some later. A connection left in a transaction
    // looks fine until a later `BEGIN` on it closes the transaction by accident, so each round
    // makes at most one call per pooled connection and is checked before the next.
    for round in 0..400_u64 {
        let calls: Vec<_> = (0..16_u64)
            .map(|i| {
                let store = w.store.clone();
                let ctx = w.ctx.clone();
                tokio::spawn(async move {
                    let wait = Duration::from_micros((round * 7 + i * 113) % 2_000);
                    let _ = tokio::time::timeout(wait, store.directory(&ctx)).await;
                })
            })
            .collect();
        for call in calls {
            call.await.unwrap();
        }
        // Dropped transactions roll back as the pool takes each connection back.
        let mut open = 0;
        for _ in 0..20 {
            open = left_in_a_transaction(&w.admin_url).await;
            if open == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(
            open, 0,
            "round {round}: connections left inside a transaction"
        );
    }
    w.store.directory(&w.ctx).await.unwrap();
}
