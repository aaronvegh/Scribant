//! Phase 0 step 6: enrolment with single-use codes, the org's signing key, and revocation that
//! ends live sessions and refuses the next connection (spec 2.3, 5.2, 5.3, 10.3, decision 0011).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    reason = "integration tests"
)]

mod common;

use common::{Connection, Mode, World, key, objects, sync, until, world};
use scribant_model::{DeviceId, PrincipalId};
use scribant_proto::convert;
use scribant_proto::scribant_capnp::{admin, devices, session};
use scribant_store::Store;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::task::LocalSet;

async fn local<F: Future<Output = ()>>(f: F) {
    LocalSet::new().run_until(f).await;
}

fn refused(result: Result<impl Sized, capnp::Error>) {
    let Err(error) = result else {
        panic!("accepted");
    };
    assert!(error.to_string().contains("refused"), "{error}");
}

/// Ada enrols a device with her code from setup, and signs in with it.
async fn ada(w: &World) -> (Connection, session::Client, DeviceId) {
    let c = w.connect().await;
    let (device, user) = c
        .enrol(&w.ada_code.to_string(), &key(1), "Ada's Mac")
        .await
        .unwrap();
    assert_eq!(user, w.ada.actor());
    let session = c.sign_in_with(device, &key(1), None).await.unwrap();
    (c, session, device)
}

async fn devices_of(session: &session::Client) -> devices::Client {
    session
        .devices_request()
        .send()
        .promise
        .await
        .unwrap()
        .get()
        .unwrap()
        .get_devices()
        .unwrap()
}

async fn admin_of(session: &session::Client) -> admin::Client {
    session
        .admin_request()
        .send()
        .promise
        .await
        .unwrap()
        .get()
        .unwrap()
        .get_admin()
        .unwrap()
}

async fn list(devices: &devices::Client, user: Option<PrincipalId>) -> Vec<(DeviceId, String)> {
    let mut request = devices.list_request();
    if let Some(user) = user {
        request.get().set_user(user.as_uuid().as_bytes());
    }
    let response = request.send().promise.await.unwrap();
    response
        .get()
        .unwrap()
        .get_devices()
        .unwrap()
        .iter()
        .map(|d| {
            (
                DeviceId::from_uuid(convert::uuid(d.get_id().unwrap()).unwrap()),
                d.get_state().unwrap().to_string().unwrap(),
            )
        })
        .collect()
}

async fn revoke(devices: &devices::Client, device: DeviceId) -> Result<(), capnp::Error> {
    let mut request = devices.revoke_request();
    request.get().set_device(device.as_uuid().as_bytes());
    request.send().promise.await.map(|_| ())
}

async fn an_invitation_enrols_a_device(mode: Mode) {
    let w = world(mode).await;
    local(async {
        let (_c, ada_session, ada_device) = ada(&w).await;
        // Ada invites Cy, who enrols on a connection of their own with the code she passes on.
        let mut invite = admin_of(&ada_session).await.invite_request();
        invite.get().set_name("Cy");
        let invited = invite.send().promise.await.unwrap();
        let invited = invited.get().unwrap();
        let code = invited.get_code().unwrap().to_string().unwrap();
        let cy = PrincipalId::from_uuid(convert::uuid(invited.get_user().unwrap()).unwrap());
        assert!(invited.get_expires_at() > 0);

        let c = w.connect().await;
        // Codes are read as people type them.
        let (cy_device, user) = c
            .enrol(&code.to_lowercase().replace('-', " "), &key(3), "Cy's Mac")
            .await
            .unwrap();
        assert_eq!(user, cy);
        let cy_session = c.sign_in_with(cy_device, &key(3), None).await.unwrap();
        // Cy sees their own device; Ada sees everyone's.
        let cy_devices = devices_of(&cy_session).await;
        assert_eq!(
            list(&cy_devices, None).await,
            [(cy_device, "active".into())]
        );
        let ada_devices = devices_of(&ada_session).await;
        assert_eq!(list(&ada_devices, Some(cy)).await.len(), 1);
        assert_eq!(
            list(&ada_devices, None).await,
            [(ada_device, "active".into())]
        );
        // The code is spent.
        let again = w.connect().await;
        refused(again.enrol(&code, &key(4), "Another").await);
    })
    .await;
}

