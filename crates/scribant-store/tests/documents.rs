//! Collaborative documents' content (spec 4.6, 5.8, decision 0107), against a real PostgreSQL:
//! updates need `edit`, reading needs `view`, and a job merges updates into a snapshot.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    missing_docs,
    reason = "tests"
)]

mod common;

use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use common::{World, world};
use scribant_docs::Document;
use scribant_model::{ObjectId, RoleName};
use scribant_store::{DocumentUpdates, JobKind, NewObject, PermissionContext, StoreError};
use serde_json::json;
use uuid::Uuid;
use yrs::{ReadTxn as _, Text as _, Transact as _, XmlFragment as _, XmlTextPrelim};

const LEASE: Duration = Duration::from_mins(1);

fn role(name: &str) -> RoleName {
    name.parse().unwrap()
}

/// Ada's world with a document in its space, and Bob (an editor), Cleo (a viewer) and Dan
/// (nobody to it).
async fn setup() -> (
    World,
    ObjectId,
    PermissionContext,
    PermissionContext,
    PermissionContext,
) {
    let w = world().await;
    let doc = w
        .store
        .create(
            &w.ctx,
            NewObject::new(
                scribant_model::builtin::document(),
                w.space,
                json!({ "title": "Plan" }),
            ),
        )
        .await
        .unwrap();
    let mut people = Vec::new();
    for (name, r) in [
        ("Bob", Some("coldline.editor")),
        ("Cleo", Some("coldline.viewer")),
        ("Dan", None),
    ] {
        let user = w.store.create_user(&w.ctx, name).await.unwrap();
        if let Some(r) = r {
            w.store
                .grant(&w.ctx, doc.id, user, &role(r), None, None)
                .await
                .unwrap();
        }
        people.push(w.ctx_as(user));
    }
    let [bob, cleo, dan] = people.try_into().unwrap();
    (w, doc.id, bob, cleo, dan)
}

/// An edit to `replica`: a new paragraph of `text`, as the update the editor would send.
fn typed(replica: &Document, text: &str) -> Vec<u8> {
    let doc = replica.doc().unwrap();
    let fragment = doc.get_or_insert_xml_fragment(scribant_docs::FRAGMENT);
    let before = doc.transact().state_vector();
    {
        let mut txn = doc.transact_mut();
        let at = fragment.len(&txn);
        let node = fragment.insert(&mut txn, at, XmlTextPrelim::new(""));
        node.insert(&mut txn, 0, text);
    }
    doc.transact().encode_diff_v1(&before)
}

async fn content(w: &World, ctx: &PermissionContext, doc: ObjectId) -> String {
    let state = w.store.document_state(ctx, doc).await.unwrap();
    Document::from_updates(state.parts.iter().map(Vec::as_slice))
        .unwrap()
        .xml()
        .unwrap()
}

/// Makes every job due now.
async fn make_all_due(w: &World) {
    let pool = w.raw().await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('coldline.jobs', 'worker', true)")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE jobs SET run_at = now() - interval '1 second', lease = NULL, leased_until = NULL WHERE NOT parked")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// Runs every due job until none is left, and returns the compactions among them.
async fn run_jobs(w: &World) -> Vec<JobKind> {
    make_all_due(w).await;
    let mut compactions = Vec::new();
    while let Some(job) = w.store.claim_job(LEASE).await.unwrap() {
        if matches!(job.kind, JobKind::CompactDocument { .. }) {
            compactions.push(job.kind.clone());
        }
        // Files, mail, apps and push run in the server's workers, not the store.
        if !job.kind.is_for_files()
            && !job.kind.is_for_mail()
            && !job.kind.is_for_apps()
            && !job.kind.is_for_push()
        {
            w.store.run_job(&job).await.unwrap();
        }
        assert!(w.store.finish_job(&job).await.unwrap());
    }
    compactions
}

#[tokio::test]
async fn a_new_document_is_empty_and_its_editors_add_to_it() {
    let (w, doc, bob, cleo, _) = setup().await;
    let state = w.store.document_state(&cleo, doc).await.unwrap();
    assert_eq!(state.upto, 0);
    assert!(!state.editable);
    assert!(w.store.document_state(&bob, doc).await.unwrap().editable);
    assert_eq!(content(&w, &cleo, doc).await, "");

    let replica = Document::new();
    let session = Uuid::now_v7();
    let one = w
        .store
        .add_document_update(&bob, doc, session, &typed(&replica, "first"))
        .await
        .unwrap();
    let two = w
        .store
        .add_document_update(&w.ctx, doc, Uuid::now_v7(), &typed(&replica, "second"))
        .await
        .unwrap();
    assert_eq!((one, two), (1, 2));
    assert_eq!(content(&w, &cleo, doc).await, replica.xml().unwrap());

    let DocumentUpdates::Updates(after) = w.store.document_updates(&cleo, doc, 1).await.unwrap()
    else {
        panic!("nothing has been compacted");
    };
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].n, 2);
    let DocumentUpdates::Updates(all) = w.store.document_updates(&cleo, doc, 0).await.unwrap()
    else {
        panic!("nothing has been compacted");
    };
    assert_eq!(all[0].session, session);
}

