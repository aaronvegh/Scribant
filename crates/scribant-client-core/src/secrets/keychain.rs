//! Secrets in the data protection keychain (spec 5.11), on Apple platforms.
//!
//! Each secret is a generic password item:
//! - readable after the device's first unlock, on this device only
//!   (`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`), like the device key (decision 0004);
//! - never synchronised to iCloud;
//! - in the app's access group when it shares secrets with an extension.
//!
//! Only a signed app with the keychain entitlement can use the data protection keychain. An
//! unsigned program, such as a test, gets `errSecMissingEntitlement`, so these items are tested
//! in the signed app (step 7).

use security_framework::access_control::{ProtectionMode, SecAccessControl};
use security_framework::passwords::{
    delete_generic_password_options, generic_password, set_generic_password_options,
};
use security_framework::passwords_options::PasswordOptions;

use super::{Secret, SecretStore};
use crate::error::{ClientError, Result};

/// The Security framework's "item not found" status.
const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;

/// Secrets in the data protection keychain, under one service name.
#[derive(Debug, Clone)]
pub struct KeychainSecrets {
    service: String,
    access_group: Option<String>,
}

impl KeychainSecrets {
    /// Secrets under `service` (the app's bundle identifier), in `access_group` if the app
    /// shares them with its extensions.
    #[must_use]
    pub fn new(service: impl Into<String>, access_group: Option<String>) -> Self {
        Self {
            service: service.into(),
            access_group,
        }
    }

    fn options(&self, name: &str) -> PasswordOptions {
        let mut options = PasswordOptions::new_generic_password(&self.service, name);
        options.use_protected_keychain();
        if let Some(group) = &self.access_group {
            options.set_access_group(group);
        }
        options
    }
}

fn keychain_error(what: &str, error: security_framework::base::Error) -> ClientError {
    ClientError::Key(format!("keychain, {what}: {error}"))
}

impl SecretStore for KeychainSecrets {
    fn get(&self, name: &str) -> Result<Option<Secret>> {
        match generic_password(self.options(name)) {
            Ok(mut bytes) => {
                let secret = Secret::from_slice(&bytes);
                zeroize::Zeroize::zeroize(&mut bytes);
                secret.map(Some)
            }
            Err(e) if e.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(None),
            Err(e) => Err(keychain_error("reading a secret", e)),
        }
    }

    fn put(&self, name: &str, secret: &Secret) -> Result<()> {
        self.delete(name)?;
        let mut options = self.options(name);
        let access = SecAccessControl::create_with_protection(
            Some(ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly),
            0,
        )
        .map_err(|e| keychain_error("access control", e))?;
        options.set_access_control(access);
        options.set_access_synchronized(Some(false));
        set_generic_password_options(secret.as_bytes(), options)
            .map_err(|e| keychain_error("storing a secret", e))
    }

    fn delete(&self, name: &str) -> Result<()> {
        match delete_generic_password_options(self.options(name)) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(()),
            Err(e) => Err(keychain_error("deleting a secret", e)),
        }
    }
}
