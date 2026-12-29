//! Mail domains and external addresses in the store (spec 6.8, 8.3, 10.1), against a real
//! PostgreSQL: a domain belongs to one org on the instance, orgs never see each other's
//! domains, keys or addresses, only Owners and Admins manage them, addresses follow their
//! rules, and a domain in use cannot be removed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::{CreateTestOrg as _, World, world};
use scribant_authz::OrgRole;
use scribant_model::{Namespace, OrgId, PrincipalId, builtin};
use scribant_store::{
    AddressTarget, MailDomain, NewDkimKey, NewMailDomain, PermissionContext, SealedFileKey,
    StoreError,
};
use serde_json::json;
use uuid::Uuid;

/// A domain as the server would add it. The store never opens the key, so any bytes stand in
/// for the sealed private key; the org key it names must exist.
async fn new_domain(w: &World, org: OrgId, name: &str) -> NewMailDomain {
    w.store
        .add_org_file_key(
            org,
            &SealedFileKey {
                version: 1,
                sealed: vec![1; 60],
            },
        )
        .await
        .unwrap();
    NewMailDomain {
        id: Uuid::now_v7(),
        name: name.to_owned(),
        dkim: NewDkimKey {
            selector: "scribant-202612".into(),
            public_key: vec![0x30, 1, 2, 3],
            sealed: vec![7; 40],
            key_version: 1,
        },
    }
}

async fn add(w: &World, ctx: &PermissionContext, name: &str) -> Result<MailDomain, StoreError> {
    let new = new_domain(w, ctx.org(), name).await;
    w.store.add_mail_domain(ctx, &new).await
}

fn mail(ctx: &PermissionContext) -> PermissionContext {
    let app: Namespace = builtin::MAIL_APP.parse().unwrap();
    PermissionContext::for_app(ctx.org(), ctx.actor(), app)
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "takes each call's result as it comes"
)]
fn forbidden<T: std::fmt::Debug>(result: Result<T, StoreError>) {
    assert!(
        matches!(result, Err(StoreError::Forbidden { .. })),
        "{result:?}"
    );
}

#[tokio::test]
async fn a_domain_belongs_to_one_org_on_the_instance() {
    let w = world().await;
    let added = add(&w, &w.ctx, "Example.COM").await.unwrap();
    assert_eq!(added.name, "example.com");
    assert_eq!(added.dkim_selector, "scribant-202612");
    assert_eq!(added.dkim_public_key, vec![0x30, 1, 2, 3]);
    assert_eq!(added.created_by, w.ctx.actor());
    assert!(added.checked_at.is_none() && added.verified_at.is_none());
    assert_eq!(
        w.store.mail_domains(&w.ctx).await.unwrap(),
        std::slice::from_ref(&added)
    );
    assert_eq!(
        w.store.mail_domain(&w.ctx, "EXAMPLE.com.").await.unwrap(),
        added
    );

    // Not again in this org, nor in another.
    assert!(matches!(
        add(&w, &w.ctx, "example.com").await,
        Err(StoreError::MailDomainTaken(n)) if n == "example.com"
    ));
    let other = w
        .store
        .create_test_org("other.example", "Other", "Olu")
        .await
        .unwrap();
    let olu = PermissionContext::new(other.org, other.owner);
    assert!(matches!(
        add(&w, &olu, "example.com").await,
        Err(StoreError::MailDomainTaken(_))
    ));
    // A name that is not a domain.
    for bad in ["localhost", "exa_mple.com", "a..b"] {
        assert!(
            matches!(add(&w, &w.ctx, bad).await, Err(StoreError::InvalidName(_))),
            "{bad}"
        );
    }

    // The sealed key is the server's to open, for signing.
    let key = w
        .store
        .active_dkim_key(w.ctx.org(), "example.com")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(key.domain, added.id);
    assert_eq!(key.sealed, vec![7; 40]);
    assert_eq!(key.key_version, 1);
    assert!(
        w.store
            .active_dkim_key(other.org, "example.com")
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        w.audit_actions(w.ctx.org()).await.last().unwrap(),
        "mail_domain_added"
    );
}

