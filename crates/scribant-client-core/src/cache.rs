//! The encrypted file cache (spec 5.11, decision 0031): files downloaded to this device, sealed
//! on disk so that a cache file reveals nothing without the account's keys.
//!
//! Each account has one random cache key, kept in its encrypted database, under the key in the
//! platform keystore: the same key hierarchy as the database (spec 5.11). Each entry is one
//! file, named by a random id:
//!
//! - a header: `CLC1` and a random 32-byte salt;
//! - the content in segments of 64 KiB (the last one shorter, and an empty file one empty
//!   segment), each sealed with AES-256-GCM under a key derived from the cache key and the
//!   salt with HKDF-SHA256.
//!
//! A segment's nonce is its index, with a flag on the last one, so segments cannot be reordered
//! or the file cut short unnoticed. Its additional data names the file, version and kind of
//! content, so an entry moved to stand for another does not open. A download cut off keeps its
//! whole segments, and resumes after them.

use std::fs::{File, OpenOptions};
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::ops::Range;
use std::path::Path;

use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::hkdf;
use scribant_model::ObjectId;
use sha2::{Digest as _, Sha256};
use zeroize::Zeroizing;

use crate::error::{ClientError, Result};

/// Plaintext bytes in each segment but the last.
pub const SEGMENT: usize = 64 * 1024;

/// The tag each sealed segment carries.
const TAG: usize = 16;

/// The header: magic and salt.
const MAGIC: &[u8; 4] = b"CLC1";
const SALT: usize = 32;
const HEADER: usize = MAGIC.len() + SALT;

/// What the derived key and each segment's additional data are bound to.
const CONTEXT: &[u8] = b"coldline-cache-v1\0";

fn storage(error: impl std::fmt::Display) -> ClientError {
    ClientError::Storage(format!("the file cache: {error}"))
}

fn u64_of(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// Which of a version's blobs: its content, its thumbnail, or its preview, a PDF of an Office
/// file (decision 0110).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Rendition {
    /// What was uploaded.
    Content,
    /// Its thumbnail.
    Thumbnail,
    /// Its preview.
    Preview,
}

impl Rendition {
    /// As stored, and bound into the entry's encryption: the content and thumbnail keep the
    /// values they had as a flag.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Content => 0,
            Self::Thumbnail => 1,
            Self::Preview => 2,
        }
    }

    /// The rendition stored as `code`.
    #[must_use]
    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Content),
            1 => Some(Self::Thumbnail),
            2 => Some(Self::Preview),
            _ => None,
        }
    }
}

/// What an entry holds: one version of a file, or its thumbnail or preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EntryKind {
    /// The file.
    pub file: ObjectId,
    /// The version.
    pub version: u32,
    /// Which of the version's blobs.
    pub rendition: Rendition,
}

impl EntryKind {
    fn aad(self) -> Vec<u8> {
        let mut aad = CONTEXT.to_vec();
        aad.extend_from_slice(self.file.as_uuid().as_bytes());
        aad.extend_from_slice(&self.version.to_be_bytes());
        aad.push(self.rendition.code());
        aad
    }
}

/// An account's cache key.
pub struct CacheKey(Zeroizing<[u8; 32]>);

impl std::fmt::Debug for CacheKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CacheKey(…)")
    }
}

impl CacheKey {
    /// A new random key.
    ///
    /// # Errors
    /// If there is no randomness.
    pub fn generate() -> Result<Self> {
        let mut key = Zeroizing::new([0u8; 32]);
        getrandom::fill(key.as_mut()).map_err(|e| ClientError::Random(e.to_string()))?;
        Ok(Self(key))
    }

    /// The key from its bytes, as the database keeps them.
    ///
    /// # Errors
    /// If there are not 32 of them.
    pub fn from_slice(bytes: &[u8]) -> Result<Self> {
        let key: [u8; 32] = bytes
            .try_into()
            .map_err(|_| storage("the cache key is not 32 bytes"))?;
        Ok(Self(Zeroizing::new(key)))
    }

