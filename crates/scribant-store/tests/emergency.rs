//! Emergency access (spec 4.11), against a real PostgreSQL: an Owner or Admin asks to see one
//! object, with a reason, and holds Viewer on it for a set time; whoever manages it and the
//! others who run the org are told; where the org asks, a second Owner or Admin decides; and
//! all of it is audited.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::sync::Arc;

use common::{CreateTestOrg as _, fresh_database};
use scribant_authz::{GrantRefusal, OrgRole};
use scribant_model::{ObjectId, PrincipalId, SetClock, builtin};
use scribant_store::{
    AuditQuery, EmergencyState, NewObject, PermissionContext, Policy, Store, StoreError,
};
use serde_json::json;
use time::macros::datetime;

/// An org on a clock the test moves. Ada owns it and its restricted space, Board, which Ben
/// manages. Dee and Eve are Admins whom Board was never shared with, and Cy is a member.
struct Org {
    store: Store,
    clock: Arc<SetClock>,
    root: ObjectId,
    ada: PermissionContext,
    ben: PermissionContext,
    cy: PermissionContext,
    dee: PermissionContext,
    eve: PermissionContext,
    board: ObjectId,
    minutes: ObjectId,
}

async fn org() -> Org {
    let (url, _) = fresh_database().await;
    let clock = Arc::new(SetClock::new(datetime!(2026-12-24 09:00 UTC)));
    let store = Store::connect(&url)
        .await
        .unwrap()
        .with_clock(Arc::clone(&clock) as Arc<dyn scribant_model::Clock>);
    let made = store
        .create_test_org("emergency.example", "Acme", "Ada")
        .await
        .unwrap();
    let ada = PermissionContext::new(made.org, made.owner);
    let mut people = Vec::new();
    for name in ["Ben", "Cy", "Dee", "Eve"] {
        let id = store.create_user(&ada, name).await.unwrap();
        people.push(PermissionContext::new(made.org, id));
    }
    for admin in [&people[2], &people[3]] {
        store
            .assign_org_role(&ada, admin.actor(), OrgRole::Admin)
            .await
            .unwrap();
    }
    let mut new = NewObject::new(builtin::space(), made.root.id, json!({ "name": "Board" }));
    new.inherits = false;
    let board = store.create(&ada, new).await.unwrap().id;
    store
        .appoint_manager(&ada, board, people[0].actor())
        .await
        .unwrap();
    let minutes = store
        .create(
            &ada,
            NewObject::new(builtin::folder(), board, json!({ "name": "Minutes" })),
        )
        .await
        .unwrap()
        .id;
    let [ben, cy, dee, eve]: [PermissionContext; 4] = people.try_into().unwrap();
    Org {
        store,
        clock,
        root: made.root.id,
        ada,
        ben,
        cy,
        dee,
        eve,
        board,
        minutes,
    }
}

impl Org {
    /// The notices `who` holds on `object`, as (trigger, who it is about).
    async fn notices(&self, who: &PermissionContext, object: ObjectId) -> Vec<(String, String)> {
        let mut found: Vec<(String, String)> = self
            .store
            .annotations(who, object)
            .await
            .unwrap()
            .into_iter()
            // But for being told Board was shared with them, when the org was set up.
            .filter(|a| a.kind == builtin::notification() && a.value["trigger"] != "share")
            .map(|a| {
                (
                    a.value["trigger"].as_str().unwrap().to_owned(),
                    a.value["actor"].as_str().unwrap().to_owned(),
                )
            })
            .collect();
        found.sort();
        found
    }

    async fn audited(&self, action: &str) -> Vec<scribant_store::AuditEntry> {
        let query = AuditQuery {
            action: Some(action.to_owned()),
            ..AuditQuery::default()
        };
        self.store.audit_log(&self.ada, &query).await.unwrap()
    }
}

fn about(trigger: &str, who: PrincipalId) -> (String, String) {
    (trigger.to_owned(), who.to_string())
}

