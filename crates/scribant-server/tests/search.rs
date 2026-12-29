//! Search over a real server (spec 4.15, decision 0035): the server keeps the index up to date
//! in the background, a member finds only what they can view, objects come without their
//! bodies, and malformed or oversized requests are refused.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::time::Duration;

use common::{Mode, world};
use scribant_proto::scribant_capnp::{search_request, session};
use scribant_store::NewObject;
use serde_json::json;
use tokio::task::LocalSet;

/// The titles found for `text`, or the error.
async fn search(
    session: &session::Client,
    fill: impl FnOnce(search_request::Builder<'_>),
) -> Result<Vec<(String, bool, usize)>, capnp::Error> {
    let mut request = session.search_request();
    fill(request.get().init_request());
    let reply = request.send().promise.await?;
    let reply = reply.get()?;
    assert!(!reply.get_more());
    reply
        .get_hits()?
        .iter()
        .map(|hit| {
            let object = hit.get_object()?;
            Ok((
                hit.get_title()?.to_string()?,
                object.get_body_omitted(),
                hit.get_snippet()?.len() as usize,
            ))
        })
        .collect()
}

#[tokio::test]
async fn members_find_only_what_they_can_view() {
    let w = world(Mode::Proxy).await;
    let root = w.store.get(&w.ada, w.space).await.unwrap().parent.unwrap();
    let mut spaces = Vec::new();
    for name in ["Quarterly review", "Quarterly salaries"] {
        let space = w
            .store
            .create(&w.ada, {
                // Restricted, so only the test's own grants reach it: an open space
                // would also give All Members Contributor (decision 0061).
                let mut new = NewObject::new(
                    "coldline.space".parse().unwrap(),
                    root,
                    json!({ "name": name }),
                );
                new.inherits = false;
                new
            })
            .await
            .unwrap();
        spaces.push(space.id);
    }
    w.store
        .grant(
            &w.ada,
            spaces[0],
            w.ben.actor(),
            &"coldline.viewer".parse().unwrap(),
            None,
            None,
        )
        .await
        .unwrap();

    LocalSet::new()
        .run_until(async {
            let c = w.connect().await;
            let ben = c.sign_in(&w).await;
            let quarterly = |mut r: search_request::Builder<'_>| {
                r.set_text("quarter");
                r.set_limit(10);
            };
            // The server's indexer catches up in the background.
            let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
            loop {
                let found = search(&ben, quarterly).await.unwrap();
                if !found.is_empty() {
                    assert_eq!(found, [("Quarterly review".to_owned(), true, 0)]);
                    break;
                }
                assert!(tokio::time::Instant::now() < deadline, "never indexed");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }

            // Malformed, oversized, and out-of-range requests are refused.
            assert!(
                search(&ben, |mut r| {
                    r.set_limit(10);
                    r.set_within(&[7; 3]);
                })
                .await
                .is_err()
            );
            assert!(search(&ben, |mut r| r.set_limit(0)).await.is_err());
            assert!(search(&ben, |mut r| r.set_limit(51)).await.is_err());
            assert!(
                search(&ben, |mut r| {
                    r.set_limit(10);
                    r.set_text("word ".repeat(40));
                })
                .await
                .is_err()
            );
            assert!(
                search(&ben, |mut r| {
                    r.set_limit(10);
                    let mut types = r.init_types(33);
                    for i in 0..33 {
                        types.set(i, "coldline.space");
                    }
                })
                .await
                .is_err()
            );
            assert!(
                search(&ben, |mut r| {
                    r.set_limit(10);
                    r.init_types(1).set(0, "not a type");
                })
                .await
                .is_err()
            );
            assert!(
                search(&ben, |mut r| {
                    r.set_limit(10);
                    r.set_modified_from(i64::MAX);
                })
                .await
                .is_err()
            );
        })
        .await;
}
