//! What the form posts, read and held to its limits (decision 0194).
//!
//! The form posts as a web page with a file does, `multipart/form-data`, from anyone at
//! all: [`read`] takes any bytes, and gives a question or why it is not one. It is fuzzed.
//!
//! The post is read by hand: it is whole in memory, within [`MAX_BODY`], and what a form
//! needs of the format is small (RFC 7578). Each part is a field of the form by its name;
//! one part may be a file.

use scribant_model::EmailAddress;

/// The largest file attached, in octets: a screenshot, or the end of a server's log.
pub const MAX_FILE: usize = 10 * 1024 * 1024;

/// The largest body read, in octets: a file and a question at their limits, and the
/// format's own lines.
pub const MAX_BODY: usize = MAX_FILE + 64 * 1024;

/// The longest name, in characters.
pub const MAX_NAME: usize = 100;

/// The shortest question, in characters.
pub const MIN_MESSAGE: usize = 10;
/// The longest question, in characters.
pub const MAX_MESSAGE: usize = 5000;

/// The longest version, in characters.
pub const MAX_VERSION: usize = 40;

/// The longest file name kept, in characters, before its ending.
pub const MAX_FILE_NAME: usize = 80;

/// The most links a question holds. Spam is mostly links; a question names a page or two.
pub const MAX_LINKS: usize = 2;

/// The most parts a post has: the form's fields, and a few a browser's extension adds.
const MAX_PARTS: usize = 16;

/// The longest boundary a post names (RFC 2046 5.1.1), and the most of one part's headers.
const MAX_BOUNDARY: usize = 70;
const MAX_HEADERS: usize = 2048;

/// What a question is about: the parts of the documentation, and anything else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum About {
    /// Installing a server.
    Installing,
    /// Running a server.
    Running,
    /// Administering an organisation.
    Administering,
    /// Using the apps.
    Using,
    /// Something else.
    Other,
}

impl About {
    /// Every choice, in the form's order.
    pub const ALL: [Self; 5] = [
        Self::Installing,
        Self::Running,
        Self::Administering,
        Self::Using,
        Self::Other,
    ];

    /// The value the form posts for it.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Installing => "installing",
            Self::Running => "running",
            Self::Administering => "administering",
            Self::Using => "using",
            Self::Other => "other",
        }
    }

    /// Its words, as the mail's subject begins.
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::Installing => "Installing",
            Self::Running => "Running a server",
            Self::Administering => "Administering an organisation",
            Self::Using => "Using the apps",
            Self::Other => "A question",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|about| about.code() == code)
    }
}

/// A file attached to a question: a picture or a text, as its content shows it to be.
#[derive(Clone, PartialEq, Eq)]
pub struct Attached {
    /// Its name, made safe, with the ending of what it is.
    pub name: String,
    /// What it is, from its content and not from what the post says.
    pub media_type: &'static str,
    /// Its content.
    pub content: Vec<u8>,
}

impl std::fmt::Debug for Attached {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Attached")
            .field("name", &self.name)
            .field("media_type", &self.media_type)
            .field("size", &self.content.len())
            .finish()
    }
}

/// A question, as its asker wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// Who asks.
    pub name: String,
    /// Where to answer them.
    pub email: EmailAddress,
    /// What it is about.
    pub about: About,
    /// The question.
    pub message: String,
    /// The version of the server they run, if they said.
    pub version: Option<String>,
    /// The file they attached, if any.
    pub file: Option<Attached>,
}

/// What a post was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Form {
    /// A question.
    Asked(Question),
    /// The field that no person sees was filled in: a program wrote this. It is told its
    /// post was sent, and nothing is.
    Trap,
}

