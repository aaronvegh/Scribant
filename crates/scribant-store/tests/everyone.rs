//! All Members, open spaces and the org's home in the store (spec 8.2, decision 0061), against a
//! real PostgreSQL.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::{World, world};
use scribant_authz::{Action, CoreVerb};
use scribant_model::{Namespace, ObjectId, PrincipalId, builtin};
use scribant_store::{NewObject, PermissionContext, StoreError};
use serde_json::json;

fn chat(ctx: &PermissionContext) -> PermissionContext {
    let app: Namespace = builtin::CHAT_APP.parse().unwrap();
    PermissionContext::for_app(ctx.org(), ctx.actor(), app)
}

async fn all_members(w: &World) -> PrincipalId {
    let directory = w.store.directory(&w.ctx).await.unwrap();
    let everyone: Vec<_> = directory.groups.iter().filter(|g| g.everyone).collect();
    assert_eq!(everyone.len(), 1, "one All Members group");
    assert_eq!(everyone[0].name, scribant_store::ALL_MEMBERS);
    everyone[0].id
}

async fn space(w: &World, ctx: &PermissionContext, name: &str, open: bool) -> ObjectId {
    let mut new = NewObject::new(builtin::space(), w.root, json!({ "name": name }));
    new.inherits = open;
    w.store.create(ctx, new).await.unwrap().id
}

async fn can(
    w: &World,
    ctx: &PermissionContext,
    id: ObjectId,
    verb: CoreVerb,
) -> Result<bool, StoreError> {
    w.store.can(ctx, id, &Action::Core(verb)).await
}

#[tokio::test]
async fn all_members_holds_every_user_and_nobody_changes_it() {
    let w = world().await;
    let everyone = all_members(&w).await;
    let ben = w.store.create_user(&w.ctx, "Ben").await.unwrap();
    let team = w.store.create_group(&w.ctx, "Team").await.unwrap();

    // Ada, made with the org, and Ben, added since, are both in it.
    for user in [w.ctx.actor(), ben] {
        let mine = w.store.directory(&w.ctx_as(user)).await.unwrap().my_groups;
        assert!(mine.contains(&everyone), "{user} is in All Members");
    }
    assert_eq!(
        w.store.group_members(&w.ctx, everyone).await.unwrap().len(),
        2
    );

    // Nobody adds to it or removes from it, an Owner included.
    assert!(matches!(
        w.store.add_to_group(&w.ctx, everyone, team).await,
        Err(StoreError::AllMembers)
    ));
    assert!(matches!(
        w.store.remove_from_group(&w.ctx, everyone, ben).await,
        Err(StoreError::AllMembers)
    ));
    // It can be put in another group, like any group.
    w.store.add_to_group(&w.ctx, team, everyone).await.unwrap();
}

#[tokio::test]
async fn open_spaces_reach_every_member_and_restricted_ones_do_not() {
    let w = world().await;
    let everyone = all_members(&w).await;
    let ben = w.ctx_as(w.store.create_user(&w.ctx, "Ben").await.unwrap());
    let cy = w.ctx_as(w.store.create_user(&w.ctx, "Cy").await.unwrap());

    // Ben makes an open space; it gives All Members Contributor.
    let open = space(&w, &ben, "Platform", true).await;
    let grants = w.store.grants_on(&ben, open).await.unwrap();
    assert!(
        grants
            .iter()
            .any(|g| g.principal == everyone && g.role.as_str() == "coldline.contributor"),
        "{grants:?}"
    );
    // Cy, with no grant of their own, reads it and makes things in it, but does not run it.
    assert!(can(&w, &cy, open, CoreVerb::View).await.unwrap());
    assert!(can(&w, &cy, open, CoreVerb::CreateChild).await.unwrap());
    assert!(!can(&w, &cy, open, CoreVerb::Share).await.unwrap());
    assert!(!can(&w, &cy, open, CoreVerb::Manage).await.unwrap());
    // Someone who joins the org later reaches it too.
    let di = w.ctx_as(w.store.create_user(&w.ctx, "Di").await.unwrap());
    assert!(can(&w, &di, open, CoreVerb::CreateChild).await.unwrap());
    // A disabled member reaches nothing.
    w.store
        .set_user_active(&w.ctx, di.actor(), false)
        .await
        .unwrap();
    assert!(!matches!(
        can(&w, &di, open, CoreVerb::View).await,
        Ok(true)
    ));

    // A restricted space reaches only its own grants.
    let closed = space(&w, &ben, "Board", false).await;
    assert!(
        w.store
            .grants_on(&ben, closed)
            .await
            .unwrap()
            .iter()
            .all(|g| g.principal != everyone)
    );
    assert!(matches!(
        can(&w, &cy, closed, CoreVerb::View).await,
        Err(StoreError::NotFound(_))
    ));
}

