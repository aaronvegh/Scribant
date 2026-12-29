//! Fan-out filtered by permission (spec 4.16, 5.6, 6.4): worked examples. The property test in
//! `subscribers.rs` checks the same rules on random histories.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use std::time::Duration;

use common::Client;
use scribant_events::{Delivery, EventsError, Scope};
use scribant_model::RoleName;
use scribant_store::StoreError;
use time::OffsetDateTime;

fn viewer() -> RoleName {
    "coldline.viewer".parse().unwrap()
}

/// The ids gained and lost in the deliveries.
fn access_changes(
    deliveries: &[Delivery],
) -> (Vec<scribant_model::ObjectId>, Vec<scribant_model::ObjectId>) {
    let (mut gained, mut lost) = (Vec::new(), Vec::new());
    for d in deliveries {
        if let Delivery::AccessChanged {
            gained: g, lost: l, ..
        } = d
        {
            gained.extend_from_slice(g);
            lost.extend_from_slice(l);
        }
    }
    (gained, lost)
}

#[tokio::test]
async fn events_follow_access_as_it_changes() {
    let w = common::world().await;
    let bx = w.new_box(&w.ada, w.space, "Plans").await;
    let mut ben = Client::new(w.ben.clone(), vec![Scope::Container(w.root)]);
    ben.connect(&w.hub).await.unwrap();
    ben.sync_to(&w, w.head().await).await;
    // A fresh client gets a snapshot: the root is all Ben can see.
    assert_eq!(ben.held.keys().copied().collect::<Vec<_>>(), [w.root]);
    ben.take();

    // Ada writes where Ben cannot see: Ben's cursor moves, but nothing is delivered.
    let note = w.new_note(&w.ada, bx.id, "secret").await;
    ben.sync_to(&w, w.head().await).await;
    assert!(ben.delivered().is_empty());

    // A grant on the box: Ben gains it and the note in it.
    w.store
        .grant(&w.ada, bx.id, w.ben.actor(), &viewer(), None, None)
        .await
        .unwrap();
    ben.sync_to(&w, w.head().await).await;
    let (mut gained, lost) = access_changes(&ben.take());
    gained.sort();
    let mut both = vec![bx.id, note.id];
    both.sort();
    assert_eq!(gained, both);
    assert!(lost.is_empty());

    // Now Ben sees changes to the note.
    let note = w
        .store
        .update(
            &w.ada,
            note.id,
            note.version,
            serde_json::json!({ "text": "less secret" }),
        )
        .await
        .unwrap();
    ben.sync_to(&w, w.head().await).await;
    let log = ben.take();
    let [Delivery::Events { events, .. }] = log.as_slice() else {
        panic!("{log:?}");
    };
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, "update");
    assert_eq!(events[0].object, note);

    // Revoked: Ben loses both, and hears nothing more.
    let grant = w.store.grants_on(&w.ada, bx.id).await.unwrap()[0].id;
    w.store.revoke(&w.ada, grant).await.unwrap();
    ben.sync_to(&w, w.head().await).await;
    let (gained, mut lost) = access_changes(&ben.take());
    lost.sort();
    assert!(gained.is_empty());
    assert_eq!(lost, both);
    w.store
        .update(
            &w.ada,
            note.id,
            note.version,
            serde_json::json!({ "text": "again" }),
        )
        .await
        .unwrap();
    ben.sync_to(&w, w.head().await).await;
    assert!(ben.delivered().is_empty());
    assert_eq!(ben.held.keys().copied().collect::<Vec<_>>(), [w.root]);
}

