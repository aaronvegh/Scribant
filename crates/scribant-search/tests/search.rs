//! Search, by example (Phase 1 step 9, decision 0035), against a real PostgreSQL: words in
//! titles and text, the filters, paging, snippets, the trash, a restricted space, a grant
//! removed a moment ago, a disabled user, the background indexer, and an index rebuilt from
//! PostgreSQL.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::time::Duration;

use common::{World, boxed, note, world};
use scribant_model::ObjectId;
use scribant_search::{Order, Page, Request, Search, SearchError};
use scribant_store::PermissionContext;
use serde_json::json;

fn request(text: &str) -> Request {
    Request {
        text: text.into(),
        limit: 50,
        ..Request::default()
    }
}

fn ids(page: &Page) -> Vec<ObjectId> {
    page.hits.iter().map(|h| h.object.id).collect()
}

async fn found(search: &Search, ctx: &PermissionContext, r: &Request) -> Vec<ObjectId> {
    let mut all = Vec::new();
    let mut r = r.clone();
    loop {
        let page = search.query(ctx, &r).await.unwrap();
        all.extend(ids(&page));
        match page.next {
            Some(next) => r.after = next,
            None => return all,
        }
    }
}

fn sorted(mut v: Vec<ObjectId>) -> Vec<ObjectId> {
    v.sort();
    v
}

async fn setup() -> (World, Search, tempfile::TempDir) {
    let w = world().await;
    let dir = tempfile::tempdir().unwrap();
    let search = Search::new(w.store.clone(), dir.path()).unwrap();
    (w, search, dir)
}

#[tokio::test]
async fn words_match_titles_and_text_and_nothing_else() {
    let (w, search, _dir) = setup().await;
    let launch = note(
        &w,
        &w.ada,
        w.space,
        "Launch plan",
        "Ship the café on Friday",
    )
    .await;
    let other = note(&w, &w.ada, w.space, "Retro", "What went well").await;
    w.store
        .update(
            &w.ada,
            other.id,
            other.version,
            json!({ "secret": "launch codes" }),
        )
        .await
        .unwrap();
    search.catch_up(w.ada.org()).await.unwrap();

    // Every word must match; case and accents do not matter; the last word may be a prefix.
    assert_eq!(
        ids(&search.query(&w.ada, &request("launch")).await.unwrap()),
        [launch.id]
    );
    assert_eq!(
        ids(&search.query(&w.ada, &request("CAFE friday")).await.unwrap()),
        [launch.id]
    );
    assert_eq!(
        ids(&search.query(&w.ada, &request("ship fri")).await.unwrap()),
        [launch.id]
    );
    assert!(
        search
            .query(&w.ada, &request("ship retro"))
            .await
            .unwrap()
            .hits
            .is_empty()
    );
    // A field not marked searchable is not searched.
    assert!(
        search
            .query(&w.ada, &request("codes"))
            .await
            .unwrap()
            .hits
            .is_empty()
    );
    // Formatting and node names are not words.
    assert!(
        search
            .query(&w.ada, &request("paragraph"))
            .await
            .unwrap()
            .hits
            .is_empty()
    );

    // The title is shown, and the snippet marks what matched in the text.
    let page = search.query(&w.ada, &request("friday")).await.unwrap();
    let hit = &page.hits[0];
    assert_eq!(hit.title.as_deref(), Some("Launch plan"));
    let marked: Vec<&str> = hit
        .snippet
        .iter()
        .filter(|s| s.highlighted)
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(marked, ["Friday"]);
    // A word begun is marked where it is, as is one written whole beside it; the words show.
    for (typed, expected) in [
        ("fri", vec!["Friday"]),
        ("ship fri", vec!["Ship", "Friday"]),
    ] {
        let page = search.query(&w.ada, &request(typed)).await.unwrap();
        let snippet = &page.hits[0].snippet;
        let text: String = snippet.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(text, "Ship the café on Friday", "{typed}");
        let marked: Vec<&str> = snippet
            .iter()
            .filter(|s| s.highlighted)
            .map(|s| s.text.as_str())
            .collect();
        assert_eq!(marked, expected, "{typed}");
    }

    // Titles only, as the quick switcher asks.
    let titles = Request {
        titles_only: true,
        ..request("lau")
    };
    assert_eq!(
        ids(&search.query(&w.ada, &titles).await.unwrap()),
        [launch.id]
    );
    let titles = Request {
        titles_only: true,
        ..request("friday")
    };
    assert!(search.query(&w.ada, &titles).await.unwrap().hits.is_empty());

    // A change is found once indexed, and what it replaced is not.
    w.store
        .update(
            &w.ada,
            launch.id,
            launch.version,
            json!({ "title": "Landing plan" }),
        )
        .await
        .unwrap();
    search.catch_up(w.ada.org()).await.unwrap();
    assert!(
        search
            .query(&w.ada, &titles_for("launch"))
            .await
            .unwrap()
            .hits
            .is_empty()
    );
    assert_eq!(
        ids(&search.query(&w.ada, &request("landing")).await.unwrap()),
        [launch.id]
    );
}