#[tokio::test]
async fn an_org_made_before_all_members_gets_it_with_its_open_spaces() {
    let w = world().await;
    let ben = w.store.create_user(&w.ctx, "Ben").await.unwrap();
    let open = space(&w, &w.ctx, "Platform", true).await;
    let closed = space(&w, &w.ctx, "Board", false).await;

    // As the org was before: no All Members, and spaces that inherit reaching only their owner.
    let admin = sqlx::PgPool::connect(&w.admin_url).await.unwrap();
    for sql in [
        "DELETE FROM access_entries WHERE grant_id IN (SELECT g.id FROM grants g JOIN principals p ON p.id = g.principal_id WHERE p.everyone)",
        "DELETE FROM grants WHERE principal_id IN (SELECT id FROM principals WHERE everyone)",
        "DELETE FROM principal_closure WHERE group_id IN (SELECT id FROM principals WHERE everyone)",
        "DELETE FROM group_members WHERE group_id IN (SELECT id FROM principals WHERE everyone)",
        "DELETE FROM principals WHERE everyone",
    ] {
        sqlx::query(sql).execute(&admin).await.unwrap();
    }
    let ben = w.ctx_as(ben);
    assert!(matches!(
        can(&w, &ben, open, CoreVerb::View).await,
        Err(StoreError::NotFound(_))
    ));

    // The next time it is needed, it is made: with every user, and Contributor on the spaces
    // that inherit, which is what an open space meant.
    let cy = w.ctx_as(w.store.create_user(&w.ctx, "Cy").await.unwrap());
    let everyone = all_members(&w).await;
    assert_eq!(
        w.store.group_members(&w.ctx, everyone).await.unwrap().len(),
        3
    );
    for who in [&ben, &cy] {
        assert!(can(&w, who, open, CoreVerb::CreateChild).await.unwrap());
        assert!(matches!(
            can(&w, who, closed, CoreVerb::View).await,
            Err(StoreError::NotFound(_))
        ));
    }
}

