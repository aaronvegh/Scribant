//! What the app can ask of the core, and how each is answered.

use std::net::SocketAddr;

use base64::Engine as _;
use rustls_pki_types::CertificateDer;
use rustls_pki_types::pem::PemObject as _;
use scribant_client_core::live::LiveQuery;
use scribant_client_core::{Client, ClientError, EnrolRequest};
use scribant_formats::markdown;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const fn yes() -> bool {
    true
}

/// A request, by its `op`. Those about one account name it.
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Request {
    /// The accounts this device holds.
    Accounts,
    /// Reads an invitation's link (decision 0136): the org's address, its key's fingerprint
    /// and the code. Anything else is refused.
    ReadLink { link: String },
    /// Rich text as a person would type it, to go on editing a draft: Markdown, with a new
    /// line for each line break, as what they type is read.
    ToMarkdown { body: Value },
    /// Looks up the org at an address before joining it (spec 5.2): its name and its key's
    /// fingerprint, for the person to check.
    #[serde(rename_all = "camelCase")]
    Preview {
        address: String,
        #[serde(default)]
        certificates: Vec<String>,
        #[serde(default)]
        connect_to: Option<SocketAddr>,
    },
    /// Enrols this device with an invitation's code (spec 5.3) and starts the account.
    #[serde(rename_all = "camelCase")]
    Enrol {
        address: String,
        /// The org key's fingerprint, as the person confirmed it.
        fingerprint: String,
        code: String,
        device_name: String,
        /// Certificate authorities to trust besides the system's, as PEM, for a server with
        /// its own.
        #[serde(default)]
        certificates: Vec<String>,
        /// Where to connect instead of resolving the address: for a server not yet in DNS.
        #[serde(default)]
        connect_to: Option<SocketAddr>,
    },
    /// Takes an account off this device, with its data and keys (spec 5.11).
    Remove { account: String },
    /// Takes back this device's request to join an org that approves each new device, while
    /// it waits (spec 5.3, 10.2): the org removes the device, and the account goes from here.
    #[serde(rename = "withdrawRequest")]
    Withdraw { account: String },
    /// One account: its org, its user, and whether it is connected.
    Account { account: String },
    /// The org's people and groups, as the account's user may see them.
    Directory { account: String },
    /// Of the principals named, the outside contacts the user may read: each one's address
    /// and name.
    Contacts { account: String, ids: Vec<String> },
    /// What to show of a link in a message: something in the org the user may see, or a
    /// page outside as the server read it (decision 0055).
    LinkPreview { account: String, link: String },
    /// A link preview's picture, kept on this device: its media type, and its bytes in
    /// base64; null when it is not kept.
    PreviewImage { account: String, key: String },
    /// A query's result now.
    Read { account: String, query: LiveQuery },
    /// A query's result now, and again in a change each time it differs.
    Watch { account: String, query: LiveQuery },
    /// Ends a watch.
    Unwatch { account: String, watch: String },
    /// Posts a message, written as Markdown, in a conversation or as a reply to a message.
    #[serde(rename_all = "camelCase")]
    Post {
        account: String,
        conversation: String,
        text: String,
        /// The files it attaches, by id, from `attachFile`.
        #[serde(default)]
        attachments: Vec<String>,
        /// For a reply, whether it is posted to the conversation too.
        #[serde(default)]
        also_in_channel: bool,
    },
    /// Marks a conversation read through a message.
    #[serde(rename_all = "camelCase")]
    MarkRead {
        account: String,
        conversation: String,
        through: String,
    },
    /// Stars a conversation, or takes its star off.
    Star {
        account: String,
        conversation: String,
        #[serde(default = "yes")]
        on: bool,
    },
    /// Reacts to a message, or takes the reaction back.
    React {
        account: String,
        message: String,
        emoji: String,
        #[serde(default = "yes")]
        on: bool,
    },
    /// Fetches a conversation's older messages from the server. Whether any came.
    #[serde(rename_all = "camelCase")]
    LoadOlder {
        account: String,
        conversation: String,
    },
}

