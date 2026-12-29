//! Markdown to and from Scribant Rich Text (spec 8.1, decisions 0063 and 0111): for a client
//! that writes and reads text, such as Claude through the CLI's MCP server, and for importing
//! and exporting documents.
//!
//! [`to_rich_text`] reads `CommonMark` with tables and strikethrough, and makes a document in the
//! rich-text format (decision 0027): paragraphs, headings (1 to 3; deeper ones become 3),
//! quotes, lists, code blocks, rules, tables, hard breaks, and bold, italic, strikethrough,
//! code and links. A mention is written `@Name`, for a person or group by the name the
//! directory shows, or `@channel` and `@here`; the longest name that matches wins, and an `@`
//! that matches no one stays text. What the format cannot hold is kept as text: HTML as it was
//! written, an image as its description, a link to an address it does not allow as its words.
//!
//! [`to_markdown`] writes a document back as Markdown, with mentions as `@` and the current
//! name, and links to Scribant objects as `coldline:` links.
//!
//! [`import`] and [`export`] are for documents (decision 0111), and round trip everything
//! Markdown can hold. What it has no syntax for is written so that it reads back:
//!
//! - underline as `<u>…</u>`, and bold, italic or strikethrough as `<b>`, `<i>` or `<s>` where
//!   Markdown's own marks would not read back, as around words that start or end with a space;
//! - a mention as a link, `[@Ada](coldline:user/<id>)`, `coldline:group/<id>`, `coldline:here`
//!   or `coldline:channel`;
//! - an image as `![alt](coldline:<file id>)`;
//! - a hard break in a heading or a table cell as `<br>`;
//! - two lists one after the other with different markers, so they stay two.
//!
//! Markdown has no empty paragraph, and its tables have a header row of one-paragraph cells,
//! without merged cells. A document's empty paragraphs are left out, and a table it cannot
//! hold is written with each cell's text on one line.
//!
//! The document made is checked against the format before it is returned, as the server will
//! check it again.

use std::fmt::Write as _;

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use serde_json::{Map, Value, json};

use scribant_model::PrincipalId;
use scribant_model::rich_text;

mod export;
pub use export::export;

/// Someone a mention can name: a person or a group, by the name the directory shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mentionable {
    /// Their id.
    pub id: PrincipalId,
    /// The name, as written after `@`.
    pub name: String,
    /// A group rather than a person.
    pub group: bool,
}

/// Why Markdown could not become a message.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MarkdownError {
    /// There was nothing to send.
    #[error("the message is empty")]
    Empty,
    /// The document made breaks the rich-text format's rules, as one that is too long does.
    #[error("the message cannot be sent: {0}")]
    Invalid(String),
}

/// A document's content read from a Markdown file, for import (decision 0111): checked, in
/// canonical form. Mentions are read only from `coldline:` links, never from `@` words, and an
/// empty file is a document with one empty paragraph.
///
/// # Errors
/// [`MarkdownError::Invalid`] if the document breaks the format's limits, as one too long does.
pub fn import(markdown: &str) -> Result<Value, MarkdownError> {
    let mut builder = Builder::new(&[]);
    builder.document = true;
    for event in Parser::new_ext(
        markdown,
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH,
    ) {
        builder.event(event);
    }
    let mut doc = builder.finish();
    if doc["content"].as_array().is_none_or(Vec::is_empty) {
        doc["content"] = json!([{ "type": "paragraph" }]);
    }
    rich_text::validate_document(&doc)
        .map(|(canonical, ..)| canonical)
        .map_err(|errors| {
            MarkdownError::Invalid(
                errors
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; "),
            )
        })
}

/// Whether `markdown` holds something a document cannot keep, which saving it again from
/// Docs' editor would lose (decision 0115): raw HTML other than the simple tags [`import`]
/// reads, footnotes, task-list boxes, maths, definition lists, front matter, heading
/// attributes, callouts, pictures from elsewhere, and links the format does not allow.
#[must_use]
pub fn unkept(markdown: &str) -> bool {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS
        | Options::ENABLE_DEFINITION_LIST
        | Options::ENABLE_GFM;
    Parser::new_ext(markdown, options).any(|event| match event {
        Event::Html(html) | Event::InlineHtml(html) => !simple_tag(&html),
        Event::FootnoteReference(_)
        | Event::TaskListMarker(_)
        | Event::InlineMath(_)
        | Event::DisplayMath(_)
        | Event::Start(Tag::FootnoteDefinition(_) | Tag::DefinitionList | Tag::MetadataBlock(_)) => true,
        Event::Start(Tag::Heading { id, classes, attrs, .. }) => {
            id.is_some() || !classes.is_empty() || !attrs.is_empty()
        }
        Event::Start(Tag::BlockQuote(kind)) => kind.is_some(),
        Event::Start(Tag::Image { dest_url, .. }) => file_link(&dest_url).is_none(),
        Event::Start(Tag::Link { dest_url, .. }) => !allowed_link(&dest_url),
        _ => false,
    })
}

/// Whether `html` is one of the simple tags [`import`] reads as formatting.
fn simple_tag(html: &str) -> bool {
    let tag: String = html
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    matches!(
        tag.as_str(),
        "<b>"
            | "<strong>"
            | "<i>"
            | "<em>"
            | "<s>"
            | "<del>"
            | "<strike>"
            | "<u>"
            | "</b>"
            | "</strong>"
            | "</i>"
            | "</em>"
            | "</s>"
            | "</del>"
            | "</strike>"
            | "</u>"
            | "<br>"
            | "<br/>"
            | "<p></p>"
    )
}

/// Makes a rich-text document of `markdown`, with `@` mentions of `people`.
///
/// # Errors
/// If there is nothing to send, or the document breaks the format's limits.
pub fn to_rich_text(markdown: &str, people: &[Mentionable]) -> Result<Value, MarkdownError> {
    read(markdown, people, false)
}

