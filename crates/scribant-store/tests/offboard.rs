//! Offboarding (spec 10.3), against a real PostgreSQL: someone who leaves is disabled; a
//! successor becomes the owner of what they owned in the org's spaces, but for what they said,
//! and takes up their claims in role mailboxes; and their own mailbox and My files can be
//! handed to the successor, to read.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use common::{World, world};
use scribant_authz::OrgRole;
use scribant_model::{Namespace, ObjectId, PrincipalId, TypeName, builtin};
use scribant_store::{NewObject, Offboarded, PermissionContext, StoreError};
use serde_json::json;

fn app(ctx: &PermissionContext, name: &str) -> PermissionContext {
    let app: Namespace = name.parse().unwrap();
    PermissionContext::for_app(ctx.org(), ctx.actor(), app)
}

fn mail(ctx: &PermissionContext) -> PermissionContext {
    app(ctx, builtin::MAIL_APP)
}

fn claim() -> TypeName {
    "coldline.mail.claim".parse().unwrap()
}

/// Ada owns the org. Ben, who leaves, edits in Engineering and reads support@ with Cy, who
/// succeeds him. Dee is a member, and Eve an Admin.
struct Org {
    w: World,
    ben: PermissionContext,
    cy: PermissionContext,
    dee: PermissionContext,
    eve: PermissionContext,
    support: scribant_store::Mailbox,
}

async fn org() -> Org {
    let w = world().await;
    let mut people = Vec::new();
    for name in ["Ben", "Cy", "Dee", "Eve"] {
        people.push(w.ctx_as(w.store.create_user(&w.ctx, name).await.unwrap()));
    }
    let [ben, cy, dee, eve] = <[PermissionContext; 4]>::try_from(people).unwrap();
    w.store
        .assign_org_role(&w.ctx, eve.actor(), OrgRole::Admin)
        .await
        .unwrap();
    let editor = "coldline.editor".parse().unwrap();
    for who in [&ben, &cy] {
        w.store
            .grant(&w.ctx, w.space, who.actor(), &editor, None, None)
            .await
            .unwrap();
    }
    let team = w.store.create_group(&w.ctx, "Support").await.unwrap();
    for who in [&ben, &cy] {
        w.store
            .add_to_group(&w.ctx, team, who.actor())
            .await
            .unwrap();
    }
    let support = w
        .store
        .create_role_mailbox(&mail(&w.ctx), "support", "Support", team)
        .await
        .unwrap();
    Org {
        w,
        ben,
        cy,
        dee,
        eve,
        support,
    }
}

impl Org {
    /// Mail from Dee to support@.
    async fn asked(&self, subject: &str) -> ObjectId {
        let container = self.w.store.mail_container(&self.dee).await.unwrap();
        let from = self
            .w
            .store
            .personal_mailbox(&self.dee, self.dee.actor())
            .await
            .unwrap();
        let new = NewObject::new(
            builtin::mail_item(),
            container.id,
            json!({ "subject": subject, "from": from.audience, "to": [self.support.audience] }),
        );
        self.w.store.create(&mail(&self.dee), new).await.unwrap().id
    }

    async fn claims(&self, by: &PermissionContext, item: ObjectId) -> Vec<(PrincipalId, bool)> {
        self.w
            .store
            .annotations(by, item)
            .await
            .unwrap()
            .into_iter()
            .filter(|a| a.kind == claim())
            .map(|a| (a.holder.unwrap(), a.value["done"] == true))
            .collect()
    }

    /// Who owns `id`, read as a superuser: owning a space is not seeing all that is in it.
    async fn owner(&self, id: ObjectId) -> PrincipalId {
        use sqlx::Connection as _;
        let mut admin = sqlx::PgConnection::connect(&self.w.admin_url)
            .await
            .unwrap();
        let owner: uuid::Uuid = sqlx::query_scalar("SELECT owner FROM objects WHERE id = $1")
            .bind(id.as_uuid())
            .fetch_one(&mut admin)
            .await
            .unwrap();
        PrincipalId::from_uuid(owner)
    }
}