#[tokio::test]
async fn orgs_never_see_each_others_domains_keys_or_addresses() {
    let w = world().await;
    add(&w, &w.ctx, "acme.example").await.unwrap();
    w.store
        .add_mail_address(
            &w.ctx,
            "ada@acme.example",
            AddressTarget::User(w.ctx.actor()),
        )
        .await
        .unwrap();
    let other = w
        .store
        .create_test_org("other.example", "Other", "Olu")
        .await
        .unwrap();
    let olu = PermissionContext::new(other.org, other.owner);
    add(&w, &olu, "other.example").await.unwrap();

    let names = |domains: Vec<MailDomain>| domains.into_iter().map(|d| d.name).collect::<Vec<_>>();
    assert_eq!(
        names(w.store.mail_domains(&w.ctx).await.unwrap()),
        ["acme.example"]
    );
    assert_eq!(
        names(w.store.mail_domains(&olu).await.unwrap()),
        ["other.example"]
    );
    assert!(w.store.mail_addresses(&olu).await.unwrap().is_empty());
    assert!(matches!(
        w.store.mail_domain(&olu, "acme.example").await,
        Err(StoreError::NoSuchMailDomain(_))
    ));
    // Another org's domain is no domain of this one's.
    assert!(matches!(
        w.store
            .add_mail_address(&olu, "olu@acme.example", AddressTarget::User(olu.actor()))
            .await,
        Err(StoreError::NoSuchMailDomain(_))
    ));
    assert!(matches!(
        w.store.remove_mail_domain(&olu, "acme.example").await,
        Err(StoreError::NoSuchMailDomain(_))
    ));
    assert!(
        w.store
            .mailbox_for_external_address(other.org, "ada@acme.example")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        w.store
            .mailbox_for_external_address(w.ctx.org(), "ada@acme.example")
            .await
            .unwrap()
            .is_some()
    );

    // Row-level security, beneath the store's own checks.
    for (table, mine) in [
        ("SELECT count(*) AS n FROM mail_domains", 1),
        ("SELECT count(*) AS n FROM dkim_keys", 1),
        ("SELECT count(*) AS n FROM mail_addresses", 0),
    ] {
        assert_eq!(w.count_in(other.org, table).await, mine, "{table}");
    }
    assert_eq!(
        w.count_in(w.ctx.org(), "SELECT count(*) AS n FROM mail_addresses")
            .await,
        1
    );
}

#[tokio::test]
async fn only_owners_and_admins_manage_mail() {
    let w = world().await;
    add(&w, &w.ctx, "acme.example").await.unwrap();
    let ben = w.ctx_as(w.store.create_user(&w.ctx, "Ben").await.unwrap());
    let cy = w.ctx_as(w.store.create_user(&w.ctx, "Cy").await.unwrap());
    let dee = w.ctx_as(w.store.create_user(&w.ctx, "Dee").await.unwrap());
    w.store
        .assign_org_role(&w.ctx, cy.actor(), OrgRole::Admin)
        .await
        .unwrap();
    w.store
        .assign_org_role(&w.ctx, dee.actor(), OrgRole::Auditor)
        .await
        .unwrap();

    for member in [&ben, &dee] {
        forbidden(w.store.may_manage_mail(member).await);
        forbidden(add(&w, member, "ben.example").await);
        forbidden(w.store.mail_domains(member).await);
        forbidden(w.store.mail_domain(member, "acme.example").await);
        forbidden(
            w.store
                .record_mail_domain_check(member, "acme.example", &json!({}), true)
                .await,
        );
        forbidden(w.store.remove_mail_domain(member, "acme.example").await);
        forbidden(
            w.store
                .add_mail_address(
                    member,
                    "me@acme.example",
                    AddressTarget::User(member.actor()),
                )
                .await,
        );
        forbidden(w.store.mail_addresses(member).await);
        forbidden(w.store.remove_mail_address(member, "me@acme.example").await);
    }
    assert_eq!(w.store.mail_domains(&w.ctx).await.unwrap().len(), 1);

    // An Admin may.
    w.store.may_manage_mail(&cy).await.unwrap();
    add(&w, &cy, "cy.example").await.unwrap();
    let address = w
        .store
        .add_mail_address(&cy, "ben@cy.example", AddressTarget::User(ben.actor()))
        .await
        .unwrap();
    assert_eq!(address.user, Some(ben.actor()));

    // A disabled Owner may not.
    w.store
        .assign_org_role(&w.ctx, cy.actor(), OrgRole::Owner)
        .await
        .unwrap();
    w.store
        .set_user_active(&w.ctx, cy.actor(), false)
        .await
        .unwrap();
    forbidden(w.store.mail_domains(&cy).await);
}

