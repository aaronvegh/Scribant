//! One SMTP session, from the greeting to `QUIT` (RFC 5321 3, 4.1; decision 0098).
//!
//! The session knows the protocol and nothing else. It asks its [`Gateway`] whether a recipient
//! is one of the instance's, and hands it each message once the client has sent it all; the
//! gateway's answer is the reply the client gets. Anything that speaks bytes can carry it, so
//! the tests drive it without a socket.

use std::future::Future;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio_rustls::TlsAcceptor;

use crate::command::{self, Command, CommandError, MailParameters, Mailbox};
use crate::lines::{LineError, Lines};
use crate::reply::{Reply, replies};

/// The session's limits and name (decision 0098).
#[derive(Debug, Clone)]
pub struct Settings {
    /// The name the gateway gives in its greeting and its `Received` lines: the instance's host.
    pub hostname: String,
    /// The largest message, in octets, as sent, announced in `SIZE`.
    pub max_message: usize,
    /// The most recipients of one message.
    pub max_recipients: usize,
    /// How long the client may take over each command, and each line of a message.
    pub command_timeout: Duration,
    /// How many commands may fail before the session is closed.
    pub max_errors: u32,
}

impl Settings {
    /// The limits of decision 0098, for `hostname`.
    #[must_use]
    pub fn new(hostname: impl Into<String>) -> Self {
        Self {
            hostname: hostname.into(),
            max_message: 25 * 1024 * 1024,
            max_recipients: 100,
            command_timeout: Duration::from_mins(5),
            max_errors: 10,
        }
    }
}

/// What the gateway says of a recipient.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recipient<R> {
    /// One of the instance's: the message will be delivered to it.
    Accept(R),
    /// On one of the instance's domains, but no mailbox has it.
    Unknown,
    /// Not on any of the instance's domains: the gateway relays nothing.
    NotOurs,
    /// The gateway cannot say just now.
    TryLater,
}

/// A message's envelope: who sent it, from where, and the recipients the gateway accepted.
#[derive(Debug, Clone)]
pub struct Envelope<R> {
    /// The client's address.
    pub peer: IpAddr,
    /// The name the client gave in `EHLO` or `HELO`.
    pub helo: String,
    /// Whether the session was under TLS when the message was sent.
    pub tls: bool,
    /// The reverse path, `None` for a bounce.
    pub from: Option<Mailbox>,
    /// The parameters of `MAIL FROM:`.
    pub parameters: MailParameters,
    /// The accepted recipients, in the order they were given.
    pub recipients: Vec<R>,
}

/// What the session asks of the rest of the gateway.
pub trait Gateway: Send + Sync {
    /// What the gateway keeps of an accepted recipient.
    type Recipient: Send;

    /// Whether `mailbox` is one of the instance's.
    fn recipient(
        &self,
        mailbox: &Mailbox,
    ) -> impl Future<Output = Recipient<Self::Recipient>> + Send;

    /// Receives a whole message, as sent, with dot-stuffing undone. The reply is the client's
    /// answer to the message: 250 once it is stored, or why it was refused.
    fn receive(
        &self,
        envelope: Envelope<Self::Recipient>,
        message: Vec<u8>,
    ) -> impl Future<Output = Reply> + Send;
}

/// How a session ended badly. A session that ends with `QUIT`, or with the client closing the
/// connection, has not.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// The network failed.
    #[error("the network failed: {0}")]
    Io(#[from] std::io::Error),
    /// The client took too long.
    #[error("the client timed out")]
    TimedOut,
    /// The client sent a bare LF.
    #[error("the client sent a bare LF")]
    BareLf,
    /// The client sent too many commands that failed.
    #[error("the client made too many errors")]
    TooManyErrors,
    /// The client sent commands after `STARTTLS` before the handshake.
    #[error("the client sent commands after STARTTLS before the handshake")]
    PipelinedAfterStartTls,
    /// The TLS handshake failed.
    #[error("the TLS handshake failed: {0}")]
    Tls(std::io::Error),
}

/// How one part of a session, before or after TLS, ended.
enum Ended {
    Done,
    StartTls,
}

