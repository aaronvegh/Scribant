//! Implicit grants from fields (spec 4.12, decision 0030), against a real PostgreSQL:
//! conversation members, mail recipients with a hidden Bcc line, and a mailbox held by a
//! group. Each read path is checked for what a hidden field shows each reader.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use common::{World, world};
use scribant_authz::{Action, CoreVerb};
use scribant_model::{Namespace, Object, ObjectId, PrincipalId, Query, RoleName};
use scribant_store::{NewObject, PermissionContext, Scope, StoreError};
use serde_json::{Map, Value, json};

const MESSAGING: &str = r#"
[type."msg.conversation"]
version = 1
parents = ["coldline.space"]
capabilities = { container = ["msg.message"] }

[type."msg.conversation".fields]
title   = { kind = "text" }
members = { kind = "list", of = { kind = "principal" }, grants = "coldline.contributor" }

[type."msg.message"]
version = 1
parents = ["msg.conversation"]

[type."msg.message".fields]
text = { kind = "text" }

[type."msg.mail"]
version = 1
parents = ["coldline.space"]

[type."msg.mail".fields]
subject = { kind = "text", column = true }
to      = { kind = "list", of = { kind = "principal" }, grants = "coldline.commenter" }
bcc     = { kind = "list", of = { kind = "principal" }, grants = "coldline.commenter", hidden = true }

[type."msg.mailbox"]
version = 1
parents = ["coldline.space"]
capabilities = { container = ["msg.folder"] }

[type."msg.mailbox".fields]
holder = { kind = "principal", grants = "coldline.manager", required = true }

[type."msg.folder"]
version = 1
parents = ["msg.mailbox"]

[type."msg.folder".fields]
name = { kind = "text" }
"#;

struct Org {
    w: World,
    ada: PermissionContext,
    bob: PermissionContext,
    cy: PermissionContext,
    dan: PermissionContext,
}

async fn org() -> Org {
    let w = world().await;
    let ns: Namespace = "msg".parse().unwrap();
    w.store
        .register_types(&w.ctx, &ns, MESSAGING)
        .await
        .unwrap();
    let mut people = Vec::new();
    for name in ["Bob", "Cy", "Dan"] {
        people.push(w.ctx_as(w.store.create_user(&w.ctx, name).await.unwrap()));
    }
    Org {
        ada: w.ctx.clone(),
        bob: people[0].clone(),
        cy: people[1].clone(),
        dan: people[2].clone(),
        w,
    }
}

fn id(p: &PermissionContext) -> Value {
    json!(p.actor().to_string())
}

impl Org {
    async fn create(
        &self,
        who: &PermissionContext,
        type_name: &str,
        parent: ObjectId,
        body: Value,
    ) -> Object {
        self.w
            .store
            .create(
                who,
                NewObject::new(type_name.parse().unwrap(), parent, body),
            )
            .await
            .unwrap()
    }

    async fn can(&self, who: &PermissionContext, id: ObjectId, verb: CoreVerb) -> bool {
        self.w
            .store
            .can(who, id, &Action::Core(verb))
            .await
            .unwrap_or(false)
    }

    async fn update(
        &self,
        who: &PermissionContext,
        o: &Object,
        body: Value,
    ) -> Result<Object, StoreError> {
        let current = self.w.store.get(&self.ada, o.id).await.unwrap();
        self.w.store.update(who, o.id, current.version, body).await
    }
}

