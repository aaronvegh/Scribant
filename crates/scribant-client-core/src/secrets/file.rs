//! Secrets in files that only their owner can read, for the `scribant` CLI (decision 0042).
//!
//! A command-line tool has neither the signed app's keychain entitlement nor, on a server, an
//! OS keyring that survives a restart. Its secrets are kept as SSH keeps its keys: one file per
//! secret, mode `0600`, in a directory of mode `0700`. A device whose key lives here enrols
//! as a software key, so org policy can refuse it.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

use super::{Secret, SecretStore};
use crate::error::{ClientError, Result};

/// Secrets in files under one private directory.
#[derive(Debug, Clone)]
pub struct FileSecrets {
    dir: PathBuf,
}

fn key_error(what: &str, path: &Path, error: &std::io::Error) -> ClientError {
    ClientError::Key(format!("{what} {}: {error}", path.display()))
}

impl FileSecrets {
    /// Secrets in `dir`, which is made, private, if it is missing.
    ///
    /// # Errors
    /// If the directory cannot be made, or others can read or enter it.
    pub fn open(dir: impl Into<PathBuf>) -> Result<Self> {
        let dir = dir.into();
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder
            .create(&dir)
            .map_err(|e| key_error("making", &dir, &e))?;
        private(&dir)?;
        Ok(Self { dir })
    }

    /// The file for `name`. Names are hex-encoded, so any name makes a safe file name.
    fn path(&self, name: &str) -> PathBuf {
        use std::fmt::Write as _;
        let file = name.bytes().fold(String::new(), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        });
        self.dir.join(file)
    }
}

/// Fails if anyone but the owner can read, write or enter `path`.
fn private(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = fs::metadata(path)
            .map_err(|e| key_error("reading", path, &e))?
            .permissions()
            .mode();
        if mode & 0o077 != 0 {
            return Err(ClientError::Key(format!(
                "{} is open to other users (mode {:o}); it must be private to its owner",
                path.display(),
                mode & 0o777
            )));
        }
    }
    Ok(())
}

impl SecretStore for FileSecrets {
    fn get(&self, name: &str) -> Result<Option<Secret>> {
        let path = self.path(name);
        let bytes = match fs::read(&path) {
            Ok(bytes) => Zeroizing::new(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(key_error("reading", &path, &e)),
        };
        private(&path)?;
        let secret: [u8; 32] = bytes.as_slice().try_into().map_err(|_| {
            ClientError::Key(format!("{} does not hold a 32-byte secret", path.display()))
        })?;
        Ok(Some(Secret(Zeroizing::new(secret))))
    }

    fn put(&self, name: &str, secret: &Secret) -> Result<()> {
        let path = self.path(name);
        // Written whole beside it, then renamed over it, so a crash never leaves half a key.
        let partial = path.with_extension("partial");
        let _ = fs::remove_file(&partial);
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options
            .open(&partial)
            .map_err(|e| key_error("writing", &partial, &e))?;
        file.write_all(secret.as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(|e| key_error("writing", &partial, &e))?;
        fs::rename(&partial, &path).map_err(|e| key_error("writing", &path, &e))
    }

    fn delete(&self, name: &str) -> Result<()> {
        let path = self.path(name);
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(key_error("removing", &path, &e)),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    fn secret(byte: u8) -> Secret {
        Secret(Zeroizing::new([byte; 32]))
    }

    #[test]
    fn keeps_replaces_and_forgets_secrets() {
        let dir =
            std::env::temp_dir().join(format!("scribant-file-secrets-{}", uuid::Uuid::new_v4()));
        let store = FileSecrets::open(dir.join("secrets")).unwrap();
        assert!(store.get("device:1/key").unwrap().is_none());
        store.put("device:1/key", &secret(1)).unwrap();
        assert_eq!(
            store.get("device:1/key").unwrap().unwrap().as_bytes(),
            &[1; 32]
        );
        store.put("device:1/key", &secret(2)).unwrap();
        assert_eq!(
            store.get("device:1/key").unwrap().unwrap().as_bytes(),
            &[2; 32]
        );
        // A second store on the same directory, as the next run of the CLI, finds it.
        let again = FileSecrets::open(dir.join("secrets")).unwrap();
        assert_eq!(
            again.get("device:1/key").unwrap().unwrap().as_bytes(),
            &[2; 32]
        );
        store.delete("device:1/key").unwrap();
        store.delete("device:1/key").unwrap();
        assert!(again.get("device:1/key").unwrap().is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn files_are_private_and_open_ones_are_refused() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir =
            std::env::temp_dir().join(format!("scribant-file-secrets-{}", uuid::Uuid::new_v4()));
        let store = FileSecrets::open(&dir).unwrap();
        store.put("k", &secret(3)).unwrap();
        let file = store.path("k");
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );

        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(store.get("k"), Err(ClientError::Key(_))));

        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(matches!(FileSecrets::open(&dir), Err(ClientError::Key(_))));
        fs::remove_dir_all(dir).unwrap();
    }
}
