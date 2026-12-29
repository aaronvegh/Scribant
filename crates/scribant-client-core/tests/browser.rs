//! Docs' browser from the client (spec 8.4, phase 2 plan, step 14, decision 0112): Ada and Bob
//! each run the client core on their own device, against a real server and a real PostgreSQL
//! in Docker.
//!
//! - **Navigation:** Ada's spaces with their folders, her My files, and a space's templates,
//!   with a folder she makes offline shown at once.
//! - **A folder's items:** folders first, then by name, each with its owner, size, access and
//!   check-out; a folder that stops inheriting says so.
//! - **Recent, Starred and Shared with me:** what Bob opened or made, what he starred (his
//!   alone), and a document in Ada's My files that she shared with him alone.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::client::{Device, enrol, eventually, holding, live, offline, settled};
use common::proxy::Proxy;
use common::world;
use scribant_client_core::Account;
use scribant_client_core::browser::{
    DocsAccess, DocsFolderKind, DocsItemKind, DocsListing, DocsNavigation, DocsPlace,
};
use scribant_client_core::live::{LiveQuery, LiveResult};
use scribant_client_core::view::HoldingState;
use scribant_model::{PrincipalId, builtin};
use scribant_store::NewObject;
use serde_json::json;

async fn navigation(account: &Account) -> DocsNavigation {
    match account.read(LiveQuery::DocsNavigation).await.unwrap() {
        LiveResult::DocsNavigation(n) => n,
        other => panic!("{other:?}"),
    }
}

async fn listing(account: &Account, place: DocsPlace) -> DocsListing {
    match account
        .read(LiveQuery::DocsListing { place })
        .await
        .unwrap()
    {
        LiveResult::DocsListing(l) => l,
        other => panic!("{other:?}"),
    }
}

fn folder(id: &str) -> DocsPlace {
    DocsPlace::Folder { id: id.to_owned() }
}

fn names(listing: &DocsListing) -> Vec<&str> {
    listing.items.iter().map(|i| i.name.as_str()).collect()
}

/// Waits until `place` lists exactly `expected`, in order, having opened it as the browser
/// does by watching it (decision 0184).
async fn lists(account: &Account, place: DocsPlace, expected: &[&str]) -> DocsListing {
    account
        .watch(LiveQuery::DocsListing {
            place: place.clone(),
        })
        .await
        .unwrap();
    eventually(&format!("{place:?} to list {expected:?}"), || async {
        let shown = listing(account, place.clone()).await;
        (names(&shown) == expected).then_some(shown)
    })
    .await
}

