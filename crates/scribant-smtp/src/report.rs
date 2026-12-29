//! Delivery status reports: bounces (RFC 3464, 6533; decision 0099).
//!
//! A report is `multipart/report; report-type=delivery-status`. Its `message/delivery-status`
//! part (or `message/global-delivery-status`) holds a block of fields about the message, then
//! a block for each recipient: `Final-Recipient`, `Action`, `Status` and perhaps
//! `Diagnostic-Code`. A third part returns the message, or its headers, which gives its
//! `Message-ID`.
//!
//! Reports come from anyone's server, so [`statuses`] is fuzzed, and reads at most
//! [`MAX_RECIPIENTS`] recipients, keeping [`MAX_DIAGNOSTIC`] characters of each diagnostic.

use mail_parser::{MessageParser, PartKind};

/// The most recipients read from one report.
pub const MAX_RECIPIENTS: usize = 100;

/// The most characters of a diagnostic kept.
pub const MAX_DIAGNOSTIC: usize = 1000;

/// The most of the status part read, in octets.
const MAX_STATUS_PART: usize = 256 * 1024;

/// What happened to a recipient (RFC 3464 2.3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Not delivered, for good.
    Failed,
    /// Not delivered yet; still being tried.
    Delayed,
    /// Delivered.
    Delivered,
    /// Passed on to a system that does not report.
    Relayed,
    /// Delivered, and passed on to other addresses.
    Expanded,
}

impl Action {
    fn read(text: &str) -> Option<Self> {
        Some(match text.trim().to_ascii_lowercase().as_str() {
            "failed" => Self::Failed,
            "delayed" => Self::Delayed,
            "delivered" => Self::Delivered,
            "relayed" => Self::Relayed,
            "expanded" => Self::Expanded,
            _ => return None,
        })
    }
}

/// One recipient's status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipient {
    /// The address, in lower case.
    pub address: String,
    /// What happened.
    pub action: Action,
    /// The status code, such as `5.1.1`.
    pub status: String,
    /// The server's own words, if given, cut to [`MAX_DIAGNOSTIC`] characters.
    pub diagnostic: Option<String>,
}

impl Recipient {
    /// Whether it failed for good: a failure with a `5.x.x` status.
    #[must_use]
    pub fn is_hard(&self) -> bool {
        self.action == Action::Failed && self.status.starts_with('5')
    }
}

/// A report, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Each recipient it reports on.
    pub recipients: Vec<Recipient>,
    /// The `Message-ID` of the message it returns, without angle brackets.
    pub message_id: Option<String>,
}

/// Reads `raw` as a delivery status report, or `None` if it is not one.
#[must_use]
pub fn read(raw: &[u8]) -> Option<Report> {
    let message = MessageParser::new().parse(raw)?;
    let ctype = message.content_type()?;
    let is_report = ctype.ctype().eq_ignore_ascii_case("multipart")
        && ctype
            .subtype()
            .is_some_and(|s| s.eq_ignore_ascii_case("report"))
        && ctype
            .attribute("report-type")
            .is_some_and(|t| t.eq_ignore_ascii_case("delivery-status"));
    if !is_report {
        return None;
    }
    let mut recipients = None;
    let mut message_id = None;
    for part in message.parts() {
        let Some(ptype) = part.content_type() else {
            continue;
        };
        let main = ptype.ctype().to_ascii_lowercase();
        let sub = ptype.subtype().unwrap_or_default().to_ascii_lowercase();
        match (main.as_str(), sub.as_str()) {
            ("message", "delivery-status" | "global-delivery-status") if recipients.is_none() => {
                let decoded = part.decoded();
                let cut = &decoded[..decoded.len().min(MAX_STATUS_PART)];
                recipients = Some(statuses(&String::from_utf8_lossy(cut)));
            }
            ("message", "rfc822" | "global") if message_id.is_none() => {
                if let PartKind::Message(returned) = part.kind() {
                    message_id = returned.message_id().map(bare_id);
                }
            }
            ("text", "rfc822-headers") | ("message", "global-headers") if message_id.is_none() => {
                let mut headers = part.decoded().into_owned();
                headers.extend_from_slice(b"\r\n\r\n");
                message_id = MessageParser::new()
                    .parse(&headers)
                    .and_then(|m| m.message_id().map(bare_id));
            }
            _ => {}
        }
    }
    let recipients = recipients?;
    (!recipients.is_empty()).then_some(Report {
        recipients,
        message_id,
    })
}

