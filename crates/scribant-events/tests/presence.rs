//! Phase 1 step 7, against the real store: presence follows access (spec 5.8, decision 0032).
//!
//! The state's property test (`src/presence/state_tests.rs`) checks what watchers are shown
//! for any access; these check that presence learns access from the store as it changes:
//! grants and their revocation, groups, a disabled user, a grant that lapses with no event at
//! all, and a granting field, which reaches only the people it names (decision 0168). Nobody is
//! ever shown a container they cannot view, or someone who cannot view it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use std::time::Duration;

use common::World;
use scribant_events::presence::{Member, Online, PresenceError, Shown, Update};
use scribant_model::{ObjectId, PrincipalId, RoleName};
use scribant_store::PermissionContext;

const PATIENCE: Duration = Duration::from_secs(15);

fn role(name: &str) -> RoleName {
    name.parse().unwrap()
}

fn online(users: &[(PermissionContext, bool)]) -> Vec<Online> {
    let mut online: Vec<Online> = users
        .iter()
        .map(|(ctx, active)| Online {
            user: ctx.actor(),
            active: *active,
        })
        .collect();
    online.sort();
    online
}

fn typing(users: &[PermissionContext]) -> Vec<PrincipalId> {
    let mut typing: Vec<PrincipalId> = users.iter().map(PermissionContext::actor).collect();
    typing.sort();
    typing
}