/// Runs a session on `stream` with the client at `peer`, offering STARTTLS if `tls` is given.
///
/// # Errors
/// As [`SessionError`] says.
pub async fn serve<S, G>(
    stream: S,
    peer: IpAddr,
    gateway: &G,
    settings: &Settings,
    tls: Option<Arc<rustls::ServerConfig>>,
) -> Result<(), SessionError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send,
    G: Gateway,
{
    let mut lines = Lines::new(stream);
    let greeting = Reply::plain(220, format!("{} ESMTP Scribant", settings.hostname));
    write(&mut lines, &greeting).await?;
    let offer_tls = tls.is_some();
    match converse(&mut lines, peer, gateway, settings, offer_tls, false).await? {
        Ended::Done => Ok(()),
        Ended::StartTls => {
            let Some(config) = tls else {
                return Ok(());
            };
            // Anything already sent after STARTTLS would be read as if it came under TLS: the
            // command injection of CVE-2011-0411. It is refused, and the session closed.
            if lines.has_buffered() {
                write(&mut lines, &replies::pipelined_after_starttls()).await?;
                return Err(SessionError::PipelinedAfterStartTls);
            }
            write(&mut lines, &replies::start_tls()).await?;
            let stream = lines.into_inner();
            let accepted = tokio::time::timeout(
                settings.command_timeout,
                TlsAcceptor::from(config).accept(stream),
            )
            .await
            .map_err(|_| SessionError::TimedOut)?
            .map_err(SessionError::Tls)?;
            let mut lines = Lines::new(accepted);
            converse(&mut lines, peer, gateway, settings, false, true).await?;
            Ok(())
        }
    }
}

async fn write<S: AsyncWrite + Unpin>(lines: &mut Lines<S>, reply: &Reply) -> std::io::Result<()> {
    let stream = lines.get_mut();
    stream.write_all(&reply.to_wire()).await?;
    stream.flush().await
}

/// A transaction: from `MAIL` to the end of `DATA`, or `RSET`.
struct Transaction<R> {
    from: Option<Mailbox>,
    parameters: MailParameters,
    recipients: Vec<R>,
}

#[expect(
    clippy::too_many_lines,
    reason = "one match over the commands reads most plainly as the protocol's state machine"
)]
async fn converse<S, G>(
    lines: &mut Lines<S>,
    peer: IpAddr,
    gateway: &G,
    settings: &Settings,
    offer_tls: bool,
    tls: bool,
) -> Result<Ended, SessionError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send,
    G: Gateway,
{
    let mut helo: Option<String> = None;
    let mut transaction: Option<Transaction<G::Recipient>> = None;
    let mut errors = 0u32;
    loop {
        let line = match tokio::time::timeout(
            settings.command_timeout,
            lines.next(command::MAX_COMMAND_LEN),
        )
        .await
        {
            Err(_) => {
                write(lines, &replies::timed_out()).await?;
                return Err(SessionError::TimedOut);
            }
            Ok(Err(LineError::Closed)) => return Ok(Ended::Done),
            Ok(Err(LineError::Io(error))) => return Err(error.into()),
            Ok(Err(LineError::BareLf)) => {
                write(lines, &Reply::new(521, "5.5.2", "Bare <LF> received")).await?;
                return Err(SessionError::BareLf);
            }
            Ok(Err(LineError::TooLong)) => Err(CommandError::TooLong),
            Ok(Ok(line)) => command::parse(&line),
        };
        let reply = match line {
            Err(error) => command_error(error),
            Ok(Command::Ehlo(name)) => {
                transaction = None;
                helo = Some(name);
                ehlo_reply(settings, offer_tls)
            }
            Ok(Command::Helo(name)) => {
                transaction = None;
                helo = Some(name);
                Reply::plain(250, settings.hostname.clone())
            }
            Ok(Command::StartTls) if tls => replies::tls_first(),
            Ok(Command::StartTls) if !offer_tls => replies::tls_unavailable(),
            Ok(Command::StartTls) => return Ok(Ended::StartTls),
            Ok(Command::Mail { from, parameters }) => {
                if helo.is_none() {
                    replies::bad_sequence("Send EHLO or HELO first")
                } else if transaction.is_some() {
                    replies::bad_sequence("Sender already given")
                } else if parameters
                    .size
                    .is_some_and(|size| size > settings.max_message as u64)
                {
                    replies::too_big()
                } else {
                    transaction = Some(Transaction {
                        from,
                        parameters,
                        recipients: Vec::new(),
                    });
                    replies::sender_ok()
                }
            }
            Ok(Command::Rcpt(mailbox)) => match transaction.as_mut() {
                None => replies::bad_sequence("Send MAIL first"),
                Some(t) if t.recipients.len() >= settings.max_recipients => {
                    replies::too_many_recipients()
                }
                Some(t) => match gateway.recipient(&mailbox).await {
                    Recipient::Accept(recipient) => {
                        t.recipients.push(recipient);
                        replies::recipient_ok()
                    }
                    Recipient::Unknown => replies::unknown_recipient(),
                    Recipient::NotOurs => replies::no_relay(),
                    Recipient::TryLater => replies::try_later(),
                },
            },
            Ok(Command::Data) => match transaction.take() {
                None => replies::bad_sequence("Send MAIL first"),
                Some(t) if t.recipients.is_empty() => {
                    transaction = Some(t);
                    Reply::new(554, "5.5.1", "No valid recipients")
                }
                Some(t) => {
                    write(lines, &replies::start_data()).await?;
                    let message = read_message(lines, settings).await?;
                    match message {
                        None => replies::too_big(),
                        Some(message) => {
                            let envelope = Envelope {
                                peer,
                                helo: helo.clone().unwrap_or_default(),
                                tls,
                                from: t.from,
                                parameters: t.parameters,
                                recipients: t.recipients,
                            };
                            gateway.receive(envelope, message).await
                        }
                    }
                }
            },
            Ok(Command::Rset) => {
                transaction = None;
                replies::reset()
            }
            Ok(Command::Noop) => replies::ok(),
            Ok(Command::Vrfy) => replies::cannot_verify(),
            Ok(Command::Help) => replies::help(),
            Ok(Command::Quit) => {
                write(lines, &replies::bye()).await?;
                return Ok(Ended::Done);
            }
        };
        if reply.is_permanent() {
            errors += 1;
        }
        write(lines, &reply).await?;
        if errors >= settings.max_errors {
            write(lines, &replies::not_available()).await?;
            return Err(SessionError::TooManyErrors);
        }
    }
}

