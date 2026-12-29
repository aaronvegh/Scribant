//! Documents in and out of Scribant (spec 8.4, decision 0111): made new, made from a
//! template, imported from Markdown or Word, and exported as Markdown, Word or PDF.
//!
//! - **A new document** is made through the outbox, so it works offline. Content it starts
//!   with, from a template or a file, is kept on the device as the document's first edit, and
//!   sent in a document session once the server has the document.
//! - **Templates** are a space's Templates container's documents, and the built-in starters
//!   (meeting notes, a project brief and a spec), in the user's language where there is one.
//!   A template from the space is read as the device holds it, brought up to date first when
//!   online.
//! - **Importing** reads the file on the device. A Word file's images become files beside the
//!   document, each with an id chosen now, so the document names them at once and shows them
//!   from the cache while they upload.
//! - **Exporting** as Markdown or Word is done on the device, from what it holds, with the
//!   images it holds or can fetch; as PDF, by the server, which reads the document as the user.

use serde::{Deserialize, Serialize};
use std::rc::Rc;
use ts_rs::TS;

use scribant_formats::docx::{self, MAX_IMAGE_BYTES, Picture};
use scribant_formats::markdown;
use scribant_model::{ObjectId, State, builtin};
use scribant_proto::scribant_capnp::byte_sink;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::client::{Account, parse_id};
use crate::engine::Shared;
use crate::error::{ClientError, Result};
use crate::files::{Attached, content_within};
use crate::mutation::Op;

/// The largest Markdown file imported.
pub const MAX_MARKDOWN_BYTES: usize = 16 << 20;

/// The longest title a document may have.
const MAX_TITLE: usize = 255;

/// A file format a document comes in or goes out as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Format {
    /// Markdown: `CommonMark` with tables and strikethrough.
    Markdown,
    /// A Word document.
    Docx,
    /// A PDF; export only, made by the server.
    Pdf,
}

/// A template offered under New from template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TemplateView {
    /// What [`Account::create_from_template`] takes: a document's id, or `starter:` and the
    /// starter's name.
    pub id: String,
    /// The document's title, or the starter's in English; a client names a starter in the
    /// user's language by [`Self::starter`].
    pub title: String,
    /// The starter's name, such as `meeting-notes`, for one built in.
    pub starter: Option<String>,
}

/// A built-in template: its name, its English title, and its Markdown by locale.
type Starter = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// The built-in templates.
const STARTERS: &[Starter] = &[
    (
        "meeting-notes",
        "Meeting notes",
        &[("en", include_str!("../starters/en/meeting-notes.md"))],
    ),
    (
        "project-brief",
        "Project brief",
        &[("en", include_str!("../starters/en/project-brief.md"))],
    ),
    (
        "spec",
        "Specification",
        &[("en", include_str!("../starters/en/spec.md"))],
    ),
];

/// A starter's Markdown in `locale`, such as `fr-CA`: its own, its language's, or English.
fn starter_markdown(name: &str, locale: &str) -> Option<&'static str> {
    let (_, _, texts) = STARTERS.iter().find(|(n, _, _)| *n == name)?;
    let language = locale.split(['-', '_']).next().unwrap_or(locale);
    [locale, language, "en"]
        .iter()
        .find_map(|want| texts.iter().find(|(l, _)| l == want).map(|(_, t)| *t))
}

fn title_of(title: &str) -> Result<String> {
    let title = title.trim();
    if title.is_empty() {
        return Err(ClientError::NotAllowed("a document needs a title".into()));
    }
    if title.chars().count() > MAX_TITLE {
        return Err(ClientError::NotAllowed(format!(
            "a title has at most {MAX_TITLE} characters"
        )));
    }
    Ok(title.to_owned())
}

fn invalid(error: impl std::fmt::Display) -> ClientError {
    ClientError::NotAllowed(error.to_string())
}

impl Account {
    /// Makes an empty document titled `title` in a space, My files, a folder or a space's
    /// templates, through the outbox, so it works offline. Returns its id.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if `parent` is not an id or the title is empty or too
    /// long; [`ClientError::Storage`] if the outbox cannot be written.
    pub async fn create_document(&self, parent: &str, title: &str) -> Result<String> {
        let parent = parse_id(parent)?;
        let title = title_of(title)?;
        self.make_document(parent, title, None).await
    }

