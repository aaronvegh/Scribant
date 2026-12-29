//! Mail domains over RPC (spec 6.8, 10.1), against a test DNS server: an Owner adds a domain
//! and is given its records; a check finds them missing; once they are served, a check finds
//! them right and the domain is verified. The DKIM key published is the one stored, and the
//! sealed key opens to a key that signs what the published key checks. A member may do none
//! of it. External addresses are given and taken away, and a domain in use stays.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::sync::Arc;

use base64::Engine as _;
use common::dns::{Zone, dns_server, publish_txt};
use common::{Connection, Mode, World, key, world_with};
use hickory_proto::rr::rdata::MX;
use hickory_proto::rr::{Name, RData, RecordType};
use scribant_model::DeviceId;
use scribant_proto::convert;
use scribant_proto::scribant_capnp::{admin, mail_domain, session};

fn unpublish(zone: &Zone, name: &str, record_type: RecordType) {
    zone.lock().unwrap().remove(&(name.to_owned(), record_type));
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

/// Ada enrols a device with her code from setup, and signs in with it.
async fn ada(w: &World) -> (Connection, session::Client, DeviceId) {
    let c = w.connect().await;
    let (device, _) = c
        .enrol(&w.ada_code.to_string(), &key(1), "Ada's Mac")
        .await
        .unwrap();
    let session = c.sign_in_with(device, &key(1), None).await.unwrap();
    (c, session, device)
}

/// A domain as the test reads it.
#[derive(Debug)]
struct Seen {
    name: String,
    checked: bool,
    verified: bool,
    /// kind, name, type, value, status, note.
    records: Vec<(String, String, String, String, String, String)>,
}

impl Seen {
    fn read(d: mail_domain::Reader<'_>) -> Self {
        let text = |t: capnp::text::Reader<'_>| convert::text(t).unwrap();
        Self {
            name: text(d.get_name().unwrap()),
            checked: d.get_checked_at() != 0,
            verified: d.get_verified_at() != 0,
            records: d
                .get_records()
                .unwrap()
                .iter()
                .map(|r| {
                    (
                        text(r.get_kind().unwrap()),
                        text(r.get_name().unwrap()),
                        text(r.get_record_type().unwrap()),
                        text(r.get_value().unwrap()),
                        text(r.get_status().unwrap()),
                        text(r.get_note().unwrap()),
                    )
                })
                .collect(),
        }
    }

    fn statuses(&self) -> Vec<&str> {
        self.records.iter().map(|r| r.4.as_str()).collect()
    }

    fn record(&self, kind: &str) -> (&str, &str) {
        let r = self.records.iter().find(|r| r.0 == kind).unwrap();
        (r.1.as_str(), r.3.as_str())
    }
}

async fn add_domain(admin: &admin::Client, name: &str) -> Result<Seen, capnp::Error> {
    let mut request = admin.add_mail_domain_request();
    request.get().set_name(name);
    let response = request.send().promise.await?;
    Ok(Seen::read(response.get()?.get_domain()?))
}

async fn check(admin: &admin::Client, name: &str) -> Result<Seen, capnp::Error> {
    let mut request = admin.check_mail_domain_request();
    request.get().set_name(name);
    let response = request.send().promise.await?;
    Ok(Seen::read(response.get()?.get_domain()?))
}

async fn domains(admin: &admin::Client) -> Result<Vec<Seen>, capnp::Error> {
    let response = admin.mail_domains_request().send().promise.await?;
    Ok(response
        .get()?
        .get_domains()?
        .iter()
        .map(Seen::read)
        .collect())
}

async fn add_address(
    admin: &admin::Client,
    address: &str,
    user: scribant_model::PrincipalId,
) -> Result<String, capnp::Error> {
    let mut request = admin.add_mail_address_request();
    request.get().set_address(address);
    request
        .get()
        .init_target()
        .set_user(user.as_uuid().as_bytes());
    let response = request.send().promise.await?;
    let added = response.get()?.get_added()?;
    assert_eq!(added.get_user()?, user.as_uuid().as_bytes());
    Ok(convert::text(added.get_address()?).unwrap())
}

async fn addresses(admin: &admin::Client) -> Vec<String> {
    let response = admin.mail_addresses_request().send().promise.await.unwrap();
    response
        .get()
        .unwrap()
        .get_addresses()
        .unwrap()
        .iter()
        .map(|a| convert::text(a.get_address().unwrap()).unwrap())
        .collect()
}

fn refused<T>(result: Result<T, capnp::Error>) {
    let Err(error) = result else {
        panic!("accepted");
    };
    assert!(error.to_string().contains("not allowed"), "{error}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_domain_is_added_checked_against_dns_and_verified() {
    let zone: Zone = Arc::default();
    let dns = dns_server(Arc::clone(&zone)).await;
    let w = world_with(Mode::Proxy, |c| {
        c.mail.nameservers = vec![dns];
        c.mail.spf_include = vec!["relay.example".into()];
    })
    .await;
    let local = tokio::task::LocalSet::new();
    local
        .run_until(Box::pin(async {
            let (_c, session, _) = ada(&w).await;
            let admin = admin_of(&session).await;
            let ben = w.connect().await;
            let ben_admin = admin_of(&ben.sign_in(&w).await).await;

            // A member may not add, list or check domains.
            refused(add_domain(&ben_admin, "acme-mail.example").await);

            let added = add_domain(&admin, "Acme-Mail.EXAMPLE").await.unwrap();
            assert_eq!(added.name, "acme-mail.example");
            assert!(!added.checked && !added.verified);
            assert_eq!(added.statuses(), ["unchecked"; 4]);
            let host = &w.host;
            assert_eq!(
                added.record("mx"),
                ("acme-mail.example", format!("10 {host}.").as_str())
            );
            assert_eq!(
                added.record("spf"),
                (
                    "acme-mail.example",
                    format!("v=spf1 a:{host} include:relay.example ~all").as_str()
                )
            );
            let (dkim_name, dkim_value) = added.record("dkim");
            assert!(
                dkim_name.starts_with("scribant-2")
                    && dkim_name.ends_with("._domainkey.acme-mail.example"),
                "{dkim_name}"
            );
            assert!(dkim_value.starts_with("v=DKIM1; k=rsa; p="), "{dkim_value}");
            assert_eq!(
                added.record("dmarc"),
                (
                    "_dmarc.acme-mail.example",
                    "v=DMARC1; p=quarantine; adkim=r; aspf=r"
                )
            );
            refused(domains(&ben_admin).await);
            refused(check(&ben_admin, "acme-mail.example").await);

            // Nothing is published yet.
            let checked = check(&admin, "acme-mail.example").await.unwrap();
            assert!(checked.checked && !checked.verified);
            assert_eq!(checked.statuses(), ["missing"; 4]);

            // Published as printed, beside a TXT record of something else.
            zone.lock().unwrap().insert(
                ("acme-mail.example".into(), RecordType::MX),
                vec![RData::MX(MX::new(
                    10,
                    Name::from_ascii(format!("{host}.")).unwrap(),
                ))],
            );
            publish_txt(&zone, "acme-mail.example", "google-site-verification=abc");
            for kind in ["spf", "dkim", "dmarc"] {
                let (name, value) = added.record(kind);
                publish_txt(&zone, name, value);
            }
            let checked = check(&admin, "acme-mail.example").await.unwrap();
            assert_eq!(checked.statuses(), ["ok"; 4], "{checked:?}");
            assert!(checked.verified);
            assert_eq!(domains(&admin).await.unwrap()[0].statuses(), ["ok"; 4]);

            // The key published is the one stored, and the sealed key signs what it checks.
            let stored = w
                .store
                .active_dkim_key(w.ada.org(), "acme-mail.example")
                .await
                .unwrap()
                .unwrap();
            let published = base64::engine::general_purpose::STANDARD
                .decode(dkim_value.split_once("p=").unwrap().1)
                .unwrap();
            assert_eq!(published, stored.public_key);
            assert_eq!(
                dkim_name,
                format!("{}._domainkey.acme-mail.example", stored.selector)
            );

            // A policy of none still works, with a warning; an MX record gone does not.
            unpublish(&zone, "_dmarc.acme-mail.example", RecordType::TXT);
            publish_txt(&zone, "_dmarc.acme-mail.example", "v=DMARC1; p=none");
            let checked = check(&admin, "acme-mail.example").await.unwrap();
            assert_eq!(checked.statuses(), ["ok", "ok", "ok", "warning"]);
            assert!(checked.verified);
            unpublish(&zone, "acme-mail.example", RecordType::MX);
            let checked = check(&admin, "acme-mail.example").await.unwrap();
            assert_eq!(checked.statuses(), ["missing", "ok", "ok", "warning"]);
            assert!(!checked.verified);

            // External addresses: refused to a member; a domain in use stays.
            refused(add_address(&ben_admin, "ben@acme-mail.example", w.ben.actor()).await);
            assert_eq!(
                add_address(&admin, "Ben@acme-mail.example", w.ben.actor())
                    .await
                    .unwrap(),
                "ben@acme-mail.example"
            );
            assert_eq!(addresses(&admin).await, ["ben@acme-mail.example"]);
            let mailbox = w
                .store
                .mailbox_for_external_address(w.ada.org(), "ben@acme-mail.example")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(
                mailbox,
                w.store
                    .personal_mailbox(&w.ada, w.ben.actor())
                    .await
                    .unwrap()
            );
            let mut remove = admin.remove_mail_domain_request();
            remove.get().set_name("acme-mail.example");
            let Err(error) = remove.send().promise.await else {
                panic!("a domain in use was removed");
            };
            assert!(error.to_string().contains("remove them first"), "{error}");
            let mut remove = admin.remove_mail_address_request();
            remove.get().set_address("ben@acme-mail.example");
            remove.send().promise.await.unwrap();
            assert!(addresses(&admin).await.is_empty());
            let mut remove = admin.remove_mail_domain_request();
            remove.get().set_name("acme-mail.example");
            remove.send().promise.await.unwrap();
            assert!(domains(&admin).await.unwrap().is_empty());
        }))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_domains_sealed_key_opens_to_one_that_signs_for_its_published_key() {
    use rsa::pkcs8::{DecodePrivateKey as _, DecodePublicKey as _};
    use rsa::signature::{Signer as _, Verifier as _};

    let zone: Zone = Arc::default();
    let dns = dns_server(Arc::clone(&zone)).await;
    let w = world_with(Mode::Proxy, |c| c.mail.nameservers = vec![dns]).await;
    let local = tokio::task::LocalSet::new();
    let stored = local
        .run_until(Box::pin(async {
            let (_c, session, _) = ada(&w).await;
            let admin = admin_of(&session).await;
            add_domain(&admin, "signed.example").await.unwrap();
            w.store
                .active_dkim_key(w.ada.org(), "signed.example")
                .await
                .unwrap()
                .unwrap()
        }))
        .await;
    let org = w.ada.org();
    let store = w.store.clone();
    let files = scribant_files::Files::new(
        store,
        scribant_files::Blobs::in_memory(),
        Arc::new(w.master) as Arc<dyn scribant_files::KeySealer>,
    );
    let private = files
        .open_secret(
            org,
            stored.key_version,
            "dkim",
            stored.domain,
            &stored.sealed,
        )
        .await
        .unwrap();
    // Bound to its domain: under another id it does not open.
    assert!(
        files
            .open_secret(
                org,
                stored.key_version,
                "dkim",
                uuid::Uuid::now_v7(),
                &stored.sealed
            )
            .await
            .is_err()
    );
    let signer = rsa::pkcs1v15::SigningKey::<rsa::sha2::Sha256>::new(
        rsa::PrivateKey::from_pkcs8_der(&private).unwrap(),
    );
    let verifier = rsa::pkcs1v15::VerifyingKey::<rsa::sha2::Sha256>::new(
        rsa::PublicKey::from_public_key_der(&stored.public_key).unwrap(),
    );
    let signature = signer.sign(b"DKIM-Signature: v=1; a=rsa-sha256");
    assert!(
        verifier
            .verify(b"DKIM-Signature: v=1; a=rsa-sha256", &signature)
            .is_ok()
    );
}
