//! Phase 1 step 9, from the client (spec 8.6, decision 0035): searching finds only what the
//! user can view; the quick switcher matches the user's spaces, people and saved searches on
//! the device, and titles from the server; saved and recent searches are private and kept
//! short; and offline, search says so while the switcher still works.
//!
//! Clients run as the app runs them, against a real server and a real PostgreSQL in Docker,
//! Bob's through a proxy, so that he can be taken offline.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::client::{Device, enrol, eventually, live, offline, settled};
use common::proxy::Proxy;
use common::world;
use scribant_client_core::ClientError;
use scribant_client_core::live::{LiveQuery, LiveResult};
use scribant_client_core::view::{Change, Refusal, SearchOrder, SearchQueryView, SwitcherKind};
use scribant_model::PrincipalId;

/// What a watch on `device` has been sent, oldest first.
fn delivered(device: &Device, watch: &str) -> Vec<LiveResult> {
    device
        .changes
        .lock()
        .unwrap()
        .iter()
        .filter_map(|c| match c {
            Change::Live {
                watch: w, result, ..
            } if w == watch => Some(result.clone()),
            _ => None,
        })
        .collect()
}

fn words(text: &str) -> SearchQueryView {
    SearchQueryView {
        text: text.into(),
        ..SearchQueryView::default()
    }
}

