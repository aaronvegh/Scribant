//! Store errors as an app sees them (decision 0029). Failures of the server itself are logged
//! and reported without detail, as the server's own RPC does.

use scribant_authz::GrantRefusal;
use scribant_sdk::Error;
use scribant_store::StoreError;

/// A store error, as the app sees it.
pub(crate) fn from_store(error: StoreError) -> Error {
    match error {
        StoreError::NotFound(_) | StoreError::NoSuchGrant(_) => Error::NotFound,
        StoreError::Forbidden { action, .. } => Error::Denied { action },
        // Sharing beyond what the user holds is a lack of permission, as the user sees it.
        StoreError::Grant(GrantRefusal::NoShare) => Error::Denied {
            action: "share".into(),
        },
        StoreError::Grant(GrantRefusal::Escalation { verb, .. }) => Error::Denied {
            action: verb.to_string(),
        },
        StoreError::Grant(GrantRefusal::OwnerOnly) => Error::Denied {
            action: "owner".into(),
        },
        StoreError::Body(errors) => {
            Error::Invalid(errors.0.iter().map(ToString::to_string).collect())
        }
        StoreError::Conflict { current, .. } => Error::Conflict { current },
        StoreError::Database(_)
        | StoreError::Migration(_)
        | StoreError::UnsafeRole(_)
        | StoreError::AuditNotInstalled(_)
        | StoreError::AuditExposed(_)
        | StoreError::NoSigningKey
        | StoreError::Corrupt(_) => {
            tracing::error!(%error, "store failure in an app call");
            Error::Failed
        }
        other => Error::Refused(other.to_string()),
    }
}
