//! The device key in the Secure Enclave (spec 5.3, decisions 0004 and 0005).
//!
//! The key is generated inside the Secure Enclave and never leaves it; the client keeps only a
//! reference. It can be used once the device has been unlocked after starting up
//! (`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`), with no biometric or PIN check of its
//! own, so that the Notification Service Extension can sign while the device is locked
//! (decision 0004).
//!
//! A permanent key is kept in the data protection keychain under a label, and in an access
//! group when the app shares it with an extension. Storing it needs the signed app's keychain
//! entitlement: an unsigned program, such as a test, can make and use only a key that is not
//! stored (`permanent: false`), and the system refuses to store one (`errSecMissingEntitlement`).
//!
//! This is the one module in the workspace allowed `unsafe` (decision 0005): building the key's
//! attributes by hand means reading the Security framework's constant attribute names, which
//! are foreign statics. `security-framework`'s safe builder drops the private-key attributes
//! and has no access group (spike 1, finding 1).
#![allow(unsafe_code, reason = "decision 0005: the platform key module")]

use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};
use scribant_model::{KeyKind, PublicKey};
use security_framework::access_control::{ProtectionMode, SecAccessControl};
use security_framework::item::{
    ItemClass, ItemSearchOptions, KeyClass, Limit, Reference, SearchResult,
};
use security_framework::key::{Algorithm, SecKey};
use security_framework_sys::access_control::kSecAccessControlPrivateKeyUsage;
use security_framework_sys::item::{
    kSecAttrAccessControl, kSecAttrAccessGroup, kSecAttrIsPermanent, kSecAttrKeySizeInBits,
    kSecAttrKeyType, kSecAttrKeyTypeECSECPrimeRandom, kSecAttrLabel, kSecAttrTokenID,
    kSecAttrTokenIDSecureEnclave, kSecPrivateKeyAttrs, kSecUseDataProtectionKeychain,
};

use super::DeviceKey;
use crate::error::{ClientError, Result};

/// The Security framework's "item not found" status.
const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;

/// Where a key is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnclaveOptions {
    /// The keychain label it is found by; one per account (org).
    pub label: String,
    /// The keychain access group shared with the app's extensions, if any.
    pub access_group: Option<String>,
    /// Whether to store it in the keychain. Only a signed app with the keychain entitlement
    /// may; anything else gets a key that lasts as long as the reference to it.
    pub permanent: bool,
}

/// A device key held by the Secure Enclave.
pub struct EnclaveKey {
    key: SecKey,
    public: PublicKey,
}

impl std::fmt::Debug for EnclaveKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnclaveKey")
            .field("public", &self.public)
            .finish_non_exhaustive()
    }
}

/// One of the Security framework's attribute names, or values, as a Core Foundation object.
fn constant(name: CFStringRef) -> CFType {
    // SAFETY: `name` is one of the Security framework's attribute-name constants: an immutable
    // CFString that lives for the whole process. Wrapping it under the get rule retains it
    // without taking ownership, so the constant is never released.
    unsafe { CFString::wrap_under_get_rule(name) }.as_CFType()
}

fn key_error(what: &str, error: impl std::fmt::Display) -> ClientError {
    ClientError::Key(format!("{what}: {error}"))
}

fn search(options: &EnclaveOptions) -> ItemSearchOptions {
    let mut search = ItemSearchOptions::new();
    search
        .class(ItemClass::key())
        .key_class(KeyClass::private())
        .label(&options.label);
    if let Some(group) = &options.access_group {
        search.access_group(group);
    }
    #[cfg(target_os = "macos")]
    search.ignore_legacy_keychains();
    search
}

impl EnclaveKey {
    fn wrap(key: SecKey) -> Result<Self> {
        let public = key
            .public_key()
            .and_then(|p| p.external_representation())
            .ok_or_else(|| ClientError::Key("the key has no public key".into()))?;
        let public =
            PublicKey::from_sec1(&public).map_err(|e| key_error("the enclave's public key", e))?;
        Ok(Self { key, public })
    }

    /// Generates a new key in the Secure Enclave.
    ///
    /// # Errors
    /// If the device has no Secure Enclave, or the key cannot be stored (for a permanent key,
    /// a program without the keychain entitlement).
    pub fn create(options: &EnclaveOptions) -> Result<Self> {
        let access = SecAccessControl::create_with_protection(
            Some(ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly),
            kSecAccessControlPrivateKeyUsage,
        )
        .map_err(|e| key_error("access control", e))?;
        // SAFETY: each is an immutable constant of the Security framework, as in `constant`;
        // reading a foreign static's value is the only unsafe part.
        let names = unsafe {
            (
                kSecAttrIsPermanent,
                kSecAttrLabel,
                kSecAttrAccessGroup,
                kSecAttrAccessControl,
                kSecAttrKeyType,
                kSecAttrKeyTypeECSECPrimeRandom,
                kSecAttrKeySizeInBits,
                kSecAttrTokenID,
                kSecAttrTokenIDSecureEnclave,
                kSecPrivateKeyAttrs,
                kSecUseDataProtectionKeychain,
            )
        };
        let (permanent, label, group, control, key_type, ec, size, token, enclave, private, dp) =
            names;
        let mut private_attrs = vec![
            (
                constant(permanent),
                CFBoolean::from(options.permanent).as_CFType(),
            ),
            (constant(label), CFString::new(&options.label).as_CFType()),
            (constant(control), access.as_CFType()),
        ];
        if let Some(access_group) = &options.access_group {
            private_attrs.push((constant(group), CFString::new(access_group).as_CFType()));
        }
        let private_attrs = CFDictionary::from_CFType_pairs(&private_attrs);
        let attrs = CFDictionary::from_CFType_pairs(&[
            (constant(key_type), constant(ec)),
            (constant(size), CFNumber::from(256).as_CFType()),
            (constant(token), constant(enclave)),
            (constant(private), private_attrs.as_CFType()),
            (constant(dp), CFBoolean::true_value().as_CFType()),
        ]);
        #[allow(deprecated, reason = "`SecKey::new` takes no raw attribute dictionary")]
        let key = SecKey::generate(attrs.to_untyped())
            .map_err(|e| key_error("creating a Secure Enclave key", e))?;
        Self::wrap(key)
    }

