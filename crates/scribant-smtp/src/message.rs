//! A message read into what a mail item needs (spec 6.8, decision 0098), with `mail-parser`.
//!
//! The parser never fails on damaged input; what cannot be read is left out, and a message with
//! no sender to name cannot be delivered as a contact's mail. Every text is cut to the item's
//! limits here, so that what reaches the store fits.

use mail_parser::{MessageParser, MessagePart};

use crate::sanitise::{Sanitised, sanitise};

/// The longest subject kept, in characters: the item's limit.
pub const MAX_SUBJECT: usize = 500;

/// The most attachments an item holds; the rest stay in the original.
pub const MAX_ATTACHMENTS: usize = 20;

/// The most addresses kept from `To` or `Cc`: the item's limit.
pub const MAX_ADDRESSES: usize = 500;

/// The most addresses kept from `Reply-To`: a reply goes to few.
pub const MAX_REPLY_TO: usize = 5;

/// The longest display name kept, in characters.
const MAX_NAME: usize = 200;

/// The longest `Message-ID` kept, and the most `References` read.
const MAX_ID: usize = 998;
const MAX_REFERENCES: usize = 100;

/// Someone named in the message's headers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    /// Their display name, if they have one.
    pub name: Option<String>,
    /// Their address, as written.
    pub address: String,
}

/// One attachment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    /// Its file name, or a name made from its type.
    pub name: String,
    /// Its media type, in lower case.
    pub content_type: String,
    /// Its decoded content.
    pub content: Vec<u8>,
    /// Its Content-ID, without angle brackets, if the HTML may name it.
    pub content_id: Option<String>,
}

/// A message, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Incoming {
    /// The first `From`, if there is one.
    pub from: Option<Named>,
    /// How many addresses `From` held.
    pub from_count: usize,
    /// `To`.
    pub to: Vec<Named>,
    /// `Cc`.
    pub cc: Vec<Named>,
    /// `Reply-To`: where the sender asks for answers to go, at most [`MAX_REPLY_TO`].
    pub reply_to: Vec<Named>,
    /// The subject, trimmed and cut to [`MAX_SUBJECT`]; empty if there was none.
    pub subject: String,
    /// When the sender says it was written, in seconds since 1970.
    pub date: Option<i64>,
    /// Its `Message-ID`, without angle brackets.
    pub message_id: Option<String>,
    /// The ids it answers, `In-Reply-To` first and then `References` from the newest.
    pub answers: Vec<String>,
    /// Its text: the text part, or the HTML's text when there is none.
    pub text: String,
    /// Whether it had a text part of its own.
    pub has_text_part: bool,
    /// Its HTML, sanitised, if it had any.
    pub html: Option<Sanitised>,
    /// Its attachments, at most [`MAX_ATTACHMENTS`].
    pub attachments: Vec<Attachment>,
    /// How many attachments it had in all.
    pub attachment_count: usize,
    /// Whether it says it was sent by itself, not by a person (decision 0099): an
    /// `Auto-Submitted` other than `no` (RFC 3834), a `Precedence` of `bulk`, `list` or `junk`,
    /// or a `List-Id` (RFC 2919). Out-of-office never answers it.
    pub automatic: bool,
}

/// Whether `message`'s headers say it was sent by itself.
fn is_automatic(message: &mail_parser::Message<'_>) -> bool {
    let headers = message.headers();
    let word = |name: &str| {
        headers.value(name).and_then(|v| v.as_text()).map(|t| {
            t.split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
        })
    };
    let auto = word("Auto-Submitted").is_some_and(|w| !w.is_empty() && w != "no");
    let bulk = word("Precedence").is_some_and(|w| matches!(w.as_str(), "bulk" | "list" | "junk"));
    auto || bulk || headers.get("List-Id").is_some()
}

fn cut(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

fn named(list: Option<mail_parser::AddressList<'_>>) -> Vec<Named> {
    let Some(list) = list else {
        return Vec::new();
    };
    list.mailboxes()
        .filter_map(|m| {
            let address = m.address()?.trim();
            if address.is_empty() {
                return None;
            }
            Some(Named {
                name: m
                    .name()
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                    .map(|n| cut(n, MAX_NAME)),
                address: address.to_owned(),
            })
        })
        .take(MAX_ADDRESSES)
        .collect()
}

fn id(text: &str) -> Option<String> {
    let id = text
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .trim();
    (!id.is_empty() && id.len() <= MAX_ID && !id.contains(char::is_whitespace))
        .then(|| id.to_owned())
}

/// A name for an attachment that has none, from its type.
fn name_for(part: &MessagePart<'_>, content_type: &str, n: usize) -> String {
    if let Some(name) = part
        .attachment_name()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        // A name is only a name: no folders.
        let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
        if !base.is_empty() && base != "." && base != ".." {
            return cut(base, 255);
        }
    }
    let extension = match content_type {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "application/pdf" => "pdf",
        "text/plain" => "txt",
        "text/calendar" => "ics",
        "message/rfc822" => "eml",
        _ => "bin",
    };
    format!("attachment-{}.{extension}", n + 1)
}

