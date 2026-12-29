//! Connecting to an org's server (spec 5.2 to 5.4, decisions 0010 and 0011).
//!
//! A connection is TLS 1.3, checked against the system's trusted certificates, then a
//! WebSocket at `/rpc` carrying Cap'n Proto RPC, one message per frame. Before anything else,
//! the client asks the Gate for a challenge with a nonce of its own, and checks that the server
//! answers with a signature by the org key the client pinned at enrolment. A server that cannot
//! is not the org's, whatever its certificate says, and the client refuses to go on.
//!
//! RPC objects are not `Send`: a [`Connection`] runs on the current Tokio `LocalSet`.

use std::net::SocketAddr;
use std::sync::Arc;
#[cfg(not(target_os = "ios"))]
use std::sync::OnceLock;

use capnp_rpc::RpcSystem;
use capnp_rpc::rpc_twoparty_capnp::Side;
use futures::{SinkExt as _, StreamExt as _};
use rustls_pki_types::{CertificateDer, ServerName};
use scribant_model::{DeviceId, EnrolmentCode, OrgId, Platform, PrincipalId, PublicKey};
use scribant_proto::convert;
use scribant_proto::scribant_capnp::{gate, session};
use scribant_proto::signin::{
    EXPORTER_LABEL, EXPORTER_LEN, NONCE_LEN, enrol_message, server_proof_message, sign_in_message,
};
use scribant_proto::wire::{FrameVatNetwork, MAX_FRAME_BYTES};
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio_rustls::client::TlsStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::error::{ClientError, Result};
use crate::keys::DeviceKey;

/// Where an org's server is (spec 5.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// The org address, such as `scribant.example.gov`.
    pub host: String,
    /// The port, 443 unless the org address says otherwise.
    pub port: u16,
    /// An address to connect to instead of resolving `host`, which still names the server for
    /// TLS and HTTP.
    pub connect_to: Option<SocketAddr>,
    /// Certificates to trust besides the system's, DER-encoded, for a self-hosted server whose
    /// certificate comes from its own authority.
    pub extra_roots: Vec<Vec<u8>>,
}

impl Endpoint {
    /// The org at `host`, on port 443.
    #[must_use]
    pub fn new(host: impl Into<String>) -> Self {
        Self {
            host: host.into(),
            port: 443,
            connect_to: None,
            extra_roots: Vec::new(),
        }
    }
}

/// The system's trusted certificates, read once.
#[cfg(not(target_os = "ios"))]
fn system_roots() -> &'static [CertificateDer<'static>] {
    static ROOTS: OnceLock<Vec<CertificateDer<'static>>> = OnceLock::new();
    ROOTS.get_or_init(|| {
        let found = rustls_native_certs::load_native_certs();
        for error in &found.errors {
            tracing::warn!(%error, "reading the system's trusted certificates");
        }
        found.certs
    })
}

/// TLS 1.3 only, trusting what the system trusts and `extra_roots`.
#[cfg(not(target_os = "ios"))]
fn tls_config(extra_roots: &[Vec<u8>]) -> Result<rustls::ClientConfig> {
    let mut roots = rustls::RootCertStore::empty();
    roots.add_parsable_certificates(system_roots().iter().cloned());
    for der in extra_roots {
        roots
            .add(CertificateDer::from(der.clone()))
            .map_err(|e| ClientError::Tls(format!("an extra root certificate: {e}")))?;
    }
    Ok(rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])
    .map_err(|e| ClientError::Tls(e.to_string()))?
    .with_root_certificates(roots)
    .with_no_client_auth())
}

/// TLS 1.3 only, trusting what the system trusts and `extra_roots`.
///
/// iOS gives an app no list of trusted authorities to read, so the system judges the server's
/// certificate itself, with `extra_roots` as anchors beside its own (decision 0121).
#[cfg(target_os = "ios")]
fn tls_config(extra_roots: &[Vec<u8>]) -> Result<rustls::ClientConfig> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let extra = extra_roots
        .iter()
        .map(|der| CertificateDer::from(der.clone()));
    let verifier =
        rustls_platform_verifier::Verifier::new_with_extra_roots(extra, Arc::clone(&provider))
            .map_err(|e| ClientError::Tls(format!("an extra root certificate: {e}")))?;
    Ok(rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| ClientError::Tls(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth())
}