/// Makes a rich-text document of what a person typed in a plain text box, with `@` mentions
/// of `people`: Markdown, but a new line is a new line, as they see it, and not a space.
/// [`to_typed`] writes a document back the same way.
///
/// # Errors
/// If there is nothing to send, or the document breaks the format's limits.
pub fn typed_to_rich_text(text: &str, people: &[Mentionable]) -> Result<Value, MarkdownError> {
    read(text, people, true)
}

fn read(markdown: &str, people: &[Mentionable], typed: bool) -> Result<Value, MarkdownError> {
    if markdown.trim().is_empty() {
        return Err(MarkdownError::Empty);
    }
    let mut builder = Builder::new(people);
    builder.typed = typed;
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    for event in Parser::new_ext(markdown, options) {
        builder.event(event);
    }
    let doc = builder.finish();
    if doc["content"].as_array().is_none_or(Vec::is_empty) {
        return Err(MarkdownError::Empty);
    }
    match rich_text::validate(&doc) {
        Ok((canonical, ..)) => Ok(canonical),
        Err(errors) => Err(MarkdownError::Invalid(
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; "),
        )),
    }
}

/// A node being built: its type, attributes and children.
struct Open {
    kind: &'static str,
    attrs: Option<Value>,
    content: Vec<Value>,
}

impl Open {
    fn new(kind: &'static str) -> Self {
        Self {
            kind,
            attrs: None,
            content: Vec::new(),
        }
    }

    fn with(kind: &'static str, attrs: Value) -> Self {
        Self {
            kind,
            attrs: Some(attrs),
            content: Vec::new(),
        }
    }

    fn into_value(self) -> Value {
        let mut node = Map::new();
        node.insert("type".into(), Value::String(self.kind.into()));
        if let Some(attrs) = self.attrs {
            node.insert("attrs".into(), attrs);
        }
        if !self.content.is_empty() {
            node.insert("content".into(), Value::Array(self.content));
        }
        Value::Object(node)
    }
}

/// Whether a node of this kind holds inline content directly.
fn holds_inline(kind: &str) -> bool {
    matches!(kind, "paragraph" | "heading")
}

/// Whether a node of this kind holds blocks, and so needs a paragraph for loose inline content.
fn holds_blocks(kind: &str) -> bool {
    matches!(
        kind,
        "doc" | "blockquote" | "listItem" | "tableCell" | "tableHeader"
    )
}

struct Builder<'p> {
    stack: Vec<Open>,
    /// The marks on text now, outermost first.
    marks: Vec<Value>,
    /// Inside a link to an address the format does not allow: its words only.
    dropped_links: usize,
    /// Inside an image: its description is kept as text.
    in_image: usize,
    /// Inside a code block: its text, unmarked.
    code: Option<String>,
    /// The cells of a table's head are headers.
    in_head: bool,
    /// Inside a link that names a mention: who, and the words of the link.
    mention: Option<(&'static str, Option<String>, String)>,
    /// Inside an image of a file: its id, and its description so far.
    image: Option<(String, String)>,
    /// Reading a document (decision 0111): `coldline:` links are mentions and images, and the
    /// HTML tags [`export`] writes are marks and breaks. Messages keep decision 0063's rules.
    document: bool,
    /// Reading what was typed in a plain text box: a new line in a paragraph is a break.
    typed: bool,
    people: &'p [Mentionable],
}

impl<'p> Builder<'p> {
    fn new(people: &'p [Mentionable]) -> Self {
        Self {
            stack: vec![Open::new("doc")],
            marks: Vec::new(),
            dropped_links: 0,
            in_image: 0,
            code: None,
            in_head: false,
            mention: None,
            image: None,
            document: false,
            typed: false,
            people,
        }
    }

    fn top(&mut self) -> &mut Open {
        // The doc is never popped before `finish`.
        let last = self.stack.len() - 1;
        &mut self.stack[last]
    }

    fn push(&mut self, node: Open) {
        self.stack.push(node);
    }

    /// Closes the node on top, adding it to its parent; empty containers that must hold
    /// something are filled, and empty inline ones are kept as they are.
    fn pop(&mut self) {
        if self.stack.len() <= 1 {
            return;
        }
        let Some(mut node) = self.stack.pop() else {
            return;
        };
        if matches!(node.kind, "listItem") {
            // A list item starts with a paragraph.
            if node.content.first().and_then(|c| c["type"].as_str()) != Some("paragraph") {
                node.content.insert(0, json!({ "type": "paragraph" }));
            }
        } else if holds_blocks(node.kind) && node.content.is_empty() {
            node.content.push(json!({ "type": "paragraph" }));
        }
        if matches!(
            node.kind,
            "bulletList" | "orderedList" | "table" | "tableRow"
        ) && node.content.is_empty()
        {
            return;
        }
        let value = node.into_value();
        self.top().content.push(value);
    }

    /// Closes nodes down to, and including, the innermost of `kind`.
    fn pop_to(&mut self, kind: &str) {
        if !self.stack.iter().skip(1).any(|n| n.kind == kind) {
            return;
        }
        while let Some(top) = self.stack.last() {
            let done = top.kind == kind;
            self.pop();
            if done {
                break;
            }
        }
    }

    /// Makes sure inline content can go on top: a paragraph is opened where blocks go.
    fn inline_place(&mut self) {
        let kind = self.top().kind;
        if !holds_inline(kind) {
            if kind == "tableRow"
                || kind == "table"
                || kind == "bulletList"
                || kind == "orderedList"
            {
                return;
            }
            self.push(Open::new("paragraph"));
        }
    }

    /// Closes an implicit paragraph before a block opens in a container of blocks.
    fn block_place(&mut self) {
        if self.top().kind == "paragraph" && self.stack.len() > 1 {
            let parent = self.stack[self.stack.len() - 2].kind;
            if parent == "listItem" || parent == "tableCell" || parent == "tableHeader" {
                self.pop();
            }
        }
    }

