//! SMTP commands, as the gateway reads them from the network (RFC 5321 4.1, decision 0098).
//!
//! Everything here is network input from anyone on the internet, so the parser is strict about
//! form and lengths, never panics, and is fuzzed (`smtp_command`). It is deliberately lenient in
//! the ways real senders need: verbs in any case, a space after `FROM:` or `TO:`, and source
//! routes, which are read and ignored (RFC 5321 4.1.2, C.).

use std::fmt;

/// The longest command line, without its CRLF (RFC 5321 4.5.3.1.4 allows 512 octets with it;
/// parameters for extensions may make it longer, 4.5.3.1.4 and RFC 1869 4.1.2).
pub const MAX_COMMAND_LEN: usize = 2048;

/// The longest path, with its angle brackets (RFC 5321 4.5.3.1.3).
const MAX_PATH_LEN: usize = 256;

/// The longest local part (RFC 5321 4.5.3.1.1).
const MAX_LOCAL_LEN: usize = 64;

/// The longest domain (RFC 5321 4.5.3.1.2).
const MAX_DOMAIN_LEN: usize = 255;

/// The longest `HELO` or `EHLO` argument kept; longer ones are refused.
const MAX_HELO_LEN: usize = 255;

/// The most parameters after `MAIL FROM:` or `RCPT TO:`.
const MAX_PARAMETERS: usize = 16;

/// A command the gateway understands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// `EHLO`, with the client's name for itself.
    Ehlo(String),
    /// `HELO`, with the client's name for itself.
    Helo(String),
    /// `MAIL FROM:`, with the sender, `None` for the null path `<>` of a bounce.
    Mail {
        /// The reverse path.
        from: Option<Mailbox>,
        /// Its parameters.
        parameters: MailParameters,
    },
    /// `RCPT TO:`, with one recipient.
    Rcpt(Mailbox),
    /// `DATA`.
    Data,
    /// `RSET`.
    Rset,
    /// `NOOP`, whatever its argument.
    Noop,
    /// `QUIT`.
    Quit,
    /// `VRFY`, whatever its argument: it is always answered 252, revealing nothing.
    Vrfy,
    /// `HELP`, whatever its argument.
    Help,
    /// `STARTTLS`.
    StartTls,
}

/// The parameters of `MAIL FROM:` the gateway reads (RFC 1870, 6152, 6531).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MailParameters {
    /// `SIZE=`: the size the sender declares.
    pub size: Option<u64>,
    /// `BODY=8BITMIME`.
    pub eight_bit: bool,
    /// `SMTPUTF8`.
    pub utf8: bool,
}

/// An address in a path: a local part and a domain, as the sender wrote them, except that the
/// domain is in lower case. Quoted local parts are kept with their quotes, unescaped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mailbox {
    /// The part before the `@`.
    pub local: String,
    /// The part after it: a domain name in lower case, or an address literal such as
    /// `[192.0.2.1]`.
    pub domain: String,
}

impl Mailbox {
    /// Whether this is the special recipient `<postmaster>`, with no domain (RFC 5321 4.5.1).
    #[must_use]
    pub fn is_bare_postmaster(&self) -> bool {
        self.domain.is_empty()
    }
}

impl fmt::Display for Mailbox {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.domain.is_empty() {
            f.write_str(&self.local)
        } else {
            write!(f, "{}@{}", self.local, self.domain)
        }
    }
}

/// Why a line is not a command the gateway accepts, which says what to answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CommandError {
    /// The line is longer than [`MAX_COMMAND_LEN`] (500 5.5.2).
    #[error("line too long")]
    TooLong,
    /// The verb is not one the gateway knows (500 5.5.1).
    #[error("command not recognised")]
    Unknown,
    /// A known verb with arguments that are not right (501 5.5.4).
    #[error("syntax error in parameters or arguments")]
    Syntax,
    /// A path that is too long, or whose parts are (501 5.1.3 for a recipient).
    #[error("path too long")]
    PathTooLong,
    /// A parameter the gateway does not offer (555 5.5.4).
    #[error("parameter not recognised or not implemented")]
    Parameter,
}

