//! Scribant Rich Text: the document format of message and mail bodies (spec 8.1, decision 0027).
//!
//! A rich-text value is a Tiptap (ProseMirror) document as JSON, the format Spike 3 chose for
//! the editor (decision 0013). This module is its one definition on the Rust side: the server
//! and the client core both check documents here, and the editor's schema in the client is
//! tested against it (decision 0027).
//!
//! The format allows exactly these nodes, with these attributes and content:
//!
//! | Node | Attributes | Content |
//! | --- | --- | --- |
//! | `doc` | none | one or more blocks |
//! | `paragraph` | none | inline content |
//! | `heading` | `level`: 1 to 3, default 1 | inline content |
//! | `blockquote` | none | one or more blocks |
//! | `bulletList` | none | one or more `listItem` |
//! | `orderedList` | `start`: 1 to a billion, default 1 | one or more `listItem` |
//! | `listItem` | none | a `paragraph`, then any blocks |
//! | `codeBlock` | `language`: a short name or null | plain text, without marks |
//! | `horizontalRule` | none | nothing |
//! | `table` | none | one or more `tableRow` |
//! | `tableRow` | none | one or more `tableCell` or `tableHeader` |
//! | `tableCell`, `tableHeader` | `colspan`, `rowspan`: 1 to 50, default 1 | one or more blocks |
//! | `text` | `text`, `marks` | inline |
//! | `hardBreak` | none | inline, nothing inside |
//! | `mention` | `kind`, `id`, `label` | inline, nothing inside |
//! | `image` | `file`, `alt` | inline, nothing inside |
//!
//! Marks on text: `bold`, `italic`, `underline`, `strike`, `code`, and `link` with an `href`.
//! Each appears at most once on a text, and `code` goes with no other mark, as in Tiptap. A link
//! goes to `https://`, `http://` or `mailto:`, or to a Scribant object as `coldline:<id>`.
//!
//! A mention names a user or group (`kind` `user` or `group`, with its `id`), or everyone online
//! (`here`) or every member (`channel`), which have no `id`. Its `label` is the name as it was
//! written; clients show the current name. An image shows a file object by its id.
//!
//! The document is returned in canonical form: attributes at their defaults are written out,
//! ids are written in one form, and nothing else is kept. Mentioned principals, linked objects and image files are
//! returned as references, which the store checks the writer can see (spec 4.5).

use serde_json::{Map, Value, json};

use crate::ids::{ObjectId, PrincipalId};
use crate::validate::{FieldError, Reference};

/// The most characters a collaborative document's content may hold when it is imported,
/// exported or made from a template (decision 0111): about 600 pages.
pub const MAX_DOCUMENT_CHARS: u64 = 2_000_000;

/// The most nodes a collaborative document's content may hold when it is imported, exported
/// or made from a template.
pub const MAX_DOCUMENT_NODES: usize = 400_000;

/// The most characters a rich-text value may hold (spec 5.13, 8.1). Longer content becomes a
/// document. Each mention, image and hard break counts as one.
pub const MAX_RICH_TEXT_CHARS: u64 = 40_000;

/// How deeply nodes may nest, counting the text inside: quotes in lists in tables, and so on.
pub const MAX_DEPTH: usize = 32;

/// The most nodes a document may hold, which bounds the work of checking it.
pub const MAX_NODES: usize = 20_000;

/// The most characters in a link's address.
pub const MAX_HREF_CHARS: usize = 2_000;

/// The most characters in a mention's label or an image's alternative text.
pub const MAX_LABEL_CHARS: usize = 1_000;

/// The most characters in a code block's language name.
pub const MAX_LANGUAGE_CHARS: usize = 40;

/// The most columns or rows a table cell may span.
pub const MAX_SPAN: u64 = 50;

/// The largest number an ordered list may start from.
pub const MAX_START: u64 = 1_000_000_000;

/// Who a mention notifies (spec 8.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mentioned {
    /// One person or group.
    Principal(PrincipalId),
    /// Members of the conversation who are online.
    Here,
    /// Every member of the conversation.
    Channel,
}

/// What a valid document contains that others need: its mentions, for notifications (spec
/// 8.6), and its length.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Summary {
    /// Each mention, once, in the order first written.
    pub mentions: Vec<Mentioned>,
    /// Its length in characters, as counted against [`MAX_RICH_TEXT_CHARS`].
    pub chars: u64,
}

/// Where a node may go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Block,
    Inline,
    /// Inside a list: list items only.
    ListItem,
    /// Inside a table: rows only.
    Row,
    /// Inside a row: cells only.
    Cell,
    /// Inside a code block: unmarked text only.
    Code,
}

struct Checker<'a> {
    errors: &'a mut Vec<FieldError>,
    refs: &'a mut Vec<Reference>,
    summary: Summary,
    nodes: usize,
    max_nodes: usize,
    too_many: bool,
}

/// Checks a rich-text value of at most `max` characters, at `path` in a body, and returns it in
/// canonical form with its summary. Problems go to `errors`; references to `refs`.
pub(crate) fn check(
    value: &Value,
    max: u64,
    path: &str,
    errors: &mut Vec<FieldError>,
    refs: &mut Vec<Reference>,
) -> (Value, Summary) {
    let mut checker = Checker {
        errors,
        refs,
        summary: Summary::default(),
        nodes: 0,
        max_nodes: if max > MAX_RICH_TEXT_CHARS {
            MAX_DOCUMENT_NODES
        } else {
            MAX_NODES
        },
        too_many: false,
    };
    let canonical = checker.doc(value, path);
    let chars = checker.summary.chars;
    if chars > max {
        checker.error(
            path,
            format!("must be at most {max} characters long; it is {chars}"),
        );
    }
    (canonical, checker.summary)
}

/// Checks a whole rich-text document on its own, as the client core does before sending it.
///
/// # Errors
/// Every problem found, each with its path inside the document.
pub fn validate(value: &Value) -> Result<(Value, Summary, Vec<Reference>), Vec<FieldError>> {
    let (mut errors, mut refs) = (Vec::new(), Vec::new());
    let (canonical, summary) = check(value, MAX_RICH_TEXT_CHARS, "doc", &mut errors, &mut refs);
    if errors.is_empty() {
        Ok((canonical, summary, refs))
    } else {
        Err(errors)
    }
}

/// Checks the content of a collaborative document (spec 8.4), as import, export and templates
/// read it (decision 0111): the same format, with room for a long document, up to
/// [`MAX_DOCUMENT_CHARS`] characters and [`MAX_DOCUMENT_NODES`] nodes.
///
/// # Errors
/// Every problem found, each with its path inside the document.
pub fn validate_document(
    value: &Value,
) -> Result<(Value, Summary, Vec<Reference>), Vec<FieldError>> {
    let (mut errors, mut refs) = (Vec::new(), Vec::new());
    let (canonical, summary) = check(value, MAX_DOCUMENT_CHARS, "doc", &mut errors, &mut refs);
    if errors.is_empty() {
        Ok((canonical, summary, refs))
    } else {
        Err(errors)
    }
}

/// The plain text of a valid document: blocks on their own lines, mentions and images as their
/// labels. For search (spec 6.4) and notifications, which show text, never formatting.
#[must_use]
pub fn plain_text(doc: &Value) -> String {
    let mut out = String::new();
    write_plain(doc, &mut out);
    out.truncate(out.trim_end().len());
    out
}