/// Waits until `member` is told `container`'s presence is `want`. Every change on the way
/// must name only people in `allowed`.
async fn shown(member: &Member, container: ObjectId, want: Shown, allowed: &[PrincipalId]) {
    tokio::time::timeout(PATIENCE, async {
        loop {
            match member.next().await {
                Update::Changed {
                    container: c,
                    shown,
                } if c == container => {
                    for o in &shown.online {
                        assert!(allowed.contains(&o.user), "shown {:?}", o.user);
                    }
                    if shown == want {
                        return;
                    }
                }
                Update::Ended { container: c } if c == container => {
                    panic!("the watch ended while waiting for {want:?}")
                }
                _ => {}
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("waiting for {want:?}"));
}

/// Waits until `member`'s watch of `container` ends.
async fn ended(member: &Member, container: ObjectId) {
    tokio::time::timeout(PATIENCE, async {
        loop {
            if let Update::Ended { container: c } = member.next().await
                && c == container
            {
                return;
            }
        }
    })
    .await
    .expect("waiting for the watch to end");
}

async fn join(w: &World, ctx: PermissionContext) -> Member {
    w.hub.presence().join(ctx).await.unwrap()
}

#[tokio::test]
async fn presence_follows_grants_and_typing_needs_the_right_to_post() {
    let w = common::world().await;
    let room = w.new_box(&w.ada, w.space, "Design").await.id;
    let note = w.new_note(&w.ada, room, "agenda").await.id;
    let all = [w.ada.actor(), w.ben.actor()];

    let ada = join(&w, w.ada.clone()).await;
    let ben = join(&w, w.ben.clone()).await;
    // Ben cannot view the room: to him it does not exist.
    assert!(matches!(
        ben.watch(room).await,
        Err(PresenceError::NotFound(id)) if id == room
    ));
    assert!(matches!(
        ada.watch(note).await,
        Err(PresenceError::NotContainer)
    ));
    ada.watch(room).await.unwrap();
    shown(
        &ada,
        room,
        Shown {
            online: online(&[(w.ada.clone(), true)]),
            typing: vec![],
            cursors: vec![],
        },
        &all,
    )
    .await;

    // A viewer joins the room's presence, and may not type there.
    let viewer = w
        .store
        .grant(
            &w.ada,
            room,
            w.ben.actor(),
            &role("coldline.viewer"),
            None,
            None,
        )
        .await
        .unwrap();
    shown(
        &ada,
        room,
        Shown {
            online: online(&[(w.ada.clone(), true), (w.ben.clone(), true)]),
            typing: vec![],
            cursors: vec![],
        },
        &all,
    )
    .await;
    ben.watch(room).await.unwrap();
    assert!(matches!(
        ben.typing(room, true).await,
        Err(PresenceError::NotAllowed)
    ));
    assert!(matches!(
        ada.typing(w.space, true).await,
        Err(PresenceError::NotWatched)
    ));

    // A contributor may post, so may type: once every 3 seconds.
    let contributor = w
        .store
        .grant(
            &w.ada,
            room,
            w.ben.actor(),
            &role("coldline.contributor"),
            None,
            None,
        )
        .await
        .unwrap();
    let taken = tokio::time::timeout(PATIENCE, async {
        loop {
            match ben.typing(room, true).await {
                Ok(taken) => return taken,
                Err(PresenceError::NotAllowed) => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                Err(error) => panic!("{error}"),
            }
        }
    })
    .await
    .unwrap();
    assert!(taken);
    assert!(!ben.typing(room, true).await.unwrap(), "within 3 seconds");
    ben.set_active(false);
    shown(
        &ada,
        room,
        Shown {
            online: online(&[(w.ada.clone(), true), (w.ben.clone(), false)]),
            typing: typing(std::slice::from_ref(&w.ben)),
            cursors: vec![],
        },
        &all,
    )
    .await;
    assert!(ben.typing(room, false).await.unwrap());
    shown(
        &ada,
        room,
        Shown {
            online: online(&[(w.ada.clone(), true), (w.ben.clone(), false)]),
            typing: vec![],
            cursors: vec![],
        },
        &all,
    )
    .await;

    // `@here`: everyone online who can view it. Cy, offline and without access, is not.
    let mut here = w
        .hub
        .presence()
        .online_in(w.ada.clone(), room)
        .await
        .unwrap();
    here.sort();
    assert_eq!(here, typing(&[w.ada.clone(), w.ben.clone()]));
    assert!(matches!(
        w.hub.presence().online_in(w.cy.clone(), room).await,
        Err(PresenceError::NotFound(_))
    ));

    // Revoked: Ben's watch ends, and Ada no longer sees him.
    w.store.revoke(&w.ada, contributor.id).await.unwrap();
    w.store.revoke(&w.ada, viewer.id).await.unwrap();
    ended(&ben, room).await;
    shown(
        &ada,
        room,
        Shown {
            online: online(&[(w.ada.clone(), true)]),
            typing: vec![],
            cursors: vec![],
        },
        &all,
    )
    .await;
    assert!(matches!(
        ben.watch(room).await,
        Err(PresenceError::NotFound(_))
    ));

    // Going offline: Ada sees Ben go once he leaves a room he can view again.
    w.store
        .grant(
            &w.ada,
            room,
            w.ben.actor(),
            &role("coldline.viewer"),
            None,
            None,
        )
        .await
        .unwrap();
    shown(
        &ada,
        room,
        Shown {
            online: online(&[(w.ada.clone(), true), (w.ben.clone(), false)]),
            typing: vec![],
            cursors: vec![],
        },
        &all,
    )
    .await;
    drop(ben);
    shown(
        &ada,
        room,
        Shown {
            online: online(&[(w.ada.clone(), true)]),
            typing: vec![],
            cursors: vec![],
        },
        &all,
    )
    .await;
}

#[tokio::test]
async fn presence_follows_groups_disabled_users_and_lapsed_grants() {
    let w = common::world().await;
    let room = w.new_box(&w.ada, w.space, "Ops").await.id;
    let all = [w.ada.actor(), w.ben.actor(), w.cy.actor(), w.di.actor()];
    let group = w.store.create_group(&w.ada, "Ops team").await.unwrap();
    w.store
        .add_to_group(&w.ada, group, w.cy.actor())
        .await
        .unwrap();
    w.store
        .grant(&w.ada, room, group, &role("coldline.viewer"), None, None)
        .await
        .unwrap();
    w.store
        .grant(
            &w.ada,
            room,
            w.ben.actor(),
            &role("coldline.viewer"),
            None,
            None,
        )
        .await
        .unwrap();
    // Di's access lapses in a few seconds, with no event when it does.
    let lapses = time::OffsetDateTime::now_utc() + time::Duration::seconds(4);
    w.store
        .grant(
            &w.ada,
            room,
            w.di.actor(),
            &role("coldline.viewer"),
            Some(lapses),
            None,
        )
        .await
        .unwrap();

    let ada = join(&w, w.ada.clone()).await;
    let ben = join(&w, w.ben.clone()).await;
    let cy = join(&w, w.cy.clone()).await;
    let di = join(&w, w.di.clone()).await;
    // Two sessions of Ben's: he is active while either is.
    let ben_phone = join(&w, w.ben.clone()).await;
    ben_phone.set_active(false);
    for member in [&ada, &ben, &cy, &di] {
        member.watch(room).await.unwrap();
    }
    let everyone = Shown {
        online: online(&[
            (w.ada.clone(), true),
            (w.ben.clone(), true),
            (w.cy.clone(), true),
            (w.di.clone(), true),
        ]),
        typing: vec![],
        cursors: vec![],
    };
    shown(&ada, room, everyone.clone(), &all).await;
    shown(&cy, room, everyone, &all).await;

    // Di's grant lapses: her watch ends and the others stop seeing her.
    ended(&di, room).await;
    let without_di = Shown {
        online: online(&[
            (w.ada.clone(), true),
            (w.ben.clone(), true),
            (w.cy.clone(), true),
        ]),
        typing: vec![],
        cursors: vec![],
    };
    shown(&ada, room, without_di, &all).await;

    // Cy leaves the group.
    w.store
        .remove_from_group(&w.ada, group, w.cy.actor())
        .await
        .unwrap();
    ended(&cy, room).await;
    shown(
        &ada,
        room,
        Shown {
            online: online(&[(w.ada.clone(), true), (w.ben.clone(), true)]),
            typing: vec![],
            cursors: vec![],
        },
        &all,
    )
    .await;

    // Ben's desktop goes idle; his phone was already. Then he is disabled.
    ben.set_active(false);
    shown(
        &ada,
        room,
        Shown {
            online: online(&[(w.ada.clone(), true), (w.ben.clone(), false)]),
            typing: vec![],
            cursors: vec![],
        },
        &all,
    )
    .await;
    w.store
        .set_user_active(&w.ada, w.ben.actor(), false)
        .await
        .unwrap();
    ended(&ben, room).await;
    shown(
        &ada,
        room,
        Shown {
            online: online(&[(w.ada.clone(), true)]),
            typing: vec![],
            cursors: vec![],
        },
        &all,
    )
    .await;
    // A disabled user cannot come online.
    assert!(matches!(
        w.hub.presence().join(w.ben.clone()).await,
        Err(PresenceError::NotMember)
    ));
}

/// Members are named in a granting field, as a private channel's are: each change reaches only
/// those it names, and a grant above the container reaches everyone below it.
#[tokio::test]
async fn presence_follows_a_granting_field_and_grants_above() {
    let w = common::world().await;
    let all = [w.ada.actor(), w.ben.actor(), w.cy.actor(), w.di.actor()];
    let set_members = async |id: ObjectId, members: &[PrincipalId]| {
        let current = w.store.get(&w.ada, id).await.unwrap();
        w.store
            .update(
                &w.ada,
                id,
                current.version,
                serde_json::json!({ "members": members }),
            )
            .await
            .unwrap();
    };
    let room = w
        .store
        .create(
            &w.ada,
            scribant_store::NewObject::new(
                "test.box".parse().unwrap(),
                w.space,
                serde_json::json!({ "name": "Launch", "members": [w.ben.actor()] }),
            ),
        )
        .await
        .unwrap()
        .id;
    // Another container, watched too, that none of the changes below reach.
    let other = w.new_box(&w.ada, w.space, "Elsewhere").await.id;
    let ada = join(&w, w.ada.clone()).await;
    // A second session of Ada's watches the other container, so that waiting on one never
    // passes over the other's changes.
    let ada_elsewhere = join(&w, w.ada.clone()).await;
    let ben = join(&w, w.ben.clone()).await;
    let cy = join(&w, w.cy.clone()).await;
    let di = join(&w, w.di.clone()).await;
    ada.watch(room).await.unwrap();
    ada_elsewhere.watch(other).await.unwrap();
    ben.watch(room).await.unwrap();
    assert!(matches!(
        cy.watch(room).await,
        Err(PresenceError::NotFound(_))
    ));
    let shown_to = async |member: &Member, room: ObjectId, who: &[&PermissionContext]| {
        let users: Vec<(PermissionContext, bool)> =
            who.iter().map(|ctx| ((*ctx).clone(), true)).collect();
        shown(
            member,
            room,
            Shown {
                online: online(&users),
                typing: vec![],
                cursors: vec![],
            },
            &all,
        )
        .await;
    };
    shown_to(&ada, room, &[&w.ada, &w.ben]).await;
    shown_to(&ada_elsewhere, other, &[&w.ada]).await;

    // Cy is added: only Cy's access changed, and Ada sees him.
    set_members(room, &[w.ben.actor(), w.cy.actor()]).await;
    shown_to(&ada, room, &[&w.ada, &w.ben, &w.cy]).await;
    cy.watch(room).await.unwrap();

    // Ben is taken out: his watch ends.
    set_members(room, &[w.cy.actor()]).await;
    ended(&ben, room).await;
    shown_to(&ada, room, &[&w.ada, &w.cy]).await;

    // A group is named: its members are reached through it.
    let group = w.store.create_group(&w.ada, "Launch team").await.unwrap();
    w.store
        .add_to_group(&w.ada, group, w.ben.actor())
        .await
        .unwrap();
    set_members(room, &[w.cy.actor(), group]).await;
    shown_to(&ada, room, &[&w.ada, &w.ben, &w.cy]).await;

    // A grant on the space above reaches everything in it: Di can view both containers now.
    w.store
        .grant(
            &w.ada,
            w.space,
            w.di.actor(),
            &role("coldline.viewer"),
            None,
            None,
        )
        .await
        .unwrap();
    shown_to(&ada, room, &[&w.ada, &w.ben, &w.cy, &w.di]).await;
    shown_to(&ada_elsewhere, other, &[&w.ada, &w.di]).await;
    di.watch(room).await.unwrap();
}
