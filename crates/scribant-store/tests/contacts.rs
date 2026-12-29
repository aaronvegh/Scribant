//! External contacts (spec 4.8, 8.3), against a real PostgreSQL: outside addresses that mail
//! can name, which hold no grant, join no group and are not in the directory. A contact in a
//! granting field is kept beside the field's grants, in its place, and a Bcc to a contact stays
//! hidden as any Bcc does (decision 0030).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use common::{World, world};
use scribant_authz::CoreVerb;
use scribant_model::{EmailAddress, Namespace, Object, ObjectId, PrincipalId, builtin};
use scribant_store::{Contact, NewObject, PermissionContext, StoreError};
use serde_json::{Value, json};
use sqlx::Row as _;

const MEMOS: &str = r#"
[type."memo.mail"]
version = 1
parents = ["coldline.space"]

[type."memo.mail".fields]
subject = { kind = "text" }
to      = { kind = "list", of = { kind = "principal" }, grants = "coldline.commenter", contacts = true }
bcc     = { kind = "list", of = { kind = "principal" }, grants = "coldline.commenter", hidden = true, contacts = true }
members = { kind = "list", of = { kind = "principal" }, grants = "coldline.viewer" }
owner_of = { kind = "principal" }
"#;

struct Org {
    w: World,
    ada: PermissionContext,
    bob: PermissionContext,
    cy: PermissionContext,
}

async fn org() -> Org {
    let w = world().await;
    let ns: Namespace = "memo".parse().unwrap();
    w.store.register_types(&w.ctx, &ns, MEMOS).await.unwrap();
    let mut people = Vec::new();
    for name in ["Bob", "Cy"] {
        people.push(w.ctx_as(w.store.create_user(&w.ctx, name).await.unwrap()));
    }
    Org {
        ada: w.ctx.clone(),
        bob: people[0].clone(),
        cy: people[1].clone(),
        w,
    }
}

fn address(text: &str) -> EmailAddress {
    EmailAddress::parse(text).unwrap()
}

fn ids(value: Option<&Value>) -> Vec<PrincipalId> {
    value
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|v| v.as_str().unwrap().parse().unwrap())
                .collect()
        })
        .unwrap_or_default()
}

impl Org {
    async fn contact(&self, who: &PermissionContext, text: &str) -> Contact {
        self.w
            .store
            .find_contact(who, &address(text), None)
            .await
            .unwrap()
    }

    async fn read(&self, who: &PermissionContext, id: ObjectId) -> Option<Object> {
        match self.w.store.get(who, id).await {
            Ok(object) => Some(object),
            Err(StoreError::NotFound(_)) => None,
            Err(e) => panic!("{e}"),
        }
    }

    async fn readable(
        &self,
        who: &PermissionContext,
        contacts: &[PrincipalId],
    ) -> Vec<PrincipalId> {
        self.w
            .store
            .contacts(who, contacts)
            .await
            .unwrap()
            .into_iter()
            .map(|c| c.id)
            .collect()
    }

