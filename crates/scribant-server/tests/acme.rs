//! Certificates from ACME (spec 6.9, decision 0037), against Pebble, Let's Encrypt's test
//! authority, in Docker. Pebble really validates: it connects back to the server, on the TLS
//! listener for TLS-ALPN-01 and on `http_listen` for HTTP-01, by the name
//! `host.docker.internal`. The server then serves the certificate it was issued, and serves it
//! again after a restart with the authority gone.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    missing_docs,
    reason = "integration tests"
)]

mod common;

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{Mode, world_with};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use scribant_server::{
    AcmeConfig, CertificateState, Challenge, Config, Server, Tls, certificate_state, retry_now,
};
use testcontainers::core::{Host, IntoContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};

/// The name Pebble reaches this machine by.
const DOMAIN: &str = "host.docker.internal";

/// A free port on every interface, so Pebble can reach it from its container.
fn free_port() -> u16 {
    std::net::TcpListener::bind("0.0.0.0:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Pebble, validating on `tls_port` and `http_port`, with its own TLS certificate made here;
/// returns it, its directory URL, and the file of that certificate to trust.
async fn pebble(
    dir: &std::path::Path,
    tls_port: u16,
    http_port: u16,
) -> (ContainerAsync<GenericImage>, String, std::path::PathBuf) {
    let own = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let ca = dir.join("pebble-ca.pem");
    std::fs::write(&ca, own.cert.pem()).unwrap();
    let config = serde_json::json!({
        "pebble": {
            "listenAddress": "0.0.0.0:14000",
            "managementListenAddress": "0.0.0.0:15000",
            "certificate": "/config/cert.pem",
            "privateKey": "/config/key.pem",
            "httpPort": http_port,
            "tlsPort": tls_port,
            "ocspResponderURL": "",
            "externalAccountBindingRequired": false
        }
    });
    let container = GenericImage::new("ghcr.io/letsencrypt/pebble", "2.9.0")
        .with_exposed_port(14000.tcp())
        .with_wait_for(WaitFor::message_on_stdout("ACME directory available"))
        .with_env_var("PEBBLE_VA_NOSLEEP", "1")
        .with_env_var("PEBBLE_WFE_NONCEREJECT", "0")
        .with_host(DOMAIN, Host::HostGateway)
        .with_copy_to("/config/pebble.json", config.to_string().into_bytes())
        .with_copy_to("/config/cert.pem", own.cert.pem().into_bytes())
        .with_copy_to(
            "/config/key.pem",
            own.signing_key.serialize_pem().into_bytes(),
        )
        .with_cmd(["-config", "/config/pebble.json"])
        .start()
        .await
        .expect("starting Pebble in Docker");
    let port = container.get_host_port_ipv4(14000).await.unwrap();
    (container, format!("https://localhost:{port}/dir"), ca)
}

/// Accepts any certificate and keeps it, to see what the server presents.
#[derive(Debug, Default)]
struct Presented(Mutex<Option<Vec<u8>>>);

impl ServerCertVerifier for Presented {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        *self.0.lock().unwrap() = Some(end_entity.to_vec());
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &rustls::DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &rustls::DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// The issuer and names of the certificate the server presents for `DOMAIN`, if a handshake
/// succeeds.
async fn presented(addr: SocketAddr) -> Option<(String, Vec<String>)> {
    let verifier = Arc::new(Presented::default());
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])
    .unwrap()
    .dangerous()
    .with_custom_certificate_verifier(Arc::clone(&verifier) as Arc<dyn ServerCertVerifier>)
    .with_no_client_auth();
    let tcp = tokio::net::TcpStream::connect(("127.0.0.1", addr.port()))
        .await
        .ok()?;
    tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect(ServerName::try_from(DOMAIN).unwrap(), tcp)
        .await
        .ok()?;
    let der = verifier.0.lock().unwrap().clone()?;
    let (_, cert) = x509_parser::parse_x509_certificate(&der).unwrap();
    let names = cert
        .subject_alternative_name()
        .unwrap()
        .map(|s| {
            s.value
                .general_names
                .iter()
                .filter_map(|name| match name {
                    x509_parser::extensions::GeneralName::DNSName(dns) => Some((*dns).to_owned()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    Some((cert.issuer().to_string(), names))
}

async fn issued(addr: SocketAddr) -> (String, Vec<String>) {
    let deadline = tokio::time::Instant::now() + Duration::from_mins(1);
    loop {
        if let Some(found) = presented(addr).await {
            return found;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "no certificate was issued"
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

async fn issues_and_keeps(challenge: Challenge) {
    let dir = tempfile::tempdir().unwrap();
    let (tls_port, http_port) = (free_port(), free_port());
    let (container, directory, ca) = pebble(dir.path(), tls_port, http_port).await;
    let acme = AcmeConfig {
        domains: vec![DOMAIN.into()],
        contact: vec!["ops@example.org".into()],
        directory,
        directory_ca: Some(ca),
        challenge,
        http_listen: (challenge == Challenge::Http01)
            .then(|| SocketAddr::from(([0, 0, 0, 0], http_port))),
        state_dir: dir.path().join("acme"),
    };
    let kept: Arc<Mutex<Option<Config>>> = Arc::default();
    let mut w = world_with(Mode::Proxy, |config| {
        config.listen = SocketAddr::from(([0, 0, 0, 0], tls_port));
        config.tls = Tls::Acme(acme.clone());
        *kept.lock().unwrap() = Some(config.clone());
    })
    .await;
    let addr = w.addr();
    let (issuer, names) = issued(addr).await;
    assert!(issuer.contains("Pebble"), "{issuer}");
    assert_eq!(names, [DOMAIN]);
    // Kept only for the server's user.
    #[cfg(unix)]
    for file in ["account.json", "certificate.pem", "certificate.key"] {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(acme.state_dir.join(file))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "{file}");
    }

    // With the authority gone, a restarted server serves the stored certificate at once.
    drop(container);
    w.server.take().unwrap().stop().await;
    let config = kept.lock().unwrap().clone().unwrap();
    let server = Server::start(&config, w.store.clone()).await.unwrap();
    assert_eq!(
        presented(server.addr()).await,
        Some((issuer, names)),
        "the stored certificate was not served"
    );
    server.stop().await;
}

/// Another web server answers the authority's check at first: what it said is kept, and the
/// server, waiting a minute, orders again as soon as it is told to.
#[tokio::test]
async fn a_failed_order_says_why_and_is_tried_again_when_told() {
    let dir = tempfile::tempdir().unwrap();
    let (tls_port, http_port, own_port) = (free_port(), free_port(), free_port());
    let (_container, directory, ca) = pebble(dir.path(), tls_port, http_port).await;
    let other = tokio::net::TcpListener::bind(("0.0.0.0", http_port))
        .await
        .unwrap();
    // It answers 404 to everything, until it passes the checks on.
    let passes_on = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let passing = Arc::clone(&passes_on);
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        while let Ok((mut from, _)) = other.accept().await {
            if passing.load(std::sync::atomic::Ordering::SeqCst) {
                let mut to = tokio::net::TcpStream::connect(("127.0.0.1", own_port))
                    .await
                    .unwrap();
                let _ = tokio::io::copy_bidirectional(&mut from, &mut to).await;
            } else {
                let _ = from.read(&mut [0; 2048]).await;
                let _ = from
                    .write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    )
                    .await;
            }
        }
    });
    let acme = AcmeConfig {
        domains: vec![DOMAIN.into()],
        contact: Vec::new(),
        directory,
        directory_ca: Some(ca),
        challenge: Challenge::Http01,
        http_listen: Some(SocketAddr::from(([127, 0, 0, 1], own_port))),
        state_dir: dir.path().join("acme"),
    };
    let w = world_with(Mode::Proxy, |config| {
        config.listen = SocketAddr::from(([0, 0, 0, 0], tls_port));
        config.tls = Tls::Acme(acme.clone());
    })
    .await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(40);
    let reason = loop {
        if let CertificateState::Failed { reason, again } = certificate_state(&acme).unwrap() {
            assert!(again.is_some());
            break reason;
        }
        assert!(tokio::time::Instant::now() < deadline, "no order failed");
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    assert!(reason.contains("404"), "{reason}");

    passes_on.store(true, std::sync::atomic::Ordering::SeqCst);
    let told = tokio::time::Instant::now();
    retry_now(&acme).unwrap();
    issued(w.addr()).await;
    assert!(
        told.elapsed() < Duration::from_secs(40),
        "it waited for the back-off"
    );
    assert!(matches!(
        certificate_state(&acme).unwrap(),
        CertificateState::Ready(_)
    ));
}

#[tokio::test]
async fn a_certificate_is_issued_through_tls_alpn_01_and_kept() {
    issues_and_keeps(Challenge::TlsAlpn01).await;
}

#[tokio::test]
async fn a_certificate_is_issued_through_http_01_and_kept() {
    issues_and_keeps(Challenge::Http01).await;
}
