//! Phase 0 step 3: example tests for access (spec 4.8 to 4.14, decision 0008). The property
//! test in `access_model.rs` covers trees, grants, moves and groups at random; these cover the
//! rules it does not, and spec 4.10's worked example.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use std::collections::BTreeSet;

use common::{World, world};
use scribant_authz::{Action, CoreVerb, GrantRefusal, OrgRole, SpaceCreation};
use scribant_model::{Namespace, ObjectId, PrincipalId, RoleName};
use scribant_store::{NewObject, PermissionContext, StoreError};
use serde_json::json;
use time::{Duration, OffsetDateTime};

fn role(name: &str) -> RoleName {
    name.parse().unwrap()
}

async fn can(w: &World, who: &PermissionContext, id: ObjectId, verb: CoreVerb) -> bool {
    w.store
        .can(who, id, &Action::Core(verb))
        .await
        .unwrap_or(false)
}

async fn new_box(w: &World, who: &PermissionContext, parent: ObjectId, name: &str) -> ObjectId {
    w.store
        .create(
            who,
            NewObject::new("test.box".parse().unwrap(), parent, json!({ "name": name })),
        )
        .await
        .unwrap()
        .id
}

/// Spec 4.10's figure: the Planning group edits everything in #permits but cannot see
/// Personnel; HR manages Personnel and everything in it; J. Smith views only one document.
#[tokio::test]
async fn the_worked_example_of_spec_4_10() {
    let w = world().await;
    let planner = w.store.create_user(&w.ctx, "Pat").await.unwrap();
    let hr_person = w.store.create_user(&w.ctx, "Hana").await.unwrap();
    let smith = w.store.create_user(&w.ctx, "J. Smith").await.unwrap();
    let planning = w.store.create_group(&w.ctx, "Planning").await.unwrap();
    let hr = w.store.create_group(&w.ctx, "HR").await.unwrap();
    w.store
        .add_to_group(&w.ctx, planning, planner)
        .await
        .unwrap();
    w.store.add_to_group(&w.ctx, hr, hr_person).await.unwrap();

    let permits = new_box(&w, &w.ctx, w.space, "#permits").await;
    let plans = new_box(&w, &w.ctx, permits, "Plans").await;
    let personnel = new_box(&w, &w.ctx, w.space, "Personnel").await;
    let reviews = new_box(&w, &w.ctx, personnel, "Reviews").await;
    let review = new_box(&w, &w.ctx, reviews, "Review of J. Smith").await;

    w.store
        .grant(
            &w.ctx,
            w.space,
            planning,
            &role("coldline.viewer"),
            None,
            None,
        )
        .await
        .unwrap();
    w.store
        .grant(
            &w.ctx,
            permits,
            planning,
            &role("coldline.editor"),
            None,
            Some("planning work"),
        )
        .await
        .unwrap();
    let version = w.store.get(&w.ctx, personnel).await.unwrap().version;
    w.store
        .set_inherits(&w.ctx, personnel, version, false, false)
        .await
        .unwrap();
    w.store
        .grant(&w.ctx, personnel, hr, &role("coldline.manager"), None, None)
        .await
        .unwrap();
    w.store
        .grant(&w.ctx, review, smith, &role("coldline.viewer"), None, None)
        .await
        .unwrap();

    let pat = w.ctx_as(planner);
    let hana = w.ctx_as(hr_person);
    let js = w.ctx_as(smith);
    assert!(
        can(&w, &pat, plans, CoreVerb::Edit).await,
        "inherited from #permits"
    );
    assert!(can(&w, &pat, w.space, CoreVerb::View).await);
    assert!(!can(&w, &pat, w.space, CoreVerb::Edit).await);
    assert!(matches!(
        w.store.get(&pat, review).await,
        Err(StoreError::NotFound(_))
    ));
    assert!(can(&w, &hana, review, CoreVerb::Manage).await);
    assert!(matches!(
        w.store.get(&hana, permits).await,
        Err(StoreError::NotFound(_))
    ));
    assert!(can(&w, &js, review, CoreVerb::View).await);
    assert!(!can(&w, &js, review, CoreVerb::Comment).await);
    assert!(matches!(
        w.store.get(&js, reviews).await,
        Err(StoreError::NotFound(_))
    ));

    // What each sees in the space.
    let seen = |ctx: PermissionContext| {
        let store = w.store.clone();
        let space = w.space;
        async move {
            store
                .children(&ctx, space, false)
                .await
                .unwrap()
                .into_iter()
                .map(|o| o.id)
                .collect::<BTreeSet<_>>()
        }
    };
    assert_eq!(seen(pat.clone()).await, [permits].into());
    assert!(matches!(
        w.store.children(&hana, w.space, false).await,
        Err(StoreError::NotFound(_))
    ));
    assert_eq!(seen(w.ctx.clone()).await, [permits, personnel].into());

    // Changing teams takes effect at the next check (spec 10.3).
    w.store
        .remove_from_group(&w.ctx, planning, planner)
        .await
        .unwrap();
    w.store.add_to_group(&w.ctx, hr, planner).await.unwrap();
    assert!(matches!(
        w.store.get(&pat, plans).await,
        Err(StoreError::NotFound(_))
    ));
    assert!(can(&w, &pat, review, CoreVerb::Manage).await);
    w.check_boundaries().await;
}