/// Why a post is not a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    /// It is not a form's post: not `multipart/form-data`, damaged, not UTF-8 where it is
    /// text, or a field given twice.
    #[error("the post could not be read")]
    Unreadable,
    /// A field that must be filled in is empty.
    #[error("{0} is missing")]
    Missing(&'static str),
    /// A field is longer than its limit.
    #[error("{0} is too long")]
    TooLong(&'static str),
    /// The question is too short to answer.
    #[error("the question is too short")]
    TooShort,
    /// The address is not an email address.
    #[error("the address is not an email address")]
    Email,
    /// It holds more links than a question does, or a link where none belongs.
    #[error("too many links")]
    Links,
    /// The file is larger than [`MAX_FILE`].
    #[error("the file is too large")]
    FileSize,
    /// The file is neither a picture nor a text.
    #[error("the file is not a picture or a text")]
    FileKind,
}

impl Refused {
    /// The word the page is told, which it has a sentence for.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Unreadable => "unreadable",
            Self::Missing(_) => "missing",
            Self::TooLong(_) => "too_long",
            Self::TooShort => "too_short",
            Self::Email => "email",
            Self::Links => "links",
            Self::FileSize => "file_size",
            Self::FileKind => "file_kind",
        }
    }

    /// The field at fault, if it is one field's.
    #[must_use]
    pub const fn field(self) -> Option<&'static str> {
        match self {
            Self::Missing(field) | Self::TooLong(field) => Some(field),
            Self::TooShort | Self::Links => Some("message"),
            Self::Email => Some("email"),
            Self::FileSize | Self::FileKind => Some("file"),
            Self::Unreadable => None,
        }
    }
}

/// The boundary a `multipart/form-data` post's `Content-Type` names, or `None` if it is
/// not one.
#[must_use]
pub fn boundary(content_type: &str) -> Option<&str> {
    let mut parts = content_type.split(';');
    if !parts
        .next()?
        .trim()
        .eq_ignore_ascii_case("multipart/form-data")
    {
        return None;
    }
    let value = parts.find_map(|part| {
        let (name, value) = part.split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case("boundary")
            .then_some(value)
    })?;
    let value = value.trim();
    let value = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(value);
    let fits = !value.is_empty()
        && value.len() <= MAX_BOUNDARY
        && value.bytes().all(|b| b.is_ascii_graphic() || b == b' ');
    fits.then_some(value)
}

/// One part of a post.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Part<'a> {
    /// The form's field it is.
    name: String,
    /// The file's name, if the part is a file.
    file_name: Option<String>,
    content: &'a [u8],
}

/// Where `needle` first is in `hay`.
fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len())
        .position(|window| window == needle)
}

/// A parameter of a part's `Content-Disposition`, such as `name="email"`. A browser writes
/// a `"` in a name as `%22`, and a line end as `%0D%0A` (the HTML standard's rule).
fn parameter(disposition: &str, name: &str) -> Option<String> {
    let lower = disposition.to_ascii_lowercase();
    let mut from = 0;
    loop {
        let at = from + lower[from..].find(&format!("{name}=\""))?;
        // `name` must be a parameter of its own, not the end of `filename`.
        let own = disposition[..at]
            .trim_end()
            .chars()
            .next_back()
            .is_none_or(|c| c == ';');
        let start = at + name.len() + 2;
        if own {
            let end = start + disposition[start..].find('"')?;
            return Some(
                disposition[start..end]
                    .replace("%22", "\"")
                    .replace("%0D", "\r")
                    .replace("%0A", "\n"),
            );
        }
        from = start;
    }
}

/// The parts of a post with this `boundary`. `None` if it is not laid out as one.
fn parts<'a>(boundary: &str, body: &'a [u8]) -> Option<Vec<Part<'a>>> {
    let delimiter = format!("--{boundary}").into_bytes();
    let next = [b"\r\n".as_slice(), &delimiter].concat();
    let mut rest = body.strip_prefix(delimiter.as_slice()).or_else(|| {
        // A line end before the first delimiter is allowed.
        body.strip_prefix(b"\r\n")?
            .strip_prefix(delimiter.as_slice())
    })?;
    let mut found = Vec::new();
    loop {
        if rest.starts_with(b"--") {
            return Some(found);
        }
        if found.len() == MAX_PARTS {
            return None;
        }
        rest = rest.strip_prefix(b"\r\n")?;
        let headers_end = find(&rest[..rest.len().min(MAX_HEADERS)], b"\r\n\r\n")?;
        let headers = std::str::from_utf8(&rest[..headers_end]).ok()?;
        let disposition = headers.split("\r\n").find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("content-disposition")
                .then_some(value)
        })?;
        let content = &rest[headers_end + 4..];
        let end = find(content, &next)?;
        found.push(Part {
            name: parameter(disposition, "name")?,
            file_name: parameter(disposition, "filename"),
            content: &content[..end],
        });
        rest = &content[end + next.len()..];
    }
}

