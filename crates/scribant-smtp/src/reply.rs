//! SMTP replies (RFC 5321 4.2), with enhanced status codes (RFC 2034, 3463).

use std::borrow::Cow;

/// One reply: a code, its enhanced status code if it has one, and one or more lines of text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    /// The three-digit code.
    pub code: u16,
    /// The enhanced status code, such as `5.1.1`, written before the text of each line.
    pub enhanced: Option<&'static str>,
    /// The lines of text, at least one.
    pub lines: Vec<Cow<'static, str>>,
}

impl Reply {
    /// A reply of one line.
    #[must_use]
    pub fn new(code: u16, enhanced: &'static str, text: impl Into<Cow<'static, str>>) -> Self {
        Self {
            code,
            enhanced: Some(enhanced),
            lines: vec![text.into()],
        }
    }

    /// A reply of one line with no enhanced status code: the greeting and the answer to
    /// `EHLO`, `HELO` and `DATA`, which RFC 2034 leaves without one.
    #[must_use]
    pub fn plain(code: u16, text: impl Into<Cow<'static, str>>) -> Self {
        Self {
            code,
            enhanced: None,
            lines: vec![text.into()],
        }
    }

    /// Whether the reply tells the client the command failed for good.
    #[must_use]
    pub fn is_permanent(&self) -> bool {
        self.code >= 500
    }

    /// Whether the reply tells the client to try again later.
    #[must_use]
    pub fn is_temporary(&self) -> bool {
        (400..500).contains(&self.code)
    }

    /// The reply as the client reads it, each line ending in CRLF. Text that could break the
    /// framing, a CR or LF, never reaches the wire.
    #[must_use]
    pub fn to_wire(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let last = self.lines.len().saturating_sub(1);
        for (i, line) in self.lines.iter().enumerate() {
            let separator = if i == last { ' ' } else { '-' };
            out.extend_from_slice(format!("{}{separator}", self.code).as_bytes());
            if let Some(enhanced) = self.enhanced {
                out.extend_from_slice(enhanced.as_bytes());
                out.push(b' ');
            }
            out.extend(
                line.bytes()
                    .map(|b| if b == b'\r' || b == b'\n' { b' ' } else { b }),
            );
            out.extend_from_slice(b"\r\n");
        }
        out
    }
}

/// The replies the gateway gives, in one place so the session reads plainly.
pub(crate) mod replies {
    use super::Reply;

    pub(crate) fn ok() -> Reply {
        Reply::new(250, "2.0.0", "OK")
    }
    pub(crate) fn sender_ok() -> Reply {
        Reply::new(250, "2.1.0", "Sender OK")
    }
    pub(crate) fn recipient_ok() -> Reply {
        Reply::new(250, "2.1.5", "Recipient OK")
    }
    pub(crate) fn reset() -> Reply {
        Reply::new(250, "2.0.0", "Reset")
    }
    pub(crate) fn bye() -> Reply {
        Reply::new(221, "2.0.0", "Bye")
    }
    pub(crate) fn start_data() -> Reply {
        Reply::plain(354, "End data with <CR><LF>.<CR><LF>")
    }
    pub(crate) fn start_tls() -> Reply {
        Reply::new(220, "2.0.0", "Ready to start TLS")
    }
    pub(crate) fn cannot_verify() -> Reply {
        Reply::new(
            252,
            "2.1.5",
            "Cannot verify the user, but will accept the message and attempt delivery",
        )
    }
    pub(crate) fn help() -> Reply {
        Reply::new(214, "2.0.0", "See RFC 5321")
    }
    pub(crate) fn not_available() -> Reply {
        Reply::new(
            421,
            "4.3.2",
            "Service not available, closing the connection",
        )
    }
    pub(crate) fn timed_out() -> Reply {
        Reply::new(421, "4.4.2", "Timed out, closing the connection")
    }
    pub(crate) fn too_busy() -> Reply {
        Reply::new(421, "4.7.0", "Too many connections, try again later")
    }
    pub(crate) fn try_later() -> Reply {
        Reply::new(451, "4.3.0", "Temporary failure, try again later")
    }
    pub(crate) fn too_many_recipients() -> Reply {
        Reply::new(452, "4.5.3", "Too many recipients")
    }
    pub(crate) fn tls_unavailable() -> Reply {
        Reply::new(454, "4.7.0", "TLS not available")
    }
    pub(crate) fn line_too_long() -> Reply {
        Reply::new(500, "5.5.2", "Line too long")
    }
    pub(crate) fn unknown_command() -> Reply {
        Reply::new(500, "5.5.1", "Command not recognised")
    }
    pub(crate) fn syntax() -> Reply {
        Reply::new(501, "5.5.4", "Syntax error in parameters or arguments")
    }
    pub(crate) fn bad_recipient_syntax() -> Reply {
        Reply::new(501, "5.1.3", "Bad recipient address syntax")
    }
    pub(crate) fn bad_sequence(why: &'static str) -> Reply {
        Reply::new(503, "5.5.1", why)
    }
    pub(crate) fn parameter() -> Reply {
        Reply::new(555, "5.5.4", "Parameter not recognised or not implemented")
    }
    pub(crate) fn tls_first() -> Reply {
        Reply::new(503, "5.5.1", "TLS already active")
    }
    pub(crate) fn unknown_recipient() -> Reply {
        Reply::new(550, "5.1.1", "No such recipient here")
    }
    pub(crate) fn no_relay() -> Reply {
        Reply::new(550, "5.7.1", "Relaying denied")
    }
    pub(crate) fn too_big() -> Reply {
        Reply::new(552, "5.3.4", "Message too big")
    }
    pub(crate) fn pipelined_after_starttls() -> Reply {
        Reply::new(
            554,
            "5.5.1",
            "Commands sent after STARTTLS before the TLS handshake are refused",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_of_several_lines_marks_each_but_the_last_with_a_hyphen() {
        let reply = Reply {
            code: 250,
            enhanced: None,
            lines: vec!["mail.example".into(), "PIPELINING".into(), "SIZE 10".into()],
        };
        assert_eq!(
            reply.to_wire(),
            b"250-mail.example\r\n250-PIPELINING\r\n250 SIZE 10\r\n".to_vec()
        );
    }

    #[test]
    fn enhanced_codes_come_before_the_text() {
        assert_eq!(
            replies::unknown_recipient().to_wire(),
            b"550 5.1.1 No such recipient here\r\n".to_vec()
        );
    }

    #[test]
    fn text_never_breaks_the_framing() {
        assert_eq!(
            Reply::plain(250, "one\r\n250 two").to_wire(),
            b"250 one  250 two\r\n".to_vec()
        );
    }
}
