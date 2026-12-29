//! Mail going out, as it leaves (decision 0099): a mail item made into a message, and signed.
//!
//! The body is the item's rich text twice, as HTML and as plain text, in
//! `multipart/alternative`. A mention becomes its label; a link to a Scribant object becomes its
//! text, since it means nothing outside; an image becomes an inline part named by `cid:`.
//! Headers never carry a CR or LF from what someone wrote.

use mail_builder::MessageBuilder;
use mail_builder::headers::address::Address;
use mail_builder::headers::raw::Raw;
use serde_json::Value;

/// The largest message sent, attachments included, in octets: what most providers take.
pub const MAX_OUTGOING: usize = 25 * 1024 * 1024;

/// A name and address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    /// The display name, if it has one.
    pub name: Option<String>,
    /// The address.
    pub address: String,
}

/// A file sent with the message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// Its name.
    pub name: String,
    /// Its media type.
    pub media_type: String,
    /// Its content.
    pub content: Vec<u8>,
}

/// Why mail is sent by itself, for `Auto-Submitted` (RFC 3834).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Auto {
    /// An answer to mail: out-of-office.
    Replied,
    /// Made by Scribant: forwarding.
    Generated,
}

/// A message to compose.
#[derive(Debug, Clone)]
pub struct Message {
    /// Who it is from.
    pub from: Named,
    /// `To`.
    pub to: Vec<Named>,
    /// `Cc`.
    pub cc: Vec<Named>,
    /// `Reply-To`: where answers go, when that is not who it is from.
    pub reply_to: Vec<Named>,
    /// The subject.
    pub subject: String,
    /// The body, a valid rich-text document, or `None` for an empty one.
    pub body: Option<Value>,
    /// When it was sent, in seconds since 1970.
    pub date: i64,
    /// Its `Message-ID`, without angle brackets.
    pub message_id: String,
    /// The `Message-ID` it answers.
    pub in_reply_to: Option<String>,
    /// The conversation's ids, oldest first, ending with `in_reply_to`.
    pub references: Vec<String>,
    /// Whether it was sent by itself.
    pub auto: Option<Auto>,
    /// Its attachments.
    pub attachments: Vec<Part>,
    /// The images its body shows, by the file id an `image` node names.
    pub images: Vec<(String, Part)>,
}

/// A header value as written: control characters, CR and LF among them, become spaces.
fn header_text(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

fn address(named: &Named) -> Address<'static> {
    Address::new_address(
        named.name.as_deref().map(header_text),
        header_text(&named.address),
    )
}

/// The content id an image of `file` is named by.
fn content_id(file: &str) -> String {
    format!("{file}@scribant")
}

/// Composes `message`.
///
/// # Errors
/// If writing fails, which writing to memory does not.
pub fn compose(message: &Message) -> std::io::Result<Vec<u8>> {
    let images: Vec<&str> = message.images.iter().map(|(f, _)| f.as_str()).collect();
    let cid = |file: &str| images.contains(&file).then(|| content_id(file));
    let (html, text) = message.body.as_ref().map_or_else(
        || (String::new(), String::new()),
        |body| (html(body, &cid), text(body)),
    );
    let mut builder = MessageBuilder::new()
        .from(address(&message.from))
        .subject(header_text(&message.subject))
        .date(message.date)
        .message_id(header_text(&message.message_id))
        .text_body(text)
        .html_body(html_document(&html));
    if !message.to.is_empty() {
        builder = builder.to(message.to.iter().map(address).collect::<Vec<_>>());
    }
    if !message.cc.is_empty() {
        builder = builder.cc(message.cc.iter().map(address).collect::<Vec<_>>());
    }
    if !message.reply_to.is_empty() {
        builder = builder.reply_to(message.reply_to.iter().map(address).collect::<Vec<_>>());
    }
    if let Some(answers) = &message.in_reply_to {
        builder = builder.in_reply_to(header_text(answers));
    }
    if !message.references.is_empty() {
        builder = builder.references(
            message
                .references
                .iter()
                .map(|r| header_text(r))
                .collect::<Vec<_>>(),
        );
    }
    if let Some(auto) = message.auto {
        let value = match auto {
            Auto::Replied => "auto-replied",
            Auto::Generated => "auto-generated",
        };
        builder = builder.header("Auto-Submitted", Raw::new(value));
    }
    for (file, part) in &message.images {
        builder = builder.inline(
            header_text(&part.media_type),
            content_id(file),
            part.content.clone(),
        );
    }
    for part in &message.attachments {
        builder = builder.attachment(
            header_text(&part.media_type),
            header_text(&part.name),
            part.content.clone(),
        );
    }
    builder.write_to_vec()
}

/// Why a message could not be signed.
#[derive(Debug, thiserror::Error)]
#[error("the message could not be signed: {0}")]
pub struct SignError(String);

