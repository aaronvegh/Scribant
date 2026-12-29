//! Lines from the client, read with a limit (RFC 5321 2.3.8).
//!
//! A line must end in CRLF. A bare LF ends the session (RFC 5321 2.3.8 forbids it), as Postfix
//! does since the SMTP smuggling attacks of 2023: a server that reads lines one way and a later
//! one that reads them another can be made to see two messages in one. Only `CRLF . CRLF` ends
//! a message here, and nothing else does.

use std::io;

use tokio::io::{AsyncRead, AsyncReadExt};

/// How much is read from the network at a time.
const CHUNK: usize = 16 * 1024;

/// Why no line was read.
#[derive(Debug, thiserror::Error)]
pub(crate) enum LineError {
    /// The client closed the connection.
    #[error("the client closed the connection")]
    Closed,
    /// The line was longer than allowed; the rest of it has been skipped.
    #[error("line too long")]
    TooLong,
    /// The line ended in LF without CR.
    #[error("bare LF")]
    BareLf,
    /// The network failed.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// A buffered reader of CRLF lines.
#[derive(Debug)]
pub(crate) struct Lines<R> {
    inner: R,
    buffer: Vec<u8>,
    /// Where the unread bytes in `buffer` start.
    start: usize,
}

impl<R> Lines<R> {
    /// The stream, to write replies to.
    pub(crate) fn get_mut(&mut self) -> &mut R {
        &mut self.inner
    }
}

impl<R: AsyncRead + Unpin> Lines<R> {
    pub(crate) fn new(inner: R) -> Self {
        Self {
            inner,
            buffer: Vec::with_capacity(CHUNK),
            start: 0,
        }
    }

    /// Whether bytes have arrived that no line has been read from yet.
    pub(crate) fn has_buffered(&self) -> bool {
        self.start < self.buffer.len()
    }

    /// The reader, giving up what is buffered: only when nothing is (see
    /// [`Lines::has_buffered`]).
    pub(crate) fn into_inner(self) -> R {
        self.inner
    }

    /// The next line, without its CRLF, of at most `max` octets before it.
    ///
    /// # Errors
    /// As [`LineError`] says. After [`LineError::TooLong`] the reader is at the next line.
    pub(crate) async fn next(&mut self, max: usize) -> Result<Vec<u8>, LineError> {
        let mut scanned = 0;
        loop {
            let unread = &self.buffer[self.start..];
            if let Some(at) = unread[scanned..].iter().position(|&b| b == b'\n') {
                let end = scanned + at;
                if end == 0 || unread[end - 1] != b'\r' {
                    return Err(LineError::BareLf);
                }
                let line = unread[..end - 1].to_vec();
                self.start += end + 1;
                self.compact();
                if line.len() > max {
                    return Err(LineError::TooLong);
                }
                return Ok(line);
            }
            scanned = unread.len();
            // A line too long to keep: skip to its end, keeping nothing more of it.
            if scanned > max + 1 {
                self.start = self.buffer.len();
                self.compact();
                self.skip_line().await?;
                return Err(LineError::TooLong);
            }
            self.fill().await?;
        }
    }

    /// Reads and drops bytes up to and including the next LF.
    async fn skip_line(&mut self) -> Result<(), LineError> {
        loop {
            if let Some(at) = self.buffer[self.start..].iter().position(|&b| b == b'\n') {
                self.start += at + 1;
                self.compact();
                return Ok(());
            }
            self.start = self.buffer.len();
            self.compact();
            self.fill().await?;
        }
    }

    async fn fill(&mut self) -> Result<(), LineError> {
        // Straight into the buffer's spare room, so no chunk is held across the await.
        self.buffer.reserve(CHUNK);
        let read = self.inner.read_buf(&mut self.buffer).await?;
        if read == 0 {
            return Err(LineError::Closed);
        }
        Ok(())
    }

    fn compact(&mut self) {
        if self.start == self.buffer.len() {
            self.buffer.clear();
            self.start = 0;
        } else if self.start > CHUNK {
            self.buffer.drain(..self.start);
            self.start = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn lines_of(input: &[u8], max: usize) -> Vec<Result<Vec<u8>, String>> {
        let mut lines = Lines::new(input);
        let mut out = Vec::new();
        loop {
            match lines.next(max).await {
                Ok(line) => out.push(Ok(line)),
                Err(LineError::Closed) => return out,
                Err(error) => {
                    let fatal = matches!(error, LineError::BareLf | LineError::Io(_));
                    out.push(Err(error.to_string()));
                    if fatal {
                        return out;
                    }
                }
            }
        }
    }

    #[tokio::test]
    async fn lines_end_in_crlf() {
        assert_eq!(
            lines_of(b"EHLO a\r\nQUIT\r\n", 100).await,
            vec![Ok(b"EHLO a".to_vec()), Ok(b"QUIT".to_vec())]
        );
    }

    #[tokio::test]
    async fn a_bare_lf_is_refused() {
        assert_eq!(
            lines_of(b"EHLO a\nQUIT\r\n", 100).await,
            vec![Err("bare LF".to_owned())]
        );
        assert_eq!(lines_of(b"\n", 100).await, vec![Err("bare LF".to_owned())]);
    }

    #[tokio::test]
    async fn a_cr_inside_a_line_is_kept_as_it_is() {
        assert_eq!(lines_of(b"a\rb\r\n", 100).await, vec![Ok(b"a\rb".to_vec())]);
    }

    #[tokio::test]
    async fn a_long_line_is_skipped_and_reading_goes_on() {
        let mut input = vec![b'x'; 50_000];
        input.extend_from_slice(b"\r\nQUIT\r\n");
        assert_eq!(
            lines_of(&input, 100).await,
            vec![Err("line too long".to_owned()), Ok(b"QUIT".to_vec())]
        );
        assert_eq!(
            lines_of(b"0123456789\r\nok\r\n", 9).await,
            vec![Err("line too long".to_owned()), Ok(b"ok".to_vec())]
        );
    }

    #[tokio::test]
    async fn what_is_buffered_is_known() {
        let mut lines = Lines::new(&b"STARTTLS\r\nEHLO a\r\n"[..]);
        assert_eq!(lines.next(100).await.ok(), Some(b"STARTTLS".to_vec()));
        assert!(lines.has_buffered());
        let mut alone = Lines::new(&b"STARTTLS\r\n"[..]);
        assert_eq!(alone.next(100).await.ok(), Some(b"STARTTLS".to_vec()));
        assert!(!alone.has_buffered());
    }
}