    fn text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Some(code) = &mut self.code {
            code.push_str(text);
            return;
        }
        if let Some((_, _, words)) = &mut self.mention {
            words.push_str(text);
            return;
        }
        if let Some((_, alt)) = &mut self.image {
            alt.push_str(text);
            return;
        }
        self.inline_place();
        // A link's words, and code, are kept as written: an "@" in them mentions nobody.
        if self
            .marks
            .iter()
            .any(|m| m["type"] == "code" || m["type"] == "link")
        {
            self.add_text(text);
            return;
        }
        let mut rest = text;
        while let Some((before, mention, after)) = self.next_mention(rest) {
            self.add_text(before);
            self.top().content.push(mention);
            rest = after;
        }
        self.add_text(rest);
    }

    fn add_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let marks = if self.marks.iter().any(|m| m["type"] == "code") {
            vec![json!({ "type": "code" })]
        } else {
            let mut seen: Vec<Value> = Vec::new();
            for mark in &self.marks {
                if !seen.iter().any(|m| m["type"] == mark["type"]) {
                    seen.push(mark.clone());
                }
            }
            seen
        };
        // Words with the marks of the words before join them.
        if let Some(last) = self.top().content.last_mut()
            && last["type"] == "text"
            && last
                .get("marks")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice)
                == marks.as_slice()
            && let Some(Value::String(before)) = last.get_mut("text")
        {
            before.push_str(text);
            return;
        }
        let mut node = json!({ "type": "text", "text": text });
        if !marks.is_empty() {
            node["marks"] = Value::Array(marks);
        }
        self.top().content.push(node);
    }

    /// The first mention in `text`: what is before it, the mention, and what follows.
    fn next_mention<'t>(&self, text: &'t str) -> Option<(&'t str, Value, &'t str)> {
        let mut from = 0;
        while let Some(at) = text[from..].find('@').map(|i| i + from) {
            let boundary_before = text[..at]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric() && !matches!(c, '_' | '.' | '/'));
            if boundary_before && let Some((mention, len)) = self.mention_at(&text[at + 1..]) {
                return Some((&text[..at], mention, &text[at + 1 + len..]));
            }
            from = at + 1;
        }
        None
    }

    /// The mention that starts `text`, just after an `@`, and how many bytes it takes: the
    /// longest name that matches, ending at a word's end.
    fn mention_at(&self, text: &str) -> Option<(Value, usize)> {
        let ends_word = |len: usize| {
            text[len..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_alphanumeric() && c != '_')
        };
        let starts = |name: &str| {
            text.len() >= name.len()
                && text.is_char_boundary(name.len())
                && text[..name.len()].eq_ignore_ascii_case(name)
                && ends_word(name.len())
        };
        let mut best: Option<(Value, usize)> = None;
        for person in self.people {
            let name = person.name.trim();
            if name.is_empty() || !starts(name) {
                continue;
            }
            if best.as_ref().is_none_or(|(_, len)| name.len() > *len) {
                let kind = if person.group { "group" } else { "user" };
                best = Some((
                    json!({ "type": "mention", "attrs": { "kind": kind, "id": person.id.to_string(), "label": name } }),
                    name.len(),
                ));
            }
        }
        if best.is_none() {
            for kind in ["channel", "here"] {
                if starts(kind) {
                    best = Some((
                        json!({ "type": "mention", "attrs": { "kind": kind, "id": null, "label": kind } }),
                        kind.len(),
                    ));
                }
            }
        }
        best
    }

    fn hard_break(&mut self) {
        if let Some(code) = &mut self.code {
            code.push('\n');
            return;
        }
        self.inline_place();
        self.top().content.push(json!({ "type": "hardBreak" }));
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            // An HTML block's lines are kept as text, in a paragraph of their own.
            Tag::Paragraph | Tag::HtmlBlock => {
                self.block_place();
                self.push(Open::new("paragraph"));
            }
            Tag::Heading { level, .. } => {
                self.block_place();
                let level = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    _ => 3,
                };
                self.push(Open::with("heading", json!({ "level": level })));
            }
            Tag::BlockQuote(_) => {
                self.block_place();
                self.push(Open::new("blockquote"));
            }
            Tag::CodeBlock(kind) => {
                self.block_place();
                let language = match kind {
                    CodeBlockKind::Fenced(info) => info
                        .split_whitespace()
                        .next()
                        .filter(|l| l.len() <= rich_text::MAX_LANGUAGE_CHARS)
                        .map(str::to_owned),
                    CodeBlockKind::Indented => None,
                };
                self.push(Open::with("codeBlock", json!({ "language": language })));
                self.code = Some(String::new());
            }
            Tag::List(start) => {
                self.block_place();
                match start {
                    Some(start) => {
                        let start = start.clamp(1, rich_text::MAX_START);
                        self.push(Open::with("orderedList", json!({ "start": start })));
                    }
                    None => self.push(Open::new("bulletList")),
                }
            }
            Tag::Item => self.push(Open::new("listItem")),
            Tag::Table(_) => {
                self.block_place();
                self.push(Open::new("table"));
            }
            Tag::TableHead => {
                self.in_head = true;
                self.push(Open::new("tableRow"));
            }
            Tag::TableRow => self.push(Open::new("tableRow")),
            Tag::TableCell => {
                let kind = if self.in_head {
                    "tableHeader"
                } else {
                    "tableCell"
                };
                self.push(Open::with(kind, json!({ "colspan": 1, "rowspan": 1 })));
            }
            Tag::Emphasis => self.marks.push(json!({ "type": "italic" })),
            Tag::Strong => self.marks.push(json!({ "type": "bold" })),
            Tag::Strikethrough => self.marks.push(json!({ "type": "strike" })),
            Tag::Link { dest_url, .. } if self.mention.is_none() => {
                if let Some((kind, id)) = mention_link(&dest_url).filter(|_| self.document) {
                    self.mention = Some((kind, id, String::new()));
                } else if allowed_link(&dest_url) {
                    self.marks
                        .push(json!({ "type": "link", "attrs": { "href": dest_url.as_ref() } }));
                } else {
                    self.dropped_links += 1;
                }
            }
            Tag::Image { dest_url, .. } => match file_link(&dest_url).filter(|_| self.document) {
                Some(file) if self.image.is_none() && self.mention.is_none() => {
                    self.image = Some((file, String::new()));
                }
                _ => self.in_image += 1,
            },
            // Not enabled, or nothing to keep but their text.
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => self.pop_to("paragraph"),
            TagEnd::Heading(_) => self.pop_to("heading"),
            TagEnd::BlockQuote(_) => self.pop_to("blockquote"),
            TagEnd::CodeBlock => {
                let text = self.code.take().unwrap_or_default();
                let text = text.strip_suffix('\n').unwrap_or(&text).to_owned();
                if !text.is_empty() {
                    self.top()
                        .content
                        .push(json!({ "type": "text", "text": text }));
                }
                self.pop_to("codeBlock");
            }
            TagEnd::List(true) => self.pop_to("orderedList"),
            TagEnd::List(false) => self.pop_to("bulletList"),
            TagEnd::Item => self.pop_to("listItem"),
            TagEnd::Table => self.pop_to("table"),
            TagEnd::TableHead => {
                self.in_head = false;
                self.pop_to("tableRow");
            }
            TagEnd::TableRow => self.pop_to("tableRow"),
            TagEnd::TableCell => {
                let kind = if self.in_head {
                    "tableHeader"
                } else {
                    "tableCell"
                };
                self.pop_to(kind);
            }
            TagEnd::Emphasis => self.unmark("italic"),
            TagEnd::Strong => self.unmark("bold"),
            TagEnd::Strikethrough => self.unmark("strike"),
            TagEnd::Link if self.mention.is_some() => {
                if let Some((kind, id, words)) = self.mention.take() {
                    let label = words.trim();
                    let label = label.strip_prefix('@').unwrap_or(label);
                    let label = if label.is_empty() { kind } else { label };
                    self.inline_place();
                    self.top().content.push(json!({ "type": "mention", "attrs": { "kind": kind, "id": id, "label": label } }));
                }
            }
            TagEnd::Link => {
                if self.dropped_links > 0 {
                    self.dropped_links -= 1;
                } else {
                    self.unmark("link");
                }
            }
            TagEnd::HtmlBlock => {
                if let Some(Value::String(last)) = self
                    .top()
                    .content
                    .last_mut()
                    .and_then(|n| n.get_mut("text"))
                {
                    last.truncate(last.trim_end_matches('\n').len());
                }
                if self.top().content.last().is_some_and(|n| n["text"] == "") {
                    self.top().content.pop();
                }
                self.pop_to("paragraph");
            }
            TagEnd::Image if self.in_image == 0 => {
                if let Some((file, alt)) = self.image.take() {
                    self.inline_place();
                    self.top()
                        .content
                        .push(json!({ "type": "image", "attrs": { "file": file, "alt": alt } }));
                }
            }
            TagEnd::Image => self.in_image = self.in_image.saturating_sub(1),
            _ => {}
        }
    }

    fn unmark(&mut self, kind: &str) {
        if let Some(at) = self.marks.iter().rposition(|m| m["type"] == kind) {
            self.marks.remove(at);
        }
    }

    fn event(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::InlineHtml(html) | Event::Html(html) if self.document => {
                let tag: String = html
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .collect::<String>()
                    .to_ascii_lowercase();
                match tag.as_str() {
                    "<b>" | "<strong>" => self.marks.push(json!({ "type": "bold" })),
                    "<i>" | "<em>" => self.marks.push(json!({ "type": "italic" })),
                    "<s>" | "<del>" | "<strike>" => self.marks.push(json!({ "type": "strike" })),
                    "<u>" => self.marks.push(json!({ "type": "underline" })),
                    "</b>" | "</strong>" => self.unmark("bold"),
                    "</i>" | "</em>" => self.unmark("italic"),
                    "</s>" | "</del>" | "</strike>" => self.unmark("strike"),
                    "</u>" => self.unmark("underline"),
                    "<br>" | "<br/>" => self.hard_break(),
                    // An empty list item, as `export` writes one.
                    "<p></p>" => {}
                    _ => self.text(&html),
                }
            }
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => self.text(&text),
            Event::Code(text) | Event::InlineMath(text) | Event::DisplayMath(text) => {
                self.marks.push(json!({ "type": "code" }));
                self.text(&text);
                self.unmark("code");
            }
            Event::SoftBreak if self.typed => self.hard_break(),
            Event::SoftBreak => self.text(" "),
            Event::HardBreak => self.hard_break(),
            Event::Rule => {
                self.block_place();
                self.top().content.push(json!({ "type": "horizontalRule" }));
            }
            Event::TaskListMarker(done) => self.text(if done { "[x] " } else { "[ ] " }),
            Event::FootnoteReference(name) => self.text(&format!("[^{name}]")),
        }
    }

    fn finish(mut self) -> Value {
        while self.stack.len() > 1 {
            self.pop();
        }
        let mut doc = self
            .stack
            .pop()
            .map_or_else(|| json!({ "type": "doc" }), Open::into_value);
        // A message's address written out is a link, as the other apps make it as it is typed.
        if !self.document {
            link_addresses(&mut doc);
        }
        doc
    }
}

