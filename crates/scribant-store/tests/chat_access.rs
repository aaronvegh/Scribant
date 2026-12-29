//! Chat's access rules in the store (spec 8.2, decision 0052), against a real PostgreSQL:
//! announcement channels capped at Commenter, replies needing `comment`, Chat's types and kinds
//! written only by the Chat app, and the org's Direct container.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::{World, world};
use scribant_authz::GrantRefusal;
use scribant_model::{Namespace, Object, ObjectId, PrincipalId, RoleName, builtin};
use scribant_store::{NewObject, PermissionContext, StoreError};
use serde_json::{Value, json};

fn role(name: &str) -> RoleName {
    name.parse().unwrap()
}

fn chat(ctx: &PermissionContext) -> PermissionContext {
    let app: Namespace = builtin::CHAT_APP.parse().unwrap();
    PermissionContext::for_app(ctx.org(), ctx.actor(), app)
}

struct Org {
    w: World,
    ada: PermissionContext,
    ben: PermissionContext,
    cy: PermissionContext,
}

async fn org() -> Org {
    let w = world().await;
    let ben = w.store.create_user(&w.ctx, "Ben").await.unwrap();
    let cy = w.store.create_user(&w.ctx, "Cy").await.unwrap();
    // Ben edits in the space; Cy has nothing.
    w.store
        .grant(&w.ctx, w.space, ben, &role("coldline.editor"), None, None)
        .await
        .unwrap();
    Org {
        ada: w.ctx.clone(),
        ben: w.ctx_as(ben),
        cy: w.ctx_as(cy),
        w,
    }
}

impl Org {
    async fn channel(&self, kind: &str) -> Object {
        let mut new = NewObject::new(
            builtin::chat_channel(),
            self.w.space,
            json!({ "name": kind, "kind": kind }),
        );
        new.inherits = kind != "private";
        new.inherits_capped = kind == "announcement";
        self.w.store.create(&chat(&self.ada), new).await.unwrap()
    }

    async fn post(&self, ctx: &PermissionContext, parent: ObjectId) -> Result<Object, StoreError> {
        let new = NewObject::new(builtin::chat_message(), parent, json!({}));
        self.w.store.create(&chat(ctx), new).await
    }

    async fn verbs(&self, ctx: &PermissionContext, id: ObjectId) -> Vec<String> {
        let mut held = Vec::new();
        for verb in ["view", "comment", "edit", "create_child", "share", "manage"] {
            let action = verb.parse().unwrap();
            if matches!(self.w.store.can(ctx, id, &action).await, Ok(true)) {
                held.push(verb.to_owned());
            }
        }
        held
    }
}

#[tokio::test]
async fn an_announcement_channel_caps_what_it_inherits_at_commenter() {
    let o = org().await;
    let open = o.channel("open").await;
    let news = o.channel("announcement").await;
    assert!(news.inherits && news.inherits_capped);
    o.w.check_boundaries().await;

    // In an open channel Ben, an Editor of the space, posts. In an announcement channel he
    // reads, reacts and replies, and does nothing more.
    o.post(&o.ben, open.id).await.unwrap();
    assert_eq!(o.verbs(&o.ben, news.id).await, ["view", "comment"]);
    assert!(matches!(
        o.post(&o.ben, news.id).await,
        Err(StoreError::Forbidden { .. })
    ));
    let notice = o.post(&o.ada, news.id).await.unwrap();
    let reply = o.post(&o.ben, notice.id).await.unwrap();
    assert_eq!(reply.parent, Some(notice.id));
    o.w.store
        .annotate(
            &chat(&o.ben),
            notice.id,
            &"coldline.chat.reaction".parse().unwrap(),
            "👍",
            &json!({}),
        )
        .await
        .unwrap();
    // Pins need what posting needs.
    assert!(matches!(
        o.w.store
            .annotate(
                &chat(&o.ben),
                notice.id,
                &"coldline.chat.pin".parse().unwrap(),
                "",
                &json!({}),
            )
            .await,
        Err(StoreError::Forbidden { .. })
    ));
    // A capped entry holds no role: Ben cannot share the channel.
    assert!(matches!(
        o.w.store
            .grant(
                &chat(&o.ben),
                news.id,
                o.cy.actor(),
                &role("coldline.viewer"),
                None,
                None
            )
            .await,
        Err(StoreError::Grant(GrantRefusal::NoShare))
    ));
    // Cy, who has nothing in the space, has nothing here.
    assert!(o.verbs(&o.cy, news.id).await.is_empty());

    // A named poster posts.
    o.w.store
        .grant(
            &chat(&o.ada),
            news.id,
            o.ben.actor(),
            &role("coldline.chat.poster"),
            None,
            None,
        )
        .await
        .unwrap();
    o.post(&o.ben, news.id).await.unwrap();
    o.w.check_boundaries().await;
}

