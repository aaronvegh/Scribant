//! The server's job workers run queued jobs without being asked (spec 6.4, decision 0026).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    missing_docs,
    reason = "tests"
)]

mod common;

use std::time::Duration;

use common::{Mode, world, world_with};
use scribant_model::RoleName;
use time::OffsetDateTime;

/// Grants Ben's colleague a viewer role that lapses in a second, and returns its id.
async fn short_grant(w: &common::World) -> scribant_model::GrantId {
    let colleague = w.store.create_user(&w.ada, "Cy").await.unwrap();
    let viewer: RoleName = "coldline.viewer".parse().unwrap();
    let expires = OffsetDateTime::now_utc() + time::Duration::seconds(1);
    w.store
        .grant(&w.ada, w.space, colleague, &viewer, Some(expires), None)
        .await
        .unwrap()
        .id
}

async fn grant_exists(w: &common::World, grant: scribant_model::GrantId) -> bool {
    w.store
        .grants_on(&w.ada, w.space)
        .await
        .unwrap()
        .iter()
        .any(|g| g.id == grant)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_server_removes_a_grant_soon_after_it_lapses() {
    let w = world(Mode::Proxy).await;
    let grant = short_grant(&w).await;
    // The worker sleeps until the lapse falls due, then removes it.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while grant_exists(&w, grant).await {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the grant was not removed"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_with_no_job_workers_runs_no_jobs() {
    let w = world_with(Mode::Proxy, |config| config.job_workers = 0).await;
    let grant = short_grant(&w).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(grant_exists(&w, grant).await);
    // Any other worker can take the job over.
    let job = loop {
        let job = w
            .store
            .claim_job(Duration::from_mins(1))
            .await
            .unwrap()
            .expect("the lapse is due");
        if job.kind.name() == "lapse_grant" {
            break job;
        }
        w.store.finish_job(&job).await.unwrap();
    };
    w.store.run_job(&job).await.unwrap();
    assert!(w.store.finish_job(&job).await.unwrap());
    assert!(!grant_exists(&w, grant).await);
}
