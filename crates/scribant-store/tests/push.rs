//! Push in the store (spec 5.10, 8.6, 10.2, decision 0144), against a real PostgreSQL:
//!
//! - A device registers its own push token only, and only one Apple would give.
//! - A notification that alerts queues a push job; one in quiet hours queues none.
//! - What a push job reads is decided as it runs: the holder's active, unmuted phones with a
//!   token, while the org sends mobile push; nothing once the notification is read.
//! - A token goes with its device's revocation, and when Apple says it is gone.
//! - The instance keeps one relay key, whichever worker makes it first.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::World;
use p256::ecdsa::SigningKey;
use scribant_model::{AnnotationId, DeviceId, KeyKind, Platform, PrincipalId, PublicKey, builtin};
use scribant_store::{NewEnrolment, NewObject, PermissionContext, PushEnvironment, StoreError};
use serde_json::{Value, json};

const TOKEN: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
const OTHER: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0";

fn device(seed: u8, platform: Platform) -> NewEnrolment {
    let signing = SigningKey::from_slice(&[seed; 32]).unwrap();
    NewEnrolment {
        name: "A device".into(),
        platform,
        key_kind: KeyKind::Hardware,
        public_key: PublicKey::from_sec1(signing.verifying_key().to_sec1_point(false).as_bytes())
            .unwrap(),
    }
}

async fn enrol(w: &World, user: PrincipalId, seed: u8, platform: Platform) -> DeviceId {
    let code = [seed; 32];
    w.store
        .issue_enrolment_code(&w.ctx, user, &code)
        .await
        .unwrap();
    w.store
        .enrol(w.ctx.org(), &code, device(seed, platform))
        .await
        .unwrap()
        .id
}

/// Posts in `parent` a message mentioning `who`, as Ada, and returns `who`'s notification of it.
async fn mention(
    w: &World,
    parent: scribant_model::ObjectId,
    who: &PermissionContext,
) -> AnnotationId {
    let body = json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [
        { "type": "mention", "attrs": { "kind": "user", "id": who.actor().to_string(), "label": "Ben" } },
        { "type": "text", "text": " look" }
    ] }] });
    let post = w
        .store
        .create(
            &w.ctx,
            NewObject::new(
                "test.post".parse().unwrap(),
                parent,
                json!({ "body": body }),
            ),
        )
        .await
        .unwrap();
    w.store
        .annotations(who, post.id)
        .await
        .unwrap()
        .into_iter()
        .find(|a| a.kind == builtin::notification())
        .unwrap()
        .id
}

/// The push jobs queued for `notification`.
async fn push_jobs(w: &World, notification: AnnotationId) -> i64 {
    let pool = w.raw().await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('coldline.jobs', 'worker', true)")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = 'push' AND key = $1")
        .bind(notification.to_string())
        .fetch_one(&mut *tx)
        .await
        .unwrap()
}

async fn targets(w: &World, notification: AnnotationId) -> Option<Vec<(DeviceId, String)>> {
    w.store
        .push_targets(w.ctx.org(), notification)
        .await
        .unwrap()
        .map(|t| t.devices.into_iter().map(|d| (d.device, d.token)).collect())
}

