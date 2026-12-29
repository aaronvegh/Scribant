//! The SMTP client, for mail going out (RFC 5321, decision 0099).
//!
//! It sends one message to one server: through the relay, or to one MX host. It sends each
//! command and waits for its reply, without pipelining, so each recipient gets its own answer
//! from `RCPT` and one refused address does not stop the others.
//!
//! - **TLS.** With [`Security::Required`] the server must offer STARTTLS and its certificate must
//!   check; with [`Security::Implicit`] the connection is TLS from the start, as on port 465.
//!   With [`Security::Opportunistic`], used for MX hosts, STARTTLS is used when it is offered,
//!   whatever the certificate (RFC 7435). Anything the server sent after its `220` to STARTTLS
//!   and before the handshake is refused, so nothing sent in plain text is read as if it came
//!   over TLS.
//! - **AUTH PLAIN** is sent only over TLS.
//! - **Replies** are read with limits: [`MAX_REPLY_LINE`] octets a line and [`MAX_REPLY_LINES`]
//!   lines a reply. [`parse_reply_line`] is fuzzed.
//! - **The message** is sent with its lines' leading dots doubled, ending in `CRLF . CRLF`.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use rustls::pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;

/// The longest reply line read, in octets. RFC 5321 allows 512; some servers send more.
pub const MAX_REPLY_LINE: usize = 4096;

/// The most lines one reply may have.
pub const MAX_REPLY_LINES: usize = 100;

/// How long a reply may take (RFC 5321 4.5.3.2 gives five minutes for most).
const REPLY_TIMEOUT: Duration = Duration::from_mins(5);

/// How long the reply to the end of the message may take (ten minutes, RFC 5321 4.5.3.2.6).
const FINAL_TIMEOUT: Duration = Duration::from_mins(10);

/// How long writing may take.
const WRITE_TIMEOUT: Duration = Duration::from_mins(3);

/// A reply from the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerReply {
    /// The three-digit code.
    pub code: u16,
    /// The text of its lines, joined with spaces, its enhanced status code included. At most
    /// [`MAX_REPLY_TEXT`] characters are kept.
    pub text: String,
}

/// The most of a reply's text kept.
pub const MAX_REPLY_TEXT: usize = 1000;

impl ServerReply {
    /// Whether it is a success: 2xx.
    #[must_use]
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.code)
    }

    /// Whether it says the failure is for good: 5xx.
    #[must_use]
    pub fn is_permanent(&self) -> bool {
        self.code >= 500
    }

    /// The enhanced status code at the start of its text, such as `5.1.1`, if it has one.
    #[must_use]
    pub fn enhanced(&self) -> Option<&str> {
        let first = self.text.split(' ').next()?;
        let mut parts = first.split('.');
        let class = parts.next()?;
        let subject = parts.next()?;
        let detail = parts.next()?;
        let ok = parts.next().is_none()
            && matches!(class, "2" | "4" | "5")
            && (1..=3).contains(&subject.len())
            && (1..=3).contains(&detail.len())
            && subject
                .bytes()
                .chain(detail.bytes())
                .all(|b| b.is_ascii_digit());
        ok.then_some(first)
    }

    /// The reply as it is kept: `550 5.1.1 No such user`.
    #[must_use]
    pub fn summary(&self) -> String {
        format!("{} {}", self.code, self.text)
    }
}

/// One line of a reply, read: its code, whether more lines follow, and its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplyLine<'a> {
    /// The code, from 200 to 599.
    pub code: u16,
    /// Whether another line of the same reply follows (`250-`).
    pub more: bool,
    /// The text after the code and separator, without the line's CRLF.
    pub text: &'a str,
}

/// Why a reply line could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReplyLineError {
    /// It is not `ddd`, `ddd text` or `ddd-text`, with a code from 200 to 599.
    #[error("not a reply line")]
    Malformed,
}