#[tokio::test]
async fn sharing_never_escalates() {
    let w = world().await;
    let ed = w.store.create_user(&w.ctx, "Ed").await.unwrap();
    let mo = w.store.create_user(&w.ctx, "Mo").await.unwrap();
    let ow = w.store.create_user(&w.ctx, "Ow").await.unwrap();
    let other = w.store.create_user(&w.ctx, "Other").await.unwrap();
    let b = new_box(&w, &w.ctx, w.space, "Box").await;
    w.store
        .grant(&w.ctx, b, ed, &role("coldline.editor"), None, None)
        .await
        .unwrap();
    w.store
        .grant(&w.ctx, b, mo, &role("coldline.manager"), None, None)
        .await
        .unwrap();
    let owner_grant = w
        .store
        .grant(&w.ctx, b, ow, &role("coldline.owner"), None, None)
        .await
        .unwrap();

    // An Editor cannot share at all.
    assert!(matches!(
        w.store
            .grant(
                &w.ctx_as(ed),
                b,
                other,
                &role("coldline.viewer"),
                None,
                None
            )
            .await,
        Err(StoreError::Grant(GrantRefusal::NoShare))
    ));
    // A Manager shares roles up to Manager, but not Owner, and cannot remove an Owner.
    let mo_ctx = w.ctx_as(mo);
    let given = w
        .store
        .grant(&mo_ctx, b, other, &role("coldline.manager"), None, None)
        .await
        .unwrap();
    assert!(matches!(
        w.store
            .grant(&mo_ctx, b, other, &role("coldline.owner"), None, None)
            .await,
        Err(StoreError::Grant(GrantRefusal::OwnerOnly))
    ));
    assert!(matches!(
        w.store.revoke(&mo_ctx, owner_grant.id).await,
        Err(StoreError::Grant(GrantRefusal::OwnerOnly))
    ));
    w.store.revoke(&mo_ctx, given.id).await.unwrap();
    // An Owner, by grant, can.
    w.store.revoke(&w.ctx_as(ow), owner_grant.id).await.unwrap();
    // Only an Owner transfers ownership.
    let version = w.store.get(&w.ctx, b).await.unwrap().version;
    assert!(matches!(
        w.store.transfer_owner(&mo_ctx, b, version, mo).await,
        Err(StoreError::Forbidden { .. })
    ));
    // The same grant twice, an unknown role, and an expiry in the past are refused.
    assert!(matches!(
        w.store
            .grant(&w.ctx, b, ed, &role("coldline.editor"), None, None)
            .await,
        Err(StoreError::GrantExists)
    ));
    assert!(matches!(
        w.store
            .grant(&w.ctx, b, ed, &role("coldline.boss"), None, None)
            .await,
        Err(StoreError::Grant(GrantRefusal::UnknownRole(_)))
    ));
    let past = OffsetDateTime::now_utc() - Duration::minutes(1);
    assert!(matches!(
        w.store
            .grant(&w.ctx, b, other, &role("coldline.viewer"), Some(past), None)
            .await,
        Err(StoreError::ExpiryPassed)
    ));
    assert!(matches!(
        w.store
            .grant(
                &w.ctx,
                b,
                PrincipalId::generate(),
                &role("coldline.viewer"),
                None,
                None
            )
            .await,
        Err(StoreError::UnknownPrincipal(_))
    ));
    assert_eq!(w.store.grants_on(&w.ctx, b).await.unwrap().len(), 2);
}

