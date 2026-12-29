//! Phase 0 step 6, from the client's side: discover an org, confirm its key, enrol with an
//! invitation's code, sign in with the pinned key, and be refused once revoked (spec 5.2, 5.3,
//! decision 0011). On a Mac the device key is in the Secure Enclave; elsewhere it is a
//! software key.
//!
//! The server runs in-process against a real PostgreSQL in Docker (see `common`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    reason = "integration tests"
)]

mod common;

use common::world;
use scribant_client_core::keys::DeviceKey;
use scribant_client_core::{ClientError, Connection, SoftwareKey, discover};
use scribant_model::{KeyKind, Platform};
use tokio::task::LocalSet;

/// The device key this platform enrols with: the Secure Enclave on a Mac.
fn device_key() -> Box<dyn DeviceKey> {
    #[cfg(target_os = "macos")]
    {
        use scribant_client_core::keys::enclave::{EnclaveKey, EnclaveOptions};
        // A test binary is unsigned, so the key is not stored (decision 0005); the app stores
        // its key (step 7).
        Box::new(
            EnclaveKey::create(&EnclaveOptions {
                label: "scribant.test".into(),
                access_group: None,
                permanent: false,
            })
            .unwrap(),
        )
    }
    #[cfg(not(target_os = "macos"))]
    {
        Box::new(SoftwareKey::generate().unwrap())
    }
}

#[tokio::test]
async fn a_device_enrols_signs_in_and_is_refused_once_revoked() {
    let w = world().await;
    LocalSet::new()
        .run_until(async {
            // The user sees the org's name and key fingerprint before enrolling (spec 5.3).
            let info = discover(&w.endpoint).await.unwrap();
            assert_eq!(info.name, "Acme");
            assert_eq!(info.org_id, w.ada.org());
            assert_eq!(info.fingerprint_for_people().split(' ').count(), 16);

            let key = device_key();
            let expected_kind = if cfg!(target_os = "macos") {
                KeyKind::Hardware
            } else {
                KeyKind::Software
            };
            assert_eq!(key.kind(), expected_kind);
            let c = Connection::open(&w.endpoint).await.unwrap();
            let enrolled = c
                .enrol(
                    &info.signing_key_fingerprint,
                    &w.ada_code,
                    key.as_ref(),
                    "Ada's Mac",
                    Platform::MacOs,
                )
                .await
                .unwrap();
            assert_eq!((enrolled.org, enrolled.user), (w.ada.org(), w.ada.actor()));
            assert_eq!(
                enrolled.org_key.fingerprint_hex(),
                info.signing_key_fingerprint
            );
            let devices = w.store.devices(&w.ada, w.ada.actor()).await.unwrap();
            assert_eq!(devices.len(), 1);
            assert_eq!(devices[0].key_kind, expected_kind);

            // Every later connection signs in against the pinned key.
            let c = Connection::open(&w.endpoint).await.unwrap();
            let session = c
                .sign_in(&enrolled.org_key, enrolled.device, key.as_ref())
                .await
                .unwrap();
            assert!(session.objects_request().send().promise.await.is_ok());

            // A server holding some other key is not the org's.
            let impostor = SoftwareKey::generate().unwrap();
            let c = Connection::open(&w.endpoint).await.unwrap();
            assert!(matches!(
                c.sign_in(impostor.public_key(), enrolled.device, key.as_ref())
                    .await,
                Err(ClientError::OrgKeyMismatch)
            ));

            // Revoked, the device is refused on its next connection.
            w.store
                .revoke_device(&w.ada, enrolled.device)
                .await
                .unwrap();
            let c = Connection::open(&w.endpoint).await.unwrap();
            assert!(matches!(
                c.sign_in(&enrolled.org_key, enrolled.device, key.as_ref())
                    .await,
                Err(ClientError::Refused(_))
            ));
        })
        .await;
}

#[tokio::test]
async fn a_fingerprint_that_does_not_match_stops_enrolment_before_the_code_is_sent() {
    let w = world().await;
    LocalSet::new()
        .run_until(async {
            let key = SoftwareKey::generate().unwrap();
            let c = Connection::open(&w.endpoint).await.unwrap();
            let wrong = "0".repeat(64);
            assert!(matches!(
                c.enrol(&wrong, &w.ada_code, &key, "Ada's Mac", Platform::Linux)
                    .await,
                Err(ClientError::OrgKeyMismatch)
            ));
            // The code was never sent, so it still works.
            let info = discover(&w.endpoint).await.unwrap();
            let c = Connection::open(&w.endpoint).await.unwrap();
            c.enrol(
                &info.signing_key_fingerprint,
                &w.ada_code,
                &key,
                "Ada's Mac",
                Platform::Linux,
            )
            .await
            .unwrap();
        })
        .await;
}

#[tokio::test]
async fn an_untrusted_certificate_or_unknown_org_is_refused() {
    let w = world().await;
    let mut untrusted = w.endpoint.clone();
    untrusted.extra_roots.clear();
    assert!(matches!(
        discover(&untrusted).await,
        Err(ClientError::Tls(_))
    ));
    LocalSet::new()
        .run_until(async {
            assert!(matches!(
                Connection::open(&untrusted).await,
                Err(ClientError::Tls(_))
            ));
        })
        .await;
}
