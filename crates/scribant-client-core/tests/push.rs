//! Phase 3 step 8 (spec 5.10, 8.6, decision 0144): a mention from one client becomes a push
//! request, signed by the server, at a stand-in for the push relay, for the other person's
//! phone, naming the phone's device and the notification and nothing more. No push is sent
//! while the person is using a device, to a phone they have muted, or once the org turns mobile
//! push off; a phone whose token Apple says is gone is not sent to again.
//!
//! Clients run as the app runs them, against a real server and a real PostgreSQL in Docker.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::large_futures,
    reason = "integration tests"
)]

mod common;

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::client::{Device, enrol, eventually, live, settled};
use common::world_with;
use scribant_client_core::push::{self, PushAccounts as _};
use scribant_client_core::view::NotificationSettingsView;
use scribant_model::PrincipalId;
use scribant_push::wire::{self, Headers, Push};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::TcpListener;

const TOKEN: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";

fn mentioning(who: PrincipalId, words: &str) -> Value {
    json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [
        { "type": "mention", "attrs": { "kind": "user", "id": who.to_string(), "label": "Bob" } },
        { "type": "text", "text": format!(" {words}") }
    ] }] })
}

/// What the stand-in relay was sent.
#[derive(Default)]
struct Seen {
    /// Instances that registered, by their encoded key.
    registered: Vec<String>,
    /// Each push, with the instance that signed it.
    pushes: Vec<(String, Push)>,
    /// How to answer the next push: 200, or 410 for a token Apple says is gone.
    answer: u16,
}

/// A stand-in for the push relay, on plain HTTP: it checks each request's signature as the
/// relay does, and records it.
async fn stand_in_relay() -> (String, Arc<Mutex<Seen>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Seen {
        answer: 200,
        ..Seen::default()
    }));
    let shared = Arc::clone(&seen);
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let seen = Arc::clone(&shared);
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut read = BufReader::new(read);
                loop {
                    let mut line = String::new();
                    if read.read_line(&mut line).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let path = line
                        .split_whitespace()
                        .nth(1)
                        .unwrap_or_default()
                        .to_owned();
                    let mut headers = Vec::new();
                    loop {
                        let mut header = String::new();
                        read.read_line(&mut header).await.unwrap();
                        let header = header.trim_end().to_owned();
                        if header.is_empty() {
                            break;
                        }
                        if let Some((name, value)) = header.split_once(':') {
                            headers
                                .push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
                        }
                    }
                    let header = |name: &str| {
                        headers
                            .iter()
                            .find(|(n, _)| n == name)
                            .map(|(_, v)| v.clone())
                    };
                    let length: usize = header("content-length").unwrap().parse().unwrap();
                    let mut body = vec![0; length];
                    read.read_exact(&mut body).await.unwrap();
                    let (instance, date, signature) = (
                        header(wire::INSTANCE_HEADER),
                        header(wire::DATE_HEADER),
                        header(wire::SIGNATURE_HEADER),
                    );
                    let now = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap()
                        .as_secs();
                    let signed = wire::verify(
                        &path,
                        Headers {
                            instance: instance.as_deref(),
                            date: date.as_deref(),
                            signature: signature.as_deref(),
                        },
                        &body,
                        now,
                    )
                    .expect("a request the relay would take");
                    let status = {
                        let mut seen = seen.lock().unwrap();
                        let from = signed.instance.encode();
                        if path == wire::REGISTER_PATH {
                            seen.registered.push(from);
                            200
                        } else {
                            assert!(
                                seen.registered.contains(&from),
                                "a push from an instance that never registered"
                            );
                            let push: Push =
                                wire::read_body(&body).expect("a push the relay takes");
                            seen.pushes.push((from, push));
                            seen.answer
                        }
                    };
                    let reason = if status == 200 { "OK" } else { "Gone" };
                    write
                        .write_all(
                            format!("HTTP/1.1 {status} {reason}\r\ncontent-length: 0\r\n\r\n")
                                .as_bytes(),
                        )
                        .await
                        .unwrap();
                }
            });
        }
    });
    (address, seen)
}