fn titles_for(text: &str) -> Request {
    Request {
        titles_only: true,
        ..request(text)
    }
}

#[tokio::test]
async fn filters_narrow_and_pages_cover_everything_once() {
    let (w, search, _dir) = setup().await;
    // Ben may edit Engineering, and searches it.
    w.store
        .grant(
            &w.ada,
            w.space,
            w.ben.actor(),
            &"coldline.editor".parse().unwrap(),
            None,
            None,
        )
        .await
        .unwrap();
    let inner = boxed(&w, &w.ada, w.space, "Inner").await;
    let mine = note(&w, &w.ada, inner.id, "Report one", "weekly").await;
    let bens = note(&w, &w.ben, w.space, "Report two", "weekly").await;
    let done = note(&w, &w.ada, w.space, "Report three", "weekly").await;
    w.store
        .transition(&w.ada, done.id, done.version, "done")
        .await
        .unwrap();
    search.catch_up(w.ada.org()).await.unwrap();
    let all = request("report");

    let within = Request {
        within: Some(inner.id),
        ..all.clone()
    };
    assert_eq!(
        ids(&search.query(&w.ben, &within).await.unwrap()),
        [mine.id]
    );
    let by_ben = Request {
        author: Some(w.ben.actor()),
        ..all.clone()
    };
    assert_eq!(
        ids(&search.query(&w.ben, &by_ben).await.unwrap()),
        [bens.id]
    );
    let done_only = Request {
        states: vec!["done".into()],
        ..all.clone()
    };
    assert_eq!(
        ids(&search.query(&w.ben, &done_only).await.unwrap()),
        [done.id]
    );
    let boxes = Request {
        types: vec!["test.box".parse().unwrap()],
        ..request("")
    };
    assert_eq!(
        ids(&search.query(&w.ben, &boxes).await.unwrap()),
        [inner.id]
    );
    let future = Request {
        modified_from: Some(time::OffsetDateTime::now_utc() + Duration::from_hours(1)),
        ..all.clone()
    };
    assert!(search.query(&w.ben, &future).await.unwrap().hits.is_empty());
    let past = Request {
        modified_to: Some(time::OffsetDateTime::now_utc() + Duration::from_hours(1)),
        ..all.clone()
    };
    assert_eq!(search.query(&w.ben, &past).await.unwrap().hits.len(), 3);
    let attached = Request {
        has_attachment: true,
        ..all.clone()
    };
    assert!(
        search
            .query(&w.ben, &attached)
            .await
            .unwrap()
            .hits
            .is_empty()
    );

    // Newest first.
    let newest = Request {
        order: Order::Newest,
        ..all.clone()
    };
    assert_eq!(
        ids(&search.query(&w.ben, &newest).await.unwrap()),
        [done.id, bens.id, mine.id]
    );

    // Pages of one cover everything, once.
    let one = Request {
        limit: 1,
        order: Order::Newest,
        ..all.clone()
    };
    assert_eq!(
        found(&search, &w.ben, &one).await,
        [done.id, bens.id, mine.id]
    );

    // Requests too large are refused.
    for bad in [
        Request {
            limit: 0,
            ..all.clone()
        },
        Request {
            limit: 51,
            ..all.clone()
        },
        request(&"x".repeat(501)),
        request(&vec!["w"; 33].join(" ")),
    ] {
        assert!(matches!(
            search.query(&w.ben, &bad).await,
            Err(SearchError::Invalid(_))
        ));
    }
}

