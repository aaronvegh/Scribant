//! The Issues app, end to end (Phase 2 step 9, decision 0104): its actions through the plugin
//! host, against a real store, as several people. Filing and numbering, triage, an access
//! change, and an assignee's right to change their own issue's status.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::sync::Arc;

use common::{CreateTestOrg as _, TestPresence, TestSealer};
use scribant_issues::Issues;
use scribant_model::{GrantId, MutationId, Namespace, ObjectId, RoleName, builtin};
use scribant_plugin_host::PluginHost;
use scribant_sdk::{Action, Error, Result, Value, json};
use scribant_store::{PermissionContext, Store};

struct Org {
    store: Store,
    host: PluginHost,
    issues: Namespace,
    /// The space's Manager, who can change anyone's issue.
    ada: PermissionContext,
    /// Contributors: they file and comment.
    bob: PermissionContext,
    cy: PermissionContext,
    /// A Viewer of the space.
    dee: PermissionContext,
    cy_grant: GrantId,
    space: ObjectId,
}

fn role(name: &str) -> RoleName {
    name.parse().unwrap()
}

/// An org with Ada, its Owner, who made a restricted space and manages it; Bob and Cy,
/// Contributors in it; and Dee, a Viewer of it. Issues is registered as the server registers it.
async fn org() -> Org {
    let (store, _) = common::store().await;
    let created = store
        .create_test_org("acme.example", "Acme", "Ada")
        .await
        .unwrap();
    let ada = PermissionContext::new(created.org, created.owner);
    let mut new = scribant_store::NewObject::new(
        builtin::space(),
        created.root.id,
        json!({ "name": "Engineering" }),
    );
    new.inherits = false;
    let space = store.create(&ada, new).await.unwrap();
    store
        .grant(
            &ada,
            space.id,
            ada.actor(),
            &role("coldline.manager"),
            None,
            None,
        )
        .await
        .unwrap();
    let mut people = Vec::new();
    let mut grants = Vec::new();
    for (name, granted) in [
        ("Bob", "coldline.contributor"),
        ("Cy", "coldline.contributor"),
        ("Dee", "coldline.viewer"),
    ] {
        let id = store.create_user(&ada, name).await.unwrap();
        let grant = store
            .grant(&ada, space.id, id, &role(granted), None, None)
            .await
            .unwrap();
        grants.push(grant.id);
        people.push(PermissionContext::new(created.org, id));
    }
    let mut host = PluginHost::new(
        store.clone(),
        Arc::new(TestSealer::new()),
        Arc::new(TestPresence::default()) as Arc<dyn scribant_plugin_host::Presence>,
    );
    let issues = host.register_builtin(Arc::new(Issues)).unwrap();
    let [bob, cy, dee] = people.try_into().unwrap();
    Org {
        store,
        host,
        issues,
        ada,
        bob,
        cy,
        dee,
        cy_grant: grants[1],
        space: space.id,
    }
}

fn id_of(v: &Value) -> ObjectId {
    v["id"].as_str().unwrap().parse().unwrap()
}

fn text(words: &str) -> Value {
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": words }] }] })
}

impl Org {
    async fn act(&self, who: &PermissionContext, name: &str, input: Value) -> Result<Value> {
        let action = Action {
            name: name.into(),
            target: None,
            input,
        };
        let outcome = self
            .host
            .act_once(who, MutationId::generate(), &self.issues, &action)
            .await?;
        Ok(outcome.data.unwrap_or(Value::Null))
    }

