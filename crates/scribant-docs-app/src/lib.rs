//! Scribant's Docs app (spec 8.4, decision 0108): comments on documents, their threads resolved
//! and reopened, and versions named.
//!
//! It is built in, and does all its work through the SDK alone (spec 7.8, decision 0029). Its
//! annotation kinds are the platform's (`scribant_model::builtin`) and belong to it: the store
//! writes them only while this app acts for someone, so the rules below hold however a client
//! calls. A document's content is not the app's: it is edited in a document session (decision
//! 0107), where the comment marks and suggestions are checked.
//!
//! Every action takes JSON input and gives the annotations it set as JSON data:
//!
//! | Action | Input | Does |
//! | --- | --- | --- |
//! | `comment.post` | `document`, `id`, `text`, `quote` or `thread`, and `mentions` | Starts a thread on the words marked with `id`, or replies in `thread`; tells those it mentions, and the others in the thread (decision 0114) |
//! | `comment.edit` | `document`, `comment`, `text` | Changes the author's own comment |
//! | `comment.delete` | `document`, `comment` | Deletes a comment, for its author or a manager; deleting a thread's first deletes the thread |
//! | `thread.resolve` | `document`, `thread`, `resolved` | Resolves a thread, or reopens it |
//! | `version.name` | `document`, `version`, `name` | Names one of the document's versions |
//! | `version.unname` | `document`, `version` | Takes a version's name away |
//! | `item.star` | `item`, `starred` | Stars a folder, file or document for the user, or unstars it (decision 0112) |
//!
//! The rules it keeps: a comment's id is new on the document, and a reply's thread is one that
//! exists; a reply reopens a resolved thread; only a comment's author changes it; and a version
//! named is one the document has had. Commenting needs `comment` on the document, and naming a
//! version `edit`, which the store checks. A star is private, and needs only `view`.

use scribant_sdk::{
    Action, Annotation, App, BoxFuture, Error, Object, Outcome, Result, Sdk, TypeName, Value,
    input, json,
};

/// The app's manifest. Its kinds are built in, so it declares only who it is and what it may
/// reach: documents and their annotations, and telling people of comments (decision 0114).
pub const MANIFEST: &str = r#"
[plugin]
id        = "coldline.docs"
name      = "Docs"
version   = "1.0.0"
sdk       = "1"
publisher = "Scribant"

[scopes]
types  = { "coldline.docs.*" = ["read", "write"], "coldline.files.folder" = ["read"], "coldline.files.file" = ["read"] }
notify = true
"#;

/// The Docs app.
#[derive(Debug, Default, Clone, Copy)]
pub struct Docs;

/// The names the app uses.
mod names {
    pub(crate) const DOCUMENT: &str = "coldline.docs.document";
    pub(crate) const COMMENT: &str = "coldline.docs.comment";
    pub(crate) const THREAD: &str = "coldline.docs.thread";
    pub(crate) const VERSION: &str = "coldline.docs.version";
    pub(crate) const STARRED: &str = "coldline.docs.starred";
    /// What may be starred.
    pub(crate) const STARRABLE: [&str; 3] =
        [DOCUMENT, "coldline.files.folder", "coldline.files.file"];
}

/// A name the app knows is valid.
fn name(text: &str) -> Result<TypeName> {
    // The names are constants here, so a failure is a bug, not the user's doing.
    text.parse().map_err(|_| Error::Failed)
}

impl App for Docs {
    fn manifest(&self) -> &'static str {
        MANIFEST
    }

    fn on_action<'a>(&'a self, sdk: &'a Sdk, action: &'a Action) -> BoxFuture<'a, Result<Outcome>> {
        Box::pin(async move {
            let input = &action.input;
            let data = match action.name.as_str() {
                "comment.post" => post(sdk, input).await?,
                "comment.edit" => edit(sdk, input).await?,
                "comment.delete" => delete(sdk, input).await?,
                "thread.resolve" => resolve(sdk, input).await?,
                "version.name" => name_version(sdk, input).await?,
                "version.unname" => unname_version(sdk, input).await?,
                "item.star" => star(sdk, input).await?,
                other => return Err(Error::Refused(format!("Docs has no action `{other}`"))),
            };
            Ok(Outcome::none().with_data(data))
        })
    }
}

/// The document `input` names, refusing anything else.
async fn document(sdk: &Sdk, input: &Value) -> Result<Object> {
    let object = sdk.objects().get(input::id(input, "document")?).await?;
    if object.type_ref.name.as_str() != names::DOCUMENT {
        return Err(Error::Refused("this is not a document".into()));
    }
    Ok(object)
}

/// The comments on a document the user may see.
async fn comments(sdk: &Sdk, document: &Object) -> Result<Vec<Annotation>> {
    Ok(sdk
        .annotations()
        .on(document.id)
        .await?
        .into_iter()
        .filter(|a| a.kind.as_str() == names::COMMENT)
        .collect())
}