#[tokio::test]
async fn grants_lapse_when_they_expire() {
    let w = world().await;
    let temp = w.store.create_user(&w.ctx, "Temp").await.unwrap();
    let b = new_box(&w, &w.ctx, w.space, "Box").await;
    let soon = OffsetDateTime::now_utc() + Duration::seconds(2);
    w.store
        .grant(&w.ctx, b, temp, &role("coldline.viewer"), Some(soon), None)
        .await
        .unwrap();
    let ctx = w.ctx_as(temp);
    assert!(can(&w, &ctx, b, CoreVerb::View).await);
    assert_eq!(
        w.store
            .children(&w.ctx, w.space, false)
            .await
            .unwrap()
            .len(),
        1
    );
    tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
    assert!(matches!(
        w.store.get(&ctx, b).await,
        Err(StoreError::NotFound(_))
    ));
}

#[tokio::test]
async fn stopping_inheritance_can_keep_what_was_inherited() {
    let w = world().await;
    let reader = w.store.create_user(&w.ctx, "Reader").await.unwrap();
    w.store
        .grant(
            &w.ctx,
            w.space,
            reader,
            &role("coldline.viewer"),
            None,
            None,
        )
        .await
        .unwrap();
    let kept = new_box(&w, &w.ctx, w.space, "Kept").await;
    let cut = new_box(&w, &w.ctx, w.space, "Cut").await;
    let ctx = w.ctx_as(reader);

    // Copying: nobody loses access by surprise (spec 4.10).
    let v = w.store.get(&w.ctx, kept).await.unwrap().version;
    w.store
        .set_inherits(&w.ctx, kept, v, false, true)
        .await
        .unwrap();
    assert!(can(&w, &ctx, kept, CoreVerb::View).await);
    let copied = w.store.grants_on(&w.ctx, kept).await.unwrap();
    assert_eq!(copied.len(), 1);
    assert_eq!(copied[0].principal, reader);
    // Without copying, inherited access stops at once.
    let v = w.store.get(&w.ctx, cut).await.unwrap().version;
    let cut_now = w
        .store
        .set_inherits(&w.ctx, cut, v, false, false)
        .await
        .unwrap();
    assert!(matches!(
        w.store.get(&ctx, cut).await,
        Err(StoreError::NotFound(_))
    ));
    // Turning it back on restores it, keeping the container's own grants.
    w.store
        .set_inherits(&w.ctx, cut, cut_now.version, true, false)
        .await
        .unwrap();
    assert!(can(&w, &ctx, cut, CoreVerb::View).await);
    // Only containers stop inheriting; the root never does; it needs `manage`.
    let note = w.new_note(kept, json!({})).await;
    assert!(matches!(
        w.store.set_inherits(&w.ctx, note.id, 1, false, true).await,
        Err(StoreError::InheritsOnNonContainer)
    ));
    assert!(matches!(
        w.store.set_inherits(&ctx, kept, 2, true, false).await,
        Err(StoreError::Forbidden { .. })
    ));
    let history = w.store.history(&w.ctx, cut).await.unwrap();
    assert_eq!(
        history
            .iter()
            .map(|(_, c, _)| c.as_str())
            .collect::<Vec<_>>(),
        ["create", "inherits", "inherits"]
    );
    w.check_boundaries().await;
}