#[tokio::test]
async fn conversation_members_see_its_history_and_lose_it_when_removed() {
    let o = org().await;
    let talk = o
        .create(
            &o.ada,
            "msg.conversation",
            o.w.space,
            json!({ "title": "Launch", "members": [id(&o.bob)] }),
        )
        .await;
    let first = o
        .create(&o.ada, "msg.message", talk.id, json!({ "text": "hi" }))
        .await;

    // Bob is a Contributor: he sees the conversation and its history, and may write in it,
    // but not change it. Cy sees nothing.
    assert!(o.can(&o.bob, talk.id, CoreVerb::View).await);
    assert!(o.can(&o.bob, first.id, CoreVerb::View).await);
    assert!(o.can(&o.bob, talk.id, CoreVerb::CreateChild).await);
    assert!(!o.can(&o.bob, talk.id, CoreVerb::Edit).await);
    o.create(&o.bob, "msg.message", talk.id, json!({ "text": "hello" }))
        .await;
    assert!(matches!(
        o.w.store.get(&o.cy, first.id).await,
        Err(StoreError::NotFound(_))
    ));
    let seen = o.w.store.children(&o.bob, talk.id, false).await.unwrap();
    assert_eq!(seen.len(), 2);

    // The grant is listed with its field, and only the field changes it.
    let grants = o.w.store.grants_on(&o.ada, talk.id).await.unwrap();
    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0].principal, o.bob.actor());
    assert_eq!(grants[0].role.as_str(), "coldline.contributor");
    assert_eq!(
        grants[0]
            .field
            .as_ref()
            .map(scribant_model::FieldName::as_str),
        Some("members")
    );
    assert!(matches!(
        o.w.store.revoke(&o.ada, grants[0].id).await,
        Err(StoreError::FieldGrant(_))
    ));

    // Adding Cy lets her see the history (spec 4.12); her client learns of it through an
    // event that may change access.
    o.update(&o.ada, &talk, json!({ "members": [id(&o.bob), id(&o.cy)] }))
        .await
        .unwrap();
    assert!(o.can(&o.cy, first.id, CoreVerb::View).await);
    let mut reader = o.w.store.reader(&o.cy).await.unwrap();
    let events = reader.events_after(0, 1000).await.unwrap();
    let last = events
        .iter()
        .rev()
        .find(|e| e.object_id == Some(talk.id))
        .unwrap();
    assert_eq!(last.reach, scribant_store::Reach::Subtree);
    reader.finish().await.unwrap();

    // Taking Bob out takes his access away, history included.
    o.update(&o.ada, &talk, json!({ "members": [id(&o.cy)] }))
        .await
        .unwrap();
    assert!(matches!(
        o.w.store.get(&o.bob, first.id).await,
        Err(StoreError::NotFound(_))
    ));

    // Changing members is sharing: an Editor without `share` may not, nor give more than
    // they hold.
    let editor: RoleName = "coldline.editor".parse().unwrap();
    o.w.store
        .grant(&o.ada, talk.id, o.dan.actor(), &editor, None, None)
        .await
        .unwrap();
    assert!(
        o.update(&o.dan, &talk, json!({ "title": "Renamed" }))
            .await
            .is_ok()
    );
    assert!(matches!(
        o.update(&o.dan, &talk, json!({ "members": [id(&o.cy), id(&o.bob)] }))
            .await,
        Err(StoreError::Grant(scribant_authz::GrantRefusal::NoShare))
    ));
    assert!(matches!(
        o.update(&o.dan, &talk, json!({ "members": [] })).await,
        Err(StoreError::Grant(scribant_authz::GrantRefusal::NoShare))
    ));
    // Each person once.
    assert!(matches!(
        o.update(&o.ada, &talk, json!({ "members": [id(&o.cy), id(&o.cy)] }))
            .await,
        Err(StoreError::Body(_))
    ));
    o.w.check_boundaries().await;
}

