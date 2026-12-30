//! Upgrading the server from the console, in the store (spec 6.9, decision 0200), against a real
//! PostgreSQL: an Owner alone asks, and only while the helper runs; one upgrade at a time; what
//! the helper records is seen, and audited once it has ended. And a version runs on a database
//! that a newer one has added to, but not on one it is too old for.

#![allow(clippy::unwrap_used, clippy::expect_used, reason = "integration tests")]

mod common;

use common::{World, fresh_database, world};
use scribant_authz::OrgRole;
use scribant_store::{
    PermissionContext, Store, StoreError, UpgradeOutcome, UpgradeProgress, UpgradeStep,
};
use sqlx::{Connection as _, PgConnection};
use time::macros::datetime;

fn began() -> UpgradeProgress {
    UpgradeProgress {
        started_at: datetime!(2026-12-30 14:10 UTC),
        step: UpgradeStep::Backup,
        backup: None,
        backup_at: None,
        away_from: None,
        finished_at: None,
        outcome: None,
        error: None,
    }
}

async fn admin(w: &World) -> PermissionContext {
    let user = w.store.create_user(&w.ctx, "Ben").await.unwrap();
    w.store
        .assign_org_role(&w.ctx, user, OrgRole::Admin)
        .await
        .unwrap();
    w.ctx_as(user)
}

#[tokio::test]
async fn an_owner_asks_and_sees_how_it_went() {
    let w = world().await;
    // Without the helper there is nobody to ask.
    let status = w.store.upgrade_status(&w.ctx).await.unwrap();
    assert!(!status.helper && status.last.is_none());
    assert!(matches!(
        w.store.ask_for_upgrade(&w.ctx, "0.6.1", "0.7.0").await,
        Err(StoreError::SettingRefused(_))
    ));

    assert_eq!(w.store.upgrade_helper_looks().await.unwrap(), None);
    // An Admin sees it, and may not ask; a member does neither.
    let ben = admin(&w).await;
    assert!(w.store.upgrade_status(&ben).await.unwrap().helper);
    assert!(matches!(
        w.store.ask_for_upgrade(&ben, "0.6.1", "0.7.0").await,
        Err(StoreError::Forbidden { .. })
    ));
    let cy = w.ctx_as(w.store.create_user(&w.ctx, "Cy").await.unwrap());
    assert!(matches!(
        w.store.upgrade_status(&cy).await,
        Err(StoreError::Forbidden { .. })
    ));

    w.store
        .ask_for_upgrade(&w.ctx, "0.6.1", "0.7.0")
        .await
        .unwrap();
    // One at a time.
    assert!(matches!(
        w.store.ask_for_upgrade(&w.ctx, "0.6.1", "0.7.0").await,
        Err(StoreError::SettingRefused(_))
    ));
    let asked = w.store.upgrade_helper_looks().await.unwrap().unwrap();
    assert_eq!(asked.version, "0.7.0");
    assert!(!asked.started);

    assert!(w.store.upgrade_went(asked.id, &began()).await.unwrap());
    assert!(
        w.store
            .upgrade_helper_looks()
            .await
            .unwrap()
            .unwrap()
            .started
    );
    let last = w.store.upgrade_status(&ben).await.unwrap().last.unwrap();
    assert_eq!(last.asked_by, Some(w.ctx.actor()));
    assert_eq!(
        (last.from.as_str(), last.version.as_str()),
        ("0.6.1", "0.7.0")
    );
    assert_eq!(last.progress, Some(began()));

    let ended = UpgradeProgress {
        step: UpgradeStep::Back,
        away_from: Some(datetime!(2026-12-30 14:12 UTC)),
        finished_at: Some(datetime!(2026-12-30 14:18 UTC)),
        outcome: Some(UpgradeOutcome::Undone),
        error: Some("x".repeat(5000)),
        ..began()
    };
    assert!(w.store.upgrade_went(asked.id, &ended).await.unwrap());
    let last = w.store.upgrade_status(&w.ctx).await.unwrap().last.unwrap();
    let progress = last.progress.unwrap();
    assert_eq!(progress.outcome, Some(UpgradeOutcome::Undone));
    assert_eq!(progress.error.unwrap().len(), 1000);
    // Said again, as a helper that restarted does, it changes nothing.
    assert!(!w.store.upgrade_went(asked.id, &began()).await.unwrap());
    assert_eq!(w.store.upgrade_helper_looks().await.unwrap(), None);
    let actions = w.audit_actions(w.ctx.org()).await;
    let count = |action: &str| actions.iter().filter(|a| *a == action).count();
    assert_eq!((count("upgrade_asked"), count("upgrade_ended")), (1, 1));

    // And it may be asked for again.
    w.store
        .ask_for_upgrade(&w.ctx, "0.6.1", "0.7.0")
        .await
        .unwrap();
}

#[tokio::test]
async fn a_version_runs_on_a_newer_database_until_it_is_too_old_for_it() {
    let (url, admin_url) = fresh_database().await;
    drop(Store::connect(&url).await.unwrap());
    let mut admin = PgConnection::connect(&admin_url).await.unwrap();
    // A later release's migration, which this build does not know.
    sqlx::raw_sql(
        "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) \
         VALUES (29990101000001, 'later', true, '\\x00', 0)",
    )
    .execute(&mut admin)
    .await
    .unwrap();
    drop(Store::connect(&url).await.unwrap());
    // One that took away something this version uses.
    sqlx::raw_sql("UPDATE schema_floor SET release = '99.0.0'")
        .execute(&mut admin)
        .await
        .unwrap();
    let refused = Store::connect(&url).await.unwrap_err();
    assert!(
        matches!(&refused, StoreError::DatabaseTooNew(v) if v == "99.0.0"),
        "{refused}"
    );
}
