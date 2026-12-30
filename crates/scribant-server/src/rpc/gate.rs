//! The Gate: the only interface before sign-in (spec 5.3, decision 0010).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use capnp::Error;
use p256::ecdsa::DerSignature;
use p256::ecdsa::signature::Signer as _;
use scribant_model::{DeviceId, EnrolmentCode, KeyKind, Platform, PublicKey};
use scribant_proto::convert::{self, micros};
use scribant_proto::scribant_capnp::{gate, session};
use scribant_proto::signin::{NONCE_LEN, enrol_message, server_proof_message, sign_in_message};
use scribant_store::{NewEnrolment, StoreError};

use super::Conn;
use super::session::SessionImpl;

/// Failed sign-ins a connection may make before it is closed.
const MAX_FAILURES: u32 = 3;

pub(crate) struct GateImpl {
    conn: Rc<Conn>,
    /// The nonce of the last challenge, until it is used.
    nonce: RefCell<Option<[u8; NONCE_LEN]>>,
    failures: Cell<u32>,
    signed_in: Cell<bool>,
}

impl GateImpl {
    pub(crate) fn new(conn: Rc<Conn>) -> Self {
        Self {
            conn,
            nonce: RefCell::new(None),
            failures: Cell::new(0),
            signed_in: Cell::new(false),
        }
    }

    /// Refuses a sign-in, saying nothing about why, and closes the connection after too many.
    fn refuse(&self, why: &str) -> Error {
        tracing::info!(org = %self.conn.org, why, "sign-in refused");
        let failures = self.failures.get() + 1;
        self.failures.set(failures);
        if failures >= MAX_FAILURES {
            self.conn.disconnect();
        }
        Error::failed("refused".into())
    }

    /// The TLS exporter value to check signatures against: this server's own, never one a
    /// client reports (decision 0010).
    fn exporter(&self) -> &[u8] {
        self.conn.exporter.as_ref().map_or(&[][..], |e| &e[..])
    }

    /// Takes the last challenge's nonce, which is single-use whatever happens next.
    fn take_nonce(&self) -> Result<[u8; NONCE_LEN], Error> {
        if self.signed_in.get() {
            return Err(self.refuse("already signed in"));
        }
        self.nonce
            .borrow_mut()
            .take()
            .ok_or_else(|| self.refuse("no challenge"))
    }
}

fn internal(what: &str, error: &dyn std::fmt::Display) -> Error {
    tracing::error!(%error, "{what}");
    Error::failed("internal error".into())
}