/// Signs `message` for `domain` with the RSA key in `pkcs8` (decision 0096): `rsa-sha256`,
/// relaxed canonicalisation, over the headers a reader sees. Returns the message with its
/// `DKIM-Signature` first.
///
/// # Errors
/// If the key cannot be read or used.
pub fn sign(
    message: &[u8],
    domain: &str,
    selector: &str,
    pkcs8: &[u8],
) -> Result<Vec<u8>, SignError> {
    use mail_auth::dkim::{Canonicalization, DkimSigner};
    use mail_auth::headers::HeaderWriter as _;
    let key = mail_auth::crypto::RsaKey::<mail_auth::crypto::Sha256>::from_key_der(
        rustls::pki_types::PrivateKeyDer::Pkcs8(pkcs8.to_vec().into()),
    )
    .map_err(|e| SignError(e.to_string()))?;
    let signature = DkimSigner::from_key(key)
        .domain(domain)
        .selector(selector)
        .headers([
            "From",
            "To",
            "Cc",
            "Reply-To",
            "Subject",
            "Date",
            "Message-ID",
            "In-Reply-To",
            "References",
            "MIME-Version",
            "Content-Type",
        ])
        .header_canonicalization(Canonicalization::Relaxed)
        .body_canonicalization(Canonicalization::Relaxed)
        .sign(message)
        .map_err(|e| SignError(e.to_string()))?;
    let mut signed = signature.to_header().into_bytes();
    signed.extend_from_slice(message);
    Ok(signed)
}

fn html_document(body: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"></head><body>\n{body}</body></html>\n"
    )
}

fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
}

fn children(node: &Value) -> &[Value] {
    node.get("content")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn attr<'a>(node: &'a Value, name: &str) -> Option<&'a Value> {
    node.get("attrs").and_then(|a| a.get(name))
}

fn attr_str<'a>(node: &'a Value, name: &str) -> Option<&'a str> {
    attr(node, name).and_then(Value::as_str)
}

fn attr_u64(node: &Value, name: &str) -> Option<u64> {
    attr(node, name).and_then(Value::as_u64)
}

/// A link's address, if it goes somewhere outside: `http`, `https` or `mailto`.
fn outside_href(href: &str) -> Option<&str> {
    let lower = href.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:"))
        .then_some(href)
}

fn link_of(node: &Value) -> Option<&str> {
    node.get("marks")?
        .as_array()?
        .iter()
        .find(|m| m.get("type").and_then(Value::as_str) == Some("link"))
        .and_then(|m| attr_str(m, "href"))
        .and_then(outside_href)
}

/// The body as HTML. `cid` names the inline part showing an image's file, if it is sent.
#[must_use]
pub fn html(doc: &Value, cid: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    for block in children(doc) {
        html_node(block, cid, &mut out);
    }
    out
}

fn html_children(node: &Value, cid: &dyn Fn(&str) -> Option<String>, out: &mut String) {
    for child in children(node) {
        html_node(child, cid, out);
    }
}

fn html_node(node: &Value, cid: &dyn Fn(&str) -> Option<String>, out: &mut String) {
    let kind = node.get("type").and_then(Value::as_str).unwrap_or_default();
    let wrap = |tag: &str, out: &mut String, attrs: &str| {
        out.push('<');
        out.push_str(tag);
        out.push_str(attrs);
        out.push('>');
        html_children(node, cid, out);
        out.push_str("</");
        out.push_str(tag);
        out.push_str(">\n");
    };
    match kind {
        "paragraph" => wrap("p", out, ""),
        "heading" => {
            let level = attr_u64(node, "level").unwrap_or(1).clamp(1, 3);
            wrap(&format!("h{level}"), out, "");
        }
        "blockquote" => wrap("blockquote", out, ""),
        "bulletList" => wrap("ul", out, ""),
        "orderedList" => {
            let start = attr_u64(node, "start").unwrap_or(1);
            let attrs = if start == 1 {
                String::new()
            } else {
                format!(" start=\"{start}\"")
            };
            wrap("ol", out, &attrs);
        }
        "listItem" => wrap("li", out, ""),
        "codeBlock" => {
            out.push_str("<pre><code>");
            html_children(node, cid, out);
            out.push_str("</code></pre>\n");
        }
        "horizontalRule" => out.push_str("<hr>\n"),
        "table" => wrap("table", out, ""),
        "tableRow" => wrap("tr", out, ""),
        "tableCell" | "tableHeader" => {
            let mut attrs = String::new();
            for span in ["colspan", "rowspan"] {
                if let Some(n) = attr_u64(node, span).filter(|&n| n > 1) {
                    attrs.push(' ');
                    attrs.push_str(span);
                    attrs.push_str("=\"");
                    attrs.push_str(&n.to_string());
                    attrs.push('"');
                }
            }
            wrap(if kind == "tableHeader" { "th" } else { "td" }, out, &attrs);
        }
        "hardBreak" => out.push_str("<br>"),
        "mention" => {
            out.push('@');
            escape(attr_str(node, "label").unwrap_or_default(), out);
        }
        "image" => {
            let alt = attr_str(node, "alt").unwrap_or_default();
            match attr_str(node, "file").and_then(cid) {
                Some(id) => {
                    out.push_str("<img src=\"cid:");
                    escape(&id, out);
                    out.push_str("\" alt=\"");
                    escape(alt, out);
                    out.push_str("\">");
                }
                None => escape(alt, out),
            }
        }
        "text" => html_text(node, out),
        _ => html_children(node, cid, out),
    }
}

