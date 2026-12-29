//! Secrets kept in the platform's keystore (spec 5.11).
//!
//! Each account's local database is encrypted with a random 32-byte key. The key never touches
//! the disk in the clear: it lives in the OS keystore, readable once the device has been
//! unlocked after starting up, and only on this device. On Apple platforms that is the data
//! protection keychain ([`keychain::KeychainSecrets`]); it needs the signed app's keychain
//! entitlement, as the Secure Enclave key does (decision 0011, point 9).
//!
//! [`file::FileSecrets`] keeps them in files only their owner can read, for the `scribant`
//! CLI, which has no keychain entitlement (decision 0042).
//!
//! [`MemorySecrets`] holds secrets in memory only. It is for tests, and for tools that do not
//! need anything to outlive the process.

use std::collections::HashMap;
use std::sync::Mutex;

use zeroize::{Zeroize as _, Zeroizing};

use crate::error::{ClientError, Result};

pub mod file;
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub mod keychain;

/// A 32-byte secret, wiped from memory when dropped.
pub struct Secret(Zeroizing<[u8; 32]>);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(..)")
    }
}

impl Secret {
    /// A new random secret.
    ///
    /// # Errors
    /// If there is no randomness.
    pub fn random() -> Result<Self> {
        let mut bytes = Zeroizing::new([0u8; 32]);
        getrandom::fill(bytes.as_mut()).map_err(|e| ClientError::Random(e.to_string()))?;
        Ok(Self(bytes))
    }

    /// A secret from its bytes. The caller wipes its own copy.
    ///
    /// # Errors
    /// If `bytes` is not 32 bytes long.
    pub fn from_slice(bytes: &[u8]) -> Result<Self> {
        let array: [u8; 32] = bytes
            .try_into()
            .map_err(|_| ClientError::Key(format!("a secret is 32 bytes, not {}", bytes.len())))?;
        Ok(Self(Zeroizing::new(array)))
    }

    /// Its bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Its bytes in lowercase hex, wiped from memory when dropped.
    #[must_use]
    pub fn to_hex(&self) -> Zeroizing<String> {
        let mut out = Zeroizing::new(String::with_capacity(64));
        for byte in self.0.iter() {
            const HEX: &[u8; 16] = b"0123456789abcdef";
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
        out
    }
}

/// Where the client keeps its secrets, by name.
pub trait SecretStore: Send + Sync {
    /// The secret called `name`, if there is one.
    ///
    /// # Errors
    /// If the keystore cannot be read, for example before the device's first unlock.
    fn get(&self, name: &str) -> Result<Option<Secret>>;

    /// Keeps `secret` as `name`, replacing any earlier one.
    ///
    /// # Errors
    /// If the keystore refuses it.
    fn put(&self, name: &str, secret: &Secret) -> Result<()>;

    /// Forgets the secret called `name`. Forgetting one that is not there is not an error.
    ///
    /// # Errors
    /// If the keystore refuses.
    fn delete(&self, name: &str) -> Result<()>;
}

/// Secrets held in this process's memory only.
#[derive(Default)]
pub struct MemorySecrets {
    secrets: Mutex<HashMap<String, Zeroizing<[u8; 32]>>>,
}

impl std::fmt::Debug for MemorySecrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemorySecrets").finish_non_exhaustive()
    }
}

impl MemorySecrets {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, HashMap<String, Zeroizing<[u8; 32]>>>> {
        self.secrets
            .lock()
            .map_err(|_| ClientError::Key("the secret store's lock was poisoned".into()))
    }
}

impl SecretStore for MemorySecrets {
    fn get(&self, name: &str) -> Result<Option<Secret>> {
        Ok(self
            .lock()?
            .get(name)
            .map(|bytes| Secret(Zeroizing::new(**bytes))))
    }

    fn put(&self, name: &str, secret: &Secret) -> Result<()> {
        self.lock()?
            .insert(name.to_owned(), Zeroizing::new(*secret.as_bytes()));
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<()> {
        if let Some(mut bytes) = self.lock()?.remove(name) {
            bytes.zeroize();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn secrets_are_random_and_hex_encode() {
        let a = Secret::random().unwrap();
        let b = Secret::random().unwrap();
        assert_ne!(a.as_bytes(), b.as_bytes());
        let hex = a.to_hex();
        assert_eq!(hex.len(), 64);
        assert!(
            hex.bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        let again = Secret::from_slice(a.as_bytes()).unwrap();
        assert_eq!(again.to_hex().as_str(), hex.as_str());
        assert!(Secret::from_slice(&[0u8; 31]).is_err());
    }

    #[test]
    fn memory_secrets_keep_replace_and_forget() {
        let store = MemorySecrets::default();
        assert!(store.get("a").unwrap().is_none());
        let first = Secret::random().unwrap();
        store.put("a", &first).unwrap();
        assert_eq!(
            store.get("a").unwrap().unwrap().as_bytes(),
            first.as_bytes()
        );
        let second = Secret::random().unwrap();
        store.put("a", &second).unwrap();
        assert_eq!(
            store.get("a").unwrap().unwrap().as_bytes(),
            second.as_bytes()
        );
        store.delete("a").unwrap();
        store.delete("a").unwrap();
        assert!(store.get("a").unwrap().is_none());
    }
}
