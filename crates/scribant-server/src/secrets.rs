//! The instance master key, org signing keys, and enrolment codes (spec 5.2, 5.3, 6.5,
//! decision 0011).
//!
//! The master key is 32 random bytes, kept in a file only the server's user can read, locked
//! with a passphrase kept elsewhere (decision 0036). Once unlocked, it never leaves the
//! server's memory. It seals each org's signing key with AES-256-GCM before the key is stored,
//! so the database never holds a private key in the clear, and a sealed key moved to another
//! org's row does not open. A KMS or Vault can hold the master key later (spec 6.5); the
//! sealed format carries a version byte for that.

mod key_file;

pub(crate) use key_file::read_secret;
pub use key_file::{MIN_PASSPHRASE_CHARS, Passphrase};

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use p256::ecdsa::SigningKey;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use scribant_model::{EnrolmentCode, OrgId, PublicKey};
use scribant_store::{OrgSigningKey, Store};

/// The version byte at the start of every sealed key.
const SEALED_V1: u8 = 1;

/// Hex digits, for writing key files.
const HEX: &[u8; 16] = b"0123456789abcdef";

/// What the seal also covers, besides the org id.
const SEAL_CONTEXT: &[u8] = b"coldline-org-signing-key-v1\0";

/// What a plugin setting's seal covers, besides the org id and the setting.
const SETTING_CONTEXT: &[u8] = b"coldline-plugin-setting-v1\0";

/// What an org file key's seal covers, besides the org id and the key's version.
const FILE_KEY_CONTEXT: &[u8] = b"coldline-org-file-key-v1\0";

/// The context a backup's database key is sealed under, bound to the backup's name (decision
/// 0039).
const BACKUP_KEY_CONTEXT: &[u8] = b"coldline-backup-key-v1\0";

/// The context the instance's key for the push relay is sealed under (decision 0144).
const RELAY_KEY_CONTEXT: &[u8] = b"coldline-push-relay-key-v1\0";

/// What the secret access key of the bucket backups go to is sealed under (decision 0190).
const PLACE_SECRET_CONTEXT: &[u8] = b"backup-place-secret-v1\0";

/// What can go wrong with keys and codes.
#[derive(Debug, thiserror::Error)]
pub enum SecretsError {
    /// A key or passphrase file cannot be read or written.
    #[error("{path}: {source}")]
    Io {
        /// The file.
        path: PathBuf,
        /// Why.
        source: std::io::Error,
    },
    /// A file of secrets may be read or written by others than its owner.
    #[error("{path}: others may read or write it; allow its owner only (0600)")]
    OpenToOthers {
        /// The file.
        path: PathBuf,
    },
    /// The master key file is not valid.
    #[error("master key file {path}: {why}")]
    BadMasterKey {
        /// The file.
        path: PathBuf,
        /// Why.
        why: String,
    },
    /// A file of secrets cannot be used.
    #[error("{0}")]
    BadSecret(String),
    /// The passphrase cannot be used.
    #[error("master key passphrase: {0}")]
    BadPassphrase(String),
    /// The master key file did not open: the wrong passphrase, or a damaged file.
    #[error("master key file {path}: the passphrase is wrong, or the file is damaged")]
    WrongPassphrase {
        /// The file.
        path: PathBuf,
    },
    /// Deriving or applying the key that locks the master key failed.
    #[error("master key file: {0}")]
    Kdf(String),
    /// The system's random number generator failed.
    #[error("no randomness: {0}")]
    Random(String),
    /// A sealed key did not open: the wrong master key, another org's key, or damage.
    #[error("the org's signing key does not open with this master key")]
    Unseal,
    /// The store failed.
    #[error(transparent)]
    Store(#[from] scribant_store::StoreError),
}

fn random<const N: usize>() -> Result<[u8; N], SecretsError> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|e| SecretsError::Random(e.to_string()))?;
    Ok(bytes)
}