    /// Its bytes, to keep in the database.
    #[must_use]
    pub fn bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// The key for an entry with `salt`.
    fn entry_key(&self, salt: &[u8]) -> Result<LessSafeKey> {
        struct Len;
        impl hkdf::KeyType for Len {
            fn len(&self) -> usize {
                32
            }
        }
        let mut bytes = Zeroizing::new([0u8; 32]);
        hkdf::Salt::new(hkdf::HKDF_SHA256, salt)
            .extract(self.0.as_slice())
            .expand(&[CONTEXT], Len)
            .and_then(|okm| okm.fill(bytes.as_mut()))
            .map_err(|_| storage("deriving an entry's key"))?;
        let key = UnboundKey::new(&AES_256_GCM, bytes.as_slice())
            .map_err(|_| storage("AES-256-GCM refused a 32-byte key"))?;
        Ok(LessSafeKey::new(key))
    }
}

/// How many segments `size` bytes take: always at least one.
#[must_use]
pub fn segments(size: u64) -> u64 {
    size.div_ceil(u64_of(SEGMENT)).max(1)
}

fn nonce(index: u64, last: bool) -> Nonce {
    let mut n = [0u8; NONCE_LEN];
    n[0] = u8::from(last);
    n[4..].copy_from_slice(&index.to_be_bytes());
    Nonce::assume_unique_for_key(n)
}

/// Where segment `index` starts in the file, and its plaintext length.
fn segment_span(size: u64, index: u64) -> (u64, usize) {
    let start = u64_of(HEADER) + index * u64_of(SEGMENT + TAG);
    let plain = size
        .saturating_sub(index * u64_of(SEGMENT))
        .min(u64_of(SEGMENT));
    (start, usize::try_from(plain).unwrap_or(SEGMENT))
}

fn read_header(file: &mut File) -> Result<[u8; SALT]> {
    let mut header = [0u8; HEADER];
    file.seek(SeekFrom::Start(0)).map_err(storage)?;
    file.read_exact(&mut header).map_err(storage)?;
    if &header[..MAGIC.len()] != MAGIC {
        return Err(storage("an entry without its header"));
    }
    let mut salt = [0u8; SALT];
    salt.copy_from_slice(&header[MAGIC.len()..]);
    Ok(salt)
}

fn open_segment(
    file: &mut File,
    key: &LessSafeKey,
    aad: &[u8],
    size: u64,
    index: u64,
) -> Result<Vec<u8>> {
    let (start, plain) = segment_span(size, index);
    let mut sealed = vec![0u8; plain + TAG];
    file.seek(SeekFrom::Start(start)).map_err(storage)?;
    file.read_exact(&mut sealed).map_err(storage)?;
    let last = index + 1 == segments(size);
    let opened = key
        .open_in_place(nonce(index, last), Aad::from(aad), &mut sealed)
        .map_err(|_| storage("a damaged entry"))?;
    let len = opened.len();
    sealed.truncate(len);
    Ok(sealed)
}

/// Writes an entry as its content arrives, and resumes one cut off.
pub struct Writer {
    file: File,
    key: LessSafeKey,
    aad: Vec<u8>,
    size: u64,
    /// Segments sealed and written.
    sealed: u64,
    /// Plaintext waiting for a whole segment.
    buffer: Zeroizing<Vec<u8>>,
    hash: Sha256,
}

