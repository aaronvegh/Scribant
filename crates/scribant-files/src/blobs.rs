//! Blobs in object storage (spec 4.6, 6.5, decision 0031).
//!
//! A blob is stored under its org's prefix and its own random id, one object per part:
//! `orgs/<org>/blobs/<blob>/<part>`. The names say nothing about the content, and each part is
//! sealed with the blob's data key (see [`crate::crypto`]). Storage is any [`ObjectStore`]: a
//! directory on disk, or an S3 bucket the server opens (decision 0038).

use std::ops::Range;
use std::sync::Arc;

use bytes::Bytes;
use futures::stream::{self, BoxStream, StreamExt as _, TryStreamExt as _};
use object_store::path::Path;
use object_store::{ObjectStore, ObjectStoreExt as _, PutPayload};
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

use crate::crypto::{
    DataKey, HEADER_LEN, PART_SIZE, SEGMENT_SIZE, open_part, open_segments, part_salt, seal_part,
    sealed_len, segment_span, segments_in,
};
use crate::error::FilesError;

/// How many parts a blob of `size` bytes has: at least one.
#[must_use]
pub fn part_count(size: u64) -> u32 {
    let parts = size.div_ceil(PART_SIZE as u64).max(1);
    u32::try_from(parts).unwrap_or(u32::MAX)
}

/// The plaintext length of part `part` of a blob of `size` bytes.
#[must_use]
pub fn part_len(size: u64, part: u32) -> usize {
    let start = u64::from(part) * PART_SIZE as u64;
    let len = size.saturating_sub(start).min(PART_SIZE as u64);
    usize::try_from(len).unwrap_or(PART_SIZE)
}

/// Where a blob's content lives.
#[derive(Clone, Debug)]
pub struct Blobs {
    store: Arc<dyn ObjectStore>,
}

/// One blob as the storage layer needs it: whose, which, its key and its size.
pub struct BlobRef<'a> {
    /// Its org.
    pub org: Uuid,
    /// Its id, which names it in storage.
    pub id: Uuid,
    /// Its data key, unwrapped.
    pub key: &'a DataKey,
    /// Its plaintext size.
    pub size: u64,
}

impl Blobs {
    /// Blobs kept in `store`.
    #[must_use]
    pub fn new(store: Arc<dyn ObjectStore>) -> Self {
        Self { store }
    }

    /// Blobs kept in memory, for tests and fuzzing.
    #[must_use]
    pub fn in_memory() -> Self {
        Self::new(Arc::new(object_store::memory::InMemory::new()))
    }

    /// Blobs kept in a directory on disk, which must exist.
    ///
    /// # Errors
    /// If the directory cannot be used.
    pub fn on_disk(dir: &std::path::Path) -> Result<Self, FilesError> {
        let fs = object_store::local::LocalFileSystem::new_with_prefix(dir)?;
        Ok(Self::new(Arc::new(fs)))
    }

    fn path(org: Uuid, blob: Uuid, part: u32) -> Path {
        Path::from(format!("orgs/{org}/blobs/{blob}/{part}"))
    }

    fn prefix(org: Uuid, blob: Uuid) -> Path {
        Path::from(format!("orgs/{org}/blobs/{blob}"))
    }

    /// Seals and stores part `part` of `blob`. Storing a part again replaces it.
    ///
    /// # Errors
    /// If the part is the wrong size for the blob, or storage fails.
    pub async fn put_part(
        &self,
        blob: &BlobRef<'_>,
        part: u32,
        plain: &[u8],
    ) -> Result<(), FilesError> {
        if part >= part_count(blob.size) || plain.len() != part_len(blob.size, part) {
            return Err(FilesError::Invalid(format!(
                "part {part} of this upload must be {} bytes",
                part_len(blob.size, part)
            )));
        }
        let sealed = seal_part(blob.key, blob.id, part, plain)?;
        self.store
            .put(
                &Self::path(blob.org, blob.id, part),
                PutPayload::from(sealed),
            )
            .await?;
        Ok(())
    }

