//! Keys and the blob format (spec 6.5, decision 0031).
//!
//! Each blob has its own random data key, stored wrapped by the org key. A blob is stored as
//! parts of at most [`PART_SIZE`] bytes, one per uploaded chunk. Each part is written with a
//! fresh random salt, from which its own key is derived, so writing a part twice (a retried
//! chunk) never reuses a key and nonce. Inside a part, the plaintext is sealed in segments of
//! [`SEGMENT_SIZE`] with AES-256-GCM, so a range is read by opening only the segments it
//! covers. Each segment's nonce counts its place and marks the last one, and the associated
//! data names the blob and the part, so segments cannot be reordered, cut short or moved
//! between parts or blobs without failing to open.
//!
//! ```text
//! part    = magic "CLB1" | salt (32 bytes) | segment*
//! segment = AES-256-GCM(part key, nonce = last flag | 0 0 0 | index (u64 BE), aad, plaintext)
//! part key = HKDF-SHA256(salt, data key, "coldline-blob-part-v1")
//! aad     = "coldline-blob-v1\0" | blob id (16 bytes) | part number (u32 BE)
//! ```
//!
//! Other secrets an org keeps, such as its mail domains' DKIM keys (spec 6.8), are sealed
//! directly under the org key, each for a purpose and bound to the thing it belongs to:
//!
//! ```text
//! sealed = version 1 | nonce (12 bytes) | AES-256-GCM(org key, nonce, aad, secret)
//! aad    = "coldline-org-secret-v1\0" | org id (16 bytes) | purpose length (u8) | purpose
//!          | bound id (16 bytes)
//! ```

use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::hkdf;
use uuid::Uuid;
use zeroize::{Zeroize, Zeroizing};

use crate::error::FilesError;

/// The most plaintext in one part: the size of an uploaded chunk (spec 5.9).
pub const PART_SIZE: usize = 8 * 1024 * 1024;

/// The plaintext in one sealed segment.
pub const SEGMENT_SIZE: usize = 64 * 1024;

/// The bytes a segment's tag adds.
pub const TAG_LEN: usize = 16;

/// The magic number at the start of every part.
const MAGIC: &[u8; 4] = b"CLB1";

/// The salt each part is written with.
const SALT_LEN: usize = 32;

/// The bytes before a part's first segment.
pub const HEADER_LEN: usize = MAGIC.len() + SALT_LEN;

/// What a part's associated data starts with.
const PART_CONTEXT: &[u8] = b"coldline-blob-v1\0";

/// What a part's key is derived for.
const PART_INFO: &[u8] = b"coldline-blob-part-v1";

/// What a wrapped data key's associated data starts with.
const DATA_KEY_CONTEXT: &[u8] = b"coldline-data-key-v1\0";

/// The version byte of a wrapped data key.
const WRAPPED_V1: u8 = 1;

/// The length of a wrapped data key: version, nonce, key and tag.
pub const WRAPPED_LEN: usize = 1 + NONCE_LEN + 32 + TAG_LEN;

/// What a sealed secret's associated data starts with.
const SECRET_CONTEXT: &[u8] = b"coldline-org-secret-v1\0";

/// The version byte of a sealed secret.
const SECRET_V1: u8 = 1;

/// The longest purpose a secret is sealed for.
pub const MAX_PURPOSE: usize = 64;

/// The most a sealed secret holds.
pub const MAX_SECRET: usize = 64 * 1024;

fn random<const N: usize>() -> Result<Zeroizing<[u8; N]>, FilesError> {
    let mut bytes = Zeroizing::new([0u8; N]);
    getrandom::fill(bytes.as_mut()).map_err(|e| FilesError::Random(e.to_string()))?;
    Ok(bytes)
}

fn aes(key: &[u8; 32]) -> Result<LessSafeKey, FilesError> {
    UnboundKey::new(&AES_256_GCM, key)
        .map(LessSafeKey::new)
        .map_err(|_| FilesError::Crypto("a key of the wrong length"))
}

/// An org's key for its files (spec 6.5): unwrapped in memory only while the server runs, and
/// cleared when dropped.
pub struct OrgKey {
    bytes: Zeroizing<[u8; 32]>,
    version: u32,
}

impl std::fmt::Debug for OrgKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "OrgKey(version {}, …)", self.version)
    }
}