/// The instance master key (spec 6.5).
pub struct MasterKey {
    key: LessSafeKey,
}

impl std::fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MasterKey(…)")
    }
}

impl MasterKey {
    /// A master key from its 32 bytes, for keys held elsewhere than a file.
    ///
    /// # Errors
    /// Never in practice: AES-256-GCM takes any 32 bytes.
    pub fn from_bytes(bytes: &[u8; 32]) -> Result<Self, SecretsError> {
        let key = UnboundKey::new(&AES_256_GCM, bytes)
            .map_err(|_| SecretsError::Random("AES-256-GCM refused a 32-byte key".into()))?;
        Ok(Self {
            key: LessSafeKey::new(key),
        })
    }

    /// Writes a new random master key to `path`, locked with `passphrase`, in a file only its
    /// owner may read. Refuses to replace an existing file: losing the master key loses every
    /// org's signing key.
    ///
    /// # Errors
    /// If the file exists or cannot be written, or the passphrase has fewer than
    /// [`MIN_PASSPHRASE_CHARS`] characters.
    pub fn create(path: &Path, passphrase: &Passphrase) -> Result<Self, SecretsError> {
        let bytes = zeroize::Zeroizing::new(random::<32>()?);
        key_file::create(path, &bytes, passphrase)?;
        Self::from_bytes(&bytes)
    }

    /// Reads the master key from `path`, unlocking it with `passphrase`. On Unix, refuses a
    /// file that anyone but its owner can read or write.
    ///
    /// # Errors
    /// If the file cannot be read, is not a master key file, is open to others, or does not
    /// open with `passphrase`.
    pub fn load(path: &Path, passphrase: &Passphrase) -> Result<Self, SecretsError> {
        let bytes = key_file::open(path, passphrase)?;
        Self::from_bytes(&bytes)
    }

    /// Locks the master key at `path` with a new passphrase instead of `old`. The key itself
    /// does not change, so nothing sealed with it needs sealing again.
    ///
    /// # Errors
    /// As [`MasterKey::load`] with `old`, or if `new` is too short or the file cannot be
    /// replaced.
    pub fn change_passphrase(
        path: &Path,
        old: &Passphrase,
        new: &Passphrase,
    ) -> Result<(), SecretsError> {
        let bytes = key_file::open(path, old)?;
        key_file::replace(path, &bytes, new)
    }

    fn aad(org: OrgId) -> Vec<u8> {
        let mut aad = SEAL_CONTEXT.to_vec();
        aad.extend_from_slice(org.as_uuid().as_bytes());
        aad
    }

    /// What a plugin setting's seal covers: its own context, the org, and the host's purpose
    /// (which names the plugin and key), so it opens as nothing else (decision 0029).
    fn setting_aad(org: OrgId, purpose: &[u8]) -> Vec<u8> {
        let mut aad = SETTING_CONTEXT.to_vec();
        aad.extend_from_slice(org.as_uuid().as_bytes());
        aad.extend_from_slice(purpose);
        aad
    }

    /// What an org file key's seal covers.
    fn file_key_aad(org: OrgId, version: u32) -> Vec<u8> {
        let mut aad = FILE_KEY_CONTEXT.to_vec();
        aad.extend_from_slice(org.as_uuid().as_bytes());
        aad.extend_from_slice(&version.to_be_bytes());
        aad
    }

    /// Seals the key a backup's database dump is sealed with, bound to the backup's `name`
    /// (decision 0039).
    ///
    /// # Errors
    /// If there is no randomness.
    pub fn seal_backup_key(&self, name: &str, key: &[u8; 32]) -> Result<Vec<u8>, SecretsError> {
        self.seal(Self::backup_key_aad(name), key)
    }

    /// Opens what [`MasterKey::seal_backup_key`] sealed for the backup `name`.
    ///
    /// # Errors
    /// [`SecretsError::Unseal`] if it does not open: another master key, another backup's
    /// key, or damage.
    pub fn open_backup_key(&self, name: &str, sealed: &[u8]) -> Result<[u8; 32], SecretsError> {
        self.open(Self::backup_key_aad(name), sealed, |plain| {
            plain.try_into().map_err(|_| SecretsError::Unseal)
        })
    }

