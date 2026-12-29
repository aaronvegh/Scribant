//! Annotations that fall due (decision 0056), against a real PostgreSQL: setting one with a
//! due time queues a call to its app for then, for that version; changing or clearing it
//! leaves the old call with nothing to do; and an app tells the person it acts for what they
//! asked to hear, however quiet they made the place.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "tests"
)]

mod common;

use std::time::Duration;

use common::{World, world};
use scribant_model::{Annotation, Namespace, ObjectId, builtin};
use scribant_store::{JobKind, NewObject, PermissionContext, Remind, Store, StoreError};
use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

const LEASE: Duration = Duration::from_mins(1);

fn text(words: &str) -> serde_json::Value {
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": words }] }] })
}

fn chat(ctx: &PermissionContext) -> PermissionContext {
    let app: Namespace = builtin::CHAT_APP.parse().unwrap();
    PermissionContext::for_app(ctx.org(), ctx.actor(), app)
}

fn at(t: OffsetDateTime) -> String {
    t.format(&Rfc3339).unwrap()
}

/// The due jobs that may be claimed now, finishing every other kind.
async fn due_jobs(store: &Store) -> Vec<scribant_store::Job> {
    let mut due = Vec::new();
    while let Some(job) = store.claim_job(LEASE).await.unwrap() {
        if job.kind.is_for_apps() {
            due.push(job);
        } else {
            assert!(store.finish_job(&job).await.unwrap());
        }
    }
    due
}

async fn conversation(w: &World, ada: &PermissionContext) -> (ObjectId, ObjectId) {
    let channel = w
        .store
        .create(
            ada,
            NewObject::new(
                builtin::chat_channel(),
                w.space,
                json!({ "name": "general", "kind": "open" }),
            ),
        )
        .await
        .unwrap();
    let message = w
        .store
        .create(
            ada,
            NewObject::new(
                builtin::chat_message(),
                channel.id,
                json!({ "body": text("hello") }),
            ),
        )
        .await
        .unwrap();
    (channel.id, message.id)
}

fn notifications(found: &[Annotation]) -> Vec<String> {
    found
        .iter()
        .filter(|a| a.kind == builtin::notification())
        .map(|a| a.value["trigger"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[tokio::test]
async fn a_due_annotation_calls_its_app_once_for_the_version_that_fell_due() {
    let w = world().await;
    let ada = chat(&w.ctx);
    let (channel, message) = conversation(&w, &ada).await;
    let soon = OffsetDateTime::now_utc() + time::Duration::milliseconds(1500);

    // A reminder, due soon: nothing to claim yet.
    let reminder = w
        .store
        .annotate(
            &ada,
            message,
            &builtin::chat_reminder(),
            "",
            &json!({ "at": at(soon) }),
        )
        .await
        .unwrap();
    assert!(due_jobs(&w.store).await.is_empty());
    assert!(matches!(
        w.store
            .due_annotation(w.ctx.org(), reminder.id, reminder.version)
            .await,
        Err(StoreError::JobNotDue)
    ));

    // A draft scheduled for then, changed once: two calls queued, one for each version.
    let id = ObjectId::generate().to_string();
    let draft = |words: &str| {
        json!({
            "body": text(words),
            "send_at": at(soon),
            "send_id": id,
        })
    };
    let first = w
        .store
        .annotate(&ada, channel, &builtin::chat_draft(), "", &draft("first"))
        .await
        .unwrap();
    let second = w
        .store
        .annotate(&ada, channel, &builtin::chat_draft(), "", &draft("second"))
        .await
        .unwrap();
    assert_eq!((first.id, second.version), (second.id, 2));
    // A draft with no time to send it at is never due.
    let reply = w
        .store
        .annotate(
            &ada,
            message,
            &builtin::chat_draft(),
            "",
            &json!({ "body": text("later") }),
        )
        .await
        .unwrap();

    tokio::time::sleep(Duration::from_millis(1700)).await;
    let mut jobs = due_jobs(&w.store).await;
    let mut kinds: Vec<JobKind> = jobs.iter().map(|j| j.kind.clone()).collect();
    kinds.sort_by_key(|k| format!("{k:?}"));
    let mut expected = vec![
        JobKind::Due {
            annotation: reminder.id,
            version: 1,
        },
        JobKind::Due {
            annotation: second.id,
            version: 1,
        },
        JobKind::Due {
            annotation: second.id,
            version: 2,
        },
    ];
    expected.sort_by_key(|k| format!("{k:?}"));
    assert_eq!(kinds, expected);
    assert!(jobs.iter().all(|j| j.org == Some(w.ctx.org())));
    assert!(
        !kinds
            .iter()
            .any(|k| matches!(k, JobKind::Due { annotation, .. } if *annotation == reply.id))
    );

    // Only the version that is current is due; it names its holder and its app.
    let due = w
        .store
        .due_annotation(w.ctx.org(), second.id, 2)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(due.holder, w.ctx.actor());
    assert_eq!(due.app.as_str(), builtin::CHAT_APP);
    assert_eq!(due.annotation.value["send_id"], json!(id));
    assert_eq!(
        w.store
            .due_annotation(w.ctx.org(), second.id, 1)
            .await
            .unwrap(),
        None
    );
    // Cleared, it is due no more.
    w.store
        .clear_annotation(&ada, message, &builtin::chat_reminder(), "", None)
        .await
        .unwrap();
    assert_eq!(
        w.store
            .due_annotation(w.ctx.org(), reminder.id, 1)
            .await
            .unwrap(),
        None
    );
    for job in jobs.drain(..) {
        assert!(w.store.finish_job(&job).await.unwrap());
    }

    // The app tells Ada of her reminder, though she silenced the channel.
    w.store
        .annotate(
            &w.ctx,
            channel,
            &builtin::notification_level(),
            "",
            &json!({ "level": "nothing" }),
        )
        .await
        .unwrap();
    w.store
        .remind(&ada, message, Remind::Reminder)
        .await
        .unwrap();
    w.store
        .remind(&ada, channel, Remind::NotSent)
        .await
        .unwrap();
    assert_eq!(
        notifications(&w.store.annotations(&w.ctx, message).await.unwrap()),
        ["reminder"]
    );
    assert_eq!(
        notifications(&w.store.annotations(&w.ctx, channel).await.unwrap()),
        ["not_sent"]
    );
    // Telling her of something gone says nothing.
    w.store
        .remind(&ada, ObjectId::generate(), Remind::Reminder)
        .await
        .unwrap();
}