impl OrgKey {
    /// An org key from its bytes and the version it is stored under.
    #[must_use]
    pub fn from_bytes(mut bytes: [u8; 32], version: u32) -> Self {
        let key = Self {
            bytes: Zeroizing::new(bytes),
            version,
        };
        bytes.zeroize();
        key
    }

    /// A new random org key.
    ///
    /// # Errors
    /// If there is no randomness.
    pub fn generate(version: u32) -> Result<Self, FilesError> {
        Ok(Self {
            bytes: random::<32>()?,
            version,
        })
    }

    /// The key's bytes, for sealing it with the master key.
    #[must_use]
    pub fn bytes(&self) -> &[u8; 32] {
        &self.bytes
    }

    /// The version it is stored under.
    #[must_use]
    pub const fn version(&self) -> u32 {
        self.version
    }

    fn aad(org: Uuid, blob: Uuid) -> Vec<u8> {
        let mut aad = DATA_KEY_CONTEXT.to_vec();
        aad.extend_from_slice(org.as_bytes());
        aad.extend_from_slice(blob.as_bytes());
        aad
    }

    /// Wraps `key`, the data key of `blob` in `org`, bound to both.
    ///
    /// # Errors
    /// If there is no randomness.
    pub fn wrap(&self, org: Uuid, blob: Uuid, key: &DataKey) -> Result<Vec<u8>, FilesError> {
        let nonce = random::<NONCE_LEN>()?;
        let mut buffer = key.bytes.to_vec();
        aes(&self.bytes)?
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(*nonce),
                Aad::from(Self::aad(org, blob)),
                &mut buffer,
            )
            .map_err(|_| FilesError::Crypto("wrapping a data key failed"))?;
        let mut wrapped = Vec::with_capacity(WRAPPED_LEN);
        wrapped.push(WRAPPED_V1);
        wrapped.extend_from_slice(nonce.as_ref());
        wrapped.extend_from_slice(&buffer);
        buffer.zeroize();
        Ok(wrapped)
    }

    fn secret_aad(org: Uuid, purpose: &str, bound: Uuid) -> Result<Vec<u8>, FilesError> {
        let len = u8::try_from(purpose.len())
            .ok()
            .filter(|&n| n > 0 && usize::from(n) <= MAX_PURPOSE)
            .ok_or_else(|| {
                FilesError::Invalid(format!("a purpose takes 1 to {MAX_PURPOSE} bytes"))
            })?;
        let mut aad = SECRET_CONTEXT.to_vec();
        aad.extend_from_slice(org.as_bytes());
        aad.push(len);
        aad.extend_from_slice(purpose.as_bytes());
        aad.extend_from_slice(bound.as_bytes());
        Ok(aad)
    }

    /// Seals `secret`, which `org` keeps for `purpose`, bound to `bound`: the thing it belongs
    /// to, such as a mail domain for its DKIM key. It opens only for the same org, purpose and
    /// thing, under this key.
    ///
    /// # Errors
    /// If the purpose or secret is too long or empty, or there is no randomness.
    pub fn seal_secret(
        &self,
        org: Uuid,
        purpose: &str,
        bound: Uuid,
        secret: &[u8],
    ) -> Result<Vec<u8>, FilesError> {
        if secret.is_empty() || secret.len() > MAX_SECRET {
            return Err(FilesError::Invalid(format!(
                "a secret takes 1 to {MAX_SECRET} bytes"
            )));
        }
        let aad = Self::secret_aad(org, purpose, bound)?;
        let nonce = random::<NONCE_LEN>()?;
        let mut buffer = Zeroizing::new(secret.to_vec());
        let tag = aes(&self.bytes)?
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(*nonce),
                Aad::from(aad),
                buffer.as_mut_slice(),
            )
            .map_err(|_| FilesError::Crypto("sealing a secret failed"))?;
        let mut sealed = Vec::with_capacity(1 + NONCE_LEN + secret.len() + TAG_LEN);
        sealed.push(SECRET_V1);
        sealed.extend_from_slice(nonce.as_ref());
        sealed.extend_from_slice(&buffer);
        sealed.extend_from_slice(tag.as_ref());
        Ok(sealed)
    }

    /// Opens a secret [`OrgKey::seal_secret`] sealed for the same org, purpose and thing. The
    /// secret is cleared from memory when dropped.
    ///
    /// # Errors
    /// [`FilesError::Crypto`] if it does not open: another key, org, purpose or thing, or
    /// damage.
    pub fn open_secret(
        &self,
        org: Uuid,
        purpose: &str,
        bound: Uuid,
        sealed: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, FilesError> {
        if sealed.len() <= 1 + NONCE_LEN + TAG_LEN || sealed[0] != SECRET_V1 {
            return Err(FilesError::Crypto("a malformed sealed secret"));
        }
        let aad = Self::secret_aad(org, purpose, bound)?;
        let nonce: [u8; NONCE_LEN] = sealed[1..=NONCE_LEN]
            .try_into()
            .map_err(|_| FilesError::Crypto("a malformed sealed secret"))?;
        let mut buffer = Zeroizing::new(sealed[1 + NONCE_LEN..].to_vec());
        let len = aes(&self.bytes)?
            .open_in_place(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(aad),
                buffer.as_mut_slice(),
            )
            .map_err(|_| FilesError::Crypto("a secret that does not open with this org key"))?
            .len();
        buffer.truncate(len);
        Ok(buffer)
    }

    /// Opens a data key [`OrgKey::wrap`] wrapped for the same org and blob.
    ///
    /// # Errors
    /// [`FilesError::Crypto`] if it does not open: another key, org or blob, or damage.
    pub fn unwrap(&self, org: Uuid, blob: Uuid, wrapped: &[u8]) -> Result<DataKey, FilesError> {
        if wrapped.len() != WRAPPED_LEN || wrapped[0] != WRAPPED_V1 {
            return Err(FilesError::Crypto("a malformed wrapped data key"));
        }
        let nonce: [u8; NONCE_LEN] = wrapped[1..=NONCE_LEN]
            .try_into()
            .map_err(|_| FilesError::Crypto("a malformed wrapped data key"))?;
        let mut buffer = Zeroizing::new(wrapped[1 + NONCE_LEN..].to_vec());
        let plain = aes(&self.bytes)?
            .open_in_place(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(Self::aad(org, blob)),
                &mut buffer,
            )
            .map_err(|_| FilesError::Crypto("a data key that does not open with this org key"))?;
        let bytes: [u8; 32] = plain
            .try_into()
            .map_err(|_| FilesError::Crypto("a data key of the wrong length"))?;
        Ok(DataKey {
            bytes: Zeroizing::new(bytes),
        })
    }
}