/// A document of plain `text`, such as mail from outside (decision 0098): a paragraph for each
/// run of lines between blank ones, its lines kept apart by hard breaks. Text past the format's
/// limits is left out, the cut made at a character, and the second value says whether any was.
/// Hard breaks and the ends of paragraphs count as characters, as [`validate`] counts them.
/// Control characters other than line ends and tabs are dropped.
#[must_use]
pub fn from_plain(text: &str) -> (Value, bool) {
    // Each line is a text node and a hard break, and each paragraph one node more.
    let node_limit = MAX_NODES - 2;
    let mut chars = 0u64;
    let mut nodes = 1;
    let mut cut = false;
    let mut paragraphs: Vec<Value> = Vec::new();
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    'paragraphs: for block in text.split("\n\n") {
        let lines: Vec<String> = block
            .split('\n')
            .map(|line| {
                line.chars()
                    .filter(|c| *c == '\t' || !c.is_control())
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            })
            .collect();
        if lines.iter().all(String::is_empty) {
            continue;
        }
        // A paragraph counts a character for the line it ends.
        if chars + 1 >= MAX_RICH_TEXT_CHARS || nodes + 2 > node_limit {
            cut = true;
            break;
        }
        let mut content: Vec<Value> = Vec::new();
        nodes += 1;
        chars += 1;
        for line in lines {
            if !content.is_empty() {
                // A hard break counts as a character.
                if chars + 1 > MAX_RICH_TEXT_CHARS || nodes + 1 > node_limit {
                    cut = true;
                    if content.last().is_some_and(|n| n["type"] == "hardBreak") {
                        content.pop();
                    }
                    paragraphs.push(json!({ "type": "paragraph", "content": content }));
                    break 'paragraphs;
                }
                content.push(json!({ "type": "hardBreak" }));
                chars += 1;
                nodes += 1;
            }
            if line.is_empty() {
                continue;
            }
            let room = MAX_RICH_TEXT_CHARS.saturating_sub(chars);
            let len = line.chars().count() as u64;
            if nodes + 1 > node_limit || room == 0 {
                cut = true;
            } else if len > room {
                let kept: String = line
                    .chars()
                    .take(usize::try_from(room).unwrap_or(0))
                    .collect();
                content.push(json!({ "type": "text", "text": kept }));
                cut = true;
            } else {
                content.push(json!({ "type": "text", "text": line }));
                chars += len;
                nodes += 1;
                continue;
            }
            if content.last().is_some_and(|n| n["type"] == "hardBreak") {
                content.pop();
            }
            if !content.is_empty() {
                paragraphs.push(json!({ "type": "paragraph", "content": content }));
            }
            break 'paragraphs;
        }
        if content.last().is_some_and(|n| n["type"] == "hardBreak") {
            content.pop();
        }
        paragraphs.push(json!({ "type": "paragraph", "content": content }));
    }
    if paragraphs.is_empty() {
        paragraphs.push(json!({ "type": "paragraph" }));
    }
    (json!({ "type": "doc", "content": paragraphs }), cut)
}

fn write_plain(node: &Value, out: &mut String) {
    let kind = node.get("type").and_then(Value::as_str).unwrap_or("");
    let attr = |name: &str| {
        node.get("attrs")
            .and_then(|a| a.get(name))
            .and_then(Value::as_str)
            .unwrap_or("")
    };
    match kind {
        "text" => out.push_str(node.get("text").and_then(Value::as_str).unwrap_or("")),
        "hardBreak" => out.push('\n'),
        "mention" => {
            out.push('@');
            out.push_str(attr("label"));
        }
        "image" => out.push_str(attr("alt")),
        _ => {
            for child in node
                .get("content")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                write_plain(child, out);
            }
            let ends_line = matches!(
                kind,
                "paragraph" | "heading" | "codeBlock" | "tableCell" | "tableHeader"
            );
            if ends_line && !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
        }
    }
}

