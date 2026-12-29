//! Which files get a preview, and how it is made (spec 8.4, decision 0110).
//!
//! Images are decoded by the server itself into a thumbnail. PDFs, Office files and videos go
//! to the preview converter, in a sandbox of its own, which draws their first page or frame;
//! an Office file is also made into a PDF for the viewer. Anything else, and anything larger
//! than its kind's limit, has no preview.

/// How a file's preview is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PreviewKind {
    /// An image, decoded by the server.
    Image,
    /// A PDF: its first page.
    Pdf,
    /// A word-processing document, spreadsheet or presentation: a PDF of it, and its first
    /// page.
    Office,
    /// A video: a frame near its start.
    Video,
}

/// The largest PDF or Office file a preview is made of.
pub const MAX_DOCUMENT: u64 = 128 * 1024 * 1024;
/// The largest video a preview is made of.
pub const MAX_VIDEO: u64 = 1024 * 1024 * 1024;

/// Office media types, each with the extension the converter is told.
const OFFICE: &[(&str, &str)] = &[
    ("application/msword", "doc"),
    (
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "docx",
    ),
    ("application/vnd.ms-excel", "xls"),
    (
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "xlsx",
    ),
    ("application/vnd.ms-powerpoint", "ppt"),
    (
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "pptx",
    ),
    ("application/vnd.oasis.opendocument.text", "odt"),
    ("application/vnd.oasis.opendocument.spreadsheet", "ods"),
    ("application/vnd.oasis.opendocument.presentation", "odp"),
    ("application/rtf", "rtf"),
    ("text/rtf", "rtf"),
];

/// Video media types, each with its extension.
const VIDEO: &[(&str, &str)] = &[
    ("video/mp4", "mp4"),
    ("video/quicktime", "mov"),
    ("video/webm", "webm"),
    ("video/x-matroska", "mkv"),
];

/// The media type without its parameters, in lower case.
fn essence(media_type: &str) -> String {
    media_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

/// How a file of `media_type` gets its preview, if it gets one.
#[must_use]
pub fn preview_kind(media_type: &str) -> Option<PreviewKind> {
    let essence = essence(media_type);
    if essence.starts_with("image/") {
        Some(PreviewKind::Image)
    } else if essence == "application/pdf" {
        Some(PreviewKind::Pdf)
    } else if OFFICE.iter().any(|(t, _)| *t == essence) {
        Some(PreviewKind::Office)
    } else if VIDEO.iter().any(|(t, _)| *t == essence) {
        Some(PreviewKind::Video)
    } else {
        None
    }
}

/// Whether a file of `media_type` and `size` bytes gets a preview: the files a preview job is
/// queued for.
#[must_use]
pub fn previewable(media_type: &str, size: u64) -> bool {
    match preview_kind(media_type) {
        Some(PreviewKind::Image) => true,
        Some(PreviewKind::Pdf | PreviewKind::Office) => size <= MAX_DOCUMENT,
        Some(PreviewKind::Video) => size <= MAX_VIDEO,
        None => false,
    }
}

/// The most text kept of a file, in bytes of UTF-8, to search by (decision 0114): the start of
/// a longer one's.
pub const MAX_TEXT: usize = 1024 * 1024;

/// Plain-text media types, whose text the server reads itself.
const PLAIN: &[&str] = &[
    "text/plain",
    "text/markdown",
    "text/x-markdown",
    "text/csv",
    "text/tab-separated-values",
];

/// How a file's text is read, to search by (spec 6.4, decision 0114).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextKind {
    /// Plain text, read by the server: its start, as UTF-8.
    Plain,
    /// A PDF or Office file, read by the preview converter as it makes the preview.
    Converted,
}

/// How the text of a file of `media_type` and `size` bytes is read, if it has text to read.
#[must_use]
pub fn text_kind(media_type: &str, size: u64) -> Option<TextKind> {
    if PLAIN.contains(&essence(media_type).as_str()) {
        return Some(TextKind::Plain);
    }
    match preview_kind(media_type) {
        Some(PreviewKind::Pdf | PreviewKind::Office) if size <= MAX_DOCUMENT => {
            Some(TextKind::Converted)
        }
        _ => None,
    }
}

/// Whether a file of `media_type` and `size` bytes gets the job that makes its preview and
/// reads its text: the files a `thumbnail` job is queued for.
#[must_use]
pub fn worked_on(media_type: &str, size: u64) -> bool {
    previewable(media_type, size) || text_kind(media_type, size).is_some()
}

/// `text` cut to at most [`MAX_TEXT`] bytes, at a character.
#[must_use]
pub fn text_start(text: &str) -> &str {
    if text.len() <= MAX_TEXT {
        return text;
    }
    let mut end = MAX_TEXT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// The extension the converter is told for a file of `media_type`: from the media type, never
/// the file's name.
#[must_use]
pub fn extension(media_type: &str) -> Option<&'static str> {
    let essence = essence(media_type);
    if essence == "application/pdf" {
        return Some("pdf");
    }
    OFFICE
        .iter()
        .chain(VIDEO)
        .find(|(t, _)| *t == essence)
        .map(|(_, e)| *e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_read_from_plain_text_pdfs_and_office_files() {
        assert_eq!(
            text_kind("text/plain; charset=utf-8", 10),
            Some(TextKind::Plain)
        );
        assert_eq!(text_kind("text/markdown", u64::MAX), Some(TextKind::Plain));
        assert_eq!(text_kind("application/pdf", 10), Some(TextKind::Converted));
        assert_eq!(text_kind("application/pdf", MAX_DOCUMENT + 1), None);
        assert_eq!(
            text_kind("application/vnd.oasis.opendocument.text", 10),
            Some(TextKind::Converted)
        );
        assert_eq!(text_kind("image/png", 10), None);
        assert_eq!(text_kind("video/mp4", 10), None);
        assert!(worked_on("text/csv", 10));
        assert!(worked_on("image/png", 10));
        assert!(!worked_on("application/zip", 10));
        let long = "é".repeat(MAX_TEXT);
        assert!(text_start(&long).len() <= MAX_TEXT);
        assert_eq!(text_start("short"), "short");
    }

    #[test]
    fn kinds_follow_the_media_type() {
        assert_eq!(preview_kind("image/png"), Some(PreviewKind::Image));
        assert_eq!(preview_kind("Application/PDF"), Some(PreviewKind::Pdf));
        assert_eq!(
            preview_kind("application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
            Some(PreviewKind::Office)
        );
        assert_eq!(
            preview_kind("video/mp4; codecs=avc1"),
            Some(PreviewKind::Video)
        );
        assert_eq!(preview_kind("application/zip"), None);
        assert_eq!(preview_kind("text/plain"), None);
        assert_eq!(extension("text/rtf"), Some("rtf"));
        assert_eq!(extension("video/quicktime"), Some("mov"));
        assert_eq!(extension("image/png"), None);
    }

    #[test]
    fn large_files_get_no_preview() {
        assert!(previewable("application/pdf", MAX_DOCUMENT));
        assert!(!previewable("application/pdf", MAX_DOCUMENT + 1));
        assert!(previewable("video/webm", MAX_VIDEO));
        assert!(!previewable("video/webm", MAX_VIDEO + 1));
        assert!(previewable("image/jpeg", u64::MAX));
        assert!(!previewable("application/zip", 1));
    }
}