#[tokio::test]
async fn only_what_the_searcher_can_view_is_found_even_before_the_index_catches_up() {
    let (w, search, _dir) = setup().await;
    w.store
        .grant(
            &w.ada,
            w.space,
            w.ben.actor(),
            &"coldline.viewer".parse().unwrap(),
            None,
            None,
        )
        .await
        .unwrap();
    let open = note(&w, &w.ada, w.space, "Budget open", "numbers").await;
    let restricted = w
        .store
        .create(&w.ada, {
            // Restricted, so only the test's own grants reach it: an open space
            // would also give All Members Contributor (decision 0061).
            let mut new = scribant_store::NewObject::new(
                "coldline.space".parse().unwrap(),
                w.root,
                json!({ "name": "Board" }),
            );
            new.inherits = false;
            new
        })
        .await
        .unwrap();
    let restricted = w
        .store
        .set_inherits(&w.ada, restricted.id, restricted.version, false, false)
        .await
        .unwrap();
    let secret = note(&w, &w.ada, restricted.id, "Budget secret", "numbers").await;
    search.catch_up(w.ada.org()).await.unwrap();
    let budget = request("budget");

    assert_eq!(
        sorted(ids(&search.query(&w.ada, &budget).await.unwrap())),
        sorted(vec![open.id, secret.id])
    );
    assert_eq!(
        ids(&search.query(&w.ben, &budget).await.unwrap()),
        [open.id]
    );

    // The Reviewers are given the space: Ben finds the note.
    let grant = w
        .store
        .grant(
            &w.ada,
            restricted.id,
            w.reviewers,
            &"coldline.viewer".parse().unwrap(),
            None,
            None,
        )
        .await
        .unwrap();
    search.catch_up(w.ada.org()).await.unwrap();
    assert_eq!(
        sorted(ids(&search.query(&w.ben, &budget).await.unwrap())),
        sorted(vec![open.id, secret.id])
    );

    // The grant is removed, and the index has not caught up: Ben no longer finds it.
    w.store.revoke(&w.ada, grant.id).await.unwrap();
    assert_eq!(
        ids(&search.query(&w.ben, &budget).await.unwrap()),
        [open.id]
    );
    // Nor once it has.
    search.catch_up(w.ada.org()).await.unwrap();
    assert_eq!(
        ids(&search.query(&w.ben, &budget).await.unwrap()),
        [open.id]
    );

    // Moved into the restricted space before the index knows: gone for Ben at once.
    let moved = w
        .store
        .move_object(&w.ada, open.id, open.version, restricted.id)
        .await
        .unwrap();
    assert!(search.query(&w.ben, &budget).await.unwrap().hits.is_empty());
    search.catch_up(w.ada.org()).await.unwrap();
    assert!(search.query(&w.ben, &budget).await.unwrap().hits.is_empty());

    // Trashed objects are found only when asked for.
    w.store
        .trash(&w.ada, moved.id, moved.version)
        .await
        .unwrap();
    search.catch_up(w.ada.org()).await.unwrap();
    assert_eq!(
        ids(&search.query(&w.ada, &budget).await.unwrap()),
        [secret.id]
    );
    let with_trash = Request {
        include_trashed: true,
        ..budget.clone()
    };
    assert_eq!(
        search.query(&w.ada, &with_trash).await.unwrap().hits.len(),
        2
    );

    // A disabled user finds nothing.
    w.store
        .set_user_active(&w.ada, w.cy.actor(), false)
        .await
        .unwrap();
    assert!(matches!(
        search.query(&w.cy, &budget).await,
        Err(SearchError::NotMember)
    ));
}

#[tokio::test]
async fn the_index_is_kept_up_to_date_in_the_background_and_rebuilds_from_postgresql() {
    let (w, search, dir) = setup().await;
    let (stop, stopping) = tokio::sync::watch::channel(false);
    let task = search.start(stopping).await.unwrap();
    let first = note(&w, &w.ada, w.space, "Quarterly review", "numbers").await;
    let review = request("quarterly");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        if ids(&search.query(&w.ada, &review).await.unwrap()) == [first.id] {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the indexer did not catch up"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    stop.send_replace(true);
    task.await.unwrap();

    // Built again from PostgreSQL, it finds the same.
    let second = note(&w, &w.ada, w.space, "Quarterly plan", "numbers").await;
    search.catch_up(w.ada.org()).await.unwrap();
    let before = sorted(found(&search, &w.ada, &review).await);
    assert_eq!(before, sorted(vec![first.id, second.id]));
    search.forget(w.ada.org()).await.unwrap();
    assert!(!dir.path().join(w.ada.org().to_string()).exists());
    assert_eq!(sorted(found(&search, &w.ada, &review).await), before);

    // An index from another version of the schema is built again, not trusted.
    let fresh = Search::new(w.store.clone(), dir.path()).unwrap();
    let meta = dir.path().join(w.ada.org().to_string()).join("meta.json");
    let text = std::fs::read_to_string(&meta).unwrap();
    std::fs::write(&meta, text.replace("\\\"schema\\\":1", "\\\"schema\\\":0")).unwrap();
    drop(search);
    assert_eq!(sorted(found(&fresh, &w.ada, &review).await), before);
}