#[tokio::test]
async fn group_changes_reach_every_member_at_once() {
    let w = common::world().await;
    let bx = w.new_box(&w.ada, w.space, "Plans").await;
    let team = w.store.create_group(&w.ada, "Team").await.unwrap();
    w.store
        .grant(&w.ada, bx.id, team, &viewer(), None, None)
        .await
        .unwrap();
    let mut ben = Client::new(w.ben.clone(), vec![Scope::Container(w.space)]);
    // Ben cannot see the space, so cannot subscribe to it; ids reveal nothing.
    assert!(matches!(
        ben.connect(&w.hub).await,
        Err(EventsError::Store(StoreError::NotFound(_)))
    ));
    ben.scopes = vec![Scope::Container(w.root)];
    ben.connect(&w.hub).await.unwrap();
    ben.sync_to(&w, w.head().await).await;
    ben.take();

    w.store
        .add_to_group(&w.ada, team, w.ben.actor())
        .await
        .unwrap();
    ben.sync_to(&w, w.head().await).await;
    assert_eq!(access_changes(&ben.take()), (vec![bx.id], vec![]));

    w.store
        .remove_from_group(&w.ada, team, w.ben.actor())
        .await
        .unwrap();
    ben.sync_to(&w, w.head().await).await;
    assert_eq!(access_changes(&ben.take()), (vec![], vec![bx.id]));

    // Disabling a user takes everything away (spec 10.3).
    w.store
        .add_to_group(&w.ada, team, w.ben.actor())
        .await
        .unwrap();
    w.store
        .set_user_active(&w.ada, w.ben.actor(), false)
        .await
        .unwrap();
    ben.sync_to(&w, w.head().await).await;
    assert!(ben.held.is_empty());
    ben.disconnect();
    assert!(matches!(
        ben.connect(&w.hub).await,
        Err(EventsError::NotMember)
    ));
}

#[tokio::test]
async fn a_quiet_reconnect_is_caught_up_at_once() {
    let w = common::world().await;
    let bx = w.new_box(&w.ada, w.space, "Plans").await;
    let note = w.new_note(&w.ada, bx.id, "kept").await;
    w.store
        .grant(&w.ada, w.space, w.ben.actor(), &viewer(), None, None)
        .await
        .unwrap();
    let mut ben = Client::new(w.ben.clone(), vec![Scope::Container(w.space)]);
    ben.connect(&w.hub).await.unwrap();
    ben.sync_to(&w, w.head().await).await;
    ben.take();
    ben.disconnect();

    // Nothing happened while it was away: after the directory, it is told it is caught up,
    // and nothing else.
    let head = w.head().await;
    ben.connect(&w.hub).await.unwrap();
    ben.sync_to(&w, head).await;
    let log = ben.take();
    assert!(
        matches!(log.as_slice(), [Delivery::CaughtUp { seq }] if *seq == head),
        "{log:?}"
    );

    // The server, which told it so before working out what it holds, still knows: losing
    // access to a box it holds takes the box and what is in it away.
    w.store
        .set_inherits(&w.ada, bx.id, bx.version, false, false)
        .await
        .unwrap();
    ben.sync_to(&w, w.head().await).await;
    let log = ben.take();
    assert!(
        log.iter().any(|d| matches!(
            d,
            Delivery::AccessChanged { lost, .. } if lost.contains(&bx.id) && lost.contains(&note.id)
        )),
        "{log:?}"
    );
    assert_eq!(ben.held, w.expected(&w.ben, &ben.scopes).await);
}

