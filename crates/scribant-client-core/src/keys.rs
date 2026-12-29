//! Device keys (spec 2.3, 5.3).
//!
//! A device signs with one ECDSA P-256 key, generated on the device and never exported. On
//! Apple platforms it lives in the Secure Enclave ([`enclave`]). Elsewhere, and for tools that
//! cannot hold a hardware key, a [`SoftwareKey`] stands in, and the server records it as a
//! software key, which org policy may refuse (spec 10.2).

use p256::ecdsa::signature::Signer as _;
use p256::ecdsa::{DerSignature, SigningKey};
use scribant_model::{KeyKind, PublicKey};

use crate::error::{ClientError, Result};
use crate::secrets::{Secret, SecretStore};

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub mod enclave;

/// A device's signing key.
pub trait DeviceKey {
    /// Its public key.
    fn public_key(&self) -> &PublicKey;

    /// Where it is kept.
    fn kind(&self) -> KeyKind;

    /// Signs `message` (ECDSA with SHA-256), returning the DER-encoded signature.
    ///
    /// # Errors
    /// If the key cannot sign, for example because the device is locked before its first
    /// unlock (spec 5.3).
    fn sign(&self, message: &[u8]) -> Result<Vec<u8>>;
}

/// A P-256 key held in memory. Its owner stores [`SoftwareKey::secret_bytes`] where the
/// platform protects it.
pub struct SoftwareKey {
    key: SigningKey,
    public: PublicKey,
}

impl std::fmt::Debug for SoftwareKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SoftwareKey")
            .field("public", &self.public)
            .finish_non_exhaustive()
    }
}

impl SoftwareKey {
    /// A new random key.
    ///
    /// # Errors
    /// If there is no randomness.
    pub fn generate() -> Result<Self> {
        loop {
            let mut bytes = [0u8; 32];
            getrandom::fill(&mut bytes).map_err(|e| ClientError::Random(e.to_string()))?;
            let key = Self::from_bytes(&bytes);
            bytes.fill(0);
            // A random 32 bytes is a valid scalar but for odds of about 2^-32.
            if let Ok(key) = key {
                return Ok(key);
            }
        }
    }

    /// The key whose secret scalar is `bytes`.
    ///
    /// # Errors
    /// If `bytes` is not a valid P-256 scalar.
    pub fn from_bytes(bytes: &[u8; 32]) -> Result<Self> {
        let key = SigningKey::from_slice(bytes)
            .map_err(|_| ClientError::Key("not a P-256 key".into()))?;
        let public = PublicKey::from_sec1(key.verifying_key().to_sec1_point(false).as_bytes())
            .map_err(|_| ClientError::Key("no valid public key".into()))?;
        Ok(Self { key, public })
    }

    /// The secret scalar, for storage.
    #[must_use]
    pub fn secret_bytes(&self) -> [u8; 32] {
        self.key.to_bytes().into()
    }
}

impl DeviceKey for SoftwareKey {
    fn public_key(&self) -> &PublicKey {
        &self.public
    }

    fn kind(&self) -> KeyKind {
        KeyKind::Software
    }

    fn sign(&self, message: &[u8]) -> Result<Vec<u8>> {
        let signature: DerSignature = self.key.sign(message);
        Ok(signature.as_bytes().to_vec())
    }
}

/// Where an account's device key is created, found and deleted. Each account has its own key
/// (spec 9.1: one device key per device, per org), under its own label.
pub trait KeyVault: Send + Sync {
    /// Makes a new key under `label`, replacing nothing: the label is new.
    ///
    /// # Errors
    /// If the key cannot be made or stored.
    fn create(&self, label: &str) -> Result<Box<dyn DeviceKey>>;

    /// The key under `label`, if there is one.
    ///
    /// # Errors
    /// If the keystore cannot be read.
    fn find(&self, label: &str) -> Result<Option<Box<dyn DeviceKey>>>;

    /// Deletes the key under `label`, if there is one (spec 5.3: revocation wipes it).
    ///
    /// # Errors
    /// If the keystore refuses.
    fn delete(&self, label: &str) -> Result<()>;
}

/// Software keys, with their secret kept in a [`SecretStore`]: for platforms without a
/// hardware key, and for tests. The server records them as software keys (spec 10.2).
pub struct SoftwareVault {
    secrets: std::sync::Arc<dyn SecretStore>,
}

impl std::fmt::Debug for SoftwareVault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SoftwareVault").finish_non_exhaustive()
    }
}

impl SoftwareVault {
    /// Keys whose secrets are kept in `secrets`.
    #[must_use]
    pub fn new(secrets: std::sync::Arc<dyn SecretStore>) -> Self {
        Self { secrets }
    }
}

impl KeyVault for SoftwareVault {
    fn create(&self, label: &str) -> Result<Box<dyn DeviceKey>> {
        let key = SoftwareKey::generate()?;
        let mut bytes = key.secret_bytes();
        let secret = Secret::from_slice(&bytes);
        bytes.fill(0);
        self.secrets.put(label, &secret?)?;
        Ok(Box::new(key))
    }

    fn find(&self, label: &str) -> Result<Option<Box<dyn DeviceKey>>> {
        match self.secrets.get(label)? {
            Some(secret) => Ok(Some(Box::new(SoftwareKey::from_bytes(secret.as_bytes())?))),
            None => Ok(None),
        }
    }

    fn delete(&self, label: &str) -> Result<()> {
        self.secrets.delete(label)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn software_keys_sign_and_round_trip() {
        let key = SoftwareKey::generate().unwrap();
        let signature = key.sign(b"hello").unwrap();
        assert!(key.public_key().verifies(b"hello", &signature));
        assert!(!key.public_key().verifies(b"hellO", &signature));
        let again = SoftwareKey::from_bytes(&key.secret_bytes()).unwrap();
        assert_eq!(again.public_key(), key.public_key());
        assert_eq!(key.kind(), KeyKind::Software);
        assert!(!format!("{key:?}").contains(&format!("{:?}", key.secret_bytes())));
    }

    #[test]
    fn a_software_vault_keeps_finds_and_deletes_keys() {
        let vault =
            SoftwareVault::new(std::sync::Arc::new(crate::secrets::MemorySecrets::default()));
        assert!(vault.find("a").unwrap().is_none());
        let key = vault.create("a").unwrap();
        let found = vault.find("a").unwrap().unwrap();
        assert_eq!(found.public_key(), key.public_key());
        vault.delete("a").unwrap();
        assert!(vault.find("a").unwrap().is_none());
    }
}