    /// Makes a document, starting with `content` if given.
    async fn make_document(
        &self,
        parent: ObjectId,
        title: String,
        content: Option<Value>,
    ) -> Result<String> {
        let object = ObjectId::from_uuid(Uuid::now_v7());
        if let Some(content) = content {
            let update = scribant_docs::update_from_rich_text(&content).map_err(invalid)?;
            // Kept first, so that the session the create's answer starts finds it.
            self.handle
                .call(move |shared| {
                    shared.with_store(|s| s.keep_document_update(object, &update, true))?;
                    Ok(())
                })
                .await?;
        }
        self.enqueue(Op::Create {
            object,
            type_name: builtin::document().as_str().to_owned(),
            parent,
            body: json!({ "title": title }),
            owner: None,
            inherits: true,
            classification: None,
            retention_class: None,
        })
        .await?;
        tracing::info!(document = %object, "document made");
        Ok(object.to_string())
    }

    /// The templates offered when making a document in `space`: the documents in its
    /// Templates container the device holds, then the built-in starters. Online, the
    /// container is made if the space has none; offline, a space whose container has not
    /// synced offers only the starters.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if `space` is not an id; [`ClientError::Refused`] if the
    /// user cannot see the space.
    pub async fn templates(&self, space: &str) -> Result<Vec<TemplateView>> {
        let space = parse_id(space)?;
        let mut views = Vec::new();
        if let Some(container) = self.templates_container(space).await? {
            let held = self
                .handle
                .call(move |shared| shared.with_store(|s| s.children(container)))
                .await?;
            views.extend(
                held.into_iter()
                    .filter(|o| o.type_ref.name == builtin::document() && o.state == State::Live)
                    .map(|o| TemplateView {
                        id: o.id.to_string(),
                        title: o
                            .body
                            .get("title")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        starter: None,
                    }),
            );
        }
        views.extend(STARTERS.iter().map(|(name, title, _)| TemplateView {
            id: format!("starter:{name}"),
            title: (*title).to_owned(),
            starter: Some((*name).to_owned()),
        }));
        Ok(views)
    }

    /// The id of `space`'s Templates container: where templates are added, by those who may
    /// edit the space. Held on the device once it has synced; otherwise made by the server if
    /// the space has none, which needs the device to be online.
    ///
    /// # Errors
    /// [`ClientError::Network`] when offline and the device holds none;
    /// [`ClientError::Refused`] if the user cannot see the space.
    pub async fn templates_folder(&self, space: &str) -> Result<String> {
        let space = parse_id(space)?;
        self.templates_container(space)
            .await?
            .map(|id| id.to_string())
            .ok_or_else(|| {
                ClientError::Network("this needs the server, and the device is offline".into())
            })
    }

    async fn templates_container(&self, space: ObjectId) -> Result<Option<ObjectId>> {
        self.handle
            .call_async(move |shared| async move {
                let held = shared.with_store(|s| s.children(space))?;
                if let Some(found) = held
                    .iter()
                    .find(|o| o.type_ref.name == builtin::templates() && o.state == State::Live)
                {
                    return Ok(Some(found.id));
                }
                let Ok(files) = shared.files_online() else {
                    return Ok(None);
                };
                let mut request = files.templates_request();
                request.get().set_space(space.as_uuid().as_bytes());
                let response = request.send().promise.await?;
                let id = crate::library::uuid(response.get()?.get_container()?.get_id()?)?;
                Ok(Some(parse_id(&id)?))
            })
            .await
    }

