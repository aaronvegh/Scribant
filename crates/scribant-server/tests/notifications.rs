//! A notification fetched over a real server (spec 5.10, decision 0033), as a device woken by
//! a content-free push fetches it: the holder gets it with its object; anyone else, an id that
//! is not one, or a malformed id, gets nothing.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use common::{Mode, world};
use scribant_model::{Namespace, builtin};
use scribant_proto::scribant_capnp::{notifications, session};
use tokio::task::LocalSet;

async fn notifications_of(session: &session::Client) -> notifications::Client {
    session
        .notifications_request()
        .send()
        .promise
        .await
        .unwrap()
        .get()
        .unwrap()
        .get_notifications()
        .unwrap()
}

#[tokio::test]
async fn a_notification_is_fetched_only_by_its_holder() {
    let w = world(Mode::Proxy).await;
    let app: Namespace = "builds".parse().unwrap();
    w.store
        .notify_for_app(
            &w.ada,
            &app,
            w.space,
            &[w.ben.actor()],
            "Build failed",
            Some("main"),
        )
        .await
        .unwrap();
    let held = w
        .store
        .annotations(&w.ben, w.space)
        .await
        .unwrap()
        .into_iter()
        .find(|a| a.kind == builtin::notification() && a.value["trigger"] == "app")
        .unwrap();
    // One of Ada's, to try to fetch as Ben.
    w.store
        .notify_for_app(&w.ben, &app, w.space, &[w.ada.actor()], "Review", None)
        .await
        .unwrap();
    let adas = w
        .store
        .annotations(&w.ada, w.space)
        .await
        .unwrap()
        .into_iter()
        .find(|a| a.kind == builtin::notification() && a.value["trigger"] == "app")
        .unwrap();

    LocalSet::new()
        .run_until(async {
            let c = w.connect().await;
            let ben = c.sign_in(&w).await;
            let notifications = notifications_of(&ben).await;

            let mut fetch = notifications.fetch_request();
            fetch.get().set_id(held.id.as_uuid().as_bytes());
            let reply = fetch.send().promise.await.unwrap();
            let reply = reply.get().unwrap();
            let got = scribant_proto::convert::read_annotation(reply.get_notification().unwrap())
                .unwrap();
            assert_eq!(got, held);
            assert_eq!(got.value["title"], "Build failed");
            let object = reply.get_object().unwrap();
            assert_eq!(object.get_id().unwrap(), w.space.as_uuid().as_bytes());
            // Who caused it, by name, and how many Ben has unread, for a phone's alert and
            // badge (decision 0144).
            assert_eq!(reply.get_actor_name().unwrap().to_str().unwrap(), "Ada");
            let unread = w.store.notification(&w.ben, held.id).await.unwrap().unread;
            assert!(unread >= 1);
            assert_eq!(reply.get_unread(), unread);

            for id in [&adas.id.as_uuid().as_bytes()[..], &[7; 16][..], &[7; 3][..]] {
                let mut fetch = notifications.fetch_request();
                fetch.get().set_id(id);
                assert!(fetch.send().promise.await.is_err(), "{id:?}");
            }
        })
        .await;
}