#[tokio::test]
async fn someone_who_leaves_is_disabled_and_a_successor_takes_over() {
    let o = org().await;
    let w = &o.w;
    let key = o.support.id.to_string();

    // What Ben owns in Engineering: a box, a note in it, and what he said in a channel.
    let plans = w
        .store
        .create(
            &o.ben,
            NewObject::new(
                "test.box".parse().unwrap(),
                w.space,
                json!({ "name": "Ben's plans" }),
            ),
        )
        .await
        .unwrap();
    let note = w
        .store
        .create(
            &o.ben,
            NewObject::new(
                "test.note".parse().unwrap(),
                plans.id,
                json!({ "text": "first" }),
            ),
        )
        .await
        .unwrap();
    let chat = |who: &PermissionContext| app(who, builtin::CHAT_APP);
    let channel = w
        .store
        .create(
            &chat(&o.ben),
            NewObject::new(
                builtin::chat_channel(),
                w.space,
                json!({ "name": "plans", "kind": "open" }),
            ),
        )
        .await
        .unwrap();
    let said = w
        .store
        .create(
            &chat(&o.ben),
            NewObject::new(builtin::chat_message(), channel.id, json!({})),
        )
        .await
        .unwrap();
    // Ada's own box, and the space, are not his.
    let adas = w.new_box(w.space, "Ada's").await;

    // His duties in support@: one item claimed, one claimed and done, one that Cy claimed too.
    let (open, done, both) = (
        o.asked("Broken").await,
        o.asked("Fixed").await,
        o.asked("Shared").await,
    );
    for (item, value) in [
        (open, json!({})),
        (done, json!({ "done": true })),
        (both, json!({})),
    ] {
        w.store
            .annotate(&mail(&o.ben), item, &claim(), &key, &value)
            .await
            .unwrap();
    }
    w.store
        .annotate(&mail(&o.cy), both, &claim(), &key, &json!({}))
        .await
        .unwrap();
    // His own mailbox and My files.
    let bens_mail = w
        .store
        .personal_mailbox(&o.ben, o.ben.actor())
        .await
        .unwrap();
    let my_files = w.store.my_files(&o.ben).await.unwrap();
    let kept = w
        .store
        .create(
            &o.ben,
            NewObject::new(
                builtin::folder(),
                my_files.id,
                json!({ "name": "Receipts" }),
            ),
        )
        .await
        .unwrap();

    // Only those who run the org offboard; never to the leaver themselves; and a hand-over
    // needs someone to hand to.
    let refused = w.store.offboard(&o.dee, o.ben.actor(), None, false).await;
    assert!(
        matches!(refused, Err(StoreError::Forbidden { .. })),
        "{refused:?}"
    );
    for (successor, hand_over) in [(Some(o.ben.actor()), false), (None, true)] {
        let refused = w
            .store
            .offboard(&o.eve, o.ben.actor(), successor, hand_over)
            .await;
        assert!(
            matches!(refused, Err(StoreError::InvalidName(_))),
            "{refused:?}"
        );
    }
    assert!(
        w.store.get(&o.ben, plans.id).await.is_ok(),
        "nothing happened yet"
    );

    // Eve, an Admin with nothing in Engineering, offboards Ben to Cy.
    assert!(w.store.get(&o.eve, plans.id).await.is_err());
    let done_now = w
        .store
        .offboard(&o.eve, o.ben.actor(), Some(o.cy.actor()), false)
        .await
        .unwrap();
    assert_eq!(
        done_now,
        Offboarded {
            // The box, the note and the channel.
            reowned: 3,
            claims_handed: 1,
            claims_released: 1,
            handed_over: false,
        }
    );
    // Ben can do nothing; Cy owns what was his, and what he said is still his.
    assert!(w.store.get(&o.ben, plans.id).await.is_err());
    for id in [plans.id, note.id, channel.id] {
        assert_eq!(o.owner(id).await, o.cy.actor());
    }
    assert_eq!(o.owner(said.id).await, o.ben.actor());
    assert_eq!(o.owner(adas.id).await, w.ctx.actor());
    assert_eq!(o.owner(w.space).await, w.ctx.actor());
    // The claim he held alone is Cy's; the one Cy held too is only Cy's; what was done stays.
    assert_eq!(o.claims(&o.cy, open).await, [(o.cy.actor(), false)]);
    assert_eq!(o.claims(&o.cy, both).await, [(o.cy.actor(), false)]);
    assert_eq!(o.claims(&o.cy, done).await, [(o.ben.actor(), true)]);
    // Eve gained nothing by it, and Cy reads neither his mailbox nor his files.
    assert!(w.store.get(&o.eve, plans.id).await.is_err());
    assert!(w.store.get(&o.cy, kept.id).await.is_err());
    assert!(w.store.get(&o.cy, bens_mail.id).await.is_err());

    // Again, with the hand-over: nothing more changes hands, and Cy reads both.
    let again = w
        .store
        .offboard(&o.eve, o.ben.actor(), Some(o.cy.actor()), true)
        .await
        .unwrap();
    assert_eq!(
        again,
        Offboarded {
            handed_over: true,
            ..Offboarded::default()
        }
    );
    assert_eq!(
        w.store.get(&o.cy, kept.id).await.unwrap().body["name"],
        "Receipts"
    );
    assert!(w.store.get(&o.cy, bens_mail.id).await.is_ok());
    // To read, not to change.
    let renamed = w
        .store
        .update(&o.cy, kept.id, kept.version, json!({ "name": "Mine" }))
        .await;
    assert!(
        matches!(renamed, Err(StoreError::Forbidden { .. })),
        "{renamed:?}"
    );
    // A third time changes nothing.
    let third = w
        .store
        .offboard(&o.eve, o.ben.actor(), Some(o.cy.actor()), true)
        .await
        .unwrap();
    assert_eq!(
        third.reowned + third.claims_handed + third.claims_released,
        0
    );

    let audit = w.audit_actions(w.ctx.org()).await;
    let count = |action: &str| audit.iter().filter(|a| *a == action).count();
    assert_eq!(count("user_disabled"), 1);
    assert_eq!(count("user_offboarded"), 3);
    assert_eq!(count("owner"), 3);
    w.check_boundaries().await;
}