/// Reads `raw`. `None` only if nothing in it is a message at all.
#[must_use]
pub fn read(raw: &[u8]) -> Option<Incoming> {
    let message = MessageParser::new().parse(raw)?;
    let from_list = named(message.from());
    let from = from_list.first().cloned();
    let subject = cut(message.subject().unwrap_or_default().trim(), MAX_SUBJECT);
    let message_id = message.message_id().and_then(id);
    let mut answers: Vec<String> = Vec::new();
    for list in [message.in_reply_to(), message.references()] {
        let Some(list) = list else { continue };
        // References run from the oldest; the newest is likeliest to be known.
        for text in list.iter().rev().take(MAX_REFERENCES) {
            if let Some(id) = id(text)
                && !answers.contains(&id)
            {
                answers.push(id);
            }
        }
    }

    let mut attachments = Vec::new();
    let mut attachment_count = 0;
    for part in message.attachments() {
        attachment_count += 1;
        if attachments.len() >= MAX_ATTACHMENTS {
            continue;
        }
        let content_type = part
            .content_type()
            .map_or_else(
                || "application/octet-stream".to_owned(),
                |t| match t.subtype() {
                    Some(sub) => format!("{}/{}", t.ctype(), sub),
                    None => t.ctype().to_owned(),
                },
            )
            .to_ascii_lowercase();
        let n = attachments.len();
        attachments.push(Attachment {
            name: name_for(&part, &content_type, n),
            content: part.decoded().into_owned(),
            content_id: part.content_id().and_then(id),
            content_type,
        });
    }

    // The HTML body falls back to the text part, as JMAP's does (RFC 8621 4.1.4); only a part
    // that is HTML is the message's HTML.
    let html_part = message
        .html_body()
        .find(|p| p.is_content_type("text", "html"))
        .and_then(|p| p.text());
    let html = html_part.map(|html| {
        let inline: Vec<(String, usize)> = attachments
            .iter()
            .enumerate()
            .filter_map(|(i, a)| Some((a.content_id.clone()?, i)))
            .collect();
        sanitise(&html, &inline)
    });
    // A part with no Content-Type is plain text (RFC 2045 5.2), so "plain" means text that is
    // not HTML.
    let is_plain = |p: &MessagePart<'_>| p.is_text() && !p.is_content_type("text", "html");
    let has_text_part = message.text_body().any(|p| is_plain(&p));
    let text = if has_text_part {
        message
            .text_body()
            .filter(is_plain)
            .filter_map(|p| p.text())
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        message
            .html_body()
            .filter(|p| p.is_content_type("text", "html"))
            .filter_map(|p| p.text())
            .map(|html| mail_parser::html_to_text(&html))
            .collect::<Vec<_>>()
            .join("\n")
    };

    Some(Incoming {
        from,
        from_count: from_list.len(),
        to: named(message.to()),
        cc: named(message.cc()),
        reply_to: named(message.reply_to())
            .into_iter()
            .take(MAX_REPLY_TO)
            .collect(),
        subject,
        date: message.date().map(|d| d.to_timestamp()),
        message_id,
        answers,
        text: text.replace("\r\n", "\n"),
        has_text_part,
        html,
        attachments,
        attachment_count,
        automatic: is_automatic(&message),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_that_says_it_was_sent_by_itself_is_automatic() {
        let with = |header: &str| {
            let raw = format!("From: a@b.example\r\n{header}Subject: Away\r\n\r\nHi\r\n");
            read(raw.as_bytes()).unwrap().automatic
        };
        assert!(!with(""));
        assert!(!with("Auto-Submitted: no\r\n"));
        assert!(with("Auto-Submitted: auto-replied\r\n"));
        assert!(with(
            "Auto-Submitted: Auto-Generated; owner-email=\"x@y.example\"\r\n"
        ));
        assert!(with("Precedence: bulk\r\n"));
        assert!(with("Precedence: Junk\r\n"));
        assert!(!with("Precedence: first-class\r\n"));
        assert!(with("List-Id: Team <team.lists.example>\r\n"));
    }

    #[test]
    fn a_plain_message_is_read_whole() {
        let raw = b"From: \"Grace H.\" <grace@outside.example>\r\n\
            To: help@acme.example, Ada <ada@acme.example>\r\n\
            Cc: ben@elsewhere.example\r\n\
            Reply-To: \"Grace at home\" <grace@home.example>\r\n\
            Subject: =?utf-8?q?Caf=C3=A9?= order\r\n\
            Date: Fri, 20 Nov 2026 10:00:00 +0000\r\n\
            Message-ID: <abc@outside.example>\r\n\
            In-Reply-To: <x1@acme.example>\r\n\
            References: <x0@acme.example> <x1@acme.example>\r\n\
            \r\n\
            Hello there.\r\nSecond line.\r\n";
        let m = read(raw).unwrap();
        assert_eq!(
            m.from,
            Some(Named {
                name: Some("Grace H.".into()),
                address: "grace@outside.example".into()
            })
        );
        assert_eq!(m.to.len(), 2);
        assert_eq!(m.to[1].name.as_deref(), Some("Ada"));
        assert_eq!(m.cc[0].address, "ben@elsewhere.example");
        assert_eq!(
            m.reply_to,
            [Named {
                name: Some("Grace at home".into()),
                address: "grace@home.example".into()
            }]
        );
        assert_eq!(m.subject, "Café order");
        assert_eq!(m.date, Some(1_795_168_800));
        assert_eq!(m.message_id.as_deref(), Some("abc@outside.example"));
        assert_eq!(m.answers, ["x1@acme.example", "x0@acme.example"]);
        assert_eq!(m.text, "Hello there.\nSecond line.\n");
        assert!(m.has_text_part);
        assert!(m.html.is_none());
    }

    #[test]
    fn html_only_mail_is_sanitised_and_its_text_kept() {
        let raw = b"From: a@outside.example\r\n\
            Subject: Hi\r\n\
            MIME-Version: 1.0\r\n\
            Content-Type: multipart/related; boundary=b\r\n\
            \r\n\
            --b\r\n\
            Content-Type: text/html\r\n\
            \r\n\
            <p onclick=x()>Hello <b>you</b><img src=cid:logo><img src=https://t.example/p.gif></p><script>x()</script>\r\n\
            --b\r\n\
            Content-Type: image/png\r\n\
            Content-ID: <logo>\r\n\
            Content-Transfer-Encoding: base64\r\n\
            \r\n\
            iVBORw0KGgo=\r\n\
            --b--\r\n";
        let m = read(raw).unwrap();
        let html = m.html.unwrap();
        assert_eq!(
            html.html,
            r#"<p>Hello <b>you</b><img src="coldline-attachment:0"><img src="coldline-remote:https://t.example/p.gif"></p>"#
        );
        assert_eq!(html.remote_images, ["https://t.example/p.gif"]);
        assert!(!m.has_text_part);
        assert!(m.text.contains("Hello you"), "{:?}", m.text);
        assert_eq!(m.attachments[0].content_type, "image/png");
        assert_eq!(m.attachments[0].content_id.as_deref(), Some("logo"));
        assert_eq!(m.attachments[0].content, b"\x89PNG\r\n\x1a\n");
        assert_eq!(m.attachments[0].name, "attachment-1.png");
    }

    #[test]
    fn attachment_names_are_names_alone() {
        let raw = b"From: a@outside.example\r\n\
            Content-Type: multipart/mixed; boundary=b\r\n\
            \r\n\
            --b\r\n\
            Content-Type: text/plain\r\n\
            \r\n\
            see attached\r\n\
            --b\r\n\
            Content-Type: application/pdf; name=\"../../etc/passwd\"\r\n\
            Content-Disposition: attachment; filename=\"../../etc/passwd\"\r\n\
            \r\n\
            %PDF\r\n\
            --b--\r\n";
        let m = read(raw).unwrap();
        assert_eq!(m.attachments[0].name, "passwd");
        assert_eq!(m.text.trim(), "see attached");
    }

    #[test]
    fn text_without_headers_is_not_a_message_and_headers_without_from_have_no_sender() {
        assert!(read(b"just some text\r\n").is_none());
        let m = read(b"Subject: x\r\n\r\nbody\r\n").unwrap();
        assert!(m.from.is_none());
        assert_eq!(m.from_count, 0);
    }

    #[test]
    fn long_subjects_are_cut_to_the_items_limit() {
        let raw = format!(
            "From: a@outside.example\r\nSubject: {}\r\n\r\nx\r\n",
            "é".repeat(800)
        );
        assert_eq!(
            read(raw.as_bytes()).unwrap().subject.chars().count(),
            MAX_SUBJECT
        );
    }

    proptest::proptest! {
        #[test]
        fn any_bytes_are_read_or_refused_without_panicking(raw in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..2000)) {
            if let Some(m) = read(&raw) {
                proptest::prop_assert!(m.subject.chars().count() <= MAX_SUBJECT);
                proptest::prop_assert!(m.attachments.len() <= MAX_ATTACHMENTS);
            }
        }
    }
}