#[tokio::test]
async fn the_home_is_kept_and_stays() {
    let w = world().await;
    let ben = w.ctx_as(w.store.create_user(&w.ctx, "Ben").await.unwrap());

    // Only an Owner or Admin sets the home up.
    assert!(matches!(
        w.store.reserve_home(&ben).await,
        Err(StoreError::Forbidden { .. })
    ));
    let state = w.store.reserve_home(&w.ctx).await.unwrap();
    assert!(!state.space_made && !state.channel_made);
    assert_eq!(w.store.directory(&w.ctx).await.unwrap().home, None);
    // Asked again, the same ids.
    assert_eq!(w.store.reserve_home(&w.ctx).await.unwrap(), state);

    // Made with those ids: the open space, then #home in it, as Chat makes it.
    let home = state.home;
    let mut new = NewObject::new(builtin::space(), w.root, json!({ "name": "Acme" }));
    new.id = Some(home.space);
    w.store.create(&w.ctx, new).await.unwrap();
    let mut new = NewObject::new(
        builtin::chat_channel(),
        home.space,
        json!({ "name": "home", "kind": "open" }),
    );
    new.id = Some(home.channel);
    w.store.create(&chat(&w.ctx), new).await.unwrap();
    let state = w.store.reserve_home(&w.ctx).await.unwrap();
    assert!(state.space_made && state.channel_made);
    assert_eq!(state.home, home);
    for who in [&w.ctx, &ben] {
        assert_eq!(w.store.directory(who).await.unwrap().home, Some(home));
    }
    // Ben, a member, posts there.
    assert!(
        can(&w, &ben, home.channel, CoreVerb::CreateChild)
            .await
            .unwrap()
    );

    // Neither is trashed, moved, closed or archived, even by its owner.
    let other = space(&w, &w.ctx, "Other", true).await;
    // Chat's channel is changed only through Chat (decision 0052), so the channel is tried as
    // Chat would.
    for (id, who) in [(home.space, w.ctx.clone()), (home.channel, chat(&w.ctx))] {
        let version = w.store.get(&w.ctx, id).await.unwrap().version;
        let trashed = w.store.trash(&who, id, version).await;
        assert!(matches!(trashed, Err(StoreError::Home)), "{trashed:?}");
        let closed = w.store.set_inherits(&who, id, version, false, false).await;
        assert!(matches!(closed, Err(StoreError::Home)), "{closed:?}");
    }
    assert!(matches!(
        w.store.archive_space(&w.ctx, home.space, true).await,
        Err(StoreError::Home)
    ));
    let version = w.store.get(&w.ctx, home.channel).await.unwrap().version;
    assert!(matches!(
        w.store
            .move_object(&chat(&w.ctx), home.channel, version, other)
            .await,
        Err(StoreError::Home)
    ));
    assert!(matches!(
        w.store
            .transition(&chat(&w.ctx), home.channel, version, "archived")
            .await,
        Err(StoreError::Home)
    ));
}

/// Spec 10.1: an Owner renames the org, and the home's space follows while it is still named
/// for the org. An Admin and a member do not.
#[tokio::test]
async fn an_owner_renames_the_org_and_its_home_follows() {
    let w = world().await;
    let before = w.store.directory(&w.ctx).await.unwrap().org_name;
    let kept = w.store.reserve_home(&w.ctx).await.unwrap().home;
    let mut new = NewObject::new(builtin::space(), w.root, json!({ "name": before }));
    new.id = Some(kept.space);
    w.store.create(&w.ctx, new).await.unwrap();
    let mut channel = NewObject::new(
        builtin::chat_channel(),
        kept.space,
        json!({ "name": "home", "kind": "open" }),
    );
    channel.id = Some(kept.channel);
    w.store.create(&chat(&w.ctx), channel).await.unwrap();

    let dee = w.store.create_user(&w.ctx, "Dee").await.unwrap();
    w.store
        .assign_org_role(&w.ctx, dee, scribant_authz::OrgRole::Admin)
        .await
        .unwrap();
    let ben = w.store.create_user(&w.ctx, "Ben").await.unwrap();
    for other in [dee, ben] {
        assert!(matches!(
            w.store.rename_org(&w.ctx_as(other), "Mine").await,
            Err(StoreError::Forbidden { .. })
        ));
    }
    for wrong in ["", "   ", &"x".repeat(201)] {
        assert!(w.store.rename_org(&w.ctx, wrong).await.is_err());
    }

    w.store.rename_org(&w.ctx, " Scribant ").await.unwrap();
    let directory = w.store.directory(&w.ctx_as(ben)).await.unwrap();
    assert_eq!(directory.org_name, "Scribant");
    let space = w.store.get(&w.ctx, kept.space).await.unwrap();
    assert_eq!(space.body["name"], "Scribant");

    // Named otherwise by someone, the space keeps its name.
    let patch = json!({ "name": "Town square" });
    w.store
        .update(&w.ctx, space.id, space.version, patch)
        .await
        .unwrap();
    w.store.rename_org(&w.ctx, "Foundation Inc.").await.unwrap();
    let directory = w.store.directory(&w.ctx).await.unwrap();
    assert_eq!(directory.org_name, "Foundation Inc.");
    let space = w.store.get(&w.ctx, kept.space).await.unwrap();
    assert_eq!(space.body["name"], "Town square");
}
