//! Phase 3 step 4, end to end: a person adds a second device from the one they have, with no
//! Owner or Admin (spec 5.3, 10.3, decision 0136). Their device offers a code; the code, the
//! org's address and its fingerprint travel as one link, shown as a QR code and scanned; the
//! new device reads the link and enrols as theirs. The code works once, for ten minutes (the
//! store's tests move the clock past it), and only ever enrols a device for its own user.
//!
//! The server runs in-process against a real PostgreSQL in Docker (see `common`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    reason = "integration tests"
)]

mod common;

use common::client::{Device, enrol, live};
use common::world;
use scribant_client_core::devices::read_link;
use scribant_client_core::{ClientError, EnrolRequest};
use scribant_model::{EnrolmentLink, PrincipalId};
use time::OffsetDateTime;

#[tokio::test]
async fn a_person_adds_a_device_from_the_one_they_have() {
    let w = world().await;
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob: PrincipalId = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user;
    let laptop = Device::new(&w);
    let laptop_client = laptop.start();
    let on_laptop = enrol(&w, &laptop_client, w.server.addr(), &bob_code, bob).await;
    live(&on_laptop).await;

    // Bob is a member, not an admin: his laptop offers the code itself.
    let offered = on_laptop.offer_device().await.unwrap();
    let minutes = (offered.expires_at - OffsetDateTime::now_utc()).whole_minutes();
    assert!(
        (9..=10).contains(&minutes),
        "the code lasts {minutes} minutes"
    );

    // What the laptop shows as a QR code, and the phone's camera reads.
    let shown = on_laptop
        .enrolment_link(&offered.code)
        .await
        .unwrap()
        .to_string();
    assert!(shown.starts_with("scribant://enrol?address="), "{shown}");
    let scanned = EnrolmentLink::parse(&shown).unwrap();

    let phone = Device::new(&w);
    let phone_client = phone.start();
    let request = |link: &EnrolmentLink| EnrolRequest {
        address: link.address().to_owned(),
        fingerprint: link.fingerprint_hex(),
        code: link.code().to_string(),
        device_name: "Bob's iPhone".into(),
        extra_roots: w.endpoint.extra_roots.clone(),
        connect_to: Some(w.server.addr()),
    };
    let view = phone_client.enrol(request(&scanned)).await.unwrap();
    // The phone is Bob's, whoever's hands it is in when it scans.
    assert_eq!(view.user, bob.to_string());
    assert_eq!(view.org_name, "Acme");
    let on_phone = phone_client.account(&view.id).unwrap();
    live(&on_phone).await;
    let devices = on_phone.devices(None).await.unwrap();
    assert_eq!(devices.len(), 2);
    assert!(devices.iter().all(|d| d.user == bob.to_string()));

    // Once only.
    let third = Device::new(&w);
    assert!(matches!(
        third.start().enrol(request(&scanned)).await,
        Err(ClientError::Refused(_))
    ));

    // A code the laptop offered goes with the laptop: revoked from the phone, the laptop's next
    // code never works.
    let next = on_laptop.offer_device().await.unwrap();
    let laptop_id = devices
        .iter()
        .find(|d| d.name != "Bob's iPhone")
        .unwrap()
        .id
        .clone();
    on_phone.revoke_device(&laptop_id).await.unwrap();
    let mut late = request(&scanned);
    late.code = next.code;
    let fourth = Device::new(&w);
    assert!(matches!(
        fourth.start().enrol(late).await,
        Err(ClientError::Refused(_))
    ));
}

/// What a camera sees of `modules`: each module eight pixels square, inside a quiet zone of four.
fn picture(modules: &[Vec<bool>]) -> String {
    const SCALE: usize = 8;
    let side = (modules.len() + 8) * SCALE;
    let dark = |x: usize, y: usize| {
        let (mx, my) = (x / SCALE, y / SCALE);
        (4..modules.len() + 4).contains(&mx)
            && (4..modules.len() + 4).contains(&my)
            && modules[my - 4][mx - 4]
    };
    let mut image =
        rqrr::PreparedImage::prepare_from_greyscale(
            side,
            side,
            |x, y| if dark(x, y) { 0 } else { 255 },
        );
    let grids = image.detect_grids();
    assert_eq!(grids.len(), 1, "one code in the picture");
    grids[0].decode().unwrap().1
}

#[tokio::test]
async fn the_app_shows_a_code_the_next_device_scans() {
    let w = world().await;
    let code = scribant_server::secrets::new_code().unwrap();
    let cleo: PrincipalId = w
        .store
        .invite(&w.ada, "Cleo", &code.hash())
        .await
        .unwrap()
        .user;
    let mac = Device::new(&w);
    let mac_client = mac.start();
    let on_mac = enrol(&w, &mac_client, w.server.addr(), &code, cleo).await;
    live(&on_mac).await;

    // Settings, Devices on the Mac: this one, and no other yet.
    let before = on_mac.own_devices().await.unwrap();
    assert_eq!(before.len(), 1);
    assert!(before[0].current);

    // Add a device: the QR code the Mac draws holds the link, and its words are the code's.
    let offer = on_mac.offer_a_device().await.unwrap();
    let scanned = read_link(&picture(&offer.modules)).unwrap();
    assert_eq!(scanned.code, offer.code);
    assert_eq!(scanned.address, offer.address);
    assert_eq!(scanned.fingerprint, offer.fingerprint);

    let phone = Device::new(&w);
    let view = phone
        .start()
        .enrol(EnrolRequest {
            address: scanned.address,
            fingerprint: scanned.fingerprint,
            code: scanned.code,
            device_name: "Cleo's iPhone".into(),
            extra_roots: w.endpoint.extra_roots.clone(),
            connect_to: Some(w.server.addr()),
        })
        .await
        .unwrap();
    assert_eq!(view.user, cleo.to_string());

    // The Mac's list now has the phone after itself; signed out from the Mac, it goes.
    let after = on_mac.own_devices().await.unwrap();
    let names: Vec<_> = after.iter().map(|d| (d.name.as_str(), d.current)).collect();
    assert_eq!(names[1], ("Cleo's iPhone", false));
    assert!(after[0].current);
    on_mac.revoke_device(&after[1].id).await.unwrap();
    assert_eq!(on_mac.own_devices().await.unwrap().len(), 1);
}
