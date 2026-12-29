//! DOCX to and from Scribant Rich Text (spec 8.4, decision 0111), for importing and exporting
//! documents as Word files.
//!
//! [`export`] writes a document Word, Pages and LibreOffice open as an ordinary one: headings,
//! paragraphs and their marks, links, lists, tables, images and code, in styles of its own. What
//! Word has no element for is written in a way it keeps when the file is edited and saved:
//!
//! - a quote, a list and a code block are each a content control (`w:sdt`) tagged
//!   `coldline:blockquote`, `coldline:bulletList`, `coldline:orderedList` or
//!   `coldline:codeBlock:<language>`, which shows nothing of itself, around paragraphs styled
//!   and numbered as Word's own;
//! - a mention is a link to `coldline:user/<id>`, `coldline:group/<id>`, `coldline:here` or
//!   `coldline:channel`, whose words are `@` and its label;
//! - a header cell outside a table's repeated header rows is marked as its first column.
//!
//! [`import`] reads those back exactly, so a document round trips. It also reads documents made
//! elsewhere: headings by their styles or outline level, quotes and code by their styles,
//! lists by their numbering, links, hyperlink fields, tracked insertions (deletions are left
//! out), tables with merged cells, and images in PNG, JPEG, GIF or WebP, each returned for
//! the caller to keep as a file. Text boxes, footnotes, comments, headers and footers are
//! not read.
//!
//! A DOCX file is untrusted. The package and each part are limited in size before they are
//! read, XML entities are never expanded, and the document made is checked against the
//! format's limits for documents.

use std::io::{Cursor, Read as _};

use serde_json::Value;
use uuid::Uuid;
use zip::ZipArchive;

mod read;
mod write;
mod xml;

pub use write::export;

/// The largest DOCX file read, as for a preview (decision 0110).
pub const MAX_DOCX_BYTES: usize = 128 << 20;

/// The most entries a package may hold.
const MAX_ENTRIES: usize = 10_000;

/// The largest XML part read.
const MAX_PART_BYTES: u64 = 64 << 20;

/// The largest image read.
pub const MAX_IMAGE_BYTES: u64 = 32 << 20;

/// The most bytes of images read from one file.
const MAX_IMAGES_BYTES: u64 = 256 << 20;

/// The most images read from one file.
const MAX_IMAGES: usize = 1_000;

/// Why a DOCX file could not be read or written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DocxError {
    /// It is not a Word document: not a ZIP package, or without its document part.
    #[error("not a Word document: {0}")]
    Malformed(String),
    /// It, or a part of it, is larger than is read.
    #[error("the Word document is too large: {0}")]
    TooLarge(&'static str),
    /// The document read breaks the format's limits, as one too long does.
    #[error("the document cannot be imported: {0}")]
    Invalid(String),
    /// The package could not be written.
    #[error("the Word document could not be written: {0}")]
    Write(String),
}

/// A document read from a DOCX file.
#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    /// The content, checked, in canonical form. Each image names one of [`Self::images`] by
    /// its `placeholder`, which the caller replaces with the file it keeps the image as.
    pub content: Value,
    /// The images the document shows, each once.
    pub images: Vec<Image>,
}

/// An image in a DOCX file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// The id the content gives it until it is a file.
    pub placeholder: Uuid,
    /// `image/png`, `image/jpeg`, `image/gif` or `image/webp`, from its bytes.
    pub media_type: &'static str,
    /// Its name in the package, such as `image1.png`.
    pub name: String,
    /// The image.
    pub bytes: Vec<u8>,
}

/// An image to write into a DOCX file: a file's content and type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// The image.
    pub bytes: Vec<u8>,
    /// Its media type; PNG, JPEG, GIF and WebP are written.
    pub media_type: String,
}

/// Reads a document from a DOCX file.
///
/// # Errors
/// [`DocxError::Malformed`] if it is not a Word document, [`DocxError::TooLarge`] if it is
/// too large to read, [`DocxError::Invalid`] if the document breaks the format's limits.
pub fn import(bytes: &[u8]) -> Result<Imported, DocxError> {
    if bytes.len() > MAX_DOCX_BYTES {
        return Err(DocxError::TooLarge("the file"));
    }
    let mut package = Package::open(bytes)?;
    read::document(&mut package)
}

/// The OPC package: a ZIP archive of parts.
pub(crate) struct Package<'b> {
    archive: ZipArchive<Cursor<&'b [u8]>>,
    image_bytes: u64,
}

impl<'b> Package<'b> {
    fn open(bytes: &'b [u8]) -> Result<Self, DocxError> {
        let archive = ZipArchive::new(Cursor::new(bytes))
            .map_err(|e| DocxError::Malformed(format!("not a ZIP package: {e}")))?;
        if archive.len() > MAX_ENTRIES {
            return Err(DocxError::TooLarge("the package holds too many parts"));
        }
        Ok(Self {
            archive,
            image_bytes: 0,
        })
    }

    /// The index of a part, by its name, which OPC compares without case.
    fn index(&self, name: &str) -> Option<usize> {
        let name = name.trim_start_matches('/');
        self.archive.index_for_name(name).or_else(|| {
            let found = self
                .archive
                .file_names()
                .filter_map(Result::ok)
                .find(|n| n.eq_ignore_ascii_case(name))?
                .into_owned();
            self.archive.index_for_name(&found)
        })
    }

    /// A part's bytes, or `None` if there is no such part.
    fn read(&mut self, name: &str, limit: u64) -> Result<Option<Vec<u8>>, DocxError> {
        let Some(index) = self.index(name) else {
            return Ok(None);
        };
        let file = self
            .archive
            .by_index(index)
            .map_err(|e| DocxError::Malformed(format!("{name}: {e}")))?;
        if file.size() > limit {
            return Err(DocxError::TooLarge("a part is too large"));
        }
        // The size given may be false: never read more than the limit.
        let mut bytes = Vec::new();
        file.take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| DocxError::Malformed(format!("{name}: {e}")))?;
        if bytes.len() as u64 > limit {
            return Err(DocxError::TooLarge("a part is too large"));
        }
        Ok(Some(bytes))
    }

    /// An XML part's tree, or `None` if there is no such part.
    fn xml(&mut self, name: &str) -> Result<Option<xml::El>, DocxError> {
        self.read(name, MAX_PART_BYTES)?
            .map(|bytes| xml::parse(&bytes))
            .transpose()
    }

    /// An image's bytes, within the limits on images, or `None` if it is missing or too large.
    fn image(&mut self, name: &str) -> Result<Option<Vec<u8>>, DocxError> {
        let Some(bytes) = self.read(name, MAX_IMAGE_BYTES).or_else(|e| match e {
            DocxError::TooLarge(_) => Ok(None),
            other => Err(other),
        })?
        else {
            return Ok(None);
        };
        self.image_bytes += bytes.len() as u64;
        if self.image_bytes > MAX_IMAGES_BYTES {
            return Err(DocxError::TooLarge("the images are too large"));
        }
        Ok(Some(bytes))
    }
}

/// An image's media type, from its first bytes.
#[must_use]
pub fn image_type(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