/// The root is view-only for members and takes no grants; spaces follow the policy
/// (decision 0008, spec 10.2).
#[tokio::test]
async fn the_root_and_space_creation() {
    let w = world().await;
    let member = w.store.create_user(&w.ctx, "Mem").await.unwrap();
    let admin = w.store.create_user(&w.ctx, "Adm").await.unwrap();
    w.store
        .assign_org_role(&w.ctx, admin, OrgRole::Admin)
        .await
        .unwrap();
    let m = w.ctx_as(member);
    let a = w.ctx_as(admin);
    // Restricted spaces, which reach only their own grants; an open one reaches All Members,
    // which `tests/everyone.rs` tests (decision 0061).
    let space = |ctx: PermissionContext| {
        let store = w.store.clone();
        let root = w.root;
        async move {
            let mut new = NewObject::new(
                "coldline.space".parse().unwrap(),
                root,
                json!({ "name": "S" }),
            );
            new.inherits = false;
            store.create(&ctx, new).await
        }
    };

    assert!(can(&w, &m, w.root, CoreVerb::View).await);
    assert!(
        !can(&w, &w.ctx, w.root, CoreVerb::Share).await,
        "owning the root confers nothing"
    );
    assert!(matches!(
        w.store
            .grant(&w.ctx, w.root, member, &role("coldline.viewer"), None, None)
            .await,
        Err(StoreError::Grant(GrantRefusal::Root))
    ));
    // Members create spaces by default, and own them.
    let theirs = space(m.clone()).await.unwrap();
    assert_eq!(theirs.owner, member);
    // Members cannot see each other's restricted spaces without a grant.
    assert!(
        w.store
            .children(&w.ctx, w.root, false)
            .await
            .unwrap()
            .iter()
            .all(|o| o.id != theirs.id)
    );

    // Only Owners and Admins change the policy; then only they create spaces.
    assert!(matches!(
        w.store.set_space_creation(&m, SpaceCreation::Admins).await,
        Err(StoreError::Forbidden { .. })
    ));
    w.store
        .set_space_creation(&a, SpaceCreation::Admins)
        .await
        .unwrap();
    assert!(matches!(
        space(m.clone()).await,
        Err(StoreError::Forbidden { .. })
    ));
    space(a.clone()).await.unwrap();
    // Org roles grant no content: the Admin cannot see the member's space.
    assert!(matches!(
        w.store.get(&a, theirs.id).await,
        Err(StoreError::NotFound(_))
    ));
}

#[tokio::test]
async fn org_roles_and_people() {
    let w = world().await;
    let admin = w.store.create_user(&w.ctx, "Adm").await.unwrap();
    let member = w.store.create_user(&w.ctx, "Mem").await.unwrap();
    w.store
        .assign_org_role(&w.ctx, admin, OrgRole::Admin)
        .await
        .unwrap();
    let a = w.ctx_as(admin);
    let m = w.ctx_as(member);

    // Members manage nothing; Admins manage people but do not appoint Admins.
    assert!(matches!(
        w.store.create_user(&m, "X").await,
        Err(StoreError::Forbidden { .. })
    ));
    assert!(matches!(
        w.store.create_group(&m, "X").await,
        Err(StoreError::Forbidden { .. })
    ));
    let test: Namespace = "test".parse().unwrap();
    assert!(matches!(
        w.store
            .register_types(&m, &test, "[type.\"test.y\"]\nversion = 1\n")
            .await,
        Err(StoreError::Forbidden { .. })
    ));
    w.store.create_user(&a, "New").await.unwrap();
    assert!(matches!(
        w.store.assign_org_role(&a, member, OrgRole::Admin).await,
        Err(StoreError::Forbidden { .. })
    ));
    // An Admin cannot disable an Owner; the last active Owner cannot be removed or disabled.
    assert!(matches!(
        w.store.set_user_active(&a, w.ctx.actor(), false).await,
        Err(StoreError::Forbidden { .. })
    ));
    assert!(matches!(
        w.store.set_user_active(&w.ctx, w.ctx.actor(), false).await,
        Err(StoreError::LastOwner)
    ));
    assert!(matches!(
        w.store
            .remove_org_role(&w.ctx, w.ctx.actor(), OrgRole::Owner)
            .await,
        Err(StoreError::LastOwner)
    ));

    // A disabled user can do nothing, even with grants; re-enabled, they can again.
    w.store
        .grant(
            &w.ctx,
            w.space,
            member,
            &role("coldline.editor"),
            None,
            None,
        )
        .await
        .unwrap();
    w.store.set_user_active(&a, member, false).await.unwrap();
    assert!(matches!(
        w.store.get(&m, w.space).await,
        Err(StoreError::NotFound(_))
    ));
    assert!(matches!(
        w.store.root(&m).await,
        Err(StoreError::Forbidden { .. })
    ));
    w.store.set_user_active(&a, member, true).await.unwrap();
    assert!(can(&w, &m, w.space, CoreVerb::Edit).await);
    // A context naming nobody is refused.
    assert!(matches!(
        w.store
            .get(&w.ctx_as(PrincipalId::generate()), w.space)
            .await,
        Err(StoreError::UnknownActor(_))
    ));
}

