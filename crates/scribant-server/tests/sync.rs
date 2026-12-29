//! Phase 0 step 5 is done when a test client signs in and syncs over a WebSocket (plan, step
//! 5). Both ways of running TLS are tested (decision 0010).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    reason = "integration tests"
)]

mod common;

use common::{Mode, World, objects, sync, until, world};
use scribant_model::{MutationId, ObjectId};

async fn signs_in_and_syncs(w: World) {
    let connection = w.connect().await;
    let session = connection.sign_in(&w).await;
    let (_handle, log) = sync(&session, 0, w.space).await;
    until(&log, "the snapshot", |l| {
        l.caught_up.is_some() && !l.directories.is_empty() && !l.resyncs.is_empty()
    })
    .await;
    {
        let log = log.borrow();
        // The directory comes first, and names everyone in the org.
        assert_eq!(log.directories[0].1, ["Ada", "Ben"]);
        assert_eq!(log.resyncs[0].1, [w.space]);
    }

    // Ben creates a box through the protocol; the event comes back over his subscription.
    let objects = objects(&session).await;
    let id = ObjectId::generate();
    let mut request = objects.mutate_request();
    {
        let mut m = request.get().init_batch(1).get(0);
        m.set_id(MutationId::generate().as_uuid().as_bytes());
        let mut c = m.init_create();
        c.set_id(id.as_uuid().as_bytes());
        c.set_type("test.box");
        c.set_parent(w.space.as_uuid().as_bytes());
        c.set_body(r#"{"name":"Plans"}"#);
        c.set_inherits(true);
    }
    let response = request.send().promise.await.unwrap();
    let results = response.get().unwrap().get_results().unwrap();
    let scribant_proto::scribant_capnp::mutation_result::Which::Committed(committed) =
        results.get(0).which().unwrap()
    else {
        panic!("not committed");
    };
    let seq = committed.unwrap().get_seq();
    assert!(seq > 0);
    until(&log, "the create event", |l| l.up_to >= seq).await;
    assert!(
        log.borrow()
            .events
            .iter()
            .any(|(s, kind, o, v)| *s == seq && kind == "create" && *o == id && *v == 1)
    );

    // And reads it back.
    let mut get = objects.get_request();
    get.get().set_id(id.as_uuid().as_bytes());
    let got = get.send().promise.await.unwrap();
    let object = scribant_proto::convert::read_object(
        connection.org,
        got.get().unwrap().get_object().unwrap(),
    )
    .unwrap();
    assert_eq!(object.body["name"], "Plans");
    assert_eq!(object.created_by, w.ben.actor());
}

#[tokio::test]
async fn signs_in_and_syncs_over_tls() {
    let w = world(Mode::Tls).await;
    tokio::task::LocalSet::new()
        .run_until(signs_in_and_syncs(w))
        .await;
}

#[tokio::test]
async fn signs_in_and_syncs_behind_a_proxy() {
    let w = world(Mode::Proxy).await;
    tokio::task::LocalSet::new()
        .run_until(signs_in_and_syncs(w))
        .await;
}
