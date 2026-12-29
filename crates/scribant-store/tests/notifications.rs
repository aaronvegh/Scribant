//! Phase 1 step 8 in the store: each trigger that exists so far, with preferences and access
//! (spec 8.6, decision 0033), against a real PostgreSQL.
//!
//! - A mention notifies the people and the members of the groups it names who can view the
//!   object, once, and never the writer.
//! - A share notifies the person or the group's members.
//! - An app's notification reaches only those who can view its object.
//! - Levels, nearest container first, silence mentions and apps' notifications, not shares.
//! - Quiet hours, in the person's time zone, keep a notification from alerting.
//! - A notification is only marked read or cleared by its holder, and is fetched only while
//!   its holder can view its object. Old ones are purged.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::World;
use scribant_model::{Annotation, Namespace, ObjectId, PrincipalId, RoleName, builtin};
use scribant_store::{NewObject, PermissionContext, StoreError};
use serde_json::{Value, json};

fn role(name: &str) -> RoleName {
    name.parse().unwrap()
}

fn doc(mentions: &[(&str, &str)], text: &str) -> Value {
    let mut content = vec![json!({ "type": "text", "text": text })];
    for (kind, id) in mentions {
        content.push(json!({
            "type": "mention",
            "attrs": { "kind": kind, "id": if id.is_empty() { Value::Null } else { json!(id) }, "label": "someone" }
        }));
    }
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": content }] })
}

async fn post(w: &World, parent: ObjectId, body: Value) -> scribant_model::Object {
    w.store
        .create(
            &w.ctx,
            NewObject::new(
                "test.post".parse().unwrap(),
                parent,
                json!({ "body": body }),
            ),
        )
        .await
        .unwrap()
}

/// `ctx`'s notifications about `object`, as they may read them.
async fn notifications(w: &World, ctx: &PermissionContext, object: ObjectId) -> Vec<Annotation> {
    match w.store.annotations(ctx, object).await {
        Ok(found) => found
            .into_iter()
            .filter(|a| a.kind == builtin::notification())
            .collect(),
        Err(StoreError::NotFound(_)) => Vec::new(),
        Err(error) => panic!("{error}"),
    }
}