/// One blob's own key, cleared when dropped.
pub struct DataKey {
    bytes: Zeroizing<[u8; 32]>,
}

impl DataKey {
    /// A data key from its bytes, for keys made elsewhere, and for fuzzing.
    #[must_use]
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self {
            bytes: Zeroizing::new(bytes),
        }
    }
}

impl std::fmt::Debug for DataKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DataKey(…)")
    }
}

/// HKDF output of exactly 32 bytes.
struct Len32;

impl hkdf::KeyType for Len32 {
    fn len(&self) -> usize {
        32
    }
}

impl DataKey {
    /// A new random data key.
    ///
    /// # Errors
    /// If there is no randomness.
    pub fn generate() -> Result<Self, FilesError> {
        Ok(Self {
            bytes: random::<32>()?,
        })
    }

    fn part_key(&self, salt: &[u8]) -> Result<LessSafeKey, FilesError> {
        let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(self.bytes.as_ref());
        let okm = prk
            .expand(&[PART_INFO], Len32)
            .map_err(|_| FilesError::Crypto("deriving a part key failed"))?;
        let mut key = Zeroizing::new([0u8; 32]);
        okm.fill(key.as_mut())
            .map_err(|_| FilesError::Crypto("deriving a part key failed"))?;
        aes(&key)
    }
}

fn part_aad(blob: Uuid, part: u32) -> Vec<u8> {
    let mut aad = PART_CONTEXT.to_vec();
    aad.extend_from_slice(blob.as_bytes());
    aad.extend_from_slice(&part.to_be_bytes());
    aad
}

fn segment_nonce(index: u64, last: bool) -> Nonce {
    let mut nonce = [0u8; NONCE_LEN];
    nonce[0] = u8::from(last);
    nonce[4..].copy_from_slice(&index.to_be_bytes());
    Nonce::assume_unique_for_key(nonce)
}

