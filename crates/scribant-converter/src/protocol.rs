//! What crosses the converter's socket (decision 0110): one request and one reply on each
//! connection.
//!
//! The server sends a [`Request`], then exactly `size` bytes of the file. The converter answers
//! with a [`Reply`]. Every length is checked against a limit before anything is read, so
//! neither side can be made to hold more than it chose to.
//!
//! - **Request:** `CLC1`, the kind (one byte), the length of the extension (one byte) and the
//!   extension, then the size of the file (eight bytes, big-endian).
//! - **Reply:** `CLR2`, then a status byte. `0` is made: the picture's length (four bytes) and
//!   the picture, then the PDF's length (eight bytes) and the PDF, which may be empty, then the
//!   text's length (four bytes) and the text, in UTF-8, which may be empty (decision 0114). `1`
//!   is not made: the reason's length (two bytes) and the reason, in UTF-8. `CLR1` was the
//!   reply before it carried text (decision 0110), and is refused.
//!
//! The converter is where hostile files are opened, so the server reads its replies as hostile
//! too: [`parse_reply`] and [`read_reply`] never trust a length, and the picture is decoded
//! again by the server before anyone sees it.

use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};

/// What a request starts with.
pub const REQUEST_MAGIC: &[u8; 4] = b"CLC1";
/// What a reply starts with.
pub const REPLY_MAGIC: &[u8; 4] = b"CLR2";
/// The largest file the converter takes.
pub const MAX_INPUT: u64 = 1024 * 1024 * 1024;
/// The largest picture a reply carries.
pub const MAX_PICTURE: u32 = 32 * 1024 * 1024;
/// The largest PDF a reply carries.
pub const MAX_PDF: u64 = 256 * 1024 * 1024;
/// The most text a reply carries, in bytes: the start of a long file's.
pub const MAX_TEXT: u32 = 1024 * 1024;
/// The longest reason a reply gives.
pub const MAX_REASON: u16 = 1024;
/// The longest extension a request names.
pub const MAX_EXTENSION: u8 = 8;

/// What kind of file is sent, which says which tools open it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A PDF: its first page is drawn.
    Pdf,
    /// A word-processing document, spreadsheet or presentation: made into a PDF, whose first
    /// page is drawn.
    Office,
    /// A video: a frame near its start.
    Video,
}

impl Kind {
    const fn byte(self) -> u8 {
        match self {
            Self::Pdf => 1,
            Self::Office => 2,
            Self::Video => 3,
        }
    }

    const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            1 => Some(Self::Pdf),
            2 => Some(Self::Office),
            3 => Some(Self::Video),
            _ => None,
        }
    }
}

/// A request's header: the file follows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// Its kind.
    pub kind: Kind,
    /// Its extension, lower-case letters and digits only, as a hint to the tools: `docx`.
    pub extension: String,
    /// How many bytes of file follow.
    pub size: u64,
}

/// A converter's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// A picture of the first page or frame, as PNG; for an Office file its PDF; and for a
    /// PDF or Office file the text of its pages, to search by.
    Made {
        /// The picture.
        picture: Vec<u8>,
        /// The PDF, for an Office file; empty otherwise.
        pdf: Vec<u8>,
        /// The text, at most [`MAX_TEXT`] bytes; empty for a video, or a file with none.
        text: String,
    },
    /// Nothing could be made of the file, and trying again will not help.
    NotMade(String),
}