impl gate::Server for GateImpl {
    async fn challenge(
        self: Rc<Self>,
        params: gate::ChallengeParams,
        mut results: gate::ChallengeResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let client_nonce = params.get()?.get_client_nonce()?;
        if client_nonce.len() != NONCE_LEN {
            return Err(Error::failed(format!(
                "malformed request: the client nonce must be {NONCE_LEN} bytes"
            )));
        }
        let org = self.conn.org;
        let key = self
            .conn
            .shared
            .keys
            .get(&self.conn.shared.store, org)
            .await
            .map_err(|e| internal("opening the org's signing key", &e))?;
        let mut nonce = [0u8; NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(|e| internal("no randomness for a nonce", &e))?;
        *self.nonce.borrow_mut() = Some(nonce);
        // The server proves it holds the org's key, for this client nonce on this connection
        // (spec 5.2, decision 0011).
        let proof: DerSignature = key.sign(&server_proof_message(
            org,
            client_nonce,
            &nonce,
            self.exporter(),
        ));
        let mut r = results.get();
        r.set_nonce(&nonce);
        r.set_server_time(micros(self.conn.shared.store.now()));
        r.set_org_id(org.as_uuid().as_bytes());
        r.set_tls_binding(self.conn.exporter.is_some());
        r.set_org_key(key.verifying_key().to_sec1_point(false).as_bytes());
        r.set_org_signature(proof.as_bytes());
        Ok(())
    }

    #[tracing::instrument(skip_all, fields(org = %self.conn.org))]
    async fn authenticate(
        self: Rc<Self>,
        params: gate::AuthenticateParams,
        mut results: gate::AuthenticateResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let nonce = self.take_nonce()?;
        let params = params.get()?;
        let Ok(device) = convert::uuid(params.get_device_id()?).map(DeviceId::from_uuid) else {
            return Err(self.refuse("malformed device id"));
        };
        let signature = params.get_signature()?;
        let store = &self.conn.shared.store;
        let org = self.conn.org;
        let found = store
            .device_for_sign_in(org, device)
            .await
            .map_err(super::convert::refused)?;
        let Some(found) = found else {
            return Err(self.refuse("unknown or inactive device"));
        };
        let message = sign_in_message(org, device, &nonce, self.exporter());
        if !found.public_key.verifies(&message, signature) {
            return Err(self.refuse("bad signature"));
        }
        // Checks again that the device and user are active, and audits the sign-in.
        let signed_in = match store.signed_in(org, device, &self.conn.host).await {
            Ok(signed_in) => signed_in,
            Err(StoreError::DeviceRefused) => {
                return Err(self.refuse("revoked during sign-in"));
            }
            Err(error) => return Err(super::convert::refused(error)),
        };
        let ctx = signed_in.ctx;
        self.signed_in.set(true);
        // From here, a revocation ends the session at once (spec 5.3).
        let registration =
            self.conn
                .shared
                .sessions
                .register(&self.conn.shared.hub, org, device, signed_in.seq);
        self.conn.watch_revocation(registration);
        tracing::info!(device = %device, user = %ctx.actor(), "signed in");
        let session: session::Client =
            capnp_rpc::new_client(SessionImpl::new(Rc::clone(&self.conn), ctx.clone(), device));
        let mut r = results.get();
        r.set_session(session);
        let mut server = r.init_server();
        server.set_version(env!("CARGO_PKG_VERSION"));
        server.set_org_id(org.as_uuid().as_bytes());
        server.set_user_id(ctx.actor().as_uuid().as_bytes());
        server.set_device_id(device.as_uuid().as_bytes());
        Ok(())
    }

    #[tracing::instrument(skip_all, fields(org = %self.conn.org))]
    async fn enrol(
        self: Rc<Self>,
        params: gate::EnrolParams,
        mut results: gate::EnrolResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let nonce = self.take_nonce()?;
        let params = params.get()?;
        let Ok(code) = convert::text(params.get_code()?)
            .map_err(|_| ())
            .and_then(|text| EnrolmentCode::parse(&text).map_err(|_| ()))
        else {
            return Err(self.refuse("malformed code"));
        };
        let Ok(public_key) = PublicKey::from_sec1(params.get_public_key()?) else {
            return Err(self.refuse("malformed key"));
        };
        let (Ok(platform), Ok(key_kind)) = (
            convert::text(params.get_platform()?)
                .map_err(|_| ())
                .and_then(|t| t.parse::<Platform>().map_err(|_| ())),
            convert::text(params.get_key_kind()?)
                .map_err(|_| ())
                .and_then(|t| t.parse::<KeyKind>().map_err(|_| ())),
        ) else {
            return Err(self.refuse("unknown platform or key kind"));
        };
        let name = convert::text(params.get_name()?).map_err(super::convert::bad)?;
        // The device proves it holds the key, for this challenge on this connection.
        let message = enrol_message(self.conn.org, &nonce, self.exporter());
        if !public_key.verifies(&message, params.get_signature()?) {
            return Err(self.refuse("bad signature"));
        }
        let enrolled = self
            .conn
            .shared
            .store
            .enrol(
                self.conn.org,
                &code.hash(),
                NewEnrolment {
                    name,
                    platform,
                    key_kind,
                    public_key,
                },
            )
            .await;
        let device = match enrolled {
            Ok(device) => device,
            Err(StoreError::EnrolmentRefused) => return Err(self.refuse("code refused")),
            Err(error) => return Err(super::convert::refused(error)),
        };
        // Everyone is in #home from their first device (decision 0061). Not being joined does
        // not undo the enrolment: the next start joins them. A device that waits for approval
        // is not one yet: its person is joined when it is approved.
        let pending = device.state == scribant_store::DeviceState::Pending;
        let shared = &self.conn.shared;
        if !pending
            && let Err(error) =
                crate::home::welcome(&shared.store, &shared.apps, self.conn.org, device.user).await
        {
            tracing::error!(%error, user = %device.user, "could not join a new member to #home");
        }
        // Those who can approve it are told that it waits. Not being told does not undo the
        // enrolment: the console lists it all the same.
        if pending
            && let Err(error) = shared
                .store
                .notify_device_waiting(self.conn.org, device.id)
                .await
        {
            tracing::error!(%error, device = %device.id, "could not tell anyone a device waits");
        }
        let mut r = results.get();
        r.set_device_id(device.id.as_uuid().as_bytes());
        r.set_user_id(device.user.as_uuid().as_bytes());
        r.set_pending(pending);
        Ok(())
    }

    #[tracing::instrument(skip_all, fields(org = %self.conn.org))]
    async fn waiting(
        self: Rc<Self>,
        params: gate::WaitingParams,
        mut results: gate::WaitingResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let (_, device) = self
            .proved(params.get_device_id()?, params.get_signature()?)
            .await?;
        results.get().set_state(device.state.as_str());
        Ok(())
    }

    #[tracing::instrument(skip_all, fields(org = %self.conn.org))]
    async fn withdraw(
        self: Rc<Self>,
        params: gate::WithdrawParams,
        _results: gate::WithdrawResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let (id, _) = self
            .proved(params.get_device_id()?, params.get_signature()?)
            .await?;
        let withdrawn = self
            .conn
            .shared
            .store
            .withdraw_device(self.conn.org, id)
            .await
            .map_err(super::convert::refused)?;
        if !withdrawn {
            return Err(self.refuse("not waiting for approval"));
        }
        tracing::info!(device = %id, "a waiting device withdrew");
        Ok(())
    }
}

impl GateImpl {
    /// The enrolled device that signed the last challenge as a sign-in would, whatever its
    /// state: only the device itself is told how it stands. Any failure says only "refused".
    async fn proved(
        &self,
        device: &[u8],
        signature: &[u8],
    ) -> Result<(DeviceId, scribant_store::EnrolledDevice), Error> {
        let nonce = self.take_nonce()?;
        let Ok(id) = convert::uuid(device).map(DeviceId::from_uuid) else {
            return Err(self.refuse("malformed device id"));
        };
        let org = self.conn.org;
        let found = self
            .conn
            .shared
            .store
            .enrolled_device(org, id)
            .await
            .map_err(super::convert::refused)?;
        let Some(found) = found else {
            return Err(self.refuse("unknown device"));
        };
        let message = sign_in_message(org, id, &nonce, self.exporter());
        if !found.public_key.verifies(&message, signature) {
            return Err(self.refuse("bad signature"));
        }
        Ok((id, found))
    }
}