#[tokio::test]
async fn the_browser_shows_folders_lists_and_who_can_reach_each_item() {
    let w = world().await;
    let code = scribant_server::secrets::new_code().unwrap();
    let bob_id: PrincipalId = w
        .store
        .invite(&w.ada, "Bob", &code.hash())
        .await
        .unwrap()
        .user;
    let space = w
        .store
        .create(&w.ada, {
            let mut new = NewObject::new(builtin::space(), w.root, json!({ "name": "Platform" }));
            new.inherits = false;
            new
        })
        .await
        .unwrap()
        .id;
    w.store
        .grant(
            &w.ada,
            space,
            bob_id,
            &"coldline.editor".parse().unwrap(),
            None,
            None,
        )
        .await
        .unwrap();
    let addr = w.server.addr();
    let adas_route = Proxy::start(addr).await;
    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let ada = enrol(
        &w,
        &ada_client,
        adas_route.addr(),
        &w.ada_code,
        w.ada.actor(),
    )
    .await;
    let bob_device = Device::new(&w);
    let bob_client = bob_device.start();
    let bob = enrol(&w, &bob_client, addr, &code, bob_id).await;
    live(&ada).await;
    live(&bob).await;
    let space = space.to_string();

    // Navigation: the space, then My files once asked for, and the space's templates.
    let mine = ada.my_files().await.unwrap();
    let templates = ada.templates_folder(&space).await.unwrap();
    let nav = eventually("Ada's navigation", || async {
        let nav = navigation(&ada).await;
        (nav.my_files.is_some()
            && nav.spaces.iter().any(|s| {
                s.children
                    .iter()
                    .any(|c| c.kind == DocsFolderKind::Templates)
            }))
        .then_some(nav)
    })
    .await;
    assert_eq!(nav.my_files.as_ref().unwrap().id, mine);
    assert_eq!(nav.my_files.as_ref().unwrap().kind, DocsFolderKind::MyFiles);
    let platform = nav.spaces.iter().find(|s| s.id == space).unwrap();
    assert_eq!(platform.name, "Platform");
    assert_eq!(platform.children.last().unwrap().id, templates);

    // A folder made offline shows at once, pending, in the tree and the space.
    adas_route.cut();
    offline(&ada).await;
    let releases = ada.create_folder(&space, "Releases").await.unwrap();
    let archive = ada.create_folder(&space, "archive").await.unwrap();
    let nav = navigation(&ada).await;
    let platform = nav.spaces.iter().find(|s| s.id == space).unwrap();
    let shown: Vec<(&str, bool)> = platform
        .children
        .iter()
        .map(|c| (c.name.as_str(), c.pending))
        .collect();
    assert_eq!(shown, [("archive", true), ("Releases", true), ("", false)]);
    adas_route.restore();
    live(&ada).await;

    // A folder's items: folders first, then by name, whatever the case.
    let plan = ada
        .create_document(&releases, "Release plan")
        .await
        .unwrap();
    let inner = ada.create_folder(&releases, "Notes").await.unwrap();
    let upload = ada_device.data_dir.join("banner.png");
    std::fs::write(&upload, b"not really a picture").unwrap();
    ada.upload_file(&releases, upload.to_str().unwrap(), Some("image/png"))
        .await
        .unwrap();
    // Bob opens the folder once the server has it, as he could learn of it only from the
    // server. Opened before, it is refused as not there and not asked for again.
    settled(&ada).await;
    let shown = lists(
        &bob,
        folder(&releases),
        &["Notes", "banner.png", "Release plan"],
    )
    .await;
    assert_eq!(
        shown
            .path
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["Platform", "Releases"]
    );
    let banner = &shown.items[1];
    assert_eq!(banner.kind, DocsItemKind::File);
    assert_eq!(banner.media_type.as_deref(), Some("image/png"));
    assert_eq!(banner.size, Some(20));
    assert_eq!(banner.owner, w.ada.actor().to_string());
    assert_eq!(banner.file_version, Some(1));
    assert_eq!(
        banner.access,
        DocsAccess::Space {
            name: "Platform".into()
        }
    );
    assert_eq!(shown.items[0].items, Some(0));
    assert_eq!(shown.items[2].kind, DocsItemKind::Doc);
    let banner = banner.id.clone();

    // A checked-out file says who has it; a folder that stops inheriting is restricted. Ada
    // has the folder open, as she made what is in it there.
    ada.watch(LiveQuery::DocsListing {
        place: folder(&releases),
    })
    .await
    .unwrap();
    bob.check_out_file(&banner).await.unwrap();
    ada.set_inherits(&inner, false).await.unwrap();
    eventually("the check-out and the stop to show", || async {
        let shown = listing(&ada, folder(&releases)).await;
        let file = shown.items.iter().find(|i| i.id == banner)?;
        let notes = shown.items.iter().find(|i| i.id == inner)?;
        (file.check_out.as_ref().map(|c| c.by.as_str()) == Some(bob_id.to_string().as_str())
            && notes.access == DocsAccess::Restricted
            && !notes.pending)
            .then_some(())
    })
    .await;

    // Recent: what Bob changed (checking a file out changes it), opened here, and made,
    // newest first.
    assert_eq!(
        names(&listing(&bob, DocsPlace::Recent).await),
        ["banner.png"]
    );
    bob.docs_opened(&plan).await.unwrap();
    let draft = bob.create_document(&releases, "Draft").await.unwrap();
    let recent = listing(&bob, DocsPlace::Recent).await;
    assert_eq!(names(&recent), ["Draft", "Release plan", "banner.png"]);

    // Starred: Bob's alone, shown at once.
    bob.star_item(&plan, true).await.unwrap();
    bob.star_item(&releases, true).await.unwrap();
    let starred = listing(&bob, DocsPlace::Starred).await;
    assert_eq!(names(&starred), ["Releases", "Release plan"]);
    assert!(starred.items.iter().all(|i| i.starred));
    lists(&bob, DocsPlace::Starred, &["Releases", "Release plan"]).await;
    eventually("Bob's stars to be final", || async {
        bob.outbox().await.unwrap().is_empty().then_some(())
    })
    .await;
    assert!(listing(&ada, DocsPlace::Starred).await.items.is_empty());
    bob.star_item(&releases, false).await.unwrap();
    lists(&bob, DocsPlace::Starred, &["Release plan"]).await;

    // Moved, it shows in its new folder and not its old.
    bob.move_object(&draft, &archive).await.unwrap();
    assert_eq!(names(&listing(&bob, folder(&archive)).await), ["Draft"]);
    lists(
        &bob,
        folder(&releases),
        &["Notes", "banner.png", "Release plan"],
    )
    .await;

    // Shared with me: a document in Ada's My files that she shared with Bob alone.
    let private = ada.create_document(&mine, "Salaries").await.unwrap();
    assert_eq!(
        lists(&ada, folder(&mine), &["Salaries"]).await.items[0].access,
        DocsAccess::Mine
    );
    eventually("Salaries to reach the server", || async {
        ada.outbox().await.unwrap().is_empty().then_some(())
    })
    .await;
    ada.grant(&private, &bob_id.to_string(), "coldline.viewer")
        .await
        .unwrap();
    let shared = lists(&bob, DocsPlace::Shared, &["Salaries"]).await;
    assert_eq!(shared.items[0].access, DocsAccess::Shared);
    assert!(listing(&ada, DocsPlace::Shared).await.items.is_empty());
    assert!(
        navigation(&bob).await.my_files.is_none_or(|m| m.id != mine),
        "Ada's My files stays hers"
    );
}

/// My files, asked for as Docs asks when the user chooses it, is kept on the device and named
/// in Docs' navigation without a screen opening it first: the screen can only open it once the
/// navigation names it (decision 0184).
#[tokio::test]
async fn my_files_once_asked_for_is_kept_and_in_docs_navigation() {
    let w = world().await;
    let device = Device::new(&w);
    let client = device.start();
    let ada = enrol(&w, &client, w.server.addr(), &w.ada_code, w.ada.actor()).await;
    live(&ada).await;

    let mine = ada.my_files().await.unwrap();
    eventually("My files in Docs' navigation and held", || async {
        let named = navigation(&ada)
            .await
            .my_files
            .is_some_and(|m| m.id == mine && m.kind == DocsFolderKind::MyFiles);
        let held = holding(&ada, mine.parse().unwrap()).await == HoldingState::Held;
        (named && held).then_some(())
    })
    .await;
}