#[tokio::test]
async fn search_switcher_and_saved_and_recent_searches() {
    let w = world().await;
    let ada_id = w.ada.actor();
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob_id: PrincipalId = w
        .store
        .invite(&w.ada, "Bob Østergaard", &bob_code.hash())
        .await
        .unwrap()
        .user;

    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let ada = enrol(&w, &ada_client, w.server.addr(), &w.ada_code, ada_id).await;
    let route = Proxy::start(w.server.addr()).await;
    let bob_device = Device::new(&w);
    let bob_client = bob_device.start();
    let bob = enrol(&w, &bob_client, route.addr(), &bob_code, bob_id).await;
    live(&ada).await;
    live(&bob).await;
    eventually("Ada's directory", || async {
        ada.directory().await.unwrap().map(|_| ())
    })
    .await;

    // Two restricted spaces; Bob may view one.
    let launch = ada
        .create_space("Launch café", Some("Plans for the spring launch"), true)
        .await
        .unwrap();
    let salaries = ada
        .create_space("Launch salaries", None, true)
        .await
        .unwrap();
    ada.grant(&launch, &bob_id.to_string(), "coldline.viewer")
        .await
        .unwrap();
    settled(&ada).await;

    // Search finds it, by its title or its text, with a snippet from the text; never the other.
    let page = eventually("Bob to find the launch space", || async {
        let page = bob.search(words("launch"), 0, 10).await.unwrap();
        (!page.hits.is_empty()).then_some(page)
    })
    .await;
    assert_eq!(page.hits.len(), 1);
    assert_eq!(page.hits[0].id, launch);
    assert_eq!(page.hits[0].title.as_deref(), Some("Launch café"));
    assert_eq!(page.next, None);
    let page = bob.search(words("SPRING"), 0, 10).await.unwrap();
    assert_eq!(page.hits.len(), 1);
    assert!(
        page.hits[0]
            .snippet
            .iter()
            .any(|s| s.highlighted && s.text == "spring")
    );
    // Ada can view both, once the index holds both.
    let ada_finds = eventually("Ada to find both", || async {
        let page = ada.search(words("launch"), 0, 10).await.unwrap();
        (page.hits.len() == 2).then_some(page)
    })
    .await;
    assert!(ada_finds.hits.iter().any(|h| h.id == salaries));
    // Mistakes are the user's, reported before anything is sent.
    for wrong in [
        SearchQueryView {
            within: Some("nope".into()),
            ..words("x")
        },
        SearchQueryView {
            modified_from: Some("yesterday".into()),
            ..words("x")
        },
        SearchQueryView {
            types: vec!["Not A Type".into()],
            ..words("x")
        },
    ] {
        assert!(matches!(
            bob.search(wrong, 0, 10).await,
            Err(ClientError::NotAllowed(_))
        ));
    }
    assert!(matches!(
        bob.search(words("x"), 0, 0).await,
        Err(ClientError::NotAllowed(_))
    ));
    // Too many words is the server's to refuse.
    assert!(matches!(
        bob.search(words(&"word ".repeat(40)), 0, 10).await,
        Err(ClientError::Refused(_))
    ));

    // The switcher: the space from Bob's navigation, people, ignoring case and accents.
    eventually("Bob's navigation to hold the space", || async {
        let items = bob.switcher("cafe").await.unwrap();
        (items.len() == 1 && items[0].kind == SwitcherKind::Container && items[0].id == launch)
            .then_some(())
    })
    .await;
    let people = bob.switcher("ostergaard").await.unwrap();
    assert_eq!(people.len(), 1);
    assert_eq!(people[0].kind, SwitcherKind::Person);
    assert_eq!(people[0].id, bob_id.to_string());
    assert!(bob.switcher("  ").await.unwrap().is_empty());
    assert!(bob.switcher("salaries").await.unwrap().is_empty());

    // Saved searches: private, named, replaced in place, and in the switcher.
    let query = SearchQueryView {
        within: Some(launch.clone()),
        order: SearchOrder::Newest,
        types: vec!["coldline.space".into()],
        ..words("spring")
    };
    assert!(matches!(
        bob.save_search(None, "  ", query.clone()).await,
        Err(ClientError::NotAllowed(_))
    ));
    // The Search column follows Bob's saved and recent searches as they change (decision 0078).
    let saved_watch = bob.watch(LiveQuery::SavedSearches).await.unwrap();
    assert_eq!(saved_watch.result, LiveResult::SavedSearches(Vec::new()));
    let recent_watch = bob.watch(LiveQuery::RecentSearches).await.unwrap();
    let id = bob
        .save_search(None, "Spring", query.clone())
        .await
        .unwrap();
    eventually(
        "the saved search, pending then final, on the watch",
        || async {
            let sent = delivered(&bob_device, &saved_watch.id);
            let shown = |pending: bool| {
                sent.iter().any(|r| {
                    matches!(r, LiveResult::SavedSearches(list)
                    if list.len() == 1 && list[0].name == "Spring" && list[0].pending == pending)
                })
            };
            (shown(true) && shown(false)).then_some(())
        },
    )
    .await;
    settled(&bob).await;
    let saved = bob.saved_searches().await.unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(
        (saved[0].id.as_str(), saved[0].name.as_str()),
        (id.as_str(), "Spring")
    );
    assert_eq!(saved[0].query, query);
    assert!(!saved[0].pending);
    assert_eq!(
        bob.save_search(Some(&id), "Spring launch", query.clone())
            .await
            .unwrap(),
        id
    );
    settled(&bob).await;
    let saved = bob.saved_searches().await.unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].name, "Spring launch");
    let found = bob.switcher("spring lau").await.unwrap();
    assert!(
        found
            .iter()
            .any(|i| i.kind == SwitcherKind::SavedSearch && i.id == id),
        "{found:?}"
    );
    assert!(ada.saved_searches().await.unwrap().is_empty());
    // Saving a search within what Bob cannot view is refused by the server, and undone.
    let theirs = bob
        .save_search(
            None,
            "Theirs",
            SearchQueryView {
                within: Some(salaries.clone()),
                ..words("x")
            },
        )
        .await
        .unwrap();
    let refusal = eventually("the saved search to be undone", || async {
        let taken = bob.take_undone(None).await.unwrap();
        taken
            .into_iter()
            .find(|u| u.operation == "annotate")
            .map(|u| u.refusal)
    })
    .await;
    assert!(
        matches!(refusal, Refusal::Invalid { .. } | Refusal::Denied { .. }),
        "{refusal:?}"
    );
    assert!(
        bob.saved_searches()
            .await
            .unwrap()
            .iter()
            .all(|s| s.id != theirs)
    );

    // Recent searches: newest first, no repeats, at most twenty; empty ones are not kept.
    bob.remember_search(words("alpha")).await.unwrap();
    bob.remember_search(words("beta")).await.unwrap();
    bob.remember_search(words("alpha")).await.unwrap();
    bob.remember_search(SearchQueryView::default())
        .await
        .unwrap();
    let texts = |list: Vec<SearchQueryView>| list.into_iter().map(|q| q.text).collect::<Vec<_>>();
    eventually(
        "the recent searches, newest first, on the watch",
        || async {
            delivered(&bob_device, &recent_watch.id)
                .last()
                .and_then(|r| match r {
                    LiveResult::RecentSearches(list) => {
                        (texts(list.clone()) == ["alpha", "beta"]).then_some(())
                    }
                    _ => None,
                })
        },
    )
    .await;
    assert_eq!(
        texts(bob.recent_searches().await.unwrap()),
        ["alpha", "beta"]
    );
    for i in 0..25 {
        bob.remember_search(words(&format!("q{i}"))).await.unwrap();
    }
    let recent = texts(bob.recent_searches().await.unwrap());
    assert_eq!(recent.len(), 20);
    assert_eq!(recent[0], "q24");
    assert_eq!(recent[19], "q5");
    settled(&bob).await;
    assert!(ada.recent_searches().await.unwrap().is_empty());

    // Offline: search says so; the switcher shows what the device holds.
    route.cut();
    offline(&bob).await;
    assert!(matches!(
        bob.search(words("launch"), 0, 10).await,
        Err(ClientError::Network(_))
    ));
    let items: Vec<_> = bob
        .switcher("launch")
        .await
        .unwrap()
        .into_iter()
        .map(|i| (i.kind, i.id))
        .collect();
    assert_eq!(
        items,
        [
            (SwitcherKind::Container, launch.clone()),
            (SwitcherKind::SavedSearch, id.clone())
        ]
    );
    route.restore();
    live(&bob).await;

    bob.delete_saved_search(&id).await.unwrap();
    bob.clear_recent_searches().await.unwrap();
    settled(&bob).await;
    assert!(bob.saved_searches().await.unwrap().is_empty());
    assert!(bob.recent_searches().await.unwrap().is_empty());
}