/// The number of segments a part of `plain_len` bytes is sealed in: at least one, so that an
/// empty part still proves it is whole.
#[must_use]
pub const fn segments_in(plain_len: usize) -> usize {
    if plain_len == 0 {
        1
    } else {
        plain_len.div_ceil(SEGMENT_SIZE)
    }
}

/// The stored size of a part of `plain_len` bytes.
#[must_use]
pub const fn sealed_len(plain_len: usize) -> usize {
    HEADER_LEN + plain_len + segments_in(plain_len) * TAG_LEN
}

/// Seals `plain`, part `part` of `blob`, with a fresh salt.
///
/// # Errors
/// If the part is too large or there is no randomness.
pub fn seal_part(
    key: &DataKey,
    blob: Uuid,
    part: u32,
    plain: &[u8],
) -> Result<Vec<u8>, FilesError> {
    if plain.len() > PART_SIZE {
        return Err(FilesError::Invalid(format!(
            "a part holds at most {PART_SIZE} bytes"
        )));
    }
    let salt = random::<SALT_LEN>()?;
    let part_key = key.part_key(salt.as_ref())?;
    let aad = part_aad(blob, part);
    let count = segments_in(plain.len());
    let mut out = Vec::with_capacity(sealed_len(plain.len()));
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(salt.as_ref());
    for index in 0..count {
        let start = index * SEGMENT_SIZE;
        let end = (start + SEGMENT_SIZE).min(plain.len());
        let at = out.len();
        out.extend_from_slice(&plain[start..end]);
        let tag = part_key
            .seal_in_place_separate_tag(
                segment_nonce(index as u64, index + 1 == count),
                Aad::from(&aad),
                &mut out[at..],
            )
            .map_err(|_| FilesError::Crypto("sealing a segment failed"))?;
        out.extend_from_slice(tag.as_ref());
    }
    Ok(out)
}

/// The salt from a part's header, after checking its magic number.
///
/// # Errors
/// [`FilesError::Crypto`] if the header is not a part's.
pub fn part_salt(header: &[u8]) -> Result<[u8; SALT_LEN], FilesError> {
    if header.len() < HEADER_LEN || &header[..MAGIC.len()] != MAGIC {
        return Err(FilesError::Crypto("not a blob part"));
    }
    header[MAGIC.len()..HEADER_LEN]
        .try_into()
        .map_err(|_| FilesError::Crypto("not a blob part"))
}

/// Opens part `part` of `blob`, whole, which must hold `plain_len` bytes.
///
/// # Errors
/// [`FilesError::Crypto`] if anything about it is wrong.
pub fn open_part(
    key: &DataKey,
    blob: Uuid,
    part: u32,
    plain_len: usize,
    sealed: &[u8],
) -> Result<Vec<u8>, FilesError> {
    if sealed.len() != sealed_len(plain_len) {
        return Err(FilesError::Crypto("a part of the wrong length"));
    }
    let salt = part_salt(sealed)?;
    open_segments(key, blob, part, &salt, plain_len, 0, &sealed[HEADER_LEN..])
}

/// Where segments `first..=last` of a part lie in its stored form.
#[must_use]
pub const fn segment_span(plain_len: usize, first: usize, last: usize) -> (usize, usize) {
    let start = HEADER_LEN + first * (SEGMENT_SIZE + TAG_LEN);
    let end_plain = if (last + 1) * SEGMENT_SIZE < plain_len {
        (last + 1) * SEGMENT_SIZE
    } else {
        plain_len
    };
    let end = HEADER_LEN + end_plain + (last + 1) * TAG_LEN;
    (start, end)
}