/// A comment's thread: its own id for a thread's first comment.
fn thread_of(comment: &Annotation) -> Option<&str> {
    comment.value.get("thread").and_then(Value::as_str)
}

/// Whether `comments` hold the first comment of `thread`.
fn thread_exists(comments: &[Annotation], thread: &str) -> bool {
    comments
        .iter()
        .any(|c| c.key == thread && thread_of(c) == Some(thread))
}

/// The comment `input` names, by its id.
fn find<'a>(comments: &'a [Annotation], id: &str) -> Result<&'a Annotation> {
    comments.iter().find(|c| c.key == id).ok_or(Error::NotFound)
}

/// `comment.post`: starts a thread, or replies in one.
async fn post(sdk: &Sdk, input: &Value) -> Result<Value> {
    let document = document(sdk, input).await?;
    // The id the editor's mark already carries, so it is the client's to choose.
    let id = input::id(input, "id")?.to_string();
    let text = input::text(input, "text")?;
    let thread = input::optional_id(input, "thread")?.map(|t| t.to_string());
    let mut mentions = input::optional_principals(input, "mentions")?;
    mentions.dedup();
    let existing = comments(sdk, &document).await?;
    if existing.iter().any(|c| c.key == id) {
        return Err(Error::Refused(
            "a comment with this id is already on the document".into(),
        ));
    }
    let value = match &thread {
        None => {
            let mut value = json!({ "thread": id, "text": text });
            if let Some(quote) = input::optional_text(input, "quote")? {
                value["quote"] = json!(quote);
            }
            value
        }
        Some(thread) => {
            if !thread_exists(&existing, thread) {
                return Err(Error::NotFound);
            }
            reopen(sdk, &document, thread).await?;
            json!({ "thread": thread, "text": text })
        }
    };
    let mut value = value;
    if !mentions.is_empty() {
        value["mentions"] = json!(mentions);
    }
    let comment = sdk
        .annotations()
        .set(document.id, &name(names::COMMENT)?, &id, value)
        .await?;
    tell(
        sdk,
        &document,
        thread.as_deref(),
        &existing,
        &mentions,
        text,
    )
    .await?;
    Ok(json!({ "comment": comment }))
}

/// Tells those a new comment mentions, and, for a reply, the others who wrote in its thread
/// (decision 0114). No one is told twice, nor of their own comment; the store tells only those
/// who may view the document.
async fn tell(
    sdk: &Sdk,
    document: &Object,
    thread: Option<&str>,
    existing: &[Annotation],
    mentions: &[scribant_sdk::PrincipalId],
    text: &str,
) -> Result<()> {
    let me = sdk.context().user;
    let title = document
        .body
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let quoted = excerpt(text);
    let mentioned: Vec<_> = mentions.iter().copied().filter(|p| *p != me).collect();
    if !mentioned.is_empty() {
        sdk.notifications()
            .send(
                document.id,
                &mentioned,
                title,
                Some(&format!("Mentioned you in a comment: {quoted}")),
            )
            .await?;
    }
    if let Some(thread) = thread {
        let mut others = Vec::new();
        for c in existing.iter().filter(|c| thread_of(c) == Some(thread)) {
            if let Some(holder) = c.holder
                && holder != me
                && !mentioned.contains(&holder)
                && !others.contains(&holder)
            {
                others.push(holder);
            }
        }
        if !others.is_empty() {
            sdk.notifications()
                .send(
                    document.id,
                    &others,
                    title,
                    Some(&format!("Replied in a thread you’re in: {quoted}")),
                )
                .await?;
        }
    }
    Ok(())
}

/// The start of a comment, to show in a notification.
fn excerpt(text: &str) -> String {
    const MOST: usize = 140;
    let text = text.trim();
    if text.chars().count() <= MOST {
        return text.to_owned();
    }
    let cut: String = text.chars().take(MOST).collect();
    format!("{}…", cut.trim_end())
}

/// Reopens a resolved thread, as a reply does.
async fn reopen(sdk: &Sdk, document: &Object, thread: &str) -> Result<()> {
    let resolved = sdk
        .annotations()
        .on(document.id)
        .await?
        .into_iter()
        .any(|a| {
            a.kind.as_str() == names::THREAD
                && a.key == thread
                && a.value.get("resolved").and_then(Value::as_bool) == Some(true)
        });
    if resolved {
        sdk.annotations()
            .set(
                document.id,
                &name(names::THREAD)?,
                thread,
                json!({ "resolved": false }),
            )
            .await?;
    }
    Ok(())
}

