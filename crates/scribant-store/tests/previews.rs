//! External link previews in the store (spec 8.1, 10.2, decision 0055), against a real
//! PostgreSQL: the org's policy, which only an Owner or Admin changes; previews kept for the
//! org and replaced; turning previews off forgets them; and another org sees none of them.

#![allow(clippy::unwrap_used, clippy::expect_used, reason = "integration tests")]

mod common;

use common::{CreateTestOrg as _, world};
use scribant_store::{MAX_PREVIEW_URL, PermissionContext, StoreError};
use serde_json::json;

#[tokio::test]
async fn previews_are_kept_for_the_org_until_the_policy_turns_them_off() {
    let w = world().await;
    assert!(
        w.store.external_previews(&w.ctx).await.unwrap(),
        "on by default"
    );

    let url = "https://example.com/post";
    assert_eq!(w.store.cached_preview(&w.ctx, url).await.unwrap(), None);
    let preview = json!({ "title": "A post" });
    w.store
        .keep_preview(&w.ctx, url, Some(&preview), Some(&[1, 2, 3]))
        .await
        .unwrap();
    let kept = w.store.cached_preview(&w.ctx, url).await.unwrap().unwrap();
    assert_eq!(kept.preview, Some(preview));
    assert_eq!(kept.image, Some(vec![1, 2, 3]));

    // Fetched again with nothing to show, it replaces what was kept.
    w.store.keep_preview(&w.ctx, url, None, None).await.unwrap();
    let kept = w.store.cached_preview(&w.ctx, url).await.unwrap().unwrap();
    assert_eq!((kept.preview, kept.image), (None, None));
    assert!(kept.fetched_at <= time::OffsetDateTime::now_utc());

    let long = format!("https://example.com/{}", "a".repeat(MAX_PREVIEW_URL));
    assert!(matches!(
        w.store.keep_preview(&w.ctx, &long, None, None).await,
        Err(StoreError::PreviewRefused(_))
    ));

    // Another org sees nothing of this one's.
    let other = w
        .store
        .create_test_org("other.example", "Other", "Oz")
        .await
        .unwrap();
    let oz = PermissionContext::new(other.org, other.owner);
    assert_eq!(w.store.cached_preview(&oz, url).await.unwrap(), None);

    // A member may not change the policy; the Owner may, which forgets what was kept.
    let ben = w.store.create_user(&w.ctx, "Ben").await.unwrap();
    assert!(matches!(
        w.store.set_external_previews(&w.ctx_as(ben), false).await,
        Err(StoreError::Forbidden { .. })
    ));
    w.store.set_external_previews(&w.ctx, false).await.unwrap();
    assert!(!w.store.external_previews(&w.ctx).await.unwrap());
    assert_eq!(w.store.cached_preview(&w.ctx, url).await.unwrap(), None);
    assert!(
        w.store.external_previews(&oz).await.unwrap(),
        "only this org's"
    );
}
