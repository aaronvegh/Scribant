//! What a device needs without holding the org's root (decision 0184), against a real
//! PostgreSQL: Docs' Shared with me lists what the user can view but whose container they
//! cannot, a page at a time; and the directory's entries carry a channel's kind and whether it
//! is archived, so that Chat can list the channels to join from it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::world;
use scribant_model::{Namespace, Object, ObjectId, TypeName, builtin};
use scribant_store::{NewObject, PermissionContext};
use serde_json::json;

fn chat(ctx: &PermissionContext) -> PermissionContext {
    let app: Namespace = builtin::CHAT_APP.parse().unwrap();
    PermissionContext::for_app(ctx.org(), ctx.actor(), app)
}

fn docs() -> Vec<TypeName> {
    vec![builtin::folder(), builtin::document(), builtin::file()]
}

async fn create(
    w: &common::World,
    ctx: &PermissionContext,
    type_name: TypeName,
    parent: ObjectId,
    body: serde_json::Value,
) -> Object {
    w.store
        .create(ctx, NewObject::new(type_name, parent, body))
        .await
        .unwrap()
}

/// Shared with me for `ctx`, every page of `limit`, by id.
async fn shared(w: &common::World, ctx: &PermissionContext, limit: usize) -> Vec<ObjectId> {
    let mut all = Vec::new();
    let mut after = None;
    loop {
        let (page, more) = w
            .store
            .shared_with_me(ctx, &docs(), after, limit)
            .await
            .unwrap();
        assert!(page.len() <= limit);
        assert!(
            !more || page.len() == limit,
            "a page short of the limit is the last"
        );
        after = page.last().map(|o| o.id).or(after);
        all.extend(page.iter().map(|o| o.id));
        if !more {
            return all;
        }
    }
}

fn sorted(mut ids: Vec<ObjectId>) -> Vec<ObjectId> {
    ids.sort();
    ids
}

#[tokio::test]
async fn shared_with_me_is_what_the_user_sees_without_its_container() {
    let w = world().await;
    let ben = w.store.create_user(&w.ctx, "Ben").await.unwrap();
    let ben = w.ctx_as(ben);
    let viewer = "coldline.viewer".parse().unwrap();
    let editor = "coldline.editor".parse().unwrap();
    let plans = create(
        &w,
        &w.ctx,
        builtin::folder(),
        w.space,
        json!({ "name": "Plans" }),
    )
    .await;
    let roadmap = create(
        &w,
        &w.ctx,
        builtin::document(),
        plans.id,
        json!({ "title": "Roadmap" }),
    )
    .await;
    let notes = create(
        &w,
        &w.ctx,
        builtin::document(),
        w.space,
        json!({ "title": "Notes" }),
    )
    .await;

    // Nothing is shared with Ben yet.
    assert!(shared(&w, &ben, 100).await.is_empty());

    // A folder shared with him is listed, and not what is in it, which he sees through it.
    w.store
        .grant(&w.ctx, plans.id, ben.actor(), &viewer, None, None)
        .await
        .unwrap();
    assert_eq!(shared(&w, &ben, 100).await, vec![plans.id]);
    w.store
        .grant(&w.ctx, roadmap.id, ben.actor(), &viewer, None, None)
        .await
        .unwrap();
    assert_eq!(shared(&w, &ben, 100).await, vec![plans.id]);

    // A document shared alone is listed too, a page at a time, by id.
    w.store
        .grant(&w.ctx, notes.id, ben.actor(), &viewer, None, None)
        .await
        .unwrap();
    let both = sorted(vec![plans.id, notes.id]);
    assert_eq!(shared(&w, &ben, 100).await, both);
    assert_eq!(shared(&w, &ben, 1).await, both);
    let (first, more) = w
        .store
        .shared_with_me(&ben, &docs(), None, 1)
        .await
        .unwrap();
    assert_eq!((first.len(), more), (1, true));

    // Only the types asked for, and nothing for none.
    let (folders, _) = w
        .store
        .shared_with_me(&ben, &[builtin::folder()], None, 100)
        .await
        .unwrap();
    assert_eq!(
        folders.iter().map(|o| o.id).collect::<Vec<_>>(),
        vec![plans.id]
    );
    let (none, more) = w.store.shared_with_me(&ben, &[], None, 100).await.unwrap();
    assert!(none.is_empty() && !more);

    // Ada sees the space, so nothing in it is shared with her alone.
    assert!(shared(&w, &w.ctx, 100).await.is_empty());

    // What Ben made in a folder shared with him is his, and stays his when the share ends.
    let drafts = create(
        &w,
        &w.ctx,
        builtin::folder(),
        w.space,
        json!({ "name": "Drafts" }),
    )
    .await;
    let grant = w
        .store
        .grant(&w.ctx, drafts.id, ben.actor(), &editor, None, None)
        .await
        .unwrap();
    let draft = create(
        &w,
        &ben,
        builtin::document(),
        drafts.id,
        json!({ "title": "Ben's draft" }),
    )
    .await;
    assert_eq!(
        shared(&w, &ben, 100).await,
        sorted(vec![plans.id, notes.id, drafts.id])
    );
    w.store.revoke(&w.ctx, grant.id).await.unwrap();
    assert_eq!(
        shared(&w, &ben, 100).await,
        sorted(vec![plans.id, notes.id, draft.id])
    );

    // A trashed document leaves the list.
    let notes = w.store.get(&w.ctx, notes.id).await.unwrap();
    w.store
        .trash(&w.ctx, notes.id, notes.version)
        .await
        .unwrap();
    assert_eq!(
        shared(&w, &ben, 100).await,
        sorted(vec![plans.id, draft.id])
    );

    // Once Ben is in the space, he sees each container, and nothing is shared with him alone.
    w.store
        .grant(&w.ctx, w.space, ben.actor(), &viewer, None, None)
        .await
        .unwrap();
    assert!(shared(&w, &ben, 100).await.is_empty());
}

