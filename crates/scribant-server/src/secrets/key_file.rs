//! The master key file, locked with a passphrase (spec 6.5, decision 0036).
//!
//! The file is text, five lines:
//!
//! ```text
//! coldline-master-key 2
//! kdf argon2id <memory KiB> <passes> <lanes>
//! salt <16 bytes, hex>
//! nonce <12 bytes, hex>
//! sealed <the 32-byte master key and its 16-byte tag, hex>
//! ```
//!
//! The passphrase, through Argon2id with the file's own salt, gives the key that seals the
//! master key with AES-256-GCM. The seal also covers the first three lines, so the format,
//! the cost and the salt cannot be changed without the file failing to open. The passphrase
//! lives elsewhere, in a file of its own or a Docker secret, so the key file alone, or a
//! backup that holds it, reveals nothing.

use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use zeroize::Zeroizing;

use super::{HEX, SecretsError, random};

/// The first line of every key file of this version.
const FORMAT: &str = "coldline-master-key 2";

/// The cost a new file is written with: 64 MiB, three passes, four lanes (RFC 9106's second
/// recommended setting).
const MEMORY_KIB: u32 = 64 * 1024;
const PASSES: u32 = 3;
const LANES: u32 = 4;

/// The costs a file may ask for: at least OWASP's minimum, and at most what a server can
/// afford, so that a damaged file cannot ask for gigabytes.
const MEMORY_RANGE: std::ops::RangeInclusive<u32> = 19 * 1024..=1024 * 1024;
const PASSES_RANGE: std::ops::RangeInclusive<u32> = 1..=16;
const LANES_RANGE: std::ops::RangeInclusive<u32> = 1..=16;

/// The fewest characters a new passphrase may have.
pub const MIN_PASSPHRASE_CHARS: usize = 16;

/// A passphrase, cleared from memory when dropped.
pub struct Passphrase(Zeroizing<String>);

impl std::fmt::Debug for Passphrase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Passphrase(…)")
    }
}

impl Passphrase {
    /// A passphrase from its text.
    ///
    /// # Errors
    /// If it is empty.
    pub fn new(text: String) -> Result<Self, SecretsError> {
        let text = Zeroizing::new(text);
        if text.is_empty() {
            return Err(SecretsError::BadPassphrase("it is empty".into()));
        }
        Ok(Self(text))
    }

    /// Reads a passphrase from `path`: the whole file, without one final line ending. On
    /// Unix, refuses a file that anyone but its owner can read or write.
    ///
    /// # Errors
    /// If the file cannot be read, is open to others, is not UTF-8, or is empty.
    pub fn read(path: &Path) -> Result<Self, SecretsError> {
        let mut text = read_secret(path)?;
        Self::new(std::mem::take(&mut *text))
    }

    #[cfg(test)]
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    /// Refuses a passphrase too short to protect a new key file.
    fn check_new(&self) -> Result<(), SecretsError> {
        if self.0.chars().count() < MIN_PASSPHRASE_CHARS {
            return Err(SecretsError::BadPassphrase(format!(
                "a new passphrase needs at least {MIN_PASSPHRASE_CHARS} characters"
            )));
        }
        Ok(())
    }
}

/// The text of a file of secrets, such as a Docker secret, less one final line ending. The
/// file must be readable by its owner only.
///
/// # Errors
/// If the file cannot be read, is open to others, or is not UTF-8.
pub(crate) fn read_secret(path: &Path) -> Result<Zeroizing<String>, SecretsError> {
    owner_only(path)?;
    let bytes = Zeroizing::new(std::fs::read(path).map_err(|source| SecretsError::Io {
        path: path.to_owned(),
        source,
    })?);
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| SecretsError::BadSecret(format!("{} is not UTF-8 text", path.display())))?;
    let text = text
        .strip_suffix("\r\n")
        .or_else(|| text.strip_suffix('\n'))
        .unwrap_or(text);
    Ok(Zeroizing::new(text.to_owned()))
}

/// On Unix, refuses a file that anyone but its owner may read or write.
pub(super) fn owner_only(path: &Path) -> Result<(), SecretsError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(path)
            .map_err(|source| SecretsError::Io {
                path: path.to_owned(),
                source,
            })?
            .permissions()
            .mode();
        if mode & 0o077 != 0 {
            return Err(SecretsError::OpenToOthers {
                path: path.to_owned(),
            });
        }
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(char::from(HEX[usize::from(byte >> 4)]));
        text.push(char::from(HEX[usize::from(byte & 0xf)]));
    }
    text
}

fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    let text = text.as_bytes();
    if text.len() != N * 2 {
        return None;
    }
    let mut out = [0u8; N];
    for (i, pair) in text.chunks(2).enumerate() {
        out[i] = digit(pair[0])? << 4 | digit(pair[1])?;
    }
    Some(out)
}

/// The sealing key from `passphrase`.
fn derive(
    passphrase: &Passphrase,
    salt: &[u8; 16],
    memory: u32,
    passes: u32,
    lanes: u32,
) -> Result<LessSafeKey, SecretsError> {
    let params = argon2::Params::new(memory, passes, lanes, Some(32))
        .map_err(|e| SecretsError::Kdf(e.to_string()))?;
    let argon = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; 32]);
    argon
        .hash_password_into(passphrase.0.as_bytes(), salt, key.as_mut())
        .map_err(|e| SecretsError::Kdf(e.to_string()))?;
    let unbound = UnboundKey::new(&AES_256_GCM, key.as_ref())
        .map_err(|_| SecretsError::Kdf("AES-256-GCM refused a 32-byte key".into()))?;
    Ok(LessSafeKey::new(unbound))
}