/// Reads one reply line, with or without its CRLF. The text is kept only if it is UTF-8; other
/// bytes become U+FFFD in [`ServerReply::text`], never here.
///
/// # Errors
/// If it is not a reply line.
pub fn parse_reply_line(line: &[u8]) -> Result<ReplyLine<'_>, ReplyLineError> {
    let line = line.strip_suffix(b"\r\n").unwrap_or(line);
    if line.len() > MAX_REPLY_LINE || line.len() < 3 {
        return Err(ReplyLineError::Malformed);
    }
    let (digits, rest) = line.split_at(3);
    if !digits.iter().all(u8::is_ascii_digit) {
        return Err(ReplyLineError::Malformed);
    }
    let code = digits
        .iter()
        .fold(0u16, |n, d| n * 10 + u16::from(d - b'0'));
    if !(200..600).contains(&code) {
        return Err(ReplyLineError::Malformed);
    }
    let (more, text) = match rest.split_first() {
        None => (false, &[][..]),
        Some((b' ', text)) => (false, text),
        Some((b'-', text)) => (true, text),
        Some(_) => return Err(ReplyLineError::Malformed),
    };
    if text.iter().any(|&b| b == b'\r' || b == b'\n' || b == 0) {
        return Err(ReplyLineError::Malformed);
    }
    let text = std::str::from_utf8(text).map_err(|_| ReplyLineError::Malformed)?;
    Ok(ReplyLine { code, more, text })
}

/// What a server's `EHLO` reply offers that the client uses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is an extension the server offers or does not"
)]
pub struct Offers {
    /// `STARTTLS`.
    pub starttls: bool,
    /// `AUTH`, with `PLAIN` among its mechanisms.
    pub auth_plain: bool,
    /// `SIZE`, and its limit if it gave one (0 for none).
    pub size: Option<u64>,
    /// `8BITMIME`.
    pub eight_bit: bool,
    /// `SMTPUTF8`.
    pub smtputf8: bool,
}

impl Offers {
    /// What the lines of an `EHLO` reply offer: every line after the first names one extension.
    #[must_use]
    pub fn read(lines: &[String]) -> Self {
        let mut offers = Self::default();
        for line in lines.iter().skip(1) {
            let mut words = line.split_ascii_whitespace();
            let Some(keyword) = words.next() else {
                continue;
            };
            match keyword.to_ascii_uppercase().as_str() {
                "STARTTLS" => offers.starttls = true,
                "AUTH" => {
                    offers.auth_plain |= words.any(|m| m.eq_ignore_ascii_case("PLAIN"));
                }
                "SIZE" => {
                    offers.size = Some(words.next().and_then(|n| n.parse().ok()).unwrap_or(0));
                }
                "8BITMIME" => offers.eight_bit = true,
                "SMTPUTF8" => offers.smtputf8 = true,
                _ => {}
            }
        }
        offers
    }
}

/// How the connection is made safe.
#[derive(Clone)]
pub enum Security {
    /// STARTTLS, which the server must offer, with a certificate that checks for `name`.
    Required(Arc<rustls::ClientConfig>),
    /// TLS from the first byte, with a certificate that checks for `name`.
    Implicit(Arc<rustls::ClientConfig>),
    /// STARTTLS when the server offers it, whatever its certificate; plain text otherwise.
    Opportunistic,
}

impl std::fmt::Debug for Security {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Required(_) => "Required",
            Self::Implicit(_) => "Implicit",
            Self::Opportunistic => "Opportunistic",
        })
    }
}

/// A user name and password for `AUTH PLAIN`.
#[derive(Clone)]
pub struct Credentials {
    /// The user name.
    pub username: String,
    /// The password.
    pub password: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("username", &self.username)
            .finish_non_exhaustive()
    }
}

/// How to talk to one server.
#[derive(Debug, Clone)]
pub struct Session {
    /// The name the client gives in `EHLO`.
    pub hello: String,
    /// The server's name, which its certificate is checked against.
    pub server: String,
    /// How the connection is made safe.
    pub security: Security,
    /// What to sign in with, if anything.
    pub credentials: Option<Credentials>,
}

/// One message to send: its envelope and its content, with CRLF line endings.
#[derive(Debug, Clone)]
pub struct Envelope<'a> {
    /// The envelope sender, or empty for none.
    pub from: &'a str,
    /// The recipients' addresses.
    pub to: &'a [String],
    /// The message.
    pub message: &'a [u8],
}