/// A line of text as it is kept: every run of spaces, line ends and control characters is
/// one space, and none is at either end. Nothing a header could be broken with remains.
fn line(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The question's own text as it is kept: its lines as written, ended by `\n` alone, with
/// no other control character, and no blank lines at either end.
fn lines(text: &str) -> String {
    let cleaned: String = text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter(|c| *c == '\n' || *c == '\t' || !c.is_control())
        .collect();
    cleaned.trim().to_owned()
}

/// How many links `text` holds: each place an address of a page begins.
fn links(text: &str) -> usize {
    let lower = text.to_lowercase();
    ["http://", "https://", "www."]
        .iter()
        .map(|start| lower.matches(start).count())
        .sum()
}

/// What a file is, from its first octets: its media type, and the endings its name may
/// have, the first the one it is given when it has none of them.
fn kind(content: &[u8]) -> Option<(&'static str, &'static [&'static str])> {
    let brand = content.get(4..12);
    if content.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("image/png", &["png"]))
    } else if content.starts_with(b"\xff\xd8\xff") {
        Some(("image/jpeg", &["jpg", "jpeg"]))
    } else if content.starts_with(b"GIF87a") || content.starts_with(b"GIF89a") {
        Some(("image/gif", &["gif"]))
    } else if content.starts_with(b"RIFF") && content.get(8..12) == Some(b"WEBP") {
        Some(("image/webp", &["webp"]))
    } else if matches!(
        brand,
        Some(b"ftypheic" | b"ftypheix" | b"ftypmif1" | b"ftypheif")
    ) {
        Some(("image/heic", &["heic", "heif"]))
    } else if std::str::from_utf8(content).is_ok_and(|text| !text.contains('\0')) {
        // A log, or anything else a person reads. It is sent as plain text whatever its
        // name says, so nothing opens it as a program or a page.
        Some(("text/plain", &["txt", "log"]))
    } else {
        None
    }
}