/// What kind of failure a request met, for the app to choose what to say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum FailureKind {
    /// The server could not be reached.
    Unreachable,
    /// The server's certificate is not trusted.
    Untrusted,
    /// The server does not hold the org key the person confirmed, or the one pinned when the
    /// device joined.
    OrgKeyMismatch,
    /// The server refused: an enrolment code it will not take, or a call it does not allow.
    Refused,
    /// The request is not valid, or not allowed now.
    NotAllowed,
    /// There is no such account on this device.
    NoAccount,
    /// Something on this device failed: its storage, its keys or the protocol.
    Failed,
}

/// Why a request failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Failure {
    /// What kind of failure.
    pub kind: FailureKind,
    /// What happened, in words: a detail the app may show inside its own sentence.
    pub message: String,
}

impl Failure {
    pub(crate) fn not_allowed(message: impl Into<String>) -> Self {
        Self {
            kind: FailureKind::NotAllowed,
            message: message.into(),
        }
    }
}

impl From<ClientError> for Failure {
    fn from(error: ClientError) -> Self {
        let kind = match &error {
            ClientError::Network(_) => FailureKind::Unreachable,
            ClientError::Tls(_) => FailureKind::Untrusted,
            ClientError::OrgKeyMismatch => FailureKind::OrgKeyMismatch,
            ClientError::Refused(_) => FailureKind::Refused,
            ClientError::NotAllowed(_) => FailureKind::NotAllowed,
            ClientError::NoAccount => FailureKind::NoAccount,
            _ => FailureKind::Failed,
        };
        // A refusal's message is the server's reason alone: the app's sentence already says
        // the server refused.
        let message = match error {
            ClientError::Refused(reason) => reason,
            other => other.to_string(),
        };
        Self { kind, message }
    }
}

fn written<T: Serialize>(value: &T) -> Result<Value, Failure> {
    serde_json::to_value(value).map_err(|error| Failure {
        kind: FailureKind::Failed,
        message: error.to_string(),
    })
}

/// The certificates in `pem`, DER-encoded.
fn trust(pem: &[String]) -> Result<Vec<Vec<u8>>, Failure> {
    let mut roots = Vec::new();
    for text in pem {
        for cert in CertificateDer::pem_slice_iter(text.as_bytes()) {
            let cert = cert
                .map_err(|e| Failure::not_allowed(format!("that is not a PEM certificate: {e}")))?;
            roots.push(cert.to_vec());
        }
    }
    Ok(roots)
}

/// Answers one request: its result, or why there is none.
pub(crate) async fn answer(
    client: &Client,
    request: Value,
    out: &crate::Out,
) -> Result<Value, Failure> {
    let op = request.get("op").and_then(Value::as_str);
    if op.is_some_and(crate::document::asks) {
        return crate::document::answer(client, request, out).await;
    }
    if op.is_some_and(crate::chat::asks) {
        return crate::chat::answer(client, request).await;
    }
    if op.is_some_and(crate::admin::asks) {
        return crate::admin::answer(client, request).await;
    }
    if op.is_some_and(crate::search::asks) {
        return crate::search::answer(client, request).await;
    }
    if op.is_some_and(crate::files::asks) {
        return crate::files::answer(client, request).await;
    }
    if op.is_some_and(crate::docs::asks) {
        return crate::docs::answer(client, request).await;
    }
    if op.is_some_and(crate::objects::asks) {
        return crate::objects::answer(client, request).await;
    }
    if op.is_some_and(crate::issues::asks) {
        return crate::issues::answer(client, request).await;
    }
    if op.is_some_and(crate::notifications::asks) {
        return crate::notifications::answer(client, request).await;
    }
    if op.is_some_and(crate::settings::asks) {
        return crate::settings::answer(client, request).await;
    }
    if op.is_some_and(crate::updates::asks) {
        return crate::updates::answer(client, &request);
    }
    if op.is_some_and(crate::mail_setup::asks) {
        return crate::mail_setup::answer(client, request).await;
    }
    if op.is_some_and(crate::mail::asks) {
        return crate::mail::answer(client, request).await;
    }
    let request: Request = serde_json::from_value(request)
        .map_err(|error| Failure::not_allowed(format!("not a request: {error}")))?;
    let failed = Failure::from;
    match request {
        Request::Accounts => written(&client.accounts().await.map_err(failed)?),
        Request::ToMarkdown { body } => Ok(json!(markdown::to_typed(&body, &|_| None))),
        Request::ReadLink { link } => {
            written(&scribant_client_core::devices::read_link(&link).map_err(failed)?)
        }
        Request::Preview {
            address,
            certificates,
            connect_to,
        } => written(
            &client
                .preview(&address, trust(&certificates)?, connect_to)
                .await
                .map_err(failed)?,
        ),
        Request::Enrol {
            address,
            fingerprint,
            code,
            device_name,
            certificates,
            connect_to,
        } => written(
            &client
                .enrol(EnrolRequest {
                    address,
                    fingerprint,
                    code,
                    device_name,
                    extra_roots: trust(&certificates)?,
                    connect_to,
                })
                .await
                .map_err(failed)?,
        ),
        Request::Remove { account: id } => {
            client.remove(&id).await.map_err(failed)?;
            Ok(Value::Null)
        }
        Request::Withdraw { account: id } => {
            client.withdraw_request(&id).await.map_err(failed)?;
            Ok(Value::Null)
        }
        about_account => in_account(client, about_account).await,
    }
}