/// Reads one command line, without its CRLF.
///
/// # Errors
/// As [`CommandError`] says.
pub fn parse(line: &[u8]) -> Result<Command, CommandError> {
    if line.len() > MAX_COMMAND_LEN {
        return Err(CommandError::TooLong);
    }
    // A command is ASCII, apart from addresses under SMTPUTF8, which are UTF-8 (RFC 6531 3.3).
    let line = std::str::from_utf8(line).map_err(|_| CommandError::Syntax)?;
    let (verb, rest) = match line.find(' ') {
        Some(at) => (&line[..at], &line[at + 1..]),
        None => (line, ""),
    };
    // Verbs are four letters, or eight for STARTTLS; anything else is not a verb.
    if verb.len() > 8 || !verb.bytes().all(|b| b.is_ascii_alphabetic()) {
        return Err(CommandError::Unknown);
    }
    match verb.to_ascii_uppercase().as_str() {
        "EHLO" => helo_name(rest).map(Command::Ehlo),
        "HELO" => helo_name(rest).map(Command::Helo),
        "MAIL" => mail(rest),
        "RCPT" => rcpt(rest),
        "DATA" => no_argument(rest, Command::Data),
        "RSET" => no_argument(rest, Command::Rset),
        "QUIT" => no_argument(rest, Command::Quit),
        "STARTTLS" => no_argument(rest, Command::StartTls),
        "NOOP" => Ok(Command::Noop),
        "HELP" => Ok(Command::Help),
        "VRFY" => {
            if rest.trim().is_empty() {
                Err(CommandError::Syntax)
            } else {
                Ok(Command::Vrfy)
            }
        }
        _ => Err(CommandError::Unknown),
    }
}

fn no_argument(rest: &str, command: Command) -> Result<Command, CommandError> {
    if rest.trim().is_empty() {
        Ok(command)
    } else {
        Err(CommandError::Syntax)
    }
}

/// The client's name for itself: a domain or an address literal. Some clients send other text;
/// anything printable without spaces is kept, as it is only recorded and checked by SPF.
fn helo_name(rest: &str) -> Result<String, CommandError> {
    let name = rest.trim();
    if name.is_empty() || name.len() > MAX_HELO_LEN || name.contains(' ') {
        return Err(CommandError::Syntax);
    }
    if !name.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(CommandError::Syntax);
    }
    Ok(name.to_ascii_lowercase())
}

/// What follows a keyword such as `FROM:`, in any case, with any spaces after the colon.
fn after_keyword<'a>(rest: &'a str, keyword: &str) -> Result<&'a str, CommandError> {
    let head = rest.get(..keyword.len()).ok_or(CommandError::Syntax)?;
    if !head.eq_ignore_ascii_case(keyword) {
        return Err(CommandError::Syntax);
    }
    Ok(rest[keyword.len()..].trim_start_matches(' '))
}

/// Splits `<path> params` into the path, with its brackets, and the parameters' text.
fn path_and_parameters(rest: &str) -> Result<(&str, &str), CommandError> {
    if !rest.starts_with('<') {
        return Err(CommandError::Syntax);
    }
    let close = closing_bracket(rest).ok_or(CommandError::Syntax)?;
    let path = &rest[..=close];
    let after = &rest[close + 1..];
    if !after.is_empty() && !after.starts_with(' ') {
        return Err(CommandError::Syntax);
    }
    if path.len() > MAX_PATH_LEN {
        return Err(CommandError::PathTooLong);
    }
    Ok((path, after.trim()))
}

/// The index of the `>` that closes a path, skipping any inside a quoted local part.
fn closing_bracket(text: &str) -> Option<usize> {
    let mut quoted = false;
    let mut escaped = false;
    for (i, c) in text.char_indices().skip(1) {
        if escaped {
            escaped = false;
        } else if quoted && c == '\\' {
            escaped = true;
        } else if c == '"' {
            quoted = !quoted;
        } else if c == '>' && !quoted {
            return Some(i);
        }
    }
    None
}

fn mail(rest: &str) -> Result<Command, CommandError> {
    let rest = after_keyword(rest, "FROM:")?;
    let (path, parameters) = path_and_parameters(rest)?;
    let from = if path == "<>" {
        None
    } else {
        Some(mailbox_in_path(path)?)
    };
    let parameters = mail_parameters(parameters)?;
    Ok(Command::Mail { from, parameters })
}

