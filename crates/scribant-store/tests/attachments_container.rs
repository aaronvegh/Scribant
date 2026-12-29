//! The org's Attachments container (spec 4.5, decision 0076), against a real PostgreSQL: one
//! per org, seen by every member, holding nothing but files, with no grants. That a body's files
//! are attached to it is tested with real uploads, in `scribant-files`' service tests.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use common::world;
use scribant_authz::{Action, CoreVerb};
use scribant_store::NewObject;
use serde_json::json;

#[tokio::test]
async fn the_attachments_container_is_the_orgs_and_nobody_grants_on_it() {
    let w = world().await;
    let bob = w.ctx_as(w.store.create_user(&w.ctx, "Bob").await.unwrap());
    let made = w.store.attachments_container(&w.ctx).await.unwrap();
    let again = w.store.attachments_container(&bob).await.unwrap();
    assert_eq!(made.id, again.id, "one per org");
    assert_eq!(made.type_ref.name.as_str(), "coldline.attachments");
    assert_eq!(made.parent, Some(w.root), "beside the spaces, in the root");
    assert!(
        w.store
            .can(&bob, made.id, &Action::Core(CoreVerb::View))
            .await
            .unwrap(),
        "every member sees the container"
    );
    assert!(
        !w.store
            .can(&w.ctx, made.id, &Action::Core(CoreVerb::Share))
            .await
            .unwrap(),
        "not even the org's owner may share it"
    );
    // Nothing but a file is made in it, and a file only by an upload.
    assert!(
        w.store
            .create(
                &w.ctx,
                NewObject::new(
                    "test.note".parse().unwrap(),
                    made.id,
                    json!({ "text": "x" })
                )
            )
            .await
            .is_err()
    );
}
