//! Sync windows and reading back (spec 5.6, decision 0054), against a real PostgreSQL: a
//! conversation's snapshot holds its newest messages, each with its replies, and the older
//! ones a person has notifications on, saved or set reminders on, and those pinned; a scope
//! below the window and an object scope are not cut; older pages come newest first; and the
//! navigation tree leaves messages out and holds the Direct and Mail containers for everyone.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use std::collections::BTreeSet;

use common::world;
use scribant_model::{Namespace, Object, ObjectId, builtin};
use scribant_store::{Audience, NewObject, PermissionContext, Reason, Scope};
use serde_json::json;

fn chat(ctx: &PermissionContext) -> PermissionContext {
    let app: Namespace = builtin::CHAT_APP.parse().unwrap();
    PermissionContext::for_app(ctx.org(), ctx.actor(), app)
}

fn ids(objects: &[Object]) -> BTreeSet<ObjectId> {
    objects.iter().map(|o| o.id).collect()
}

#[tokio::test]
async fn a_conversation_syncs_its_newest_messages_and_reads_back_a_page_at_a_time() {
    let w = world().await;
    let ada = chat(&w.ctx);
    let channel = w
        .store
        .create(
            &ada,
            NewObject::new(
                builtin::chat_channel(),
                w.space,
                json!({ "name": "general", "kind": "open" }),
            ),
        )
        .await
        .unwrap();
    // 205 messages, the oldest with a reply.
    let mut messages = Vec::new();
    for i in 0..205 {
        let message = w
            .store
            .create(
                &ada,
                NewObject::new(
                    builtin::chat_message(),
                    channel.id,
                    json!({ "notice": "joined", "notice_text": format!("{i}") }),
                ),
            )
            .await
            .unwrap();
        messages.push(message);
    }
    // Ben replies to the oldest, which notifies Ada. Owning the space gives her nothing
    // inside it (decision 0008), so she manages it to read what others post.
    w.store
        .grant(
            &w.ctx,
            w.space,
            w.ctx.actor(),
            &"coldline.manager".parse().unwrap(),
            None,
            None,
        )
        .await
        .unwrap();
    let ben = w.store.create_user(&w.ctx, "Ben").await.unwrap();
    w.store
        .grant(
            &w.ctx,
            w.space,
            ben,
            &"coldline.contributor".parse().unwrap(),
            None,
            None,
        )
        .await
        .unwrap();
    let ben = chat(&w.ctx_as(ben));
    let mut new = NewObject::new(builtin::chat_message(), messages[0].id, json!({}));
    new.id = Some(ObjectId::generate());
    let reply = w
        .store
        .post_message(
            &ben,
            new,
            &[Audience {
                reason: Reason::Reply,
                principals: vec![w.ctx.actor()],
            }],
            false,
        )
        .await
        .unwrap();
    let newest_reply = w
        .store
        .create(
            &ada,
            NewObject::new(builtin::chat_message(), messages[204].id, json!({})),
        )
        .await
        .unwrap();

    // The root's scope holds the channel's newest 200, with their replies, and not the next
    // four. Ada's notification keeps the oldest and its reply in her snapshot, and not in
    // Ben's.
    let mut reader = w.store.reader(&w.ctx).await.unwrap();
    let held = ids(&reader.visible(&[Scope::Container(w.root)]).await.unwrap());
    assert!(held.contains(&channel.id));
    for m in &messages[5..] {
        assert!(held.contains(&m.id));
    }
    for m in &messages[1..5] {
        assert!(!held.contains(&m.id));
    }
    assert!(held.contains(&messages[0].id) && held.contains(&reply.id));
    assert!(held.contains(&newest_reply.id));
    reader.finish().await.unwrap();
    let mut reader = w.store.reader(&ben).await.unwrap();
    let bens = ids(&reader.visible(&[Scope::Container(w.root)]).await.unwrap());
    assert!(!bens.contains(&messages[0].id) && !bens.contains(&reply.id));
    assert!(bens.contains(&messages[5].id));
    reader.finish().await.unwrap();

    // What Ada saved or set a reminder on is kept in her snapshot however old, and what Ben
    // pinned in everyone's; the next oldest is still cut.
    for (message, kind, value) in [
        (messages[1].id, builtin::chat_saved(), json!({})),
        (
            messages[2].id,
            builtin::chat_reminder(),
            json!({ "at": "2099-01-01T09:00:00Z" }),
        ),
    ] {
        w.store
            .annotate(&ada, message, &kind, "", &value)
            .await
            .unwrap();
    }
    w.store
        .annotate(&ben, messages[3].id, &builtin::chat_pin(), "", &json!({}))
        .await
        .unwrap();
    let mut reader = w.store.reader(&w.ctx).await.unwrap();
    let held = ids(&reader.visible(&[Scope::Container(w.root)]).await.unwrap());
    for m in &messages[1..4] {
        assert!(held.contains(&m.id));
    }
    assert!(!held.contains(&messages[4].id));
    reader.finish().await.unwrap();
    let mut reader = w.store.reader(&ben).await.unwrap();
    let bens = ids(&reader.visible(&[Scope::Container(w.root)]).await.unwrap());
    assert!(bens.contains(&messages[3].id));
    assert!(!bens.contains(&messages[1].id) && !bens.contains(&messages[2].id));
    reader.finish().await.unwrap();
    let mut reader = w.store.reader(&w.ctx).await.unwrap();

    // A scope on an old message, or the old message itself, is not cut by the window.
    let thread = ids(&reader
        .visible(&[Scope::Container(w.root), Scope::Container(messages[4].id)])
        .await
        .unwrap());
    assert!(thread.contains(&messages[4].id));
    let one = ids(&reader
        .visible(&[Scope::Container(w.root), Scope::Object(messages[4].id)])
        .await
        .unwrap());
    assert!(one.contains(&messages[4].id));
    reader.finish().await.unwrap();

    // Reading back: the newest page, then the page before it, each oldest first.
    let (newest, more) = w
        .store
        .children_before(&w.ctx, channel.id, false, None, 200)
        .await
        .unwrap();
    assert!(more);
    assert_eq!(newest.first().unwrap().id, messages[5].id);
    assert_eq!(newest.last().unwrap().id, messages[204].id);
    let (older, more) = w
        .store
        .children_before(&w.ctx, channel.id, false, Some(messages[5].id), 200)
        .await
        .unwrap();
    assert!(!more);
    assert_eq!(ids(&older), ids(&messages[..5]));
    assert!(older.windows(2).all(|p| p[0].id < p[1].id));

    // Their annotations come in one call, and only what the reader may see.
    w.store
        .annotate(
            &ada,
            messages[0].id,
            &"coldline.chat.reaction".parse().unwrap(),
            "👍",
            &json!({}),
        )
        .await
        .unwrap();
    let found = w
        .store
        .annotations_on_all(
            &w.ctx,
            &[messages[0].id, messages[4].id, ObjectId::generate()],
        )
        .await
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].object, messages[0].id);
}