#[tokio::test]
async fn an_invitation_enrols_a_device_over_tls() {
    an_invitation_enrols_a_device(Mode::Tls).await;
}

#[tokio::test]
async fn an_invitation_enrols_a_device_behind_a_proxy() {
    an_invitation_enrols_a_device(Mode::Proxy).await;
}

#[tokio::test]
async fn enrolment_needs_a_good_code_and_proof_of_the_key() {
    let w = world(Mode::Tls).await;
    local(async {
        let code = w.ada_code.to_string();
        let c = w.connect().await;
        // Without a challenge there is nothing to sign.
        let mut request = c.gate.enrol_request();
        request.get().set_code(&code);
        refused(request.send().promise.await);
        // A signature by another key than the one sent.
        let nonce = c.challenge().await.unwrap();
        let message = scribant_proto::signin::enrol_message(c.org, &nonce, &c.exporter.unwrap());
        let wrong: p256::ecdsa::Signature = p256::ecdsa::signature::Signer::sign(&key(2), &message);
        let mut request = c.gate.enrol_request();
        {
            let mut p = request.get();
            p.set_code(&code);
            p.set_public_key(common::public(&key(1)).as_bytes());
            p.set_name("Ada's Mac");
            p.set_platform("macos");
            p.set_key_kind("hardware");
            p.set_signature(wrong.to_der().as_bytes());
        }
        refused(request.send().promise.await);
        // That was the second failure; a wrong code is the third, and the connection closes.
        refused(
            c.enrol("00000-00000-00000-00000", &key(1), "Ada's Mac")
                .await,
        );
        let mut closed = c.closed.clone();
        assert!(
            common::wait_closed(&mut closed).await,
            "the connection stayed open"
        );

        // The code was never spent, and still works.
        let c = w.connect().await;
        let (device, _) = c.enrol(&code, &key(1), "Ada's Mac").await.unwrap();
        let ada_session = c.sign_in_with(device, &key(1), None).await.unwrap();
        // Ben's key is enrolled already, so it cannot enrol again.
        let mut invite = admin_of(&ada_session).await.invite_request();
        invite.get().set_name("Di");
        let di_code = invite.send().promise.await.unwrap();
        let di_code = di_code
            .get()
            .unwrap()
            .get_code()
            .unwrap()
            .to_string()
            .unwrap();
        let c = w.connect().await;
        refused(c.enrol(&di_code, &w.ben_key, "Di's Mac").await);
    })
    .await;
}

#[tokio::test]
async fn members_manage_only_their_own_devices() {
    let w = world(Mode::Proxy).await;
    local(async {
        let (_a, _ada_session, ada_device) = ada(&w).await;
        let c = w.connect().await;
        let ben = c.sign_in(&w).await;
        let ben_devices = devices_of(&ben).await;
        assert_eq!(
            list(&ben_devices, None).await,
            [(w.ben_device, "active".into())]
        );
        let mut others = ben_devices.list_request();
        others.get().set_user(w.ada.actor().as_uuid().as_bytes());
        assert!(others.send().promise.await.is_err());
        assert!(revoke(&ben_devices, ada_device).await.is_err());
        // Ben is no admin.
        let mut invite = admin_of(&ben).await.invite_request();
        invite.get().set_name("Eve");
        assert!(invite.send().promise.await.is_err());
        let mut issue = admin_of(&ben).await.issue_code_request();
        issue.get().set_user(w.ben.actor().as_uuid().as_bytes());
        assert!(issue.send().promise.await.is_err());
    })
    .await;
}