#[tokio::test]
async fn a_viewer_cannot_add_and_a_stranger_cannot_read() {
    let (w, doc, _, cleo, dan) = setup().await;
    let update = typed(&Document::new(), "not allowed");
    let refused = w
        .store
        .add_document_update(&cleo, doc, Uuid::now_v7(), &update)
        .await;
    assert!(
        matches!(refused, Err(StoreError::Forbidden { .. })),
        "{refused:?}"
    );
    let refused = w
        .store
        .add_document_update(&dan, doc, Uuid::now_v7(), &update)
        .await;
    assert!(
        matches!(refused, Err(StoreError::NotFound(_))),
        "{refused:?}"
    );
    assert!(matches!(
        w.store.document_state(&dan, doc).await,
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        w.store.document_updates(&dan, doc, 0).await,
        Err(StoreError::NotFound(_))
    ));
    // Nothing was stored.
    assert_eq!(w.store.document_state(&w.ctx, doc).await.unwrap().upto, 0);
}

#[tokio::test]
async fn refuses_what_is_not_an_update_and_what_is_not_a_document() {
    let (w, doc, bob, _, _) = setup().await;
    let refused = w
        .store
        .add_document_update(&bob, doc, Uuid::now_v7(), &[0xff; 12])
        .await;
    assert!(
        matches!(refused, Err(StoreError::DocumentRefused(_))),
        "{refused:?}"
    );
    let not_a_doc = w.store.document_state(&w.ctx, w.space).await;
    assert!(
        matches!(not_a_doc, Err(StoreError::DocumentRefused(_))),
        "{not_a_doc:?}"
    );
}

#[tokio::test]
async fn a_trashed_document_takes_no_updates() {
    let (w, doc, bob, _, _) = setup().await;
    let version = w.store.get(&w.ctx, doc).await.unwrap().version;
    w.store.trash(&w.ctx, doc, version).await.unwrap();
    assert!(!w.store.document_state(&bob, doc).await.unwrap().editable);
    let refused = w
        .store
        .add_document_update(&bob, doc, Uuid::now_v7(), &typed(&Document::new(), "x"))
        .await;
    assert!(
        matches!(refused, Err(StoreError::NotLive { .. })),
        "{refused:?}"
    );
}

#[tokio::test]
async fn compaction_merges_updates_and_makes_the_next_version() {
    let (w, doc, bob, cleo, _) = setup().await;
    let before = w.store.get(&w.ctx, doc).await.unwrap();
    let replica = Document::new();
    for text in ["one", "two", "three"] {
        w.store
            .add_document_update(&bob, doc, Uuid::now_v7(), &typed(&replica, text))
            .await
            .unwrap();
    }
    // One job for the three.
    let compactions = run_jobs(&w).await;
    assert_eq!(
        compactions,
        vec![JobKind::CompactDocument {
            document: doc,
            after: 0
        }]
    );
    let state = w.store.document_state(&cleo, doc).await.unwrap();
    assert_eq!(state.parts.len(), 1, "only the snapshot is left");
    assert_eq!(state.upto, 3);
    assert_eq!(content(&w, &cleo, doc).await, replica.xml().unwrap());
    // A session that had read up to 1 has to read the whole state again.
    assert!(matches!(
        w.store.document_updates(&cleo, doc, 1).await.unwrap(),
        DocumentUpdates::Compacted
    ));
    assert!(matches!(
        w.store.document_updates(&cleo, doc, 3).await.unwrap(),
        DocumentUpdates::Updates(u) if u.is_empty()
    ));

    // The document's next version: modified by its last editor, with an edit in its history.
    let after = w.store.get(&w.ctx, doc).await.unwrap();
    assert_eq!(after.version, before.version + 1);
    assert_eq!(after.modified_by, bob.actor());
    assert_eq!(after.body, before.body);
    let history = w.store.history(&w.ctx, doc).await.unwrap();
    let (_, change, changes) = history.last().unwrap();
    assert_eq!(change, "update");
    assert_eq!(
        changes["content"]["editors"],
        json!([bob.actor().to_string()])
    );
    // With the version's snapshot, which shows it as it was once more is written.
    let snapshot = BASE64
        .decode(changes["content"]["snapshot"].as_str().unwrap())
        .unwrap();
    let three = replica.xml().unwrap();

    // The next update queues the next snapshot, after this one.
    let four = w
        .store
        .add_document_update(&bob, doc, Uuid::now_v7(), &typed(&replica, "four"))
        .await
        .unwrap();
    assert_eq!(four, 4);
    assert_eq!(
        run_jobs(&w).await,
        vec![JobKind::CompactDocument {
            document: doc,
            after: 3
        }]
    );
    assert_eq!(content(&w, &cleo, doc).await, replica.xml().unwrap());
    assert_eq!(
        w.store.get(&w.ctx, doc).await.unwrap().version,
        before.version + 2
    );
    let state = w.store.document_state(&cleo, doc).await.unwrap();
    let now = Document::from_updates(state.parts.iter().map(Vec::as_slice)).unwrap();
    assert!(now.xml().unwrap().contains("four"));
    assert_eq!(now.at(&snapshot).unwrap().xml().unwrap(), three);
}