/// Makes the compaction jobs due, so the server merges documents' edits, and indexes their
/// words, now rather than in 30 seconds.
async fn compact_now(w: &common::World) {
    let pool = sqlx::PgPool::connect(&w.config.database_url).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('coldline.jobs', 'worker', true)")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE jobs SET run_at = now() WHERE kind = 'compact_document' AND NOT parked")
        .execute(&mut *tx)
        .await
        .unwrap();
    // The workers sleep until the job's old time unless told the queue changed.
    sqlx::query("SELECT pg_notify($1, '')")
        .bind(scribant_store::JOBS_CHANNEL)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// What `account` finds for `text`: each result's id.
async fn finds(account: &scribant_client_core::Account, text: &str) -> Vec<String> {
    let mut ids: Vec<String> = account
        .search(words(text), 0, 50)
        .await
        .unwrap()
        .hits
        .into_iter()
        .map(|h| h.id)
        .collect();
    ids.sort();
    ids
}

/// Phase 2 step 15 (spec 6.4, 8.6, 8.11, decision 0114): search finds a document by its words
/// and its comments, a file by its text, and an issue by its key, as they change; only those
/// who may view them find them, and they find them once given access.
#[tokio::test]
async fn documents_files_and_issues_are_found_by_their_words_comments_text_and_keys() {
    let w = world().await;
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob_id: PrincipalId = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user;
    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let ada = enrol(&w, &ada_client, w.server.addr(), &w.ada_code, w.ada.actor()).await;
    let bob_device = Device::new(&w);
    let bob_client = bob_device.start();
    let bob = enrol(&w, &bob_client, w.server.addr(), &bob_code, bob_id).await;
    live(&ada).await;
    live(&bob).await;
    eventually("Ada's directory", || async {
        ada.directory().await.unwrap().map(|_| ())
    })
    .await;

    // An open space Bob is in, and a restricted one he is not.
    let platform = ada.create_space("Platform", None, false).await.unwrap();
    let board = ada.create_space("Board", None, true).await.unwrap();
    let markdown = scribant_client_core::exchange::Format::Markdown;
    let plan = ada
        .import_document(
            &platform,
            "Harbour plan",
            markdown,
            b"The lighthouse keeper starts in March.".to_vec(),
        )
        .await
        .unwrap();
    let minutes = ada
        .import_document(
            &board,
            "Minutes",
            markdown,
            b"The lighthouse budget doubles.".to_vec(),
        )
        .await
        .unwrap();
    let bugs = ada
        .create_issue_list(&platform, "Bugs", "BUG", None, Vec::new())
        .await
        .unwrap();
    let radio = ada
        .file_issue(&bugs, &serde_json::json!({ "title": "Pilot boat radio" }))
        .await
        .unwrap();
    let vault = ada
        .create_issue_list(&board, "Security", "SEC", None, Vec::new())
        .await
        .unwrap();
    let codes = ada
        .file_issue(
            &vault,
            &serde_json::json!({ "title": "Rotate the vault codes" }),
        )
        .await
        .unwrap();
    // A file of plain text in each space, whose text the server reads.
    let mut logs = Vec::new();
    for (space, name) in [(&platform, "keeper.txt"), (&board, "audit.txt")] {
        let source = w.dir.join(name);
        std::fs::write(&source, format!("Foghorn checks for {name}")).unwrap();
        ada.upload_file(space, source.to_str().unwrap(), None)
            .await
            .unwrap();
        let file = eventually("the file to arrive", || async {
            ada.children(space, false)
                .await
                .unwrap()
                .into_iter()
                .find(|o| o.type_name == "coldline.files.file" && o.body["name"] == name)
                .map(|o| o.id)
        })
        .await;
        logs.push(file);
    }
    logs.sort();
    settled(&ada).await;
    compact_now(&w).await;

    // The documents' words, once merged: Ada finds both, Bob the one he may view.
    let both = {
        let mut v = vec![plan.clone(), minutes.clone()];
        v.sort();
        v
    };
    eventually("Ada to find both documents by their words", || async {
        (finds(&ada, "lighthouse").await == both).then_some(())
    })
    .await;
    assert_eq!(finds(&bob, "lighthouse").await, std::slice::from_ref(&plan));
    // Issues by their keys, once numbered.
    eventually("Ada to find each issue by its key", || async {
        (finds(&ada, "BUG-1").await == [radio.clone()]
            && finds(&ada, "SEC-1").await == [codes.clone()])
        .then_some(())
    })
    .await;
    assert_eq!(finds(&bob, "BUG-1").await, std::slice::from_ref(&radio));
    assert!(finds(&bob, "SEC-1").await.is_empty());
    // Files by their text, once read.
    eventually("Ada to find both files by their text", || async {
        (finds(&ada, "foghorn").await == logs).then_some(())
    })
    .await;
    let keeper = finds(&bob, "foghorn").await;
    assert_eq!(keeper.len(), 1);
    assert!(logs.contains(&keeper[0]));

    // A comment: its document is found by its words, for those who may view it.
    ada.post_document_comment(
        &plan,
        &scribant_model::ObjectId::generate().to_string(),
        "Ask the pilots about the tides",
        Some("starts"),
        None,
        &[],
    )
    .await
    .unwrap();
    ada.post_document_comment(
        &minutes,
        &scribant_model::ObjectId::generate().to_string(),
        "The tides cost us last year",
        Some("doubles"),
        None,
        &[],
    )
    .await
    .unwrap();
    settled(&ada).await;
    eventually("Bob to find the plan by its comment", || async {
        (finds(&bob, "tides").await == [plan.clone()]).then_some(())
    })
    .await;

    // Bob is given the board: he finds its document and issue too.
    ada.grant(&board, &bob_id.to_string(), "coldline.viewer")
        .await
        .unwrap();
    settled(&ada).await;
    eventually(
        "Bob to find the board's document, issue and file",
        || async {
            (finds(&bob, "lighthouse").await == both
                && finds(&bob, "SEC-1").await == [codes.clone()]
                && finds(&bob, "foghorn").await == logs)
                .then_some(())
        },
    )
    .await;
}