    /// Seals the instance's key for the push relay, a PKCS#8 document (decision 0144).
    ///
    /// # Errors
    /// If there is no randomness.
    pub fn seal_relay_key(&self, pkcs8: &[u8]) -> Result<Vec<u8>, SecretsError> {
        self.seal(RELAY_KEY_CONTEXT.to_vec(), pkcs8)
    }

    /// Opens what [`MasterKey::seal_relay_key`] sealed.
    ///
    /// # Errors
    /// [`SecretsError::Unseal`] if it does not open: another master key, or damage.
    pub fn open_relay_key(&self, sealed: &[u8]) -> Result<Vec<u8>, SecretsError> {
        self.open(RELAY_KEY_CONTEXT.to_vec(), sealed, |plain| {
            Ok(plain.to_vec())
        })
    }

    /// Seals the secret access key of the bucket the instance's backups go to (decision
    /// 0190), as it is kept in the database.
    ///
    /// # Errors
    /// If there is no randomness.
    pub fn seal_place_secret(&self, secret: &str) -> Result<Vec<u8>, SecretsError> {
        self.seal(PLACE_SECRET_CONTEXT.to_vec(), secret.as_bytes())
    }

    /// Opens what [`MasterKey::seal_place_secret`] sealed.
    ///
    /// # Errors
    /// [`SecretsError::Unseal`] if it does not open: another master key, or damage.
    pub fn open_place_secret(
        &self,
        sealed: &[u8],
    ) -> Result<zeroize::Zeroizing<String>, SecretsError> {
        self.open(PLACE_SECRET_CONTEXT.to_vec(), sealed, |plain| {
            std::str::from_utf8(plain)
                .map(|text| zeroize::Zeroizing::new(text.to_owned()))
                .map_err(|_| SecretsError::Unseal)
        })
    }

    fn backup_key_aad(name: &str) -> Vec<u8> {
        let mut aad = BACKUP_KEY_CONTEXT.to_vec();
        aad.extend_from_slice(name.as_bytes());
        aad
    }

    /// Makes a new signing key for `org`, sealed for storage.
    ///
    /// # Errors
    /// If there is no randomness.
    pub fn new_org_key(&self, org: OrgId) -> Result<OrgSigningKey, SecretsError> {
        let signing = loop {
            let mut scalar = random::<32>()?;
            let key = SigningKey::from_slice(&scalar);
            scalar.fill(0);
            // A random 32 bytes is a valid scalar but for odds of about 2^-32.
            if let Ok(key) = key {
                break key;
            }
        };
        let public_key =
            PublicKey::from_sec1(signing.verifying_key().to_sec1_point(false).as_bytes())
                .map_err(|_| SecretsError::Random("a fresh key has no valid public key".into()))?;
        let mut plain = signing.to_bytes().to_vec();
        let sealed = self.seal(Self::aad(org), &plain);
        plain.fill(0);
        Ok(OrgSigningKey {
            public_key,
            sealed_key: sealed?,
        })
    }