/// Makes each web address written out in `node`'s words a link to it: those not already in a
/// link or in code.
fn link_addresses(node: &mut Value) {
    let Some(content) = node.get_mut("content").and_then(Value::as_array_mut) else {
        return;
    };
    let mut linked = Vec::with_capacity(content.len());
    for mut child in content.drain(..) {
        if child["type"] != "text" {
            link_addresses(&mut child);
            linked.push(child);
            continue;
        }
        let marks = child
            .get("marks")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let text = child["text"].as_str().unwrap_or("");
        if marks
            .iter()
            .any(|m| m["type"] == "link" || m["type"] == "code")
            || addresses(text).is_empty()
        {
            linked.push(child);
            continue;
        }
        let piece = |text: &str, href: Option<&str>| {
            let mut marks = marks.clone();
            if let Some(href) = href {
                marks.push(json!({ "type": "link", "attrs": { "href": href } }));
            }
            let mut node = json!({ "type": "text", "text": text });
            if !marks.is_empty() {
                node["marks"] = Value::Array(marks);
            }
            node
        };
        let mut at = 0;
        for (start, end) in addresses(text) {
            if start > at {
                linked.push(piece(&text[at..start], None));
            }
            linked.push(piece(&text[start..end], Some(&text[start..end])));
            at = end;
        }
        if at < text.len() {
            linked.push(piece(&text[at..], None));
        }
    }
    *content = linked;
}