#[tokio::test]
async fn capping_is_switched_and_never_copied_as_more_than_commenter() {
    let o = org().await;
    let news = o.channel("announcement").await;
    let app = chat(&o.ada);

    // Uncapped, Ben edits in it as in the space; capped again, he only comments.
    let news =
        o.w.store
            .set_inheritance(&app, news.id, news.version, true, false, false)
            .await
            .unwrap();
    assert!(!news.inherits_capped);
    assert!(
        o.verbs(&o.ben, news.id)
            .await
            .contains(&"create_child".to_owned())
    );
    let news =
        o.w.store
            .set_inheritance(&app, news.id, news.version, true, true, false)
            .await
            .unwrap();
    assert_eq!(o.verbs(&o.ben, news.id).await, ["view", "comment"]);
    o.w.check_boundaries().await;

    // Only an inheriting container is capped.
    assert!(matches!(
        o.w.store
            .set_inheritance(&app, news.id, news.version, false, true, false)
            .await,
        Err(StoreError::CappedWithoutInheriting)
    ));

    // Stopping inheritance and copying: Ben keeps what the cap gave him, Commenter, not Editor.
    let news =
        o.w.store
            .set_inheritance(&app, news.id, news.version, false, false, true)
            .await
            .unwrap();
    assert!(!news.inherits && !news.inherits_capped);
    let bens: Vec<String> =
        o.w.store
            .grants_on(&o.ada, news.id)
            .await
            .unwrap()
            .into_iter()
            .filter(|g| g.principal == o.ben.actor())
            .map(|g| g.role.to_string())
            .collect();
    assert_eq!(bens, ["coldline.commenter"]);
    assert_eq!(o.verbs(&o.ben, news.id).await, ["view", "comment"]);
    o.w.check_boundaries().await;
}

#[tokio::test]
async fn only_the_chat_app_writes_chat() {
    let o = org().await;
    let open = o.channel("open").await;
    let message = o.post(&o.ada, open.id).await.unwrap();
    let owned = |r: Result<Value, StoreError>| match r {
        Err(StoreError::AppOwned { app, .. }) => app.as_str() == builtin::CHAT_APP,
        _ => false,
    };
    let s = &o.w.store;

    // Without the app: no creating, changing, moving, archiving, trashing, sharing or
    // annotating with Chat's kinds.
    let made = s
        .create(
            &o.ada,
            NewObject::new(builtin::chat_message(), open.id, json!({})),
        )
        .await;
    assert!(owned(made.map(|o| o.body)));
    let body = json!({ "also_in_channel": true });
    let changed = s
        .update(&o.ada, message.id, message.version, body.clone())
        .await;
    assert!(owned(changed.map(|o| o.body)));
    let other = o.channel("private").await;
    let moved = s
        .move_object(&o.ada, message.id, message.version, other.id)
        .await;
    assert!(owned(moved.map(|o| o.body)));
    let archived = s
        .transition(&o.ada, open.id, open.version, "archived")
        .await;
    assert!(owned(archived.map(|o| o.body)));
    let trashed = s.trash(&o.ada, message.id, message.version).await;
    assert!(owned(trashed.map(|o| o.body)));
    let shared = s
        .grant(
            &o.ada,
            open.id,
            o.cy.actor(),
            &role("coldline.viewer"),
            None,
            None,
        )
        .await;
    assert!(owned(shared.map(|_| Value::Null)));
    let switched = s
        .set_inherits(&o.ada, open.id, open.version, false, false)
        .await;
    assert!(owned(switched.map(|o| o.body)));
    let reacted = s
        .annotate(
            &o.ada,
            message.id,
            &"coldline.chat.reaction".parse().unwrap(),
            "👍",
            &json!({}),
        )
        .await;
    assert!(owned(reacted.map(|a| a.value)));

    // The platform's own kinds still go on Chat's objects: muting a channel, for one.
    s.annotate(
        &o.ada,
        open.id,
        &builtin::notification_level(),
        "",
        &json!({ "level": "mentions" }),
    )
    .await
    .unwrap();
    // Reading is the same as for any object.
    assert_eq!(s.get(&o.ben, message.id).await.unwrap().id, message.id);
    // Someone who cannot see a message is not told whose it is.
    let private = o.channel("private").await;
    let hidden = o.post(&o.ada, private.id).await.unwrap();
    let body = json!({ "also_in_channel": true });
    assert!(matches!(
        s.update(&o.cy, hidden.id, hidden.version, body.clone())
            .await,
        Err(StoreError::NotFound(_))
    ));
    // Another app may not write Chat either.
    let other_app =
        PermissionContext::for_app(o.ada.org(), o.ada.actor(), "acme.tasks".parse().unwrap());
    let made = s
        .create(
            &other_app,
            NewObject::new(builtin::chat_message(), open.id, json!({})),
        )
        .await;
    assert!(owned(made.map(|o| o.body)));
}