/// Opens the consecutive segments in `sealed`, starting with segment `first` of a part of
/// `plain_len` bytes, and returns their plaintext.
///
/// # Errors
/// [`FilesError::Crypto`] if any segment does not open, or the bytes do not end on a segment.
pub fn open_segments(
    key: &DataKey,
    blob: Uuid,
    part: u32,
    salt: &[u8; SALT_LEN],
    plain_len: usize,
    first: usize,
    sealed: &[u8],
) -> Result<Vec<u8>, FilesError> {
    let part_key = key.part_key(salt)?;
    let aad = part_aad(blob, part);
    let count = segments_in(plain_len);
    let mut out = Vec::with_capacity(sealed.len());
    let mut rest = sealed;
    let mut index = first;
    while !rest.is_empty() {
        if index >= count {
            return Err(FilesError::Crypto("more segments than the part holds"));
        }
        let plain = (plain_len - (index * SEGMENT_SIZE).min(plain_len)).min(SEGMENT_SIZE);
        let take = plain + TAG_LEN;
        if rest.len() < take {
            return Err(FilesError::Crypto("a segment cut short"));
        }
        let mut buffer = rest[..take].to_vec();
        let opened = part_key
            .open_in_place(
                segment_nonce(index as u64, index + 1 == count),
                Aad::from(&aad),
                &mut buffer,
            )
            .map_err(|_| FilesError::Crypto("a segment that does not open"))?;
        out.extend_from_slice(opened);
        rest = &rest[take..];
        index += 1;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

    use proptest::prelude::*;

    use super::*;

    fn parts(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251).to_le_bytes()[0]).collect()
    }

    #[test]
    fn a_data_key_opens_only_for_its_org_blob_and_key() {
        let org_key = OrgKey::generate(1).unwrap();
        let (org, blob) = (Uuid::now_v7(), Uuid::now_v7());
        let data = DataKey::generate().unwrap();
        let wrapped = org_key.wrap(org, blob, &data).unwrap();
        assert_eq!(wrapped.len(), WRAPPED_LEN);
        assert!(!wrapped.windows(32).any(|w| w == data.bytes.as_slice()));
        let opened = org_key.unwrap(org, blob, &wrapped).unwrap();
        assert_eq!(*opened.bytes, *data.bytes);
        assert!(org_key.unwrap(Uuid::now_v7(), blob, &wrapped).is_err());
        assert!(org_key.unwrap(org, Uuid::now_v7(), &wrapped).is_err());
        assert!(
            OrgKey::generate(2)
                .unwrap()
                .unwrap(org, blob, &wrapped)
                .is_err()
        );
        let mut damaged = wrapped.clone();
        damaged[20] ^= 1;
        assert!(org_key.unwrap(org, blob, &damaged).is_err());
    }

    #[test]
    fn a_secret_opens_only_for_its_org_purpose_thing_and_key() {
        let key = OrgKey::generate(1).unwrap();
        let (org, thing) = (Uuid::now_v7(), Uuid::now_v7());
        let secret = parts(1200);
        let sealed = key.seal_secret(org, "dkim", thing, &secret).unwrap();
        assert_eq!(sealed.len(), 1 + NONCE_LEN + secret.len() + TAG_LEN);
        assert!(!sealed.windows(32).any(|w| w == &secret[..32]));
        assert_eq!(
            *key.open_secret(org, "dkim", thing, &sealed).unwrap(),
            secret
        );
        // Sealing twice never repeats the ciphertext.
        assert_ne!(
            sealed,
            key.seal_secret(org, "dkim", thing, &secret).unwrap()
        );
        assert!(
            key.open_secret(Uuid::now_v7(), "dkim", thing, &sealed)
                .is_err()
        );
        assert!(key.open_secret(org, "dkin", thing, &sealed).is_err());
        assert!(
            key.open_secret(org, "dkim", Uuid::now_v7(), &sealed)
                .is_err()
        );
        assert!(
            OrgKey::generate(1)
                .unwrap()
                .open_secret(org, "dkim", thing, &sealed)
                .is_err()
        );
        // A data key wrapped for the same ids is not a secret, and the other way round.
        let data = DataKey::generate().unwrap();
        let wrapped = key.wrap(org, thing, &data).unwrap();
        assert!(key.open_secret(org, "dkim", thing, &wrapped).is_err());
        assert!(key.unwrap(org, thing, &sealed).is_err());
        for at in [0, 5, sealed.len() - 1] {
            let mut damaged = sealed.clone();
            damaged[at] ^= 1;
            assert!(
                key.open_secret(org, "dkim", thing, &damaged).is_err(),
                "{at}"
            );
        }
        assert!(key.open_secret(org, "dkim", thing, &sealed[..20]).is_err());
        assert!(key.open_secret(org, "dkim", thing, &[]).is_err());
    }

    #[test]
    fn secrets_and_purposes_have_limits() {
        let key = OrgKey::generate(1).unwrap();
        let (org, thing) = (Uuid::now_v7(), Uuid::now_v7());
        assert!(key.seal_secret(org, "", thing, b"x").is_err());
        assert!(
            key.seal_secret(org, &"p".repeat(MAX_PURPOSE + 1), thing, b"x")
                .is_err()
        );
        assert!(key.seal_secret(org, "dkim", thing, b"").is_err());
        assert!(
            key.seal_secret(org, "dkim", thing, &vec![0; MAX_SECRET + 1])
                .is_err()
        );
        let longest = "p".repeat(MAX_PURPOSE);
        let sealed = key.seal_secret(org, &longest, thing, b"x").unwrap();
        assert_eq!(
            *key.open_secret(org, &longest, thing, &sealed).unwrap(),
            b"x"
        );
    }

    #[test]
    fn a_part_opens_whole_and_hides_its_plaintext() {
        let key = DataKey::generate().unwrap();
        let blob = Uuid::now_v7();
        for len in [
            0,
            1,
            SEGMENT_SIZE - 1,
            SEGMENT_SIZE,
            SEGMENT_SIZE + 1,
            300_000,
        ] {
            let plain = parts(len);
            let sealed = seal_part(&key, blob, 3, &plain).unwrap();
            assert_eq!(sealed.len(), sealed_len(len));
            assert_eq!(open_part(&key, blob, 3, len, &sealed).unwrap(), plain);
            if len >= 64 {
                assert!(!sealed.windows(64).any(|w| w == &plain[..64]));
            }
        }
    }

    #[test]
    fn writing_a_part_twice_never_repeats_its_ciphertext() {
        let key = DataKey::generate().unwrap();
        let blob = Uuid::now_v7();
        let plain = parts(1000);
        let a = seal_part(&key, blob, 0, &plain).unwrap();
        let b = seal_part(&key, blob, 0, &plain).unwrap();
        assert_ne!(a[HEADER_LEN..], b[HEADER_LEN..]);
    }

    #[test]
    fn a_part_moved_cut_reordered_or_changed_does_not_open() {
        let key = DataKey::generate().unwrap();
        let blob = Uuid::now_v7();
        let len = SEGMENT_SIZE * 2 + 10;
        let plain = parts(len);
        let sealed = seal_part(&key, blob, 1, &plain).unwrap();
        // Another part number, or another blob.
        assert!(open_part(&key, blob, 2, len, &sealed).is_err());
        assert!(open_part(&key, Uuid::now_v7(), 1, len, &sealed).is_err());
        // Cut after a whole segment: the first segment is not marked last.
        let (_, end) = segment_span(len, 0, 0);
        assert!(open_part(&key, blob, 1, SEGMENT_SIZE, &sealed[..end]).is_err());
        // Two segments swapped.
        let seg = SEGMENT_SIZE + TAG_LEN;
        let mut swapped = sealed.clone();
        let (a, b) = swapped[HEADER_LEN..HEADER_LEN + 2 * seg].split_at_mut(seg);
        a.swap_with_slice(b);
        assert!(open_part(&key, blob, 1, len, &swapped).is_err());
        // One bit.
        let mut flipped = sealed.clone();
        flipped[HEADER_LEN + 5] ^= 1;
        assert!(open_part(&key, blob, 1, len, &flipped).is_err());
        // Another key.
        assert!(open_part(&DataKey::generate().unwrap(), blob, 1, len, &sealed).is_err());
    }

    proptest! {
        #[test]
        fn any_run_of_segments_opens_to_its_plaintext(
            len in 0usize..(4 * SEGMENT_SIZE),
            a in any::<usize>(),
            b in any::<usize>(),
        ) {
            let key = DataKey::generate().unwrap();
            let blob = Uuid::now_v7();
            let plain = parts(len);
            let sealed = seal_part(&key, blob, 0, &plain).unwrap();
            let count = segments_in(len);
            let (first, last) = {
                let (x, y) = (a % count, b % count);
                (x.min(y), x.max(y))
            };
            let (start, end) = segment_span(len, first, last);
            let salt = part_salt(&sealed).unwrap();
            let opened = open_segments(&key, blob, 0, &salt, len, first, &sealed[start..end]).unwrap();
            let from = first * SEGMENT_SIZE;
            let to = ((last + 1) * SEGMENT_SIZE).min(len);
            prop_assert_eq!(opened, plain[from.min(len)..to].to_vec());
        }
    }
}