/// A file's name as it is kept: its last part, with only letters, digits, spaces and
/// `-_.`, and the ending of what the file is.
fn file_name(given: &str, endings: &[&'static str]) -> String {
    let last = given.rsplit(['/', '\\']).next().unwrap_or_default();
    let (stem, ending) = match last.rsplit_once('.') {
        Some((stem, ending)) if endings.contains(&ending.to_ascii_lowercase().as_str()) => {
            (stem, ending.to_ascii_lowercase())
        }
        _ => (last, endings.first().copied().unwrap_or("bin").to_owned()),
    };
    let stem: String = stem
        .chars()
        // A dot left in the stem would end the name twice: `run.exe.png` is `run_exe.png`.
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(MAX_FILE_NAME)
        .collect();
    let stem = stem.trim_matches(|c| c == '_' || c == ' ');
    let stem = if stem.is_empty() { "attachment" } else { stem };
    format!("{stem}.{ending}")
}

/// Reads a form's post: its `Content-Type`'s boundary, and its body.
///
/// # Errors
/// If it is not a question; see [`Refused`].
pub fn read(boundary: &str, body: &[u8]) -> Result<Form, Refused> {
    if body.len() > MAX_BODY {
        return Err(Refused::FileSize);
    }
    let parts = parts(boundary, body).ok_or(Refused::Unreadable)?;
    // A field the form does not have is left alone: a browser's extension adds its own.
    let part = |name: &str| -> Result<Option<&Part<'_>>, Refused> {
        let mut named = parts.iter().filter(|part| part.name == name);
        match (named.next(), named.next()) {
            (found, None) => Ok(found),
            _ => Err(Refused::Unreadable),
        }
    };
    let text = |name: &str| -> Result<&str, Refused> {
        part(name)?.map_or(Ok(""), |part| {
            std::str::from_utf8(part.content).map_err(|_| Refused::Unreadable)
        })
    };

    if !text("website")?.trim().is_empty() {
        return Ok(Form::Trap);
    }

    let name = line(text("name")?);
    if name.is_empty() {
        return Err(Refused::Missing("name"));
    }
    if name.chars().count() > MAX_NAME {
        return Err(Refused::TooLong("name"));
    }
    let email = line(text("email")?);
    if email.is_empty() {
        return Err(Refused::Missing("email"));
    }
    let email = EmailAddress::parse(&email).map_err(|_| Refused::Email)?;
    let about = match text("about")?.trim() {
        "" => return Err(Refused::Missing("about")),
        code => About::from_code(code).ok_or(Refused::Unreadable)?,
    };
    let message = lines(text("message")?);
    if message.is_empty() {
        return Err(Refused::Missing("message"));
    }
    let length = message.chars().count();
    if length < MIN_MESSAGE {
        return Err(Refused::TooShort);
    }
    if length > MAX_MESSAGE {
        return Err(Refused::TooLong("message"));
    }
    let version = line(text("version")?);
    if version.chars().count() > MAX_VERSION {
        return Err(Refused::TooLong("version"));
    }
    if links(&name) + links(&version) > 0 || links(&message) > MAX_LINKS {
        return Err(Refused::Links);
    }
    // A form with no file chosen posts the field all the same, empty.
    let file = match part("file")? {
        Some(part) if !part.content.is_empty() => {
            if part.content.len() > MAX_FILE {
                return Err(Refused::FileSize);
            }
            let (media_type, endings) = kind(part.content).ok_or(Refused::FileKind)?;
            Some(Attached {
                name: file_name(part.file_name.as_deref().unwrap_or_default(), endings),
                media_type,
                content: part.content.to_vec(),
            })
        }
        _ => None,
    };
    Ok(Form::Asked(Question {
        name,
        email,
        about,
        message,
        version: Some(version).filter(|v| !v.is_empty()),
        file,
    }))
}