fn bare_id(id: &str) -> String {
    id.trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .to_owned()
}

/// The recipients of a `message/delivery-status` body: the blocks after the first, each with
/// a `Final-Recipient`, an `Action` and a `Status` that reads; others are passed over.
#[must_use]
pub fn statuses(body: &str) -> Vec<Recipient> {
    let mut out = Vec::new();
    for block in blocks(body).into_iter().skip(1) {
        if out.len() == MAX_RECIPIENTS {
            break;
        }
        if let Some(recipient) = recipient(&block) {
            out.push(recipient);
        }
    }
    out
}

/// The blocks of fields, apart by blank lines, each field unfolded.
fn blocks(body: &str) -> Vec<Vec<(String, String)>> {
    let mut blocks = Vec::new();
    let mut block: Vec<(String, String)> = Vec::new();
    for line in body.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.trim().is_empty() {
            if !block.is_empty() {
                blocks.push(std::mem::take(&mut block));
            }
            continue;
        }
        if line.starts_with([' ', '\t']) {
            if let Some((_, value)) = block.last_mut() {
                value.push(' ');
                value.push_str(line.trim());
            }
            continue;
        }
        if let Some((name, value)) = line.split_once(':') {
            block.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
        }
        if blocks.len() > MAX_RECIPIENTS + 1 {
            break;
        }
    }
    if !block.is_empty() {
        blocks.push(block);
    }
    blocks
}

fn field<'a>(block: &'a [(String, String)], name: &str) -> Option<&'a str> {
    block
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.as_str())
}

fn recipient(block: &[(String, String)]) -> Option<Recipient> {
    let address = field(block, "final-recipient").or_else(|| field(block, "original-recipient"))?;
    // `rfc822; someone@example.com`, or `utf-8; …` for RFC 6533.
    let (kind, address) = address.split_once(';')?;
    if !matches!(
        kind.trim().to_ascii_lowercase().as_str(),
        "rfc822" | "utf-8"
    ) {
        return None;
    }
    let address = address.trim().trim_start_matches('<').trim_end_matches('>');
    if address.is_empty() || address.len() > 254 || !address.contains('@') {
        return None;
    }
    let action = Action::read(field(block, "action")?)?;
    let status = field(block, "status")?.split_whitespace().next()?;
    if !is_status(status) {
        return None;
    }
    let diagnostic = field(block, "diagnostic-code").map(|d| {
        let text = d.split_once(';').map_or(d, |(_, t)| t).trim();
        text.chars()
            .filter(|c| !c.is_control())
            .take(MAX_DIAGNOSTIC)
            .collect()
    });
    Some(Recipient {
        address: address.to_lowercase(),
        action,
        status: status.to_owned(),
        diagnostic,
    })
}