    /// Reads and opens part `part` of `blob` whole.
    ///
    /// # Errors
    /// If it is missing, damaged, or does not open.
    pub async fn part(&self, blob: &BlobRef<'_>, part: u32) -> Result<Vec<u8>, FilesError> {
        let len = part_len(blob.size, part);
        let sealed = self
            .store
            .get(&Self::path(blob.org, blob.id, part))
            .await?
            .bytes()
            .await?;
        open_part(blob.key, blob.id, part, len, &sealed)
    }

    /// The SHA-256 of a blob's plaintext, read back part by part, which proves every part is
    /// present and opens.
    ///
    /// # Errors
    /// If any part is missing or does not open.
    pub async fn sha256(&self, blob: &BlobRef<'_>) -> Result<[u8; 32], FilesError> {
        let mut hash = Sha256::new();
        for part in 0..part_count(blob.size) {
            hash.update(self.part(blob, part).await?);
        }
        Ok(hash.finalize().into())
    }

    /// Reads `range` of a blob's plaintext, part by part, opening only the segments it
    /// covers. The range must lie within the blob.
    ///
    /// # Errors
    /// If the range is outside the blob. Each item fails if storage fails or a segment does
    /// not open.
    pub fn read(
        &self,
        org: Uuid,
        id: Uuid,
        key: Arc<DataKey>,
        size: u64,
        range: Range<u64>,
    ) -> Result<BoxStream<'static, Result<Bytes, FilesError>>, FilesError> {
        if range.start > range.end || range.end > size {
            return Err(FilesError::Invalid("a range outside the file".into()));
        }
        if range.is_empty() {
            return Ok(stream::empty().boxed());
        }
        let part_size = PART_SIZE as u64;
        let first = u32::try_from(range.start / part_size).unwrap_or(u32::MAX);
        let last = u32::try_from((range.end - 1) / part_size).unwrap_or(u32::MAX);
        let store = Arc::clone(&self.store);
        let pieces = (first..=last).map(move |part| {
            let part_start = u64::from(part) * part_size;
            let from = range.start.max(part_start) - part_start;
            let to = range.end.min(part_start + part_size) - part_start;
            (part, from, to)
        });
        Ok(stream::iter(pieces)
            .then(move |(part, from, to)| {
                let store = Arc::clone(&store);
                let key = Arc::clone(&key);
                async move {
                    read_piece(&*store, org, id, &key, size, part, from, to)
                        .await
                        .map(Bytes::from)
                }
            })
            .boxed())
    }

    /// Removes every part of a blob, those of an abandoned upload included.
    ///
    /// # Errors
    /// If storage fails.
    pub async fn delete(&self, org: Uuid, blob: Uuid) -> Result<(), FilesError> {
        let prefix = Self::prefix(org, blob);
        let locations = self
            .store
            .list(Some(&prefix))
            .map_ok(|meta| meta.location)
            .boxed();
        self.store
            .delete_stream(locations)
            .try_collect::<Vec<_>>()
            .await?;
        Ok(())
    }

    /// Copies every stored part of a blob into `to`, sealed as it is, and returns what was
    /// copied. With `expected`, each part must be one of them, of its size and hash, and every
    /// one of them must be there; nothing is written for a part that is not.
    ///
    /// # Errors
    /// If storage fails, or a part is not as expected.
    pub async fn copy_parts(
        &self,
        to: &Self,
        org: Uuid,
        blob: Uuid,
        expected: Option<&[StoredPart]>,
    ) -> Result<Vec<StoredPart>, FilesError> {
        let mut copied = Vec::new();
        for part in self.stored_parts(org, blob).await? {
            let path = Self::path(org, blob, part);
            let bytes = self.store.get(&path).await?.bytes().await?;
            let stored = StoredPart {
                part,
                size: bytes.len() as u64,
                sha256: Sha256::digest(&bytes).into(),
            };
            if let Some(expected) = expected
                && !expected.contains(&stored)
            {
                return Err(FilesError::Crypto("a stored part is not the one recorded"));
            }
            to.store.put(&path, PutPayload::from(bytes)).await?;
            copied.push(stored);
        }
        if let Some(expected) = expected
            && expected.len() != copied.len()
        {
            return Err(FilesError::Crypto("a recorded part is missing"));
        }
        Ok(copied)
    }

    /// Whether anything at all is stored, so that a restore goes only into empty storage.
    ///
    /// # Errors
    /// If storage fails.
    pub async fn is_empty(&self) -> Result<bool, FilesError> {
        let prefix = Path::from("orgs");
        Ok(self
            .store
            .list(Some(&prefix))
            .next()
            .await
            .transpose()?
            .is_none())
    }

    /// Which parts of `blob` are stored, for checking an upload against storage.
    ///
    /// # Errors
    /// If storage fails.
    pub async fn stored_parts(&self, org: Uuid, blob: Uuid) -> Result<Vec<u32>, FilesError> {
        let prefix = Self::prefix(org, blob);
        let mut parts: Vec<u32> = self
            .store
            .list(Some(&prefix))
            .try_filter_map(|meta| async move {
                Ok(meta.location.filename().and_then(|n| n.parse::<u32>().ok()))
            })
            .try_collect()
            .await?;
        parts.sort_unstable();
        Ok(parts)
    }
}