#[tokio::test]
async fn a_commenter_may_only_comment_and_suggest() {
    let (w, doc, bob, cleo, _) = setup().await;
    let flo = w.store.create_user(&w.ctx, "Flo").await.unwrap();
    w.store
        .grant(&w.ctx, doc, flo, &role("coldline.commenter"), None, None)
        .await
        .unwrap();
    let flo = w.ctx_as(flo);
    let replica = Document::new();
    w.store
        .add_document_update(
            &bob,
            doc,
            Uuid::now_v7(),
            &typed(&replica, "We freeze on Tuesday."),
        )
        .await
        .unwrap();

    // Flo may comment but not edit: her session says so.
    let state = w.store.document_state(&flo, doc).await.unwrap();
    assert!(!state.editable && state.commentable);
    let viewer = w.store.document_state(&cleo, doc).await.unwrap();
    assert!(!viewer.editable && !viewer.commentable);
    let bobs = w.store.document_state(&bob, doc).await.unwrap();
    assert!(bobs.editable && bobs.commentable);

    // A comment mark is taken; so are words she suggests.
    let theirs = Document::from_updates(state.parts.iter().map(Vec::as_slice)).unwrap();
    let marked = edit_first(&theirs, |txn, text| {
        text.format(txn, 3, 6, mark("comment--AbCdEf12", "c1", None));
    });
    w.store
        .add_document_update(&flo, doc, Uuid::now_v7(), &marked)
        .await
        .unwrap();
    let suggested = edit_first(&theirs, |txn, text| {
        text.insert_with_attributes(
            txn,
            10,
            "on Monday or ",
            mark("insertion", "s1", Some(&flo.actor().to_string())),
        );
    });
    w.store
        .add_document_update(&flo, doc, Uuid::now_v7(), &suggested)
        .await
        .unwrap();
    // Typing, or suggesting as Bob, is refused, and nothing is stored. Each is made from what
    // the server holds, so that it is refused for what it does.
    let held = theirs.encode().unwrap();
    let fresh = || Document::from_updates([held.as_slice()]).unwrap();
    for refused in [
        edit_first(&fresh(), |txn, text| text.insert(txn, 0, "Note: ")),
        edit_first(&fresh(), |txn, text| {
            text.insert_with_attributes(
                txn,
                0,
                "Bob says ",
                mark("insertion", "s2", Some(&bob.actor().to_string())),
            );
        }),
    ] {
        let error = w
            .store
            .add_document_update(&flo, doc, Uuid::now_v7(), &refused)
            .await
            .unwrap_err();
        assert!(matches!(error, StoreError::DocumentRefused(_)), "{error}");
    }
    let shown = Document::from_updates(
        w.store
            .document_state(&w.ctx, doc)
            .await
            .unwrap()
            .parts
            .iter()
            .map(Vec::as_slice),
    )
    .unwrap();
    assert_eq!(shown.comments().unwrap()["c1"], "freeze");
    assert_eq!(shown.suggestions().unwrap().len(), 1);
    assert!(!shown.xml().unwrap().contains("Note:"));
    assert!(!shown.xml().unwrap().contains("Bob says"));
    // A viewer still cannot add even a comment.
    let error = w
        .store
        .add_document_update(&cleo, doc, Uuid::now_v7(), &marked)
        .await
        .unwrap_err();
    assert!(matches!(error, StoreError::Forbidden { .. }), "{error}");
}