/// Opens TLS 1.3 to `endpoint`, and returns the stream and its exporter value (spec 5.3).
pub(crate) async fn tls(endpoint: &Endpoint) -> Result<(TlsStream<TcpStream>, [u8; EXPORTER_LEN])> {
    let mut config = tls_config(&endpoint.extra_roots)?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    let name = ServerName::try_from(endpoint.host.clone())
        .map_err(|e| ClientError::Tls(format!("{}: {e}", endpoint.host)))?;
    let tcp = match endpoint.connect_to {
        Some(addr) => TcpStream::connect(addr).await,
        None => TcpStream::connect((endpoint.host.as_str(), endpoint.port)).await,
    }
    .map_err(|e| ClientError::Network(e.to_string()))?;
    // Each message goes out as soon as it is written: a request is several small frames, and
    // Nagle's algorithm held all but the first until the server acknowledged it.
    tcp.set_nodelay(true)
        .map_err(|e| ClientError::Network(e.to_string()))?;
    let stream = tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect(name, tcp)
        .await
        .map_err(|e| ClientError::Tls(e.to_string()))?;
    let mut exporter = [0u8; EXPORTER_LEN];
    stream
        .get_ref()
        .1
        .export_keying_material(&mut exporter, EXPORTER_LABEL, None)
        .map_err(|e| ClientError::Tls(e.to_string()))?;
    Ok((stream, exporter))
}

/// What the client learns from a challenge it has checked.
struct Challenge {
    nonce: Vec<u8>,
    org: OrgId,
    /// The exporter part of signed messages: this connection's value, or empty behind a TLS
    /// proxy (decision 0010).
    exporter: Vec<u8>,
}

/// The org key a challenge must be signed by.
enum Expect<'a> {
    /// The key pinned at enrolment (spec 5.2).
    Pinned(&'a PublicKey),
    /// At enrolment: a key with the fingerprint the user confirmed (spec 5.3, step 3).
    Fingerprint(&'a str),
}

/// A device newly enrolled (spec 5.3, step 6): what the client stores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Enrolled {
    /// The org.
    pub org: OrgId,
    /// The org's signing key, now pinned.
    pub org_key: PublicKey,
    /// The device's id.
    pub device: DeviceId,
    /// The device's user.
    pub user: PrincipalId,
    /// Whether the org approves each new device, and this one now waits (spec 10.2).
    pub pending: bool,
}

/// How a device that enrolled stands with its org (spec 5.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// It waits for an Owner or Admin to approve it.
    Pending,
    /// It may sign in.
    Active,
    /// It was turned down, or revoked.
    Revoked,
}

/// One connection to an org's server, running on the current `LocalSet`.
pub struct Connection {
    gate: gate::Client,
    exporter: [u8; EXPORTER_LEN],
    closed: watch::Receiver<bool>,
}