    /// Finds the permanent key stored under `options`' label and access group.
    ///
    /// # Errors
    /// If the keychain fails, other than finding nothing.
    pub fn find(options: &EnclaveOptions) -> Result<Option<Self>> {
        let found = match search(options)
            .load_refs(true)
            .limit(Limit::Max(1))
            .search()
        {
            Ok(found) => found,
            Err(e) if e.code() == ERR_SEC_ITEM_NOT_FOUND => return Ok(None),
            Err(e) => return Err(key_error("searching the keychain", e)),
        };
        found
            .into_iter()
            .find_map(|r| match r {
                SearchResult::Ref(Reference::Key(key)) => Some(key),
                _ => None,
            })
            .map(Self::wrap)
            .transpose()
    }

    /// Deletes the permanent key stored under `options`' label and access group, as a client
    /// does when its device is revoked (spec 5.3). Deleting a key that is not there succeeds.
    ///
    /// # Errors
    /// If the keychain fails.
    pub fn delete(options: &EnclaveOptions) -> Result<()> {
        match search(options).delete() {
            Ok(()) => Ok(()),
            Err(e) if e.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(()),
            Err(e) => Err(key_error("deleting the key", e)),
        }
    }

    /// Whether the Secure Enclave holds the private key, as its own attributes say.
    #[must_use]
    pub fn in_secure_enclave(&self) -> bool {
        let token = constant(
            // SAFETY: as in `constant`.
            unsafe { kSecAttrTokenID },
        );
        let enclave = constant(
            // SAFETY: as in `constant`.
            unsafe { kSecAttrTokenIDSecureEnclave },
        );
        self.key
            .attributes()
            .find(token.as_CFTypeRef())
            .is_some_and(|value| {
                // SAFETY: the attribute dictionary owns `value`, a valid CF object, for as long
                // as `self.key` lives; wrapping under the get rule retains it for the compare.
                let value = unsafe { CFType::wrap_under_get_rule(*value) };
                value == enclave
            })
    }
}

impl DeviceKey for EnclaveKey {
    fn public_key(&self) -> &PublicKey {
        &self.public
    }

    fn kind(&self) -> KeyKind {
        KeyKind::Hardware
    }

    fn sign(&self, message: &[u8]) -> Result<Vec<u8>> {
        self.key
            .create_signature(Algorithm::ECDSASignatureMessageX962SHA256, message)
            .map_err(|e| key_error("signing with the Secure Enclave", e))
    }
}

/// Device keys in the Secure Enclave, stored permanently in the data protection keychain:
/// the vault the signed app uses. Each account's key is under its own label.
#[derive(Debug, Clone)]
pub struct EnclaveVault {
    access_group: Option<String>,
}

impl EnclaveVault {
    /// Keys in `access_group`, when the app shares them with its extensions.
    #[must_use]
    pub const fn new(access_group: Option<String>) -> Self {
        Self { access_group }
    }

    fn options(&self, label: &str) -> EnclaveOptions {
        EnclaveOptions {
            label: label.to_owned(),
            access_group: self.access_group.clone(),
            permanent: true,
        }
    }
}

impl super::KeyVault for EnclaveVault {
    fn create(&self, label: &str) -> Result<Box<dyn DeviceKey>> {
        Ok(Box::new(EnclaveKey::create(&self.options(label))?))
    }

    fn find(&self, label: &str) -> Result<Option<Box<dyn DeviceKey>>> {
        Ok(EnclaveKey::find(&self.options(label))?.map(|k| Box::new(k) as Box<dyn DeviceKey>))
    }

    fn delete(&self, label: &str) -> Result<()> {
        EnclaveKey::delete(&self.options(label))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    fn options(permanent: bool) -> EnclaveOptions {
        EnclaveOptions {
            label: format!("scribant.test.{}", std::process::id()),
            access_group: None,
            permanent,
        }
    }

    /// Runs on every Mac with a Secure Enclave, including the CI runner (decision 0005).
    #[test]
    fn the_enclave_makes_a_key_that_signs() {
        let key = EnclaveKey::create(&options(false)).unwrap();
        assert!(key.in_secure_enclave());
        assert_eq!(key.kind(), KeyKind::Hardware);
        let signature = key.sign(b"scribant").unwrap();
        // The server checks exactly this (scribant-model).
        assert!(key.public_key().verifies(b"scribant", &signature));
        assert!(!key.public_key().verifies(b"scribanT", &signature));
        // A second key is a different key.
        let other = EnclaveKey::create(&options(false)).unwrap();
        assert_ne!(other.public_key(), key.public_key());
    }

    #[test]
    fn storing_needs_the_entitlement() {
        // A test binary is unsigned: the data protection keychain refuses to store the key, or
        // to delete one, and nothing is left behind to find. Searching finds nothing; on the CI
        // runner, a service session with no keychain at all, it fails instead. The signed app
        // covers storing and deleting (step 7, decision 0017).
        assert!(EnclaveKey::create(&options(true)).is_err());
        assert!(!matches!(EnclaveKey::find(&options(true)), Ok(Some(_))));
        assert!(EnclaveKey::delete(&options(true)).is_err());
    }
}
