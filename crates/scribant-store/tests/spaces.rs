//! What an Owner or Admin does to a space from the console (spec 4.11, 10.1), against a real
//! PostgreSQL:
//!
//! - They make someone its Manager, and take that away, without being able to open it, and
//!   never themselves or a group they are in.
//! - A space is archived and brought back by them or by its Managers; archived, it and all
//!   in it is read and not changed, by anyone.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use common::{World, world};
use scribant_authz::{GrantRefusal, OrgRole};
use scribant_model::{ObjectId, PrincipalId, RoleName, TypeName};
use scribant_store::{PermissionContext, StoreError};
use serde_json::json;

fn role(name: &str) -> RoleName {
    name.parse().unwrap()
}

fn kind(name: &str) -> TypeName {
    name.parse().unwrap()
}

async fn user(w: &World, name: &str) -> PrincipalId {
    w.store.create_user(&w.ctx, name).await.unwrap()
}

/// Dee, an Admin whom nothing was shared with.
async fn admin(w: &World) -> PermissionContext {
    let dee = user(w, "Dee").await;
    w.store
        .assign_org_role(&w.ctx, dee, OrgRole::Admin)
        .await
        .unwrap();
    w.ctx_as(dee)
}

fn not_found<T: std::fmt::Debug>(result: &Result<T, StoreError>) -> bool {
    matches!(result, Err(StoreError::NotFound(_)))
}

fn archived<T: std::fmt::Debug>(result: &Result<T, StoreError>) -> bool {
    matches!(result, Err(StoreError::Archived(_)))
}

async fn managers(w: &World, by: &PermissionContext, space: ObjectId) -> Vec<PrincipalId> {
    let spaces = w.store.console_spaces(by).await.unwrap();
    spaces.into_iter().find(|s| s.id == space).unwrap().managers
}

#[tokio::test]
async fn an_admin_appoints_a_manager_of_a_space_they_cannot_open_and_never_themselves() {
    // Engineering is restricted, and its owner is Ada.
    let w = world().await;
    let dee = admin(&w).await;
    let ben = user(&w, "Ben").await;
    let cy = user(&w, "Cy").await;
    let team = w.store.create_group(&w.ctx, "Team").await.unwrap();
    w.store
        .add_to_group(&w.ctx, team, dee.actor())
        .await
        .unwrap();
    let inside = w.new_box(w.space, "Plans").await;

    // Dee cannot open it, and makes Ben its Manager all the same.
    assert!(not_found(&w.store.get(&dee, w.space).await));
    w.store.appoint_manager(&dee, w.space, ben).await.unwrap();
    assert_eq!(managers(&w, &dee, w.space).await, [ben]);
    let ben_ctx = w.ctx_as(ben);
    w.store
        .create(
            &ben_ctx,
            scribant_store::NewObject::new(kind("test.box"), w.space, json!({ "name": "Ben's" })),
        )
        .await
        .unwrap();
    // Having done so opened nothing to her.
    assert!(not_found(&w.store.get(&dee, w.space).await));
    assert!(not_found(&w.store.get(&dee, inside.id).await));

    // Never herself, nor a group she is in.
    for own in [dee.actor(), team] {
        let refused = w.store.appoint_manager(&dee, w.space, own).await;
        assert!(
            matches!(refused, Err(StoreError::Grant(GrantRefusal::Yourself))),
            "{refused:?}"
        );
    }
    // Only the Manager role, and only on a space: anything else is the sharing it always
    // was, which she cannot do to what she cannot see.
    for other in ["coldline.editor", "coldline.viewer", "coldline.owner"] {
        let refused = w
            .store
            .grant(&dee, w.space, cy, &role(other), None, None)
            .await;
        assert!(not_found(&refused), "{other}: {refused:?}");
    }
    assert!(not_found(
        &w.store.appoint_manager(&dee, inside.id, cy).await
    ));
    assert!(not_found(
        &w.store
            .grant(&dee, inside.id, cy, &role("coldline.manager"), None, None)
            .await
    ));

    // A Member and an Auditor appoint nobody.
    let cy_ctx = w.ctx_as(cy);
    assert!(not_found(
        &w.store.appoint_manager(&cy_ctx, w.space, cy).await
    ));
    w.store
        .assign_org_role(&w.ctx, cy, OrgRole::Auditor)
        .await
        .unwrap();
    assert!(not_found(
        &w.store.appoint_manager(&cy_ctx, w.space, ben).await
    ));
    assert!(not_found(
        &w.store.dismiss_manager(&cy_ctx, w.space, ben).await
    ));

    // Someone already its Manager is not made one twice.
    assert!(w.store.appoint_manager(&dee, w.space, ben).await.is_err());

    // She takes it away again, and Ben is out.
    w.store.dismiss_manager(&dee, w.space, ben).await.unwrap();
    assert!(managers(&w, &dee, w.space).await.is_empty());
    assert!(not_found(&w.store.get(&ben_ctx, w.space).await));
    assert!(not_found(
        &w.store.dismiss_manager(&dee, w.space, ben).await
    ));

    // An Admin who is a Manager of it shares it as any Manager does, with herself too.
    w.store
        .appoint_manager(&w.ctx, w.space, dee.actor())
        .await
        .unwrap();
    w.store
        .grant(&dee, w.space, team, &role("coldline.viewer"), None, None)
        .await
        .unwrap();

    let audit = w.audit_actions(w.ctx.org()).await;
    assert!(audit.iter().any(|a| a == "grant"));
    assert!(audit.iter().any(|a| a == "revoke"));
    w.check_boundaries().await;
}