#[tokio::test]
async fn a_client_catches_up_from_its_cursor() {
    let w = common::world().await;
    let bx = w.new_box(&w.ada, w.space, "Plans").await;
    w.store
        .grant(&w.ada, w.space, w.ben.actor(), &viewer(), None, None)
        .await
        .unwrap();
    let mut ben = Client::new(w.ben.clone(), vec![Scope::Container(w.space)]);
    ben.connect(&w.hub).await.unwrap();
    ben.sync_to(&w, w.head().await).await;
    ben.take();
    ben.disconnect();

    // Offline, content changes but access does not: catching up is a replay.
    let note = w.new_note(&w.ada, bx.id, "while you were out").await;
    ben.connect(&w.hub).await.unwrap();
    ben.sync_to(&w, w.head().await).await;
    let log = ben.take();
    assert!(
        !log.iter().any(|d| matches!(d, Delivery::Resync { .. })),
        "{log:?}"
    );
    assert_eq!(common::delivered(&log), [note.id]);
    assert_eq!(ben.held, w.expected(&w.ben, &ben.scopes).await);
    ben.disconnect();

    // Offline, access changes at one box: the client says what it holds there, and is told
    // what it lost, without a snapshot (decision 0183).
    let other = w.new_box(&w.ada, w.space, "Other").await;
    w.store
        .set_inherits(&w.ada, bx.id, bx.version, false, false)
        .await
        .unwrap();
    ben.connect(&w.hub).await.unwrap();
    ben.sync_to(&w, w.head().await).await;
    let log = ben.take();
    assert!(
        !log.iter().any(|d| matches!(d, Delivery::Resync { .. })),
        "{log:?}"
    );
    assert!(
        log.iter()
            .any(|d| matches!(d, Delivery::Held { roots, .. } if roots == &[bx.id])),
        "{log:?}"
    );
    assert!(log.iter().any(|d| matches!(
        d,
        Delivery::AccessChanged { lost, .. } if lost.contains(&bx.id) && lost.contains(&note.id)
    )));
    assert!(ben.held.contains_key(&other.id));
    assert!(!ben.held.contains_key(&bx.id));
    assert!(!ben.held.contains_key(&note.id));
    assert_eq!(ben.held, w.expected(&w.ben, &ben.scopes).await);
    ben.disconnect();

    // Offline, someone else is given a box this client holds: it says what it holds there,
    // which it still may, and is neither sent a snapshot nor told of gains or losses.
    w.store
        .grant(&w.ada, other.id, w.cy.actor(), &viewer(), None, None)
        .await
        .unwrap();
    ben.connect(&w.hub).await.unwrap();
    ben.sync_to(&w, w.head().await).await;
    let log = ben.take();
    assert!(
        !log.iter()
            .any(|d| matches!(d, Delivery::Resync { .. } | Delivery::AccessChanged { .. })),
        "{log:?}"
    );
    assert_eq!(ben.held, w.expected(&w.ben, &ben.scopes).await);
    ben.disconnect();

    // A client that cannot say what it holds, from before decision 0183, gets a snapshot.
    w.store
        .set_inherits(&w.ada, other.id, other.version, false, false)
        .await
        .unwrap();
    ben.answers_held = false;
    ben.connect(&w.hub).await.unwrap();
    ben.sync_to(&w, w.head().await).await;
    let log = ben.take();
    assert!(
        log.iter().any(|d| matches!(d, Delivery::Resync { .. })),
        "{log:?}"
    );
    assert!(!ben.held.contains_key(&other.id));
    assert_eq!(ben.held, w.expected(&w.ben, &ben.scopes).await);
    ben.answers_held = true;

    // A cursor from nowhere also gets a snapshot.
    ben.disconnect();
    ben.cursor = w.head().await + 100;
    ben.connect(&w.hub).await.unwrap();
    ben.sync_to(&w, 0).await;
    assert!(
        ben.take()
            .iter()
            .any(|d| matches!(d, Delivery::Resync { .. }))
    );
}

/// Away, a box Ben cannot see is edited and then given to him. Catching up, the edit comes
/// first and carries the box as it is now; he is still told he gained it, and fetches it with
/// its annotations (decision 0183).
#[tokio::test]
async fn a_box_given_while_away_comes_with_its_annotations() {
    let w = common::world().await;
    w.store
        .grant(&w.ada, w.space, w.ben.actor(), &viewer(), None, None)
        .await
        .unwrap();
    let bx = w.new_box(&w.ada, w.space, "Plans").await;
    w.store
        .set_inherits(&w.ada, bx.id, bx.version, false, false)
        .await
        .unwrap();
    let reaction: scribant_model::TypeName = "test.reaction".parse().unwrap();
    w.store
        .annotate(&w.ada, bx.id, &reaction, "👍", &serde_json::json!({}))
        .await
        .unwrap();
    let mut ben = Client::new(w.ben.clone(), vec![Scope::Container(w.space)]);
    ben.connect(&w.hub).await.unwrap();
    ben.sync_to(&w, w.head().await).await;
    assert!(!ben.held.contains_key(&bx.id));
    ben.disconnect();

    let version = w.all_objects().await[&bx.id].1;
    w.store
        .update(
            &w.ada,
            bx.id,
            version,
            serde_json::json!({ "name": "Plans, again" }),
        )
        .await
        .unwrap();
    w.store
        .grant(&w.ada, bx.id, w.ben.actor(), &viewer(), None, None)
        .await
        .unwrap();
    ben.take();
    ben.connect(&w.hub).await.unwrap();
    ben.sync_to(&w, w.head().await).await;
    let log = ben.take();
    assert!(
        log.iter().any(
            |d| matches!(d, Delivery::AccessChanged { gained, .. } if gained.contains(&bx.id))
        ),
        "{log:?}"
    );
    assert_eq!(ben.held, w.expected(&w.ben, &ben.scopes).await);
    assert!(
        ben.annotations
            .values()
            .any(|a| a.object == bx.id && a.kind == reaction),
        "{:?}",
        ben.annotations
    );
}