#[tokio::test]
async fn a_phone_is_pushed_to_only_as_its_owner_and_org_would_have_it() {
    let w = common::world().await;
    let ben = w.ctx_as(w.store.create_user(&w.ctx, "Ben").await.unwrap());
    w.store
        .grant(
            &w.ctx,
            w.space,
            ben.actor(),
            &"coldline.viewer".parse().unwrap(),
            None,
            None,
        )
        .await
        .unwrap();
    let room = w.new_box(w.space, "Room").await;
    let phone = enrol(&w, ben.actor(), 3, Platform::Ios).await;
    let tablet = enrol(&w, ben.actor(), 4, Platform::IpadOs).await;
    let laptop = enrol(&w, ben.actor(), 5, Platform::MacOs).await;

    // A device registers its own token only, and only one Apple would give.
    assert!(matches!(
        w.store
            .register_push(&w.ctx, phone, Some((TOKEN, PushEnvironment::Production)))
            .await,
        Err(StoreError::DeviceNotFound(_))
    ));
    for bad in ["", "abc", &TOKEN.to_uppercase(), &format!("{TOKEN}0")] {
        assert!(
            matches!(
                w.store
                    .register_push(&ben, phone, Some((bad, PushEnvironment::Production)))
                    .await,
                Err(StoreError::BadPushToken(_))
            ),
            "{bad:?}"
        );
    }
    assert!(PushEnvironment::parse("sandbox").is_err());
    w.store
        .register_push(&ben, phone, Some((OTHER, PushEnvironment::Development)))
        .await
        .unwrap();
    // Registering again replaces it.
    w.store
        .register_push(&ben, phone, Some((TOKEN, PushEnvironment::Production)))
        .await
        .unwrap();
    w.store
        .register_push(&ben, tablet, Some((OTHER, PushEnvironment::Production)))
        .await
        .unwrap();

    // A mention alerts, and queues a push job: the phone and the tablet, not the laptop, which
    // has no token.
    let first = mention(&w, room.id, &ben).await;
    assert_eq!(push_jobs(&w, first).await, 1);
    assert_eq!(
        targets(&w, first).await,
        Some(vec![(phone, TOKEN.to_owned()), (tablet, OTHER.to_owned())])
    );
    let found = w
        .store
        .push_targets(w.ctx.org(), first)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.holder, ben.actor());
    assert_eq!(found.devices[0].environment, PushEnvironment::Production);

    // Ben mutes the tablet: only the phone.
    let muted = |devices: &[DeviceId]| json!({ "muted_devices": devices.iter().map(ToString::to_string).collect::<Vec<_>>() });
    w.store
        .annotate(
            &ben,
            w.root,
            &builtin::notification_settings(),
            "",
            &muted(&[tablet]),
        )
        .await
        .unwrap();
    assert_eq!(
        targets(&w, first).await,
        Some(vec![(phone, TOKEN.to_owned())])
    );
    w.store
        .annotate(
            &ben,
            w.root,
            &builtin::notification_settings(),
            "",
            &json!({}),
        )
        .await
        .unwrap();

    // Read, it sends nothing.
    let kind = builtin::notification();
    let second = mention(&w, room.id, &ben).await;
    let fetched = w.store.notification(&ben, second).await.unwrap();
    let mut read: Value = fetched.annotation.value.clone();
    read["read"] = json!(true);
    w.store
        .annotate(
            &ben,
            fetched.annotation.object,
            &kind,
            &fetched.annotation.key,
            &read,
        )
        .await
        .unwrap();
    assert_eq!(targets(&w, second).await, None);

    // Quiet hours: recorded without alerting, so no push job is queued.
    let tokyo = jiff::tz::TimeZone::get("Asia/Tokyo").unwrap();
    let now = jiff::Timestamp::now().to_zoned(tokyo).time();
    let hhmm = |t: jiff::civil::Time| format!("{:02}:{:02}", t.hour(), t.minute());
    // Wrapping: within an hour of midnight in Tokyo, the quiet hours run across it.
    let from = now.wrapping_sub(jiff::SignedDuration::from_hours(1));
    let to = now.wrapping_add(jiff::SignedDuration::from_hours(1));
    w.store
        .annotate(
            &ben,
            w.root,
            &builtin::notification_settings(),
            "",
            &json!({ "quiet_from": hhmm(from), "quiet_to": hhmm(to), "time_zone": "Asia/Tokyo" }),
        )
        .await
        .unwrap();
    let quiet = mention(&w, room.id, &ben).await;
    assert_eq!(push_jobs(&w, quiet).await, 0);
    assert_eq!(targets(&w, quiet).await, None);
    w.store
        .annotate(
            &ben,
            w.root,
            &builtin::notification_settings(),
            "",
            &json!({}),
        )
        .await
        .unwrap();

    // The org turns mobile push off: nobody's phone. Only an Owner or Admin may.
    assert!(w.store.mobile_push(&w.ctx).await.unwrap());
    assert!(w.store.set_mobile_push(&ben, false).await.is_err());
    w.store.set_mobile_push(&w.ctx, false).await.unwrap();
    assert!(!w.store.mobile_push(&ben).await.unwrap());
    let off = mention(&w, room.id, &ben).await;
    assert_eq!(targets(&w, off).await, Some(Vec::new()));
    w.store.set_mobile_push(&w.ctx, true).await.unwrap();
    assert_eq!(targets(&w, off).await.unwrap().len(), 2);

    // Apple says the phone's token is gone: it is forgotten, unless it changed meanwhile.
    w.store
        .forget_push_token(w.ctx.org(), tablet, TOKEN)
        .await
        .unwrap();
    assert_eq!(targets(&w, off).await.unwrap().len(), 2);
    w.store
        .forget_push_token(w.ctx.org(), phone, TOKEN)
        .await
        .unwrap();
    assert_eq!(
        targets(&w, off).await,
        Some(vec![(tablet, OTHER.to_owned())])
    );

    // The tablet is revoked, and its token goes with it; an empty registration forgets one.
    w.store
        .register_push(&ben, phone, Some((TOKEN, PushEnvironment::Production)))
        .await
        .unwrap();
    w.store.revoke_device(&w.ctx, tablet).await.unwrap();
    assert_eq!(
        targets(&w, off).await,
        Some(vec![(phone, TOKEN.to_owned())])
    );
    assert!(matches!(
        w.store
            .register_push(&ben, tablet, Some((OTHER, PushEnvironment::Production)))
            .await,
        Err(StoreError::DeviceNotFound(_))
    ));
    w.store.register_push(&ben, phone, None).await.unwrap();
    assert_eq!(targets(&w, off).await, Some(Vec::new()));
    let _ = laptop;
}

#[tokio::test]
async fn the_instance_keeps_one_relay_key() {
    let w = common::world().await;
    assert_eq!(w.store.push_identity().await.unwrap(), None);
    let first = w.store.keep_push_identity(b"first").await.unwrap();
    assert_eq!(first.sealed, b"first");
    assert!(!first.registered);
    // Another worker made one too, a moment later: the first is kept, and used.
    let second = w.store.keep_push_identity(b"second").await.unwrap();
    assert_eq!(second.sealed, b"first");
    w.store.set_push_registered(true).await.unwrap();
    assert!(w.store.push_identity().await.unwrap().unwrap().registered);
    w.store.set_push_registered(false).await.unwrap();
    assert!(!w.store.push_identity().await.unwrap().unwrap().registered);
    // An org's own transaction cannot see it.
    let pool = w.raw().await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
        .bind(w.ctx.org().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let seen: i64 = sqlx::query_scalar("SELECT count(*) FROM push_identity")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(seen, 0);
}