/// Whether `text` is a status code: `2`, `4` or `5`, then two numbers of one to three digits.
fn is_status(text: &str) -> bool {
    let mut parts = text.split('.');
    let (Some(class), Some(subject), Some(detail), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    matches!(class, "2" | "4" | "5")
        && [subject, detail]
            .iter()
            .all(|p| (1..=3).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    const REPORT: &str = "From: Mail Delivery System <MAILER-DAEMON@mx.outside.example>\r\n\
To: bounce+0192e4a0-0000-7000-8000-00000000000a@acme.example\r\n\
Subject: Undelivered Mail Returned to Sender\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/report; report-type=delivery-status; boundary=\"b\"\r\n\
\r\n\
--b\r\n\
Content-Type: text/plain\r\n\
\r\n\
I'm sorry to have to inform you that your message could not be delivered.\r\n\
--b\r\n\
Content-Type: message/delivery-status\r\n\
\r\n\
Reporting-MTA: dns; mx.outside.example\r\n\
Arrival-Date: Fri, 20 Nov 2026 10:00:00 +0000\r\n\
\r\n\
Final-Recipient: rfc822; Gone@Outside.example\r\n\
Original-Recipient: rfc822;gone@outside.example\r\n\
Action: failed\r\n\
Status: 5.1.1\r\n\
Diagnostic-Code: smtp; 550 5.1.1 <gone@outside.example>: Recipient address\r\n\
\x20rejected: User unknown\r\n\
\r\n\
Final-Recipient: rfc822; slow@outside.example\r\n\
Action: delayed\r\n\
Status: 4.4.1\r\n\
--b\r\n\
Content-Type: text/rfc822-headers\r\n\
\r\n\
From: Ben <ben@acme.example>\r\n\
Message-ID: <0192e4a0-0000-7000-8000-00000000000a@acme.example>\r\n\
Subject: Your order\r\n\
--b--\r\n";

    #[test]
    fn a_report_gives_each_recipient_and_the_message_it_returns() {
        let report = read(REPORT.as_bytes()).unwrap();
        assert_eq!(
            report.message_id.as_deref(),
            Some("0192e4a0-0000-7000-8000-00000000000a@acme.example")
        );
        assert_eq!(
            report.recipients,
            [
                Recipient {
                    address: "gone@outside.example".into(),
                    action: Action::Failed,
                    status: "5.1.1".into(),
                    diagnostic: Some(
                        "550 5.1.1 <gone@outside.example>: Recipient address rejected: User unknown"
                            .into()
                    ),
                },
                Recipient {
                    address: "slow@outside.example".into(),
                    action: Action::Delayed,
                    status: "4.4.1".into(),
                    diagnostic: None,
                }
            ]
        );
        assert!(report.recipients[0].is_hard());
        assert!(!report.recipients[1].is_hard());
    }

    #[test]
    fn a_returned_message_gives_its_id() {
        let raw = REPORT.replace(
            "Content-Type: text/rfc822-headers\r\n\r\n",
            "Content-Type: message/rfc822\r\n\r\n",
        );
        let raw = raw.replace(
            "Subject: Your order\r\n--b--",
            "Subject: Your order\r\n\r\nHello\r\n--b--",
        );
        assert_eq!(
            read(raw.as_bytes()).unwrap().message_id.as_deref(),
            Some("0192e4a0-0000-7000-8000-00000000000a@acme.example")
        );
    }

    #[test]
    fn what_is_not_a_report_is_not_read_as_one() {
        assert!(
            read(b"From: a@b.example\r\nSubject: hi\r\n\r\nFinal-Recipient: rfc822; x@y\r\n")
                .is_none()
        );
        let other = REPORT.replace("report-type=delivery-status", "report-type=feedback-report");
        assert!(read(other.as_bytes()).is_none());
    }

    #[test]
    fn recipients_without_a_readable_status_are_passed_over() {
        let body = "Reporting-MTA: dns; x\n\n\
            Final-Recipient: rfc822; a@x.example\nAction: failed\nStatus: 5.1\n\n\
            Final-Recipient: x400; a@x.example\nAction: failed\nStatus: 5.1.1\n\n\
            Final-Recipient: rfc822; nobody\nAction: failed\nStatus: 5.1.1\n\n\
            Final-Recipient: rfc822; b@x.example\nAction: exploded\nStatus: 5.1.1\n\n\
            Final-Recipient: rfc822; c@x.example\nAction: Failed\nStatus: 5.7.26 (DMARC)\n";
        let read = statuses(body);
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].address, "c@x.example");
        assert_eq!(read[0].status, "5.7.26");
    }

    #[test]
    fn a_report_is_read_within_its_limits() {
        use std::fmt::Write as _;
        let mut body = String::from("Reporting-MTA: dns; x\n\n");
        for n in 0..(MAX_RECIPIENTS + 20) {
            write!(
                body,
                "Final-Recipient: rfc822; r{n}@x.example\nAction: failed\nStatus: 5.1.1\nDiagnostic-Code: smtp; {}\n\n",
                "x".repeat(MAX_DIAGNOSTIC * 2)
            )
            .unwrap();
        }
        let read = statuses(&body);
        assert_eq!(read.len(), MAX_RECIPIENTS);
        assert!(
            read.iter()
                .all(|r| r.diagnostic.as_ref().unwrap().chars().count() == MAX_DIAGNOSTIC)
        );
    }
}