    /// How many rows `sql`, with `$1` bound to `id`, counts, read as the store's role in the org.
    async fn count(&self, sql: &'static str, id: ObjectId) -> i64 {
        let pool = self.w.raw().await;
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
            .bind(self.ada.org().to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        let n: i64 = sqlx::query(sql)
            .bind(id.as_uuid())
            .fetch_one(&mut *tx)
            .await
            .unwrap()
            .try_get("n")
            .unwrap();
        tx.commit().await.unwrap();
        n
    }

    /// Runs `sql` with `$1` and `$2` bound, as the store's role in the org.
    async fn execute(
        &self,
        sql: &'static str,
        a: uuid::Uuid,
        b: uuid::Uuid,
    ) -> Result<(), sqlx::Error> {
        let pool = self.w.raw().await;
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
            .bind(self.ada.org().to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query(sql).bind(a).bind(b).execute(&mut *tx).await?;
        tx.rollback().await.unwrap();
        Ok(())
    }
}

#[tokio::test]
async fn one_address_is_one_contact_whoever_finds_it() {
    let o = org().await;
    let first =
        o.w.store
            .find_contact(
                &o.ada,
                &address("Grace@Example.org"),
                Some("  Grace Hopper "),
            )
            .await
            .unwrap();
    assert_eq!(first.address.as_str(), "grace@example.org");
    assert_eq!(first.name.as_deref(), Some("Grace Hopper"));
    // The same address, however written, is the same contact; it keeps its first name.
    let again =
        o.w.store
            .find_contact(&o.bob, &address(" grace@EXAMPLE.org"), Some("G."))
            .await
            .unwrap();
    assert_eq!(again, first);
    // Without a name, a contact's name is its address, and it has no display name.
    let plain = o.contact(&o.ada, "linus@example.org").await;
    assert_ne!(plain.id, first.id);
    assert_eq!(plain.name, None);
    // A name is checked as any name is.
    assert!(matches!(
        o.w.store
            .find_contact(&o.ada, &address("x@example.org"), Some("   "))
            .await,
        Err(StoreError::InvalidName(_))
    ));
    // A disabled member finds nobody.
    o.w.store
        .set_user_active(&o.ada, o.cy.actor(), false)
        .await
        .unwrap();
    assert!(matches!(
        o.w.store
            .find_contact(&o.cy, &address("grace@example.org"), None)
            .await,
        Err(StoreError::Forbidden { .. })
    ));
    // Contacts are not in the directory, as people or as groups.
    let directory = o.w.store.directory(&o.bob).await.unwrap();
    for contact in [first.id, plain.id] {
        assert!(!directory.people.iter().any(|p| p.id == contact));
        assert!(!directory.groups.iter().any(|g| g.id == contact));
    }
    assert_eq!(directory.people.len(), 3);
    // Making one is audited; finding one again is not.
    let actions = o.w.audit_actions(o.ada.org()).await;
    assert_eq!(
        actions.iter().filter(|a| *a == "contact_created").count(),
        2
    );
}

#[tokio::test]
async fn a_contact_holds_no_grant_and_joins_no_group() {
    let o = org().await;
    let grace = o.contact(&o.ada, "grace@example.org").await;
    let commenter = "coldline.commenter".parse().unwrap();
    assert!(matches!(
        o.w.store
            .grant(&o.ada, o.w.space, grace.id, &commenter, None, None)
            .await,
        Err(StoreError::ExternalContact(id)) if id == grace.id
    ));
    let group = o.w.store.create_group(&o.ada, "Friends").await.unwrap();
    assert!(matches!(
        o.w.store.add_to_group(&o.ada, group, grace.id).await,
        Err(StoreError::ExternalContact(id)) if id == grace.id
    ));
    assert!(matches!(
        o.w.store
            .add_to_group(&o.ada, grace.id, o.bob.actor())
            .await,
        Err(StoreError::NotAGroup(_))
    ));
    assert!(!o.w.store.is_member(&o.ada, grace.id, group).await.unwrap());

    // The database refuses them too, whatever code writes the row.
    let refused = |result: Result<(), sqlx::Error>| match result {
        Err(sqlx::Error::Database(e)) => {
            assert!(
                e.message().contains("external contact") || e.is_foreign_key_violation(),
                "{e}"
            );
        }
        other => panic!("not refused: {other:?}"),
    };
    refused(
        o.execute(
            "INSERT INTO grants (id, org_id, object_id, principal_id, role, granted_by, granted_at) \
             SELECT gen_random_uuid(), org_id, id, $2, 'coldline.viewer', owner, now() FROM objects WHERE id = $1",
            o.w.space.as_uuid(),
            grace.id.as_uuid(),
        )
        .await,
    );
    refused(
        o.execute(
            "INSERT INTO group_members (org_id, group_id, member_id, added_at, added_by) \
             SELECT org_id, $1, $2, now(), $1 FROM principals WHERE id = $1",
            group.as_uuid(),
            grace.id.as_uuid(),
        )
        .await,
    );
    refused(
        o.execute(
            "INSERT INTO org_role_assignments (org_id, user_id, role, assigned_at) \
             SELECT org_id, $2, 'admin', now() FROM principals WHERE id = $1",
            o.ada.actor().as_uuid(),
            grace.id.as_uuid(),
        )
        .await,
    );
    // A grant naming someone else is moved onto the contact: refused as well.
    let bob_grant =
        o.w.store
            .grant(&o.ada, o.w.space, o.bob.actor(), &commenter, None, None)
            .await
            .unwrap();
    refused(
        o.execute(
            "UPDATE grants SET principal_id = $2 WHERE id = $1",
            bob_grant.id.as_uuid(),
            grace.id.as_uuid(),
        )
        .await,
    );
}

#[tokio::test]
async fn mail_to_a_contact_grants_it_nothing_and_a_bcc_to_one_stays_hidden() {
    let o = org().await;
    let grace = o.contact(&o.ada, "grace@example.org").await;
    let linus = o.contact(&o.ada, "linus@example.org").await;
    let memo = o
        .w
        .store
        .create(
            &o.ada,
            NewObject::new(
                "memo.mail".parse().unwrap(),
                o.w.space,
                json!({ "subject": "Plans", "to": [o.bob.actor(), grace.id], "bcc": [linus.id] }),
            ),
        )
        .await
        .unwrap();

    // Only Bob is granted anything; the contacts are kept in their places, Linus hidden.
    assert_eq!(
        o.count(
            "SELECT count(*) AS n FROM grants WHERE object_id = $1 AND field IS NOT NULL",
            memo.id
        )
        .await,
        1
    );
    assert_eq!(
        o.count(
            "SELECT count(*) AS n FROM field_contacts WHERE object_id = $1 AND field = 'to' AND position = 1 AND NOT hidden",
            memo.id
        )
        .await,
        1
    );
    assert_eq!(
        o.count(
            "SELECT count(*) AS n FROM field_contacts WHERE object_id = $1 AND field = 'bcc' AND position = 0 AND hidden",
            memo.id
        )
        .await,
        1
    );
    // The stored body never holds the Bcc line.
    assert_eq!(
        o.count(
            "SELECT count(*) AS n FROM objects WHERE id = $1 AND body ? 'bcc'",
            memo.id
        )
        .await,
        0
    );

    // The sender sees the whole of it, in order.
    let mine = o.read(&o.ada, memo.id).await.unwrap();
    assert_eq!(ids(mine.body.get("to")), [o.bob.actor(), grace.id]);
    assert_eq!(ids(mine.body.get("bcc")), [linus.id]);
    assert_eq!(memo.body, mine.body);
    // Bob sees Grace on the To line, and no Bcc line: Linus is not him.
    let bobs = o.read(&o.bob, memo.id).await.unwrap();
    assert_eq!(ids(bobs.body.get("to")), [o.bob.actor(), grace.id]);
    assert!(bobs.body.get("bcc").is_none());
    // Cy sees nothing of it.
    assert!(o.read(&o.cy, memo.id).await.is_none());

    // Who may read a contact: whoever found it, or sees it named.
    let mut both = vec![grace.id, linus.id];
    both.sort();
    assert_eq!(o.readable(&o.ada, &[linus.id, grace.id]).await, both);
    assert_eq!(o.readable(&o.bob, &[grace.id, linus.id]).await, [grace.id]);
    assert!(o.readable(&o.cy, &[grace.id, linus.id]).await.is_empty());
    // An id that is not a contact is left out, as is an unknown one.
    assert!(
        o.readable(&o.ada, &[o.bob.actor(), PrincipalId::generate()])
            .await
            .is_empty()
    );
    // Cy finds Linus by his address, and then reads him.
    o.contact(&o.cy, "LINUS@example.org").await;
    assert_eq!(o.readable(&o.cy, &[grace.id, linus.id]).await, [linus.id]);

    // Changing the lines moves the contacts, and grants nothing new: no access changes.
    let changed =
        o.w.store
            .update(
                &o.ada,
                memo.id,
                mine.version,
                json!({ "to": [grace.id], "bcc": [linus.id, o.cy.actor()] }),
            )
            .await
            .unwrap();
    assert_eq!(ids(changed.body.get("to")), [grace.id]);
    assert_eq!(ids(changed.body.get("bcc")), [linus.id, o.cy.actor()]);
    assert!(o.read(&o.bob, memo.id).await.is_none());
    let cys = o.read(&o.cy, memo.id).await.unwrap();
    assert_eq!(ids(cys.body.get("bcc")), [o.cy.actor()]);
    assert_eq!(
        o.count(
            "SELECT count(*) AS n FROM field_contacts WHERE object_id = $1",
            memo.id
        )
        .await,
        2
    );
    // Only the contacts changing grants nothing, and touches nobody's access.
    let before = o
        .count(
            "SELECT count(*) AS n FROM grants WHERE object_id = $1",
            memo.id,
        )
        .await;
    let current = o.read(&o.ada, memo.id).await.unwrap();
    o.w.store
        .update(&o.ada, memo.id, current.version, json!({ "to": [] }))
        .await
        .unwrap();
    assert_eq!(
        o.count(
            "SELECT count(*) AS n FROM grants WHERE object_id = $1",
            memo.id
        )
        .await,
        before
    );
    let mut reader = o.w.store.reader(&o.ada).await.unwrap();
    let events = reader.events_after(0, 1000).await.unwrap();
    let last = events
        .iter()
        .rev()
        .find(|e| e.object_id == Some(memo.id))
        .unwrap();
    assert_eq!(last.reach, scribant_store::Reach::None);
    reader.finish().await.unwrap();
    assert!(
        !o.w.store
            .can(
                &o.bob,
                memo.id,
                &scribant_authz::Action::Core(CoreVerb::View)
            )
            .await
            .unwrap_or(false)
    );
}

#[tokio::test]
async fn mail_items_address_contacts_through_the_mail_app() {
    let o = org().await;
    let app: Namespace = builtin::MAIL_APP.parse().unwrap();
    let mail = PermissionContext::for_app(o.ada.org(), o.ada.actor(), app);
    let container = o.w.store.mail_container(&mail).await.unwrap();
    let from =
        o.w.store
            .personal_mailbox(&mail, o.ada.actor())
            .await
            .unwrap();
    // Mail to outside addresses goes from a mailbox with an external address (decision 0099).
    common::mail_domain(&o.w, &o.w.ctx, "acme.example", true).await;
    o.w.store
        .add_mail_address(
            &o.w.ctx,
            "ada@acme.example",
            scribant_store::AddressTarget::User(o.ada.actor()),
        )
        .await
        .unwrap();
    let bob =
        o.w.store
            .personal_mailbox(&mail, o.bob.actor())
            .await
            .unwrap();
    let grace = o.contact(&o.ada, "grace@example.org").await;
    let linus = o.contact(&o.ada, "linus@example.org").await;
    let item =
        o.w.store
            .create(
                &mail,
                NewObject::new(
                    builtin::mail_item(),
                    container.id,
                    json!({
                        "subject": "Hello",
                        "from": from.audience,
                        "to": [grace.id],
                        "cc": [bob.audience],
                        "bcc": [linus.id],
                    }),
                ),
            )
            .await
            .unwrap();
    assert_eq!(
        o.count(
            "SELECT count(*) AS n FROM field_contacts WHERE object_id = $1",
            item.id
        )
        .await,
        2
    );
    assert_eq!(
        o.count(
            "SELECT count(*) AS n FROM grants g JOIN principals p ON p.id = g.principal_id \
             WHERE g.object_id = $1 AND p.kind = 'contact'",
            item.id
        )
        .await,
        0
    );
    let bobs = o.read(&o.bob, item.id).await.unwrap();
    assert_eq!(ids(bobs.body.get("to")), [grace.id]);
    assert!(bobs.body.get("bcc").is_none());
    let adas = o.read(&o.ada, item.id).await.unwrap();
    assert_eq!(ids(adas.body.get("bcc")), [linus.id]);
    assert_eq!(o.readable(&o.bob, &[grace.id, linus.id]).await, [grace.id]);
}

/// Whether `result` is the refusal of a contact named in a field that cannot name one.
fn refused_contact(result: Result<Object, StoreError>, at: &str) -> bool {
    match result {
        Err(StoreError::Reference { path, message }) => {
            path.contains(at) && message.contains("external contact")
        }
        Err(other) => panic!("refused otherwise: {other}"),
        Ok(_) => false,
    }
}

#[tokio::test]
async fn only_a_field_that_declares_contacts_may_name_one() {
    let o = org().await;
    let grace = o.contact(&o.ada, "grace@example.org").await;
    let new = |body: Value| NewObject::new("memo.mail".parse().unwrap(), o.w.space, body);

    // A granting field, or a plain principal field, that does not declare `contacts`.
    for (body, at) in [
        (json!({ "members": [grace.id] }), "members"),
        (json!({ "owner_of": grace.id }), "owner_of"),
    ] {
        assert!(refused_contact(
            o.w.store.create(&o.ada, new(body)).await,
            at
        ));
    }
    // Nor may an edit put one there; the mail fields still take one.
    let memo =
        o.w.store
            .create(
                &o.ada,
                new(json!({ "to": [grace.id], "members": [o.bob.actor()] })),
            )
            .await
            .unwrap();
    assert!(refused_contact(
        o.w.store
            .update(
                &o.ada,
                memo.id,
                memo.version,
                json!({ "members": [grace.id] })
            )
            .await,
        "members"
    ));

    // Chat, even as the Chat app: a conversation's participants and a message's mentions.
    let app: Namespace = builtin::CHAT_APP.parse().unwrap();
    let chat = PermissionContext::for_app(o.ada.org(), o.ada.actor(), app);
    let container = o.w.store.direct_container(&o.ada).await.unwrap();
    let mut direct = NewObject::new(
        builtin::chat_direct(),
        container.id,
        json!({ "participants": [o.ada.actor(), grace.id] }),
    );
    direct.inherits = false;
    assert!(refused_contact(
        o.w.store.create(&chat, direct).await,
        "participants"
    ));
    let mut direct = NewObject::new(
        builtin::chat_direct(),
        container.id,
        json!({ "participants": [o.ada.actor(), o.bob.actor()] }),
    );
    direct.inherits = false;
    let direct = o.w.store.create(&chat, direct).await.unwrap();
    let mention = json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [
        { "type": "mention", "attrs": { "kind": "user", "id": grace.id.to_string(), "label": "Grace" } },
    ] }] });
    assert!(refused_contact(
        o.w.store
            .create(
                &chat,
                NewObject::new(
                    builtin::chat_message(),
                    direct.id,
                    json!({ "body": mention }),
                ),
            )
            .await,
        "body"
    ));
}