#[tokio::test]
async fn the_navigation_tree_leaves_messages_out_and_holds_the_direct_and_mail_containers() {
    let w = world().await;
    let ben = w.store.create_user(&w.ctx, "Ben").await.unwrap();
    let ben = w.ctx_as(ben);
    w.store
        .grant(
            &w.ctx,
            w.space,
            ben.actor(),
            &"coldline.contributor".parse().unwrap(),
            None,
            None,
        )
        .await
        .unwrap();
    let ada = chat(&w.ctx);
    let channel = w
        .store
        .create(
            &ada,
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
            &ada,
            NewObject::new(builtin::chat_message(), channel.id, json!({})),
        )
        .await
        .unwrap();
    // Ada asks for the Direct container first, so she owns it; Ben sees it all the same.
    let direct = w.store.direct_container(&w.ctx).await.unwrap();
    // So too the Mail container, which a device keeps by the directory's id (decision 0184).
    let mail = w.store.mail_container(&w.ctx).await.unwrap();
    let navigation: BTreeSet<ObjectId> = w
        .store
        .directory(&ben)
        .await
        .unwrap()
        .navigation
        .iter()
        .map(|n| n.id)
        .collect();
    assert!(navigation.contains(&channel.id));
    assert!(navigation.contains(&direct.id));
    assert!(navigation.contains(&mail.id));
    assert!(!navigation.contains(&message.id));
}
