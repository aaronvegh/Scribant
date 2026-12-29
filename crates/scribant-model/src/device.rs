//! Device keys (spec 2.3, 5.3).
//!
//! Each device holds one ECDSA P-256 key pair, generated in its secure hardware where it has
//! any. The server keeps only the public key, and checks sign-in signatures against it.

use std::fmt;

use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};

/// A P-256 public key, as its 65-byte uncompressed SEC1 encoding: a device's key, or an org's
/// signing key (spec 5.2).
#[derive(Clone, PartialEq, Eq)]
pub struct PublicKey {
    key: VerifyingKey,
    bytes: [u8; Self::LEN],
}

/// A public key that is not a valid P-256 point in uncompressed SEC1 form.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not a P-256 public key in uncompressed SEC1 form")]
pub struct InvalidPublicKey;

impl PublicKey {
    /// The length of the encoding.
    pub const LEN: usize = 65;

    /// Parses and checks a key: it must be on the curve, and not the identity.
    ///
    /// # Errors
    /// If `bytes` is not an uncompressed SEC1 encoding of a valid P-256 point.
    pub fn from_sec1(bytes: &[u8]) -> Result<Self, InvalidPublicKey> {
        let fixed: [u8; Self::LEN] = bytes.try_into().map_err(|_| InvalidPublicKey)?;
        if fixed[0] != 0x04 {
            return Err(InvalidPublicKey);
        }
        let key = VerifyingKey::from_sec1_bytes(&fixed).map_err(|_| InvalidPublicKey)?;
        Ok(Self { key, bytes: fixed })
    }

    /// The uncompressed SEC1 encoding.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; Self::LEN] {
        &self.bytes
    }

    /// The key's fingerprint: SHA-256 of its encoding. Clients show it at enrolment, so that
    /// the user can confirm the org's signing key (spec 5.2, 5.3).
    #[must_use]
    pub fn fingerprint(&self) -> [u8; 32] {
        Sha256::digest(self.bytes).into()
    }

    /// The fingerprint in lower-case hex.
    #[must_use]
    pub fn fingerprint_hex(&self) -> String {
        use std::fmt::Write as _;
        self.fingerprint()
            .iter()
            .fold(String::with_capacity(64), |mut out, byte| {
                let _ = write!(out, "{byte:02x}");
                out
            })
    }

    /// Whether `signature`, DER-encoded as Apple's Secure Enclave and most hardware produce it,
    /// is this key's ECDSA signature (with SHA-256) of `message`.
    #[must_use]
    pub fn verifies(&self, message: &[u8], signature: &[u8]) -> bool {
        Signature::from_der(signature)
            .is_ok_and(|signature| self.key.verify(message, &signature).is_ok())
    }
}

/// The kind of system a device runs (spec 9.3). Apple platforms come first; the others are
/// named so that the store and the protocol need not change when their clients arrive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Platform {
    /// macOS.
    MacOs,
    /// iOS.
    Ios,
    /// iPadOS.
    IpadOs,
    /// Windows.
    Windows,
    /// Linux.
    Linux,
    /// Android.
    Android,
}

/// Where a device keeps its private key (spec 2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyKind {
    /// In secure hardware, such as the Secure Enclave, from which it cannot be copied.
    Hardware,
    /// In software, protected by the operating system's key store.
    Software,
}

/// A name that is not a known platform or key kind.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown {kind} `{name}`")]
pub struct UnknownName {
    kind: &'static str,
    name: String,
}

macro_rules! named {
    ($ty:ty, $kind:literal, $($variant:ident = $name:literal),+ $(,)?) => {
        impl $ty {
            /// The name stored and sent for it.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)+
                }
            }
        }

        impl std::str::FromStr for $ty {
            type Err = UnknownName;

            fn from_str(name: &str) -> Result<Self, UnknownName> {
                match name {
                    $($name => Ok(Self::$variant),)+
                    _ => Err(UnknownName { kind: $kind, name: name.to_owned() }),
                }
            }
        }

        impl fmt::Display for $ty {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

named!(
    Platform,
    "platform",
    MacOs = "macos",
    Ios = "ios",
    IpadOs = "ipados",
    Windows = "windows",
    Linux = "linux",
    Android = "android",
);
named!(
    KeyKind,
    "key kind",
    Hardware = "hardware",
    Software = "software"
);

impl fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PublicKey(")?;
        for byte in &self.bytes[1..9] {
            write!(f, "{byte:02x}")?;
        }
        write!(f, "…)")
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use p256::ecdsa::signature::Signer;
    use p256::ecdsa::{DerSignature, SigningKey};

    use super::*;

    fn key() -> SigningKey {
        SigningKey::from_slice(&[7u8; 32]).unwrap()
    }

    fn public(key: &SigningKey) -> Vec<u8> {
        key.verifying_key().to_sec1_point(false).as_bytes().to_vec()
    }

    #[test]
    fn checks_signatures() {
        let signer = key();
        let public = PublicKey::from_sec1(&public(&signer)).unwrap();
        let signature: DerSignature = signer.sign(b"hello");
        assert!(public.verifies(b"hello", signature.as_bytes()));
        assert!(!public.verifies(b"hellO", signature.as_bytes()));
        assert!(!public.verifies(b"hello", &signature.as_bytes()[1..]));
        assert!(!public.verifies(b"hello", b""));
    }

    #[test]
    fn fingerprints_are_sha256_of_the_encoding() {
        let public = PublicKey::from_sec1(&public(&key())).unwrap();
        assert_eq!(public.fingerprint_hex().len(), 64);
        assert_eq!(
            public.fingerprint().to_vec(),
            Sha256::digest(public.as_bytes()).to_vec()
        );
    }

    #[test]
    fn refuses_what_is_not_an_uncompressed_point() {
        let signer = key();
        let good = public(&signer);
        assert!(PublicKey::from_sec1(&good).is_ok());
        let compressed = signer.verifying_key().to_sec1_point(true);
        assert!(PublicKey::from_sec1(compressed.as_bytes()).is_err());
        let mut off_curve = good.clone();
        off_curve[64] ^= 1;
        assert!(PublicKey::from_sec1(&off_curve).is_err());
        assert!(PublicKey::from_sec1(&good[..64]).is_err());
        assert!(PublicKey::from_sec1(&[0u8; 65]).is_err());
    }
}