/// What went wrong reading or writing a message.
#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    /// The other side broke the protocol.
    #[error("malformed: {0}")]
    Malformed(&'static str),
    /// A length beyond its limit.
    #[error("too large: {0}")]
    TooLarge(&'static str),
    /// The connection failed.
    #[error("the connection failed: {0}")]
    Io(#[from] std::io::Error),
}

/// Whether `extension` is one a request may name.
#[must_use]
pub fn valid_extension(extension: &str) -> bool {
    !extension.is_empty()
        && extension.len() <= usize::from(MAX_EXTENSION)
        && extension
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

impl Request {
    /// The header as sent.
    ///
    /// # Errors
    /// [`ProtocolError::Malformed`] if the extension is not valid; [`ProtocolError::TooLarge`]
    /// if the file is larger than [`MAX_INPUT`].
    pub fn encode(&self) -> Result<Vec<u8>, ProtocolError> {
        if !valid_extension(&self.extension) {
            return Err(ProtocolError::Malformed("extension"));
        }
        if self.size > MAX_INPUT {
            return Err(ProtocolError::TooLarge("file"));
        }
        let mut out = Vec::with_capacity(16 + self.extension.len());
        out.extend_from_slice(REQUEST_MAGIC);
        out.push(self.kind.byte());
        out.push(
            u8::try_from(self.extension.len())
                .map_err(|_| ProtocolError::Malformed("extension"))?,
        );
        out.extend_from_slice(self.extension.as_bytes());
        out.extend_from_slice(&self.size.to_be_bytes());
        Ok(out)
    }
}

/// Reads a request's header from the start of `bytes`, returning it and how many bytes it took.
///
/// # Errors
/// [`ProtocolError::Malformed`] or [`ProtocolError::TooLarge`] for anything but a valid header;
/// a header cut short is malformed.
pub fn parse_request(bytes: &[u8]) -> Result<(Request, usize), ProtocolError> {
    let mut cursor = Cursor(bytes);
    if cursor.take(4)? != REQUEST_MAGIC {
        return Err(ProtocolError::Malformed("not a request"));
    }
    let kind = Kind::from_byte(cursor.byte()?).ok_or(ProtocolError::Malformed("kind"))?;
    let length = cursor.byte()?;
    if length > MAX_EXTENSION {
        return Err(ProtocolError::TooLarge("extension"));
    }
    let extension = std::str::from_utf8(cursor.take(usize::from(length))?)
        .map_err(|_| ProtocolError::Malformed("extension"))?;
    if !valid_extension(extension) {
        return Err(ProtocolError::Malformed("extension"));
    }
    let size = u64::from_be_bytes(cursor.array()?);
    if size > MAX_INPUT {
        return Err(ProtocolError::TooLarge("file"));
    }
    Ok((
        Request {
            kind,
            extension: extension.to_owned(),
            size,
        },
        bytes.len() - cursor.0.len(),
    ))
}

/// Reads a request's header from a connection; the file follows it there.
///
/// # Errors
/// As [`parse_request`], or if the connection fails.
pub async fn read_request(reader: &mut (impl AsyncRead + Unpin)) -> Result<Request, ProtocolError> {
    let mut head = [0u8; 6];
    reader.read_exact(&mut head).await?;
    let length = usize::from(head[5]).min(usize::from(MAX_EXTENSION) + 1);
    let mut rest = vec![0u8; length + 8];
    reader.read_exact(&mut rest).await?;
    let mut whole = head.to_vec();
    whole.extend_from_slice(&rest);
    parse_request(&whole).map(|(request, _)| request)
}

impl Reply {
    /// The reply as sent.
    ///
    /// # Errors
    /// [`ProtocolError::TooLarge`] if the picture or PDF is over its limit. A text or reason
    /// over its limit is cut, at a character.
    pub fn encode(&self) -> Result<Vec<u8>, ProtocolError> {
        let mut out = Vec::new();
        out.extend_from_slice(REPLY_MAGIC);
        match self {
            Self::Made { picture, pdf, text } => {
                let picture_len = u32::try_from(picture.len())
                    .ok()
                    .filter(|l| *l <= MAX_PICTURE)
                    .ok_or(ProtocolError::TooLarge("picture"))?;
                let pdf_len = u64::try_from(pdf.len())
                    .ok()
                    .filter(|l| *l <= MAX_PDF)
                    .ok_or(ProtocolError::TooLarge("pdf"))?;
                out.push(0);
                out.extend_from_slice(&picture_len.to_be_bytes());
                out.extend_from_slice(picture);
                out.extend_from_slice(&pdf_len.to_be_bytes());
                out.extend_from_slice(pdf);
                let text = truncated(text, MAX_TEXT as usize);
                out.extend_from_slice(
                    &u32::try_from(text.len())
                        .map_err(|_| ProtocolError::TooLarge("text"))?
                        .to_be_bytes(),
                );
                out.extend_from_slice(text.as_bytes());
            }
            Self::NotMade(reason) => {
                let reason = truncated(reason, usize::from(MAX_REASON));
                out.push(1);
                out.extend_from_slice(
                    &u16::try_from(reason.len())
                        .map_err(|_| ProtocolError::TooLarge("reason"))?
                        .to_be_bytes(),
                );
                out.extend_from_slice(reason.as_bytes());
            }
        }
        Ok(out)
    }
}

/// `text` cut to at most `max` bytes, at a character boundary.
fn truncated(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Reads a whole reply. Nothing may follow it.
///
/// # Errors
/// [`ProtocolError::Malformed`] or [`ProtocolError::TooLarge`] for anything but a valid reply.
pub fn parse_reply(bytes: &[u8]) -> Result<Reply, ProtocolError> {
    let mut cursor = Cursor(bytes);
    if cursor.take(4)? != REPLY_MAGIC {
        return Err(ProtocolError::Malformed("not a reply"));
    }
    let reply = match cursor.byte()? {
        0 => {
            let picture_len = u32::from_be_bytes(cursor.array()?);
            if picture_len > MAX_PICTURE {
                return Err(ProtocolError::TooLarge("picture"));
            }
            let picture = cursor
                .take(
                    usize::try_from(picture_len).map_err(|_| ProtocolError::TooLarge("picture"))?,
                )?
                .to_vec();
            let pdf_len = u64::from_be_bytes(cursor.array()?);
            if pdf_len > MAX_PDF {
                return Err(ProtocolError::TooLarge("pdf"));
            }
            let pdf = cursor
                .take(usize::try_from(pdf_len).map_err(|_| ProtocolError::TooLarge("pdf"))?)?
                .to_vec();
            let text_len = u32::from_be_bytes(cursor.array()?);
            if text_len > MAX_TEXT {
                return Err(ProtocolError::TooLarge("text"));
            }
            let text =
                std::str::from_utf8(cursor.take(
                    usize::try_from(text_len).map_err(|_| ProtocolError::TooLarge("text"))?,
                )?)
                .map_err(|_| ProtocolError::Malformed("text"))?
                .to_owned();
            Reply::Made { picture, pdf, text }
        }
        1 => {
            let length = u16::from_be_bytes(cursor.array()?);
            if length > MAX_REASON {
                return Err(ProtocolError::TooLarge("reason"));
            }
            let reason = std::str::from_utf8(cursor.take(usize::from(length))?)
                .map_err(|_| ProtocolError::Malformed("reason"))?;
            Reply::NotMade(reason.to_owned())
        }
        _ => return Err(ProtocolError::Malformed("status")),
    };
    if !cursor.0.is_empty() {
        return Err(ProtocolError::Malformed("bytes after the reply"));
    }
    Ok(reply)
}

/// Reads a whole reply from a connection, to its end.
///
/// # Errors
/// As [`parse_reply`], or if the connection fails.
pub async fn read_reply(reader: &mut (impl AsyncRead + Unpin)) -> Result<Reply, ProtocolError> {
    // Never more than the largest valid reply, however much the other side sends.
    let most = 4 + 1 + 4 + u64::from(MAX_PICTURE) + 8 + MAX_PDF + 4 + u64::from(MAX_TEXT) + 1;
    let mut bytes = Vec::new();
    reader.take(most).read_to_end(&mut bytes).await?;
    if bytes.len() as u64 >= most {
        return Err(ProtocolError::TooLarge("reply"));
    }
    parse_reply(&bytes)
}

/// Writes a message and flushes it.
///
/// # Errors
/// If the connection fails.
pub async fn write_all(
    writer: &mut (impl AsyncWrite + Unpin),
    bytes: &[u8],
) -> Result<(), ProtocolError> {
    writer.write_all(bytes).await?;
    writer.flush().await?;
    Ok(())
}

/// Bytes read from the front.
struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], ProtocolError> {
        if self.0.len() < n {
            return Err(ProtocolError::Malformed("cut short"));
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }

    fn byte(&mut self) -> Result<u8, ProtocolError> {
        Ok(self.take(1)?[0])
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], ProtocolError> {
        self.take(N)?
            .try_into()
            .map_err(|_| ProtocolError::Malformed("cut short"))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use proptest::prelude::*;

    use super::*;

    fn kind() -> impl Strategy<Value = Kind> {
        prop_oneof![Just(Kind::Pdf), Just(Kind::Office), Just(Kind::Video)]
    }

    proptest! {
        #[test]
        fn a_request_reads_back(kind in kind(), extension in "[a-z0-9]{1,8}", size in 0..=MAX_INPUT) {
            let request = Request { kind, extension, size };
            let bytes = request.encode().unwrap();
            prop_assert_eq!(parse_request(&bytes).unwrap(), (request, bytes.len()));
        }

        #[test]
        fn a_reply_reads_back(
            picture in prop::collection::vec(any::<u8>(), 0..256),
            pdf in prop::collection::vec(any::<u8>(), 0..256),
            text in ".{0,80}",
            reason in ".{0,40}",
            made in any::<bool>(),
        ) {
            let reply = if made { Reply::Made { picture, pdf, text } } else { Reply::NotMade(reason) };
            prop_assert_eq!(parse_reply(&reply.encode().unwrap()).unwrap(), reply);
        }

        #[test]
        fn any_bytes_parse_or_fail_cleanly(bytes in prop::collection::vec(any::<u8>(), 0..64)) {
            let _ = parse_request(&bytes);
            let _ = parse_reply(&bytes);
        }
    }

    #[test]
    fn lengths_beyond_their_limits_are_refused_before_reading() {
        let mut reply = REPLY_MAGIC.to_vec();
        reply.push(0);
        reply.extend_from_slice(&u32::MAX.to_be_bytes());
        assert!(matches!(
            parse_reply(&reply),
            Err(ProtocolError::TooLarge("picture"))
        ));
        let mut request = REQUEST_MAGIC.to_vec();
        request.extend_from_slice(&[2, 4]);
        request.extend_from_slice(b"docx");
        request.extend_from_slice(&u64::MAX.to_be_bytes());
        assert!(matches!(
            parse_request(&request),
            Err(ProtocolError::TooLarge("file"))
        ));
        let bad = Request {
            kind: Kind::Office,
            extension: "../x".into(),
            size: 1,
        };
        assert!(bad.encode().is_err());
    }

    #[test]
    fn text_is_cut_at_a_character_and_must_be_utf8_and_the_old_reply_is_refused() {
        let reply = Reply::Made {
            picture: Vec::new(),
            pdf: Vec::new(),
            text: "é".repeat(MAX_TEXT as usize),
        };
        let Reply::Made { text, .. } = parse_reply(&reply.encode().unwrap()).unwrap() else {
            panic!("not made");
        };
        assert!(text.len() <= MAX_TEXT as usize && text.len() > MAX_TEXT as usize - 2);
        let mut bytes = REPLY_MAGIC.to_vec();
        bytes.push(0);
        bytes.extend_from_slice(&0u32.to_be_bytes());
        bytes.extend_from_slice(&0u64.to_be_bytes());
        bytes.extend_from_slice(&2u32.to_be_bytes());
        bytes.extend_from_slice(&[0xff, 0xfe]);
        assert!(matches!(
            parse_reply(&bytes),
            Err(ProtocolError::Malformed("text"))
        ));
        bytes[..4].copy_from_slice(b"CLR1");
        assert!(matches!(
            parse_reply(&bytes),
            Err(ProtocolError::Malformed("not a reply"))
        ));
    }

    #[test]
    fn a_long_reason_is_cut_at_a_character() {
        let reply = Reply::NotMade("é".repeat(800));
        let Reply::NotMade(read) = parse_reply(&reply.encode().unwrap()).unwrap() else {
            panic!("not a reason");
        };
        assert!(read.len() <= usize::from(MAX_REASON));
    }

    #[tokio::test]
    async fn a_request_and_reply_cross_a_connection() {
        let (mut a, mut b) = tokio::io::duplex(1024);
        let request = Request {
            kind: Kind::Pdf,
            extension: "pdf".into(),
            size: 3,
        };
        write_all(&mut a, &request.encode().unwrap()).await.unwrap();
        assert_eq!(read_request(&mut b).await.unwrap(), request);
        let reply = Reply::Made {
            picture: vec![1, 2],
            pdf: Vec::new(),
            text: "Quarterly numbers".into(),
        };
        write_all(&mut b, &reply.encode().unwrap()).await.unwrap();
        drop(b);
        assert_eq!(read_reply(&mut a).await.unwrap(), reply);
    }
}