/// One stored part of a blob, as a backup records it (decision 0039).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoredPart {
    /// Its number.
    pub part: u32,
    /// Its size as stored, sealed.
    pub size: u64,
    /// The SHA-256 of its stored, sealed bytes.
    pub sha256: [u8; 32],
}

/// Plaintext bytes `from..to` of one part.
#[allow(
    clippy::too_many_arguments,
    reason = "one part of one blob, and a range in it"
)]
async fn read_piece(
    store: &dyn ObjectStore,
    org: Uuid,
    id: Uuid,
    key: &DataKey,
    size: u64,
    part: u32,
    from: u64,
    to: u64,
) -> Result<Vec<u8>, FilesError> {
    let len = part_len(size, part);
    let (from, to) = (
        usize::try_from(from).map_err(|_| FilesError::Crypto("a range too large"))?,
        usize::try_from(to).map_err(|_| FilesError::Crypto("a range too large"))?,
    );
    let path = Blobs::path(org, id, part);
    let first = from / SEGMENT_SIZE;
    let last = (to.max(1) - 1) / SEGMENT_SIZE;
    let last = last.min(segments_in(len) - 1);
    let (start, end) = segment_span(len, first, last);
    let header = store.get_range(&path, 0..HEADER_LEN as u64).await?;
    let salt = part_salt(&header)?;
    let sealed = store.get_range(&path, start as u64..end as u64).await?;
    // A part shorter or longer than its size says is damaged.
    let stored = store.head(&path).await?.size;
    if stored != sealed_len(len) as u64 {
        return Err(FilesError::Crypto("a part of the wrong length"));
    }
    let plain = open_segments(key, id, part, &salt, len, first, &sealed)?;
    let offset = first * SEGMENT_SIZE;
    Ok(plain[from - offset..to - offset].to_vec())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

    use object_store::memory::InMemory;
    use proptest::prelude::*;

    use super::*;

    fn content(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 7 % 253).to_le_bytes()[0]).collect()
    }

    async fn stored(len: usize) -> (Blobs, Uuid, Uuid, Arc<DataKey>, Vec<u8>) {
        let blobs = Blobs::new(Arc::new(InMemory::new()));
        let (org, id) = (Uuid::now_v7(), Uuid::now_v7());
        let key = Arc::new(DataKey::generate().unwrap());
        let plain = content(len);
        let size = len as u64;
        let blob = BlobRef {
            org,
            id,
            key: &key,
            size,
        };
        for part in 0..part_count(size) {
            let start = part as usize * PART_SIZE;
            let end = (start + PART_SIZE).min(len);
            blobs
                .put_part(&blob, part, &plain[start..end])
                .await
                .unwrap();
        }
        (blobs, org, id, key, plain)
    }

    async fn read_all(
        blobs: &Blobs,
        org: Uuid,
        id: Uuid,
        key: &Arc<DataKey>,
        size: u64,
        range: Range<u64>,
    ) -> Vec<u8> {
        let chunks: Vec<Bytes> = blobs
            .read(org, id, Arc::clone(key), size, range)
            .unwrap()
            .try_collect()
            .await
            .unwrap();
        chunks.concat()
    }

    #[tokio::test]
    async fn a_blob_reads_back_whole_and_hashes_to_its_content() {
        let len = PART_SIZE * 2 + 1234;
        let (blobs, org, id, key, plain) = stored(len).await;
        let size = len as u64;
        assert_eq!(read_all(&blobs, org, id, &key, size, 0..size).await, plain);
        let blob = BlobRef {
            org,
            id,
            key: &key,
            size,
        };
        let expected: [u8; 32] = Sha256::digest(&plain).into();
        assert_eq!(blobs.sha256(&blob).await.unwrap(), expected);
        assert_eq!(blobs.stored_parts(org, id).await.unwrap(), vec![0, 1, 2]);
        blobs.delete(org, id).await.unwrap();
        assert!(blobs.stored_parts(org, id).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn parts_are_copied_sealed_and_checked_against_a_record() {
        let len = PART_SIZE + 99;
        let (blobs, org, id, key, plain) = stored(len).await;
        let copy = Blobs::in_memory();
        assert!(copy.is_empty().await.unwrap());
        let copied = blobs.copy_parts(&copy, org, id, None).await.unwrap();
        assert_eq!(copied.len(), 2);
        assert!(!copy.is_empty().await.unwrap());
        let size = len as u64;
        assert_eq!(read_all(&copy, org, id, &key, size, 0..size).await, plain);

        // Copied back against the record, it must match it exactly.
        let back = Blobs::in_memory();
        copy.copy_parts(&back, org, id, Some(&copied))
            .await
            .unwrap();
        let mut wrong = copied.clone();
        wrong[1].sha256[0] ^= 1;
        assert!(
            copy.copy_parts(&Blobs::in_memory(), org, id, Some(&wrong))
                .await
                .is_err()
        );
        let fewer = &copied[..1];
        assert!(
            copy.copy_parts(&Blobs::in_memory(), org, id, Some(fewer))
                .await
                .is_err()
        );
        let more = [
            copied.clone(),
            vec![StoredPart {
                part: 2,
                ..copied[0]
            }],
        ]
        .concat();
        assert!(
            copy.copy_parts(&Blobs::in_memory(), org, id, Some(&more))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn a_part_of_the_wrong_size_is_refused() {
        let blobs = Blobs::new(Arc::new(InMemory::new()));
        let key = DataKey::generate().unwrap();
        let blob = BlobRef {
            org: Uuid::now_v7(),
            id: Uuid::now_v7(),
            key: &key,
            size: 10,
        };
        assert!(blobs.put_part(&blob, 0, &[0; 9]).await.is_err());
        assert!(blobs.put_part(&blob, 1, &[]).await.is_err());
        blobs.put_part(&blob, 0, &[0; 10]).await.unwrap();
    }

    #[tokio::test]
    async fn an_empty_blob_is_one_empty_part() {
        let (blobs, org, id, key, _) = stored(0).await;
        let blob = BlobRef {
            org,
            id,
            key: &key,
            size: 0,
        };
        let expected: [u8; 32] = Sha256::digest([]).into();
        assert_eq!(blobs.sha256(&blob).await.unwrap(), expected);
        assert!(read_all(&blobs, org, id, &key, 0, 0..0).await.is_empty());
    }

    #[tokio::test]
    async fn a_missing_part_fails_the_hash() {
        let len = PART_SIZE + 5;
        let (blobs, org, id, key, _) = stored(len).await;
        blobs.store.delete(&Blobs::path(org, id, 1)).await.unwrap();
        let blob = BlobRef {
            org,
            id,
            key: &key,
            size: len as u64,
        };
        assert!(blobs.sha256(&blob).await.is_err());
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]
        #[test]
        fn any_range_reads_its_bytes(a in any::<u64>(), b in any::<u64>()) {
            let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
            runtime.block_on(async {
                let len = PART_SIZE + 3 * SEGMENT_SIZE + 17;
                let (blobs, org, id, key, plain) = stored(len).await;
                let size = len as u64;
                let (x, y) = (a % (size + 1), b % (size + 1));
                let range = x.min(y)..x.max(y);
                let got = read_all(&blobs, org, id, &key, size, range.clone()).await;
                assert_eq!(got, plain[usize::try_from(range.start).unwrap()..usize::try_from(range.end).unwrap()].to_vec());
            });
        }
    }
}