impl Connection {
    /// Connects to `endpoint`'s `/rpc`.
    ///
    /// # Errors
    /// If the server cannot be reached, its certificate is not trusted, or it does not take
    /// the WebSocket.
    pub async fn open(endpoint: &Endpoint) -> Result<Self> {
        let (stream, exporter) = tls(endpoint).await?;
        let mut request = format!("wss://{}/rpc", endpoint.host)
            .into_client_request()
            .map_err(|e| ClientError::Protocol(e.to_string()))?;
        if endpoint.port != 443 {
            let host = format!("{}:{}", endpoint.host, endpoint.port);
            request.headers_mut().insert(
                "host",
                host.parse()
                    .map_err(|_| ClientError::Protocol("bad host".into()))?,
            );
        }
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_FRAME_BYTES))
            .max_frame_size(Some(MAX_FRAME_BYTES));
        let (ws, _) = tokio_tungstenite::client_async_with_config(request, stream, Some(config))
            .await
            .map_err(|e| ClientError::Network(e.to_string()))?;
        let (mut sink, mut stream) = ws.split();
        let (closed_tx, closed) = watch::channel(false);
        let (frames_in, incoming) = futures::channel::mpsc::unbounded::<Vec<u8>>();
        tokio::task::spawn_local(async move {
            // Pings are answered by the WebSocket itself as it reads.
            while let Some(Ok(message)) = stream.next().await {
                match message {
                    Message::Binary(bytes) => {
                        if frames_in.unbounded_send(bytes.to_vec()).is_err() {
                            break;
                        }
                    }
                    Message::Close(_) => break,
                    _ => {}
                }
            }
            closed_tx.send_replace(true);
        });
        let (network, mut outgoing) = FrameVatNetwork::new(incoming, Side::Client);
        let mut rpc = RpcSystem::new(Box::new(network), None);
        let gate: gate::Client = rpc.bootstrap(Side::Server);
        tokio::task::spawn_local(async move {
            if let Err(error) = rpc.await {
                tracing::debug!(%error, "connection ended");
            }
        });
        tokio::task::spawn_local(async move {
            while let Some(frame) = outgoing.next().await {
                if sink.send(Message::Binary(frame.into())).await.is_err() {
                    break;
                }
            }
            let _ = sink.close().await;
        });
        Ok(Self {
            gate,
            exporter,
            closed,
        })
    }

    /// Becomes true when the connection closes.
    #[must_use]
    pub fn closed(&self) -> watch::Receiver<bool> {
        self.closed.clone()
    }

    /// Asks for a challenge and checks the server's proof that it holds the org key.
    async fn challenge(&self, expect: Expect<'_>) -> Result<(Challenge, PublicKey)> {
        let mut client_nonce = [0u8; NONCE_LEN];
        getrandom::fill(&mut client_nonce).map_err(|e| ClientError::Random(e.to_string()))?;
        let mut request = self.gate.challenge_request();
        request.get().set_client_nonce(&client_nonce);
        let response = request.send().promise.await?;
        let c = response.get()?;
        let org = OrgId::from_uuid(
            convert::uuid(c.get_org_id()?).map_err(|e| ClientError::Protocol(e.to_string()))?,
        );
        let nonce = c.get_nonce()?.to_vec();
        let exporter = if c.get_tls_binding() {
            self.exporter.to_vec()
        } else {
            Vec::new()
        };
        let org_key =
            PublicKey::from_sec1(c.get_org_key()?).map_err(|_| ClientError::OrgKeyMismatch)?;
        let expected = match expect {
            Expect::Pinned(pinned) => *pinned == org_key,
            Expect::Fingerprint(fingerprint) => org_key.fingerprint_hex() == fingerprint,
        };
        let proof = server_proof_message(org, &client_nonce, &nonce, &exporter);
        if !expected || !org_key.verifies(&proof, c.get_org_signature()?) {
            return Err(ClientError::OrgKeyMismatch);
        }
        Ok((
            Challenge {
                nonce,
                org,
                exporter,
            },
            org_key,
        ))
    }

    /// Enrols this device with `code` (spec 5.3, steps 4 to 6). `fingerprint` is the org key's
    /// fingerprint as the user confirmed it from `/.well-known/coldline`; the server must
    /// prove it holds that key.
    ///
    /// # Errors
    /// [`ClientError::OrgKeyMismatch`] if the server does not hold the confirmed key;
    /// [`ClientError::Refused`] if the code is refused; or if the key cannot sign or the
    /// connection fails.
    pub async fn enrol(
        &self,
        fingerprint: &str,
        code: &EnrolmentCode,
        key: &dyn DeviceKey,
        name: &str,
        platform: Platform,
    ) -> Result<Enrolled> {
        let (challenge, org_key) = self.challenge(Expect::Fingerprint(fingerprint)).await?;
        let signature = key.sign(&enrol_message(
            challenge.org,
            &challenge.nonce,
            &challenge.exporter,
        ))?;
        let mut request = self.gate.enrol_request();
        {
            let mut p = request.get();
            p.set_code(code.to_string().as_str());
            p.set_public_key(key.public_key().as_bytes());
            p.set_name(name);
            p.set_platform(platform.as_str());
            p.set_key_kind(key.kind().as_str());
            p.set_signature(&signature);
        }
        let response = request.send().promise.await?;
        let r = response.get()?;
        let id =
            |data: &[u8]| convert::uuid(data).map_err(|e| ClientError::Protocol(e.to_string()));
        Ok(Enrolled {
            org: challenge.org,
            org_key,
            device: DeviceId::from_uuid(id(r.get_device_id()?)?),
            user: PrincipalId::from_uuid(id(r.get_user_id()?)?),
            pending: r.get_pending(),
        })
    }

    /// Asks how `device` stands with its org, proving it holds `key` as a sign-in does: only
    /// the device itself is told. For one that waits for approval, or whose sign-in was
    /// refused.
    ///
    /// # Errors
    /// [`ClientError::OrgKeyMismatch`] if the server does not hold the pinned key;
    /// [`ClientError::Refused`] if the server does not know the device, or is older than this
    /// question; or if the key cannot sign or the connection fails.
    pub async fn standing(
        &self,
        org_key: &PublicKey,
        device: DeviceId,
        key: &dyn DeviceKey,
    ) -> Result<Standing> {
        let signature = self.proof(org_key, device, key).await?;
        let mut request = self.gate.waiting_request();
        request.get().set_device_id(device.as_uuid().as_bytes());
        request.get().set_signature(&signature);
        let response = request.send().promise.await?;
        let state = convert::text(response.get()?.get_state()?)
            .map_err(|e| ClientError::Protocol(e.to_string()))?;
        match state.as_str() {
            "pending" => Ok(Standing::Pending),
            "active" => Ok(Standing::Active),
            "revoked" => Ok(Standing::Revoked),
            other => Err(ClientError::Protocol(format!(
                "{other:?} is not how a device stands"
            ))),
        }
    }

    /// Takes back this device's request to join, while it waits for approval: the server
    /// removes it from the org's devices.
    ///
    /// # Errors
    /// As [`Connection::standing`]; [`ClientError::Refused`] also if it is not waiting.
    pub async fn withdraw(
        &self,
        org_key: &PublicKey,
        device: DeviceId,
        key: &dyn DeviceKey,
    ) -> Result<()> {
        let signature = self.proof(org_key, device, key).await?;
        let mut request = self.gate.withdraw_request();
        request.get().set_device_id(device.as_uuid().as_bytes());
        request.get().set_signature(&signature);
        request.send().promise.await?;
        Ok(())
    }

    /// The device's signature of the sign-in message for a new challenge, from a server that
    /// has proved it holds the pinned org key.
    async fn proof(
        &self,
        org_key: &PublicKey,
        device: DeviceId,
        key: &dyn DeviceKey,
    ) -> Result<Vec<u8>> {
        let (challenge, _) = self.challenge(Expect::Pinned(org_key)).await?;
        key.sign(&sign_in_message(
            challenge.org,
            device,
            &challenge.nonce,
            &challenge.exporter,
        ))
    }

    /// Signs in as `device`, whose key is `key`, to the org whose key was pinned as `org_key`
    /// (spec 5.3, "Each connection").
    ///
    /// # Errors
    /// [`ClientError::OrgKeyMismatch`] if the server does not hold the pinned key;
    /// [`ClientError::Refused`] if sign-in is refused; or if the key cannot sign or the
    /// connection fails.
    pub async fn sign_in(
        &self,
        org_key: &PublicKey,
        device: DeviceId,
        key: &dyn DeviceKey,
    ) -> Result<session::Client> {
        let (challenge, _) = self.challenge(Expect::Pinned(org_key)).await?;
        let signature = key.sign(&sign_in_message(
            challenge.org,
            device,
            &challenge.nonce,
            &challenge.exporter,
        ))?;
        let mut request = self.gate.authenticate_request();
        {
            let mut p = request.get();
            p.set_device_id(device.as_uuid().as_bytes());
            p.set_signature(&signature);
            let mut client = p.init_client();
            client.set_platform(crate::this_platform().as_str());
            client.set_version(env!("CARGO_PKG_VERSION"));
        }
        let response = request.send().promise.await?;
        Ok(response.get()?.get_session()?)
    }
}
