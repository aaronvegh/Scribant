//! A document that is open in a window of the app (decision 0178): the core holds it, and the
//! window's page mirrors it. Opening gives the whole document as one update; from then on
//! each side sends the other its updates, the core's as lines of their own:
//!
//! ```text
//! → {"id": 7, "op": "openDocument", "account": "…", "document": "…", "stream": "d1"}
//! ← {"id": 7, "ok": {"viewer": 3, "access": "edit", "state": "…base64…"}}
//! ← {"event": "document", "stream": "d1", "update": "…base64…"}
//! ← {"event": "document", "stream": "d1", "access": "view"}
//! ← {"event": "document", "stream": "d1", "ended": true}
//! ```
//!
//! Its comments, suggestions and versions, and where the others reading it are, are asked
//! for here too.

use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use scribant_client_core::Client;
use scribant_client_core::documents::{DocumentEvent, DocumentSink};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::Out;
use crate::protocol::Failure;

/// A request about an open document, by its `op`.
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Request {
    /// Opens a document for a window: its number among the document's viewers, what the
    /// user may do to it if the server has said, and its state. Later updates, and what the
    /// server says of the user's access, come as `document` events under `stream`, a name of
    /// the app's choosing.
    OpenDocument {
        account: String,
        document: String,
        stream: String,
    },
    /// What the window's page changed: an update, in base64.
    EditDocument {
        account: String,
        document: String,
        viewer: u64,
        update: String,
    },
    /// The window closed.
    CloseDocument {
        account: String,
        document: String,
        viewer: u64,
    },
    /// Where the user's selection is, as two positions relative to the document's content,
    /// in base64; empty for none. The document's presence must be watched first.
    SetCursor {
        account: String,
        document: String,
        #[serde(default)]
        anchor: String,
        #[serde(default)]
        head: String,
    },
    /// Follows who is in a container, and where their cursors are: `presence` changes say
    /// when to read it again.
    WatchPresence { account: String, container: String },
    /// Stops following it.
    UnwatchPresence { account: String, container: String },
    /// Who is in a container that is watched, and their cursors.
    Presence { account: String, container: String },
    /// A document's comment threads.
    DocumentThreads { account: String, document: String },
    /// Starts a thread on the words the page marked with the id `comment`, quoting them, or
    /// replies in `thread` with a comment of that id. The words are as typed; an `@` before a
    /// person's name mentions them.
    PostDocumentComment {
        account: String,
        document: String,
        comment: String,
        text: String,
        #[serde(default)]
        quote: Option<String>,
        #[serde(default)]
        thread: Option<String>,
    },
    /// Changes the user's own comment.
    EditDocumentComment {
        account: String,
        document: String,
        comment: String,
        text: String,
    },
    /// Deletes a comment.
    DeleteDocumentComment {
        account: String,
        document: String,
        comment: String,
    },
    /// Resolves a thread, or opens it again.
    ResolveDocumentThread {
        account: String,
        document: String,
        thread: String,
        resolved: bool,
    },
    /// Accepts or rejects a suggestion.
    ResolveSuggestion {
        account: String,
        document: String,
        suggestion: String,
        accept: bool,
    },
    /// A document's versions, newest first, from the server.
    DocumentVersions { account: String, document: String },
    /// Names a version, or with no name takes its name away.
    NameDocumentVersion {
        account: String,
        document: String,
        version: u64,
        #[serde(default)]
        name: Option<String>,
    },
    /// Makes the document what it was at a version, by the version's snapshot.
    RestoreDocumentVersion {
        account: String,
        document: String,
        snapshot: String,
    },
}

/// Whether `op` is one of these.
pub(crate) fn asks(op: &str) -> bool {
    matches!(
        op,
        "openDocument"
            | "editDocument"
            | "closeDocument"
            | "setCursor"
            | "watchPresence"
            | "unwatchPresence"
            | "presence"
            | "documentThreads"
            | "postDocumentComment"
            | "editDocumentComment"
            | "deleteDocumentComment"
            | "resolveDocumentThread"
            | "resolveSuggestion"
            | "documentVersions"
            | "nameDocumentVersion"
            | "restoreDocumentVersion"
    )
}

fn bytes(base64: &str) -> Result<Vec<u8>, Failure> {
    STANDARD
        .decode(base64)
        .map_err(|error| Failure::not_allowed(format!("not base64: {error}")))
}

/// What the core tells a document's window, as lines under the window's `stream`.
fn sink(stream: String, out: Out) -> DocumentSink {
    Arc::new(move |event| {
        let line = match event {
            DocumentEvent::Updated(update) => {
                json!({ "event": "document", "stream": stream, "update": STANDARD.encode(update) })
            }
            DocumentEvent::Access(access) => {
                json!({ "event": "document", "stream": stream, "access": access })
            }
            DocumentEvent::Ended => json!({ "event": "document", "stream": stream, "ended": true }),
        };
        out(&line.to_string());
    })
}