fn command_error(error: CommandError) -> Reply {
    match error {
        CommandError::TooLong => replies::line_too_long(),
        CommandError::Unknown => replies::unknown_command(),
        CommandError::Syntax => replies::syntax(),
        CommandError::PathTooLong => replies::bad_recipient_syntax(),
        CommandError::Parameter => replies::parameter(),
    }
}

fn ehlo_reply(settings: &Settings, offer_tls: bool) -> Reply {
    let mut lines = vec![
        settings.hostname.clone().into(),
        "PIPELINING".into(),
        format!("SIZE {}", settings.max_message).into(),
        "8BITMIME".into(),
        "SMTPUTF8".into(),
        "ENHANCEDSTATUSCODES".into(),
    ];
    if offer_tls {
        lines.push("STARTTLS".into());
    }
    Reply {
        code: 250,
        enhanced: None,
        lines,
    }
}

/// The message after `DATA`, to its `CRLF . CRLF`, with dot-stuffing undone (RFC 5321
/// 4.5.2): `None` if it was too big, which is known only once all of it is read.
async fn read_message<S>(
    lines: &mut Lines<S>,
    settings: &Settings,
) -> Result<Option<Vec<u8>>, SessionError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send,
{
    let mut message = Vec::new();
    let mut too_big = false;
    loop {
        let room = settings.max_message.saturating_sub(message.len());
        let line = match tokio::time::timeout(settings.command_timeout, lines.next(room + 1)).await
        {
            Err(_) => {
                write(lines, &replies::timed_out()).await?;
                return Err(SessionError::TimedOut);
            }
            Ok(Err(LineError::Closed)) => {
                return Err(SessionError::Io(std::io::ErrorKind::UnexpectedEof.into()));
            }
            Ok(Err(LineError::Io(error))) => return Err(error.into()),
            Ok(Err(LineError::BareLf)) => {
                write(lines, &Reply::new(521, "5.5.2", "Bare <LF> received")).await?;
                return Err(SessionError::BareLf);
            }
            Ok(Err(LineError::TooLong)) => {
                too_big = true;
                continue;
            }
            Ok(Ok(line)) => line,
        };
        if line == b"." {
            return Ok(if too_big { None } else { Some(message) });
        }
        if too_big {
            continue;
        }
        let line = line.strip_prefix(b".").unwrap_or(&line);
        if message.len() + line.len() + 2 > settings.max_message {
            too_big = true;
            message = Vec::new();
            continue;
        }
        message.extend_from_slice(line);
        message.extend_from_slice(b"\r\n");
    }
}

#[cfg(test)]
mod tests;
