//! Notification settings as the app shows them (spec 8.6, decision 0078): live queries of the
//! user's settings and of a container's level, which follow changes made on another of their
//! devices. Muting is per device. Two of Bob's devices against a real server and a real
//! PostgreSQL in Docker.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use common::client::{Device, enrol, eventually, live, settled};
use common::world;
use scribant_client_core::live::{LiveQuery, LiveResult};
use scribant_client_core::view::{Change, NotificationLevelView, NotificationSettingsView};
use scribant_model::PrincipalId;

fn level(level: Option<&str>, inherited: &str) -> LiveResult {
    LiveResult::NotificationLevel(NotificationLevelView {
        level: level.map(str::to_owned),
        inherited: inherited.to_owned(),
    })
}

/// The latest result a watch on `device` has been sent.
fn latest(device: &Device, watch: &str) -> Option<LiveResult> {
    device
        .changes
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find_map(|c| match c {
            Change::Live {
                watch: w, result, ..
            } if w == watch => Some(result.clone()),
            _ => None,
        })
}

#[tokio::test]
async fn settings_and_levels_follow_changes_from_another_device() {
    let w = world().await;
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob_id: PrincipalId = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user;
    let mac_device = Device::new(&w);
    let mac_client = mac_device.start();
    let mac = enrol(&w, &mac_client, w.server.addr(), &bob_code, bob_id).await;
    let phone_code = scribant_server::secrets::new_code().unwrap();
    w.store
        .issue_enrolment_code(&w.ada, bob_id, &phone_code.hash())
        .await
        .unwrap();
    let phone_device = Device::new(&w);
    let phone_client = phone_device.start();
    let phone = enrol(&w, &phone_client, w.server.addr(), &phone_code, bob_id).await;
    live(&mac).await;
    live(&phone).await;
    let home = eventually("the org's home on both", || async {
        let on_mac = mac.directory().await.unwrap()?.home?;
        phone.directory().await.unwrap()?.home?;
        Some(on_mac.channel)
    })
    .await;
    let root = w.root.to_string();

    // The Mac's Settings window and a channel's details watch; nothing is set yet.
    let settings = mac.watch(LiveQuery::NotificationSettings).await.unwrap();
    assert_eq!(
        settings.result,
        LiveResult::NotificationSettings(NotificationSettingsView::default())
    );
    let default_level = mac
        .watch(LiveQuery::NotificationLevel {
            container: root.clone(),
        })
        .await
        .unwrap();
    assert_eq!(
        default_level.result,
        level(None, "mentions"),
        "mentions where none is set"
    );
    let home_level = mac
        .watch(LiveQuery::NotificationLevel {
            container: home.clone(),
        })
        .await
        .unwrap();
    assert_eq!(home_level.result, level(None, "mentions"));
    assert!(
        mac.watch(LiveQuery::NotificationLevel {
            container: "not an id".into()
        })
        .await
        .is_err()
    );

    // On his phone, Bob sets quiet hours, mutes the phone, makes everything his default and
    // quiets #home.
    phone
        .set_notification_settings(NotificationSettingsView {
            quiet_from: Some("22:00".into()),
            quiet_to: Some("07:30".into()),
            time_zone: Some("Europe/Oslo".into()),
            this_device_muted: true,
        })
        .await
        .unwrap();
    phone
        .set_notification_level(&root, Some("everything"))
        .await
        .unwrap();
    phone
        .set_notification_level(&home, Some("nothing"))
        .await
        .unwrap();
    settled(&phone).await;

    // The Mac's watches follow, and the Mac is not muted: muting is the phone's own.
    eventually("the quiet hours on the Mac", || async {
        (latest(&mac_device, &settings.id)
            == Some(LiveResult::NotificationSettings(NotificationSettingsView {
                quiet_from: Some("22:00".into()),
                quiet_to: Some("07:30".into()),
                time_zone: Some("Europe/Oslo".into()),
                this_device_muted: false,
            })))
        .then_some(())
    })
    .await;
    eventually("the levels on the Mac", || async {
        (latest(&mac_device, &default_level.id) == Some(level(Some("everything"), "mentions"))
            && latest(&mac_device, &home_level.id) == Some(level(Some("nothing"), "everything")))
        .then_some(())
    })
    .await;
    assert!(
        phone
            .notification_settings()
            .await
            .unwrap()
            .this_device_muted
    );

    // The Mac mutes itself too, keeping the phone's mute; #home follows the default again.
    mac.set_notification_settings(NotificationSettingsView {
        this_device_muted: true,
        ..mac.notification_settings().await.unwrap()
    })
    .await
    .unwrap();
    mac.set_notification_level(&home, None).await.unwrap();
    settled(&mac).await;
    eventually("the Mac muted, and #home following", || async {
        let muted = matches!(latest(&mac_device, &settings.id),
            Some(LiveResult::NotificationSettings(s)) if s.this_device_muted && s.quiet_from.as_deref() == Some("22:00"));
        // #home now follows the org's level, which the phone set.
        let follows = latest(&mac_device, &home_level.id) == Some(level(None, "everything"));
        (muted && follows).then_some(())
    })
    .await;
    eventually("the phone still muted, with #home following", || async {
        let phone_settings = phone.notification_settings().await.unwrap();
        let level = phone.notification_level(&home).await.unwrap();
        (phone_settings.this_device_muted && level.is_none()).then_some(())
    })
    .await;
}