impl Checker<'_> {
    fn error(&mut self, path: &str, message: impl Into<String>) {
        self.errors.push(FieldError {
            path: path.to_owned(),
            message: message.into(),
        });
    }

    fn doc(&mut self, value: &Value, path: &str) -> Value {
        let Some(map) = value.as_object() else {
            self.error(path, "must be a rich-text document");
            return Value::Null;
        };
        if map.get("type").and_then(Value::as_str) != Some("doc") {
            self.error(path, "must be a rich-text document, of type `doc`");
            return Value::Null;
        }
        self.only_keys(map, &["type", "content"], path);
        let content = self.children(map, path, Place::Block, 0, true);
        json!({ "type": "doc", "content": content })
    }

    /// Refuses keys other than `allowed`.
    fn only_keys(&mut self, map: &Map<String, Value>, allowed: &[&str], path: &str) {
        for key in map.keys() {
            if !allowed.contains(&key.as_str()) {
                self.error(path, format!("`{key}` is not allowed here"));
            }
        }
    }

    /// Checks a node's `content` holds nodes for `place`, at least one if `required`.
    fn children(
        &mut self,
        map: &Map<String, Value>,
        path: &str,
        place: Place,
        depth: usize,
        required: bool,
    ) -> Vec<Value> {
        let items = match map.get("content") {
            None => &Vec::new(),
            Some(Value::Array(items)) => items,
            Some(_) => {
                self.error(path, "`content` must be a list of nodes");
                return Vec::new();
            }
        };
        if required && items.is_empty() {
            self.error(path, "must hold at least one node");
        }
        let mut out = Vec::with_capacity(items.len());
        for (i, item) in items.iter().enumerate() {
            let child_path = format!("{path}.content[{i}]");
            if let Some(node) = self.node(item, &child_path, place, depth) {
                out.push(node);
            }
            if self.too_many {
                break;
            }
        }
        out
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one arm per node type; splitting it would scatter the format's rules"
    )]
    fn node(&mut self, value: &Value, path: &str, place: Place, depth: usize) -> Option<Value> {
        self.nodes += 1;
        if self.nodes > self.max_nodes {
            self.too_many = true;
            let max_nodes = self.max_nodes;
            self.error(
                path,
                format!("a document may hold at most {max_nodes} nodes"),
            );
            return None;
        }
        if depth > MAX_DEPTH {
            self.error(path, format!("blocks may nest at most {MAX_DEPTH} deep"));
            return None;
        }
        let Some(map) = value.as_object() else {
            self.error(path, "must be a node");
            return None;
        };
        let Some(kind) = map.get("type").and_then(Value::as_str) else {
            self.error(path, "a node must have a `type`");
            return None;
        };
        let allowed_here = match place {
            Place::Block => matches!(
                kind,
                "paragraph"
                    | "heading"
                    | "blockquote"
                    | "bulletList"
                    | "orderedList"
                    | "codeBlock"
                    | "horizontalRule"
                    | "table"
            ),
            Place::Inline => matches!(kind, "text" | "hardBreak" | "mention" | "image"),
            Place::ListItem => kind == "listItem",
            Place::Row => kind == "tableRow",
            Place::Cell => matches!(kind, "tableCell" | "tableHeader"),
            Place::Code => kind == "text",
        };
        if !allowed_here {
            let known = matches!(
                kind,
                "paragraph"
                    | "heading"
                    | "blockquote"
                    | "bulletList"
                    | "orderedList"
                    | "listItem"
                    | "codeBlock"
                    | "horizontalRule"
                    | "table"
                    | "tableRow"
                    | "tableCell"
                    | "tableHeader"
                    | "text"
                    | "hardBreak"
                    | "mention"
                    | "image"
            );
            self.error(
                path,
                if known {
                    format!("a `{kind}` cannot go here")
                } else {
                    format!("`{kind}` is not a rich-text node")
                },
            );
            return None;
        }
        let deeper = depth + 1;
        Some(match kind {
            "paragraph" | "blockquote" | "bulletList" | "listItem" | "table" | "tableRow" => {
                self.only_keys(map, &["type", "content"], path);
                let content = match kind {
                    "paragraph" => self.children(map, path, Place::Inline, deeper, false),
                    "blockquote" => self.children(map, path, Place::Block, deeper, true),
                    "bulletList" => self.children(map, path, Place::ListItem, deeper, true),
                    "listItem" => {
                        let content = self.children(map, path, Place::Block, deeper, true);
                        if content
                            .first()
                            .is_some_and(|c| c.get("type") != Some(&json!("paragraph")))
                        {
                            self.error(path, "a list item must start with a paragraph");
                        }
                        content
                    }
                    "table" => self.children(map, path, Place::Row, deeper, true),
                    _ => self.children(map, path, Place::Cell, deeper, true),
                };
                self.close_block(kind);
                with_content(json!({ "type": kind }), content)
            }
            "heading" => {
                self.only_keys(map, &["type", "attrs", "content"], path);
                let attrs = self.attrs(map, path, &["level"]);
                let level = self.integer(&attrs, "level", path, 1, 3, 1);
                let content = self.children(map, path, Place::Inline, deeper, false);
                self.close_block(kind);
                with_content(
                    json!({ "type": "heading", "attrs": { "level": level } }),
                    content,
                )
            }
            "orderedList" => {
                self.only_keys(map, &["type", "attrs", "content"], path);
                let attrs = self.attrs(map, path, &["start"]);
                let start = self.integer(&attrs, "start", path, 1, MAX_START, 1);
                let content = self.children(map, path, Place::ListItem, deeper, true);
                with_content(
                    json!({ "type": "orderedList", "attrs": { "start": start } }),
                    content,
                )
            }
            "codeBlock" => {
                self.only_keys(map, &["type", "attrs", "content"], path);
                let attrs = self.attrs(map, path, &["language"]);
                let language = match attrs.get("language") {
                    None | Some(Value::Null) => Value::Null,
                    Some(Value::String(name))
                        if !name.is_empty()
                            && name.chars().count() <= MAX_LANGUAGE_CHARS
                            && name.chars().all(|c| {
                                c.is_ascii_alphanumeric()
                                    || matches!(c, '+' | '#' | '-' | '_' | '.')
                            }) =>
                    {
                        Value::String(name.clone())
                    }
                    Some(_) => {
                        self.error(
                            &format!("{path}.attrs.language"),
                            format!(
                                "must be a language name of up to {MAX_LANGUAGE_CHARS} letters, digits and `+#-_.`, or null"
                            ),
                        );
                        Value::Null
                    }
                };
                let content = self.children(map, path, Place::Code, deeper, false);
                self.close_block(kind);
                with_content(
                    json!({ "type": "codeBlock", "attrs": { "language": language } }),
                    content,
                )
            }
            "horizontalRule" => {
                self.only_keys(map, &["type"], path);
                json!({ "type": "horizontalRule" })
            }
            "tableCell" | "tableHeader" => {
                self.only_keys(map, &["type", "attrs", "content"], path);
                let attrs = self.attrs(map, path, &["colspan", "rowspan"]);
                let colspan = self.integer(&attrs, "colspan", path, 1, MAX_SPAN, 1);
                let rowspan = self.integer(&attrs, "rowspan", path, 1, MAX_SPAN, 1);
                let content = self.children(map, path, Place::Block, deeper, true);
                with_content(
                    json!({ "type": kind, "attrs": { "colspan": colspan, "rowspan": rowspan } }),
                    content,
                )
            }
            "text" => self.text(map, path, place == Place::Code)?,
            "hardBreak" => {
                self.only_keys(map, &["type"], path);
                self.summary.chars += 1;
                json!({ "type": "hardBreak" })
            }
            "mention" => self.mention(map, path)?,
            "image" => self.image(map, path)?,
            _ => return None,
        })
    }

    /// Counts the line a block ends, so that `chars` measures text much as people read it.
    fn close_block(&mut self, kind: &str) {
        if matches!(kind, "paragraph" | "heading" | "codeBlock") {
            self.summary.chars += 1;
        }
    }

    /// A node's `attrs`, refusing names other than `allowed`.
    fn attrs(
        &mut self,
        map: &Map<String, Value>,
        path: &str,
        allowed: &[&str],
    ) -> Map<String, Value> {
        match map.get("attrs") {
            None => Map::new(),
            Some(Value::Object(attrs)) => {
                for key in attrs.keys() {
                    if !allowed.contains(&key.as_str()) {
                        self.error(
                            &format!("{path}.attrs"),
                            format!("`{key}` is not an attribute of this node"),
                        );
                    }
                }
                attrs.clone()
            }
            Some(_) => {
                self.error(&format!("{path}.attrs"), "must be an object");
                Map::new()
            }
        }
    }

    /// An integer attribute from `min` to `max`, or `default` when missing or null.
    fn integer(
        &mut self,
        attrs: &Map<String, Value>,
        name: &str,
        path: &str,
        min: u64,
        max: u64,
        default: u64,
    ) -> Value {
        match attrs.get(name) {
            None | Some(Value::Null) => json!(default),
            Some(v) if v.as_u64().is_some_and(|n| (min..=max).contains(&n)) => v.clone(),
            Some(_) => {
                self.error(
                    &format!("{path}.attrs.{name}"),
                    format!("must be a whole number, {min} to {max}"),
                );
                Value::Null
            }
        }
    }

    fn text(&mut self, map: &Map<String, Value>, path: &str, code: bool) -> Option<Value> {
        self.only_keys(map, &["type", "text", "marks"], path);
        let Some(text) = map.get("text").and_then(Value::as_str) else {
            self.error(path, "a text node must have `text`");
            return None;
        };
        if text.is_empty() {
            self.error(path, "a text node cannot be empty");
            return None;
        }
        self.summary.chars += text.chars().count() as u64;
        let marks = match map.get("marks") {
            None => Vec::new(),
            Some(Value::Array(marks)) if code && !marks.is_empty() => {
                self.error(&format!("{path}.marks"), "code blocks hold plain text");
                Vec::new()
            }
            Some(Value::Array(marks)) => self.marks(marks, &format!("{path}.marks")),
            Some(_) => {
                self.error(&format!("{path}.marks"), "must be a list of marks");
                Vec::new()
            }
        };
        let mut node = json!({ "type": "text", "text": text });
        if !marks.is_empty() {
            node["marks"] = Value::Array(marks);
        }
        Some(node)
    }

    /// Marks, each kind at most once, in the order written. Tiptap writes them in its schema's
    /// order; keeping the writer's order keeps each mark's path the same in the canonical form.
    fn marks(&mut self, marks: &[Value], path: &str) -> Vec<Value> {
        const KINDS: [&str; 6] = ["link", "bold", "italic", "underline", "strike", "code"];
        let mut seen = [false; KINDS.len()];
        let mut found = Vec::with_capacity(marks.len());
        for (i, mark) in marks.iter().enumerate() {
            let mark_path = format!("{path}[{i}]");
            let Some(map) = mark.as_object() else {
                self.error(&mark_path, "must be a mark");
                continue;
            };
            let Some(kind) = map.get("type").and_then(Value::as_str) else {
                self.error(&mark_path, "a mark must have a `type`");
                continue;
            };
            let Some(slot) = KINDS.iter().position(|k| *k == kind) else {
                self.error(&mark_path, format!("`{kind}` is not a rich-text mark"));
                continue;
            };
            if seen[slot] {
                self.error(&mark_path, format!("`{kind}` is given twice"));
                continue;
            }
            seen[slot] = true;
            let checked = if kind == "link" {
                self.only_keys(map, &["type", "attrs"], &mark_path);
                let attrs = self.attrs(map, &mark_path, &["href"]);
                self.href(attrs.get("href"), &format!("{mark_path}.attrs.href"))
                    .map(|href| json!({ "type": "link", "attrs": { "href": href } }))
            } else {
                self.only_keys(map, &["type"], &mark_path);
                Some(json!({ "type": kind }))
            };
            found.extend(checked);
        }
        if found.len() > 1 && found.iter().any(|m| m["type"] == "code") {
            self.error(path, "`code` goes with no other mark");
        }
        found
    }

    /// A link's address: a web or mail address, or a Scribant object.
    fn href(&mut self, href: Option<&Value>, path: &str) -> Option<String> {
        let Some(href) = href.and_then(Value::as_str) else {
            self.error(path, "a link must have an `href`");
            return None;
        };
        if href.chars().count() > MAX_HREF_CHARS
            || href.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            self.error(
                path,
                format!("must be at most {MAX_HREF_CHARS} characters, without spaces"),
            );
            return None;
        }
        if let Some(id) = href.strip_prefix("coldline:") {
            let Ok(id) = uuid::Uuid::parse_str(id) else {
                self.error(
                    path,
                    "a Scribant link must be `coldline:` and an object's id",
                );
                return None;
            };
            let id = ObjectId::from_uuid(id);
            self.refs.push(Reference::Object {
                path: path.to_owned(),
                id,
                to: std::collections::BTreeSet::new(),
            });
            return Some(format!("coldline:{id}"));
        }
        let has_scheme = |scheme: &str| {
            href.len() > scheme.len()
                && href
                    .get(..scheme.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
        };
        if has_scheme("https://") || has_scheme("http://") || has_scheme("mailto:") {
            Some(href.to_owned())
        } else {
            self.error(
                path,
                "must be an https://, http:// or mailto: address, or coldline: and an object's id",
            );
            None
        }
    }

    fn mention(&mut self, map: &Map<String, Value>, path: &str) -> Option<Value> {
        self.only_keys(map, &["type", "attrs"], path);
        let attrs = self.attrs(map, path, &["kind", "id", "label"]);
        let label = match attrs.get("label").and_then(Value::as_str) {
            Some(label) if !label.is_empty() && label.chars().count() <= MAX_LABEL_CHARS => {
                label.to_owned()
            }
            _ => {
                self.error(
                    &format!("{path}.attrs.label"),
                    format!("must be the name mentioned, 1 to {MAX_LABEL_CHARS} characters"),
                );
                return None;
            }
        };
        let kind = attrs.get("kind").and_then(Value::as_str);
        let id = attrs.get("id").filter(|v| !v.is_null());
        let mentioned = match (kind, id) {
            (Some("user" | "group"), Some(id)) => {
                let Some(id) = id.as_str().and_then(|s| uuid::Uuid::parse_str(s).ok()) else {
                    self.error(&format!("{path}.attrs.id"), "must be a principal's id");
                    return None;
                };
                let id = PrincipalId::from_uuid(id);
                self.refs.push(Reference::Principal {
                    path: format!("{path}.attrs.id"),
                    id,
                    // A mention names someone in the org, never an outside address.
                    contacts: false,
                });
                Mentioned::Principal(id)
            }
            (Some("user" | "group"), None) => {
                self.error(
                    &format!("{path}.attrs.id"),
                    "a mention of a user or group needs its id",
                );
                return None;
            }
            (Some("here"), None) => Mentioned::Here,
            (Some("channel"), None) => Mentioned::Channel,
            (Some("here" | "channel"), Some(_)) => {
                self.error(
                    &format!("{path}.attrs.id"),
                    "`here` and `channel` mentions name no one",
                );
                return None;
            }
            _ => {
                self.error(
                    &format!("{path}.attrs.kind"),
                    "must be `user`, `group`, `here` or `channel`",
                );
                return None;
            }
        };
        if !self.summary.mentions.contains(&mentioned) {
            self.summary.mentions.push(mentioned);
        }
        self.summary.chars += 1;
        let kind = kind.unwrap_or_default();
        let id = match mentioned {
            Mentioned::Principal(id) => Value::String(id.to_string()),
            Mentioned::Here | Mentioned::Channel => Value::Null,
        };
        Some(json!({ "type": "mention", "attrs": { "kind": kind, "id": id, "label": label } }))
    }

    fn image(&mut self, map: &Map<String, Value>, path: &str) -> Option<Value> {
        self.only_keys(map, &["type", "attrs"], path);
        let attrs = self.attrs(map, path, &["file", "alt"]);
        let Some(file) = attrs
            .get("file")
            .and_then(Value::as_str)
            .and_then(|s| uuid::Uuid::parse_str(s).ok())
        else {
            self.error(&format!("{path}.attrs.file"), "must be a file object's id");
            return None;
        };
        let alt = match attrs.get("alt") {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(alt)) if alt.chars().count() <= MAX_LABEL_CHARS => alt.clone(),
            Some(_) => {
                self.error(
                    &format!("{path}.attrs.alt"),
                    format!("must be text of up to {MAX_LABEL_CHARS} characters"),
                );
                return None;
            }
        };
        let file = ObjectId::from_uuid(file);
        self.refs.push(Reference::File {
            path: format!("{path}.attrs.file"),
            id: file,
        });
        self.summary.chars += 1;
        Some(json!({ "type": "image", "attrs": { "file": file.to_string(), "alt": alt } }))
    }
}