#[tokio::test]
async fn addresses_reach_personal_and_role_mailboxes() {
    let w = world().await;
    add(&w, &w.ctx, "acme.example").await.unwrap();
    add(&w, &w.ctx, "acme-mail.example").await.unwrap();
    let ben = w.store.create_user(&w.ctx, "Ben").await.unwrap();
    let team = w.store.create_group(&w.ctx, "Support team").await.unwrap();
    let support = w
        .store
        .create_role_mailbox(&mail(&w.ctx), "support", "Support", team)
        .await
        .unwrap();

    // Ben has no mailbox yet; giving him an address makes it.
    let given = w
        .store
        .add_mail_address(&w.ctx, "Ben.Lee@ACME.example", AddressTarget::User(ben))
        .await
        .unwrap();
    assert_eq!(given.address, "ben.lee@acme.example");
    assert_eq!(given.user, Some(ben));
    assert_eq!(given.role_address, None);
    let personal = w.store.personal_mailbox(&w.ctx, ben).await.unwrap();
    assert_eq!(given.mailbox, personal.id);
    // A second address for him, on another domain, reaches the same mailbox.
    w.store
        .add_mail_address(&w.ctx, "ben@acme-mail.example", AddressTarget::User(ben))
        .await
        .unwrap();

    let role = w
        .store
        .add_mail_address(
            &w.ctx,
            "help@acme.example",
            AddressTarget::Mailbox(support.id),
        )
        .await
        .unwrap();
    assert_eq!(role.role_address.as_deref(), Some("support"));
    assert_eq!(role.user, None);

    // Each address finds its mailbox and its audience, whatever its case.
    for (address, mailbox) in [
        ("ben.lee@acme.example", personal),
        ("BEN@Acme-Mail.example", personal),
        ("help@acme.example", support),
    ] {
        assert_eq!(
            w.store
                .mailbox_for_external_address(w.ctx.org(), address)
                .await
                .unwrap(),
            Some(mailbox),
            "{address}"
        );
    }
    for unknown in ["nobody@acme.example", "help@else.example", "not an address"] {
        assert_eq!(
            w.store
                .mailbox_for_external_address(w.ctx.org(), unknown)
                .await
                .unwrap(),
            None,
            "{unknown}"
        );
    }

    let listed: Vec<String> = w
        .store
        .mail_addresses(&w.ctx)
        .await
        .unwrap()
        .into_iter()
        .map(|a| a.address)
        .collect();
    assert_eq!(
        listed,
        [
            "ben@acme-mail.example",
            "ben.lee@acme.example",
            "help@acme.example"
        ]
    );

    // Taken, on a domain the org lacks, badly formed, or to something that is not a mailbox.
    assert!(matches!(
        w.store
            .add_mail_address(&w.ctx, "help@acme.example", AddressTarget::User(ben))
            .await,
        Err(StoreError::MailRefused(m)) if m.contains("already taken")
    ));
    assert!(matches!(
        w.store
            .add_mail_address(&w.ctx, "ben@nowhere.example", AddressTarget::User(ben))
            .await,
        Err(StoreError::NoSuchMailDomain(_))
    ));
    for bad in ["ben", "-ben@acme.example", "b+n@acme.example", "ben@acme"] {
        assert!(
            matches!(
                w.store
                    .add_mail_address(&w.ctx, bad, AddressTarget::User(ben))
                    .await,
                Err(StoreError::InvalidName(_))
            ),
            "{bad}"
        );
    }
    assert!(matches!(
        w.store
            .add_mail_address(&w.ctx, "eng@acme.example", AddressTarget::Mailbox(w.space))
            .await,
        Err(StoreError::MailRefused(m)) if m.contains("not a mailbox")
    ));
    // A group is not a user.
    assert!(
        w.store
            .add_mail_address(&w.ctx, "team@acme.example", AddressTarget::User(team))
            .await
            .is_err()
    );
    assert!(
        w.store
            .add_mail_address(
                &w.ctx,
                "x@acme.example",
                AddressTarget::User(PrincipalId::generate())
            )
            .await
            .is_err()
    );

    // Taken away, it reaches nothing; the mailbox stays.
    w.store
        .remove_mail_address(&w.ctx, "HELP@acme.example")
        .await
        .unwrap();
    assert!(
        w.store
            .mailbox_for_external_address(w.ctx.org(), "help@acme.example")
            .await
            .unwrap()
            .is_none()
    );
    assert!(matches!(
        w.store
            .remove_mail_address(&w.ctx, "help@acme.example")
            .await,
        Err(StoreError::NoSuchMailAddress(_))
    ));
    let actions = w.audit_actions(w.ctx.org()).await;
    assert!(actions.contains(&"mail_address_added".to_owned()));
    assert_eq!(actions.last().unwrap(), "mail_address_removed");
}