#[tokio::test]
async fn a_lapsing_grant_takes_access_away_without_an_event() {
    let w = common::world().await;
    let bx = w.new_box(&w.ada, w.space, "Plans").await;
    let mut ben = Client::new(w.ben.clone(), vec![Scope::Container(w.root)]);
    ben.connect(&w.hub).await.unwrap();
    w.store
        .grant(
            &w.ada,
            bx.id,
            w.ben.actor(),
            &viewer(),
            Some(OffsetDateTime::now_utc() + Duration::from_secs(2)),
            None,
        )
        .await
        .unwrap();
    ben.sync_to(&w, w.head().await).await;
    assert!(ben.held.contains_key(&bx.id));
    ben.take();

    // Nothing else happens, so the next delivery must be the lapse.
    let next = tokio::time::timeout(
        Duration::from_secs(10),
        ben.subscription.as_mut().unwrap().next(),
    )
    .await
    .unwrap();
    let Some(Ok(Delivery::AccessChanged { gained, lost, .. })) = next else {
        panic!("{next:?}");
    };
    let lapse = (gained, lost);
    assert_eq!(lapse, (vec![], vec![bx.id]));
    assert!(!w.can_view(&w.ben, bx.id).await);

    // And a client that was away when it lapsed gets a snapshot.
    let mut cy = Client::new(w.cy.clone(), vec![Scope::Container(w.root)]);
    w.store
        .grant(
            &w.ada,
            bx.id,
            w.cy.actor(),
            &viewer(),
            Some(OffsetDateTime::now_utc() + Duration::from_secs(1)),
            None,
        )
        .await
        .unwrap();
    cy.connect(&w.hub).await.unwrap();
    cy.sync_to(&w, w.head().await).await;
    assert!(cy.held.contains_key(&bx.id));
    cy.disconnect();
    cy.take();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    cy.connect(&w.hub).await.unwrap();
    cy.sync_to(&w, w.head().await).await;
    assert!(
        cy.take()
            .iter()
            .any(|d| matches!(d, Delivery::Resync { .. }))
    );
    assert!(!cy.held.contains_key(&bx.id));
}

#[tokio::test]
async fn moving_out_of_a_scope_is_seen_and_then_forgotten() {
    let w = common::world().await;
    let from = w.new_box(&w.ada, w.space, "From").await;
    let to = w.new_box(&w.ada, w.space, "To").await;
    let inner = w.new_box(&w.ada, from.id, "Inner").await;
    let note = w.new_note(&w.ada, inner.id, "travelling").await;
    w.store
        .grant(&w.ada, w.space, w.ben.actor(), &viewer(), None, None)
        .await
        .unwrap();
    let mut ben = Client::new(w.ben.clone(), vec![Scope::Container(from.id)]);
    ben.connect(&w.hub).await.unwrap();
    ben.sync_to(&w, w.head().await).await;
    assert!(ben.held.contains_key(&note.id));
    ben.take();

    // Ben still can view what moved, so he is told where it went, and drops it and what is
    // below it from the scope.
    let moved = w
        .store
        .move_object(&w.ada, inner.id, inner.version, to.id)
        .await
        .unwrap();
    ben.sync_to(&w, w.head().await).await;
    let log = ben.take();
    assert_eq!(common::delivered(&log), [moved.id], "{log:?}");
    let (gained, lost) = access_changes(&log);
    assert!(gained.is_empty() && lost.is_empty(), "{log:?}");
    assert_eq!(ben.held, w.expected(&w.ben, &ben.scopes).await);
    assert!(!ben.held.contains_key(&note.id));

    // Moving it back brings it and what is below it into the scope again.
    let back = w
        .store
        .move_object(&w.ada, inner.id, moved.version, from.id)
        .await
        .unwrap();
    ben.sync_to(&w, w.head().await).await;
    let log = ben.take();
    assert!(common::delivered(&log).contains(&back.id), "{log:?}");
    assert_eq!(ben.held, w.expected(&w.ben, &ben.scopes).await);
    assert!(ben.held.contains_key(&note.id));
}