/// Answers a request about one account.
async fn in_account(client: &Client, request: Request) -> Result<Value, Failure> {
    let failed = Failure::from;
    let account = |id: &str| client.account(id).map_err(failed);
    match request {
        Request::Accounts
        | Request::ToMarkdown { .. }
        | Request::ReadLink { .. }
        | Request::Preview { .. }
        | Request::Enrol { .. }
        | Request::Remove { .. }
        | Request::Withdraw { .. } => Err(Failure::not_allowed("not about an account")),
        Request::Account { account: id } => written(&account(&id)?.view().await.map_err(failed)?),
        Request::Directory { account: id } => {
            written(&account(&id)?.directory().await.map_err(failed)?)
        }
        Request::Contacts { account: id, ids } => {
            written(&account(&id)?.contacts(&ids).await.map_err(failed)?)
        }
        Request::LinkPreview { account: id, link } => {
            written(&account(&id)?.link_preview(&link).await.map_err(failed)?)
        }
        Request::PreviewImage { account: id, key } => Ok(
            match account(&id)?.preview_image(&key).await.map_err(failed)? {
                Some((bytes, media_type)) => json!({
                    "mediaType": media_type,
                    "data": base64::engine::general_purpose::STANDARD.encode(bytes),
                }),
                None => Value::Null,
            },
        ),
        Request::Read { account: id, query } => {
            written(&account(&id)?.read(query).await.map_err(failed)?)
        }
        Request::Watch { account: id, query } => {
            written(&account(&id)?.watch(query).await.map_err(failed)?)
        }
        Request::Unwatch { account: id, watch } => {
            account(&id)?.unwatch(&watch).await.map_err(failed)?;
            Ok(Value::Null)
        }
        Request::Post {
            account: id,
            conversation,
            text,
            attachments,
            also_in_channel,
        } => {
            let account = account(&id)?;
            // A message may be its files alone.
            let body = crate::words::read_with_files(&account, &text, &attachments).await?;
            let message = account
                .post_message(&conversation, body, &attachments, also_in_channel)
                .await
                .map_err(failed)?;
            Ok(json!(message))
        }
        Request::MarkRead {
            account: id,
            conversation,
            through,
        } => {
            account(&id)?
                .mark_read(&conversation, &through)
                .await
                .map_err(failed)?;
            Ok(Value::Null)
        }
        Request::Star {
            account: id,
            conversation,
            on,
        } => {
            account(&id)?
                .star(&conversation, on)
                .await
                .map_err(failed)?;
            Ok(Value::Null)
        }
        Request::React {
            account: id,
            message,
            emoji,
            on,
        } => {
            account(&id)?
                .react(&message, &emoji, on)
                .await
                .map_err(failed)?;
            Ok(Value::Null)
        }
        Request::LoadOlder {
            account: id,
            conversation,
        } => Ok(json!(
            account(&id)?
                .load_older(&conversation)
                .await
                .map_err(failed)?
        )),
    }
}
