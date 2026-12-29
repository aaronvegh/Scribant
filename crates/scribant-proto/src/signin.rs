//! What a device signs to sign in (spec 5.3, decision 0010).
//!
//! The message is domain-separated and every variable part is length-prefixed, so that no
//! signature made for anything else, or with the parts shifted, can pass as a sign-in. When TLS
//! ends at the Scribant server, the message also covers the connection's TLS exporter value,
//! which ties the signature to that one connection: a signature replayed on another connection,
//! or relayed by a man in the middle, does not verify.

use scribant_model::{DeviceId, OrgId};

/// The domain separator at the start of every sign-in message.
pub const SIGN_IN_CONTEXT: &[u8] = b"coldline-sign-in-v1\0";

/// The label for the TLS exporter (RFC 8446 section 7.5), with no context value.
pub const EXPORTER_LABEL: &[u8] = b"EXPORTER-coldline-sign-in-v1";

/// The length of the exporter value.
pub const EXPORTER_LEN: usize = 32;

/// The length of a challenge nonce.
pub const NONCE_LEN: usize = 32;

/// The domain separator at the start of every server proof (decision 0011).
pub const SERVER_PROOF_CONTEXT: &[u8] = b"coldline-server-proof-v1\0";

/// The domain separator at the start of every enrolment message (decision 0011).
pub const ENROL_CONTEXT: &[u8] = b"coldline-enrol-v1\0";

/// Appends each part with a 4-byte big-endian length.
fn parts(message: &mut Vec<u8>, parts: &[&[u8]]) {
    for part in parts {
        // Every part is a few dozen bytes; a length past u32 cannot occur.
        let len = u32::try_from(part.len()).unwrap_or(u32::MAX);
        message.extend_from_slice(&len.to_be_bytes());
        message.extend_from_slice(part);
    }
}

/// The bytes the org's signing key signs in answer to a challenge: proof to the client that
/// the server holds the key it pinned (spec 5.2). It covers the client's nonce, so that it
/// cannot be replayed, and the exporter, so that it is bound to the connection.
#[must_use]
pub fn server_proof_message(
    org: OrgId,
    client_nonce: &[u8],
    nonce: &[u8],
    exporter: &[u8],
) -> Vec<u8> {
    let mut message = Vec::with_capacity(SERVER_PROOF_CONTEXT.len() + 16 + 12 + 96);
    message.extend_from_slice(SERVER_PROOF_CONTEXT);
    message.extend_from_slice(org.as_uuid().as_bytes());
    parts(&mut message, &[client_nonce, nonce, exporter]);
    message
}

/// The bytes a new device signs to enrol (spec 5.3): proof that it holds the private key of
/// the public key it sends, made for this challenge on this connection.
#[must_use]
pub fn enrol_message(org: OrgId, nonce: &[u8], exporter: &[u8]) -> Vec<u8> {
    let mut message = Vec::with_capacity(ENROL_CONTEXT.len() + 16 + 8 + 64);
    message.extend_from_slice(ENROL_CONTEXT);
    message.extend_from_slice(org.as_uuid().as_bytes());
    parts(&mut message, &[nonce, exporter]);
    message
}

/// The bytes a device signs for the challenge `nonce`. `exporter` is the TLS exporter value when
/// the challenge says TLS ends at the server, and empty otherwise.
#[must_use]
pub fn sign_in_message(org: OrgId, device: DeviceId, nonce: &[u8], exporter: &[u8]) -> Vec<u8> {
    let mut message =
        Vec::with_capacity(SIGN_IN_CONTEXT.len() + 32 + 4 + nonce.len() + 4 + exporter.len());
    message.extend_from_slice(SIGN_IN_CONTEXT);
    message.extend_from_slice(org.as_uuid().as_bytes());
    message.extend_from_slice(device.as_uuid().as_bytes());
    parts(&mut message, &[nonce, exporter]);
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_is_bound() {
        let org = OrgId::generate();
        let device = DeviceId::generate();
        let base = sign_in_message(org, device, &[1; 32], &[2; 32]);
        assert!(base.starts_with(SIGN_IN_CONTEXT));
        assert_ne!(
            base,
            sign_in_message(OrgId::generate(), device, &[1; 32], &[2; 32])
        );
        assert_ne!(
            base,
            sign_in_message(org, DeviceId::generate(), &[1; 32], &[2; 32])
        );
        assert_ne!(base, sign_in_message(org, device, &[3; 32], &[2; 32]));
        assert_ne!(base, sign_in_message(org, device, &[1; 32], &[]));
        // Moving bytes between the nonce and the exporter changes the message.
        assert_ne!(
            sign_in_message(org, device, &[1; 33], &[2; 31]),
            sign_in_message(
                org,
                device,
                &[1; 32],
                &[
                    1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2,
                    2, 2, 2, 2, 2, 2
                ]
            )
        );
    }

    #[test]
    fn the_three_messages_never_coincide() {
        let org = OrgId::generate();
        let device = DeviceId::generate();
        let nonce = [1; 32];
        let exporter = [2; 32];
        let sign_in = sign_in_message(org, device, &nonce, &exporter);
        let enrol = enrol_message(org, &nonce, &exporter);
        let proof = server_proof_message(org, &nonce, &nonce, &exporter);
        assert!(enrol.starts_with(ENROL_CONTEXT));
        assert!(proof.starts_with(SERVER_PROOF_CONTEXT));
        assert_ne!(sign_in, enrol);
        assert_ne!(sign_in, proof);
        assert_ne!(enrol, proof);
        // Each covers its nonces and the exporter.
        assert_ne!(
            proof,
            server_proof_message(org, &[3; 32], &nonce, &exporter)
        );
        assert_ne!(
            proof,
            server_proof_message(org, &nonce, &[3; 32], &exporter)
        );
        assert_ne!(proof, server_proof_message(org, &nonce, &nonce, &[]));
        assert_ne!(enrol, enrol_message(org, &[3; 32], &exporter));
        assert_ne!(enrol, enrol_message(org, &nonce, &[]));
        assert_ne!(enrol, enrol_message(OrgId::generate(), &nonce, &exporter));
    }
}