    async fn ok(&self, who: &PermissionContext, name: &str, input: Value) -> Value {
        self.act(who, name, input)
            .await
            .unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    /// The list BUG, with two components, made by Ada.
    async fn list(&self) -> ObjectId {
        id_of(
            &self
                .ok(
                    &self.ada,
                    "list.create",
                    json!({ "space": self.space.to_string(), "name": "Bugs", "key": "bug", "components": ["Sync engine", "Mail gateway", "Sync engine"] }),
                )
                .await["list"],
        )
    }

    async fn file(&self, who: &PermissionContext, list: ObjectId, title: &str) -> Result<Value> {
        Ok(self
            .act(
                who,
                "issue.file",
                json!({ "id": ObjectId::generate().to_string(), "list": list.to_string(), "title": title, "description": text(title) }),
            )
            .await?["issue"]
            .clone())
    }

    async fn issue(&self, who: &PermissionContext, id: ObjectId) -> scribant_model::Object {
        self.store.get(who, id).await.unwrap()
    }

    /// The newest app notification `who` has about `object`: "title — text".
    async fn told(&self, who: &PermissionContext, object: ObjectId) -> Option<String> {
        self.store
            .annotations(who, object)
            .await
            .unwrap()
            .into_iter()
            .filter(|a| {
                a.kind == builtin::notification()
                    && a.holder == Some(who.actor())
                    && a.value["trigger"] == json!("app")
            })
            .map(|a| {
                format!(
                    "{} — {}",
                    a.value["title"].as_str().unwrap_or(""),
                    a.value["text"].as_str().unwrap_or("")
                )
            })
            .next_back()
    }
}

#[tokio::test]
async fn issues_are_filed_in_triage_numbered_in_order_and_leave_triage_once_given_a_severity_and_an_assignee()
 {
    let o = org().await;
    let list = o.list().await;
    let made = o.issue(&o.ada, list).await;
    assert_eq!(made.body["key"], json!("BUG"), "the key is upper-cased");
    assert_eq!(
        made.body["components"],
        json!(["Sync engine", "Mail gateway"])
    );

    // Two people filing at once get different numbers, in order with what came before.
    let first = o
        .file(&o.bob, list, "Sync stalls after the Mac wakes")
        .await
        .unwrap();
    assert_eq!(first["body"]["number"], json!(1));
    assert_eq!(first["lifecycle_state"], json!("triage"));
    let (a, b) = tokio::join!(
        o.file(&o.bob, list, "Thread reply count wrong"),
        o.file(&o.cy, list, "Board cards don't update")
    );
    let mut numbers = [
        a.unwrap()["body"]["number"].as_i64().unwrap(),
        b.unwrap()["body"]["number"].as_i64().unwrap(),
    ];
    numbers.sort_unstable();
    assert_eq!(numbers, [2, 3]);

    // A number nobody chose: one the client sends is refused, as a system field.
    let forced = o
        .act(
            &o.bob,
            "issue.file",
            json!({ "list": list.to_string(), "title": "Mine", "number": 99 }),
        )
        .await;
    assert!(
        forced.is_ok(),
        "fields the app does not know are not passed on"
    );
    assert_eq!(forced.unwrap()["issue"]["body"]["number"], json!(4));

    // A component must be the list's, and a milestone in it.
    let issue = id_of(&first);
    let base = first["version"].as_u64().unwrap();
    let wrong = o
        .act(
            &o.ada,
            "issue.update",
            json!({ "issue": issue.to_string(), "base": base, "component": "Billing" }),
        )
        .await;
    assert!(matches!(wrong, Err(Error::Refused(_))), "{wrong:?}");
    let milestone = id_of(
        &o.ok(
            &o.ada,
            "milestone.create",
            json!({ "list": list.to_string(), "name": "Release 0.3", "due": "2026-12-04" }),
        )
        .await["milestone"],
    );

    // A severity alone keeps it in triage; an assignee too opens it, and tells the assignee.
    let changed = o
        .ok(&o.ada, "issue.update", json!({ "issue": issue.to_string(), "base": base, "severity": "high", "component": "Sync engine", "milestone": milestone.to_string() }))
        .await;
    assert_eq!(changed["issue"]["lifecycle_state"], json!("triage"));
    let base = changed["issue"]["version"].as_u64().unwrap();
    let opened = o
        .ok(&o.ada, "issue.update", json!({ "issue": issue.to_string(), "base": base, "assignee": o.cy.actor().to_string() }))
        .await;
    assert_eq!(opened["issue"]["lifecycle_state"], json!("open"));
    assert_eq!(
        o.told(&o.cy, issue).await.as_deref(),
        Some("BUG-1: Sync stalls after the Mac wakes — Assigned to you")
    );

    // Its history keeps each change.
    let history = o.store.history(&o.ada, issue).await.unwrap();
    assert!(history.len() >= 4, "{history:?}");

    // Moving it on tells its reporter and its assignee, but not whoever moved it.
    o.ok(
        &o.ada,
        "issue.status",
        json!({ "issue": issue.to_string(), "status": "fixed" }),
    )
    .await;
    assert_eq!(
        o.told(&o.bob, issue).await.as_deref(),
        Some("BUG-1: Sync stalls after the Mac wakes — Fixed")
    );
    assert_eq!(
        o.told(&o.cy, issue).await.as_deref(),
        Some("BUG-1: Sync stalls after the Mac wakes — Fixed")
    );
    assert_eq!(o.told(&o.ada, issue).await, None);
    let bad = o
        .act(
            &o.ada,
            "issue.status",
            json!({ "issue": issue.to_string(), "status": "done" }),
        )
        .await;
    assert!(matches!(bad, Err(Error::Refused(_))), "{bad:?}");
}

#[tokio::test]
async fn contributors_file_and_comment_editors_change_anyones_and_a_viewer_only_reads() {
    let o = org().await;
    let list = o.list().await;
    let bobs = id_of(
        &o.file(&o.bob, list, "Mail import drops inline images")
            .await
            .unwrap(),
    );

    // A Viewer cannot file or comment.
    let filed = o.file(&o.dee, list, "Can I?").await;
    assert!(matches!(filed, Err(Error::Denied { .. })), "{filed:?}");
    let said = o
        .act(
            &o.dee,
            "comment.post",
            json!({ "issue": bobs.to_string(), "body": text("Me too") }),
        )
        .await;
    assert!(matches!(said, Err(Error::Denied { .. })), "{said:?}");

    // A Contributor comments on anyone's, but changes only their own.
    let comment = id_of(
        &o.ok(&o.cy, "comment.post", json!({ "id": ObjectId::generate().to_string(), "issue": bobs.to_string(), "body": text("Seen it on 26.1 too") }))
            .await["comment"],
    );
    let base = o.issue(&o.cy, bobs).await.version;
    let cys = o
        .act(
            &o.cy,
            "issue.update",
            json!({ "issue": bobs.to_string(), "base": base, "title": "Not mine" }),
        )
        .await;
    assert!(matches!(cys, Err(Error::Denied { .. })), "{cys:?}");
    let status = o
        .act(
            &o.cy,
            "issue.status",
            json!({ "issue": bobs.to_string(), "status": "wontfix" }),
        )
        .await;
    assert!(matches!(status, Err(Error::Denied { .. })), "{status:?}");
    o.ok(&o.bob, "issue.update", json!({ "issue": bobs.to_string(), "base": base, "title": "Mail import drops inline images from Outlook" }))
        .await;

    // Only the author edits a comment; the space's Manager may remove it.
    let base = o.issue(&o.bob, comment).await.version;
    let edit = o
        .act(
            &o.bob,
            "comment.edit",
            json!({ "comment": comment.to_string(), "base": base, "body": text("Changed") }),
        )
        .await;
    assert!(matches!(edit, Err(Error::Denied { .. })), "{edit:?}");
    o.ok(
        &o.ada,
        "comment.delete",
        json!({ "comment": comment.to_string(), "base": base }),
    )
    .await;

    // An editor changes anyone's.
    o.ok(
        &o.ada,
        "issue.status",
        json!({ "issue": bobs.to_string(), "status": "progress" }),
    )
    .await;
    assert_eq!(
        o.issue(&o.ada, bobs).await.lifecycle_state.as_deref(),
        Some("progress")
    );

    // An access change: Cy is taken out of the space, and the list and its issues are gone
    // for them.
    o.store.revoke(&o.ada, o.cy_grant).await.unwrap();
    assert!(matches!(
        o.store.get(&o.cy, bobs).await,
        Err(scribant_store::StoreError::NotFound(_))
    ));
    let gone = o.file(&o.cy, list, "Still here?").await;
    assert!(matches!(gone, Err(Error::NotFound)), "{gone:?}");
}

#[tokio::test]
async fn an_assignee_changes_their_own_issues_status_whatever_their_role_and_loses_it_when_unassigned()
 {
    let o = org().await;
    let list = o.list().await;
    let issue = o
        .file(&o.bob, list, "Low-contrast icons in Night shift")
        .await
        .unwrap();
    let id = id_of(&issue);
    let other = id_of(&o.file(&o.bob, list, "Search misses accents").await.unwrap());

    // Dee, a Viewer of the space, is assigned it by Ada.
    let base = issue["version"].as_u64().unwrap();
    o.ok(&o.ada, "issue.update", json!({ "issue": id.to_string(), "base": base, "assignee": o.dee.actor().to_string(), "severity": "low" }))
        .await;
    assert_eq!(
        o.told(&o.dee, id).await.as_deref(),
        Some("BUG-1: Low-contrast icons in Night shift — Assigned to you")
    );

    // She moves her own along, and comments on it, but not another issue.
    o.ok(
        &o.dee,
        "issue.status",
        json!({ "issue": id.to_string(), "status": "progress" }),
    )
    .await;
    o.ok(
        &o.dee,
        "comment.post",
        json!({ "issue": id.to_string(), "body": text("On it") }),
    )
    .await;
    let theirs = o
        .act(
            &o.dee,
            "issue.status",
            json!({ "issue": other.to_string(), "status": "progress" }),
        )
        .await;
    assert!(matches!(theirs, Err(Error::Denied { .. })), "{theirs:?}");

    // A Contributor cannot hand out the assignee role, which needs `edit` they lack.
    let base = o.issue(&o.ada, other).await.version;
    let handed = o
        .act(&o.cy, "issue.update", json!({ "issue": other.to_string(), "base": base, "assignee": o.cy.actor().to_string() }))
        .await;
    assert!(matches!(handed, Err(Error::Denied { .. })), "{handed:?}");
    // Nor can an issue go to someone who is not an active person.
    let nobody = o
        .act(&o.ada, "issue.update", json!({ "issue": other.to_string(), "base": base, "assignee": ObjectId::generate().to_string() }))
        .await;
    assert!(matches!(nobody, Err(Error::Refused(_))), "{nobody:?}");

    // Unassigned, she is a Viewer again.
    let base = o.issue(&o.ada, id).await.version;
    o.ok(
        &o.ada,
        "issue.update",
        json!({ "issue": id.to_string(), "base": base, "assignee": null }),
    )
    .await;
    let after = o
        .act(
            &o.dee,
            "issue.status",
            json!({ "issue": id.to_string(), "status": "fixed" }),
        )
        .await;
    assert!(matches!(after, Err(Error::Denied { .. })), "{after:?}");
}

#[tokio::test]
async fn moves_made_at_once_each_land_on_the_issue_as_it_is() {
    let o = org().await;
    let list = o.list().await;
    let issue = id_of(&o.file(&o.bob, list, "Sync stalls").await.unwrap());
    // Moves name no version, so one made while another lands is made to the issue as it is
    // then, rather than refused as a conflict.
    let moves = ["open", "progress", "fixed", "wontfix", "open", "progress"].map(|to| {
        o.act(
            &o.ada,
            "issue.status",
            json!({ "issue": issue.to_string(), "status": to }),
        )
    });
    for moved in futures::future::join_all(moves).await {
        moved.unwrap();
    }
    let now = o.issue(&o.ada, issue).await;
    assert!(now.lifecycle_state.is_some_and(|s| s != "triage"));
}
