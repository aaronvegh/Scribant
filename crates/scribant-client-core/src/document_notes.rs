//! Comments, suggestions and versions of documents on the client (spec 8.4, decision 0108).
//!
//! - **Comments** are the Docs app's annotations, synced like any other and changed through the
//!   outbox, so they work offline. The words each is about carry its mark in the document; the
//!   editor adds the mark as an edit, with the same id, and the comment follows.
//! - **Suggestions** are marks in the document alone: read here, accepted or rejected with
//!   [`Account::resolve_suggestion`].
//! - **Versions** are the document's history on the server, each with its Yjs snapshot, and
//!   their names are the Docs app's annotations. The editor shows or compares one from its
//!   snapshot; [`Account::restore_document_version`] restores one.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use scribant_docs::{Document, SuggestionKind};
use scribant_model::{Annotation, ObjectId, PrincipalId, builtin};
use serde_json::{Value, json};

use crate::client::{Account, parse_id};
use crate::engine::Shared;
use crate::error::{ClientError, Result};
use crate::mutation::Op;

/// One comment in a thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DocumentComment {
    /// Its id.
    pub id: String,
    /// Who wrote it.
    pub author: String,
    /// What they wrote.
    pub text: String,
    /// When it was last written, RFC 3339.
    pub at: String,
}

/// A comment thread on a document, as the panel beside it shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DocumentThread {
    /// Its id: its first comment's, which the mark on its words carries.
    pub id: String,
    /// The words it began on, as they were.
    pub quote: Option<String>,
    /// The words its mark covers now; none once they are all deleted.
    pub words: Option<String>,
    /// Whether it is resolved.
    pub resolved: bool,
    /// Its comments, the first first and then the replies, oldest first.
    pub comments: Vec<DocumentComment>,
}

/// A suggestion waiting in a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DocumentSuggestion {
    /// Its id.
    pub id: String,
    /// Whether it adds words (`true`) or takes them out.
    pub insertion: bool,
    /// Who made it.
    pub by: String,
    /// When, in milliseconds since 1970.
    #[ts(type = "number | null")]
    pub at: Option<i64>,
    /// Its words.
    pub text: String,
}

/// One of a document's versions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DocumentVersion {
    /// The document's version number.
    #[ts(type = "number")]
    pub version: u64,
    /// When it was made, RFC 3339.
    pub at: String,
    /// Who edited the document since the version before.
    pub editors: Vec<String>,
    /// Its Yjs snapshot, base64-encoded: for the editor to show or compare it by, and for
    /// [`Account::restore_document_version`].
    pub snapshot: String,
    /// Its name, if someone named it.
    pub name: Option<String>,
}

/// A snapshot, as the API takes it.
pub(crate) fn decode_snapshot(snapshot: &str) -> Result<Vec<u8>> {
    let bytes = BASE64
        .decode(snapshot)
        .map_err(|_| ClientError::NotAllowed("not a version's snapshot".into()))?;
    scribant_docs::check_snapshot(&bytes).map_err(|e| ClientError::NotAllowed(e.to_string()))?;
    Ok(bytes)
}

/// The document as the device holds it: the open copy, or what is stored.
fn held(shared: &Shared, id: ObjectId) -> Result<Document> {
    let encoded = shared
        .documents()
        .open
        .get(&id)
        .map(|open| open.document.encode());
    match encoded {
        Some(encoded) => {
            let encoded = encoded.map_err(|e| ClientError::Storage(e.to_string()))?;
            Document::from_updates([encoded.as_slice()])
                .map_err(|e| ClientError::Storage(e.to_string()))
        }
        None => shared.with_store(|s| s.load_document(id)),
    }
}