#[tokio::test]
async fn an_admin_takes_emergency_access_for_a_time_and_everyone_who_should_know_is_told() {
    let o = org().await;
    let hidden =
        |r: Result<scribant_model::Object, StoreError>| matches!(r, Err(StoreError::NotFound(_)));
    assert!(hidden(o.store.get(&o.dee, o.minutes).await));

    // Only those who run the org ask, with a reason, for a week at most, and never for what
    // takes no grants.
    let refused = o
        .store
        .request_emergency_access(&o.cy, o.board, "curious", None)
        .await;
    assert!(
        matches!(refused, Err(StoreError::Forbidden { .. })),
        "{refused:?}"
    );
    for (reason, hours) in [
        ("  ", None),
        ("a dispute", Some(0)),
        ("a dispute", Some(169)),
    ] {
        let refused = o
            .store
            .request_emergency_access(&o.dee, o.board, reason, hours)
            .await;
        assert!(
            matches!(refused, Err(StoreError::InvalidName(_))),
            "{refused:?}"
        );
    }
    let refused = o
        .store
        .request_emergency_access(&o.dee, o.root, "a dispute", None)
        .await;
    assert!(
        matches!(refused, Err(StoreError::Grant(GrantRefusal::Root))),
        "{refused:?}"
    );

    // Dee asks, and it opens at once, for a day: she reads Board and what is in it, and
    // changes nothing.
    let asked = o
        .store
        .request_emergency_access(&o.dee, o.board, " A customer disputes the minutes ", None)
        .await
        .unwrap();
    assert_eq!(asked.state, EmergencyState::Granted);
    assert_eq!(asked.reason, "A customer disputes the minutes");
    assert_eq!(
        (asked.hours, asked.space_name.as_deref()),
        (24, Some("Board"))
    );
    assert_eq!(asked.expires_at, Some(datetime!(2026-12-25 09:00 UTC)));
    assert_eq!(
        o.store.get(&o.dee, o.minutes).await.unwrap().body["name"],
        "Minutes"
    );
    let renamed = o
        .store
        .update(&o.dee, o.minutes, 1, json!({ "name": "Mine" }))
        .await;
    assert!(
        matches!(renamed, Err(StoreError::Forbidden { .. })),
        "{renamed:?}"
    );
    // It shows where Board is shared, with her reason.
    let grants = o.store.grants_on(&o.ben, o.board).await.unwrap();
    let hers = grants
        .iter()
        .find(|g| g.principal == o.dee.actor())
        .unwrap();
    assert_eq!(hers.role.as_str(), "coldline.viewer");
    assert_eq!(
        hers.reason.as_deref(),
        Some("A customer disputes the minutes")
    );
    // Twice at once is refused.
    let again = o
        .store
        .request_emergency_access(&o.dee, o.board, "again", None)
        .await;
    assert!(matches!(again, Err(StoreError::GrantExists)), "{again:?}");

    // Board's Manager and its owner are told on Board; the other Admin on the org's root;
    // Dee herself and a member are not.
    let opened = about("emergency_access", o.dee.actor());
    assert_eq!(
        o.notices(&o.ben, o.board).await,
        std::slice::from_ref(&opened)
    );
    assert_eq!(
        o.notices(&o.ada, o.board).await,
        std::slice::from_ref(&opened)
    );
    assert_eq!(o.notices(&o.eve, o.root).await, [opened]);
    assert!(o.notices(&o.dee, o.board).await.is_empty());
    assert!(o.notices(&o.dee, o.root).await.is_empty());
    assert!(o.notices(&o.cy, o.root).await.is_empty());

    // What she does under it is tagged with the request: here, a mark of her own.
    let as_docs = PermissionContext::for_app(
        o.dee.org(),
        o.dee.actor(),
        builtin::DOCS_APP.parse().unwrap(),
    );
    o.store
        .annotate(
            &as_docs,
            o.minutes,
            &builtin::docs_starred(),
            "",
            &json!({}),
        )
        .await
        .unwrap();
    let marks = o.audited("annotation_set").await;
    let hers = marks
        .iter()
        .find(|e| e.actor == Some(o.dee.actor()))
        .unwrap();
    assert_eq!(hers.details["emergency"], asked.id.to_string());
    // Telling Board's Manager was done in her name, and is not something she did under it.
    assert!(
        marks
            .iter()
            .filter(|e| e.details["holder"] != o.dee.actor().to_string())
            .all(|e| e.details.get("emergency").is_none()),
        "{marks:?}"
    );
    let opened = o.audited("emergency_access").await;
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].details["request"], asked.id.to_string());
    assert_eq!(
        opened[0].details["reason"],
        "A customer disputes the minutes"
    );

    // Everyone who runs the org sees it listed; a member does not.
    let listed = o.store.emergency_requests(&o.eve).await.unwrap();
    assert_eq!(listed, std::slice::from_ref(&asked));
    assert!(matches!(
        o.store.emergency_requests(&o.cy).await,
        Err(StoreError::Forbidden { .. })
    ));

    // A day later it is over by itself.
    o.clock.set(datetime!(2026-12-25 09:00:01 UTC));
    assert!(hidden(o.store.get(&o.dee, o.minutes).await));
    let listed = o.store.emergency_requests(&o.eve).await.unwrap();
    assert_eq!(listed[0].state, EmergencyState::Ended);

    // Eve takes it for two hours and ends it early herself; anyone who runs the org could.
    let asked = o
        .store
        .request_emergency_access(&o.eve, o.minutes, "to check one file", Some(2))
        .await
        .unwrap();
    assert_eq!(asked.expires_at, Some(datetime!(2026-12-25 11:00:01 UTC)));
    assert_eq!(asked.space_name, None);
    assert!(o.store.get(&o.eve, o.minutes).await.is_ok());
    let ended = o
        .store
        .end_emergency_access(&o.eve, asked.id)
        .await
        .unwrap();
    assert_eq!(ended.state, EmergencyState::Ended);
    assert!(hidden(o.store.get(&o.eve, o.minutes).await));
    let twice = o.store.end_emergency_access(&o.ada, asked.id).await;
    assert!(
        matches!(twice, Err(StoreError::RequestDecided(_))),
        "{twice:?}"
    );
    assert_eq!(o.audited("emergency_access_ended").await.len(), 1);
}

