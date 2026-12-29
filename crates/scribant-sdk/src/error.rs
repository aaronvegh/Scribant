//! What can go wrong in an SDK call.

use scribant_model::Object;

/// Why a call failed. It says no more than the acting user may know: an object they cannot
/// view is [`Error::NotFound`], exactly as one that does not exist (decision 0008).
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Error {
    /// The object does not exist, or the user cannot view it.
    #[error("not found")]
    NotFound,
    /// The user may not do this: the verb or org action they lack.
    #[error("not allowed: {action}")]
    Denied {
        /// The verb or action.
        action: String,
    },
    /// The app's manifest does not declare a scope this call needs (spec 7.4).
    #[error("outside the app's scopes: {0}")]
    OutOfScope(String),
    /// The change broke a type's schema: what is wrong with each field.
    #[error("invalid: {}", .0.join("; "))]
    Invalid(Vec<String>),
    /// Another change got there first. `current` is the object now.
    #[error("the object has changed since the version this change was based on")]
    Conflict {
        /// The object as it is now, if the user can view it.
        current: Option<Box<Object>>,
    },
    /// The request is not allowed for another reason, said in words: an object in the trash,
    /// a lifecycle that does not allow the move, a field that cannot be queried.
    #[error("{0}")]
    Refused(String),
    /// The server could not complete the call. The details are in the server's logs.
    #[error("the server could not complete this call")]
    Failed,
}

/// The result of an SDK call.
pub type Result<T> = std::result::Result<T, Error>;