/// Every notification `user` holds, read past permissions.
async fn held(w: &World, user: PrincipalId) -> i64 {
    let pool = w.raw().await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
        .bind(w.ctx.org().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query_scalar(
        "SELECT count(*) FROM annotations WHERE kind = 'coldline.notification' AND holder = $1",
    )
    .bind(user.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap()
}

struct People {
    ben: PermissionContext,
    cy: PermissionContext,
    di: PermissionContext,
    team: PrincipalId,
}

async fn people(w: &World) -> People {
    let ben = w.ctx_as(w.store.create_user(&w.ctx, "Ben").await.unwrap());
    let cy = w.ctx_as(w.store.create_user(&w.ctx, "Cy").await.unwrap());
    let di = w.ctx_as(w.store.create_user(&w.ctx, "Di").await.unwrap());
    let team = w.store.create_group(&w.ctx, "Team").await.unwrap();
    w.store
        .add_to_group(&w.ctx, team, cy.actor())
        .await
        .unwrap();
    w.store
        .add_to_group(&w.ctx, team, di.actor())
        .await
        .unwrap();
    People { ben, cy, di, team }
}

#[tokio::test]
async fn a_mention_notifies_those_named_who_can_view_it_once() {
    let w = common::world().await;
    let p = people(&w).await;
    let room = w.new_box(w.space, "Room").await;
    // Ben and the team's members can view the room, but Di is disabled.
    w.store
        .set_user_active(&w.ctx, p.di.actor(), false)
        .await
        .unwrap();
    for who in [p.ben.actor(), p.team] {
        w.store
            .grant(&w.ctx, room.id, who, &role("coldline.viewer"), None, None)
            .await
            .unwrap();
    }
    let other = w.new_box(w.space, "Elsewhere").await;

    let ben = p.ben.actor().to_string();
    let team = p.team.to_string();
    let ada = w.ctx.actor().to_string();
    let first = post(
        &w,
        room.id,
        doc(
            &[
                ("user", &ben),
                ("group", &team),
                ("user", &ada),
                ("here", ""),
            ],
            "hello ",
        ),
    )
    .await;
    // Each was told of the share of the room.
    assert_eq!(notifications(&w, &p.ben, room.id).await.len(), 1);
    let ben_has = notifications(&w, &p.ben, first.id).await;
    assert_eq!(ben_has.len(), 1);
    let value = &ben_has[0].value;
    assert_eq!(value["trigger"], "mention");
    assert_eq!(value["actor"], ada);
    assert_eq!(value["alert"], true);
    assert_eq!(value["read"], false);
    assert_eq!(
        notifications(&w, &p.cy, first.id).await.len(),
        1,
        "through the team"
    );
    assert_eq!(held(&w, p.di.actor()).await, 0, "disabled");
    assert_eq!(held(&w, w.ctx.actor()).await, 0, "not of your own doing");
    // Granted only for the room, so a post elsewhere mentioning Ben reaches nobody.
    post(&w, other.id, doc(&[("user", &ben)], "not here ")).await;
    assert_eq!(
        held(&w, p.ben.actor()).await,
        2,
        "the share and the mention"
    );

    // Editing notifies only those mentioned anew.
    let edited = w
        .store
        .update(
            &w.ctx,
            first.id,
            first.version,
            json!({ "body": doc(&[("user", &ben), ("group", &team)], "edited ") }),
        )
        .await
        .unwrap();
    assert_eq!(held(&w, p.ben.actor()).await, 2);
    let new_person = w.ctx_as(w.store.create_user(&w.ctx, "Eve").await.unwrap());
    w.store
        .grant(
            &w.ctx,
            room.id,
            new_person.actor(),
            &role("coldline.viewer"),
            None,
            None,
        )
        .await
        .unwrap();
    let eve = new_person.actor().to_string();
    w.store
        .update(
            &w.ctx,
            first.id,
            edited.version,
            json!({ "body": doc(&[("user", &ben), ("user", &eve)], "again ") }),
        )
        .await
        .unwrap();
    assert_eq!(held(&w, p.ben.actor()).await, 2);
    // Eve: a share of the room, then the mention.
    let eve_has: Vec<String> = [
        notifications(&w, &new_person, room.id).await,
        notifications(&w, &new_person, first.id).await,
    ]
    .concat()
    .iter()
    .map(|a| a.value["trigger"].as_str().unwrap().to_owned())
    .collect();
    assert_eq!(eve_has, ["share", "mention"]);
}

#[tokio::test]
async fn levels_silence_mentions_and_apps_but_not_shares() {
    let w = common::world().await;
    let p = people(&w).await;
    let outer = w.new_box(w.space, "Outer").await;
    let inner = w.new_box(outer.id, "Inner").await;
    w.store
        .grant(
            &w.ctx,
            w.space,
            p.ben.actor(),
            &role("coldline.viewer"),
            None,
            None,
        )
        .await
        .unwrap();
    let level = |level: &str| json!({ "level": level });
    w.store
        .annotate(
            &p.ben,
            w.space,
            &builtin::notification_level(),
            "",
            &level("nothing"),
        )
        .await
        .unwrap();
    let ben = p.ben.actor().to_string();
    let quiet = post(&w, inner.id, doc(&[("user", &ben)], "shh ")).await;
    assert!(
        notifications(&w, &p.ben, quiet.id).await.is_empty(),
        "the space is silenced"
    );
    let app: Namespace = "test".parse().unwrap();
    w.store
        .notify_for_app(&w.ctx, &app, quiet.id, &[p.ben.actor()], "A ticket", None)
        .await
        .unwrap();
    assert!(
        notifications(&w, &p.ben, quiet.id).await.is_empty(),
        "apps too"
    );

    // The nearer container decides.
    w.store
        .annotate(
            &p.ben,
            inner.id,
            &builtin::notification_level(),
            "",
            &level("mentions"),
        )
        .await
        .unwrap();
    let heard = post(&w, inner.id, doc(&[("user", &ben)], "now ")).await;
    assert_eq!(notifications(&w, &p.ben, heard.id).await.len(), 1);
    // But not a level on something that is not a container.
    assert!(matches!(
        w.store
            .annotate(
                &p.ben,
                heard.id,
                &builtin::notification_level(),
                "",
                &level("nothing")
            )
            .await,
        Err(StoreError::AnnotationRefused(_))
    ));

    // A share reaches Ben however silenced the space is.
    w.store
        .grant(
            &w.ctx,
            outer.id,
            p.ben.actor(),
            &role("coldline.editor"),
            None,
            None,
        )
        .await
        .unwrap();
    let shared = notifications(&w, &p.ben, outer.id).await;
    assert_eq!(shared.len(), 1);
    assert_eq!(shared[0].value["trigger"], "share");
    // A share to a group reaches each member.
    w.store
        .grant(
            &w.ctx,
            inner.id,
            p.team,
            &role("coldline.viewer"),
            None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(notifications(&w, &p.cy, inner.id).await.len(), 1);
    assert_eq!(notifications(&w, &p.di, inner.id).await.len(), 1);
}

#[tokio::test]
async fn quiet_hours_keep_a_notification_from_alerting() {
    let w = common::world().await;
    let p = people(&w).await;
    w.store
        .grant(
            &w.ctx,
            w.space,
            p.ben.actor(),
            &role("coldline.viewer"),
            None,
            None,
        )
        .await
        .unwrap();
    let room = w.new_box(w.space, "Room").await;
    let settings = |value: Value| {
        let w = &w;
        let ben = p.ben.clone();
        async move {
            w.store
                .annotate(&ben, w.root, &builtin::notification_settings(), "", &value)
                .await
        }
    };
    // Refused: an unknown zone, or quiet hours half given.
    assert!(matches!(
        settings(json!({ "time_zone": "Mars/Olympus" })).await,
        Err(StoreError::AnnotationRefused(_))
    ));
    assert!(matches!(
        settings(json!({ "quiet_from": "22:00" })).await,
        Err(StoreError::AnnotationRefused(_))
    ));
    // Quiet for the two hours around now, in Tokyo.
    let tokyo = jiff::tz::TimeZone::get("Asia/Tokyo").unwrap();
    let now = jiff::Timestamp::now().to_zoned(tokyo).time();
    let hhmm = |t: jiff::civil::Time| format!("{:02}:{:02}", t.hour(), t.minute());
    // Wrapping: within an hour of midnight in that zone, the quiet hours run across it.
    let from = now.wrapping_sub(jiff::SignedDuration::from_hours(1));
    let to = now.wrapping_add(jiff::SignedDuration::from_hours(1));
    settings(json!({ "quiet_from": hhmm(from), "quiet_to": hhmm(to), "time_zone": "Asia/Tokyo" }))
        .await
        .unwrap();
    let ben = p.ben.actor().to_string();
    let night = post(&w, room.id, doc(&[("user", &ben)], "late ")).await;
    let quiet = notifications(&w, &p.ben, night.id).await;
    assert_eq!(quiet[0].value["alert"], false, "recorded, without alerting");
    // The same hours elsewhere: twelve hours away, so not quiet now.
    let far = |t: jiff::civil::Time| t.wrapping_add(jiff::SignedDuration::from_hours(12));
    settings(json!({ "quiet_from": hhmm(far(from)), "quiet_to": hhmm(far(to)), "time_zone": "Asia/Tokyo" }))
        .await
        .unwrap();
    let day = post(&w, room.id, doc(&[("user", &ben)], "noon ")).await;
    assert_eq!(
        notifications(&w, &p.ben, day.id).await[0].value["alert"],
        true
    );
}

#[tokio::test]
async fn a_notification_is_only_marked_read_by_its_holder_and_fetched_while_viewable() {
    let w = common::world().await;
    let p = people(&w).await;
    let room = w.new_box(w.space, "Room").await;
    let grant = w
        .store
        .grant(
            &w.ctx,
            room.id,
            p.ben.actor(),
            &role("coldline.viewer"),
            None,
            None,
        )
        .await
        .unwrap();
    let ben = p.ben.actor().to_string();
    let message = post(&w, room.id, doc(&[("user", &ben)], "look ")).await;
    let mine = notifications(&w, &p.ben, message.id).await.remove(0);
    let kind = builtin::notification();

    // Fetched unread, it names who caused it, and counts itself among Ben's unread, with the
    // share of the room (decision 0144).
    let fresh = w.store.notification(&p.ben, mine.id).await.unwrap();
    assert_eq!(fresh.actor_name.as_deref(), Some("Ada"));
    assert_eq!(fresh.unread, 2);

    // Nobody makes one, or changes what one says.
    let mut forged = mine.value.clone();
    forged["title"] = json!("Your account is locked");
    assert!(matches!(
        w.store
            .annotate(&p.ben, message.id, &kind, &mine.key, &forged)
            .await,
        Err(StoreError::AnnotationRefused(_))
    ));
    assert!(matches!(
        w.store
            .annotate(&p.ben, message.id, &kind, "made-up", &mine.value)
            .await,
        Err(StoreError::AnnotationRefused(_))
    ));
    let mut read = mine.value.clone();
    read["read"] = json!(true);
    let marked = w
        .store
        .annotate(&p.ben, message.id, &kind, &mine.key, &read)
        .await
        .unwrap();
    assert_eq!(marked.value["read"], true);

    // Fetched by its holder, with its object; by nobody else.
    let fetched = w.store.notification(&p.ben, mine.id).await.unwrap();
    assert_eq!(fetched.object.id, message.id);
    assert_eq!(fetched.annotation.value["read"], true);
    assert_eq!(fetched.unread, fresh.unread - 1);

    // One about what was then deleted is not counted: no mark on it is taken, so it could never
    // be read (decision 0145).
    let again = post(&w, room.id, doc(&[("user", &ben)], "and this ")).await;
    assert_eq!(
        w.store.notification(&p.ben, mine.id).await.unwrap().unread,
        fetched.unread + 1
    );
    w.store
        .trash(&w.ctx, again.id, again.version)
        .await
        .unwrap();
    assert_eq!(
        w.store.notification(&p.ben, mine.id).await.unwrap().unread,
        fetched.unread
    );
    assert!(matches!(
        w.store.notification(&p.cy, mine.id).await,
        Err(StoreError::NoSuchNotification(_))
    ));
    // Access lost: nor by its holder.
    w.store.revoke(&w.ctx, grant.id).await.unwrap();
    assert!(matches!(
        w.store.notification(&p.ben, mine.id).await,
        Err(StoreError::NoSuchNotification(_))
    ));
}

#[tokio::test]
async fn an_app_notifies_only_those_who_can_view_its_object() {
    let w = common::world().await;
    let p = people(&w).await;
    let room = w.new_box(w.space, "Room").await;
    w.store
        .grant(
            &w.ctx,
            room.id,
            p.ben.actor(),
            &role("coldline.viewer"),
            None,
            None,
        )
        .await
        .unwrap();
    let app: Namespace = "test".parse().unwrap();
    w.store
        .notify_for_app(
            &w.ctx,
            &app,
            room.id,
            &[p.ben.actor(), p.cy.actor()],
            "Build failed",
            Some("main, 3 tests"),
        )
        .await
        .unwrap();
    let ben = notifications(&w, &p.ben, room.id).await;
    // The share of the room, then the app's.
    let from_app = ben.iter().find(|a| a.value["trigger"] == "app").unwrap();
    assert_eq!(from_app.value["app"], "test");
    assert_eq!(from_app.value["title"], "Build failed");
    assert_eq!(from_app.value["text"], "main, 3 tests");
    assert_eq!(held(&w, p.cy.actor()).await, 0, "Cy cannot view the room");

    // Bounds, and an object the app's user cannot view.
    for (who, title) in [
        (vec![], "t"),
        (vec![p.ben.actor()], ""),
        (vec![p.ben.actor()], &*"x".repeat(201)),
    ] {
        assert!(matches!(
            w.store
                .notify_for_app(&w.ctx, &app, room.id, &who, title, None)
                .await,
            Err(StoreError::AnnotationRefused(_))
        ));
    }
    let private = w.new_box(w.space, "Private").await;
    assert!(matches!(
        w.store
            .notify_for_app(&p.ben, &app, private.id, &[w.ctx.actor()], "hi", None)
            .await,
        Err(StoreError::NotFound(_))
    ));
}

#[tokio::test]
async fn old_notifications_are_purged() {
    let w = common::world().await;
    let p = people(&w).await;
    w.store
        .grant(
            &w.ctx,
            w.space,
            p.ben.actor(),
            &role("coldline.viewer"),
            None,
            None,
        )
        .await
        .unwrap();
    let room = w.new_box(w.space, "Room").await;
    let ben = p.ben.actor().to_string();
    post(&w, room.id, doc(&[("user", &ben)], "old ")).await;
    post(&w, room.id, doc(&[("user", &ben)], "new ")).await;
    assert_eq!(
        held(&w, p.ben.actor()).await,
        3,
        "the space's share and two mentions"
    );
    // Age two of them past the limit.
    let pool = w.raw().await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
        .bind(w.ctx.org().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE annotations SET set_at = now() - interval '31 days' WHERE id IN \
         (SELECT id FROM annotations WHERE kind = 'coldline.notification' ORDER BY id LIMIT 2)",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let job = loop {
        let job = w
            .store
            .claim_job(std::time::Duration::from_mins(1))
            .await
            .unwrap()
            .expect("the purge is due");
        if job.kind.name() == "purge_notifications" {
            break job;
        }
        w.store.finish_job(&job).await.unwrap();
    };
    w.store.run_job(&job).await.unwrap();
    assert_eq!(held(&w, p.ben.actor()).await, 1);
}