#[tokio::test]
async fn the_direct_container_holds_conversations_reached_only_by_their_participants() {
    let o = org().await;
    let s = &o.w.store;
    // Made once, on first asking, and the same for everyone.
    let container = s.direct_container(&o.ben).await.unwrap();
    assert_eq!(container.parent, Some(o.w.root));
    assert_eq!(s.direct_container(&o.cy).await.unwrap().id, container.id);
    assert!(!container.inherits);
    o.w.check_boundaries().await;

    // Every member sees it; nobody grants on it, changes it or trashes it, Owners included.
    for ctx in [&o.ada, &o.ben, &o.cy] {
        assert_eq!(s.get(ctx, container.id).await.unwrap().id, container.id);
    }
    assert!(matches!(
        s.grant(
            &o.ada,
            container.id,
            o.ben.actor(),
            &role("coldline.viewer"),
            None,
            None
        )
        .await,
        Err(StoreError::Grant(GrantRefusal::Root))
    ));
    assert!(matches!(
        s.trash(&o.ada, container.id, container.version).await,
        Err(StoreError::Forbidden { .. })
    ));
    // Nothing but direct conversations goes in it.
    assert!(matches!(
        s.create(
            &o.ada,
            NewObject::new(builtin::space(), container.id, json!({ "name": "x" })),
        )
        .await,
        Err(StoreError::Forbidden { .. } | StoreError::ParentRefused { .. })
    ));

    // Ben starts a conversation with Ada; Cy, an Owner of nothing here, cannot see it.
    let participants = |ids: &[PrincipalId]| json!({ "participants": ids.iter().map(ToString::to_string).collect::<Vec<_>>() });
    let mut new = NewObject::new(
        builtin::chat_direct(),
        container.id,
        participants(&[o.ben.actor(), o.ada.actor()]),
    );
    new.inherits = false;
    let direct = s.create(&chat(&o.ben), new).await.unwrap();
    for (ctx, sees) in [(&o.ada, true), (&o.ben, true), (&o.cy, false)] {
        assert_eq!(s.get(ctx, direct.id).await.is_ok(), sees);
    }
    let said = o.post(&o.ada, direct.id).await.unwrap();
    o.post(&o.ben, said.id).await.unwrap();
    assert!(matches!(
        o.post(&o.cy, direct.id).await,
        Err(StoreError::NotFound(_))
    ));
    // Not even the org's Owner, Ada, sees a conversation she is not in.
    let mut theirs = NewObject::new(
        builtin::chat_direct(),
        container.id,
        participants(&[o.ben.actor(), o.cy.actor()]),
    );
    theirs.inherits = false;
    let theirs = s.create(&chat(&o.ben), theirs).await.unwrap();
    assert!(matches!(
        s.get(&o.ada, theirs.id).await,
        Err(StoreError::NotFound(_))
    ));
    o.w.check_boundaries().await;
}