#[tokio::test]
async fn scopes_change_without_reconnecting() {
    let w = common::world().await;
    let a = w.new_box(&w.ada, w.space, "A").await;
    let b = w.new_box(&w.ada, w.space, "B").await;
    let note = w.new_note(&w.ada, b.id, "in b").await;
    w.store
        .grant(&w.ada, w.space, w.ben.actor(), &viewer(), None, None)
        .await
        .unwrap();
    let mut ben = Client::new(w.ben.clone(), vec![Scope::Object(a.id)]);
    ben.connect(&w.hub).await.unwrap();
    ben.sync_to(&w, w.head().await).await;
    assert_eq!(ben.held.keys().copied().collect::<Vec<_>>(), [a.id]);

    ben.add_scope(Scope::Container(b.id)).await.unwrap();
    // A scope Ben cannot see is refused, and the subscription carries on.
    let hidden = w.new_box(&w.ada, w.space, "Hidden").await;
    w.store
        .set_inherits(&w.ada, hidden.id, hidden.version, false, false)
        .await
        .unwrap();
    let subscription = ben.subscription.as_ref().unwrap();
    assert!(matches!(
        subscription.add_scope(Scope::Container(hidden.id)).await,
        Err(EventsError::Store(StoreError::NotFound(_)))
    ));
    ben.sync_to(&w, w.head().await).await;
    assert_eq!(ben.held, w.expected(&w.ben, &ben.scopes).await);
    assert!(ben.held.contains_key(&note.id));
    ben.take();

    let subscription = ben.subscription.as_ref().unwrap();
    subscription
        .remove_scope(Scope::Container(b.id))
        .await
        .unwrap();
    ben.scopes.retain(|s| *s != Scope::Container(b.id));
    ben.held.retain(|id, _| *id == a.id);
    w.store
        .update(
            &w.ada,
            note.id,
            note.version,
            serde_json::json!({ "text": "unseen" }),
        )
        .await
        .unwrap();
    ben.sync_to(&w, w.head().await).await;
    assert!(ben.delivered().is_empty());
}