fn html_text(node: &Value, out: &mut String) {
    let text = node.get("text").and_then(Value::as_str).unwrap_or_default();
    let marks: Vec<&str> = node
        .get("marks")
        .and_then(Value::as_array)
        .map(|m| {
            m.iter()
                .filter_map(|m| m.get("type").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    let tags: Vec<&str> = marks
        .iter()
        .filter_map(|m| match *m {
            "bold" => Some("strong"),
            "italic" => Some("em"),
            "underline" => Some("u"),
            "strike" => Some("s"),
            "code" => Some("code"),
            _ => None,
        })
        .collect();
    let href = link_of(node);
    if let Some(href) = href {
        out.push_str("<a href=\"");
        escape(href, out);
        out.push_str("\">");
    }
    for tag in &tags {
        out.push('<');
        out.push_str(tag);
        out.push('>');
    }
    escape(text, out);
    for tag in tags.iter().rev() {
        out.push_str("</");
        out.push_str(tag);
        out.push('>');
    }
    if href.is_some() {
        out.push_str("</a>");
    }
}

/// The body as plain text: blocks apart by blank lines, quotes marked `> `, list items `- `
/// or their number, and a link's address after its text when they differ.
#[must_use]
pub fn text(doc: &Value) -> String {
    let mut blocks = Vec::new();
    for block in children(doc) {
        text_block(block, &mut blocks);
    }
    let mut out = blocks.join("\n\n");
    out.push('\n');
    out
}

/// Each block's text, in order.
fn text_block(node: &Value, blocks: &mut Vec<String>) {
    let kind = node.get("type").and_then(Value::as_str).unwrap_or_default();
    match kind {
        "blockquote" => {
            let mut inner = Vec::new();
            for child in children(node) {
                text_block(child, &mut inner);
            }
            let quoted: Vec<String> = inner
                .join("\n\n")
                .lines()
                .map(|l| {
                    if l.is_empty() {
                        ">".to_owned()
                    } else {
                        format!("> {l}")
                    }
                })
                .collect();
            blocks.push(quoted.join("\n"));
        }
        "bulletList" | "orderedList" => {
            let start = attr_u64(node, "start").unwrap_or(1);
            let mut items = Vec::new();
            for (n, item) in children(node).iter().enumerate() {
                let marker = if kind == "bulletList" {
                    "- ".to_owned()
                } else {
                    format!("{}. ", start + n as u64)
                };
                let mut inner = Vec::new();
                for child in children(item) {
                    text_block(child, &mut inner);
                }
                let indent = " ".repeat(marker.len());
                let body = inner.join("\n");
                let mut lines = body.lines();
                let mut written = format!("{marker}{}", lines.next().unwrap_or_default());
                for line in lines {
                    written.push('\n');
                    written.push_str(&indent);
                    written.push_str(line);
                }
                items.push(written);
            }
            blocks.push(items.join("\n"));
        }
        "horizontalRule" => blocks.push("----".to_owned()),
        "table" => {
            let rows: Vec<String> = children(node)
                .iter()
                .map(|row| {
                    children(row)
                        .iter()
                        .map(|cell| {
                            let mut inner = Vec::new();
                            for child in children(cell) {
                                text_block(child, &mut inner);
                            }
                            inner.join(" ").replace('\n', " ")
                        })
                        .collect::<Vec<_>>()
                        .join(" | ")
                })
                .collect();
            blocks.push(rows.join("\n"));
        }
        _ => blocks.push(inline_text(node)),
    }
}

fn inline_text(node: &Value) -> String {
    let mut out = String::new();
    for child in children(node) {
        match child
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "text" => {
                let text = child
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                out.push_str(text);
                if let Some(href) = link_of(child) {
                    let shown = href.strip_prefix("mailto:").unwrap_or(href);
                    if shown != text {
                        out.push_str(" <");
                        out.push_str(href);
                        out.push('>');
                    }
                }
            }
            "hardBreak" => out.push('\n'),
            "mention" => {
                out.push('@');
                out.push_str(attr_str(child, "label").unwrap_or_default());
            }
            "image" => {
                let alt = attr_str(child, "alt").unwrap_or_default();
                if !alt.is_empty() {
                    out.push('[');
                    out.push_str(alt);
                    out.push(']');
                }
            }
            _ => out.push_str(&inline_text(child)),
        }
    }
    out
}

#[cfg(test)]
mod tests;
