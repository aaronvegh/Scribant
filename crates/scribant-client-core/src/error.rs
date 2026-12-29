//! What can go wrong in the client core.

/// A client-core error.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// The server could not be reached, or the connection failed.
    #[error("cannot reach the server: {0}")]
    Network(String),
    /// TLS failed, or the server's certificate is not trusted.
    #[error("TLS: {0}")]
    Tls(String),
    /// The server answered something this client does not understand.
    #[error("unexpected answer from the server: {0}")]
    Protocol(String),
    /// The server does not have the call: it is older than this client, and needs updating.
    #[error("the server does not support this yet; it needs updating ({0})")]
    Unsupported(String),
    /// The server refused: a sign-in or enrolment that was not accepted, or a call it refused.
    #[error("the server refused: {0}")]
    Refused(String),
    /// The org's signing key is not the one this client pinned, or the server could not prove it
    /// holds it. The client must not connect, and should alert the user (spec 5.2).
    #[error("the org's signing key is not the one pinned at enrolment")]
    OrgKeyMismatch,
    /// The device key failed.
    #[error("device key: {0}")]
    Key(String),
    /// No randomness.
    #[error("no randomness: {0}")]
    Random(String),
    /// The local database failed, or holds something this client cannot read.
    #[error("local storage: {0}")]
    Storage(String),
    /// The request is not allowed in the current state, such as discarding a change that may
    /// already be on its way to the server.
    #[error("not allowed: {0}")]
    NotAllowed(String),
    /// There is no such account, or it has been removed.
    #[error("no such account")]
    NoAccount,
}

impl From<capnp::Error> for ClientError {
    fn from(error: capnp::Error) -> Self {
        match error.kind {
            capnp::ErrorKind::Disconnected => Self::Network(error.to_string()),
            capnp::ErrorKind::Failed | capnp::ErrorKind::Overloaded => {
                Self::Refused(reason(&error.extra))
            }
            capnp::ErrorKind::Unimplemented => Self::Unsupported(error.extra),
            _ => Self::Protocol(error.to_string()),
        }
    }
}

/// The server's own words for a refusal, without the "remote exception: " Cap'n Proto puts
/// before an error that came over the wire.
fn reason(extra: &str) -> String {
    extra
        .strip_prefix("remote exception: ")
        .unwrap_or(extra)
        .to_owned()
}

/// The result of a client-core operation.
pub type Result<T, E = ClientError> = std::result::Result<T, E>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_carries_the_servers_reason_once() {
        let refused = ClientError::from(capnp::Error::failed("remote exception: refused".into()));
        assert!(matches!(&refused, ClientError::Refused(reason) if reason == "refused"));
        assert_eq!(refused.to_string(), "the server refused: refused");
        let local = ClientError::from(capnp::Error::failed("no such call".into()));
        assert!(matches!(local, ClientError::Refused(reason) if reason == "no such call"));
    }
}