#[tokio::test]
async fn the_users_own_annotations_reach_them_wherever_they_are() {
    let w = common::world().await;
    // A commenter, so that he may react. Being granted notifies him, on the space, which is
    // in his own scope from then on.
    let commenter: RoleName = "coldline.commenter".parse().unwrap();
    w.store
        .grant(&w.ada, w.space, w.ben.actor(), &commenter, None, None)
        .await
        .unwrap();
    let held = w.new_box(&w.ada, w.space, "Held").await;
    let elsewhere = w.new_box(&w.ada, w.space, "Elsewhere").await;
    let note = w.new_note(&w.ada, elsewhere.id, "worth keeping").await;
    let other = w.new_note(&w.ada, elsewhere.id, "worth a reaction").await;
    let saved: scribant_model::TypeName = "test.saved".parse().unwrap();
    let reaction: scribant_model::TypeName = "test.reaction".parse().unwrap();
    let mut ben = Client::new(w.ben.clone(), vec![Scope::Container(held.id), Scope::Own]);
    ben.connect(&w.hub).await.unwrap();
    ben.sync_to(&w, w.head().await).await;
    assert!(!ben.held.contains_key(&note.id));

    // Ben saves a note in a box he does not keep: it comes to him, with its annotations.
    w.store
        .annotate(&w.ada, note.id, &reaction, "🎉", &serde_json::json!({}))
        .await
        .unwrap();
    w.store
        .annotate(&w.ben, note.id, &saved, "", &serde_json::json!({}))
        .await
        .unwrap();
    ben.take();
    ben.sync_to(&w, w.head().await).await;
    let log = ben.take();
    assert!(
        log.iter().any(
            |d| matches!(d, Delivery::AccessChanged { gained, .. } if gained.contains(&note.id))
        ),
        "{log:?}"
    );
    assert_eq!(ben.held, w.expected(&w.ben, &ben.scopes).await);
    assert!(ben.held.contains_key(&note.id));
    assert!(
        ben.annotations
            .values()
            .any(|a| a.object == note.id && a.kind == reaction),
        "{:?}",
        ben.annotations
    );

    // Changes to it reach him, and others' changes in that box do not.
    let version = w.all_objects().await[&note.id].1;
    w.store
        .update(
            &w.ada,
            note.id,
            version,
            serde_json::json!({ "text": "kept" }),
        )
        .await
        .unwrap();
    w.new_note(&w.ada, elsewhere.id, "not his").await;
    ben.sync_to(&w, w.head().await).await;
    assert_eq!(ben.delivered(), [note.id]);
    assert_eq!(ben.held, w.expected(&w.ben, &ben.scopes).await);

    // A shared annotation he holds counts too, and his only.
    w.store
        .annotate(&w.ada, other.id, &reaction, "👀", &serde_json::json!({}))
        .await
        .unwrap();
    ben.sync_to(&w, w.head().await).await;
    assert!(!ben.held.contains_key(&other.id));
    w.store
        .annotate(&w.ben, other.id, &reaction, "👍", &serde_json::json!({}))
        .await
        .unwrap();
    ben.sync_to(&w, w.head().await).await;
    assert!(ben.held.contains_key(&other.id));
    assert_eq!(ben.held, w.expected(&w.ben, &ben.scopes).await);

    // Cleared, it leaves; while away, another arrives on reconnecting, without a snapshot.
    w.store
        .clear_annotation(&w.ben, note.id, &saved, "", Some(w.ben.actor()))
        .await
        .unwrap();
    ben.sync_to(&w, w.head().await).await;
    assert!(!ben.held.contains_key(&note.id));
    assert_eq!(ben.held, w.expected(&w.ben, &ben.scopes).await);
    ben.disconnect();
    w.store
        .annotate(&w.ben, note.id, &saved, "", &serde_json::json!({}))
        .await
        .unwrap();
    ben.take();
    ben.connect(&w.hub).await.unwrap();
    ben.sync_to(&w, w.head().await).await;
    let log = ben.take();
    assert!(
        !log.iter().any(|d| matches!(d, Delivery::Resync { .. })),
        "{log:?}"
    );
    assert_eq!(ben.held, w.expected(&w.ben, &ben.scopes).await);
    assert!(ben.held.contains_key(&note.id));

    // A first sync holds them, and losing sight of the box takes them away.
    let mut fresh = Client::new(w.ben.clone(), vec![Scope::Own]);
    fresh.connect(&w.hub).await.unwrap();
    fresh.sync_to(&w, w.head().await).await;
    assert_eq!(fresh.held, w.expected(&w.ben, &fresh.scopes).await);
    assert!(fresh.held.contains_key(&note.id) && fresh.held.contains_key(&other.id));
    let version = w.all_objects().await[&elsewhere.id].1;
    w.store
        .set_inherits(&w.ada, elsewhere.id, version, false, false)
        .await
        .unwrap();
    ben.sync_to(&w, w.head().await).await;
    fresh.sync_to(&w, w.head().await).await;
    for client in [&ben, &fresh] {
        assert!(!client.held.contains_key(&note.id));
        assert_eq!(client.held, w.expected(&w.ben, &client.scopes).await);
    }

    // Seeing the box again brings them back, though the change names neither him nor
    // anything his devices hold.
    let version = w.all_objects().await[&elsewhere.id].1;
    w.store
        .set_inherits(&w.ada, elsewhere.id, version, true, false)
        .await
        .unwrap();
    ben.sync_to(&w, w.head().await).await;
    fresh.sync_to(&w, w.head().await).await;
    for client in [&ben, &fresh] {
        assert!(client.held.contains_key(&note.id) && client.held.contains_key(&other.id));
        assert_eq!(client.held, w.expected(&w.ben, &client.scopes).await);
    }
}