    /// Makes a document titled `title` in `parent` from a template, as
    /// [`Account::templates`] names it: a starter, in `locale`'s language where there is one,
    /// or a document, as the device holds it, brought up to date first when online. Works
    /// offline with a starter or a template the device holds.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] for an unknown starter, a title that is empty or too long,
    /// or a template the device does not hold while offline.
    pub async fn create_from_template(
        &self,
        parent: &str,
        title: &str,
        template: &str,
        locale: &str,
    ) -> Result<String> {
        let parent = parse_id(parent)?;
        let title = title_of(title)?;
        let content = if let Some(name) = template.strip_prefix("starter:") {
            let text = starter_markdown(name, locale)
                .ok_or_else(|| ClientError::NotAllowed(format!("no starter `{name}`")))?;
            markdown::import(text).map_err(invalid)?
        } else {
            let id = parse_id(template)?;
            self.handle
                .call_async(move |shared| async move {
                    if shared.online().is_ok()
                        && let Err(error) = crate::documents::fetch(&shared, id).await
                    {
                        tracing::warn!(template = %id, %error, "a template was not brought up to date");
                    }
                    let held = shared.with_store(|s| s.load_document(id))?;
                    let content = held.rich_text().map_err(invalid)?;
                    let empty = content["content"].as_array().is_none_or(Vec::is_empty);
                    if empty && shared.with_store(|s| s.object(id))?.is_none() {
                        return Err(ClientError::NotAllowed(
                            "this template is not on this device yet".into(),
                        ));
                    }
                    Ok(content)
                })
                .await?
        };
        self.make_document(parent, title, Some(content)).await
    }

    /// Imports a Markdown or Word file as a new document titled `title` in `parent`. A Word
    /// file's images are uploaded into `parent` as files, named after the document, and shown
    /// from the cache until they arrive. Works offline.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if the file is not one of the format, is too large, or
    /// makes a document that breaks the format's limits; or if `format` is PDF.
    pub async fn import_document(
        &self,
        parent: &str,
        title: &str,
        format: Format,
        bytes: Vec<u8>,
    ) -> Result<String> {
        let parent = parse_id(parent)?;
        let title = title_of(title)?;
        let content = match format {
            Format::Markdown => {
                if bytes.len() > MAX_MARKDOWN_BYTES {
                    return Err(ClientError::NotAllowed(
                        "the Markdown file is too large".into(),
                    ));
                }
                let text = String::from_utf8(bytes).map_err(|_| {
                    ClientError::NotAllowed("the Markdown file is not UTF-8 text".into())
                })?;
                markdown::import(text.trim_start_matches('\u{feff}')).map_err(invalid)?
            }
            Format::Docx => {
                let read = tokio::task::spawn_blocking(move || docx::import(&bytes))
                    .await
                    .map_err(|e| ClientError::Storage(format!("reading a Word file: {e}")))?
                    .map_err(invalid)?;
                let mut text = serde_json::to_string(&read.content).map_err(invalid)?;
                for (n, image) in read.images.into_iter().enumerate() {
                    let file = ObjectId::from_uuid(Uuid::now_v7());
                    // A placeholder is a UUID, which appears only where it names its image.
                    text = text.replace(&image.placeholder.to_string(), &file.to_string());
                    let extension = image.media_type.trim_start_matches("image/");
                    let name = format!("{title} {}.{extension}", n + 1).replace(['/', '\\'], "-");
                    self.queue_chosen(
                        Some(parent),
                        file,
                        name,
                        image.media_type.to_owned(),
                        Attached::Bytes(image.bytes),
                    )
                    .await?;
                }
                serde_json::from_str(&text).map_err(invalid)?
            }
            Format::Pdf => {
                return Err(ClientError::NotAllowed(
                    "a PDF cannot be imported as a document".into(),
                ));
            }
        };
        self.make_document(parent, title, Some(content)).await
    }

    /// A document as a Markdown, Word or PDF file. Markdown and Word are made on the device
    /// from what it holds, brought up to date first when online, and offline too; a Word file
    /// shows the images the device holds or can fetch. A PDF is made by the server, from the document as it stores it, and needs the
    /// device to be online.
    ///
    /// # Errors
    /// [`ClientError::Network`] for a PDF while offline; [`ClientError::Refused`] if the
    /// server cannot make one.
    pub async fn export_document(&self, document: &str, format: Format) -> Result<Vec<u8>> {
        let id = parse_id(document)?;
        self.handle
            .call_async(move |shared| async move {
                if format != Format::Pdf
                    && shared.online().is_ok()
                    && let Err(error) = crate::documents::fetch(&shared, id).await
                {
                    tracing::warn!(document = %id, %error, "a document was not brought up to date");
                }
                match format {
                    Format::Pdf => pdf(&shared, id).await,
                    Format::Markdown => {
                        Ok(markdown::export(&held_content(&shared, id)?).into_bytes())
                    }
                    Format::Docx => {
                        let content = held_content(&shared, id)?;
                        let title = shared
                            .with_store(|s| s.object(id))?
                            .and_then(|o| {
                                o.body
                                    .get("title")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned)
                            })
                            .unwrap_or_default();
                        let mut pictures = std::collections::HashMap::new();
                        for file in scribant_formats::image_files(&content) {
                            if let Some(picture) = picture(&shared, &file).await {
                                pictures.insert(file, picture);
                            }
                        }
                        tokio::task::spawn_blocking(move || {
                            docx::export(&content, &title, &mut |f| pictures.get(f).cloned())
                        })
                        .await
                        .map_err(|e| ClientError::Storage(format!("writing a Word file: {e}")))?
                        .map_err(invalid)
                    }
                }
            })
            .await
    }
}

