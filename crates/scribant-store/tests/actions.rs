//! App actions' kept results (spec 5.7, decision 0053), against a real PostgreSQL: an id is
//! claimed while its action runs, its result kept for sends again, a failure let go so it may
//! run again, and another person's id refused.

#![allow(clippy::unwrap_used, clippy::expect_used, reason = "integration tests")]

mod common;

use common::world;
use scribant_model::MutationId;
use scribant_store::{ActionClaim, StoreError};
use serde_json::json;
use sqlx::{Connection as _, PgConnection};

#[tokio::test]
async fn an_action_id_is_claimed_then_kept() {
    let w = world().await;
    let bob = w.store.create_user(&w.ctx, "Bob").await.unwrap();
    let bob = w.ctx_as(bob);
    let id = MutationId::generate();

    // The first send claims it; one while it runs is told so.
    assert_eq!(
        w.store.claim_action(&w.ctx, id).await.unwrap(),
        ActionClaim::Claimed
    );
    assert_eq!(
        w.store.claim_action(&w.ctx, id).await.unwrap(),
        ActionClaim::Running
    );
    // Someone else's id is refused, running or done.
    assert!(matches!(
        w.store.claim_action(&bob, id).await,
        Err(StoreError::ActionIdUsed)
    ));

    // A failure lets it go, so it may run again.
    w.store.finish_action(&w.ctx, id, None).await.unwrap();
    assert_eq!(
        w.store.claim_action(&w.ctx, id).await.unwrap(),
        ActionClaim::Claimed
    );

    // A result is kept and given back; Bob cannot finish it for Ada.
    let result = json!({ "ok": { "refresh": true } });
    w.store
        .finish_action(&bob, id, Some(&json!({ "ok": null })))
        .await
        .unwrap();
    w.store
        .finish_action(&w.ctx, id, Some(&result))
        .await
        .unwrap();
    assert_eq!(
        w.store.claim_action(&w.ctx, id).await.unwrap(),
        ActionClaim::Done(result)
    );
    assert!(matches!(
        w.store.claim_action(&bob, id).await,
        Err(StoreError::ActionIdUsed)
    ));
}

#[tokio::test]
async fn a_claim_left_by_a_stopped_server_lapses() {
    let w = world().await;
    let id = MutationId::generate();
    assert_eq!(
        w.store.claim_action(&w.ctx, id).await.unwrap(),
        ActionClaim::Claimed
    );
    // The server stopped while it ran: the claim is older than its time.
    let mut admin = PgConnection::connect(&w.admin_url).await.unwrap();
    sqlx::query(
        "UPDATE action_results SET at = now() - interval '10 minutes' WHERE action_id = $1",
    )
    .bind(id.as_uuid())
    .execute(&mut admin)
    .await
    .unwrap();
    assert_eq!(
        w.store.claim_action(&w.ctx, id).await.unwrap(),
        ActionClaim::Claimed
    );
    assert_eq!(
        w.store.claim_action(&w.ctx, id).await.unwrap(),
        ActionClaim::Running
    );
}

#[tokio::test]
async fn a_row_referring_to_the_org_does_not_hold_up_its_writes() {
    let w = world().await;
    // Another transaction refers to the org, as a claim's foreign key does, and stays open.
    let mut admin = PgConnection::connect(&w.admin_url).await.unwrap();
    sqlx::raw_sql("BEGIN").execute(&mut admin).await.unwrap();
    sqlx::query("SELECT 1 FROM orgs WHERE id = $1 FOR KEY SHARE")
        .bind(w.ctx.org().as_uuid())
        .execute(&mut admin)
        .await
        .unwrap();
    // A write still takes the org's lock at once.
    let written = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        w.store.create_user(&w.ctx, "Bob"),
    )
    .await;
    assert!(
        written.is_ok(),
        "the write waited on a row referring to the org"
    );
    written.unwrap().unwrap();
    sqlx::raw_sql("ROLLBACK").execute(&mut admin).await.unwrap();
}