/// The people a comment's typed words mention: an `@` before a name in the directory.
async fn mentioned(
    account: &scribant_client_core::Account,
    text: &str,
) -> Result<Vec<String>, Failure> {
    fn gather(node: &Value, into: &mut Vec<String>) {
        if node["type"] == "mention"
            && node["attrs"]["kind"] == "user"
            && let Some(id) = node["attrs"]["id"].as_str()
            && !into.iter().any(|have| have == id)
        {
            into.push(id.to_owned());
        }
        for child in node["content"].as_array().into_iter().flatten() {
            gather(child, into);
        }
    }
    let mut people = Vec::new();
    gather(&crate::words::read(account, text).await?, &mut people);
    Ok(people)
}

/// Answers one of these requests. `out` is where an open document's updates go.
pub(crate) async fn answer(client: &Client, request: Value, out: &Out) -> Result<Value, Failure> {
    let request: Request = serde_json::from_value(request)
        .map_err(|error| Failure::not_allowed(format!("not a request: {error}")))?;
    let account = |id: &str| client.account(id).map_err(Failure::from);
    match request {
        Request::OpenDocument {
            account: id,
            document,
            stream,
        } => {
            let account = account(&id)?;
            let opened = account
                .open_document(&document, sink(stream, Arc::clone(out)))
                .await?;
            // Opening it is what puts it among the recent; not worth failing the open for.
            if let Err(error) = account.docs_opened(&document).await {
                tracing::warn!(%error, "an opened document was not noted as recent");
            }
            Ok(json!({
                "viewer": opened.viewer,
                "access": opened.access,
                "state": STANDARD.encode(opened.state),
            }))
        }
        Request::EditDocument {
            account: id,
            document,
            viewer,
            update,
        } => {
            account(&id)?
                .edit_document(&document, viewer, bytes(&update)?)
                .await?;
            Ok(Value::Null)
        }
        Request::CloseDocument {
            account: id,
            document,
            viewer,
        } => {
            account(&id)?.close_document(&document, viewer).await?;
            Ok(Value::Null)
        }
        Request::SetCursor {
            account: id,
            document,
            anchor,
            head,
        } => {
            account(&id)?
                .set_cursor(&document, &bytes(&anchor)?, &bytes(&head)?)
                .await?;
            Ok(Value::Null)
        }
        Request::WatchPresence {
            account: id,
            container,
        } => {
            account(&id)?.watch_presence(&container).await?;
            Ok(Value::Null)
        }
        Request::UnwatchPresence {
            account: id,
            container,
        } => {
            account(&id)?.unwatch_presence(&container).await?;
            Ok(Value::Null)
        }
        Request::Presence {
            account: id,
            container,
        } => Ok(json!(account(&id)?.presence(&container).await?)),
        about_notes => notes(client, about_notes).await,
    }
}

/// Answers what is asked about a document's comments, and passes on the rest.
async fn notes(client: &Client, request: Request) -> Result<Value, Failure> {
    let account = |id: &str| client.account(id).map_err(Failure::from);
    match request {
        Request::DocumentThreads {
            account: id,
            document,
        } => Ok(json!(account(&id)?.document_threads(&document).await?)),
        Request::PostDocumentComment {
            account: id,
            document,
            comment,
            text,
            quote,
            thread,
        } => {
            let account = account(&id)?;
            let mentions = mentioned(&account, &text).await?;
            account
                .post_document_comment(
                    &document,
                    &comment,
                    &text,
                    quote.as_deref(),
                    thread.as_deref(),
                    &mentions,
                )
                .await?;
            Ok(Value::Null)
        }
        Request::EditDocumentComment {
            account: id,
            document,
            comment,
            text,
        } => {
            account(&id)?
                .edit_document_comment(&document, &comment, &text)
                .await?;
            Ok(Value::Null)
        }
        Request::DeleteDocumentComment {
            account: id,
            document,
            comment,
        } => {
            account(&id)?
                .delete_document_comment(&document, &comment)
                .await?;
            Ok(Value::Null)
        }
        Request::ResolveDocumentThread {
            account: id,
            document,
            thread,
            resolved,
        } => {
            account(&id)?
                .resolve_document_thread(&document, &thread, resolved)
                .await?;
            Ok(Value::Null)
        }
        about_versions => versions(client, about_versions).await,
    }
}

/// Answers what is asked about a document's suggestions and versions.
async fn versions(client: &Client, request: Request) -> Result<Value, Failure> {
    let account = |id: &str| client.account(id).map_err(Failure::from);
    match request {
        Request::ResolveSuggestion {
            account: id,
            document,
            suggestion,
            accept,
        } => {
            account(&id)?
                .resolve_suggestion(&document, &suggestion, accept)
                .await?;
            Ok(Value::Null)
        }
        Request::DocumentVersions {
            account: id,
            document,
        } => Ok(json!(account(&id)?.document_versions(&document).await?)),
        Request::NameDocumentVersion {
            account: id,
            document,
            version,
            name,
        } => {
            account(&id)?
                .name_document_version(&document, version, name.as_deref())
                .await?;
            Ok(Value::Null)
        }
        Request::RestoreDocumentVersion {
            account: id,
            document,
            snapshot,
        } => {
            account(&id)?
                .restore_document_version(&document, &snapshot)
                .await?;
            Ok(Value::Null)
        }
        _ => Err(Failure::not_allowed(
            "not a request about a document's notes",
        )),
    }
}
