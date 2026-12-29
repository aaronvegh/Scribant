//! The org's home over a real server (spec 8.2, decision 0061): the server makes an open space
//! named for the org, holding #home, at start; everyone is joined to it, including people who
//! enrol later; and a restart makes nothing twice. An org made while the server runs, as
//! `scribant setup` makes one, gets its home at its first enrolment.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::sync::{Arc, Mutex};

use common::{Mode, key, world_with};
use scribant_model::{ObjectId, PrincipalId, builtin};
use scribant_server::Server;
use scribant_server::config::Config;
use scribant_store::{PermissionContext, Store};
use tokio::task::LocalSet;

/// Who has joined `channel`.
async fn joined(store: &Store, ctx: &PermissionContext, channel: ObjectId) -> Vec<PrincipalId> {
    let mut holders: Vec<PrincipalId> = store
        .annotations(ctx, channel)
        .await
        .unwrap()
        .into_iter()
        .filter(|a| a.kind == builtin::chat_membership())
        .filter_map(|a| a.holder)
        .collect();
    holders.sort();
    holders
}

#[tokio::test(flavor = "multi_thread")]
async fn every_org_has_a_home_that_everyone_is_in() {
    LocalSet::new()
        .run_until(async {
            let kept: Arc<Mutex<Option<Config>>> = Arc::default();
            let keep = Arc::clone(&kept);
            let mut w = world_with(Mode::Proxy, move |c| {
                *keep.lock().unwrap() = Some(c.clone());
            })
            .await;

            // At start: an open space named for the org, and #home in it.
            let home = w
                .store
                .directory(&w.ada)
                .await
                .unwrap()
                .home
                .expect("the org's home");
            let space = w.store.get(&w.ada, home.space).await.unwrap();
            assert_eq!(space.type_ref.name, builtin::space());
            assert_eq!(space.body["name"], "Acme");
            assert!(space.inherits, "open");
            let everyone = w
                .store
                .directory(&w.ada)
                .await
                .unwrap()
                .groups
                .into_iter()
                .find(|g| g.everyone)
                .unwrap()
                .id;
            assert!(
                w.store
                    .grants_on(&w.ada, home.space)
                    .await
                    .unwrap()
                    .iter()
                    .any(|g| g.principal == everyone && g.role.as_str() == "coldline.contributor")
            );
            let channel = w.store.get(&w.ben, home.channel).await.unwrap();
            assert_eq!(channel.type_ref.name, builtin::chat_channel());
            assert_eq!(channel.parent, Some(home.space));
            assert_eq!(channel.body["name"], "home");
            assert_eq!(channel.body["kind"], "open");
            // Ben, who never asked, sees the same home and is in it with Ada.
            assert_eq!(w.store.directory(&w.ben).await.unwrap().home, Some(home));
            let mut both = vec![w.ada.actor(), w.ben.actor()];
            both.sort();
            assert_eq!(joined(&w.store, &w.ada, home.channel).await, both);

            // Cy, invited now, is in it as they enrol.
            let code = scribant_server::secrets::new_code().unwrap();
            let cy = w
                .store
                .invite(&w.ada, "Cy", &code.hash())
                .await
                .unwrap()
                .user;
            assert!(!joined(&w.store, &w.ada, home.channel).await.contains(&cy));
            let (_, user) = w
                .connect()
                .await
                .enrol(&code.to_string(), &key(3), "Cy's Mac")
                .await
                .unwrap();
            assert_eq!(user, cy);
            assert!(joined(&w.store, &w.ada, home.channel).await.contains(&cy));

            // A restart makes nothing twice: the same home, the same people, no new messages.
            let before = w
                .store
                .children(&w.ada, home.channel, true)
                .await
                .unwrap()
                .len();
            let spaces = |d: scribant_store::Directory| {
                d.navigation
                    .iter()
                    .filter(|n| n.type_name == builtin::space())
                    .count()
            };
            let before_spaces = spaces(w.store.directory(&w.ada).await.unwrap());
            w.server.take().unwrap().stop().await;
            let config = kept.lock().unwrap().clone().unwrap();
            let server = Server::start(&config, w.store.clone()).await.unwrap();
            assert_eq!(w.store.directory(&w.ada).await.unwrap().home, Some(home));
            assert_eq!(joined(&w.store, &w.ada, home.channel).await.len(), 3);
            assert_eq!(
                w.store
                    .children(&w.ada, home.channel, true)
                    .await
                    .unwrap()
                    .len(),
                before
            );
            assert_eq!(
                spaces(w.store.directory(&w.ada).await.unwrap()),
                before_spaces
            );
            server.stop().await;
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_org_made_while_the_server_runs_gets_its_home_at_the_first_enrolment() {
    LocalSet::new()
        .run_until(async {
            let w = world_with(Mode::Proxy, |_| {}).await;
            let host = format!("later-{}", w.host);
            let created =
                scribant_server::setup::create_org(&w.store, &w.master, &host, "Later", "Lee")
                    .await
                    .unwrap();
            let lee = PermissionContext::new(created.org.org, created.org.owner);
            assert!(w.store.directory(&lee).await.unwrap().home.is_none());

            let (_, user) = w
                .connect_to(&host, created.org.org, created.signing_key.clone())
                .await
                .enrol(&created.owner_code.to_string(), &key(7), "Lee's Mac")
                .await
                .unwrap();
            assert_eq!(user, created.org.owner);
            let home = w
                .store
                .directory(&lee)
                .await
                .unwrap()
                .home
                .expect("made at the first enrolment");
            assert_eq!(
                w.store.get(&lee, home.space).await.unwrap().body["name"],
                "Later"
            );
            assert_eq!(
                joined(&w.store, &lee, home.channel).await,
                vec![created.org.owner]
            );
        })
        .await;
}
