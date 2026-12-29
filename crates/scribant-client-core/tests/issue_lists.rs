//! Decision 0184: a device keeps each issue list its user can view, by the directory, without
//! the list or its space being opened: one the user made appears in Issues' navigation, and so
//! does one someone else made where the user can see it.
//!
//! Clients run as the app runs them, against a real server and a real PostgreSQL in Docker.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    reason = "integration tests"
)]

mod common;

use common::client::{Device, enrol, eventually, holding, live, open, settled};
use common::{World, world};
use scribant_client_core::issues::IssuesNavigation;
use scribant_client_core::live::{LiveQuery, LiveResult};
use scribant_client_core::view::HoldingState;
use scribant_client_core::{Account, Client};

struct Member {
    account: Account,
    _device: Device,
    _client: Client,
}

async fn member(w: &World, name: Option<&str>) -> Member {
    let (code, id) = match name {
        None => (w.ada_code.clone(), w.ada.actor()),
        Some(name) => {
            let code = scribant_server::secrets::new_code().unwrap();
            let id = w
                .store
                .invite(&w.ada, name, &code.hash())
                .await
                .unwrap()
                .user;
            (code, id)
        }
    };
    let device = Device::new(w);
    let client = device.start();
    let account = enrol(w, &client, w.server.addr(), &code, id).await;
    live(&account).await;
    settled(&account).await;
    Member {
        account,
        _device: device,
        _client: client,
    }
}

/// Issues' navigation as a screen shows it, read once.
async fn navigation(account: &Account) -> IssuesNavigation {
    let watched = account.watch(LiveQuery::IssuesNavigation).await.unwrap();
    account.unwatch(&watched.id).await.unwrap();
    match watched.result {
        LiveResult::IssuesNavigation(n) => n,
        other => panic!("not Issues' navigation: {other:?}"),
    }
}

async fn listed(account: &Account, name: &str) -> Option<()> {
    navigation(account)
        .await
        .lists
        .iter()
        .any(|l| l.name == name)
        .then_some(())
}

#[tokio::test]
async fn a_list_made_here_or_elsewhere_is_in_issues_navigation_unopened() {
    let w = world().await;
    let ada = member(&w, None).await;
    let bob = member(&w, Some("Bob")).await;

    let platform = ada
        .account
        .create_space("Platform", None, false)
        .await
        .unwrap();
    let list = ada
        .account
        .create_issue_list(&platform, "Bugs", "BUG", None, Vec::new())
        .await
        .unwrap();
    settled(&ada.account).await;

    eventually("Ada's new list in her navigation", || {
        listed(&ada.account, "Bugs")
    })
    .await;
    eventually("Ada's list, made where Bob can see it, in his", || {
        listed(&bob.account, "Bugs")
    })
    .await;
    assert!(
        navigation(&bob.account)
            .await
            .lists
            .iter()
            .any(|l| l.id == list)
    );

    // In the org's home space, as the first Issues offers, likewise.
    let home = navigation(&ada.account)
        .await
        .spaces
        .into_iter()
        .find(|s| s.name == "Acme")
        .expect("the home space among where a list may go");
    ada.account
        .create_issue_list(&home.id, "Tasks", "TASK", None, Vec::new())
        .await
        .unwrap();
    settled(&ada.account).await;
    eventually("Ada's list in the home space, in her navigation", || {
        listed(&ada.account, "Tasks")
    })
    .await;
    eventually("and in Bob's", || listed(&bob.account, "Tasks")).await;

    // Opened at once, as the app opens a list it made, perhaps before the server has it: then
    // refused as not there, and kept once it is.
    let ops = ada
        .account
        .create_issue_list(&platform, "Ops", "OPS", None, Vec::new())
        .await
        .unwrap();
    ada.account
        .watch(LiveQuery::Holding { id: ops.clone() })
        .await
        .unwrap();
    open(&ada.account, ops.parse().unwrap()).await;
    eventually(
        "the list opened before it was made, in her navigation",
        || listed(&ada.account, "Ops"),
    )
    .await;
}

/// A device that has just enrolled is live only once it holds what the directory says it
/// keeps: not as soon as it holds its own marks, which may come before the directory does.
#[tokio::test]
async fn a_new_device_is_live_only_once_it_holds_what_it_keeps() {
    let w = world().await;
    let ada = member(&w, None).await;
    let platform = ada
        .account
        .create_space("Platform", None, false)
        .await
        .unwrap();
    let mut lists = Vec::new();
    for i in 0..8 {
        lists.push(
            ada.account
                .create_issue_list(
                    &platform,
                    &format!("List {i}"),
                    &format!("L{i}"),
                    None,
                    Vec::new(),
                )
                .await
                .unwrap(),
        );
    }
    settled(&ada.account).await;
    for _ in 0..3 {
        let carol = member(&w, Some("Carol")).await;
        for list in &lists {
            assert_eq!(
                holding(&carol.account, list.parse().unwrap()).await,
                HoldingState::Held,
                "a list Carol can see, held once her device is live"
            );
        }
    }
}