impl Writer {
    /// Opens the entry at `path` for `kind`, of `size` bytes, to write: a new one, or one cut
    /// off, whose whole segments are kept (and read back, to check them and hash them) but for
    /// the last, which is always written again.
    ///
    /// # Errors
    /// If the file cannot be read or written, or what it holds is damaged.
    pub fn open(path: &Path, key: &CacheKey, kind: EntryKind, size: u64) -> Result<Self> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(storage)?;
        let len = file.metadata().map_err(storage)?.len();
        let aad = kind.aad();
        let mut hash = Sha256::new();
        let (salt, sealed) = if len >= u64_of(HEADER) {
            let salt = read_header(&mut file)?;
            let whole = (len - u64_of(HEADER)) / u64_of(SEGMENT + TAG);
            (salt, whole.min(segments(size) - 1))
        } else {
            let mut salt = [0u8; SALT];
            getrandom::fill(&mut salt).map_err(|e| ClientError::Random(e.to_string()))?;
            file.set_len(0).map_err(storage)?;
            file.seek(SeekFrom::Start(0)).map_err(storage)?;
            file.write_all(MAGIC).map_err(storage)?;
            file.write_all(&salt).map_err(storage)?;
            (salt, 0)
        };
        let entry_key = key.entry_key(&salt)?;
        for index in 0..sealed {
            let plain = Zeroizing::new(open_segment(&mut file, &entry_key, &aad, size, index)?);
            hash.update(plain.as_slice());
        }
        let end = u64_of(HEADER) + sealed * u64_of(SEGMENT + TAG);
        file.set_len(end).map_err(storage)?;
        file.seek(SeekFrom::Start(end)).map_err(storage)?;
        Ok(Self {
            file,
            key: entry_key,
            aad,
            size,
            sealed,
            buffer: Zeroizing::new(Vec::with_capacity(SEGMENT)),
            hash,
        })
    }

    /// The plaintext offset to resume from.
    #[must_use]
    pub fn offset(&self) -> u64 {
        self.sealed * u64_of(SEGMENT) + u64_of(self.buffer.len())
    }

    fn seal(&mut self, len: usize, last: bool) -> Result<()> {
        let mut segment: Vec<u8> = self.buffer.drain(..len).collect();
        self.hash.update(&segment);
        self.key
            .seal_in_place_append_tag(
                nonce(self.sealed, last),
                Aad::from(self.aad.as_slice()),
                &mut segment,
            )
            .map_err(|_| storage("sealing a segment"))?;
        self.file.write_all(&segment).map_err(storage)?;
        self.sealed += 1;
        Ok(())
    }

    /// Adds the next bytes of the content.
    ///
    /// # Errors
    /// If they go past its size, or the file cannot be written.
    pub fn write(&mut self, data: &[u8]) -> Result<()> {
        if self.offset() + u64_of(data.len()) > self.size {
            return Err(ClientError::Protocol(
                "a download is longer than its file".into(),
            ));
        }
        self.buffer.extend_from_slice(data);
        // The last segment waits for `finish`, which flags it.
        while self.buffer.len() >= SEGMENT && self.sealed + 1 < segments(self.size) {
            self.seal(SEGMENT, false)?;
        }
        Ok(())
    }

    /// Seals the last segment, and returns the content's SHA-256.
    ///
    /// # Errors
    /// If the content is shorter than its size, or the file cannot be written.
    pub fn finish(mut self) -> Result<[u8; 32]> {
        if self.offset() != self.size {
            return Err(ClientError::Protocol(
                "a download ended before its file did".into(),
            ));
        }
        let len = self.buffer.len();
        self.seal(len, true)?;
        self.file.sync_all().map_err(storage)?;
        Ok(self.hash.finalize().into())
    }
}