/// What happened to each recipient, in the envelope's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The server took the message for it.
    Sent(ServerReply),
    /// The server refused it, or the message, with this reply.
    Refused(ServerReply),
}

impl Outcome {
    /// The server's reply.
    #[must_use]
    pub const fn reply(&self) -> &ServerReply {
        match self {
            Self::Sent(r) | Self::Refused(r) => r,
        }
    }
}

/// Why nothing was sent to this server: every recipient waits or fails alike.
#[derive(Debug, thiserror::Error)]
pub enum SendError {
    /// The network failed, or the server closed the connection.
    #[error("the connection failed: {0}")]
    Io(#[from] std::io::Error),
    /// The server took too long.
    #[error("the server did not answer in time")]
    TimedOut,
    /// The server said something that is not SMTP.
    #[error("the server's reply could not be read")]
    Protocol,
    /// TLS was required, and the server did not offer it or the handshake failed.
    #[error("TLS could not be used: {0}")]
    Tls(String),
    /// The server refused the session, the sender or the sign-in, with this reply.
    #[error("refused: {}", .0.summary())]
    Refused(ServerReply),
    /// The message is larger than the server takes.
    #[error("the message is larger than the server's limit of {0} octets")]
    TooLarge(u64),
    /// An address needs SMTPUTF8, which the server does not offer.
    #[error("the server cannot take an address that is not ASCII")]
    NeedsUtf8,
}

impl SendError {
    /// Whether trying again later might work.
    #[must_use]
    pub fn is_temporary(&self) -> bool {
        match self {
            Self::Io(_) | Self::TimedOut | Self::Protocol | Self::Tls(_) => true,
            Self::Refused(reply) => !reply.is_permanent(),
            Self::TooLarge(_) | Self::NeedsUtf8 => false,
        }
    }
}

/// Sends `envelope` over `stream`, a connection to the server just opened.
///
/// # Errors
/// If nothing could be sent; see [`SendError`]. Refusals of single recipients, or of the message
/// after `DATA`, are outcomes, not errors.
pub async fn send(
    stream: TcpStream,
    session: &Session,
    envelope: &Envelope<'_>,
) -> Result<Vec<Outcome>, SendError> {
    let name =
        || ServerName::try_from(session.server.clone()).map_err(|e| SendError::Tls(e.to_string()));
    if let Security::Implicit(config) = &session.security {
        let tls = tokio_rustls::TlsConnector::from(Arc::clone(config))
            .connect(name()?, stream)
            .await
            .map_err(|e| SendError::Tls(e.to_string()))?;
        let mut conn = Conn::new(tls);
        expect_success(conn.reply(REPLY_TIMEOUT).await?)?;
        let offers = conn.ehlo(&session.hello).await?;
        return conn.transaction(session, &offers, true, envelope).await;
    }
    let mut conn = Conn::new(stream);
    expect_success(conn.reply(REPLY_TIMEOUT).await?)?;
    let offers = conn.ehlo(&session.hello).await?;
    let config = match &session.security {
        Security::Required(config) if offers.starttls => Some(Arc::clone(config)),
        Security::Required(_) => {
            return Err(SendError::Tls("the server does not offer STARTTLS".into()));
        }
        Security::Opportunistic if offers.starttls => Some(any_certificate()?),
        Security::Opportunistic | Security::Implicit(_) => None,
    };
    let Some(config) = config else {
        return conn.transaction(session, &offers, false, envelope).await;
    };
    conn.command(b"STARTTLS\r\n").await?;
    let ready = conn.reply(REPLY_TIMEOUT).await?;
    if ready.code != 220 {
        if matches!(session.security, Security::Required(_)) {
            return Err(SendError::Refused(ready));
        }
        // Offered, then refused: go on in plain text, as without it.
        return conn.transaction(session, &offers, false, envelope).await;
    }
    if conn.has_buffered() {
        // Sent before the handshake: never read as if it came over TLS.
        return Err(SendError::Protocol);
    }
    let tls = tokio_rustls::TlsConnector::from(config)
        .connect(name()?, conn.into_inner())
        .await
        .map_err(|e| SendError::Tls(e.to_string()))?;
    let mut conn = Conn::new(tls);
    let offers = conn.ehlo(&session.hello).await?;
    conn.transaction(session, &offers, true, envelope).await
}

fn expect_success(reply: ServerReply) -> Result<ServerReply, SendError> {
    if reply.is_success() {
        Ok(reply)
    } else {
        Err(SendError::Refused(reply))
    }
}

/// A connection, read a reply at a time.
struct Conn<S> {
    stream: S,
    buffer: Vec<u8>,
    start: usize,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Conn<S> {
    const fn new(stream: S) -> Self {
        Self {
            stream,
            buffer: Vec::new(),
            start: 0,
        }
    }

    fn has_buffered(&self) -> bool {
        self.start < self.buffer.len()
    }

    fn into_inner(self) -> S {
        self.stream
    }

    async fn command(&mut self, line: &[u8]) -> Result<(), SendError> {
        self.write(line).await
    }

    async fn write(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        tokio::time::timeout(WRITE_TIMEOUT, async {
            self.stream.write_all(bytes).await?;
            self.stream.flush().await
        })
        .await
        .map_err(|_| SendError::TimedOut)??;
        Ok(())
    }

    /// One line, without its CRLF.
    async fn line(&mut self) -> Result<Vec<u8>, SendError> {
        loop {
            if let Some(end) = self.buffer[self.start..]
                .windows(2)
                .position(|w| w == b"\r\n")
            {
                let line = self.buffer[self.start..self.start + end].to_vec();
                self.start += end + 2;
                if self.start == self.buffer.len() {
                    self.buffer.clear();
                    self.start = 0;
                }
                return Ok(line);
            }
            if self.buffer.len() - self.start > MAX_REPLY_LINE + 2 {
                return Err(SendError::Protocol);
            }
            let mut chunk = [0u8; 4096];
            let n = self.stream.read(&mut chunk).await?;
            if n == 0 {
                return Err(SendError::Io(std::io::ErrorKind::UnexpectedEof.into()));
            }
            self.buffer.extend_from_slice(&chunk[..n]);
        }
    }

    /// A whole reply, its lines' text kept for `EHLO`.
    async fn reply_lines(&mut self, wait: Duration) -> Result<(u16, Vec<String>), SendError> {
        tokio::time::timeout(wait, async {
            let mut lines = Vec::new();
            let mut code = None;
            loop {
                let raw = self.line().await?;
                let line = parse_reply_line(&raw).map_err(|_| SendError::Protocol)?;
                if *code.get_or_insert(line.code) != line.code {
                    return Err(SendError::Protocol);
                }
                lines.push(line.text.to_owned());
                if !line.more {
                    return Ok((line.code, lines));
                }
                if lines.len() == MAX_REPLY_LINES {
                    return Err(SendError::Protocol);
                }
            }
        })
        .await
        .map_err(|_| SendError::TimedOut)?
    }

    async fn reply(&mut self, wait: Duration) -> Result<ServerReply, SendError> {
        let (code, lines) = self.reply_lines(wait).await?;
        Ok(summarise(code, &lines))
    }

    async fn ehlo(&mut self, hello: &str) -> Result<Offers, SendError> {
        self.command(format!("EHLO {hello}\r\n").as_bytes()).await?;
        let (code, lines) = self.reply_lines(REPLY_TIMEOUT).await?;
        if (200..300).contains(&code) {
            return Ok(Offers::read(&lines));
        }
        // A server too old for EHLO: HELO, with no extensions.
        self.command(format!("HELO {hello}\r\n").as_bytes()).await?;
        expect_success(self.reply(REPLY_TIMEOUT).await?)?;
        Ok(Offers::default())
    }

    async fn transaction(
        &mut self,
        session: &Session,
        offers: &Offers,
        secure: bool,
        envelope: &Envelope<'_>,
    ) -> Result<Vec<Outcome>, SendError> {
        if let Some(credentials) = &session.credentials {
            if !secure || !offers.auth_plain {
                return Err(SendError::Tls(
                    "the relay must offer AUTH PLAIN over TLS".into(),
                ));
            }
            let token = base64::engine::general_purpose::STANDARD.encode(format!(
                "\0{}\0{}",
                credentials.username, credentials.password
            ));
            self.command(format!("AUTH PLAIN {token}\r\n").as_bytes())
                .await?;
            expect_success(self.reply(REPLY_TIMEOUT).await?)?;
        }
        let size = envelope.message.len() as u64;
        if let Some(limit) = offers.size.filter(|&l| l > 0 && size > l) {
            return Err(SendError::TooLarge(limit));
        }
        let utf8 = !envelope.from.is_ascii() || envelope.to.iter().any(|a| !a.is_ascii());
        if utf8 && !offers.smtputf8 {
            return Err(SendError::NeedsUtf8);
        }
        let mut mail = format!("MAIL FROM:<{}>", envelope.from);
        if offers.size.is_some() {
            mail.push_str(" SIZE=");
            mail.push_str(&size.to_string());
        }
        if offers.eight_bit {
            mail.push_str(" BODY=8BITMIME");
        }
        if utf8 {
            mail.push_str(" SMTPUTF8");
        }
        mail.push_str("\r\n");
        self.command(mail.as_bytes()).await?;
        expect_success(self.reply(REPLY_TIMEOUT).await?)?;
        let mut answers = Vec::with_capacity(envelope.to.len());
        for to in envelope.to {
            self.command(format!("RCPT TO:<{to}>\r\n").as_bytes())
                .await?;
            answers.push(self.reply(REPLY_TIMEOUT).await?);
        }
        if !answers.iter().any(ServerReply::is_success) {
            self.quit().await;
            return Ok(answers.into_iter().map(Outcome::Refused).collect());
        }
        self.command(b"DATA\r\n").await?;
        let start = self.reply(REPLY_TIMEOUT).await?;
        if start.code != 354 {
            self.quit().await;
            return Ok(answers
                .into_iter()
                .map(|a| Outcome::Refused(if a.is_success() { start.clone() } else { a }))
                .collect());
        }
        self.write(&dot_stuffed(envelope.message)).await?;
        let end = self.reply(FINAL_TIMEOUT).await?;
        self.quit().await;
        Ok(answers
            .into_iter()
            .map(|a| match (a.is_success(), end.is_success()) {
                (true, true) => Outcome::Sent(end.clone()),
                (true, false) => Outcome::Refused(end.clone()),
                (false, _) => Outcome::Refused(a),
            })
            .collect())
    }

    /// Ends the session politely; whatever happens is of no consequence.
    async fn quit(&mut self) {
        if self.command(b"QUIT\r\n").await.is_ok() {
            let _ = self.reply(Duration::from_secs(10)).await;
        }
    }
}

/// A reply's lines as one text, cut to [`MAX_REPLY_TEXT`].
fn summarise(code: u16, lines: &[String]) -> ServerReply {
    let mut text: String = lines.join(" ");
    if text.len() > MAX_REPLY_TEXT {
        let mut end = MAX_REPLY_TEXT;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    ServerReply { code, text }
}

/// The message as `DATA` sends it: every line ends in CRLF, a line starting with `.` gets
/// another, and `CRLF . CRLF` ends it.
#[must_use]
pub fn dot_stuffed(message: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(message.len() + message.len() / 64 + 5);
    let mut at_line_start = true;
    let mut previous = 0u8;
    for &b in message {
        if at_line_start && b == b'.' {
            out.push(b'.');
        }
        if b == b'\n' && previous != b'\r' {
            out.push(b'\r');
        }
        out.push(b);
        at_line_start = b == b'\n';
        previous = b;
    }
    if !at_line_start {
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(b".\r\n");
    out
}

/// A TLS configuration for opportunistic STARTTLS: any certificate is taken, though the
/// handshake's signatures are still checked, so the session is at least encrypted (RFC 7435).
fn any_certificate() -> Result<Arc<rustls::ClientConfig>, SendError> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = Arc::new(AnyCertificate(Arc::clone(&provider)));
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .map_err(|e| SendError::Tls(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// Takes any certificate, for opportunistic TLS only.
#[derive(Debug)]
struct AnyCertificate(Arc<rustls::crypto::CryptoProvider>);

impl rustls::client::danger::ServerCertVerifier for AnyCertificate {
    fn verify_server_cert(
        &self,
        _end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

#[cfg(test)]
pub(crate) mod tests;
