//! Plugins' settings, and group membership as the SDK's directory reads it (spec 7.3,
//! decision 0029).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use common::world;
use scribant_model::Namespace;
use scribant_store::{MAX_SETTINGS_BYTES, StoreError, StoredSetting};
use serde_json::json;

#[tokio::test]
async fn settings_are_per_plugin_limited_and_audited_by_key() {
    let w = world().await;
    let desk: Namespace = "acme.helpdesk".parse().unwrap();
    let other: Namespace = "acme.other".parse().unwrap();
    let bob = w.store.create_user(&w.ctx, "Bob").await.unwrap();
    let bob = w.ctx_as(bob);

    assert_eq!(w.store.setting(&w.ctx, &desk, "queue").await.unwrap(), None);
    let queue = StoredSetting::Plain(json!({ "id": "q1" }));
    w.store
        .set_setting(&w.ctx, &desk, "queue", &queue)
        .await
        .unwrap();
    let token = StoredSetting::Sealed(vec![1, 2, 3]);
    w.store
        .set_setting(&bob, &desk, "token", &token)
        .await
        .unwrap();
    // Any active member reads them; another plugin's are its own.
    assert_eq!(
        w.store.setting(&bob, &desk, "queue").await.unwrap(),
        Some(queue)
    );
    assert_eq!(
        w.store.setting(&w.ctx, &desk, "token").await.unwrap(),
        Some(token)
    );
    assert_eq!(
        w.store.setting(&w.ctx, &other, "queue").await.unwrap(),
        None
    );
    assert_eq!(
        w.store.setting_keys(&w.ctx, &desk).await.unwrap(),
        vec![("queue".to_owned(), false), ("token".to_owned(), true)]
    );
    // Replaced, then removed.
    let replaced = StoredSetting::Plain(json!(7));
    w.store
        .set_setting(&w.ctx, &desk, "queue", &replaced)
        .await
        .unwrap();
    assert_eq!(
        w.store.setting(&w.ctx, &desk, "queue").await.unwrap(),
        Some(replaced)
    );
    assert!(
        w.store
            .delete_setting(&w.ctx, &desk, "queue")
            .await
            .unwrap()
    );
    assert!(
        !w.store
            .delete_setting(&w.ctx, &desk, "queue")
            .await
            .unwrap()
    );

    // Keys are checked, and a plugin's settings are capped.
    for key in ["", "a\nb", &"k".repeat(129)] {
        assert!(matches!(
            w.store
                .set_setting(&w.ctx, &desk, key, &StoredSetting::Plain(json!(1)))
                .await,
            Err(StoreError::SettingRefused(_))
        ));
    }
    let half = StoredSetting::Plain(json!("x".repeat(MAX_SETTINGS_BYTES / 2)));
    w.store
        .set_setting(&w.ctx, &desk, "a", &half)
        .await
        .unwrap();
    assert!(matches!(
        w.store.set_setting(&w.ctx, &desk, "b", &half).await,
        Err(StoreError::SettingRefused(_))
    ));
    // Replacing a value counts the new one, not both.
    w.store
        .set_setting(&w.ctx, &desk, "a", &half)
        .await
        .unwrap();
    // Another plugin has its own allowance.
    w.store
        .set_setting(&w.ctx, &other, "b", &half)
        .await
        .unwrap();

    // Audited by key, never by value.
    let actions = w.audit_actions(w.ctx.org()).await;
    assert_eq!(
        actions
            .iter()
            .filter(|a| *a == "plugin_setting_set")
            .count(),
        6
    );
    assert_eq!(
        actions
            .iter()
            .filter(|a| *a == "plugin_setting_deleted")
            .count(),
        1
    );
    let mut admin = <sqlx::PgConnection as sqlx::Connection>::connect(&w.admin_url)
        .await
        .unwrap();
    let leaked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit.log WHERE action LIKE 'plugin_setting%' AND details::text LIKE '%q1%'",
    )
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(leaked, 0);

    // A disabled member may not.
    w.store
        .set_user_active(&w.ctx, bob.actor(), false)
        .await
        .unwrap();
    assert!(w.store.setting(&bob, &desk, "token").await.is_err());
}

#[tokio::test]
async fn group_membership_is_direct_or_nested() {
    let w = world().await;
    let bob = w.store.create_user(&w.ctx, "Bob").await.unwrap();
    let cy = w.store.create_user(&w.ctx, "Cy").await.unwrap();
    let team = w.store.create_group(&w.ctx, "Team").await.unwrap();
    let org = w.store.create_group(&w.ctx, "Everyone").await.unwrap();
    w.store.add_to_group(&w.ctx, team, bob).await.unwrap();
    w.store.add_to_group(&w.ctx, org, team).await.unwrap();
    let as_cy = w.ctx_as(cy);
    let mut direct = vec![team];
    direct.sort();
    assert_eq!(w.store.group_members(&as_cy, org).await.unwrap(), direct);
    assert!(w.store.is_member(&as_cy, bob, team).await.unwrap());
    assert!(w.store.is_member(&as_cy, bob, org).await.unwrap());
    assert!(w.store.is_member(&as_cy, team, org).await.unwrap());
    assert!(!w.store.is_member(&as_cy, cy, org).await.unwrap());
    assert!(!w.store.is_member(&as_cy, org, org).await.unwrap());
    assert!(matches!(
        w.store.is_member(&as_cy, bob, cy).await,
        Err(StoreError::UnknownPrincipal(_))
    ));
}