    /// Seals `plain`, bound to `aad`: a version byte, a random nonce, and the ciphertext with
    /// its tag.
    fn seal(&self, aad: Vec<u8>, plain: &[u8]) -> Result<Vec<u8>, SecretsError> {
        let nonce = random::<NONCE_LEN>()?;
        let mut buffer = plain.to_vec();
        self.key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(aad),
                &mut buffer,
            )
            .map_err(|_| SecretsError::Random("sealing failed".into()))?;
        let mut sealed = Vec::with_capacity(1 + NONCE_LEN + buffer.len());
        sealed.push(SEALED_V1);
        sealed.extend_from_slice(&nonce);
        sealed.extend_from_slice(&buffer);
        buffer.fill(0);
        Ok(sealed)
    }

    /// Opens what [`MasterKey::seal`] sealed with the same `aad`, and hands the plaintext to
    /// `use_plain`, then clears it.
    fn open<T>(
        &self,
        aad: Vec<u8>,
        sealed: &[u8],
        use_plain: impl FnOnce(&[u8]) -> Result<T, SecretsError>,
    ) -> Result<T, SecretsError> {
        if sealed.len() < 1 + NONCE_LEN || sealed[0] != SEALED_V1 {
            return Err(SecretsError::Unseal);
        }
        let nonce: [u8; NONCE_LEN] = sealed[1..=NONCE_LEN]
            .try_into()
            .map_err(|_| SecretsError::Unseal)?;
        let mut buffer = sealed[1 + NONCE_LEN..].to_vec();
        let opened = self
            .key
            .open_in_place(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(aad),
                &mut buffer,
            )
            .map_err(|_| SecretsError::Unseal)
            .and_then(|plain| use_plain(plain));
        buffer.fill(0);
        opened
    }

    /// Opens `org`'s sealed signing key, and checks it matches the stored public key.
    ///
    /// # Errors
    /// [`SecretsError::Unseal`] if it does not open or does not match.
    pub fn open_org_key(
        &self,
        org: OrgId,
        stored: &OrgSigningKey,
    ) -> Result<SigningKey, SecretsError> {
        let key = self.open(Self::aad(org), &stored.sealed_key, |plain| {
            SigningKey::from_slice(plain).map_err(|_| SecretsError::Unseal)
        })?;
        if key.verifying_key().to_sec1_point(false).as_bytes() != stored.public_key.as_bytes() {
            return Err(SecretsError::Unseal);
        }
        Ok(key)
    }
}

/// Secret plugin settings are sealed with the master key, as org signing keys are, under their
/// own context (spec 7.3, decision 0029).
impl scribant_plugin_host::Sealer for MasterKey {
    fn seal(
        &self,
        org: OrgId,
        purpose: &[u8],
        plain: &[u8],
    ) -> Result<Vec<u8>, scribant_plugin_host::SealError> {
        Self::seal(self, Self::setting_aad(org, purpose), plain).map_err(|error| {
            tracing::error!(%error, "sealing a plugin setting failed");
            scribant_plugin_host::SealError
        })
    }

    fn open(
        &self,
        org: OrgId,
        purpose: &[u8],
        sealed: &[u8],
    ) -> Result<Vec<u8>, scribant_plugin_host::SealError> {
        Self::open(self, Self::setting_aad(org, purpose), sealed, |plain| {
            Ok(plain.to_vec())
        })
        .map_err(|_| scribant_plugin_host::SealError)
    }
}

/// Org file keys are sealed with the master key under their own context, bound to the org and
/// the key's version (spec 6.5, decision 0031).
impl scribant_files::KeySealer for MasterKey {
    fn seal_file_key(
        &self,
        org: OrgId,
        version: u32,
        key: &[u8; 32],
    ) -> Result<Vec<u8>, scribant_files::FilesError> {
        Self::seal(self, Self::file_key_aad(org, version), key).map_err(|error| {
            tracing::error!(%error, "sealing an org file key failed");
            scribant_files::FilesError::Key("sealing failed".into())
        })
    }

    fn open_file_key(
        &self,
        org: OrgId,
        version: u32,
        sealed: &[u8],
    ) -> Result<[u8; 32], scribant_files::FilesError> {
        Self::open(self, Self::file_key_aad(org, version), sealed, |plain| {
            plain.try_into().map_err(|_| SecretsError::Unseal)
        })
        .map_err(|_| scribant_files::FilesError::Key("the org file key does not open".into()))
    }
}

