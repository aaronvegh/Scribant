//! Docs and Files, played: folders, documents and their comments, suggestions and versions,
//! and files and their versions, each through the person's own client. A document is edited
//! as the editor edits it, by Yjs updates to a copy the person's device keeps in step.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::Context as _;
use scribant_client_core::documents::{DocumentAccess, DocumentEvent, DocumentSink};
use scribant_client_core::exchange::Format;
use scribant_client_core::{Account, chat};
use scribant_docs::{Document, FRAGMENT};
use time::OffsetDateTime;
use yrs::types::Attrs;
use yrs::types::text::{Diff, YChange};
use yrs::{
    Any, Out, ReadTxn, Text as _, Transact as _, XmlElementPrelim, XmlElementRef, XmlFragment as _,
    XmlOut, XmlTextPrelim, XmlTextRef,
};

use super::super::plan::{Act, Content, DocEdit, NewDocument, Place, Start};
use super::super::team::Naming;
use super::super::{eventually, make};
use super::Player;

/// A person's copy of an open document, kept in step by the document's events.
struct Open {
    viewer: u64,
    mirror: Arc<Mutex<Document>>,
}

impl Player<'_> {
    pub(super) async fn library(
        &mut self,
        act: &Act,
        at: OffsetDateTime,
    ) -> anyhow::Result<Option<String>> {
        let Some(person) = self.team.people.get(act.by()) else {
            return Ok(None);
        };
        let account = &person.account;
        match act {
            Act::Folder { name, group, .. } => {
                let folder = account.create_folder(&self.team.space, name).await?;
                super::super::team::settle_one(account, &folder).await?;
                if let Some(group) = self.team.groups.get(group) {
                    account.grant(&folder, group, "coldline.editor").await?;
                }
                Ok(Some(folder))
            }
            Act::Document(new) => self.new_document(account, new).await,
            Act::DocEdit { document, edit, .. } => {
                let Some(document) = self.made(*document).map(str::to_owned) else {
                    return Ok(None);
                };
                self.edit_document(act.by(), &document, edit, at).await
            }
            Act::Upload {
                folder,
                name,
                content,
                ..
            } => {
                let Some(folder) = self.made(*folder).map(str::to_owned) else {
                    return Ok(None);
                };
                // The person works in the folder open, which the device then keeps (0184).
                crate::device::hold(account, &folder).await?;
                let path = self
                    .world
                    .scratch_file(name, &make::bytes(name, content)?)?;
                account
                    .upload_file(&folder, &path.to_string_lossy(), None)
                    .await?;
                let file = uploaded(account, &folder, name).await?;
                self.versions.insert(file.clone(), 1);
                Ok(Some(file))
            }
            Act::NewVersion { file, content, .. } => {
                let Some(file) = self.made(*file).map(str::to_owned) else {
                    return Ok(None);
                };
                let Some(version) = self.versions.get(&file).map(|v| v + 1) else {
                    return Ok(None);
                };
                // The device holds the newest version first, as someone opening it would.
                crate::device::hold(account, &file).await?;
                holds_version(account, &file, version - 1).await?;
                match content {
                    // Markdown and text are edited in Docs and saved as a version (0115).
                    Content::Text(text) => {
                        account.open_text_file(&file).await?;
                        account.save_text_file(&file, self.team.body(text)?).await?;
                    }
                    other => {
                        let name = account
                            .object(&file)
                            .await?
                            .and_then(|o| o.body.get("name")?.as_str().map(str::to_owned))
                            .context("a file's name")?;
                        let path = self
                            .world
                            .scratch_file(&name, &make::bytes(&name, other)?)?;
                        account
                            .upload_version(&file, &path.to_string_lossy(), None)
                            .await?;
                    }
                }
                eventually("a version uploaded", || async {
                    Ok(account.uploads().await?.is_empty().then_some(()))
                })
                .await?;
                holds_version(account, &file, version).await?;
                self.versions.insert(file, version);
                Ok(None)
            }
            Act::CheckOut { file, .. } => {
                let Some(file) = self.made(*file) else {
                    return Ok(None);
                };
                account.check_out_file(file).await?;
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    async fn new_document(
        &mut self,
        account: &Account,
        new: &NewDocument,
    ) -> anyhow::Result<Option<String>> {
        let parent = match new.place {
            Place::Space => self.team.space.clone(),
            Place::Folder(folder) => match self.made(folder) {
                Some(f) => f.to_owned(),
                None => return Ok(None),
            },
            Place::Templates => account.templates_folder(&self.team.space).await?,
        };
        let document = match &new.start {
            Start::Text(text) => {
                account
                    .import_document(
                        &parent,
                        &new.title,
                        Format::Markdown,
                        text.clone().into_bytes(),
                    )
                    .await?
            }
            Start::Starter(starter) => {
                account
                    .create_from_template(&parent, &new.title, starter, "en")
                    .await?
            }
            Start::Template(template) => {
                let Some(template) = self.made(*template).map(str::to_owned) else {
                    return Ok(None);
                };
                account
                    .create_from_template(&parent, &new.title, &template, "en")
                    .await?
            }
            Start::Empty => account.create_document(&parent, &new.title).await?,
        };
        let refused = super::super::team::settle_all(account).await?;
        if !refused.is_empty() {
            self.refused.extend(
                refused
                    .into_iter()
                    .map(|why| format!("make a document: {why}")),
            );
            return Ok(None);
        }
        // As its writer left it, which whoever works on it next waits for.
        let open = open(account, &document)
            .await
            .with_context(|| format!("opening {:?} once made, in {:?}", new.title, new.place))?;
        eventually("a new document's first words", || async {
            let sent = !account.document_unsent(&document).await?;
            let written = matches!(new.start, Start::Empty) || !texts_of(&open)?.is_empty();
            Ok((sent && written).then_some(()))
        })
        .await?;
        let content = content_of(&open)?;
        account.close_document(&document, open.viewer).await?;
        self.documents.insert(document.clone(), content);
        Ok(Some(document))
    }

    /// One change to a document, by `by`, who opens it, waits until their copy holds it as
    /// the last person left it, changes it, and closes it once the change is sent.
    #[allow(
        clippy::too_many_lines,
        reason = "one arm for each kind of change, as the editor makes it"
    )]
    async fn edit_document(
        &mut self,
        by: usize,
        document: &str,
        edit: &DocEdit,
        at: OffsetDateTime,
    ) -> anyhow::Result<Option<String>> {
        let edit = &renamed(&self.team.naming, edit);
        let person = &self.team.people[by];
        let account = &person.account;
        let open = open(account, document)
            .await
            .with_context(|| format!("{} opening a document to {edit:?}", person.name))?;
        if let Some(wanted) = self.documents.get(document) {
            eventually("a document as it was left, on a device", || async {
                Ok((content_of(&open)? == *wanted).then_some(()))
            })
            .await
            .with_context(|| {
                format!(
                    "{} opening a document: their device holds {}, and it was left as {wanted}",
                    person.name,
                    content_of(&open).unwrap_or_default()
                )
            })?;
        }
        let mentions = |text: &str| -> Vec<String> {
            self.team
                .mentionable
                .iter()
                .filter(|m| text.contains(&format!("@{}", m.name)))
                .map(|m| m.id.to_string())
                .collect()
        };
        let mut made = None;
        match edit {
            DocEdit::Append(text) => {
                let update = change(&open, |fragment, txn| {
                    let at = fragment.len(txn);
                    let paragraph: XmlElementRef =
                        fragment.insert(txn, at, XmlElementPrelim::empty("paragraph"));
                    let words: XmlTextRef = paragraph.insert(txn, 0, XmlTextPrelim::new(""));
                    words.insert(txn, 0, text);
                    Ok(())
                })?;
                account.edit_document(document, open.viewer, update).await?;
            }
            DocEdit::Comment { words, text } => {
                let thread = scribant_model::ObjectId::generate().to_string();
                let short: String = thread.chars().rev().take(8).collect();
                let mark = mark(
                    &format!("comment--{short}"),
                    &[("id", Any::from(thread.as_str()))],
                );
                let update = change(&open, |fragment, txn| {
                    let (text, start, len) = find(fragment, txn, words)?;
                    text.format(txn, start, len, mark);
                    Ok(())
                })?;
                account.edit_document(document, open.viewer, update).await?;
                account
                    .post_document_comment(
                        document,
                        &thread,
                        text,
                        Some(words),
                        None,
                        &mentions(text),
                    )
                    .await?;
                made = Some(thread);
            }
            DocEdit::Reply { thread, text } => {
                let Some(thread) = self.made(*thread).map(str::to_owned) else {
                    return Ok(None);
                };
                let reply = scribant_model::ObjectId::generate().to_string();
                account
                    .post_document_comment(
                        document,
                        &reply,
                        text,
                        None,
                        Some(&thread),
                        &mentions(text),
                    )
                    .await?;
            }
            DocEdit::Insert { .. } | DocEdit::Delete { .. } => {
                let (words, adding) = match edit {
                    DocEdit::Insert { words, text } => (words, Some(text)),
                    DocEdit::Delete { words } => (words, None),
                    _ => return Ok(None),
                };
                let suggestion = chat::new_id();
                let kind = if adding.is_some() {
                    "insertion"
                } else {
                    "deletion"
                };
                let millis = at.unix_timestamp().saturating_mul(1000);
                let mark = mark(
                    kind,
                    &[
                        ("id", Any::from(suggestion.as_str())),
                        ("by", Any::from(person.id.as_str())),
                        ("at", Any::from(millis)),
                    ],
                );
                let update = change(&open, |fragment, txn| {
                    let (found, start, len) = find(fragment, txn, words)?;
                    if let Some(text) = adding {
                        found.insert_with_attributes(txn, start + len, &format!(" {text}"), mark);
                    } else {
                        found.format(txn, start, len, mark);
                    }
                    Ok(())
                })?;
                account.edit_document(document, open.viewer, update).await?;
                made = Some(suggestion);
            }
            DocEdit::Decide { suggestion, accept } => {
                let Some(suggestion) = self.made(*suggestion).map(str::to_owned) else {
                    return Ok(None);
                };
                account
                    .resolve_suggestion(document, &suggestion, *accept)
                    .await?;
            }
            DocEdit::Resolve { thread } => {
                let Some(thread) = self.made(*thread).map(str::to_owned) else {
                    return Ok(None);
                };
                account
                    .resolve_document_thread(document, &thread, true)
                    .await?;
            }
            DocEdit::Version { name } => {
                let newest = account
                    .document_versions(document)
                    .await?
                    .into_iter()
                    .map(|v| v.version)
                    .max();
                if let Some(version) = newest {
                    account
                        .name_document_version(document, version, Some(name))
                        .await?;
                }
            }
        }
        eventually("a document's change sent", || async {
            Ok((!account.document_unsent(document).await?).then_some(()))
        })
        .await?;
        account.close_document(document, open.viewer).await?;
        // As the device now holds it, changes made for the person included.
        let again = self::open(account, document).await?;
        let content = content_of(&again)?;
        account.close_document(document, again.viewer).await?;
        self.documents.insert(document.to_owned(), content);
        Ok(made)
    }
}