fn rcpt(rest: &str) -> Result<Command, CommandError> {
    let rest = after_keyword(rest, "TO:")?;
    let (path, parameters) = path_and_parameters(rest)?;
    // RCPT takes no parameters the gateway offers (it offers no DSN, RFC 3461).
    if !parameters.is_empty() {
        return Err(CommandError::Parameter);
    }
    // `<postmaster>` with no domain must be accepted (RFC 5321 4.5.1).
    if path.eq_ignore_ascii_case("<postmaster>") {
        return Ok(Command::Rcpt(Mailbox {
            local: "postmaster".to_owned(),
            domain: String::new(),
        }));
    }
    mailbox_in_path(path).map(Command::Rcpt)
}

fn mail_parameters(text: &str) -> Result<MailParameters, CommandError> {
    let mut parameters = MailParameters::default();
    for (n, parameter) in text.split(' ').filter(|p| !p.is_empty()).enumerate() {
        if n >= MAX_PARAMETERS {
            return Err(CommandError::Syntax);
        }
        let (keyword, value) = match parameter.find('=') {
            Some(at) => (&parameter[..at], Some(&parameter[at + 1..])),
            None => (parameter, None),
        };
        match (keyword.to_ascii_uppercase().as_str(), value) {
            ("SIZE", Some(value)) => {
                if value.is_empty()
                    || value.len() > 20
                    || !value.bytes().all(|b| b.is_ascii_digit())
                {
                    return Err(CommandError::Syntax);
                }
                parameters.size = Some(value.parse().map_err(|_| CommandError::Syntax)?);
            }
            ("BODY", Some(value)) if value.eq_ignore_ascii_case("8BITMIME") => {
                parameters.eight_bit = true;
            }
            ("BODY", Some(value)) if value.eq_ignore_ascii_case("7BIT") => {}
            ("SMTPUTF8", None) => parameters.utf8 = true,
            _ => return Err(CommandError::Parameter),
        }
    }
    Ok(parameters)
}

/// The mailbox in `<[route:]mailbox>`. A source route is read and ignored (RFC 5321 C.).
fn mailbox_in_path(path: &str) -> Result<Mailbox, CommandError> {
    let inner = path
        .strip_prefix('<')
        .and_then(|p| p.strip_suffix('>'))
        .ok_or(CommandError::Syntax)?;
    let inner = if inner.starts_with('@') {
        let colon = inner.find(':').ok_or(CommandError::Syntax)?;
        let route = &inner[..colon];
        for hop in route.split(',') {
            let domain = hop.strip_prefix('@').ok_or(CommandError::Syntax)?;
            domain_part(domain)?;
        }
        &inner[colon + 1..]
    } else {
        inner
    };
    let at = first_unquoted_at(inner).ok_or(CommandError::Syntax)?;
    let local = local_part(&inner[..at])?;
    let domain = domain_part(&inner[at + 1..])?;
    Ok(Mailbox { local, domain })
}

/// The index of the `@` between the local part and the domain: the first one outside quotes.
fn first_unquoted_at(text: &str) -> Option<usize> {
    let mut quoted = false;
    let mut escaped = false;
    for (i, c) in text.char_indices() {
        if escaped {
            escaped = false;
        } else if quoted && c == '\\' {
            escaped = true;
        } else if c == '"' {
            quoted = !quoted;
        } else if c == '@' && !quoted {
            return Some(i);
        }
    }
    None
}

/// Whether `c` may stand in an atom: RFC 5321's atext, and any non-ASCII character, which
/// SMTPUTF8 allows (RFC 6531 3.3).
fn is_atext(c: char) -> bool {
    c.is_ascii_alphanumeric() || "!#$%&'*+-/=?^_`{|}~".contains(c) || !c.is_ascii()
}