#[tokio::test]
async fn a_hidden_bcc_line_shows_each_reader_only_themselves() {
    let o = org().await;
    let mail = o
        .create(
            &o.ada,
            "msg.mail",
            o.w.space,
            json!({ "subject": "Plans", "to": [id(&o.bob)], "bcc": [id(&o.cy)] }),
        )
        .await;
    // The sender sees the whole body.
    assert_eq!(mail.body["bcc"], json!([id(&o.cy)]));
    assert_eq!(
        o.w.store.get(&o.ada, mail.id).await.unwrap().body["bcc"],
        json!([id(&o.cy)])
    );

    // The stored body never holds it.
    let raw: Value = {
        let pool = o.w.raw().await;
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
            .bind(o.ada.org().to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        let body: Value = sqlx::query_scalar("SELECT body FROM objects WHERE id = $1")
            .bind(mail.id.as_uuid())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        body
    };
    assert!(raw.get("bcc").is_none(), "{raw}");

    // Both recipients may comment; Bob sees no Bcc line, and Cy sees only herself.
    assert!(o.can(&o.bob, mail.id, CoreVerb::Comment).await);
    assert!(o.can(&o.cy, mail.id, CoreVerb::Comment).await);
    assert!(!o.can(&o.dan, mail.id, CoreVerb::View).await);
    let bob = o.w.store.get(&o.bob, mail.id).await.unwrap();
    assert!(bob.body.get("bcc").is_none());
    assert_eq!(bob.body["to"], json!([id(&o.bob)]));
    assert_eq!(
        o.w.store.get(&o.cy, mail.id).await.unwrap().body["bcc"],
        json!([id(&o.cy)])
    );

    // Every other way of reading agrees.
    let bcc_of = |objects: &[Object]| {
        objects
            .iter()
            .find(|x| x.id == mail.id)
            .map(|x| x.body.get("bcc").cloned())
    };
    let listed = o.w.store.children(&o.bob, o.w.space, false).await;
    // Bob cannot see the space itself, only the mail.
    assert!(listed.is_err());
    let queried =
        o.w.store
            .query(&o.bob, &Query::new("msg.mail".parse().unwrap()))
            .await
            .unwrap();
    assert_eq!(bcc_of(&queried.items), Some(None));
    let queried =
        o.w.store
            .query(&o.cy, &Query::new("msg.mail".parse().unwrap()))
            .await
            .unwrap();
    assert_eq!(bcc_of(&queried.items), Some(Some(json!([id(&o.cy)]))));
    let queried =
        o.w.store
            .query(&o.ada, &Query::new("msg.mail".parse().unwrap()))
            .await
            .unwrap();
    assert_eq!(bcc_of(&queried.items), Some(Some(json!([id(&o.cy)]))));
    for (who, expected) in [(&o.bob, None), (&o.cy, Some(json!([id(&o.cy)])))] {
        let mut reader = o.w.store.reader(who).await.unwrap();
        let visible = reader.visible(&[Scope::Object(mail.id)]).await.unwrap();
        assert_eq!(bcc_of(&visible), Some(expected.clone()));
        let events = reader.events_after(0, 1000).await.unwrap();
        let shown: Vec<Object> = events.into_iter().filter_map(|e| e.object).collect();
        assert_eq!(bcc_of(&shown), Some(expected));
        reader.finish().await.unwrap();
    }
    let history = o.w.store.history(&o.bob, mail.id).await.unwrap();
    assert!(
        !history
            .iter()
            .any(|(_, _, change)| change.to_string().contains(&o.cy.actor().to_string()))
    );

    // Grants on it, as each sees them.
    let grants = |who| {
        let store = o.w.store.clone();
        let mail = mail.id;
        async move {
            let mut principals: Vec<PrincipalId> = store
                .grants_on(who, mail)
                .await
                .unwrap()
                .into_iter()
                .map(|g| g.principal)
                .collect();
            principals.sort();
            principals
        }
    };
    let mut both = vec![o.bob.actor(), o.cy.actor()];
    both.sort();
    assert_eq!(grants(&o.ada).await, both);
    assert_eq!(grants(&o.bob).await, vec![o.bob.actor()]);
    let mut cy_sees = vec![o.bob.actor(), o.cy.actor()];
    cy_sees.sort();
    assert_eq!(grants(&o.cy).await, cy_sees);
    let cy_grant =
        o.w.store
            .grants_on(&o.ada, mail.id)
            .await
            .unwrap()
            .into_iter()
            .find(|g| g.principal == o.cy.actor())
            .unwrap();
    assert!(matches!(
        o.w.store.revoke(&o.bob, cy_grant.id).await,
        Err(StoreError::NoSuchGrant(_))
    ));

    // An Editor who cannot see the Bcc line may change the rest, and the line stays; they
    // may not touch it.
    let editor: RoleName = "coldline.editor".parse().unwrap();
    o.w.store
        .grant(&o.ada, mail.id, o.dan.actor(), &editor, None, None)
        .await
        .unwrap();
    let edited = o
        .update(&o.dan, &mail, json!({ "subject": "Plans, again" }))
        .await
        .unwrap();
    assert!(edited.body.get("bcc").is_none());
    assert!(o.can(&o.cy, mail.id, CoreVerb::View).await);
    assert!(matches!(
        o.update(&o.dan, &mail, json!({ "bcc": [] })).await,
        Err(StoreError::Forbidden { .. })
    ));

    // A change made on an old version conflicts, and the sender is shown the line.
    let stale = mail.version;
    match o
        .w
        .store
        .update(&o.ada, mail.id, stale, json!({ "subject": "Mine" }))
        .await
    {
        Err(StoreError::Conflict {
            current: Some(current),
            ..
        }) => {
            assert_eq!(current.body["bcc"], json!([id(&o.cy)]));
        }
        other => panic!("expected a conflict, got {other:?}"),
    }

    // The sender may change it; only the Bcc line changes, yet it is a change.
    let moved = o
        .update(&o.ada, &mail, json!({ "bcc": [id(&o.dan), id(&o.cy)] }))
        .await
        .unwrap();
    assert_eq!(moved.body["bcc"], json!([id(&o.dan), id(&o.cy)]));
    assert_eq!(moved.version, edited.version + 1);
    assert_eq!(
        o.w.store.get(&o.dan, mail.id).await.unwrap().body["bcc"],
        json!([id(&o.dan)])
    );
    let unchanged = o
        .update(&o.ada, &mail, json!({ "bcc": [id(&o.dan), id(&o.cy)] }))
        .await
        .unwrap();
    assert_eq!(unchanged.version, moved.version);
    o.w.check_boundaries().await;
}

#[tokio::test]
async fn a_mailbox_held_by_a_group_is_managed_by_its_members() {
    let o = org().await;
    let support = o.w.store.create_group(&o.ada, "Support").await.unwrap();
    o.w.store
        .add_to_group(&o.ada, support, o.bob.actor())
        .await
        .unwrap();
    let mailbox = o
        .create(
            &o.ada,
            "msg.mailbox",
            o.w.space,
            json!({ "holder": support.to_string() }),
        )
        .await;
    let folder = o
        .create(&o.ada, "msg.folder", mailbox.id, json!({ "name": "Inbox" }))
        .await;
    assert!(o.can(&o.bob, mailbox.id, CoreVerb::Manage).await);
    assert!(o.can(&o.bob, folder.id, CoreVerb::Edit).await);
    assert!(!o.can(&o.cy, folder.id, CoreVerb::View).await);
    o.w.store
        .add_to_group(&o.ada, support, o.cy.actor())
        .await
        .unwrap();
    assert!(o.can(&o.cy, folder.id, CoreVerb::Manage).await);
    o.w.store
        .remove_from_group(&o.ada, support, o.bob.actor())
        .await
        .unwrap();
    assert!(!o.can(&o.bob, folder.id, CoreVerb::View).await);
    // A Manager through the field may hand the mailbox to someone else.
    let mut handover = Map::new();
    handover.insert("holder".into(), id(&o.dan));
    let current = o.w.store.get(&o.cy, mailbox.id).await.unwrap();
    o.w.store
        .update(&o.cy, mailbox.id, current.version, Value::Object(handover))
        .await
        .unwrap();
    assert!(o.can(&o.dan, folder.id, CoreVerb::Manage).await);
    assert!(!o.can(&o.cy, folder.id, CoreVerb::View).await);
    o.w.check_boundaries().await;
}

#[tokio::test]
async fn a_granting_field_names_a_role_that_applies() {
    let w = world().await;
    let ns: Namespace = "bad".parse().unwrap();
    for (role, ok) in [
        ("coldline.viewer", true),
        ("coldline.nonesuch", false),
        ("test.someone_elses", false),
        ("bad.unknown", false),
    ] {
        let manifest = format!(
            "[type.\"bad.t{n}\"]\nversion = 1\nparents = [\"coldline.space\"]\n[type.\"bad.t{n}\".fields]\nwho = {{ kind = \"principal\", grants = \"{role}\" }}\n",
            n = role.len()
        );
        let got = w.store.register_types(&w.ctx, &ns, &manifest).await;
        assert_eq!(got.is_ok(), ok, "{role}: {got:?}");
    }
}
