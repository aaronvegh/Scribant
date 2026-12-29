//! The audit log (spec 6.12, decision 0009): written with every event, hash-chained per org,
//! and out of reach of the server's own database role.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;
use common::CreateTestOrg as _;

use scribant_store::{AuditQuery, PermissionContext, Store, StoreError};
use serde_json::json;
use sqlx::{Connection, PgConnection, Row};

async fn superuser(url: &str) -> PgConnection {
    PgConnection::connect(url).await.unwrap()
}

/// The first broken row of the org's chain, or `None` if it holds.
async fn verify(admin: &mut PgConnection, org: scribant_model::OrgId) -> Option<i64> {
    sqlx::query_scalar("SELECT audit.verify($1)")
        .bind(org.as_uuid())
        .fetch_one(admin)
        .await
        .unwrap()
}

#[tokio::test]
async fn every_event_has_a_chained_audit_row() {
    let (url, admin_url) = common::fresh_database().await;
    let store = Store::connect(&url).await.unwrap();
    let org = store
        .create_test_org("a.example", "A", "Ada")
        .await
        .unwrap();
    let ctx = scribant_store::PermissionContext::new(org.org, org.owner);
    let ben = store.create_user(&ctx, "Ben").await.unwrap();
    // Restricted, as an open one also grants All Members (decision 0061).
    let mut new = scribant_store::NewObject::new(
        "coldline.space".parse().unwrap(),
        org.root.id,
        json!({ "name": "Secret plans" }),
    );
    new.inherits = false;
    let space = store.create(&ctx, new).await.unwrap();
    store
        .grant(
            &ctx,
            space.id,
            ben,
            &"coldline.viewer".parse().unwrap(),
            None,
            None,
        )
        .await
        .unwrap();
    store
        .update(
            &ctx,
            space.id,
            space.version,
            json!({ "name": "Open plans" }),
        )
        .await
        .unwrap();

    let mut admin = superuser(&admin_url).await;
    assert_eq!(verify(&mut admin, org.org).await, None);
    let rows = sqlx::query(
        "SELECT a.seq, a.action, a.event_seq, a.details::text AS details, e.kind \
         FROM audit.log a JOIN events e ON e.org_id = a.org_id AND e.seq = a.event_seq \
         WHERE a.org_id = $1 ORDER BY a.seq",
    )
    .bind(org.org.as_uuid())
    .fetch_all(&mut admin)
    .await
    .unwrap();
    let actions: Vec<String> = rows.iter().map(|r| r.get("action")).collect();
    assert_eq!(
        actions,
        [
            "org_created",
            // All Members, holding the Owner (decision 0061).
            "group_created",
            "enrolment_code_issued",
            "user_created",
            "create",
            "grant",
            // Ben's notification of the share (decision 0033).
            "annotation_set",
            "update"
        ]
    );
    for row in &rows {
        // One audit row for each event, with the same sequence number, in the same order.
        assert_eq!(row.get::<i64, _>("seq"), row.get::<i64, _>("event_seq"));
        assert_eq!(row.get::<String, _>("action"), row.get::<String, _>("kind"));
        // Ids and field names, never content (decision 0009).
        let details: String = row.get("details");
        assert!(!details.contains("plans"), "{details}");
    }
    let update: String = rows[rows.len() - 1].get("details");
    assert_eq!(update, r#"{"fields": ["name"]}"#);
}

#[tokio::test]
async fn tampering_shows() {
    let (url, admin_url) = common::fresh_database().await;
    let store = Store::connect(&url).await.unwrap();
    let org = store
        .create_test_org("a.example", "A", "Ada")
        .await
        .unwrap();
    let ctx = scribant_store::PermissionContext::new(org.org, org.owner);
    for name in ["Ben", "Cy", "Di"] {
        store.create_user(&ctx, name).await.unwrap();
    }
    let mut admin = superuser(&admin_url).await;
    assert_eq!(verify(&mut admin, org.org).await, None);

    // Even a superuser who edits a row leaves a mark.
    let mut tx = admin.begin().await.unwrap();
    sqlx::query("UPDATE audit.log SET actor = gen_random_uuid() WHERE org_id = $1 AND seq = 3")
        .bind(org.org.as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(verify(&mut tx, org.org).await, Some(3));
    tx.rollback().await.unwrap();

    // So does one who removes a row from the middle.
    let mut tx = admin.begin().await.unwrap();
    sqlx::query("DELETE FROM audit.log WHERE org_id = $1 AND seq = 3")
        .bind(org.org.as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(verify(&mut tx, org.org).await, Some(4));
    tx.rollback().await.unwrap();

    // And one who removes the newest row without fixing the head: the sixth, after the org, its
    // All Members group, the Owner's code and three people.
    let mut tx = admin.begin().await.unwrap();
    sqlx::query("DELETE FROM audit.log WHERE org_id = $1 AND seq = 6")
        .bind(org.org.as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(verify(&mut tx, org.org).await, Some(6));
    tx.rollback().await.unwrap();

    assert_eq!(verify(&mut admin, org.org).await, None);
}

/// Decision 0192: the log is read for an Owner, an Admin or an Auditor, through the schema's
/// functions alone: newest first, by pages, by who, what, when and text; an export is itself
/// audited; and a check of the chain says where it breaks.
#[tokio::test]
async fn the_log_is_read_searched_exported_and_checked() {
    let (url, admin_url) = common::fresh_database().await;
    let store = Store::connect(&url).await.unwrap();
    let org = store
        .create_test_org("a.example", "Acme", "Ada")
        .await
        .unwrap();
    let ada = PermissionContext::new(org.org, org.owner);
    let ben = store.create_user(&ada, "Ben").await.unwrap();
    let cy = store.create_user(&ada, "Cy").await.unwrap();
    store
        .assign_org_role(&ada, cy, scribant_authz::OrgRole::Auditor)
        .await
        .unwrap();
    store.create_group(&ada, "Team").await.unwrap();
    let (ben, cy) = (
        PermissionContext::new(org.org, ben),
        PermissionContext::new(org.org, cy),
    );
    let all_of = AuditQuery::default;

    // A member reads none of it.
    for refused in [
        store.audit_log(&ben, &all_of()).await.map(|_| ()),
        store.audit_chain(&ben).await.map(|_| ()),
    ] {
        assert!(
            matches!(refused, Err(StoreError::Forbidden { .. })),
            "{refused:?}"
        );
    }

    // The Auditor reads all of it, newest first, as it was written.
    let mut admin = superuser(&admin_url).await;
    let written: Vec<String> =
        sqlx::query_scalar("SELECT action FROM audit.log WHERE org_id = $1 ORDER BY seq DESC")
            .bind(org.org.as_uuid())
            .fetch_all(&mut admin)
            .await
            .unwrap();
    let all = store.audit_log(&cy, &all_of()).await.unwrap();
    assert!(all.len() > 4, "{}", all.len());
    assert_eq!(
        all.iter().map(|e| e.action.clone()).collect::<Vec<_>>(),
        written
    );
    assert!(all.windows(2).all(|w| w[0].seq == w[1].seq + 1));
    assert!(all.iter().all(|e| e.hash.len() == 32));

    // By pages.
    let page = |before, limit| AuditQuery {
        before,
        limit,
        ..all_of()
    };
    let first = store.audit_log(&cy, &page(None, 2)).await.unwrap();
    assert_eq!(first, all[..2]);
    let next = store
        .audit_log(&cy, &page(Some(first[1].seq), 2))
        .await
        .unwrap();
    assert_eq!(next, all[2..4]);

    // By who did it, by the action, and by what it was done to.
    let by_ada = AuditQuery {
        actor: Some(ada.actor()),
        ..all_of()
    };
    let hers = store.audit_log(&cy, &by_ada).await.unwrap();
    assert!(!hers.is_empty() && hers.iter().all(|e| e.actor == Some(ada.actor())));
    let nobody = AuditQuery {
        actor: Some(cy.actor()),
        ..all_of()
    };
    assert!(store.audit_log(&cy, &nobody).await.unwrap().is_empty());
    let action = all[0].action.clone();
    let of_one = AuditQuery {
        action: Some(action.clone()),
        ..all_of()
    };
    let one = store.audit_log(&cy, &of_one).await.unwrap();
    assert!(!one.is_empty() && one.iter().all(|e| e.action == action));
    let on = all.iter().find_map(|e| e.object).unwrap();
    let of_it = AuditQuery {
        object: Some(on),
        ..all_of()
    };
    let its = store.audit_log(&cy, &of_it).await.unwrap();
    assert!(!its.is_empty() && its.iter().all(|e| e.object == Some(on)));

    // By time.
    let holding = |text: &str| AuditQuery {
        text: Some(text.to_owned()),
        ..all_of()
    };
    let now = time::OffsetDateTime::now_utc();
    let since = |from, to| AuditQuery {
        from,
        to,
        ..all_of()
    };
    let hour = time::Duration::hours(1);
    for (from, to, any) in [
        (Some(now - hour), None, true),
        (Some(now + hour), None, false),
        (None, Some(now + hour), true),
        (None, Some(now - hour), false),
    ] {
        let rows = store.audit_log(&cy, &since(from, to)).await.unwrap();
        assert_eq!(!rows.is_empty(), any, "{from:?} {to:?}");
    }

    // An export is audited once, with what was asked for; reading is not.
    let export = |before| AuditQuery {
        before,
        export: true,
        ..holding("100%_sure")
    };
    assert!(
        store
            .audit_log(&cy, &export(None))
            .await
            .unwrap()
            .is_empty()
    );
    store.audit_log(&cy, &export(Some(2))).await.unwrap();
    let after = store.audit_log(&cy, &all_of()).await.unwrap();
    assert_eq!(after.len(), all.len() + 1);
    assert_eq!(after[0].action, "audit_exported");
    assert_eq!(after[0].actor, Some(cy.actor()));
    assert_eq!(after[0].details["text"], "100%_sure");

    // By text, whatever its case, and nothing in it is a wildcard: only that row holds it.
    let found = store.audit_log(&cy, &holding("100%_SURE")).await.unwrap();
    assert_eq!(found, after[..1]);
    let wild = store.audit_log(&cy, &holding("1%e")).await.unwrap();
    assert!(wild.is_empty(), "{wild:?}");

    // The chain holds, and its newest hash is the newest row's.
    let chain = store.audit_chain(&cy).await.unwrap();
    assert_eq!(chain.rows, after[0].seq);
    assert_eq!(chain.head.as_deref(), Some(after[0].hash.as_slice()));
    assert_eq!(chain.broken_at, None);
    // A row changed behind the server's back is found.
    sqlx::query("UPDATE audit.log SET action = 'nothing' WHERE org_id = $1 AND seq = 3")
        .bind(org.org.as_uuid())
        .execute(&mut admin)
        .await
        .unwrap();
    assert_eq!(store.audit_chain(&ada).await.unwrap().broken_at, Some(3));
}

#[tokio::test]
async fn the_server_role_can_only_append() {
    let (url, _) = common::fresh_database().await;
    let store = Store::connect(&url).await.unwrap();
    let org = store
        .create_test_org("a.example", "A", "Ada")
        .await
        .unwrap();
    let mut app = PgConnection::connect(&url).await.unwrap();
    for sql in [
        "SELECT count(*) FROM audit.log",
        "SELECT count(*) FROM audit.heads",
        "UPDATE audit.log SET actor = NULL",
        "DELETE FROM audit.log",
        "TRUNCATE audit.log",
        "INSERT INTO audit.heads (org_id, seq, hash) VALUES (gen_random_uuid(), 0, '\\x00')",
        "SELECT audit.verify(gen_random_uuid())",
        "SELECT audit.payload(gen_random_uuid(), 1, now(), NULL, 'x', NULL, '{}', NULL)",
        "CREATE TABLE audit.mine (x int)",
        "DROP TABLE audit.log",
        "GRANT SELECT ON audit.log TO scribant",
    ] {
        let error = sqlx::raw_sql(sql).execute(&mut app).await.unwrap_err();
        let sqlx::Error::Database(e) = &error else {
            panic!("{sql}: {error}");
        };
        // 42501 is insufficient_privilege; 42883 is undefined_function for what it cannot see.
        assert!(
            matches!(e.code().as_deref(), Some("42501" | "42883")),
            "{sql}: {e}"
        );
    }
    // Appending is allowed, but only as a whole row of the chain.
    sqlx::query("SELECT audit.append($1, NULL, 'test', NULL, '{}', NULL)")
        .bind(org.org.as_uuid())
        .execute(&mut app)
        .await
        .unwrap();
}

#[tokio::test]
async fn the_store_refuses_to_start_without_the_audit_schema() {
    let (url, _) = common::bare_database().await;
    let error = Store::connect(&url).await.unwrap_err();
    assert!(matches!(error, StoreError::AuditNotInstalled(_)), "{error}");
}

#[tokio::test]
async fn the_store_refuses_to_start_if_it_can_read_the_audit_log() {
    let (url, admin_url) = common::fresh_database().await;
    let mut admin = superuser(&admin_url).await;
    sqlx::raw_sql("GRANT SELECT ON audit.log TO scribant")
        .execute(&mut admin)
        .await
        .unwrap();
    let error = Store::connect(&url).await.unwrap_err();
    assert!(matches!(error, StoreError::AuditExposed(_)), "{error}");
}

#[tokio::test]
async fn installing_again_changes_nothing() {
    let (url, admin_url) = common::fresh_database().await;
    let store = Store::connect(&url).await.unwrap();
    let org = store
        .create_test_org("a.example", "A", "Ada")
        .await
        .unwrap();
    scribant_store::install_audit(&admin_url, "scribant")
        .await
        .unwrap();
    let mut admin = superuser(&admin_url).await;
    let versions: i64 = sqlx::query_scalar("SELECT count(*) FROM audit.versions")
        .fetch_one(&mut admin)
        .await
        .unwrap();
    assert_eq!(versions, 2);
    assert_eq!(verify(&mut admin, org.org).await, None);
    let refused = scribant_store::install_audit(&admin_url, scribant_store::AUDIT_ROLE).await;
    assert!(matches!(refused, Err(StoreError::AuditExposed(_))));
}