/// Reads `range` of a complete entry at `path`.
///
/// # Errors
/// If the file cannot be read, or what it holds is damaged or not the entry for `kind`.
pub fn read(
    path: &Path,
    key: &CacheKey,
    kind: EntryKind,
    size: u64,
    range: Range<u64>,
) -> Result<Vec<u8>> {
    if range.start > range.end || range.end > size {
        return Err(storage("a range outside the entry"));
    }
    let mut file = File::open(path).map_err(storage)?;
    let salt = read_header(&mut file)?;
    let entry_key = key.entry_key(&salt)?;
    let aad = kind.aad();
    let mut out = Vec::with_capacity(usize::try_from(range.end - range.start).unwrap_or(0));
    if range.start == range.end {
        // Nothing to return, but an entry that does not open is still an error.
        let index = range.start.min(size.saturating_sub(1)) / u64_of(SEGMENT);
        open_segment(&mut file, &entry_key, &aad, size, index)?;
        return Ok(out);
    }
    let segment = u64_of(SEGMENT);
    let first = range.start / segment;
    let last = (range.end - 1) / segment;
    for index in first..=last {
        let plain = Zeroizing::new(open_segment(&mut file, &entry_key, &aad, size, index)?);
        let base = index * segment;
        let from = usize::try_from(range.start.saturating_sub(base)).unwrap_or(0);
        let to = usize::try_from((range.end - base).min(u64_of(plain.len()))).unwrap_or(0);
        out.extend_from_slice(&plain[from..to]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use proptest::prelude::*;

    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "scribant-cache-{}-{name}-{}",
            std::process::id(),
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn content(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 13 % 251).to_le_bytes()[0]).collect()
    }

    fn kind() -> EntryKind {
        EntryKind {
            file: ObjectId::generate(),
            version: 1,
            rendition: Rendition::Content,
        }
    }

    fn write_all(path: &Path, key: &CacheKey, kind: EntryKind, body: &[u8]) -> [u8; 32] {
        let mut w = Writer::open(path, key, kind, u64_of(body.len())).unwrap();
        for chunk in body.chunks(10_000) {
            w.write(chunk).unwrap();
        }
        w.finish().unwrap()
    }

    #[test]
    fn an_entry_reads_back_and_reveals_nothing() {
        let d = dir("roundtrip");
        let key = CacheKey::generate().unwrap();
        for n in [0, 1, SEGMENT - 1, SEGMENT, SEGMENT + 1, 3 * SEGMENT + 17] {
            let path = d.join(format!("{n}"));
            let body = content(n);
            let k = kind();
            let hash = write_all(&path, &key, k, &body);
            assert_eq!(hash, <[u8; 32]>::from(Sha256::digest(&body)));
            let size = u64_of(n);
            assert_eq!(read(&path, &key, k, size, 0..size).unwrap(), body);
            let on_disk = std::fs::read(&path).unwrap();
            if n >= 32 {
                assert!(!on_disk.windows(32).any(|w| w == &body[..32]));
            }
            // Another key, another entry's identity, or damage anywhere: nothing opens.
            let other = CacheKey::generate().unwrap();
            assert!(read(&path, &other, k, size, 0..size).is_err());
            assert!(read(&path, &key, kind(), size, 0..size).is_err());
            for at in [0, HEADER, on_disk.len() - 1] {
                let mut damaged = on_disk.clone();
                damaged[at] ^= 1;
                std::fs::write(&path, &damaged).unwrap();
                assert!(read(&path, &key, k, size, 0..size).is_err(), "byte {at}");
            }
            // Cut short: the last segment is gone, which its flag shows.
            if n > SEGMENT {
                let (start, _) = segment_span(size, segments(size) - 1);
                std::fs::write(&path, &on_disk[..usize::try_from(start).unwrap()]).unwrap();
                assert!(read(&path, &key, k, size, 0..size).is_err());
            }
        }
    }

    #[test]
    fn a_download_cut_off_resumes_after_its_whole_segments() {
        let d = dir("resume");
        let key = CacheKey::generate().unwrap();
        let k = kind();
        let body = content(4 * SEGMENT + 100);
        let size = u64_of(body.len());
        let path = d.join("entry");
        let mut w = Writer::open(&path, &key, k, size).unwrap();
        w.write(&body[..2 * SEGMENT + 500]).unwrap();
        drop(w);
        let mut w = Writer::open(&path, &key, k, size).unwrap();
        assert_eq!(w.offset(), u64_of(2 * SEGMENT));
        let from = usize::try_from(w.offset()).unwrap();
        w.write(&body[from..]).unwrap();
        let hash = w.finish().unwrap();
        assert_eq!(hash, <[u8; 32]>::from(Sha256::digest(&body)));
        assert_eq!(read(&path, &key, k, size, 0..size).unwrap(), body);
        // Finished, then opened again: the last segment is written again, not added to.
        let w = Writer::open(&path, &key, k, size).unwrap();
        assert_eq!(w.offset(), u64_of(4 * SEGMENT));
        // Too much is refused.
        let mut w = Writer::open(&d.join("long"), &key, k, 3).unwrap();
        assert!(w.write(b"four").is_err());
        assert!(
            Writer::open(&d.join("short"), &key, k, 3)
                .unwrap()
                .finish()
                .is_err()
        );
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]
        #[test]
        fn any_range_reads_its_bytes(n in 0usize..(3 * SEGMENT), a in any::<u64>(), b in any::<u64>()) {
            let d = dir("ranges");
            let key = CacheKey::generate().unwrap();
            let k = kind();
            let body = content(n);
            let path = d.join("entry");
            write_all(&path, &key, k, &body);
            let size = u64_of(n);
            let (a, b) = if size == 0 { (0, 0) } else { (a % (size + 1), b % (size + 1)) };
            let range = a.min(b)..a.max(b);
            let got = read(&path, &key, k, size, range.clone()).unwrap();
            prop_assert_eq!(
                got,
                body[usize::try_from(range.start).unwrap()..usize::try_from(range.end).unwrap()].to_vec()
            );
            let _ = std::fs::remove_dir_all(&d);
        }
    }
}