/// Adds `content` to a node, leaving it out when empty, as ProseMirror writes it.
fn with_content(mut node: Value, content: Vec<Value>) -> Value {
    if !content.is_empty() {
        node["content"] = Value::Array(content);
    }
    node
}

#[cfg(test)]
#[allow(
    clippy::needless_pass_by_value,
    reason = "the helpers take documents built in place with `json!`"
)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn plain_text_becomes_paragraphs_with_hard_breaks_and_checks() {
        let (doc, cut) = from_plain("Hello,\r\nthere.\n\n\nSecond\u{7} paragraph.  \n\n");
        assert!(!cut);
        assert_eq!(
            doc,
            json!({ "type": "doc", "content": [
                { "type": "paragraph", "content": [
                    { "type": "text", "text": "Hello," },
                    { "type": "hardBreak" },
                    { "type": "text", "text": "there." }
                ] },
                { "type": "paragraph", "content": [
                    { "type": "text", "text": "Second paragraph." }
                ] }
            ] })
        );
        assert!(validate(&doc).is_ok());
        assert_eq!(plain_text(&doc), "Hello,\nthere.\nSecond paragraph.");
    }

    proptest! {
        #[test]
        fn any_plain_text_makes_a_valid_document(text in "(?s).{0,600}") {
            let (doc, cut) = from_plain(&text);
            prop_assert!(!cut);
            prop_assert!(validate(&doc).is_ok(), "{doc}");
        }
    }

    #[test]
    fn plain_text_past_the_limits_is_cut_and_still_valid() {
        let long = "é".repeat(usize::try_from(MAX_RICH_TEXT_CHARS).unwrap() + 10);
        let (doc, cut) = from_plain(&long);
        assert!(cut);
        assert!(validate(&doc).is_ok());
        let many = "x\n".repeat(MAX_NODES);
        let (doc, cut) = from_plain(&many);
        assert!(cut);
        assert!(validate(&doc).is_ok());
        let (empty, cut) = from_plain("\n\n");
        assert!(!cut);
        assert!(validate(&empty).is_ok());
    }

    const ADA: &str = "019a0000-0000-7000-8000-000000000001";
    const SPEC: &str = "019a0000-0000-7000-8000-000000000002";
    const PHOTO: &str = "019a0000-0000-7000-8000-000000000003";

    fn doc(content: Value) -> Value {
        json!({ "type": "doc", "content": content })
    }

    fn para(content: Value) -> Value {
        json!({ "type": "paragraph", "content": content })
    }

    fn text(s: &str) -> Value {
        json!({ "type": "text", "text": s })
    }

    fn marked(s: &str, marks: Value) -> Value {
        json!({ "type": "text", "text": s, "marks": marks })
    }

    /// Wraps inline content in a paragraph in a document.
    fn inline(content: Value) -> Value {
        doc(json!([para(content)]))
    }

    /// The messages for an invalid document, each with its path.
    fn refused(value: &Value) -> Vec<String> {
        validate(value)
            .expect_err("the document should be refused")
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    /// Asserts a document is refused with a message containing `needle`.
    fn refused_with(value: &Value, needle: &str) {
        let errors = refused(value);
        assert!(
            errors.iter().any(|e| e.contains(needle)),
            "expected `{needle}` in {errors:?}"
        );
    }

    /// A document with every node and mark.
    fn everything() -> Value {
        let cell =
            |kind: &str, s: &str| json!({ "type": kind, "content": [para(json!([text(s)]))] });
        doc(json!([
            { "type": "heading", "attrs": { "level": 2 }, "content": [text("Plan")] },
            para(json!([
                text("Hi "),
                { "type": "mention", "attrs": { "kind": "user", "id": ADA, "label": "Ada" } },
                text(", see "),
                marked("the spec", json!([{ "type": "link", "attrs": { "href": format!("coldline:{SPEC}") } }])),
                { "type": "hardBreak" },
                marked("bold", json!([{ "type": "italic" }, { "type": "bold" }])),
                marked("x", json!([{ "type": "underline" }, { "type": "strike" }])),
                marked("y()", json!([{ "type": "code" }])),
                marked("site", json!([{ "type": "link", "attrs": { "href": "https://example.com/a?b=c" } }])),
                { "type": "mention", "attrs": { "kind": "here", "label": "here" } },
                { "type": "image", "attrs": { "file": PHOTO, "alt": "A chart" } },
            ])),
            { "type": "blockquote", "content": [para(json!([text("quoted")]))] },
            { "type": "bulletList", "content": [
                { "type": "listItem", "content": [
                    para(json!([text("one")])),
                    { "type": "orderedList", "attrs": { "start": 3 }, "content": [
                        { "type": "listItem", "content": [para(json!([text("three")]))] },
                    ] },
                ] },
            ] },
            { "type": "codeBlock", "attrs": { "language": "rust" }, "content": [text("fn main() {}")] },
            { "type": "horizontalRule" },
            { "type": "table", "content": [
                { "type": "tableRow", "content": [cell("tableHeader", "Name"), cell("tableHeader", "Role")] },
                { "type": "tableRow", "content": [
                    cell("tableCell", "Ada"),
                    { "type": "tableCell", "attrs": { "colspan": 1, "rowspan": 2 }, "content": [para(json!([]))] },
                ] },
            ] },
            { "type": "paragraph" },
        ]))
    }

    #[test]
    fn accepts_every_node_and_mark() {
        let (canonical, summary, refs) = validate(&everything()).unwrap();
        assert_eq!(
            summary.mentions,
            [Mentioned::Principal(ADA.parse().unwrap()), Mentioned::Here]
        );
        let paths: Vec<_> = refs
            .iter()
            .map(|r| match r {
                Reference::Object { path, .. }
                | Reference::File { path, .. }
                | Reference::Principal { path, .. } => path.as_str(),
            })
            .collect();
        assert_eq!(
            paths,
            [
                "doc.content[1].content[1].attrs.id",
                "doc.content[1].content[3].marks[0].attrs.href",
                "doc.content[1].content[10].attrs.file",
            ]
        );
        assert!(
            matches!(&refs[1], Reference::Object { id, to, .. } if id.to_string() == SPEC && to.is_empty())
        );
        assert!(matches!(&refs[2], Reference::File { id, .. } if id.to_string() == PHOTO));
        // Checking the canonical form again changes nothing.
        let (again, summary_again, refs_again) = validate(&canonical).unwrap();
        assert_eq!(again, canonical);
        assert_eq!(summary_again, summary);
        assert_eq!(refs_again, refs);
    }

    #[test]
    fn writes_out_defaults() {
        let (canonical, ..) = validate(&doc(json!([
            { "type": "heading", "content": [text("H")] },
            { "type": "orderedList", "content": [{ "type": "listItem", "content": [para(json!([]))] }] },
            { "type": "codeBlock" },
            { "type": "table", "content": [{ "type": "tableRow", "content": [
                { "type": "tableCell", "content": [{ "type": "paragraph" }] },
            ] }] },
            para(json!([marked("b", json!([{ "type": "italic" }, { "type": "bold" }]))])),
            para(json!([{ "type": "mention", "attrs": { "kind": "channel", "label": "channel" } }])),
            para(json!([{ "type": "image", "attrs": { "file": PHOTO } }])),
        ])))
        .unwrap();
        let content = &canonical["content"];
        assert_eq!(content[0]["attrs"], json!({ "level": 1 }));
        assert_eq!(content[1]["attrs"], json!({ "start": 1 }));
        assert_eq!(
            content[1]["content"][0]["content"][0],
            json!({ "type": "paragraph" })
        );
        assert_eq!(
            content[2],
            json!({ "type": "codeBlock", "attrs": { "language": null } })
        );
        assert_eq!(
            content[3]["content"][0]["content"][0]["attrs"],
            json!({ "colspan": 1, "rowspan": 1 })
        );
        assert_eq!(
            content[4]["content"][0]["marks"],
            json!([{ "type": "italic" }, { "type": "bold" }])
        );
        assert_eq!(
            content[5]["content"][0]["attrs"],
            json!({ "kind": "channel", "id": null, "label": "channel" })
        );
        assert_eq!(
            content[6]["content"][0]["attrs"],
            json!({ "file": PHOTO, "alt": "" })
        );
    }

    #[test]
    fn writes_ids_in_one_form() {
        let braced = format!("{{{}}}", ADA.to_uppercase());
        let (canonical, _, refs) = validate(&inline(json!([
            { "type": "mention", "attrs": { "kind": "user", "id": braced, "label": "Ada" } },
        ])))
        .unwrap();
        assert_eq!(canonical["content"][0]["content"][0]["attrs"]["id"], ADA);
        assert!(matches!(refs[0], Reference::Principal { id, .. } if id.to_string() == ADA));
    }

    #[test]
    fn refuses_what_is_not_a_document() {
        refused_with(&json!("hello"), "must be a rich-text document");
        refused_with(&json!({ "type": "paragraph" }), "of type `doc`");
        refused_with(&doc(json!([])), "at least one node");
        refused_with(&json!({ "type": "doc", "content": "x" }), "list of nodes");
        refused_with(
            &json!({ "type": "doc", "content": [para(json!([]))], "version": 2 }),
            "`version` is not allowed",
        );
    }

    #[test]
    fn refuses_unknown_nodes_and_keys() {
        refused_with(
            &doc(json!([{ "type": "iframe" }])),
            "`iframe` is not a rich-text node",
        );
        refused_with(&doc(json!([{ "content": [] }])), "must have a `type`");
        refused_with(&doc(json!([42])), "must be a node");
        refused_with(
            &doc(json!([{ "type": "paragraph", "attrs": { "textAlign": "left" } }])),
            "`attrs` is not allowed",
        );
        refused_with(
            &doc(json!([{ "type": "heading", "attrs": { "level": 1, "id": "x" } }])),
            "`id` is not an attribute",
        );
        refused_with(
            &doc(json!([{ "type": "heading", "attrs": "big" }])),
            "doc.content[0].attrs: must be an object",
        );
        refused_with(
            &doc(json!([{ "type": "horizontalRule", "content": [] }])),
            "`content` is not allowed",
        );
        refused_with(
            &inline(json!([{ "type": "text", "text": "a", "style": "x" }])),
            "`style`",
        );
    }

    #[test]
    fn refuses_nodes_in_the_wrong_place() {
        refused_with(&doc(json!([text("loose")])), "a `text` cannot go here");
        refused_with(
            &inline(json!([para(json!([]))])),
            "a `paragraph` cannot go here",
        );
        refused_with(
            &doc(json!([{ "type": "bulletList", "content": [para(json!([]))] }])),
            "doc.content[0].content[0]: a `paragraph` cannot go here",
        );
        refused_with(
            &doc(json!([{ "type": "listItem", "content": [para(json!([]))] }])),
            "a `listItem` cannot go here",
        );
        refused_with(
            &doc(json!([{ "type": "table", "content": [para(json!([]))] }])),
            "cannot go here",
        );
        refused_with(
            &doc(
                json!([{ "type": "table", "content": [{ "type": "tableRow", "content": [para(json!([]))] }] }]),
            ),
            "cannot go here",
        );
        refused_with(
            &doc(json!([{ "type": "tableCell", "content": [para(json!([]))] }])),
            "cannot go here",
        );
        refused_with(
            &doc(json!([{ "type": "codeBlock", "content": [{ "type": "hardBreak" }] }])),
            "a `hardBreak` cannot go here",
        );
    }

    #[test]
    fn refuses_empty_containers() {
        for kind in [
            "blockquote",
            "bulletList",
            "orderedList",
            "listItem",
            "table",
        ] {
            let value = if kind == "listItem" {
                doc(json!([{ "type": "bulletList", "content": [{ "type": kind }] }]))
            } else {
                doc(json!([{ "type": kind, "content": [] }]))
            };
            refused_with(&value, "at least one node");
        }
        refused_with(
            &doc(
                json!([{ "type": "table", "content": [{ "type": "tableRow", "content": [{ "type": "tableCell" }] }] }]),
            ),
            "at least one node",
        );
    }

    #[test]
    fn a_list_item_starts_with_a_paragraph() {
        let item = json!({ "type": "listItem", "content": [{ "type": "blockquote", "content": [para(json!([]))] }] });
        refused_with(
            &doc(json!([{ "type": "bulletList", "content": [item] }])),
            "a list item must start with a paragraph",
        );
    }

    #[test]
    fn refuses_bad_attributes() {
        for level in [json!(0), json!(4), json!("2"), json!(1.5), json!(-1)] {
            refused_with(
                &doc(json!([{ "type": "heading", "attrs": { "level": level } }])),
                "attrs.level: must be a whole number, 1 to 3",
            );
        }
        let list = |start: Value| {
            doc(
                json!([{ "type": "orderedList", "attrs": { "start": start }, "content": [
            { "type": "listItem", "content": [para(json!([]))] },
        ] }]),
            )
        };
        refused_with(&list(json!(0)), "attrs.start");
        refused_with(&list(json!(MAX_START + 1)), "attrs.start");
        assert!(validate(&list(json!(MAX_START))).is_ok());
        let cell = |span: Value| {
            doc(
                json!([{ "type": "table", "content": [{ "type": "tableRow", "content": [
            { "type": "tableHeader", "attrs": { "colspan": span }, "content": [para(json!([]))] },
        ] }] }]),
            )
        };
        refused_with(&cell(json!(0)), "attrs.colspan");
        refused_with(&cell(json!(MAX_SPAN + 1)), "attrs.colspan");
        assert!(validate(&cell(json!(MAX_SPAN))).is_ok());
        let code = |language: Value| {
            doc(json!([{ "type": "codeBlock", "attrs": { "language": language } }]))
        };
        for good in ["rust", "c++", "c#", "objective-c", "x_86", "js.erb"] {
            assert!(validate(&code(json!(good))).is_ok(), "{good}");
        }
        for bad in [
            json!(""),
            json!("a b"),
            json!("<script>"),
            json!("x".repeat(MAX_LANGUAGE_CHARS + 1)),
            json!(3),
        ] {
            refused_with(&code(bad), "attrs.language");
        }
    }

    #[test]
    fn code_blocks_hold_plain_text() {
        refused_with(
            &doc(
                json!([{ "type": "codeBlock", "content": [marked("x", json!([{ "type": "bold" }]))] }]),
            ),
            "code blocks hold plain text",
        );
        refused_with(
            &doc(
                json!([{ "type": "codeBlock", "content": [{ "type": "mention", "attrs": { "kind": "here", "label": "here" } }] }]),
            ),
            "cannot go here",
        );
    }

    #[test]
    fn refuses_bad_text() {
        refused_with(&inline(json!([{ "type": "text" }])), "must have `text`");
        refused_with(
            &inline(json!([{ "type": "text", "text": 5 }])),
            "must have `text`",
        );
        refused_with(&inline(json!([text("")])), "cannot be empty");
        refused_with(
            &inline(json!([{ "type": "text", "text": "a", "marks": "bold" }])),
            "list of marks",
        );
    }

    #[test]
    fn refuses_bad_marks() {
        refused_with(
            &inline(json!([marked("a", json!([{ "type": "highlight" }]))])),
            "`highlight` is not a rich-text mark",
        );
        refused_with(
            &inline(json!([marked(
                "a",
                json!([{ "type": "bold" }, { "type": "bold" }])
            )])),
            "`bold` is given twice",
        );
        refused_with(
            &inline(json!([marked("a", json!(["bold"]))])),
            "must be a mark",
        );
        refused_with(
            &inline(json!([marked("a", json!([{ "attrs": {} }]))])),
            "must have a `type`",
        );
        refused_with(
            &inline(json!([marked(
                "a",
                json!([{ "type": "bold", "attrs": {} }])
            )])),
            "`attrs` is not allowed",
        );
        refused_with(
            &inline(json!([marked(
                "a",
                json!([{ "type": "code" }, { "type": "bold" }])
            )])),
            "`code` goes with no other mark",
        );
        refused_with(
            &inline(json!([marked(
                "a",
                json!([{ "type": "link", "attrs": { "href": "https://a.b", "target": "_blank" } }])
            )])),
            "`target` is not an attribute",
        );
    }

    fn link(href: &str) -> Value {
        inline(json!([marked(
            "a",
            json!([{ "type": "link", "attrs": { "href": href } }])
        )]))
    }

    #[test]
    fn links_go_to_the_web_mail_or_scribant() {
        for good in [
            "https://example.com",
            "HTTP://example.com/x",
            "mailto:ada@example.com",
        ] {
            let (canonical, _, refs) = validate(&link(good)).unwrap();
            assert!(refs.is_empty());
            assert_eq!(
                canonical["content"][0]["content"][0]["marks"][0]["attrs"]["href"],
                good
            );
        }
        for bad in [
            "javascript:alert(1)",
            "JavaScript:alert(1)",
            "data:text/html,<b>",
            "vbscript:x",
            "file:///etc/passwd",
            "https:",
            "https://",
            "http:example.com",
            "mailto:",
            "//example.com",
            "example.com",
            "https://exa mple.com",
            "https://example.com/\n",
            "",
        ] {
            refused_with(&link(bad), "attrs.href");
        }
        refused_with(
            &link(&format!("https://{}", "a".repeat(MAX_HREF_CHARS))),
            "at most",
        );
        refused_with(
            &inline(json!([marked("a", json!([{ "type": "link" }]))])),
            "must have an `href`",
        );
    }

    #[test]
    fn a_scribant_link_refers_to_an_object() {
        let (_, _, refs) = validate(&link(&format!("coldline:{SPEC}"))).unwrap();
        assert!(matches!(&refs[..], [Reference::Object { id, .. }] if id.to_string() == SPEC));
        for bad in ["coldline:", "coldline:spec", "coldline:../x"] {
            refused_with(&link(bad), "an object's id");
        }
    }

    fn mention(attrs: Value) -> Value {
        inline(json!([{ "type": "mention", "attrs": attrs }]))
    }

    #[test]
    fn mentions_name_a_principal_or_the_room() {
        let group = "019a0000-0000-7000-8000-0000000000aa";
        let (_, summary, refs) = validate(&inline(json!([
            { "type": "mention", "attrs": { "kind": "group", "id": group, "label": "Design" } },
            { "type": "mention", "attrs": { "kind": "user", "id": ADA, "label": "Ada" } },
            { "type": "mention", "attrs": { "kind": "group", "id": group, "label": "Design" } },
            { "type": "mention", "attrs": { "kind": "channel", "id": null, "label": "channel" } },
        ])))
        .unwrap();
        assert_eq!(
            summary.mentions,
            [
                Mentioned::Principal(group.parse().unwrap()),
                Mentioned::Principal(ADA.parse().unwrap()),
                Mentioned::Channel,
            ]
        );
        // Every mention is a reference, so the store checks each one.
        assert_eq!(refs.len(), 3);
        refused_with(
            &mention(json!({ "kind": "user", "label": "Ada" })),
            "needs its id",
        );
        refused_with(
            &mention(json!({ "kind": "user", "id": "ada", "label": "Ada" })),
            "a principal's id",
        );
        refused_with(
            &mention(json!({ "kind": "user", "id": 7, "label": "Ada" })),
            "a principal's id",
        );
        refused_with(
            &mention(json!({ "kind": "here", "id": ADA, "label": "here" })),
            "name no one",
        );
        refused_with(
            &mention(json!({ "kind": "everyone", "label": "all" })),
            "attrs.kind",
        );
        refused_with(&mention(json!({ "id": ADA, "label": "Ada" })), "attrs.kind");
        refused_with(
            &mention(json!({ "kind": "user", "id": ADA })),
            "attrs.label",
        );
        refused_with(
            &mention(json!({ "kind": "user", "id": ADA, "label": "" })),
            "attrs.label",
        );
        refused_with(
            &mention(
                json!({ "kind": "user", "id": ADA, "label": "a".repeat(MAX_LABEL_CHARS + 1) }),
            ),
            "attrs.label",
        );
        refused_with(
            &inline(
                json!([{ "type": "mention", "attrs": { "kind": "here", "label": "here" }, "content": [] }]),
            ),
            "`content`",
        );
    }

    #[test]
    fn images_show_a_file() {
        let image = |attrs: Value| inline(json!([{ "type": "image", "attrs": attrs }]));
        refused_with(&image(json!({ "alt": "x" })), "a file object's id");
        refused_with(
            &image(json!({ "file": "https://evil.example/x.png" })),
            "a file object's id",
        );
        refused_with(
            &image(json!({ "file": PHOTO, "src": "https://evil.example/x.png" })),
            "`src` is not an attribute",
        );
        refused_with(&image(json!({ "file": PHOTO, "alt": 3 })), "attrs.alt");
        refused_with(
            &image(json!({ "file": PHOTO, "alt": "a".repeat(MAX_LABEL_CHARS + 1) })),
            "attrs.alt",
        );
    }

    #[test]
    fn counts_characters_against_the_cap() {
        // "ab" + "é" (one character, two bytes) + an emoji, plus one for the paragraph's end.
        let one = inline(json!([text("abé😀")]));
        assert_eq!(validate(&one).unwrap().1.chars, 5);
        // Each mention, image and hard break counts one.
        let mixed = inline(json!([
            text("hi"),
            { "type": "hardBreak" },
            { "type": "mention", "attrs": { "kind": "here", "label": "here" } },
            { "type": "image", "attrs": { "file": PHOTO, "alt": "long alt text" } },
        ]));
        assert_eq!(validate(&mixed).unwrap().1.chars, 6);
        let mut errors = Vec::new();
        check(&one, 4, "body", &mut errors, &mut Vec::new());
        assert_eq!(errors.len(), 1);
        assert_eq!(
            errors[0].to_string(),
            "body: must be at most 4 characters long; it is 5"
        );
        // The cap: 40,000 characters in all.
        let full = usize::try_from(MAX_RICH_TEXT_CHARS).unwrap() - 1;
        assert!(validate(&inline(json!([text(&"a".repeat(full))]))).is_ok());
        refused_with(
            &inline(json!([text(&"a".repeat(full + 1))])),
            "at most 40000 characters",
        );
    }

    #[test]
    fn limits_depth_and_size() {
        let mut deep = para(json!([text("bottom")]));
        for _ in 0..MAX_DEPTH {
            deep = json!({ "type": "blockquote", "content": [deep] });
        }
        refused_with(&doc(json!([deep])), "nest at most");
        let mut fits = para(json!([text("bottom")]));
        for _ in 0..MAX_DEPTH - 3 {
            fits = json!({ "type": "blockquote", "content": [fits] });
        }
        assert!(validate(&doc(json!([fits]))).is_ok());
        let many: Vec<Value> = (0..=MAX_NODES)
            .map(|_| json!({ "type": "horizontalRule" }))
            .collect();
        let errors = refused(&doc(Value::Array(many)));
        // Checking stops at the limit rather than reporting every node after it.
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("at most 20000 nodes"));
    }

    #[test]
    fn reports_every_problem_with_its_path() {
        let errors = refused(&doc(json!([
            { "type": "heading", "attrs": { "level": 9 } },
            para(json!([text("")])),
        ])));
        assert_eq!(
            errors,
            [
                "doc.content[0].attrs.level: must be a whole number, 1 to 3",
                "doc.content[1].content[0]: a text node cannot be empty",
            ]
        );
    }

    #[test]
    fn plain_text_puts_blocks_on_lines() {
        let (canonical, ..) = validate(&everything()).unwrap();
        assert_eq!(
            plain_text(&canonical),
            "Plan\nHi @Ada, see the spec\nboldxy()site@hereA chart\nquoted\none\nthree\nfn main() {}\nName\nRole\nAda"
        );
    }

    #[test]
    fn a_rich_text_field_checks_its_document() {
        let decl = crate::Manifest::parse(
            "[type.\"acme.note\"]\nversion = 1\n[type.\"acme.note\".fields]\nbody = { kind = \"rich_text\", max = 10, required = true }\n",
        )
        .unwrap()
        .types
        .remove(0);
        let body = json!({ "body": inline(json!([
            { "type": "mention", "attrs": { "kind": "user", "id": ADA, "label": "Ada" } },
            marked("x", json!([{ "type": "link", "attrs": { "href": format!("coldline:{SPEC}") } }])),
        ])) });
        let valid = crate::validate_body(&decl, &body).unwrap();
        assert_eq!(valid.references.len(), 2);
        assert!(
            matches!(&valid.references[0], Reference::Principal { path, .. } if path == "body.content[0].content[0].attrs.id")
        );
        let long = json!({ "body": inline(json!([text("eleven char")])) });
        let errors = crate::validate_body(&decl, &long).unwrap_err();
        assert!(
            errors
                .to_string()
                .contains("body: must be at most 10 characters")
        );
        let errors = crate::validate_body(&decl, &json!({ "body": "plain" })).unwrap_err();
        assert!(
            errors
                .to_string()
                .contains("body: must be a rich-text document")
        );
    }

    /// Valid inline content.
    fn inline_strategy() -> impl Strategy<Value = Value> {
        let marks = prop::sample::subsequence(vec!["bold", "italic", "underline", "strike"], 0..=4)
            .prop_flat_map(|marks| {
                (
                    Just(marks),
                    prop::option::of(prop_oneof![
                        Just("https://example.com".to_owned()),
                        Just("mailto:a@example.com".to_owned()),
                        Just(format!("coldline:{SPEC}")),
                    ]),
                )
            })
            .prop_map(|(marks, href)| {
                let mut out: Vec<Value> = marks.iter().map(|m| json!({ "type": m })).collect();
                if let Some(href) = href {
                    out.push(json!({ "type": "link", "attrs": { "href": href } }));
                }
                out
            });
        prop_oneof![
            4 => ("[a-zA-Z0-9 éß😀]{1,20}", marks).prop_map(|(s, marks)| {
                if marks.is_empty() { text(&s) } else { marked(&s, Value::Array(marks)) }
            }),
            1 => "[a-z]{1,8}".prop_map(|s| marked(&s, json!([{ "type": "code" }]))),
            1 => Just(json!({ "type": "hardBreak" })),
            1 => prop_oneof![
                Just(json!({ "kind": "user", "id": ADA, "label": "Ada" })),
                Just(json!({ "kind": "here", "label": "here" })),
                Just(json!({ "kind": "channel", "id": null, "label": "channel" })),
            ].prop_map(|attrs| json!({ "type": "mention", "attrs": attrs })),
            1 => "[a-z ]{0,10}".prop_map(|alt| json!({ "type": "image", "attrs": { "file": PHOTO, "alt": alt } })),
        ]
    }

    /// Valid blocks, nested a few levels.
    fn block_strategy() -> impl Strategy<Value = Value> {
        let leaf = prop_oneof![
            prop::collection::vec(inline_strategy(), 0..5).prop_map(|c| para(Value::Array(c))),
            (1u64..=3, prop::collection::vec(inline_strategy(), 0..3)).prop_map(
                |(level, c)| json!({ "type": "heading", "attrs": { "level": level }, "content": c })
            ),
            "[a-z(){} ]{1,30}"
                .prop_map(|code| json!({ "type": "codeBlock", "content": [text(&code)] })),
            Just(json!({ "type": "horizontalRule" })),
        ];
        leaf.prop_recursive(4, 40, 4, |inner| {
            let item = prop::collection::vec(inner.clone(), 0..3).prop_map(|rest| {
                let mut content = vec![para(json!([text("item")]))];
                content.extend(rest);
                json!({ "type": "listItem", "content": content })
            });
            let cell = prop::collection::vec(inner.clone(), 1..3)
                .prop_map(|c| json!({ "type": "tableCell", "content": c }));
            prop_oneof![
                prop::collection::vec(inner, 1..4)
                    .prop_map(|c| json!({ "type": "blockquote", "content": c })),
                prop::collection::vec(item.clone(), 1..4)
                    .prop_map(|c| json!({ "type": "bulletList", "content": c })),
                prop::collection::vec(item, 1..4)
                    .prop_map(|c| json!({ "type": "orderedList", "content": c })),
                prop::collection::vec(prop::collection::vec(cell, 1..3), 1..3).prop_map(|rows| {
                    let rows: Vec<Value> = rows
                        .into_iter()
                        .map(|cells| json!({ "type": "tableRow", "content": cells }))
                        .collect();
                    json!({ "type": "table", "content": rows })
                }),
            ]
        })
    }

    /// Any JSON, biased towards node-like objects so that mutations reach deep rules.
    fn json_strategy() -> impl Strategy<Value = Value> {
        let names = prop::sample::select(vec![
            "type",
            "content",
            "attrs",
            "text",
            "marks",
            "level",
            "href",
            "kind",
            "id",
            "label",
            "file",
            "paragraph",
            "doc",
            "mention",
            "link",
            "listItem",
            "codeBlock",
            "table",
        ]);
        let leaf = prop_oneof![
            Just(Value::Null),
            any::<bool>().prop_map(Value::from),
            any::<i64>().prop_map(Value::from),
            names.clone().prop_map(Value::from),
            Just(Value::from(ADA)),
            Just(Value::from("coldline:x")),
        ];
        leaf.prop_recursive(6, 64, 5, move |inner| {
            prop_oneof![
                prop::collection::vec(inner.clone(), 0..5).prop_map(Value::Array),
                prop::collection::btree_map(names.clone(), inner, 0..5).prop_map(
                    |m| Value::Object(m.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
                ),
            ]
        })
    }

    proptest! {
        #[test]
        fn accepts_any_well_formed_document(blocks in prop::collection::vec(block_strategy(), 1..6)) {
            let value = doc(Value::Array(blocks));
            let (canonical, summary, refs) = validate(&value).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
            let (again, summary_again, refs_again) = validate(&canonical).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
            prop_assert_eq!(&again, &canonical);
            prop_assert_eq!(summary_again, summary);
            prop_assert_eq!(refs_again, refs);
        }

        #[test]
        fn any_json_is_refused_cleanly_or_canonical(value in json_strategy()) {
            let wrapped = [value.clone(), doc(json!([value.clone()])), inline(json!([value]))];
            for value in wrapped {
                if let Ok((canonical, summary, refs)) = validate(&value) {
                    prop_assert_eq!(validate(&canonical).ok(), Some((canonical.clone(), summary, refs)));
                    let _ = plain_text(&canonical);
                }
            }
        }
    }
}