/// A new random secret of 192 bits, as 48 lower-case hex digits: safe in URLs, TOML and
/// shell, for generated passwords and passphrases (decision 0040).
///
/// # Errors
/// If there is no randomness.
pub fn random_secret() -> Result<String, SecretsError> {
    use std::fmt::Write as _;
    let bytes = zeroize::Zeroizing::new(random::<24>()?);
    let mut text = String::with_capacity(48);
    for b in bytes.iter() {
        let _ = write!(text, "{b:02x}");
    }
    Ok(text)
}

/// A new enrolment code, from the system's random number generator.
///
/// # Errors
/// If there is no randomness.
pub fn new_code() -> Result<EnrolmentCode, SecretsError> {
    Ok(EnrolmentCode::from_random(&random()?))
}

/// The org signing keys a server has opened, so that each is unsealed once.
pub(crate) struct OrgKeys {
    master: Arc<MasterKey>,
    open: Mutex<HashMap<OrgId, Arc<SigningKey>>>,
}

impl OrgKeys {
    pub(crate) fn new(master: Arc<MasterKey>) -> Self {
        Self {
            master,
            open: Mutex::new(HashMap::new()),
        }
    }

    /// The master key the orgs' keys are sealed with.
    pub(crate) fn master(&self) -> &MasterKey {
        &self.master
    }

    /// `org`'s signing key, and its public key.
    pub(crate) async fn get(
        &self,
        store: &Store,
        org: OrgId,
    ) -> Result<Arc<SigningKey>, SecretsError> {
        if let Some(key) = self
            .open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&org)
        {
            return Ok(Arc::clone(key));
        }
        let stored = store.org_signing_key(org).await?;
        let key = Arc::new(self.master.open_org_key(org, &stored)?);
        self.open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(org, Arc::clone(&key));
        Ok(key)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("scribant-secrets-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("master.key")
    }

    fn passphrase(text: &str) -> Passphrase {
        Passphrase::new(text.to_owned()).unwrap()
    }

    #[cfg(unix)]
    fn owner_only(path: &Path) {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }

    #[test]
    fn a_master_key_is_written_once_and_read_back_with_its_passphrase() {
        let path = temp("roundtrip");
        let words = passphrase("correct horse battery staple");
        let created = MasterKey::create(&path, &words).unwrap();
        assert!(
            MasterKey::create(&path, &words).is_err(),
            "replaced a master key"
        );
        let loaded = MasterKey::load(&path, &words).unwrap();
        let org = OrgId::generate();
        let sealed = created.new_org_key(org).unwrap();
        let opened = loaded.open_org_key(org, &sealed).unwrap();
        assert_eq!(
            opened.verifying_key().to_sec1_point(false).as_bytes(),
            sealed.public_key.as_bytes()
        );
        // The sealed form holds no copy of the private key.
        let scalar = opened.to_bytes();
        assert!(
            !sealed
                .sealed_key
                .windows(32)
                .any(|w| w == scalar.as_slice())
        );
        // The wrong passphrase does not open it.
        assert!(matches!(
            MasterKey::load(&path, &passphrase("correct horse battery stapler")),
            Err(SecretsError::WrongPassphrase { .. })
        ));
    }

    #[test]
    fn a_new_passphrase_must_be_long_enough() {
        let path = temp("short");
        assert!(matches!(
            MasterKey::create(&path, &passphrase("fifteen chars!!")),
            Err(SecretsError::BadPassphrase(_))
        ));
        assert!(!path.exists());
        assert!(Passphrase::new(String::new()).is_err());
    }