/// A mark, as Tiptap's binding writes it.
fn mark(name: &str, id: &str, by: Option<&str>) -> yrs::types::Attrs {
    let mut fields = std::collections::HashMap::new();
    fields.insert("id".to_owned(), yrs::Any::from(id));
    if let Some(by) = by {
        fields.insert("by".to_owned(), yrs::Any::from(by));
    }
    let mut attrs = yrs::types::Attrs::new();
    attrs.insert(name.into(), yrs::Any::Map(std::sync::Arc::new(fields)));
    attrs
}

/// An edit to the first paragraph's text of `replica`, as an update.
fn edit_first(
    replica: &Document,
    f: impl FnOnce(&mut yrs::TransactionMut, &yrs::XmlTextRef),
) -> Vec<u8> {
    let doc = replica.doc().unwrap();
    let fragment = doc.get_or_insert_xml_fragment(scribant_docs::FRAGMENT);
    let before = doc.transact().state_vector();
    {
        let mut txn = doc.transact_mut();
        let Some(yrs::XmlOut::Text(text)) = fragment.get(&txn, 0) else {
            panic!("no paragraph");
        };
        f(&mut txn, &text);
    }
    doc.transact().encode_diff_v1(&before)
}

#[tokio::test]
async fn a_purged_document_takes_its_content_with_it() {
    let (w, doc, bob, _, _) = setup().await;
    w.store
        .add_document_update(&bob, doc, Uuid::now_v7(), &typed(&Document::new(), "gone"))
        .await
        .unwrap();
    let raw = w.raw().await;
    let mut tx = raw.begin().await.unwrap();
    sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
        .bind(w.ctx.org().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    // As a purge does: its history and grants go first.
    for sql in [
        "DELETE FROM object_versions WHERE object_id = $1",
        "DELETE FROM grants WHERE object_id = $1",
        "DELETE FROM objects WHERE id = $1",
    ] {
        sqlx::query(sql)
            .bind(doc.as_uuid())
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let org = w.ctx.org();
    assert_eq!(
        w.count_in(org, "SELECT count(*) AS n FROM documents").await,
        0
    );
    assert_eq!(
        w.count_in(org, "SELECT count(*) AS n FROM document_updates")
            .await,
        0
    );
}

/// An update adding a paragraph that mentions `who`, as the editor would send it.
fn mentioning(who: &[&PermissionContext]) -> Vec<u8> {
    let mut content = vec![json!({ "type": "text", "text": "Over to " })];
    for person in who {
        content.push(json!({ "type": "mention", "attrs": { "kind": "user", "id": person.actor().to_string(), "label": "someone" } }));
        content.push(json!({ "type": "text", "text": " " }));
    }
    scribant_docs::update_from_rich_text(
        &json!({ "type": "doc", "content": [{ "type": "paragraph", "content": content }] }),
    )
    .unwrap()
}

/// How many mention notifications `who` holds about `doc`.
async fn mentions_of(w: &World, who: &PermissionContext, doc: ObjectId) -> usize {
    w.store
        .annotations(who, doc)
        .await
        .unwrap()
        .into_iter()
        .filter(|a| {
            a.kind == scribant_model::builtin::notification()
                && a.holder == Some(who.actor())
                && a.value["trigger"] == json!("mention")
        })
        .count()
}

/// Decision 0114: those newly mentioned in a document's words are told once its edits are
/// merged, as by its last editor; those who cannot view it, the editor, and those mentioned
/// before are not.
#[tokio::test]
async fn compaction_tells_those_newly_mentioned() {
    let (w, doc, bob, cleo, dan) = setup().await;
    w.store
        .add_document_update(&bob, doc, Uuid::now_v7(), &mentioning(&[&cleo, &dan, &bob]))
        .await
        .unwrap();
    // Nothing is told while the edit waits to be merged.
    assert_eq!(mentions_of(&w, &cleo, doc).await, 0);
    run_jobs(&w).await;
    assert_eq!(mentions_of(&w, &cleo, doc).await, 1);
    assert_eq!(mentions_of(&w, &bob, doc).await, 0, "not of his own words");
    // Dan cannot view it, so holds nothing about it.
    assert!(w.store.annotations(&dan, doc).await.is_err());

    // Cleo again and Ada for the first time: only Ada is told.
    w.store
        .add_document_update(&bob, doc, Uuid::now_v7(), &mentioning(&[&cleo, &w.ctx]))
        .await
        .unwrap();
    run_jobs(&w).await;
    assert_eq!(mentions_of(&w, &cleo, doc).await, 1);
    assert_eq!(mentions_of(&w, &w.ctx, doc).await, 1);
}