fn pushes(seen: &Mutex<Seen>) -> usize {
    seen.lock().unwrap().pushes.len()
}

#[tokio::test]
async fn a_mention_reaches_the_relay_for_the_phone_of_someone_away_and_nothing_more() {
    let (relay, seen) = stand_in_relay().await;
    let w = world_with(|config| config.push.relay = relay).await;
    let ada_id = w.ada.actor();
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob_id: PrincipalId = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user;

    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let ada = enrol(&w, &ada_client, w.server.addr(), &w.ada_code, ada_id).await;
    let phone_device = Device::new(&w);
    let phone_client = phone_device.start();
    let phone = enrol(&w, &phone_client, w.server.addr(), &bob_code, bob_id).await;
    live(&ada).await;
    let bob = live(&phone).await;
    let home = eventually("#home on both", || async {
        let on_ada = ada.directory().await.unwrap()?.home?;
        phone.directory().await.unwrap()?.home?;
        Some(on_ada.channel)
    })
    .await;

    // Only a token Apple would give is taken.
    assert!(phone.register_push("not hex", "production").await.is_err());
    assert!(phone.register_push(TOKEN, "sandbox").await.is_err());
    phone.register_push(TOKEN, "development").await.unwrap();

    // Bob is using his phone: a mention reaches it by sync, and no push is sent.
    ada.post_message(&home, mentioning(bob_id, "are you there?"), &[], false)
        .await
        .unwrap();
    settled(&ada).await;
    eventually("the mention on Bob's phone", || async {
        (!phone.notifications().await.unwrap().is_empty()).then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(pushes(&seen), 0, "a push to someone using a device");

    // The phone goes into Bob's pocket. Ada mentions him again: the stand-in relay is sent a
    // push for the phone, by an instance that registered first, naming the phone's device and
    // the notification, and nothing more.
    phone.set_active(false).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    ada.post_message(
        &home,
        mentioning(bob_id, "can you look at the build?"),
        &[],
        false,
    )
    .await
    .unwrap();
    settled(&ada).await;
    eventually("a push at the relay", || async {
        (pushes(&seen) == 1).then_some(())
    })
    .await;
    let notification = {
        let seen = seen.lock().unwrap();
        assert_eq!(seen.registered.len(), 1, "{:?}", seen.registered);
        let (from, push) = &seen.pushes[0];
        assert_eq!(from, &seen.registered[0]);
        assert_eq!(push.token.as_str(), TOKEN);
        assert_eq!(push.environment, wire::Environment::Development);
        assert_eq!(push.account.to_string(), bob.device);
        push.notification.to_string()
    };
    // It is the second mention's notification, which the phone can fetch.
    let listed = eventually("the second mention on Bob's phone", || async {
        let listed = phone.notifications().await.unwrap();
        (listed.len() == 2).then_some(listed)
    })
    .await;
    assert!(listed.iter().any(|n| n.id == notification), "{listed:?}");

    // The phone's extension, woken by it, signs in from what the app kept for it alone, and
    // fetches what to show: who mentioned Bob, where, and how many he has unread.
    let kept = phone_device
        .push
        .get(
            bob.device
                .parse()
                .map(scribant_model::DeviceId::from_uuid)
                .unwrap(),
        )
        .unwrap()
        .expect("the account kept for the extension");
    assert_eq!(kept.account, bob.id);
    assert_eq!(
        push::org_name(phone_device.push.as_ref(), &bob.device)
            .unwrap()
            .as_deref(),
        Some("Acme")
    );
    let extension = tokio::task::LocalSet::new();
    let pushed = extension
        .run_until(push::fetch_pushed(
            phone_device.push.as_ref(),
            phone_device.vault.as_ref(),
            &bob.device,
            &notification,
        ))
        .await
        .unwrap();
    assert_eq!(pushed.account, bob.id);
    assert_eq!(pushed.org_name, "Acme");
    assert_eq!(pushed.notification, notification);
    assert_eq!(pushed.trigger, "mention");
    assert_eq!(pushed.actor_name.as_deref(), Some("Ada"));
    // About the message, as the notification the phone lists is.
    let listed_object = &listed.iter().find(|n| n.id == notification).unwrap().object;
    assert_eq!(&pushed.object, listed_object);
    // The message has no name: the alert says where it is by its channel's (decision 0048).
    assert_eq!(pushed.object_name, None);
    assert_eq!(pushed.place_name.as_deref(), Some("home"));
    assert!(!pushed.in_direct);
    assert_eq!(pushed.unread, 2);
    // The device that holds the message finds the same, from what it holds, as the Mac
    // words its own alerts (decision 0048). An object it does not hold has no name or place.
    assert_eq!(
        phone.notification_about(listed_object).await.unwrap(),
        push::About {
            name: None,
            place: push::Place::Named("home".into()),
        }
    );
    assert_eq!(
        phone
            .notification_about(&uuid::Uuid::now_v7().to_string())
            .await
            .unwrap(),
        push::About {
            name: None,
            place: push::Place::Nameless,
        }
    );
    // A device the phone has no account for, or a notification that is not Bob's, is not
    // fetched.
    let nobody = uuid::Uuid::nil().to_string();
    for (device, id) in [(&nobody, &notification), (&bob.device, &nobody)] {
        let fetched = extension
            .run_until(push::fetch_pushed(
                phone_device.push.as_ref(),
                phone_device.vault.as_ref(),
                device,
                id,
            ))
            .await;
        assert!(fetched.is_err(), "{device} {id}");
    }

    // Bob mutes his phone: a mention alerts nowhere on it, so no push is sent.
    phone
        .set_notification_settings(NotificationSettingsView {
            this_device_muted: true,
            ..NotificationSettingsView::default()
        })
        .await
        .unwrap();
    settled(&phone).await;
    ada.post_message(&home, mentioning(bob_id, "lunch?"), &[], false)
        .await
        .unwrap();
    settled(&ada).await;
    eventually("the third mention on Bob's phone", || async {
        (phone.notifications().await.unwrap().len() == 3).then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(pushes(&seen), 1, "a push to a muted phone");
    phone
        .set_notification_settings(NotificationSettingsView::default())
        .await
        .unwrap();
    settled(&phone).await;

    // The org turns mobile push off: nothing is sent.
    ada.set_mobile_push(false).await.unwrap();
    assert!(!ada.mobile_push().await.unwrap());
    ada.post_message(&home, mentioning(bob_id, "standup?"), &[], false)
        .await
        .unwrap();
    settled(&ada).await;
    eventually("the fourth mention on Bob's phone", || async {
        (phone.notifications().await.unwrap().len() == 4).then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(pushes(&seen), 1, "a push while the org has them off");
    ada.set_mobile_push(true).await.unwrap();
    // Bob may not turn it back on or off: it is a policy.
    assert!(phone.set_mobile_push(false).await.is_err());

    // Apple says the phone's token is gone: it is forgotten, and the next mention sends
    // nothing.
    seen.lock().unwrap().answer = 410;
    ada.post_message(&home, mentioning(bob_id, "one more"), &[], false)
        .await
        .unwrap();
    settled(&ada).await;
    eventually("a push the relay says is gone", || async {
        (pushes(&seen) == 2).then_some(())
    })
    .await;
    seen.lock().unwrap().answer = 200;
    ada.post_message(&home, mentioning(bob_id, "and another"), &[], false)
        .await
        .unwrap();
    settled(&ada).await;
    eventually("the sixth mention on Bob's phone", || async {
        (phone.notifications().await.unwrap().len() == 6).then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(pushes(&seen), 2, "a push to a token Apple said is gone");
    // The instance registered once for all of it.
    assert_eq!(seen.lock().unwrap().registered.len(), 1);

    // The account goes from the phone, and what the extension signed in with goes with it.
    phone_client.remove(&bob.id).await.unwrap();
    assert_eq!(
        push::org_name(phone_device.push.as_ref(), &bob.device).unwrap(),
        None
    );
}