/// The step's test: a revoked device's live session ends at once, with `deviceRevoked`, and
/// its next connection is refused.
async fn a_revoked_device_is_refused(mode: Mode) {
    let w = world(mode).await;
    local(async {
        let (_a, ada_session, _) = ada(&w).await;
        let mut c = w.connect().await;
        let ben = c.sign_in(&w).await;
        let (_handle, log) = sync(&ben, 0, w.space).await;
        until(&log, "caught up", |l| l.caught_up.is_some()).await;

        revoke(&devices_of(&ada_session).await, w.ben_device)
            .await
            .unwrap();
        until(&log, "deviceRevoked", |l| l.revoked).await;
        assert!(
            common::wait_closed(&mut c.closed).await,
            "the revoked session stayed open"
        );
        assert!(ben.objects_request().send().promise.await.is_err());

        // The next connection is refused.
        let again = w.connect().await;
        refused(again.sign_in_with(w.ben_device, &w.ben_key, None).await);
        // Ada's session goes on.
        let mut get = objects(&ada_session).await.get_request();
        get.get().set_id(w.space.as_uuid().as_bytes());
        assert!(get.send().promise.await.is_ok());
    })
    .await;
}

#[tokio::test]
async fn a_revoked_device_is_refused_over_tls() {
    a_revoked_device_is_refused(Mode::Tls).await;
}

#[tokio::test]
async fn a_revoked_device_is_refused_behind_a_proxy() {
    a_revoked_device_is_refused(Mode::Proxy).await;
}

#[tokio::test]
async fn a_device_that_revokes_itself_is_signed_out() {
    let w = world(Mode::Proxy).await;
    local(async {
        let mut c = w.connect().await;
        let ben = c.sign_in(&w).await;
        // Without a subscription, the connection simply closes.
        revoke(&devices_of(&ben).await, w.ben_device).await.unwrap();
        assert!(common::wait_closed(&mut c.closed).await);
        refused(
            w.connect()
                .await
                .sign_in_with(w.ben_device, &w.ben_key, None)
                .await,
        );
    })
    .await;
}

#[tokio::test]
async fn disabling_a_user_ends_their_sessions_on_every_server() {
    let w = world(Mode::Proxy).await;
    local(async {
        let mut c = w.connect().await;
        let ben = c.sign_in(&w).await;
        let (_handle, log) = sync(&ben, 0, w.space).await;
        until(&log, "caught up", |l| l.caught_up.is_some()).await;
        // Another server, or an admin anywhere, disables Ben: this server hears of it through
        // the database.
        let elsewhere: &Store = &w.store;
        elsewhere
            .set_user_active(&w.ada, w.ben.actor(), false)
            .await
            .unwrap();
        until(&log, "deviceRevoked", |l| l.revoked).await;
        assert!(common::wait_closed(&mut c.closed).await);
    })
    .await;
}

#[tokio::test]
async fn the_well_known_document_names_the_org_key() {
    let w = world(Mode::Proxy).await;
    let fetch = async |host: &str| {
        let mut tcp = tokio::net::TcpStream::connect(w.addr()).await.unwrap();
        tcp.write_all(
            format!(
                "GET /.well-known/coldline HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
            )
            .as_bytes(),
        )
        .await
        .unwrap();
        let mut response = String::new();
        tcp.read_to_string(&mut response).await.unwrap();
        response
    };
    let response = fetch(&w.host.to_uppercase()).await;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    let (_, body) = response.split_once("\r\n\r\n").unwrap();
    let doc: serde_json::Value = serde_json::from_str(body).unwrap();
    assert_eq!(doc["name"], "Acme");
    assert_eq!(doc["org_id"], w.ada.org().to_string());
    assert_eq!(doc["websocket_url"], format!("wss://{}/rpc", w.host));
    assert_eq!(doc["files_url"], format!("https://{}/files", w.host));
    assert_eq!(doc["signing_key_fingerprint"], w.org_key.fingerprint_hex());
    assert!(fetch("nowhere.example").await.starts_with("HTTP/1.1 404"));
}