/// `comment.edit`: changes the author's own comment.
async fn edit(sdk: &Sdk, input: &Value) -> Result<Value> {
    let document = document(sdk, input).await?;
    let id = input::id(input, "comment")?.to_string();
    let existing = comments(sdk, &document).await?;
    let comment = find(&existing, &id)?;
    if comment.holder != Some(sdk.context().user) {
        return Err(Error::Denied {
            action: "edit".into(),
        });
    }
    let mut value = comment.value.clone();
    value["text"] = json!(input::text(input, "text")?);
    let edited = sdk
        .annotations()
        .set(document.id, &name(names::COMMENT)?, &id, value)
        .await?;
    Ok(json!({ "comment": edited }))
}

/// `comment.delete`: deletes a comment. Someone else's needs `manage`, which the store checks.
/// A thread's first comment takes the thread with it.
async fn delete(sdk: &Sdk, input: &Value) -> Result<Value> {
    let document = document(sdk, input).await?;
    let id = input::id(input, "comment")?.to_string();
    let existing = comments(sdk, &document).await?;
    let comment = find(&existing, &id)?;
    let me = sdk.context().user;
    let kind = name(names::COMMENT)?;
    let mut deleted = Vec::new();
    if thread_of(comment) == Some(id.as_str()) {
        // Its replies first, so that a refusal leaves the thread whole.
        let replies: Vec<&Annotation> = existing
            .iter()
            .filter(|c| c.key != id && thread_of(c) == Some(id.as_str()))
            .collect();
        if replies.iter().any(|r| r.holder != Some(me))
            && !sdk.objects().verbs(document.id).await?.contains("manage")
        {
            return Err(Error::Denied {
                action: "manage".into(),
            });
        }
        for reply in replies {
            let holder = reply.holder.filter(|h| *h != me);
            sdk.annotations()
                .clear(document.id, &kind, &reply.key, holder)
                .await?;
            deleted.push(reply.key.clone());
        }
        sdk.annotations()
            .clear(document.id, &name(names::THREAD)?, &id, None)
            .await?;
    }
    let holder = comment.holder.filter(|h| *h != me);
    sdk.annotations()
        .clear(document.id, &kind, &id, holder)
        .await?;
    deleted.push(id);
    Ok(json!({ "deleted": deleted }))
}

/// `thread.resolve`: resolves a thread, or reopens it.
async fn resolve(sdk: &Sdk, input: &Value) -> Result<Value> {
    let document = document(sdk, input).await?;
    let thread = input::id(input, "thread")?.to_string();
    let resolved =
        input::optional_bool(input, "resolved")?.ok_or_else(|| input::bad("resolved"))?;
    if !thread_exists(&comments(sdk, &document).await?, &thread) {
        return Err(Error::NotFound);
    }
    let set = sdk
        .annotations()
        .set(
            document.id,
            &name(names::THREAD)?,
            &thread,
            json!({ "resolved": resolved }),
        )
        .await?;
    Ok(json!({ "thread": set }))
}

/// The version `input` names: one the document has had.
fn version(input: &Value, document: &Object) -> Result<u64> {
    let version = input::value(input, "version")?
        .as_u64()
        .ok_or_else(|| input::bad("version"))?;
    if version == 0 || version > document.version {
        return Err(Error::Refused(format!(
            "the document has no version {version}"
        )));
    }
    Ok(version)
}

/// `version.name`: names one of the document's versions.
async fn name_version(sdk: &Sdk, input: &Value) -> Result<Value> {
    let document = document(sdk, input).await?;
    let version = version(input, &document)?;
    let named = sdk
        .annotations()
        .set(
            document.id,
            &name(names::VERSION)?,
            &version.to_string(),
            json!({ "name": input::text(input, "name")? }),
        )
        .await?;
    Ok(json!({ "version": named }))
}

/// `version.unname`: takes a version's name away.
async fn unname_version(sdk: &Sdk, input: &Value) -> Result<Value> {
    let document = document(sdk, input).await?;
    let version = version(input, &document)?;
    sdk.annotations()
        .clear(
            document.id,
            &name(names::VERSION)?,
            &version.to_string(),
            None,
        )
        .await?;
    Ok(json!({ "version": version }))
}

/// `item.star`: stars a folder, file or document for the user, or unstars it.
async fn star(sdk: &Sdk, input: &Value) -> Result<Value> {
    let item = sdk.objects().get(input::id(input, "item")?).await?;
    if !names::STARRABLE.contains(&item.type_ref.name.as_str()) {
        return Err(Error::Refused(
            "only folders, files and documents are starred".into(),
        ));
    }
    let starred = input
        .get("starred")
        .and_then(Value::as_bool)
        .ok_or_else(|| Error::Refused("`starred` is true or false".into()))?;
    let kind = name(names::STARRED)?;
    if starred {
        sdk.annotations().set(item.id, &kind, "", json!({})).await?;
    } else {
        sdk.annotations().clear(item.id, &kind, "", None).await?;
    }
    Ok(json!({ "item": item.id, "starred": starred }))
}
