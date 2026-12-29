//! The file service (spec 5.9, 6.5, decision 0031): content sealed per blob under each org's
//! key and stored by random id, uploads in parts that resume, downloads by ticket with ranges,
//! and image thumbnails. What it records lives in `scribant-store`, which decides every
//! permission; this crate seals, stores and serves the bytes.

pub mod blobs;
pub mod crypto;
pub mod error;
pub mod service;
pub mod thumbnail;

pub use blobs::{BlobRef, Blobs, StoredPart, part_count, part_len};
pub use crypto::{DataKey, OrgKey, PART_SIZE};
pub use error::FilesError;
pub use service::{Begun, Download, Files, KeySealer, Ticket, UploadRequest};

#[cfg(test)]
mod tests {
    /// The store counts parts as the blob format cuts them.
    #[test]
    fn the_store_and_the_format_agree_on_part_size() {
        assert_eq!(scribant_store::PART_BYTES, crate::PART_SIZE as u64);
    }
}