#[tokio::test]
async fn groups_nest_but_not_in_circles_or_too_deep() {
    let w = world().await;
    let user = w.store.create_user(&w.ctx, "U").await.unwrap();
    let mut groups = Vec::new();
    for i in 0..=scribant_store::MAX_GROUP_NESTING {
        groups.push(
            w.store
                .create_group(&w.ctx, &format!("G{i}"))
                .await
                .unwrap(),
        );
    }
    w.store.add_to_group(&w.ctx, groups[0], user).await.unwrap();
    for pair in groups[..scribant_store::MAX_GROUP_NESTING].windows(2) {
        w.store
            .add_to_group(&w.ctx, pair[1], pair[0])
            .await
            .unwrap();
    }
    // A grant to the outermost group reaches the user through every level.
    let top = groups[scribant_store::MAX_GROUP_NESTING - 1];
    w.store
        .grant(&w.ctx, w.space, top, &role("coldline.viewer"), None, None)
        .await
        .unwrap();
    assert!(can(&w, &w.ctx_as(user), w.space, CoreVerb::View).await);
    // One more level is too deep; a loop is refused; so is a duplicate.
    assert!(matches!(
        w.store
            .add_to_group(&w.ctx, groups[scribant_store::MAX_GROUP_NESTING], top)
            .await,
        Err(StoreError::GroupTooDeep(8))
    ));
    assert!(matches!(
        w.store.add_to_group(&w.ctx, groups[0], top).await,
        Err(StoreError::GroupCycle)
    ));
    assert!(matches!(
        w.store.add_to_group(&w.ctx, groups[0], groups[0]).await,
        Err(StoreError::GroupCycle)
    ));
    assert!(matches!(
        w.store.add_to_group(&w.ctx, groups[0], user).await,
        Err(StoreError::AlreadyMember)
    ));
    assert!(matches!(
        w.store.add_to_group(&w.ctx, user, groups[0]).await,
        Err(StoreError::NotAGroup(_))
    ));
    assert!(matches!(
        w.store.create_group(&w.ctx, "g0").await,
        Err(StoreError::InvalidName(_))
    ));
}

/// Authors keep `edit` and `delete` after giving ownership away, unless the type turns the
/// author grant off (spec 4.12).
#[tokio::test]
async fn the_author_grant() {
    let w = world().await;
    let test: Namespace = "test".parse().unwrap();
    w.store
        .register_types(
            &w.ctx,
            &test,
            "[type.\"test.memo\"]\nversion = 1\nparents = [\"test.box\"]\ncapabilities = { author_grant = false }\n",
        )
        .await
        .unwrap();
    let writer = w.store.create_user(&w.ctx, "Wri").await.unwrap();
    let b = new_box(&w, &w.ctx, w.space, "Box").await;
    w.store
        .grant(&w.ctx, b, writer, &role("coldline.contributor"), None, None)
        .await
        .unwrap();
    let ctx = w.ctx_as(writer);
    let note = w
        .store
        .create(
            &ctx,
            NewObject::new("test.note".parse().unwrap(), b, json!({})),
        )
        .await
        .unwrap();
    let memo = w
        .store
        .create(
            &ctx,
            NewObject::new("test.memo".parse().unwrap(), b, json!({})),
        )
        .await
        .unwrap();
    let ada = w.ctx.actor();
    w.store.transfer_owner(&ctx, note.id, 1, ada).await.unwrap();
    w.store.transfer_owner(&ctx, memo.id, 1, ada).await.unwrap();
    assert!(can(&w, &ctx, note.id, CoreVerb::Edit).await);
    assert!(can(&w, &ctx, note.id, CoreVerb::Delete).await);
    assert!(!can(&w, &ctx, note.id, CoreVerb::Share).await);
    assert!(!can(&w, &ctx, memo.id, CoreVerb::Edit).await);
    assert!(
        can(&w, &ctx, memo.id, CoreVerb::View).await,
        "as a Contributor of the box"
    );
    // References are still checked for an author editing without ownership.
    let assigned = w
        .store
        .update(&ctx, note.id, 2, json!({ "related": memo.id }))
        .await;
    assert!(
        matches!(assigned, Err(StoreError::Reference { .. })),
        "memo is not a note"
    );
}