/// Waits until `account`'s device has uploaded the file `name` into `folder`, and holds it.
async fn uploaded(account: &Account, folder: &str, name: &str) -> anyhow::Result<String> {
    eventually("an uploaded file", || async {
        if !account.uploads().await?.is_empty() {
            return Ok(None);
        }
        Ok(account
            .children(folder, false)
            .await?
            .into_iter()
            .find(|o| {
                o.type_name == "coldline.files.file"
                    && o.body.get("name").and_then(|n| n.as_str()) == Some(name)
            })
            .map(|o| o.id))
    })
    .await
}

/// Waits until `account`'s device holds `file` at version `wanted` or newer.
async fn holds_version(account: &Account, file: &str, wanted: u64) -> anyhow::Result<()> {
    eventually("a file's version on a device", || async {
        Ok(account.object(file).await?.and_then(|o| {
            let v = o.body.get("file_version")?.as_u64()?;
            (v >= wanted).then_some(())
        }))
    })
    .await
}

/// Opens `document` on `account`'s device, with a copy kept in step with it, once the server
/// has said what the person may do with it: then the device has caught up with the server.
/// A session that does not start, because the device did not yet hold what it needs, is
/// opened again, as the person would open the document again.
async fn open(account: &Account, document: &str) -> anyhow::Result<Open> {
    for _ in 0..12 {
        let mirror = Arc::new(Mutex::new(Document::new()));
        let access: Arc<Mutex<Option<DocumentAccess>>> = Arc::default();
        let sink: DocumentSink = {
            let (mirror, access) = (Arc::clone(&mirror), Arc::clone(&access));
            Arc::new(move |event| match &event {
                DocumentEvent::Updated(update) => {
                    if let Err(error) = mirror
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .apply(update)
                    {
                        tracing::warn!(%error, "a fixture's copy of a document could not take an update");
                    }
                }
                DocumentEvent::Access(given) => {
                    *access.lock().unwrap_or_else(PoisonError::into_inner) = Some(*given);
                }
                DocumentEvent::Ended => {}
            })
        };
        let opened = account.open_document(document, sink).await?;
        if opened.access.is_some() {
            *access.lock().unwrap_or_else(PoisonError::into_inner) = opened.access;
        }
        mirror
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .apply(&opened.state)?;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        while tokio::time::Instant::now() < deadline {
            if access
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_some()
            {
                return Ok(Open {
                    viewer: opened.viewer,
                    mirror,
                });
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        account.close_document(document, opened.viewer).await?;
    }
    anyhow::bail!("a document's session never started on a device")
}

/// The copy's content as Scribant Rich Text, marks and all.
fn content_of(open: &Open) -> anyhow::Result<serde_json::Value> {
    Ok(open
        .mirror
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .rich_text()?)
}

/// The document's paragraphs' words.
fn texts_of(open: &Open) -> anyhow::Result<Vec<String>> {
    let mirror = open.mirror.lock().unwrap_or_else(PoisonError::into_inner);
    let doc = mirror.doc()?;
    let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
    let txn = doc.transact();
    Ok(texts(&fragment, &txn)
        .iter()
        .map(|t| plain(t, &txn))
        .filter(|t| !t.is_empty())
        .collect())
}

/// A change made to the copy, as the update the editor would send.
fn change(
    open: &Open,
    edit: impl FnOnce(&yrs::XmlFragmentRef, &mut yrs::TransactionMut) -> anyhow::Result<()>,
) -> anyhow::Result<Vec<u8>> {
    let mirror = open.mirror.lock().unwrap_or_else(PoisonError::into_inner);
    let doc = mirror.doc()?;
    let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
    let mut txn = doc.transact_mut();
    edit(&fragment, &mut txn)?;
    Ok(txn.encode_update_v1())
}

fn texts<T: ReadTxn>(fragment: &yrs::XmlFragmentRef, txn: &T) -> Vec<XmlTextRef> {
    fragment
        .successors(txn)
        .filter_map(|node| match node {
            XmlOut::Text(text) => Some(text),
            _ => None,
        })
        .collect()
}

/// A paragraph's words, without their marks.
fn plain<T: ReadTxn>(text: &XmlTextRef, txn: &T) -> String {
    text.diff(txn, YChange::identity)
        .into_iter()
        .filter_map(|Diff { insert, .. }| match insert {
            Out::Any(Any::String(s)) => Some(s.to_string()),
            _ => None,
        })
        .collect()
}

/// The paragraph holding the first `words`, and where they are in it, in UTF-16 units.
fn find<T: ReadTxn>(
    fragment: &yrs::XmlFragmentRef,
    txn: &T,
    words: &str,
) -> anyhow::Result<(XmlTextRef, u32, u32)> {
    let units = |s: &str| u32::try_from(s.encode_utf16().count()).unwrap_or(u32::MAX);
    for text in texts(fragment, txn) {
        let plain = plain(&text, txn);
        if let Some(at) = plain.find(words) {
            return Ok((text.clone(), units(&plain[..at]), units(words)));
        }
    }
    anyhow::bail!("a document step's words are not in it: {words:?}")
}

/// A mark with these fields, as the editor's binding writes it.
fn mark(name: &str, fields: &[(&str, Any)]) -> Attrs {
    let map: HashMap<String, Any> = fields
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect();
    let mut attrs = Attrs::new();
    attrs.insert(Arc::from(name), Any::Map(Arc::new(map)));
    attrs
}

/// `edit` in the team's names: its words and texts name the team's people and product, so the
/// words it finds are those its team's earlier edits wrote (decision 0167).
fn renamed(naming: &Naming, edit: &DocEdit) -> DocEdit {
    match edit {
        DocEdit::Append(text) => DocEdit::Append(naming.text(text)),
        DocEdit::Comment { words, text } => DocEdit::Comment {
            words: naming.text(words),
            text: naming.text(text),
        },
        DocEdit::Reply { thread, text } => DocEdit::Reply {
            thread: *thread,
            text: naming.text(text),
        },
        DocEdit::Insert { words, text } => DocEdit::Insert {
            words: naming.text(words),
            text: naming.text(text),
        },
        DocEdit::Delete { words } => DocEdit::Delete {
            words: naming.text(words),
        },
        DocEdit::Decide { suggestion, accept } => DocEdit::Decide {
            suggestion: *suggestion,
            accept: *accept,
        },
        DocEdit::Resolve { thread } => DocEdit::Resolve { thread: *thread },
        DocEdit::Version { name } => DocEdit::Version { name: name.clone() },
    }
}