    #[test]
    fn changing_the_passphrase_keeps_the_key() {
        let path = temp("change");
        let old = passphrase("the first passphrase here");
        let new = passphrase("the second passphrase here");
        let master = MasterKey::create(&path, &old).unwrap();
        let org = OrgId::generate();
        let sealed = master.new_org_key(org).unwrap();
        assert!(MasterKey::change_passphrase(&path, &new, &old).is_err());
        MasterKey::change_passphrase(&path, &old, &new).unwrap();
        assert!(MasterKey::load(&path, &old).is_err());
        let reloaded = MasterKey::load(&path, &new).unwrap();
        reloaded.open_org_key(org, &sealed).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn a_passphrase_file_loses_one_line_ending() {
        let dir = temp("words");
        let path = dir.with_file_name("passphrase");
        std::fs::write(&path, "  spaces kept  \r\n").unwrap();
        #[cfg(unix)]
        owner_only(&path);
        let read = Passphrase::read(&path).unwrap();
        assert_eq!(read.as_str(), "  spaces kept  ");
        std::fs::write(&path, "\n").unwrap();
        assert!(Passphrase::read(&path).is_err(), "an empty passphrase");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::write(&path, "a passphrase that is shared").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(Passphrase::read(&path).is_err(), "readable by others");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_master_key_open_to_others_is_refused() {
        use std::os::unix::fs::PermissionsExt as _;
        let path = temp("mode");
        let words = passphrase("correct horse battery staple");
        MasterKey::create(&path, &words).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        assert!(matches!(
            MasterKey::load(&path, &words),
            Err(SecretsError::OpenToOthers { .. })
        ));
    }

    #[test]
    fn random_secrets_are_long_hex_and_differ() {
        let (a, b) = (random_secret().unwrap(), random_secret().unwrap());
        assert_eq!(a.len(), 48);
        assert!(
            a.bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        assert_ne!(a, b);
    }

    #[test]
    fn a_backup_key_opens_only_for_its_backup_and_master_key() {
        let path = temp("backup");
        let words = passphrase("correct horse battery staple");
        let master = MasterKey::create(&path, &words).unwrap();
        let key = [7u8; 32];
        let sealed = master.seal_backup_key("scribant-backup-1", &key).unwrap();
        assert_eq!(
            master
                .open_backup_key("scribant-backup-1", &sealed)
                .unwrap(),
            key
        );
        assert!(
            master
                .open_backup_key("scribant-backup-2", &sealed)
                .is_err()
        );
        let other = MasterKey::from_bytes(&[9u8; 32]).unwrap();
        assert!(other.open_backup_key("scribant-backup-1", &sealed).is_err());
    }

    #[test]
    fn malformed_or_altered_master_keys_are_refused() {
        let words = passphrase("correct horse battery staple");
        let good_path = temp("good");
        MasterKey::create(&good_path, &words).unwrap();
        let good = std::fs::read_to_string(&good_path).unwrap();
        let lines: Vec<&str> = good.lines().collect();
        let with = |i: usize, line: &str| {
            let mut changed = lines.clone();
            changed[i] = line;
            changed.join("\n")
        };
        let altered = [
            String::new(),
            "0".repeat(64),
            lines[..4].join("\n"),
            with(0, "coldline-master-key 3"),
            // A cheaper cost than it was sealed with: covered by the seal.
            with(1, "kdf argon2id 19456 2 1"),
            with(1, "kdf argon2id 1024 1 1"),
            with(1, "kdf argon2id 99999999 3 4"),
            with(1, "kdf scrypt 65536 3 4"),
            with(2, "salt 00000000000000000000000000000000"),
            with(2, "salt nothex"),
            with(3, "nonce 000000000000000000000000"),
            with(4, &lines[4].replace('a', "b")),
        ];
        for text in altered {
            let path = temp("malformed");
            std::fs::write(&path, &text).unwrap();
            #[cfg(unix)]
            owner_only(&path);
            assert!(MasterKey::load(&path, &words).is_err(), "{text:?}");
        }
    }

    #[test]
    fn a_sealed_key_opens_only_for_its_org_and_master_key() {
        let master = MasterKey::from_bytes(&[1; 32]).unwrap();
        let other_master = MasterKey::from_bytes(&[2; 32]).unwrap();
        let org = OrgId::generate();
        let sealed = master.new_org_key(org).unwrap();
        assert!(master.open_org_key(org, &sealed).is_ok());
        assert!(matches!(
            master.open_org_key(OrgId::generate(), &sealed),
            Err(SecretsError::Unseal)
        ));
        assert!(matches!(
            other_master.open_org_key(org, &sealed),
            Err(SecretsError::Unseal)
        ));
        // Damage anywhere, or a public key that is not the sealed key's, is refused.
        for i in 0..sealed.sealed_key.len() {
            let mut damaged = sealed.clone();
            damaged.sealed_key[i] ^= 1;
            assert!(master.open_org_key(org, &damaged).is_err(), "byte {i}");
        }
        let mut swapped = sealed.clone();
        swapped.public_key = master.new_org_key(org).unwrap().public_key;
        assert!(master.open_org_key(org, &swapped).is_err());
        assert!(
            master
                .open_org_key(
                    org,
                    &OrgSigningKey {
                        public_key: sealed.public_key.clone(),
                        sealed_key: vec![SEALED_V1],
                    }
                )
                .is_err()
        );
    }

    #[test]
    fn a_sealed_setting_opens_only_for_its_org_purpose_and_master_key() {
        let master = MasterKey::from_bytes(&[1; 32]).unwrap();
        let other_master = MasterKey::from_bytes(&[2; 32]).unwrap();
        let org = OrgId::generate();
        let sealed =
            scribant_plugin_host::Sealer::seal(&master, org, b"app\0key", b"s3cret").unwrap();
        assert!(!sealed.windows(6).any(|w| w == b"s3cret"));
        assert_eq!(
            scribant_plugin_host::Sealer::open(&master, org, b"app\0key", &sealed).unwrap(),
            b"s3cret"
        );
        let open =
            |m: &MasterKey, o, p: &[u8], s: &[u8]| scribant_plugin_host::Sealer::open(m, o, p, s);
        assert!(open(&master, OrgId::generate(), b"app\0key", &sealed).is_err());
        assert!(open(&master, org, b"app\0other", &sealed).is_err());
        assert!(open(&other_master, org, b"app\0key", &sealed).is_err());
        for i in 0..sealed.len() {
            let mut damaged = sealed.clone();
            damaged[i] ^= 1;
            assert!(
                open(&master, org, b"app\0key", &damaged).is_err(),
                "byte {i}"
            );
        }
        // A sealed setting is not an org signing key, nor the other way round.
        let key = master.new_org_key(org).unwrap();
        assert!(open(&master, org, b"", &key.sealed_key).is_err());
    }

    #[test]
    fn a_sealed_file_key_opens_only_for_its_org_version_and_master_key() {
        use scribant_files::KeySealer as _;
        let master = MasterKey::from_bytes(&[1; 32]).unwrap();
        let other_master = MasterKey::from_bytes(&[2; 32]).unwrap();
        let org = OrgId::generate();
        let key = [9u8; 32];
        let sealed = master.seal_file_key(org, 1, &key).unwrap();
        assert!(!sealed.windows(32).any(|w| w == key));
        assert_eq!(master.open_file_key(org, 1, &sealed).unwrap(), key);
        assert!(master.open_file_key(org, 2, &sealed).is_err());
        assert!(master.open_file_key(OrgId::generate(), 1, &sealed).is_err());
        assert!(other_master.open_file_key(org, 1, &sealed).is_err());
        for i in 0..sealed.len() {
            let mut damaged = sealed.clone();
            damaged[i] ^= 1;
            assert!(master.open_file_key(org, 1, &damaged).is_err(), "byte {i}");
        }
        // Neither a plugin setting nor a signing key opens as a file key.
        let setting = scribant_plugin_host::Sealer::seal(&master, org, b"", &key).unwrap();
        assert!(master.open_file_key(org, 1, &setting).is_err());
        let signing = master.new_org_key(org).unwrap();
        assert!(master.open_file_key(org, 1, &signing.sealed_key).is_err());
    }

    #[test]
    fn codes_are_random() {
        assert_ne!(new_code().unwrap(), new_code().unwrap());
    }
}