#[tokio::test]
async fn plugin_and_org_roles() {
    let w = world().await;
    let acme: Namespace = "acme".parse().unwrap();
    let (types, roles) = w
        .store
        .register_types(
            &w.ctx,
            &acme,
            r#"
[type."acme.ticket"]
version = 1
parents = ["coldline.space"]
verbs = ["ticket.assign"]

[type."acme.ticket".fields]
assignee = { kind = "principal" }

[role."acme.agent"]
verbs = ["view", "comment", "edit", "ticket.assign"]
types = ["acme.ticket"]
"#,
        )
        .await
        .unwrap();
    assert_eq!((types.len(), roles.len()), (1, 1));
    let agent = w.store.create_user(&w.ctx, "Agent").await.unwrap();
    let ticket = w
        .store
        .create(
            &w.ctx,
            NewObject::new(
                "acme.ticket".parse().unwrap(),
                w.space,
                json!({ "assignee": agent }),
            ),
        )
        .await
        .unwrap();
    let missing = w
        .store
        .update(
            &w.ctx,
            ticket.id,
            1,
            json!({ "assignee": PrincipalId::generate() }),
        )
        .await;
    assert!(matches!(missing, Err(StoreError::Reference { .. })));
    w.store
        .grant(&w.ctx, ticket.id, agent, &role("acme.agent"), None, None)
        .await
        .unwrap();
    let ctx = w.ctx_as(agent);
    let assign: Action = "ticket.assign".parse().unwrap();
    assert!(w.store.can(&ctx, ticket.id, &assign).await.unwrap());
    assert!(can(&w, &ctx, ticket.id, CoreVerb::Edit).await);
    // The role applies only to tickets.
    assert!(matches!(
        w.store
            .grant(&w.ctx, w.space, agent, &role("acme.agent"), None, None)
            .await,
        Err(StoreError::Grant(GrantRefusal::Inapplicable(_)))
    ));

    // The org's own roles, from any verbs; only Admins define them; in use, they stay.
    let verbs: BTreeSet<String> = ["view", "ticket.assign"].map(String::from).into();
    let triage = w
        .store
        .define_role(&w.ctx, "triage", &verbs, None)
        .await
        .unwrap();
    assert_eq!(triage.as_str(), "coldline.custom.triage");
    assert!(matches!(
        w.store.define_role(&ctx, "x", &verbs, None).await,
        Err(StoreError::Forbidden { .. })
    ));
    let g = w
        .store
        .grant(&w.ctx, ticket.id, agent, &triage, None, None)
        .await
        .unwrap();
    assert!(matches!(
        w.store.delete_role(&w.ctx, &triage).await,
        Err(StoreError::RoleInUse(_))
    ));
    w.store.revoke(&w.ctx, g.id).await.unwrap();
    w.store.delete_role(&w.ctx, &triage).await.unwrap();
    assert!(matches!(
        w.store.delete_role(&w.ctx, &role("coldline.viewer")).await,
        Err(StoreError::Role(_))
    ));
    // Another plugin cannot supply a role in `acme`.
    let other: Namespace = "other".parse().unwrap();
    assert!(matches!(
        w.store
            .register_types(&w.ctx, &other, "[role.\"acme.boss\"]\nverbs = [\"view\"]\n")
            .await,
        Err(StoreError::Role(_))
    ));
}
