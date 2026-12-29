//! Sync windows in the subscriber (spec 5.6, decision 0054): gaining a windowed container
//! fetches only its newest children, and anything the client may have read back past the
//! window is still reported lost when access goes.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use common::{Client, world};
use scribant_events::Delivery;
use scribant_model::ObjectId;
use scribant_store::{NewObject, Scope};
use serde_json::json;

#[tokio::test]
async fn gaining_a_room_fetches_its_window_and_losing_it_reports_every_note() {
    let w = world().await;
    let mut room = NewObject::new(
        "test.room".parse().unwrap(),
        w.space,
        json!({ "name": "private" }),
    );
    room.inherits = false;
    let room = w.store.create(&w.ada, room).await.unwrap();
    let mut notes: Vec<ObjectId> = Vec::new();
    for text in ["one", "two", "three"] {
        notes.push(w.new_note(&w.ada, room.id, text).await.id);
    }

    let mut ben = Client::new(w.ben.clone(), vec![Scope::Container(w.root)]);
    ben.connect(&w.hub).await.unwrap();
    ben.sync_to(&w, w.head().await).await;
    assert!(!ben.held.contains_key(&room.id));
    ben.take();

    let grant = w
        .store
        .grant(
            &w.ada,
            room.id,
            ben.user(),
            &"coldline.viewer".parse().unwrap(),
            None,
            None,
        )
        .await
        .unwrap();
    ben.sync_to(&w, w.head().await).await;
    let gained: Vec<ObjectId> = ben
        .take()
        .iter()
        .filter_map(|d| match d {
            Delivery::AccessChanged { gained, .. } => Some(gained.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    assert!(gained.contains(&room.id));
    assert!(gained.contains(&notes[1]) && gained.contains(&notes[2]));
    assert!(
        !gained.contains(&notes[0]),
        "the oldest note is past the window"
    );

    // Ben reads back the oldest, then loses the room: he is told he lost that note too.
    let oldest = w.store.get(&w.ben, notes[0]).await.unwrap();
    ben.held
        .insert(oldest.id, (oldest.path.clone(), oldest.version));
    w.store.revoke(&w.ada, grant.id).await.unwrap();
    ben.sync_to(&w, w.head().await).await;
    let lost: Vec<ObjectId> = ben
        .take()
        .iter()
        .filter_map(|d| match d {
            Delivery::AccessChanged { lost, .. } => Some(lost.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    for id in [room.id, notes[0], notes[1], notes[2]] {
        assert!(lost.contains(&id), "{id} was not reported lost");
    }
    assert!(!ben.held.contains_key(&notes[0]));
}

#[tokio::test]
async fn a_window_holds_the_newest_children_each_person_can_view() {
    let w = world().await;
    let room = w
        .store
        .create(
            &w.ada,
            NewObject::new(
                "test.room".parse().unwrap(),
                w.space,
                json!({ "name": "shared" }),
            ),
        )
        .await
        .unwrap();
    w.store
        .grant(
            &w.ada,
            room.id,
            w.ben.actor(),
            &"coldline.viewer".parse().unwrap(),
            None,
            None,
        )
        .await
        .unwrap();
    // Two notes Ben can view, then two newer boxes that only Ada can.
    let mut seen = Vec::new();
    for text in ["one", "two"] {
        seen.push(w.new_note(&w.ada, room.id, text).await.id);
    }
    for name in ["three", "four"] {
        let mut private = NewObject::new(
            "test.box".parse().unwrap(),
            room.id,
            json!({ "name": name }),
        );
        private.inherits = false;
        w.store.create(&w.ada, private).await.unwrap();
    }

    let mut ben = Client::new(w.ben.clone(), vec![Scope::Container(w.root)]);
    ben.connect(&w.hub).await.unwrap();
    ben.sync_to(&w, w.head().await).await;
    for id in &seen {
        assert!(
            ben.held.contains_key(id),
            "a window of 2 holds Ben's 2 newest, not the 2 newest of all"
        );
    }
}