#[tokio::test]
async fn a_domain_in_use_is_not_removed() {
    let w = world().await;
    add(&w, &w.ctx, "acme.example").await.unwrap();
    w.store
        .add_mail_address(
            &w.ctx,
            "ada@acme.example",
            AddressTarget::User(w.ctx.actor()),
        )
        .await
        .unwrap();
    assert!(matches!(
        w.store.remove_mail_domain(&w.ctx, "acme.example").await,
        Err(StoreError::MailRefused(m)) if m.contains("1 address")
    ));
    w.store
        .remove_mail_address(&w.ctx, "ada@acme.example")
        .await
        .unwrap();
    w.store
        .remove_mail_domain(&w.ctx, "acme.example")
        .await
        .unwrap();
    assert!(w.store.mail_domains(&w.ctx).await.unwrap().is_empty());
    assert_eq!(
        w.count_in(w.ctx.org(), "SELECT count(*) AS n FROM dkim_keys")
            .await,
        0
    );
    assert_eq!(
        w.audit_actions(w.ctx.org()).await.last().unwrap(),
        "mail_domain_removed"
    );
    // Removed, the name is free again, for any org.
    add(&w, &w.ctx, "acme.example").await.unwrap();
}

#[tokio::test]
async fn a_check_verifies_a_domain_until_one_fails() {
    let w = world().await;
    add(&w, &w.ctx, "acme.example").await.unwrap();
    let passed = json!({ "mx": { "status": "ok" } });
    let checked = w
        .store
        .record_mail_domain_check(&w.ctx, "acme.example", &passed, true)
        .await
        .unwrap();
    assert!(checked.checked_at.is_some());
    assert_eq!(checked.verified_at, checked.checked_at);
    assert_eq!(checked.last_check, Some(passed));
    let failed = json!({ "mx": { "status": "missing" } });
    let checked = w
        .store
        .record_mail_domain_check(&w.ctx, "acme.example", &failed, false)
        .await
        .unwrap();
    assert!(checked.checked_at.is_some());
    assert_eq!(checked.verified_at, None);
    assert_eq!(checked.last_check, Some(failed));
    let actions = w.audit_actions(w.ctx.org()).await;
    assert!(actions.ends_with(&[
        "mail_domain_verified".to_owned(),
        "mail_domain_unverified".to_owned()
    ]));
}