/// A local part: a dot-string, or a quoted string (RFC 5321 4.1.2).
fn local_part(text: &str) -> Result<String, CommandError> {
    if text.is_empty() {
        return Err(CommandError::Syntax);
    }
    if text.len() > MAX_LOCAL_LEN {
        return Err(CommandError::PathTooLong);
    }
    if let Some(quoted) = text.strip_prefix('"') {
        let body = quoted.strip_suffix('"').ok_or(CommandError::Syntax)?;
        let mut out = String::with_capacity(body.len() + 2);
        out.push('"');
        let mut chars = body.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    let escaped = chars.next().ok_or(CommandError::Syntax)?;
                    if !(' '..='~').contains(&escaped) {
                        return Err(CommandError::Syntax);
                    }
                    out.push(escaped);
                }
                '"' => return Err(CommandError::Syntax),
                c if (c.is_ascii() && (' '..='~').contains(&c)) || !c.is_ascii() => out.push(c),
                _ => return Err(CommandError::Syntax),
            }
        }
        out.push('"');
        return Ok(out);
    }
    if text
        .split('.')
        .any(|atom| atom.is_empty() || !atom.chars().all(is_atext))
    {
        return Err(CommandError::Syntax);
    }
    Ok(text.to_owned())
}

/// A domain: letters, digits and hyphens in dot-separated labels, or an address literal
/// (RFC 5321 4.1.2, 4.1.3). Kept in lower case.
fn domain_part(text: &str) -> Result<String, CommandError> {
    if text.is_empty() {
        return Err(CommandError::Syntax);
    }
    if text.len() > MAX_DOMAIN_LEN {
        return Err(CommandError::PathTooLong);
    }
    if let Some(literal) = text.strip_prefix('[') {
        let body = literal.strip_suffix(']').ok_or(CommandError::Syntax)?;
        let valid = if let Some(v6) = body
            .get(..5)
            .filter(|p| p.eq_ignore_ascii_case("IPv6:"))
            .map(|_| &body[5..])
        {
            v6.parse::<std::net::Ipv6Addr>().is_ok()
        } else {
            body.parse::<std::net::Ipv4Addr>().is_ok()
        };
        if !valid {
            return Err(CommandError::Syntax);
        }
        return Ok(text.to_ascii_lowercase());
    }
    // A final dot is not part of a domain in a path.
    let labels_ok = text.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || !c.is_ascii())
    });
    if !labels_ok {
        return Err(CommandError::Syntax);
    }
    Ok(text.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mailbox(local: &str, domain: &str) -> Mailbox {
        Mailbox {
            local: local.to_owned(),
            domain: domain.to_owned(),
        }
    }

    #[test]
    fn greetings_keep_the_clients_name_in_lower_case() {
        assert_eq!(
            parse(b"EHLO Mail.Example.org"),
            Ok(Command::Ehlo("mail.example.org".into()))
        );
        assert_eq!(
            parse(b"helo [192.0.2.1]"),
            Ok(Command::Helo("[192.0.2.1]".into()))
        );
        assert_eq!(parse(b"EHLO"), Err(CommandError::Syntax));
        assert_eq!(parse(b"EHLO two names"), Err(CommandError::Syntax));
    }

    #[test]
    fn mail_from_reads_the_sender_and_its_parameters() {
        assert_eq!(
            parse(b"MAIL FROM:<Grace@Example.ORG> SIZE=1234 BODY=8BITMIME SMTPUTF8"),
            Ok(Command::Mail {
                from: Some(mailbox("Grace", "example.org")),
                parameters: MailParameters {
                    size: Some(1234),
                    eight_bit: true,
                    utf8: true
                },
            })
        );
        assert_eq!(
            parse(b"mail from: <>"),
            Ok(Command::Mail {
                from: None,
                parameters: MailParameters::default()
            })
        );
    }

    #[test]
    fn mail_from_refuses_what_is_not_offered_or_not_well_formed() {
        assert_eq!(
            parse(b"MAIL FROM:<a@b.example> RET=FULL"),
            Err(CommandError::Parameter)
        );
        assert_eq!(
            parse(b"MAIL FROM:<a@b.example> SIZE=big"),
            Err(CommandError::Syntax)
        );
        assert_eq!(parse(b"MAIL FROM:a@b.example"), Err(CommandError::Syntax));
        assert_eq!(parse(b"MAIL TO:<a@b.example>"), Err(CommandError::Syntax));
        assert_eq!(
            parse(b"MAIL FROM:<a@b.example>x"),
            Err(CommandError::Syntax)
        );
        assert_eq!(
            parse(b"MAIL FROM:<a..b@b.example>"),
            Err(CommandError::Syntax)
        );
        assert_eq!(
            parse(b"MAIL FROM:<a@-b.example>"),
            Err(CommandError::Syntax)
        );
    }

    #[test]
    fn rcpt_reads_one_recipient_and_ignores_a_source_route() {
        assert_eq!(
            parse(b"RCPT TO:<help@Acme.example>"),
            Ok(Command::Rcpt(mailbox("help", "acme.example")))
        );
        assert_eq!(
            parse(b"RCPT TO:<@relay.example,@other.example:help@acme.example>"),
            Ok(Command::Rcpt(mailbox("help", "acme.example")))
        );
        assert_eq!(
            parse(b"RCPT TO:<Postmaster>"),
            Ok(Command::Rcpt(mailbox("postmaster", "")))
        );
        assert_eq!(
            parse(b"RCPT TO:<help@acme.example> NOTIFY=NEVER"),
            Err(CommandError::Parameter)
        );
    }

    #[test]
    fn quoted_local_parts_are_read_with_their_escapes_undone() {
        assert_eq!(
            parse(br#"MAIL FROM:<"odd \"one\" @ here"@example.org>"#),
            Ok(Command::Mail {
                from: Some(mailbox(r#""odd "one" @ here""#, "example.org")),
                parameters: MailParameters::default()
            })
        );
        assert_eq!(
            parse(br#"MAIL FROM:<"unclosed@example.org>"#),
            Err(CommandError::Syntax)
        );
    }

    #[test]
    fn address_literals_must_be_addresses() {
        assert!(parse(b"MAIL FROM:<a@[192.0.2.1]>").is_ok());
        assert!(parse(b"MAIL FROM:<a@[IPv6:2001:db8::1]>").is_ok());
        assert_eq!(
            parse(b"MAIL FROM:<a@[999.0.0.1]>"),
            Err(CommandError::Syntax)
        );
    }

    #[test]
    fn international_addresses_are_read_as_utf8() {
        assert_eq!(
            parse("RCPT TO:<jöran@exämple.org>".as_bytes()),
            Ok(Command::Rcpt(mailbox("jöran", "exämple.org")))
        );
        assert_eq!(
            parse(b"RCPT TO:<\xff@example.org>"),
            Err(CommandError::Syntax)
        );
    }

    #[test]
    fn lengths_are_limited() {
        let local = "a".repeat(65);
        let line = format!("RCPT TO:<{local}@example.org>");
        assert_eq!(parse(line.as_bytes()), Err(CommandError::PathTooLong));
        let path = format!("RCPT TO:<a@{}.example>", "b.".repeat(130));
        assert_eq!(parse(path.as_bytes()), Err(CommandError::PathTooLong));
        assert_eq!(
            parse(&vec![b'N'; MAX_COMMAND_LEN + 1]),
            Err(CommandError::TooLong)
        );
    }

    #[test]
    fn simple_verbs_take_no_argument_except_noop_help_and_vrfy() {
        assert_eq!(parse(b"data"), Ok(Command::Data));
        assert_eq!(parse(b"DATA now"), Err(CommandError::Syntax));
        assert_eq!(parse(b"STARTTLS"), Ok(Command::StartTls));
        assert_eq!(parse(b"NOOP anything"), Ok(Command::Noop));
        assert_eq!(parse(b"VRFY ada"), Ok(Command::Vrfy));
        assert_eq!(parse(b"VRFY"), Err(CommandError::Syntax));
        assert_eq!(parse(b"EXPN staff"), Err(CommandError::Unknown));
        assert_eq!(parse(b""), Err(CommandError::Unknown));
        assert_eq!(parse(b"GET / HTTP/1.1"), Err(CommandError::Unknown));
    }

    proptest::proptest! {
        #[test]
        fn no_line_makes_the_parser_panic(line in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..300)) {
            let _ = parse(&line);
        }

        #[test]
        fn a_well_formed_recipient_reads_back(local in "[a-z0-9][a-z0-9.+_-]{0,20}[a-z0-9]", domain in "[a-z][a-z0-9-]{0,10}[a-z0-9](\\.[a-z]{2,6}){1,3}") {
            let line = format!("RCPT TO:<{local}@{domain}>");
            if !local.contains("..") {
                proptest::prop_assert_eq!(parse(line.as_bytes()), Ok(Command::Rcpt(mailbox(&local, &domain))));
            }
        }
    }
}