/// Where the web addresses written out in `text` are, by byte: each begins `https://` or
/// `http://` at a word's start and runs to a space or a control character, which a link may
/// not hold, less the punctuation that ends a sentence and a closing bracket it did not open.
fn addresses(text: &str) -> Vec<(usize, usize)> {
    let lower = text.to_ascii_lowercase();
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = ["https://", "http://"]
        .iter()
        .filter_map(|scheme| lower[from..].find(scheme).map(|i| (i + from, scheme.len())))
        .min()
    {
        let (start, scheme) = start;
        let after_word = text[..start]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '/');
        let mut end = text[start..]
            .find(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"'))
            .map_or(text.len(), |i| i + start);
        loop {
            let address = &text[start..end];
            let Some(last) = address.chars().next_back() else {
                break;
            };
            let unopened = |open: char, close: char| {
                last == close && address.matches(close).count() > address.matches(open).count()
            };
            if matches!(
                last,
                '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*' | '_' | '~'
            ) || unopened('(', ')')
                || unopened('[', ']')
            {
                end -= last.len_utf8();
            } else {
                break;
            }
        }
        if !after_word && end > start + scheme && allowed_link(&text[start..end]) {
            found.push((start, end));
        }
        from = end.max(start + scheme);
    }
    found
}

/// The mention a `coldline:` link names: `coldline:user/<id>`, `coldline:group/<id>`,
/// `coldline:here` or `coldline:channel` (decision 0111).
pub(crate) fn mention_link(href: &str) -> Option<(&'static str, Option<String>)> {
    let rest = href.strip_prefix("coldline:")?;
    match rest {
        "here" => return Some(("here", None)),
        "channel" => return Some(("channel", None)),
        _ => {}
    }
    let (kind, id) = rest.split_once('/')?;
    let kind = match kind {
        "user" => "user",
        "group" => "group",
        _ => return None,
    };
    let id = uuid::Uuid::parse_str(id).ok()?;
    Some((kind, Some(id.to_string())))
}

/// The file an image link shows: `coldline:<id>`.
fn file_link(href: &str) -> Option<String> {
    let id = uuid::Uuid::parse_str(href.strip_prefix("coldline:")?).ok()?;
    Some(id.to_string())
}

/// Whether the format allows a link to `href` (decision 0027).
pub(crate) fn allowed_link(href: &str) -> bool {
    let lower = href.to_ascii_lowercase();
    href.len() <= rich_text::MAX_HREF_CHARS
        && ["https://", "http://", "mailto:", "coldline:"]
            .iter()
            .any(|scheme| lower.starts_with(scheme))
}

/// Writes a rich-text document as Markdown. `name` gives a mentioned person's or group's name
/// now, where it is known; otherwise the name written in the mention is used.
#[must_use]
pub fn to_markdown(doc: &Value, name: &dyn Fn(&str) -> Option<String>) -> String {
    write(doc, &Writing { name, typed: false })
}

/// Writes a rich-text document as a person would type it in a plain text box: Markdown, but a
/// line break is a new line and nothing more. [`typed_to_rich_text`] reads it back.
#[must_use]
pub fn to_typed(doc: &Value, name: &dyn Fn(&str) -> Option<String>) -> String {
    write(doc, &Writing { name, typed: true })
}

/// How a document is written as Markdown.
struct Writing<'n> {
    /// A mentioned person's or group's name now, where it is known.
    name: &'n dyn Fn(&str) -> Option<String>,
    /// A line break is written as a new line alone.
    typed: bool,
}

fn write(doc: &Value, how: &Writing<'_>) -> String {
    let mut out = String::new();
    blocks(doc, how, &mut out, "");
    out.truncate(out.trim_end().len());
    out
}

fn children(node: &Value) -> impl Iterator<Item = &Value> {
    node.get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn attr<'v>(node: &'v Value, name: &str) -> Option<&'v Value> {
    node.get("attrs").and_then(|a| a.get(name))
}

/// Writes the blocks in `node`, each line after the first starting with `indent`.
fn blocks(node: &Value, how: &Writing<'_>, out: &mut String, indent: &str) {
    let mut first = true;
    for block in children(node) {
        if !first {
            out.push('\n');
            out.push_str(indent.trim_end());
            out.push('\n');
            out.push_str(indent);
        }
        first = false;
        block_markdown(block, how, out, indent);
    }
}