#[tokio::test]
async fn shared_with_me_counts_a_share_with_a_group_the_user_is_in() {
    let w = world().await;
    let ben = w.store.create_user(&w.ctx, "Ben").await.unwrap();
    let design = w.store.create_group(&w.ctx, "Design").await.unwrap();
    w.store.add_to_group(&w.ctx, design, ben).await.unwrap();
    let ben = w.ctx_as(ben);
    let brief = create(
        &w,
        &w.ctx,
        builtin::document(),
        w.space,
        json!({ "title": "Brief" }),
    )
    .await;
    w.store
        .grant(
            &w.ctx,
            brief.id,
            design,
            &"coldline.viewer".parse().unwrap(),
            None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(shared(&w, &ben, 100).await, vec![brief.id]);
}

#[tokio::test]
async fn the_directory_gives_a_channels_kind_and_whether_it_is_archived() {
    let w = world().await;
    let ada = chat(&w.ctx);
    let open = create(
        &w,
        &ada,
        builtin::chat_channel(),
        w.space,
        json!({ "name": "general", "kind": "open" }),
    )
    .await;
    let news = create(
        &w,
        &ada,
        builtin::chat_channel(),
        w.space,
        json!({ "name": "news", "kind": "announcement" }),
    )
    .await;
    w.store
        .transition(&ada, news.id, news.version, "archived")
        .await
        .unwrap();
    let directory = w.store.directory(&w.ctx).await.unwrap();
    let entry = |id: ObjectId| {
        directory
            .navigation
            .iter()
            .find(|n| n.id == id)
            .cloned()
            .unwrap()
    };
    let general = entry(open.id);
    assert_eq!(general.kind.as_deref(), Some("open"));
    assert_eq!(general.lifecycle.as_deref(), Some("active"));
    let news = entry(news.id);
    assert_eq!(news.kind.as_deref(), Some("announcement"));
    assert_eq!(news.lifecycle.as_deref(), Some("archived"));
    // A space has no kind, and is archived or not as a channel is (spec 10.1).
    let space = entry(w.space);
    assert_eq!(
        (space.kind, space.lifecycle.as_deref()),
        (None, Some("active"))
    );
}