/// What the seal covers: the first three lines.
fn header(memory: u32, passes: u32, lanes: u32, salt: &[u8; 16]) -> String {
    format!(
        "{FORMAT}\nkdf argon2id {memory} {passes} {lanes}\nsalt {}\n",
        hex(salt)
    )
}

/// The text of a key file holding `master`, locked with `passphrase`.
fn seal(master: &[u8; 32], passphrase: &Passphrase) -> Result<Zeroizing<String>, SecretsError> {
    passphrase.check_new()?;
    let salt = random::<16>()?;
    let nonce = random::<NONCE_LEN>()?;
    let key = derive(passphrase, &salt, MEMORY_KIB, PASSES, LANES)?;
    let header = header(MEMORY_KIB, PASSES, LANES, &salt);
    let mut sealed = Zeroizing::new(master.to_vec());
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce),
        Aad::from(header.as_bytes()),
        &mut *sealed,
    )
    .map_err(|_| SecretsError::Kdf("sealing the master key failed".into()))?;
    Ok(Zeroizing::new(format!(
        "{header}nonce {}\nsealed {}\n",
        hex(&nonce),
        hex(&sealed)
    )))
}

/// Writes `text` to `path` as a new file only its owner may read, and makes sure it is on
/// disk. Never replaces a file.
fn write_new(path: &Path, text: &str) -> Result<(), SecretsError> {
    let io = |source| SecretsError::Io {
        path: path.to_owned(),
        source,
    };
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path).map_err(io)?;
    file.write_all(text.as_bytes()).map_err(io)?;
    file.sync_all().map_err(io)
}

/// Writes a new key file holding `master`. Refuses to replace one.
pub(super) fn create(
    path: &Path,
    master: &[u8; 32],
    passphrase: &Passphrase,
) -> Result<(), SecretsError> {
    write_new(path, &seal(master, passphrase)?)
}

/// Replaces the key file at `path` with one holding `master` under `passphrase`: the new
/// file is written beside it and renamed over it, so a crash leaves one or the other whole.
pub(super) fn replace(
    path: &Path,
    master: &[u8; 32],
    passphrase: &Passphrase,
) -> Result<(), SecretsError> {
    let text = seal(master, passphrase)?;
    let mut beside = path.as_os_str().to_owned();
    beside.push(".new");
    let beside = PathBuf::from(beside);
    // A file left by a crash during an earlier change holds no secret the old one lacks.
    if beside.exists() {
        std::fs::remove_file(&beside).map_err(|source| SecretsError::Io {
            path: beside.clone(),
            source,
        })?;
    }
    write_new(&beside, &text)?;
    std::fs::rename(&beside, path).map_err(|source| SecretsError::Io {
        path: path.to_owned(),
        source,
    })?;
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::File::open(dir)
            .and_then(|d| d.sync_all())
            .map_err(|source| SecretsError::Io {
                path: dir.to_owned(),
                source,
            })?;
    }
    Ok(())
}

/// Reads the master key from the key file at `path` with `passphrase`. On Unix, refuses a
/// file that anyone but its owner can read or write.
pub(super) fn open(
    path: &Path,
    passphrase: &Passphrase,
) -> Result<Zeroizing<[u8; 32]>, SecretsError> {
    let bad = |why: &str| SecretsError::BadMasterKey {
        path: path.to_owned(),
        why: why.to_owned(),
    };
    owner_only(path)?;
    let text =
        Zeroizing::new(
            std::fs::read_to_string(path).map_err(|source| SecretsError::Io {
                path: path.to_owned(),
                source,
            })?,
        );
    let rows: Vec<&str> = text.lines().collect();
    let [format, kdf, salt, nonce, sealed] = rows.as_slice() else {
        return Err(bad("not a Scribant master key file of five lines"));
    };
    if *format != FORMAT {
        return Err(bad(
            "not a version 2 master key file; make a new one with `scribant master-key create`",
        ));
    }
    let cost: Vec<u32> = match kdf.strip_prefix("kdf argon2id ") {
        Some(rest) => rest
            .split(' ')
            .map(str::parse)
            .collect::<Result<_, _>>()
            .map_err(|_| bad("its kdf line is not three numbers"))?,
        None => return Err(bad("its second line is not `kdf argon2id …`")),
    };
    let [memory, rounds, threads] = cost.as_slice() else {
        return Err(bad("its kdf line is not three numbers"));
    };
    if !MEMORY_RANGE.contains(memory)
        || !PASSES_RANGE.contains(rounds)
        || !LANES_RANGE.contains(threads)
    {
        return Err(bad("its kdf cost is outside what Scribant accepts"));
    }
    let field = |line: &'_ str, name: &str| line.strip_prefix(name).map(str::to_owned);
    let salt = field(salt, "salt ")
        .and_then(|s| unhex::<16>(&s))
        .ok_or_else(|| bad("its salt line is not 16 bytes of hex"))?;
    let nonce = field(nonce, "nonce ")
        .and_then(|s| unhex::<NONCE_LEN>(&s))
        .ok_or_else(|| bad("its nonce line is not 12 bytes of hex"))?;
    let mut sealed = Zeroizing::new(
        field(sealed, "sealed ")
            .and_then(|s| unhex::<48>(&s))
            .ok_or_else(|| bad("its sealed line is not 48 bytes of hex"))?,
    );
    let key = derive(passphrase, &salt, *memory, *rounds, *threads)?;
    let header = header(*memory, *rounds, *threads, &salt);
    let plain = key
        .open_in_place(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(header.as_bytes()),
            sealed.as_mut_slice(),
        )
        .map_err(|_| SecretsError::WrongPassphrase {
            path: path.to_owned(),
        })?;
    let mut master = Zeroizing::new([0u8; 32]);
    master.copy_from_slice(plain);
    Ok(master)
}