fn block_markdown(block: &Value, how: &Writing<'_>, out: &mut String, indent: &str) {
    match block["type"].as_str().unwrap_or("") {
        "heading" => {
            let level = attr(block, "level").and_then(Value::as_u64).unwrap_or(1);
            out.push_str(&"#".repeat(usize::try_from(level.clamp(1, 3)).unwrap_or(1)));
            out.push(' ');
            inline(block, how, out, indent);
        }
        "blockquote" => {
            let inner = format!("{indent}> ");
            out.push_str("> ");
            blocks(block, how, out, &inner);
        }
        "bulletList" | "orderedList" => {
            let ordered = block["type"] == "orderedList";
            let start = attr(block, "start").and_then(Value::as_u64).unwrap_or(1);
            let mut first = true;
            for (number, item) in (start..).zip(children(block)) {
                if !first {
                    out.push('\n');
                    out.push_str(indent);
                }
                first = false;
                let marker = if ordered {
                    format!("{number}. ")
                } else {
                    "- ".to_owned()
                };
                let inner = format!("{indent}{}", " ".repeat(marker.len()));
                out.push_str(&marker);
                blocks(item, how, out, &inner);
            }
        }
        "codeBlock" => {
            let language = attr(block, "language")
                .and_then(Value::as_str)
                .unwrap_or("");
            let text: String = children(block).filter_map(|t| t["text"].as_str()).collect();
            let fence = if text.contains("```") { "~~~" } else { "```" };
            out.push_str(fence);
            out.push_str(language);
            for line in text.split('\n') {
                out.push('\n');
                out.push_str(indent);
                out.push_str(line);
            }
            out.push('\n');
            out.push_str(indent);
            out.push_str(fence);
        }
        "horizontalRule" => out.push_str("---"),
        "table" => table(block, how, out, indent),
        // A paragraph, or anything else holding inline content.
        _ => inline(block, how, out, indent),
    }
}

fn table(block: &Value, how: &Writing<'_>, out: &mut String, indent: &str) {
    let rows: Vec<Vec<String>> = children(block)
        .map(|row| {
            children(row)
                .map(|cell| {
                    let mut text = String::new();
                    for (i, inner) in children(cell).enumerate() {
                        if i > 0 {
                            text.push(' ');
                        }
                        inline(inner, how, &mut text, "");
                    }
                    text.replace('\n', " ").replace('|', "\\|")
                })
                .collect()
        })
        .collect();
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            out.push('\n');
            out.push_str(indent);
        }
        out.push('|');
        for c in 0..width {
            out.push(' ');
            out.push_str(row.get(c).map_or("", String::as_str));
            out.push_str(" |");
        }
        if i == 0 {
            out.push('\n');
            out.push_str(indent);
            out.push('|');
            for _ in 0..width {
                out.push_str(" --- |");
            }
        }
    }
}