#[tokio::test]
async fn an_archived_space_is_read_and_not_changed_until_it_is_brought_back() {
    let w = world().await;
    let dee = admin(&w).await;
    let (ben, eve, cy) = (
        user(&w, "Ben").await,
        user(&w, "Eve").await,
        user(&w, "Cy").await,
    );
    w.store
        .grant(&w.ctx, w.space, ben, &role("coldline.editor"), None, None)
        .await
        .unwrap();
    w.store.appoint_manager(&w.ctx, w.space, eve).await.unwrap();
    let (ben, eve, cy) = (w.ctx_as(ben), w.ctx_as(eve), w.ctx_as(cy));
    let plans = w.new_box(w.space, "Plans").await;
    let note = w.new_note(plans.id, json!({ "text": "first" })).await;
    let listed = |spaces: Vec<scribant_store::ConsoleSpace>| {
        spaces
            .into_iter()
            .find(|s| s.id == w.space)
            .unwrap()
            .archived
    };
    assert!(!listed(w.store.console_spaces(&dee).await.unwrap()));

    // Not for someone who edits there, by either way; nor for someone it was never shared
    // with, who is told nothing.
    let version = w.store.get(&w.ctx, w.space).await.unwrap().version;
    for refused in [
        w.store.archive_space(&ben, w.space, true).await,
        w.store
            .transition(&ben, w.space, version, "archived")
            .await
            .map(|_| ()),
    ] {
        assert!(
            matches!(refused, Err(StoreError::Forbidden { .. })),
            "{refused:?}"
        );
    }
    assert!(not_found(&w.store.archive_space(&cy, w.space, true).await));
    assert!(not_found(&w.store.archive_space(&cy, w.space, false).await));
    // Only a space is archived this way.
    assert!(not_found(
        &w.store.archive_space(&w.ctx, plans.id, true).await
    ));

    // Dee, who cannot open it, archives it. Doing it twice changes nothing.
    w.store.archive_space(&dee, w.space, true).await.unwrap();
    w.store.archive_space(&dee, w.space, true).await.unwrap();
    assert!(listed(w.store.console_spaces(&dee).await.unwrap()));
    assert!(not_found(&w.store.get(&dee, w.space).await));

    // Everyone who could read it still can.
    for who in [&w.ctx, &ben, &eve] {
        assert_eq!(
            w.store.get(who, note.id).await.unwrap().body["text"],
            "first"
        );
    }
    // Nobody changes anything in it: not its owner, its Manager or its editor.
    let patch = json!({ "text": "second" });
    for who in [&w.ctx, &eve, &ben] {
        assert!(archived(
            &w.store
                .update(who, note.id, note.version, patch.clone())
                .await
        ));
        assert!(archived(
            &w.store
                .create(
                    who,
                    scribant_store::NewObject::new(
                        kind("test.box"),
                        w.space,
                        json!({ "name": "New" })
                    ),
                )
                .await
        ));
        assert!(archived(&w.store.trash(who, note.id, note.version).await));
        assert!(archived(
            &w.store
                .annotate(who, note.id, &kind("test.reaction"), "👍", &json!({}))
                .await
        ));
    }
    // Nor shares it, moves it out, or trashes the space itself.
    assert!(archived(
        &w.store
            .grant(
                &w.ctx,
                w.space,
                cy.actor(),
                &role("coldline.viewer"),
                None,
                None
            )
            .await
    ));
    assert!(archived(
        &w.store.appoint_manager(&w.ctx, w.space, cy.actor()).await
    ));
    let space_version = w.store.get(&w.ctx, w.space).await.unwrap().version;
    assert!(archived(
        &w.store.trash(&w.ctx, w.space, space_version).await
    ));
    // An Admin with nothing on it appoints nobody while it is archived.
    assert!(not_found(
        &w.store.appoint_manager(&dee, w.space, cy.actor()).await
    ));
    // What is theirs alone they still keep: a private mark is not a change to the space.
    w.store
        .annotate(
            &ben,
            note.id,
            &kind("test.saved"),
            "",
            &json!({ "note": "later" }),
        )
        .await
        .unwrap();

    // Its Manager brings it back, and its editor edits again.
    w.store.archive_space(&eve, w.space, false).await.unwrap();
    assert!(!listed(w.store.console_spaces(&dee).await.unwrap()));
    let edited = w
        .store
        .update(&ben, note.id, note.version, patch)
        .await
        .unwrap();
    assert_eq!(edited.body["text"], "second");

    // A Manager archives it too, and an Admin or its owner brings it back.
    w.store.archive_space(&eve, w.space, true).await.unwrap();
    w.store.archive_space(&dee, w.space, false).await.unwrap();
    w.store.archive_space(&eve, w.space, true).await.unwrap();
    w.store.archive_space(&w.ctx, w.space, false).await.unwrap();

    let audit = w.audit_actions(w.ctx.org()).await;
    assert_eq!(audit.iter().filter(|a| *a == "transition").count(), 6);
    w.check_boundaries().await;
}