fn rfc3339(at: time::OffsetDateTime) -> String {
    at.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

/// The threads in a document's annotations, with the words each mark covers.
fn threads(annotations: &[Annotation], words: &BTreeMap<String, String>) -> Vec<DocumentThread> {
    let comment = builtin::document_comment();
    let thread_kind = builtin::document_thread();
    let mut threads: BTreeMap<String, DocumentThread> = BTreeMap::new();
    let mut replies = Vec::new();
    for a in annotations.iter().filter(|a| a.kind == comment) {
        let Some(thread) = a.value.get("thread").and_then(Value::as_str) else {
            continue;
        };
        let shown = DocumentComment {
            id: a.key.clone(),
            author: a.holder.map(|h| h.to_string()).unwrap_or_default(),
            text: a
                .value
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            at: rfc3339(a.set_at),
        };
        if thread == a.key {
            threads.insert(
                a.key.clone(),
                DocumentThread {
                    id: a.key.clone(),
                    quote: a
                        .value
                        .get("quote")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    words: words.get(&a.key).cloned(),
                    resolved: false,
                    comments: vec![shown],
                },
            );
        } else {
            replies.push((thread.to_owned(), shown));
        }
    }
    for (thread, reply) in replies {
        if let Some(t) = threads.get_mut(&thread) {
            t.comments.push(reply);
        }
    }
    for a in annotations.iter().filter(|a| a.kind == thread_kind) {
        if let Some(t) = threads.get_mut(&a.key) {
            t.resolved = a.value.get("resolved").and_then(Value::as_bool) == Some(true);
        }
    }
    let mut shown: Vec<DocumentThread> = threads.into_values().collect();
    for t in &mut shown {
        t.comments[1..].sort_by(|a, b| a.at.cmp(&b.at));
    }
    shown.sort_by(|a, b| a.comments[0].at.cmp(&b.comments[0].at));
    shown
}

fn act(document: ObjectId, name: &str, input: Value) -> Op {
    Op::Act {
        object: document,
        app: builtin::DOCS_APP.to_owned(),
        name: name.to_owned(),
        target: None,
        input,
    }
}

impl Account {
    /// A document's comment threads as the device holds them, oldest first, each with the
    /// words its mark covers now.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] for an id that is not one; [`ClientError::Storage`] if what
    /// is held cannot be read.
    pub async fn document_threads(&self, document: &str) -> Result<Vec<DocumentThread>> {
        let id = parse_id(document)?;
        self.handle
            .call(move |shared| {
                let words = held(shared, id)?
                    .comments()
                    .map_err(|e| ClientError::Storage(e.to_string()))?;
                let annotations = shared.with_store(|s| s.annotations(id))?;
                Ok(threads(&annotations, &words))
            })
            .await
    }

    /// The suggestions waiting in a document, in the order they first appear.
    ///
    /// # Errors
    /// As [`Account::document_threads`].
    pub async fn document_suggestions(&self, document: &str) -> Result<Vec<DocumentSuggestion>> {
        let id = parse_id(document)?;
        self.handle
            .call(move |shared| {
                Ok(held(shared, id)?
                    .suggestions()
                    .map_err(|e| ClientError::Storage(e.to_string()))?
                    .into_iter()
                    .map(|s| DocumentSuggestion {
                        id: s.id,
                        insertion: s.kind == SuggestionKind::Insertion,
                        by: s.by,
                        at: s.at,
                        text: s.text,
                    })
                    .collect())
            })
            .await
    }

    /// Starts a comment thread on the words the editor marked with `id`, with the words as
    /// they are (`quote`); or with `thread`, replies in one. The people in `mentions` are told,
    /// and for a reply the others who wrote in the thread (decision 0114). Sent through the
    /// outbox.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if an id is not one; [`ClientError::Storage`] if the outbox
    /// cannot be written.
    pub async fn post_document_comment(
        &self,
        document: &str,
        id: &str,
        text: &str,
        quote: Option<&str>,
        thread: Option<&str>,
        mentions: &[String],
    ) -> Result<()> {
        let document = parse_id(document)?;
        let id = parse_id(id)?;
        let mut input =
            json!({ "document": document.to_string(), "id": id.to_string(), "text": text });
        if !mentions.is_empty() {
            let people = mentions
                .iter()
                .map(|m| {
                    m.parse::<scribant_model::PrincipalId>()
                        .map(|p| p.to_string())
                        .map_err(|_| ClientError::NotAllowed(format!("{m} is not a person")))
                })
                .collect::<Result<Vec<_>>>()?;
            input["mentions"] = json!(people);
        }
        match thread {
            Some(thread) => input["thread"] = json!(parse_id(thread)?.to_string()),
            None => {
                if let Some(quote) = quote {
                    input["quote"] = json!(quote);
                }
            }
        }
        self.enqueue(act(document, "comment.post", input))
            .await
            .map(drop)
    }

    /// Changes the user's own comment.
    ///
    /// # Errors
    /// As [`Account::post_document_comment`].
    pub async fn edit_document_comment(
        &self,
        document: &str,
        comment: &str,
        text: &str,
    ) -> Result<()> {
        let document = parse_id(document)?;
        let comment = parse_id(comment)?;
        self.enqueue(act(
            document,
            "comment.edit",
            json!({ "document": document.to_string(), "comment": comment.to_string(), "text": text }),
        ))
        .await
        .map(drop)
    }

    /// Deletes a comment: the user's own, or any if they manage the document. A thread's first
    /// takes the thread with it.
    ///
    /// # Errors
    /// As [`Account::post_document_comment`].
    pub async fn delete_document_comment(&self, document: &str, comment: &str) -> Result<()> {
        let document = parse_id(document)?;
        let comment = parse_id(comment)?;
        self.enqueue(act(
            document,
            "comment.delete",
            json!({ "document": document.to_string(), "comment": comment.to_string() }),
        ))
        .await
        .map(drop)
    }

    /// Resolves a thread, or reopens it.
    ///
    /// # Errors
    /// As [`Account::post_document_comment`].
    pub async fn resolve_document_thread(
        &self,
        document: &str,
        thread: &str,
        resolved: bool,
    ) -> Result<()> {
        let document = parse_id(document)?;
        let thread = parse_id(thread)?;
        self.enqueue(act(
            document,
            "thread.resolve",
            json!({ "document": document.to_string(), "thread": thread.to_string(), "resolved": resolved }),
        ))
        .await
        .map(drop)
    }

    /// Names one of a document's versions, or with `None` takes its name away.
    ///
    /// # Errors
    /// As [`Account::post_document_comment`].
    pub async fn name_document_version(
        &self,
        document: &str,
        version: u64,
        name: Option<&str>,
    ) -> Result<()> {
        let document = parse_id(document)?;
        let op = match name {
            Some(name) => act(
                document,
                "version.name",
                json!({ "document": document.to_string(), "version": version, "name": name }),
            ),
            None => act(
                document,
                "version.unname",
                json!({ "document": document.to_string(), "version": version }),
            ),
        };
        self.enqueue(op).await.map(drop)
    }

    /// A document's versions, newest first, from the server, with the names the device holds.
    /// Needs the device to be online.
    ///
    /// # Errors
    /// [`ClientError::Network`] when offline; [`ClientError::Refused`] if the user cannot view
    /// it.
    pub async fn document_versions(&self, document: &str) -> Result<Vec<DocumentVersion>> {
        let id = parse_id(document)?;
        self.handle
            .call_async(move |shared| async move {
                let objects = shared.online()?;
                let mut request = objects.history_request();
                request.get().set_id(id.as_uuid().as_bytes());
                let response = request.send().promise.await?;
                let protocol = |e: capnp::Error| ClientError::Protocol(e.to_string());
                let names: BTreeMap<String, String> = shared
                    .with_store(|s| s.annotations(id))?
                    .into_iter()
                    .filter(|a| a.kind == builtin::document_version())
                    .filter_map(|a| {
                        let name = a.value.get("name")?.as_str()?.to_owned();
                        Some((a.key, name))
                    })
                    .collect();
                let mut versions = Vec::new();
                for v in response.get()?.get_versions()? {
                    let changes: Value = serde_json::from_str(
                        v.get_changes()
                            .map_err(protocol)?
                            .to_str()
                            .map_err(|e| ClientError::Protocol(e.to_string()))?,
                    )
                    .unwrap_or(Value::Null);
                    let Some(snapshot) = changes["content"]["snapshot"].as_str() else {
                        continue;
                    };
                    let editors = changes["content"]["editors"]
                        .as_array()
                        .map(|e| {
                            e.iter()
                                .filter_map(Value::as_str)
                                .filter_map(|u| u.parse::<PrincipalId>().ok())
                                .map(|u| u.to_string())
                                .collect()
                        })
                        .unwrap_or_default();
                    let at = scribant_proto::convert::from_micros(v.get_at())
                        .map_err(|e| ClientError::Protocol(e.to_string()))?;
                    versions.push(DocumentVersion {
                        version: v.get_version(),
                        at: rfc3339(at),
                        editors,
                        snapshot: snapshot.to_owned(),
                        name: names.get(&v.get_version().to_string()).cloned(),
                    });
                }
                versions.reverse();
                Ok(versions)
            })
            .await
    }

    /// A document as it was at a version, as XML: for tests and Claude's tools. The editor
    /// shows and compares versions from their snapshots itself.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if the snapshot is not one of the document's versions.
    pub async fn document_version_xml(&self, document: &str, snapshot: &str) -> Result<String> {
        let id = parse_id(document)?;
        let snapshot = decode_snapshot(snapshot)?;
        self.handle
            .call(move |shared| {
                held(shared, id)?
                    .at(&snapshot)
                    .and_then(|then| then.xml())
                    .map_err(|e| ClientError::NotAllowed(e.to_string()))
            })
            .await
    }
}