/// Writes inline content: text with its marks, breaks, mentions and images.
fn inline(node: &Value, how: &Writing<'_>, out: &mut String, indent: &str) {
    for child in children(node) {
        match child["type"].as_str().unwrap_or("") {
            "text" => {
                let text = child["text"].as_str().unwrap_or("");
                let marks: Vec<&Value> = child
                    .get("marks")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .collect();
                let has = |kind: &str| marks.iter().any(|m| m["type"] == kind);
                if has("code") {
                    let tick = if text.contains('`') { "`` " } else { "`" };
                    let close = if text.contains('`') { " ``" } else { "`" };
                    out.push_str(tick);
                    out.push_str(text);
                    out.push_str(close);
                    continue;
                }
                let mut open = String::new();
                for (kind, md) in [("bold", "**"), ("italic", "*"), ("strike", "~~")] {
                    if has(kind) {
                        open.push_str(md);
                    }
                }
                let close: String = open.chars().rev().collect();
                let link = marks
                    .iter()
                    .find(|m| m["type"] == "link")
                    .and_then(|m| attr(m, "href"))
                    .and_then(Value::as_str);
                // An address that is its own link is typed as it reads.
                if how.typed && open.is_empty() && link == Some(text) {
                    out.push_str(text);
                    continue;
                }
                if link.is_some() {
                    out.push('[');
                }
                out.push_str(&open);
                out.push_str(&text.replace('\n', &format!("\n{indent}")));
                out.push_str(&close);
                if let Some(href) = link {
                    out.push_str("](");
                    // A bracket the address doesn't close would end it early, so each is
                    // escaped, as is the backslash; reading it back takes the escapes away.
                    for c in href.chars() {
                        if matches!(c, '(' | ')' | '\\') {
                            out.push('\\');
                        }
                        out.push(c);
                    }
                    out.push(')');
                }
            }
            "hardBreak" => {
                out.push_str(if how.typed { "\n" } else { "\\\n" });
                out.push_str(indent);
            }
            "mention" => {
                let label = attr(child, "label").and_then(Value::as_str).unwrap_or("");
                let shown = attr(child, "id")
                    .and_then(Value::as_str)
                    .and_then(how.name)
                    .unwrap_or_else(|| label.to_owned());
                out.push('@');
                out.push_str(&shown);
            }
            "image" => {
                let alt = attr(child, "alt").and_then(Value::as_str).unwrap_or("");
                let file = attr(child, "file").and_then(Value::as_str).unwrap_or("");
                let _ = write!(out, "![{alt}](coldline:{file})");
            }
            _ => inline(child, how, out, indent),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use proptest::prelude::*;

    use super::*;

    #[test]
    fn what_a_document_keeps_is_not_reported_as_lost() {
        let kept = "# Title\n\nSome **bold**, <u>underlined</u> and ~~struck~~ text, a [link](https://example.com).\n\n- one\n- two\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```rust\nfn main() {}\n```\n\n> quoted\n";
        assert!(!unkept(kept));
    }

    #[test]
    fn what_a_document_cannot_keep_is_reported() {
        for lost in [
            "<div class=\"note\">Hi</div>\n",
            "Text with <span style=\"color:red\">colour</span>.\n",
            "A claim.[^1]\n\n[^1]: The source.\n",
            "- [x] done\n- [ ] not\n",
            "Maths: $x^2$\n",
            "---\ntitle: Front matter\n---\n\nBody\n",
            "# Heading {#anchor}\n",
            "> [!NOTE]\n> A callout\n",
            "![A picture](https://example.com/a.png)\n",
            "[a link](ftp://example.com)\n",
            "Term\n: Its definition\n",
        ] {
            assert!(unkept(lost), "{lost:?}");
        }
    }

    fn people() -> Vec<Mentionable> {
        vec![
            Mentionable {
                id: PrincipalId::generate(),
                name: "Jonas".into(),
                group: false,
            },
            Mentionable {
                id: PrincipalId::generate(),
                name: "Jonas Weber".into(),
                group: false,
            },
            Mentionable {
                id: PrincipalId::generate(),
                name: "Platform team".into(),
                group: true,
            },
        ]
    }

    fn convert(markdown: &str) -> Value {
        to_rich_text(markdown, &people()).unwrap()
    }

    fn walk(node: &Value, found: &mut Vec<(String, String)>) {
        if node["type"] == "mention" {
            found.push((
                node["attrs"]["kind"].as_str().unwrap().to_owned(),
                node["attrs"]["label"].as_str().unwrap().to_owned(),
            ));
        }
        for child in children(node) {
            walk(child, found);
        }
    }

    fn mentions(doc: &Value) -> Vec<(String, String)> {
        let mut found = Vec::new();
        walk(doc, &mut found);
        found
    }

    #[test]
    fn a_links_words_are_kept_as_written() {
        // As the Mac app's Discuss in Chat writes a link: every ASCII punctuation mark escaped.
        let typed = "Look\n[BUG\\-7\\: \\*Sync\\* \\[stalls\\] after \\`sleep\\`\\, ask \\@Jonas](coldline:00000000-0000-4000-8000-000000000001)";
        let doc = typed_to_rich_text(typed, &people()).unwrap();
        assert!(mentions(&doc).is_empty());
        let words = &doc["content"][0]["content"];
        assert_eq!(words[0]["text"], "Look");
        assert_eq!(words[1]["type"], "hardBreak");
        assert_eq!(
            words[2]["text"],
            "BUG-7: *Sync* [stalls] after `sleep`, ask @Jonas"
        );
        assert_eq!(
            words[2]["marks"][0]["attrs"]["href"],
            "coldline:00000000-0000-4000-8000-000000000001"
        );
        // Outside a link, a name after "@" is still a mention.
        assert_eq!(
            mentions(&convert("[a link](https://example.com) @Jonas")).len(),
            1
        );
    }

    #[test]
    fn plain_text_is_a_paragraph() {
        assert_eq!(
            convert("Hello there"),
            json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Hello there" }] }] })
        );
    }

    #[test]
    fn empty_messages_are_refused() {
        assert_eq!(to_rich_text("  \n ", &[]), Err(MarkdownError::Empty));
    }

    #[test]
    fn mentions_take_the_longest_name_and_stop_at_a_word() {
        let doc = convert(
            "@jonas weber and @Jonas, ask @Platform team; mail a@b.c @channel @here @nobody @Jonasx",
        );
        assert_eq!(
            mentions(&doc),
            [
                ("user".to_owned(), "Jonas Weber".to_owned()),
                ("user".to_owned(), "Jonas".to_owned()),
                ("group".to_owned(), "Platform team".to_owned()),
                ("channel".to_owned(), "channel".to_owned()),
                ("here".to_owned(), "here".to_owned()),
            ]
        );
        assert!(rich_text::plain_text(&doc).contains("a@b.c"));
        assert!(rich_text::plain_text(&doc).contains("@nobody @Jonasx"));
    }

    #[test]
    fn no_mention_inside_code() {
        let doc = convert("`@Jonas` and\n\n```\n@Jonas\n```");
        assert!(mentions(&doc).is_empty());
    }

    #[test]
    fn blocks_and_marks_survive_the_round_trip() {
        let markdown = "# Plan\n\nThe **build** is *green*, ~~red~~ and `cargo test` passes; see [the run](https://example.com/run).\n\n- one\n- two\n  1. nested\n\n> quoted\n\n```rust\nfn main() {}\n```\n\n---\n\n| a | b |\n| --- | --- |\n| 1 | 2 |";
        let doc = convert(markdown);
        let back = to_markdown(&doc, &|_| None);
        assert_eq!(convert(&back), doc, "{back}");
        assert!(back.contains("**build**"));
        assert!(back.contains("[the run](https://example.com/run)"));
        assert!(back.contains("```rust\nfn main() {}\n```"));
    }

    #[test]
    fn what_the_format_cannot_hold_is_kept_as_text() {
        let doc = convert(
            "![a chart](https://example.com/c.png) [run](javascript:alert(1)) <b>hi</b>\n\n#### deep",
        );
        let text = rich_text::plain_text(&doc);
        assert!(text.contains("a chart"));
        assert!(text.contains("run"));
        assert!(text.contains("<b>hi</b>"));
        assert!(!serde_json::to_string(&doc).unwrap().contains("javascript"));
        let heading = doc["content"][1].clone();
        assert_eq!(heading["attrs"]["level"], 3);
    }

    #[test]
    fn mentions_read_back_by_their_current_name() {
        let jonas = people()[1].id;
        let doc = to_rich_text(
            "hi @Jonas Weber",
            &[Mentionable {
                id: jonas,
                name: "Jonas Weber".into(),
                group: false,
            }],
        )
        .unwrap();
        let shown = to_markdown(&doc, &|id| {
            (id == jonas.to_string()).then(|| "Jonas W.".to_owned())
        });
        assert_eq!(shown, "hi @Jonas W.");
    }

    #[test]
    fn addresses_written_out_are_links() {
        let link = |href: &str| json!({ "type": "text", "text": href, "marks": [{ "type": "link", "attrs": { "href": href } }] });
        let text = |t: &str| json!({ "type": "text", "text": t });
        let typed = "See https://www.theverge.com/transportation/1056424/avride-jersey-city (the plan), or http://example.com/a_(b).";
        let doc = typed_to_rich_text(typed, &[]).unwrap();
        assert_eq!(
            doc["content"][0]["content"],
            json!([
                text("See "),
                link("https://www.theverge.com/transportation/1056424/avride-jersey-city"),
                text(" (the plan), or "),
                link("http://example.com/a_(b)"),
                text("."),
            ])
        );
        // Typed back as it was written.
        assert_eq!(to_typed(&doc, &|_| None), typed);
        // Bold words keep their marks; an address in code or already a link is left alone;
        // a scheme alone, or one inside a word, is not an address.
        let doc = typed_to_rich_text("**go https://a.example/x** `https://b.example` [c](https://c.example) https:// xhttps://d.example", &[]).unwrap();
        let words = &doc["content"][0]["content"];
        assert_eq!(words[1]["text"], "https://a.example/x", "{doc}");
        assert_eq!(
            words[1]["marks"],
            json!([{ "type": "bold" }, { "type": "link", "attrs": { "href": "https://a.example/x" } }])
        );
        let links: Vec<&str> = words
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|w| {
                w["marks"]
                    .as_array()?
                    .iter()
                    .find(|m| m["type"] == "link")?["attrs"]["href"]
                    .as_str()
            })
            .collect();
        assert_eq!(links, ["https://a.example/x", "https://c.example"]);
        // Someone's name after a slash in an address is the address's, not a mention.
        // A control character ends an address, as a link may not hold one.
        let doc = typed_to_rich_text("https://a.example/x\0y", &[]).unwrap();
        assert_eq!(doc["content"][0]["content"][0], link("https://a.example/x"));
        assert!(rich_text::validate(&doc).is_ok());
        let doc = typed_to_rich_text("https://medium.com/@Jonas/post", &people()).unwrap();
        assert_eq!(
            doc["content"][0]["content"],
            json!([link("https://medium.com/@Jonas/post")])
        );
        // A document's import keeps its words as they are.
        assert_eq!(
            import("https://a.example").unwrap()["content"][0]["content"],
            json!([text("https://a.example")])
        );
    }

    #[test]
    fn what_is_typed_keeps_its_lines() {
        // In a plain text box a new line is a new line: in a paragraph, in a list's item,
        // and in code, where it always was.
        let typed = "Hi both,\n\nOne\nTwo\n\n- a\n  b\n- c\n\n```\nx \\\ny\n```";
        let doc = typed_to_rich_text(typed, &[]).unwrap();
        assert_eq!(doc["content"][1]["content"][1]["type"], "hardBreak");
        assert_eq!(to_typed(&doc, &|_| None), typed);
        // As Markdown the break is written out, and read back as the same document.
        let markdown = to_markdown(&doc, &|_| None);
        assert!(markdown.contains("One\\\nTwo"), "{markdown}");
        assert_eq!(to_rich_text(&markdown, &[]).unwrap(), doc);
        // Read as Markdown, a new line in a paragraph is a space.
        let plain = to_rich_text("One\nTwo", &[]).unwrap();
        assert_eq!(plain["content"][0]["content"][0]["text"], "One Two");
    }

    #[test]
    fn loose_lists_and_tables_keep_the_format_rules() {
        // Each list item starts with a paragraph, and a table's cells hold blocks.
        for markdown in [
            "- \n- b",
            "1. ```\n   x\n   ```",
            "- - nested first",
            "| h |\n| - |\n|  |",
            "> - a\n>\n>   b",
        ] {
            convert(markdown);
        }
    }

    #[test]
    fn an_address_with_a_bracket_it_does_not_close_reads_back() {
        // Found by the property test below: the address runs to the control character, so it
        // holds a bracket it doesn't close.
        let text = "https://x0y(https://x\u{7f}yhttps://x)y";
        let doc = to_rich_text(text, &[]).unwrap();
        let back = to_markdown(&doc, &|_| None);
        assert_eq!(to_rich_text(&back, &[]).unwrap(), doc, "{back}");
        let doc = typed_to_rich_text(text, &[]).unwrap();
        assert_eq!(
            typed_to_rich_text(&to_typed(&doc, &|_| None), &[]).unwrap(),
            doc
        );
        // And a link written with brackets and a backslash in its address keeps them.
        let doc = to_rich_text("[a](https://a.example/x_\\(y\\)\\\\z)", &[]).unwrap();
        let back = to_markdown(&doc, &|_| None);
        assert_eq!(to_rich_text(&back, &[]).unwrap(), doc, "{back}");
    }

    proptest! {
        /// Whatever the model writes becomes a valid document, round trips through Markdown to
        /// the same document, or is refused; it never panics.
        #[test]
        fn any_text_makes_a_valid_document_or_an_error(
            text in "([-#*_~`>@|!\\\\\\[\\]()0-9. \n]|Jonas|Weber|Platform|team|https://x.y|é|👍){0,80}"
        ) {
            match to_rich_text(&text, &people()) {
                Ok(doc) => {
                    prop_assert!(rich_text::validate(&doc).is_ok());
                    let back = to_markdown(&doc, &|_| None);
                    let again = to_rich_text(&back, &people());
                    prop_assert!(again.is_ok(), "{back:?} from {text:?}");
                }
                Err(MarkdownError::Empty | MarkdownError::Invalid(_)) => {}
            }
            // And the same of what a person types, where a new line is a line break.
            match typed_to_rich_text(&text, &people()) {
                Ok(doc) => {
                    prop_assert!(rich_text::validate(&doc).is_ok());
                    let back = to_typed(&doc, &|_| None);
                    let again = typed_to_rich_text(&back, &people());
                    prop_assert!(again.is_ok(), "{back:?} from {text:?}");
                }
                Err(MarkdownError::Empty | MarkdownError::Invalid(_)) => {}
            }
        }
    }
}
