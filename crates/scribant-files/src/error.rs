//! What can go wrong in the file service.

use scribant_store::StoreError;

/// A file service failure.
#[derive(Debug, thiserror::Error)]
pub enum FilesError {
    /// A request the service refuses, in words the caller may see.
    #[error("{0}")]
    Invalid(String),
    /// The upload or download ticket is unknown, expired, or no longer usable.
    #[error("no such ticket")]
    NoTicket,
    /// The uploaded content does not match its declared hash or size.
    #[error("the upload does not match its declared {0}")]
    Mismatch(&'static str),
    /// A download asked for bytes that content of this size does not hold.
    #[error("no such range in {0} bytes")]
    Unsatisfiable(u64),
    /// Not every part of the upload has arrived.
    #[error("the upload is missing {0} part(s)")]
    Incomplete(usize),
    /// A key or a stored blob did not open. Never shown to clients in detail.
    #[error("crypto: {0}")]
    Crypto(&'static str),
    /// The system's random number generator failed.
    #[error("no randomness: {0}")]
    Random(String),
    /// Object storage failed.
    #[error("storage: {0}")]
    Storage(#[from] object_store::Error),
    /// The store refused or failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// An org's key could not be had.
    #[error("org key: {0}")]
    Key(String),
    /// The preview converter could not be reached, or broke off (decision 0110); the job is
    /// tried again.
    #[error("the preview converter: {0}")]
    Converter(String),
}