#[tokio::test]
async fn with_no_successor_someone_is_only_disabled_and_an_owner_takes_an_owner() {
    let o = org().await;
    let w = &o.w;
    let plans = w
        .store
        .create(
            &o.ben,
            NewObject::new(
                "test.box".parse().unwrap(),
                w.space,
                json!({ "name": "Ben's plans" }),
            ),
        )
        .await
        .unwrap();
    let done = w
        .store
        .offboard(&o.eve, o.ben.actor(), None, false)
        .await
        .unwrap();
    assert_eq!(done, Offboarded::default());
    assert!(w.store.get(&o.ben, plans.id).await.is_err());
    assert_eq!(o.owner(plans.id).await, o.ben.actor());

    // A successor is someone who can still sign in.
    let refused = w
        .store
        .offboard(&o.eve, o.dee.actor(), Some(o.ben.actor()), false)
        .await;
    assert!(refused.is_err(), "{refused:?}");

    // An Admin does not offboard an Owner, and the last Owner is not offboarded at all.
    let refused = w.store.offboard(&o.eve, w.ctx.actor(), None, false).await;
    assert!(
        matches!(refused, Err(StoreError::Forbidden { .. })),
        "{refused:?}"
    );
    let refused = w.store.offboard(&w.ctx, w.ctx.actor(), None, false).await;
    assert!(matches!(refused, Err(StoreError::LastOwner)), "{refused:?}");
}