/// A document's content as the device holds it, open or not.
fn held_content(shared: &Shared, id: ObjectId) -> Result<Value> {
    if let Some(open) = shared.documents().open.get(&id) {
        return open.document.rich_text().map_err(invalid);
    }
    shared
        .with_store(|s| s.load_document(id))?
        .rich_text()
        .map_err(invalid)
}

/// An image the device holds, or fetches while online, within the limits on images in a Word
/// file; `None` if it cannot be had, when the image is written as its description.
async fn picture(shared: &Rc<Shared>, file: &str) -> Option<Picture> {
    let id = file.parse::<ObjectId>().ok()?;
    let bytes = match content_within(shared, id, MAX_IMAGE_BYTES).await {
        Ok(bytes) => bytes?,
        Err(error) => {
            tracing::debug!(%file, %error, "an image is left out of an export");
            return None;
        }
    };
    let media_type = docx::image_type(&bytes)?.to_owned();
    Some(Picture { bytes, media_type })
}

/// The document as a PDF, from the server.
async fn pdf(shared: &Shared, id: ObjectId) -> Result<Vec<u8>> {
    let files = shared.files_online()?;
    let collected = Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink: byte_sink::Client = capnp_rpc::new_client(Collect {
        bytes: Rc::clone(&collected),
    });
    let mut request = files.export_pdf_request();
    request.get().set_document(id.as_uuid().as_bytes());
    request.get().set_sink(sink);
    let response = request.send().promise.await?;
    let size = response.get()?.get_size();
    let pdf = collected.take();
    if pdf.len() as u64 != size || !pdf.starts_with(b"%PDF-") {
        return Err(ClientError::Protocol("the PDF did not arrive whole".into()));
    }
    Ok(pdf)
}

/// Gathers what the server sends of a PDF, within the converter's limit on one.
struct Collect {
    bytes: Rc<std::cell::RefCell<Vec<u8>>>,
}

impl byte_sink::Server for Collect {
    async fn part(
        self: capnp::capability::Rc<Self>,
        params: byte_sink::PartParams,
    ) -> std::result::Result<(), capnp::Error> {
        let part = params.get()?.get_bytes()?;
        let mut bytes = self.bytes.borrow_mut();
        if bytes.len() as u64 + part.len() as u64 > MAX_PDF_BYTES {
            return Err(capnp::Error::failed("the PDF is too large".into()));
        }
        bytes.extend_from_slice(part);
        Ok(())
    }
}

/// The largest PDF taken, as the converter makes at most (decision 0110).
const MAX_PDF_BYTES: u64 = 256 << 20;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_starter_imports() {
        for (name, _, texts) in STARTERS {
            for (locale, text) in *texts {
                let doc = markdown::import(text).unwrap();
                assert_eq!(doc["content"][0]["type"], "heading", "{name} in {locale}");
            }
        }
    }

    #[test]
    fn a_starter_falls_back_to_its_language_then_english() {
        let en = starter_markdown("spec", "en").unwrap();
        assert_eq!(starter_markdown("spec", "en-GB"), Some(en));
        assert_eq!(starter_markdown("spec", "fr_CA"), Some(en));
        assert_eq!(starter_markdown("nothing", "en"), None);
    }

    #[test]
    fn a_title_is_needed_and_limited() {
        assert!(title_of("  ").is_err());
        assert_eq!(title_of(" Plan ").unwrap(), "Plan");
        assert!(title_of(&"x".repeat(256)).is_err());
    }
}