/// A post as a browser writes it, for tests here and of the service: each field's name,
/// its file name if it is a file, and its content.
#[doc(hidden)]
#[must_use]
pub fn written(boundary: &str, fields: &[(&str, Option<&str>, &[u8])]) -> Vec<u8> {
    let mut body = Vec::new();
    for (name, file_name, content) in fields {
        let escape = |text: &str| {
            text.replace('"', "%22")
                .replace('\r', "%0D")
                .replace('\n', "%0A")
        };
        body.extend(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"",
                escape(name)
            )
            .bytes(),
        );
        if let Some(file_name) = file_name {
            body.extend(
                format!(
                    "; filename=\"{}\"\r\nContent-Type: application/octet-stream",
                    escape(file_name)
                )
                .bytes(),
            );
        }
        body.extend(b"\r\n\r\n");
        body.extend(*content);
        body.extend(b"\r\n");
    }
    body.extend(format!("--{boundary}--\r\n").bytes());
    body
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use proptest::prelude::*;

    use super::*;

    const BOUNDARY: &str = "----WebKitFormBoundaryAbC123";
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

    const ASKED: [(&str, &str); 6] = [
        ("name", "  Kim   Lee "),
        ("email", " kim@far.example "),
        ("about", "installing"),
        (
            "message",
            "\r\n The installer stops at step 3.\r\nIt says: port 443 is in use.\u{7}\r\n\r\nSee https://far.example/log\r\n",
        ),
        ("version", "0.4.0"),
        ("website", ""),
    ];

    /// The form's fields, with `field` changed to `value`, and a file if one is given.
    fn post(field: &str, value: &str, file: Option<(&str, &[u8])>) -> Vec<u8> {
        let mut fields: Vec<(&str, Option<&str>, &[u8])> = ASKED
            .iter()
            .filter(|(n, _)| *n != field)
            .map(|(n, v)| (*n, None, v.as_bytes()))
            .collect();
        fields.push((field, None, value.as_bytes()));
        let (file_name, content) = file.unwrap_or(("", b""));
        fields.push(("file", Some(file_name), content));
        written(BOUNDARY, &fields)
    }

    fn asked(body: &[u8]) -> Question {
        match read(BOUNDARY, body).unwrap() {
            Form::Asked(question) => question,
            Form::Trap => panic!("a question"),
        }
    }

    #[test]
    fn the_boundary_is_read_from_the_content_type() {
        assert_eq!(boundary("multipart/form-data; boundary=abc"), Some("abc"));
        assert_eq!(
            boundary("Multipart/Form-Data; charset=utf-8; Boundary=\"a b\""),
            Some("a b")
        );
        assert_eq!(boundary("application/x-www-form-urlencoded"), None);
        assert_eq!(boundary("multipart/form-data"), None);
        assert_eq!(boundary("multipart/form-data; boundary="), None);
        assert_eq!(
            boundary(&format!("multipart/form-data; boundary={}", "b".repeat(71))),
            None
        );
        assert_eq!(boundary("multipart/form-data; boundary=a\r\nb"), None);
    }

    #[test]
    fn a_question_is_read_as_it_was_written_and_made_safe() {
        let question = asked(&post("version", "0.4.0", None));
        assert_eq!(question.name, "Kim Lee");
        assert_eq!(question.email.as_str(), "kim@far.example");
        assert_eq!(question.about, About::Installing);
        assert_eq!(
            question.message,
            "The installer stops at step 3.\nIt says: port 443 is in use.\n\nSee https://far.example/log"
        );
        assert_eq!(question.version.as_deref(), Some("0.4.0"));
        assert_eq!(question.file, None);
        // The version may be left out; a field the form does not have is left alone; and a
        // line end may come before the first part.
        let mut body = b"\r\n".to_vec();
        body.extend(written(
            BOUNDARY,
            &[
                ("name", None, b"Kim"),
                ("extension", None, b"x"),
                ("email", None, b"kim@far.example"),
                ("about", None, b"other"),
                ("message", None, b"Where is the log kept?"),
            ],
        ));
        let question = asked(&body);
        assert_eq!((question.version, question.about), (None, About::Other));
        for about in About::ALL {
            assert_eq!(asked(&post("about", about.code(), None)).about, about);
        }
    }

    #[test]
    fn a_file_is_what_its_content_shows_under_a_name_made_safe() {
        let file = |name: &str, content: &[u8]| {
            asked(&post("version", "", Some((name, content))))
                .file
                .unwrap()
        };
        let picture = file("C:\\Users\\kim\\Screen Shot (1).PNG", PNG);
        assert_eq!(
            (picture.name.as_str(), picture.media_type),
            ("Screen Shot _1.png", "image/png")
        );
        assert_eq!(picture.content, PNG);
        // A name that says otherwise is not believed, and no second ending is left in it.
        let named_exe = file("../../run.exe", PNG);
        assert_eq!(named_exe.name, "run_exe.png");
        assert_eq!(
            file("photo.JPEG", b"\xff\xd8\xff\xe0rest").media_type,
            "image/jpeg"
        );
        assert_eq!(file("a.gif", b"GIF89a...").name, "a.gif");
        assert_eq!(file("a", b"RIFF\x10\0\0\0WEBPVP8 ").name, "a.webp");
        assert_eq!(
            file("IMG_1.HEIC", b"\0\0\0\x18ftypheic\0\0").media_type,
            "image/heic"
        );
        // A log is text, whatever it is called: a page or a script is sent as plain text.
        let log = file(
            "server.log",
            "scribant  | 2026-12-26 listening\ncafé\n".as_bytes(),
        );
        assert_eq!(
            (log.name.as_str(), log.media_type),
            ("server.log", "text/plain")
        );
        assert_eq!(
            file("page.html", b"<script>alert(1)</script>").name,
            "page_html.txt"
        );
        assert_eq!(file("\"\r\n", b"words").name, "attachment.txt");
        // Neither a picture nor a text, and too large.
        let refused = |name: &str, content: &[u8]| {
            read(BOUNDARY, &post("version", "", Some((name, content)))).unwrap_err()
        };
        assert_eq!(
            refused("a.zip", b"PK\x03\x04\0\0\xff\xfe"),
            Refused::FileKind
        );
        assert_eq!(refused("a.txt", b"nul\0inside"), Refused::FileKind);
        assert_eq!(
            refused("big.log", &vec![b'a'; MAX_FILE + 1]),
            Refused::FileSize
        );
        assert_eq!(
            read(BOUNDARY, &vec![b'a'; MAX_BODY + 1]).unwrap_err(),
            Refused::FileSize
        );
        assert_eq!(Refused::FileKind.field(), Some("file"));
    }

    #[test]
    fn the_hidden_field_marks_a_program() {
        assert_eq!(
            read(BOUNDARY, &post("website", "https://spam.example", None)).unwrap(),
            Form::Trap
        );
        // Filled with spaces, as some browsers fill what they should not, it is not one.
        assert!(matches!(
            read(BOUNDARY, &post("website", "  ", None)).unwrap(),
            Form::Asked(_)
        ));
        // A program's post is not held to the form's rules: it is told nothing.
        assert_eq!(
            read(BOUNDARY, &written(BOUNDARY, &[("website", None, b"x")])).unwrap(),
            Form::Trap
        );
    }

    #[test]
    fn what_is_not_a_question_is_refused_with_its_reason() {
        let refused =
            |field: &str, value: &str| read(BOUNDARY, &post(field, value, None)).unwrap_err();
        assert_eq!(refused("name", " "), Refused::Missing("name"));
        assert_eq!(refused("email", ""), Refused::Missing("email"));
        assert_eq!(refused("email", "kim at far"), Refused::Email);
        assert_eq!(refused("about", ""), Refused::Missing("about"));
        assert_eq!(refused("about", "billing"), Refused::Unreadable);
        assert_eq!(refused("message", " \r\n "), Refused::Missing("message"));
        assert_eq!(refused("message", "Help me"), Refused::TooShort);
        assert_eq!(
            refused("name", &"n".repeat(MAX_NAME + 1)),
            Refused::TooLong("name")
        );
        assert_eq!(
            refused("message", &"m".repeat(MAX_MESSAGE + 1)),
            Refused::TooLong("message")
        );
        assert_eq!(
            refused("version", &"1".repeat(MAX_VERSION + 1)),
            Refused::TooLong("version")
        );
        // Links: a few in a question, none in a name.
        assert_eq!(
            refused(
                "message",
                "See http://a.example and HTTPS://b.example and www.c.example"
            ),
            Refused::Links
        );
        assert_eq!(refused("name", "https://spam.example"), Refused::Links);
        assert_eq!(Refused::TooShort.field(), Some("message"));
        assert_eq!(Refused::Missing("name").code(), "missing");
    }

    #[test]
    fn what_is_not_a_forms_post_is_unreadable() {
        let unreadable = |body: &[u8]| {
            assert_eq!(
                read(BOUNDARY, body),
                Err(Refused::Unreadable),
                "{}",
                String::from_utf8_lossy(body)
            );
        };
        let whole = post("version", "", None);
        unreadable(b"");
        unreadable(b"name=Kim&email=kim%40far.example");
        // Another boundary's, cut short, and with no end.
        assert_eq!(read("other", &whole), Err(Refused::Unreadable));
        unreadable(&whole[..whole.len() / 2]);
        unreadable(&whole[..whole.len() - 4]);
        // A field twice, and text that is not UTF-8.
        unreadable(&written(
            BOUNDARY,
            &[("name", None, b"a"), ("name", None, b"b")],
        ));
        unreadable(&written(BOUNDARY, &[("name", None, b"\xff\xfe")]));
        // A part with no name, and more parts than a form has.
        unreadable(
            format!("--{BOUNDARY}\r\nContent-Type: text/plain\r\n\r\nx\r\n--{BOUNDARY}--\r\n")
                .as_bytes(),
        );
        let many: Vec<(String, Option<&str>, &[u8])> = (0..=MAX_PARTS)
            .map(|n| (format!("f{n}"), None, b"x".as_slice()))
            .collect();
        let many: Vec<(&str, Option<&str>, &[u8])> =
            many.iter().map(|(n, f, c)| (n.as_str(), *f, *c)).collect();
        unreadable(&written(BOUNDARY, &many));
    }

    #[test]
    fn a_fields_name_is_its_own_parameter() {
        // `filename` ends in `name`: it is not taken for the field's name, wherever it is.
        let body = format!(
            "--{BOUNDARY}\r\ncontent-disposition: form-data; filename=\"a.txt\"; name=\"file\"\r\n\r\nwords\r\n--{BOUNDARY}--\r\n"
        );
        let found = parts(BOUNDARY, body.as_bytes()).unwrap();
        assert_eq!(found[0].name, "file");
        assert_eq!(found[0].file_name.as_deref(), Some("a.txt"));
        assert_eq!(found[0].content, b"words");
        assert_eq!(
            parameter("form-data; name=\"a%22b\"", "name").as_deref(),
            Some("a\"b")
        );
        assert_eq!(parameter("form-data; filename=\"x\"", "name"), None);
    }

    proptest! {
        /// Whatever is posted, what is kept is within its limits and breaks no header.
        #[test]
        fn what_is_kept_is_within_its_limits(
            name in "\\PC{0,120}", message in "(\\PC|\r|\n){0,300}", file_name in "\\PC{0,120}",
        ) {
            let body = written(BOUNDARY, &[
                ("name", None, name.as_bytes()), ("email", None, b"kim@far.example"), ("about", None, b"using"),
                ("message", None, message.as_bytes()), ("file", Some(&file_name), b"words"),
            ]);
            if let Ok(Form::Asked(question)) = read(BOUNDARY, &body) {
                prop_assert!(!question.name.is_empty() && question.name.chars().count() <= MAX_NAME);
                prop_assert!(!question.name.contains(|c: char| c.is_control()));
                let length = question.message.chars().count();
                prop_assert!((MIN_MESSAGE..=MAX_MESSAGE).contains(&length));
                prop_assert!(!question.message.contains(|c: char| c.is_control() && c != '\n' && c != '\t'));
                let file = question.file.unwrap();
                prop_assert!(std::path::Path::new(&file.name).extension().is_some_and(|e| e == "txt"), "{}", file.name);
                prop_assert!(file.name.chars().all(|c| c.is_alphanumeric() || " -_.".contains(c)), "{}", file.name);
                prop_assert_eq!(file.name.matches('.').count(), 1);
            }
        }

        /// A post as a browser writes it reads back as its fields, whatever they hold.
        #[test]
        fn a_post_reads_back_as_its_fields(
            fields in proptest::collection::vec(("[a-z\" \r\n]{1,12}", proptest::option::of("[a-zA-Z0-9 .\"é]{0,20}"), proptest::collection::vec(any::<u8>(), 0..200)), 0..8),
        ) {
            // The content of a part may not hold the delimiter itself, which a browser makes sure of.
            prop_assume!(fields.iter().all(|(_, _, content)| find(content, BOUNDARY.as_bytes()).is_none()));
            let given: Vec<(&str, Option<&str>, &[u8])> = fields.iter().map(|(n, f, c)| (n.as_str(), f.as_deref(), c.as_slice())).collect();
            let body = written(BOUNDARY, &given);
            let found = parts(BOUNDARY, &body).unwrap();
            prop_assert_eq!(found.len(), fields.len());
            for (part, (name, file_name, content)) in found.iter().zip(&fields) {
                prop_assert_eq!(&part.name, name);
                prop_assert_eq!(&part.file_name, file_name);
                prop_assert_eq!(part.content, content.as_slice());
            }
        }
    }
}