#[tokio::test]
async fn where_the_org_asks_a_second_owner_or_admin_decides() {
    let o = org().await;
    o.store
        .set_policy(&o.ada, Policy::EmergencyApproval(true))
        .await
        .unwrap();
    let hidden =
        |r: Result<scribant_model::Object, StoreError>| matches!(r, Err(StoreError::NotFound(_)));

    // Dee's request waits, and opens nothing. The others who run the org are told.
    let asked = o
        .store
        .request_emergency_access(&o.dee, o.board, "a dispute", Some(48))
        .await
        .unwrap();
    assert_eq!(asked.state, EmergencyState::Waiting);
    assert_eq!(asked.expires_at, None);
    assert!(hidden(o.store.get(&o.dee, o.board).await));
    let waits = about("emergency_request", o.dee.actor());
    assert_eq!(
        o.notices(&o.ada, o.root).await,
        std::slice::from_ref(&waits)
    );
    assert_eq!(o.notices(&o.eve, o.root).await, [waits]);
    assert!(o.notices(&o.dee, o.root).await.is_empty());
    assert!(o.notices(&o.ben, o.board).await.is_empty());

    // Not her own to approve, nor a member's.
    for who in [&o.dee, &o.cy] {
        let refused = o.store.decide_emergency_access(who, asked.id, true).await;
        assert!(
            matches!(refused, Err(StoreError::Forbidden { .. })),
            "{refused:?}"
        );
    }
    // Eve approves: it opens now, for the time asked, and Board's Manager is told.
    o.clock.set(datetime!(2026-12-24 10:00 UTC));
    let approved = o
        .store
        .decide_emergency_access(&o.eve, asked.id, true)
        .await
        .unwrap();
    assert_eq!(approved.state, EmergencyState::Granted);
    assert_eq!(approved.decided_by, Some(o.eve.actor()));
    assert_eq!(approved.expires_at, Some(datetime!(2026-12-26 10:00 UTC)));
    assert!(o.store.get(&o.dee, o.board).await.is_ok());
    assert_eq!(
        o.notices(&o.ben, o.board).await,
        [about("emergency_access", o.dee.actor())]
    );
    let twice = o
        .store
        .decide_emergency_access(&o.ada, asked.id, false)
        .await;
    assert!(
        matches!(twice, Err(StoreError::RequestDecided(_))),
        "{twice:?}"
    );

    // Another is refused, and a third taken back by who asked: neither opens anything.
    let second = o
        .store
        .request_emergency_access(&o.eve, o.minutes, "to look", None)
        .await
        .unwrap();
    let refused = o
        .store
        .decide_emergency_access(&o.ada, second.id, false)
        .await
        .unwrap();
    assert_eq!(refused.state, EmergencyState::Refused);
    let third = o
        .store
        .request_emergency_access(&o.eve, o.minutes, "to look again", None)
        .await
        .unwrap();
    let withdrawn = o
        .store
        .end_emergency_access(&o.eve, third.id)
        .await
        .unwrap();
    assert_eq!(withdrawn.state, EmergencyState::Withdrawn);
    assert!(hidden(o.store.get(&o.eve, o.minutes).await));
    assert_eq!(o.audited("emergency_access_requested").await.len(), 3);
    assert_eq!(o.audited("emergency_access_refused").await.len(), 1);
    assert_eq!(o.audited("emergency_access").await.len(), 1);

    // With nobody else to ask, the policy would lock the last Owner out: it opens at once.
    for admin in [&o.dee, &o.eve] {
        o.store
            .remove_org_role(&o.ada, admin.actor(), OrgRole::Admin)
            .await
            .unwrap();
    }
    let alone = o
        .store
        .request_emergency_access(&o.ada, o.minutes, "nobody else is here", Some(1))
        .await;
    // Ada owns Board, so she is already there; it is granted all the same, and said.
    assert_eq!(alone.unwrap().state, EmergencyState::Granted);
}
