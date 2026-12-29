//! Reads a DOCX package's main document as Scribant Rich Text. See the module above.

use std::collections::HashMap;

use scribant_model::rich_text;
use serde_json::{Value, json};
use uuid::Uuid;

use super::xml::{El, Ns};
use super::{DocxError, Image, Imported, MAX_IMAGES, Package, image_type};
use crate::markdown::{allowed_link, mention_link};

/// The paragraph style the writer gives the paragraph a cell must end with after a table,
/// which is not the document's.
pub(super) const CELL_END_STYLE: &str = "ColdlineCellEnd";

/// The prefix of the tags of the content controls the writer puts around quotes, lists and
/// code blocks.
pub(super) const TAG: &str = "coldline:";

/// Reads the package's main document.
pub(super) fn document(package: &mut Package<'_>) -> Result<Imported, DocxError> {
    let main = relationships(package, "")?
        .of_kind("officeDocument")
        .unwrap_or_else(|| "word/document.xml".to_owned());
    let root = package
        .xml(&main)?
        .ok_or_else(|| DocxError::Malformed("it has no document part".into()))?;
    if !root.is(Ns::W, "document") {
        return Err(DocxError::Malformed(
            "its main part is not a document".into(),
        ));
    }
    let rels = relationships(package, &main)?;
    let styles = match rels.of_kind("styles") {
        Some(part) => package.xml(&part)?.map(|r| Styles::read(&r)),
        None => None,
    }
    .unwrap_or_default();
    let numbering = match rels.of_kind("numbering") {
        Some(part) => package.xml(&part)?.map(|r| Numbering::read(&r)),
        None => None,
    }
    .unwrap_or_default();
    let body = root
        .child(Ns::W, "body")
        .ok_or_else(|| DocxError::Malformed("its document has no body".into()))?;
    let mut reader = Reader {
        package,
        rels,
        styles,
        numbering,
        images: Vec::new(),
        placed: HashMap::new(),
    };
    let mut content = reader.blocks(body, false)?;
    if content.is_empty() {
        content.push(json!({ "type": "paragraph" }));
    }
    let doc = json!({ "type": "doc", "content": content });
    let (content, ..) = rich_text::validate_document(&doc).map_err(|errors| {
        DocxError::Invalid(
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; "),
        )
    })?;
    // An image left out of the document checked is not returned.
    let used = content.to_string();
    let images = reader
        .images
        .into_iter()
        .filter(|i| used.contains(&i.placeholder.to_string()))
        .collect();
    Ok(Imported { content, images })
}

/// A part's relationships, by id.
#[derive(Default)]
struct Rels(HashMap<String, Rel>);

struct Rel {
    /// The last part of its type, such as `styles` or `hyperlink`.
    kind: String,
    /// A part's name in the package, or an external address as written.
    target: String,
    external: bool,
}

impl Rels {
    fn of_kind(&self, kind: &str) -> Option<String> {
        let mut found: Vec<&Rel> = self
            .0
            .values()
            .filter(|r| r.kind == kind && !r.external)
            .collect();
        found.sort_by(|a, b| a.target.cmp(&b.target));
        found.first().map(|r| r.target.clone())
    }

    fn get(&self, id: &str) -> Option<&Rel> {
        self.0.get(id)
    }
}

/// The relationships of `part` (the package itself for `""`), with internal targets made part
/// names.
fn relationships(package: &mut Package<'_>, part: &str) -> Result<Rels, DocxError> {
    let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
    let name = if dir.is_empty() {
        format!("_rels/{file}.rels")
    } else {
        format!("{dir}/_rels/{file}.rels")
    };
    let Some(root) = package.xml(&name)? else {
        return Ok(Rels::default());
    };
    let mut rels = HashMap::new();
    for rel in root.elements().filter(|e| e.is(Ns::Rels, "Relationship")) {
        let (Some(id), Some(kind), Some(target)) = (
            rel.attr(Ns::None, "Id"),
            rel.attr(Ns::None, "Type"),
            rel.attr(Ns::None, "Target"),
        ) else {
            continue;
        };
        let external = rel
            .attr(Ns::None, "TargetMode")
            .is_some_and(|m| m.eq_ignore_ascii_case("External"));
        let target = if external {
            target.to_owned()
        } else {
            resolve(dir, target)
        };
        rels.insert(
            id.to_owned(),
            Rel {
                kind: kind.rsplit('/').next().unwrap_or_default().to_owned(),
                target,
                external,
            },
        );
    }
    Ok(Rels(rels))
}

/// A target relative to the folder `dir`, as a part name.
fn resolve(dir: &str, target: &str) -> String {
    let joined = match target.strip_prefix('/') {
        Some(absolute) => absolute.to_owned(),
        None if dir.is_empty() => target.to_owned(),
        None => format!("{dir}/{target}"),
    };
    let mut parts: Vec<&str> = Vec::new();
    for segment in joined.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

/// What a paragraph is, from its style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Normal,
    Heading(u8),
    Quote,
    Code,
    Rule,
    /// The writer's paragraph after a table that ends a cell, which is not read.
    End,
}

#[derive(Default)]
struct Style {
    /// Lower case.
    name: String,
    based_on: Option<String>,
    outline: Option<u8>,
    numbering: Option<(String, u8)>,
    monospace: bool,
}

#[derive(Default)]
struct Styles(HashMap<String, Style>);

impl Styles {
    fn read(root: &El) -> Self {
        let mut styles = HashMap::new();
        for style in root.elements().filter(|e| e.is(Ns::W, "style")) {
            let Some(id) = style.attr(Ns::W, "styleId") else {
                continue;
            };
            let ppr = style.child(Ns::W, "pPr");
            styles.insert(
                id.to_owned(),
                Style {
                    name: style
                        .child(Ns::W, "name")
                        .and_then(El::val)
                        .unwrap_or_default()
                        .to_lowercase(),
                    based_on: style
                        .child(Ns::W, "basedOn")
                        .and_then(El::val)
                        .map(str::to_owned),
                    outline: ppr
                        .and_then(|p| p.child(Ns::W, "outlineLvl"))
                        .and_then(El::val)
                        .and_then(|v| v.parse().ok()),
                    numbering: ppr.and_then(numbering_of),
                    monospace: style
                        .child(Ns::W, "rPr")
                        .is_some_and(|r| monospace(Some(r))),
                },
            );
        }
        Self(styles)
    }

    /// A style and those it is based on, nearest first.
    fn chain<'s>(&'s self, id: &'s str) -> impl Iterator<Item = (&'s str, &'s Style)> {
        let mut next = Some(id);
        std::iter::from_fn(move || {
            let id = next?;
            let style = self.0.get(id)?;
            next = style.based_on.as_deref();
            Some((id, style))
        })
        .take(16)
    }

    fn kind(&self, id: &str) -> Kind {
        if id == CELL_END_STYLE {
            return Kind::End;
        }
        for (id, style) in self.chain(id) {
            let name = style.name.as_str();
            if let Some(n) = name
                .strip_prefix("heading ")
                .and_then(|n| n.parse::<u8>().ok())
            {
                return Kind::Heading(n.clamp(1, 3));
            }
            match name {
                "title" => return Kind::Heading(1),
                "quote" | "intense quote" | "block text" => return Kind::Quote,
                "code" | "source code" | "html preformatted" => return Kind::Code,
                "horizontal rule" => return Kind::Rule,
                _ => {}
            }
            if id.eq_ignore_ascii_case("Code") {
                return Kind::Code;
            }
            if let Some(level) = style.outline.filter(|l| *l < 9) {
                return Kind::Heading((level + 1).min(3));
            }
        }
        Kind::Normal
    }

    fn numbering(&self, id: &str) -> Option<(String, u8)> {
        self.chain(id)
            .find_map(|(_, s)| s.numbering.clone())
            .filter(|(id, _)| id != "0")
    }

    /// The marks a character style gives: bold, italic and code.
    fn marks(&self, id: &str) -> (bool, bool, bool) {
        let (mut bold, mut italic, mut code) = (false, false, false);
        for (_, style) in self.chain(id) {
            match style.name.as_str() {
                "strong" => bold = true,
                "emphasis" => italic = true,
                "code char" | "verbatim char" | "html code" | "source code char" => code = true,
                _ => {}
            }
            code |= style.monospace;
        }
        (bold, italic, code)
    }
}

/// A paragraph's numbering, from `w:numPr`. Numbering `0` says there is none, overriding
/// a style's.
fn numbering_of(ppr: &El) -> Option<(String, u8)> {
    let num = ppr.child(Ns::W, "numPr")?;
    let id = num.child(Ns::W, "numId").and_then(El::val)?;
    let level = num
        .child(Ns::W, "ilvl")
        .and_then(El::val)
        .and_then(|v| v.parse::<u8>().ok())
        .unwrap_or(0)
        .min(8);
    Some((id.to_owned(), level))
}

/// How far paragraph properties set the text in, in twentieths of a point.
fn indent_of(ppr: &El) -> Option<u32> {
    let ind = ppr.child(Ns::W, "ind")?;
    let left = ind
        .attr(Ns::W, "left")
        .or_else(|| ind.attr(Ns::W, "start"))?;
    Some(u32::try_from(left.parse::<i64>().ok()?.max(0)).unwrap_or(u32::MAX))
}

/// Whether run properties give a fixed-width font, as code is set in.
fn monospace(rpr: Option<&El>) -> bool {
    const FONTS: [&str; 14] = [
        "courier new",
        "courier",
        "consolas",
        "menlo",
        "monaco",
        "sf mono",
        "liberation mono",
        "dejavu sans mono",
        "source code pro",
        "cascadia code",
        "cascadia mono",
        "fira code",
        "lucida console",
        "jetbrains mono",
    ];
    rpr.and_then(|r| r.child(Ns::W, "rFonts"))
        .and_then(|f| f.attr(Ns::W, "ascii").or_else(|| f.attr(Ns::W, "hAnsi")))
        .is_some_and(|font| FONTS.contains(&font.to_lowercase().as_str()))
}

/// A level of a list's numbering: whether it is numbered, its first number, and how far its
/// text is set in.
#[derive(Clone, Copy)]
struct Level {
    ordered: bool,
    start: u64,
    indent: Option<u32>,
}

/// Lists' numbering: whether each level is numbered, and where it starts.
#[derive(Default)]
struct Numbering {
    abstracts: HashMap<String, HashMap<u8, Level>>,
    nums: HashMap<String, (String, HashMap<u8, u64>)>,
}

impl Numbering {
    fn read(root: &El) -> Self {
        let mut numbering = Self::default();
        for abs in root.elements().filter(|e| e.is(Ns::W, "abstractNum")) {
            let Some(id) = abs.attr(Ns::W, "abstractNumId") else {
                continue;
            };
            let mut levels = HashMap::new();
            for lvl in abs.elements().filter(|e| e.is(Ns::W, "lvl")) {
                let Some(level) = lvl.attr(Ns::W, "ilvl").and_then(|v| v.parse().ok()) else {
                    continue;
                };
                let format = lvl
                    .child(Ns::W, "numFmt")
                    .and_then(El::val)
                    .unwrap_or("decimal");
                let start = lvl
                    .child(Ns::W, "start")
                    .and_then(El::val)
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(1);
                let indent = lvl.child(Ns::W, "pPr").and_then(indent_of);
                levels.insert(
                    level,
                    Level {
                        ordered: !matches!(format, "bullet" | "none"),
                        start,
                        indent,
                    },
                );
            }
            numbering.abstracts.insert(id.to_owned(), levels);
        }
        for num in root.elements().filter(|e| e.is(Ns::W, "num")) {
            let (Some(id), Some(abs)) = (
                num.attr(Ns::W, "numId"),
                num.child(Ns::W, "abstractNumId").and_then(El::val),
            ) else {
                continue;
            };
            let mut starts = HashMap::new();
            for over in num.elements().filter(|e| e.is(Ns::W, "lvlOverride")) {
                if let (Some(level), Some(start)) = (
                    over.attr(Ns::W, "ilvl").and_then(|v| v.parse().ok()),
                    over.child(Ns::W, "startOverride")
                        .and_then(El::val)
                        .and_then(|v| v.parse().ok()),
                ) {
                    starts.insert(level, start);
                }
            }
            numbering
                .nums
                .insert(id.to_owned(), (abs.to_owned(), starts));
        }
        numbering
    }

    /// How far a list's text is set in at `level`, if it says.
    fn indent(&self, id: &str, level: u8) -> Option<u32> {
        let (abs, _) = self.nums.get(id)?;
        self.abstracts.get(abs)?.get(&level)?.indent
    }

    /// Whether a list is numbered at `level`, and its first number.
    fn kind(&self, id: &str, level: u8) -> (bool, u64) {
        let Some((abs, starts)) = self.nums.get(id) else {
            return (false, 1);
        };
        let (ordered, start) = self
            .abstracts
            .get(abs)
            .and_then(|l| l.get(&level))
            .map_or((false, 1), |l| (l.ordered, l.start));
        (
            ordered,
            starts
                .get(&level)
                .copied()
                .unwrap_or(start)
                .clamp(1, rich_text::MAX_START),
        )
    }
}

/// A paragraph read, before it is placed.
struct Para {
    kind: Kind,
    numbering: Option<(String, u8)>,
    /// How far it is set in, in twentieths of a point, if it says.
    indent: Option<u32>,
    content: Vec<Value>,
    /// A code paragraph's text.
    code: String,
}

impl Para {
    fn paragraph(self) -> Value {
        paragraph(self.content)
    }

    fn block(self) -> Value {
        match self.kind {
            Kind::Heading(level) => {
                let mut node = json!({ "type": "heading", "attrs": { "level": level } });
                if !self.content.is_empty() {
                    node["content"] = Value::Array(self.content);
                }
                node
            }
            Kind::Rule => json!({ "type": "horizontalRule" }),
            Kind::Code => code_block(None, &self.code),
            Kind::Normal | Kind::Quote | Kind::End => self.paragraph(),
        }
    }
}

fn paragraph(content: Vec<Value>) -> Value {
    let mut node = json!({ "type": "paragraph" });
    if !content.is_empty() {
        node["content"] = Value::Array(content);
    }
    node
}

fn code_block(language: Option<&str>, text: &str) -> Value {
    let content = if text.is_empty() {
        json!([])
    } else {
        json!([{ "type": "text", "text": text }])
    };
    json!({ "type": "codeBlock", "attrs": { "language": language }, "content": content })
}

/// What a container holds, before quotes, code and lists made elsewhere are put together.
enum Item {
    Para(Para),
    Block(Value),
}

/// The marks on a run.
#[derive(Default, Clone)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "one flag for each mark, as a run's properties have"
)]
struct Marks {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    code: bool,
    hidden: bool,
}

/// A field in a paragraph, such as a hyperlink Word keeps as one.
#[derive(Default)]
struct Field {
    instruction: String,
    /// Past its instruction, in the text it shows.
    showing: bool,
    link: Option<String>,
}

/// A paragraph's inline content, as it is read.
#[derive(Default)]
struct Inline {
    out: Vec<Value>,
    fields: Vec<Field>,
}

impl Inline {
    /// Whether what is read now shows: it is in no field's instruction.
    fn showing(&self) -> bool {
        self.fields.iter().all(|f| f.showing)
    }

    fn link<'a>(&'a self, link: Option<&'a str>) -> Option<&'a str> {
        link.or_else(|| self.fields.iter().rev().find_map(|f| f.link.as_deref()))
    }

    fn text(&mut self, words: &str, marks: &Marks, link: Option<&str>) {
        if words.is_empty() || marks.hidden || !self.showing() {
            return;
        }
        let link = self.link(link).map(str::to_owned);
        // Code goes with no other mark; a link matters more.
        let mut list: Vec<Value> = Vec::new();
        if let Some(href) = &link {
            list.push(json!({ "type": "link", "attrs": { "href": href } }));
        }
        if marks.code && link.is_none() {
            list.push(json!({ "type": "code" }));
        } else {
            for (on, name) in [
                (marks.bold, "bold"),
                (marks.italic, "italic"),
                (marks.underline, "underline"),
                (marks.strike, "strike"),
            ] {
                if on {
                    list.push(json!({ "type": name }));
                }
            }
        }
        if let Some(last) = self.out.last_mut()
            && last["type"] == "text"
            && last
                .get("marks")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice)
                == list.as_slice()
            && let Some(Value::String(before)) = last.get_mut("text")
        {
            before.push_str(words);
            return;
        }
        let mut node = json!({ "type": "text", "text": words });
        if !list.is_empty() {
            node["marks"] = Value::Array(list);
        }
        self.out.push(node);
    }

    fn node(&mut self, node: Value) {
        if self.showing() {
            self.out.push(node);
        }
    }
}

/// Whether a toggle property is on: present, and not set off.
fn on(el: Option<&El>) -> bool {
    el.is_some_and(|e| !matches!(e.val(), Some("0" | "false" | "off" | "none")))
}

/// The address a `HYPERLINK` field goes to, if the format allows it.
fn field_link(instruction: &str) -> Option<String> {
    let rest = instruction.trim();
    let rest = rest
        .get(..9)
        .filter(|w| w.eq_ignore_ascii_case("HYPERLINK"))
        .map(|_| &rest[9..])?;
    let mut words = rest.split_whitespace().peekable();
    // `\l` names a place in the document, which is not a link the format holds.
    if rest.split_whitespace().any(|w| w == "\\l") {
        return None;
    }
    let address = if let Some(quoted) = rest.trim_start().strip_prefix('"') {
        quoted.split('"').next()?.to_owned()
    } else {
        words.find(|w| !w.starts_with('\\'))?.to_owned()
    };
    allowed_link(&address).then_some(address)
}

struct Reader<'p, 'b> {
    package: &'p mut Package<'b>,
    rels: Rels,
    styles: Styles,
    numbering: Numbering,
    images: Vec<Image>,
    /// Each image read, by its part, so one shown twice is one file.
    placed: HashMap<String, Uuid>,
}

impl Reader<'_, '_> {
    /// A container's blocks. `ours` inside the writer's content controls, where structure
    /// comes from them and styles are only looks.
    fn blocks(&mut self, container: &El, ours: bool) -> Result<Vec<Value>, DocxError> {
        let items = self.items(container)?;
        Ok(self.group(items, ours))
    }

    fn items(&mut self, container: &El) -> Result<Vec<Item>, DocxError> {
        let mut items = Vec::new();
        for el in container.elements() {
            match (el.ns, el.name.as_str()) {
                (Some(Ns::W), "p") => {
                    let para = self.paragraph(el)?;
                    if para.kind != Kind::End {
                        items.push(Item::Para(para));
                    }
                }
                (Some(Ns::W), "tbl") => {
                    if let Some(table) = self.table(el)? {
                        items.push(Item::Block(table));
                    }
                }
                (Some(Ns::W), "sdt") => {
                    let Some(content) = el.child(Ns::W, "sdtContent") else {
                        continue;
                    };
                    let tag = el
                        .child(Ns::W, "sdtPr")
                        .and_then(|p| p.child(Ns::W, "tag"))
                        .and_then(El::val)
                        .filter(|t| t.starts_with(TAG));
                    match tag {
                        Some(tag) => match self.structured(tag, content)? {
                            Some(block) => items.push(Item::Block(block)),
                            None => items.extend(self.items(content)?),
                        },
                        None => items.extend(self.items(content)?),
                    }
                }
                (Some(Ns::W), "customXml" | "ins" | "moveTo") => {
                    items.extend(self.items(el)?);
                }
                (Some(Ns::Mc), "AlternateContent") => {
                    if let Some(choice) = alternative(el) {
                        items.extend(self.items(choice)?);
                    }
                }
                _ => {}
            }
        }
        Ok(items)
    }

    /// Puts together the quotes, code and lists of documents made elsewhere, by their styles
    /// and numbering; in the writer's content controls, each paragraph is what it is.
    fn group(&self, items: Vec<Item>, ours: bool) -> Vec<Value> {
        let mut out = Vec::new();
        let mut lists = Lists::default();
        let mut quote: Vec<Value> = Vec::new();
        let mut code: Option<Vec<String>> = None;
        let flush =
            |out: &mut Vec<Value>, quote: &mut Vec<Value>, code: &mut Option<Vec<String>>| {
                if !quote.is_empty() {
                    out.push(json!({ "type": "blockquote", "content": std::mem::take(quote) }));
                }
                if let Some(lines) = code.take() {
                    out.push(code_block(None, &lines.join("\n")));
                }
            };
        for item in items {
            match item {
                Item::Para(p)
                    if !ours && p.numbering.is_some() && !matches!(p.kind, Kind::Heading(_)) =>
                {
                    flush(&mut out, &mut quote, &mut code);
                    lists.add(p, &self.numbering);
                }
                Item::Para(p) => {
                    // A plain paragraph set in under a list item, as Word makes one, is the
                    // item's.
                    let p = match p {
                        p if !ours && p.kind == Kind::Normal => match lists.continued(p) {
                            Ok(()) => continue,
                            Err(p) => p,
                        },
                        p => p,
                    };
                    lists.finish(&mut out);
                    match p.kind {
                        Kind::Quote if !ours => {
                            if let Some(lines) = code.take() {
                                out.push(code_block(None, &lines.join("\n")));
                            }
                            quote.push(p.paragraph());
                        }
                        Kind::Code if !ours => {
                            if !quote.is_empty() {
                                out.push(json!({ "type": "blockquote", "content": std::mem::take(&mut quote) }));
                            }
                            code.get_or_insert_with(Vec::new).push(p.code);
                        }
                        _ => {
                            flush(&mut out, &mut quote, &mut code);
                            out.push(p.block());
                        }
                    }
                }
                Item::Block(block) => {
                    lists.finish(&mut out);
                    flush(&mut out, &mut quote, &mut code);
                    out.push(block);
                }
            }
        }
        lists.finish(&mut out);
        flush(&mut out, &mut quote, &mut code);
        out
    }

    /// A quote, list or code block the writer put in a content control.
    fn structured(&mut self, tag: &str, content: &El) -> Result<Option<Value>, DocxError> {
        let name = &tag[TAG.len()..];
        Ok(Some(match name {
            "blockquote" => {
                let mut inner = self.blocks(content, true)?;
                if inner.is_empty() {
                    inner.push(json!({ "type": "paragraph" }));
                }
                json!({ "type": "blockquote", "content": inner })
            }
            "bulletList" | "orderedList" => self.list(name, content)?,
            _ if name == "codeBlock" || name.starts_with("codeBlock:") => {
                let language = name.strip_prefix("codeBlock:").filter(|l| {
                    !l.is_empty() && l.chars().count() <= rich_text::MAX_LANGUAGE_CHARS
                });
                let mut lines = Vec::new();
                for p in content.elements().filter(|e| e.is(Ns::W, "p")) {
                    let mut text = String::new();
                    code_text(p, &mut text);
                    lines.push(text);
                }
                code_block(language, &lines.join("\n"))
            }
            _ => return Ok(None),
        }))
    }

    /// A list the writer put in a content control: each numbered paragraph starts an item,
    /// and what follows it until the next is the item's.
    fn list(&mut self, kind: &str, content: &El) -> Result<Value, DocxError> {
        let mut items: Vec<(Value, Vec<Item>)> = Vec::new();
        let mut start = None;
        for item in self.items(content)? {
            match item {
                Item::Para(p) if p.numbering.is_some() => {
                    if start.is_none()
                        && let Some((id, level)) = &p.numbering
                    {
                        start = Some(self.numbering.kind(id, *level).1);
                    }
                    items.push((paragraph(p.content), Vec::new()));
                }
                other => {
                    if items.is_empty() {
                        items.push((json!({ "type": "paragraph" }), Vec::new()));
                    }
                    if let Some((_, rest)) = items.last_mut() {
                        rest.push(other);
                    }
                }
            }
        }
        if items.is_empty() {
            items.push((json!({ "type": "paragraph" }), Vec::new()));
        }
        let content: Vec<Value> = items
            .into_iter()
            .map(|(first, rest)| {
                let mut blocks = vec![first];
                blocks.extend(self.group(rest, true));
                json!({ "type": "listItem", "content": blocks })
            })
            .collect();
        Ok(if kind == "orderedList" {
            json!({ "type": "orderedList", "attrs": { "start": start.unwrap_or(1) }, "content": content })
        } else {
            json!({ "type": "bulletList", "content": content })
        })
    }

    fn paragraph(&mut self, p: &El) -> Result<Para, DocxError> {
        let ppr = p.child(Ns::W, "pPr");
        let style = ppr.and_then(|p| p.child(Ns::W, "pStyle")).and_then(El::val);
        let mut kind = style.map_or(Kind::Normal, |s| self.styles.kind(s));
        if kind == Kind::Normal
            && let Some(level) = ppr
                .and_then(|p| p.child(Ns::W, "outlineLvl"))
                .and_then(El::val)
                .and_then(|v| v.parse::<u8>().ok())
                .filter(|l| *l < 9)
        {
            kind = Kind::Heading((level + 1).min(3));
        }
        let numbering = match ppr.and_then(numbering_of) {
            Some((id, _)) if id == "0" => None,
            Some(direct) => Some(direct),
            None => style.and_then(|s| self.styles.numbering(s)),
        };
        let mut para = Para {
            kind,
            numbering,
            indent: ppr.and_then(indent_of),
            content: Vec::new(),
            code: String::new(),
        };
        if kind == Kind::Code {
            code_text(p, &mut para.code);
        } else if kind != Kind::End {
            let mut inline = Inline::default();
            self.inline(p, None, &mut inline)?;
            para.content = inline.out;
            // An empty paragraph with a border, as Word makes of `---`, is a rule.
            let bordered = ppr.and_then(|p| p.child(Ns::W, "pBdr")).is_some_and(|b| {
                b.child(Ns::W, "bottom").is_some() || b.child(Ns::W, "top").is_some()
            });
            if kind == Kind::Normal && para.content.is_empty() && bordered {
                para.kind = Kind::Rule;
            }
        }
        Ok(para)
    }

    fn inline(&mut self, el: &El, link: Option<&str>, st: &mut Inline) -> Result<(), DocxError> {
        for child in el.elements() {
            match (child.ns, child.name.as_str()) {
                (Some(Ns::W), "r") => self.run(child, link, st)?,
                (Some(Ns::W), "hyperlink") => {
                    let target = child
                        .attr(Ns::R, "id")
                        .and_then(|id| self.rels.get(id))
                        .filter(|r| r.external)
                        .map(|r| r.target.clone());
                    if let Some((kind, id)) = target.as_deref().and_then(mention_link) {
                        let mut words = String::new();
                        plain_text(child, &mut words);
                        let label = words.trim();
                        let label = label.strip_prefix('@').unwrap_or(label).trim();
                        let label = if label.is_empty() { kind } else { label };
                        let label: String =
                            label.chars().take(rich_text::MAX_LABEL_CHARS).collect();
                        st.node(json!({ "type": "mention", "attrs": { "kind": kind, "id": id, "label": label } }));
                    } else {
                        let href = target.filter(|t| allowed_link(t));
                        self.inline(child, href.as_deref().or(link), st)?;
                    }
                }
                (Some(Ns::W), "fldSimple") => {
                    let href = child.attr(Ns::W, "instr").and_then(field_link);
                    self.inline(child, href.as_deref().or(link), st)?;
                }
                (Some(Ns::W), "sdt") => {
                    if let Some(content) = child.child(Ns::W, "sdtContent") {
                        self.inline(content, link, st)?;
                    }
                }
                (Some(Ns::W), "ins" | "moveTo" | "smartTag" | "customXml" | "bdo" | "dir") => {
                    self.inline(child, link, st)?;
                }
                (Some(Ns::Mc), "AlternateContent") => {
                    if let Some(choice) = alternative(child) {
                        self.inline(choice, link, st)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn marks(&self, rpr: Option<&El>) -> Marks {
        let Some(rpr) = rpr else {
            return Marks::default();
        };
        let (bold, italic, code) = rpr
            .child(Ns::W, "rStyle")
            .and_then(El::val)
            .map_or((false, false, false), |s| self.styles.marks(s));
        Marks {
            bold: bold || on(rpr.child(Ns::W, "b")),
            italic: italic || on(rpr.child(Ns::W, "i")),
            underline: on(rpr.child(Ns::W, "u")),
            strike: on(rpr.child(Ns::W, "strike")) || on(rpr.child(Ns::W, "dstrike")),
            code: code || monospace(Some(rpr)),
            hidden: on(rpr.child(Ns::W, "vanish")),
        }
    }

    fn run(&mut self, r: &El, link: Option<&str>, st: &mut Inline) -> Result<(), DocxError> {
        let marks = self.marks(r.child(Ns::W, "rPr"));
        for c in r.elements() {
            match (c.ns, c.name.as_str()) {
                (Some(Ns::W), "fldChar") => match c.attr(Ns::W, "fldCharType") {
                    Some("begin") => st.fields.push(Field::default()),
                    Some("separate") => {
                        if let Some(field) = st.fields.last_mut() {
                            field.showing = true;
                            field.link = field_link(&field.instruction);
                        }
                    }
                    Some("end") => {
                        st.fields.pop();
                    }
                    _ => {}
                },
                (Some(Ns::W), "instrText") => {
                    if let Some(field) = st.fields.last_mut()
                        && !field.showing
                        && field.instruction.len() < 4096
                    {
                        field.instruction.push_str(&c.text());
                    }
                }
                (Some(Ns::W), "t") => st.text(&c.text(), &marks, link),
                (Some(Ns::W), "tab") => st.text("\t", &marks, link),
                (Some(Ns::W), "noBreakHyphen") => st.text("\u{2011}", &marks, link),
                (Some(Ns::W), "br") => {
                    if c.attr(Ns::W, "type").is_none_or(|t| t == "textWrapping") && !marks.hidden {
                        st.node(json!({ "type": "hardBreak" }));
                    }
                }
                (Some(Ns::W), "cr") => {
                    if !marks.hidden {
                        st.node(json!({ "type": "hardBreak" }));
                    }
                }
                (Some(Ns::W), "drawing") => {
                    if !marks.hidden {
                        self.drawing(c, st)?;
                    }
                }
                (Some(Ns::Mc), "AlternateContent") => {
                    if let Some(drawing) = alternative(c).and_then(|a| a.find(Ns::W, "drawing")) {
                        self.drawing(drawing, st)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn drawing(&mut self, drawing: &El, st: &mut Inline) -> Result<(), DocxError> {
        let alt: String = drawing
            .find(Ns::Wp, "docPr")
            .and_then(|d| d.attr(Ns::None, "descr"))
            .unwrap_or_default()
            .chars()
            .take(rich_text::MAX_LABEL_CHARS)
            .collect();
        let target = drawing
            .find(Ns::A, "blip")
            .and_then(|b| b.attr(Ns::R, "embed"))
            .and_then(|id| self.rels.get(id))
            .filter(|r| !r.external)
            .map(|r| r.target.clone());
        let file = match target {
            Some(target) => match self.placed.get(&target) {
                Some(id) => Some(*id),
                None => self.image(&target)?,
            },
            None => None,
        };
        match file {
            Some(file) => st.node(
                json!({ "type": "image", "attrs": { "file": file.to_string(), "alt": alt } }),
            ),
            // An image that cannot be shown keeps its description.
            None => st.text(&alt, &Marks::default(), None),
        }
        Ok(())
    }

    /// Reads an image part, if it is one that can be shown.
    fn image(&mut self, target: &str) -> Result<Option<Uuid>, DocxError> {
        if self.images.len() >= MAX_IMAGES {
            return Ok(None);
        }
        let Some(bytes) = self.package.image(target)? else {
            return Ok(None);
        };
        let Some(media_type) = image_type(&bytes) else {
            return Ok(None);
        };
        let placeholder = Uuid::now_v7();
        self.placed.insert(target.to_owned(), placeholder);
        self.images.push(Image {
            placeholder,
            media_type,
            name: target.rsplit('/').next().unwrap_or(target).to_owned(),
            bytes,
        });
        Ok(Some(placeholder))
    }

    fn table(&mut self, table: &El) -> Result<Option<Value>, DocxError> {
        let mut rows: Vec<Vec<Value>> = Vec::new();
        // The cell a vertical merge started in, by the grid column it starts at.
        let mut merges: HashMap<usize, (usize, usize)> = HashMap::new();
        for tr in table.elements().filter(|e| e.is(Ns::W, "tr")) {
            let row_props = tr.child(Ns::W, "trPr");
            let header_row = on(row_props.and_then(|p| p.child(Ns::W, "tblHeader")));
            let mut column = row_props
                .and_then(|p| p.child(Ns::W, "gridBefore"))
                .and_then(El::val)
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0)
                .min(64);
            let mut cells = Vec::new();
            for tc in tr.elements().filter(|e| e.is(Ns::W, "tc")) {
                let cell_props = tc.child(Ns::W, "tcPr");
                let span = cell_props
                    .and_then(|p| p.child(Ns::W, "gridSpan"))
                    .and_then(El::val)
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(1)
                    .clamp(1, rich_text::MAX_SPAN);
                let merge = cell_props
                    .and_then(|p| p.child(Ns::W, "vMerge"))
                    .map(|m| m.val());
                if matches!(merge, Some(None | Some("continue")))
                    && let Some(&(row, cell)) = merges.get(&column)
                    && let Some(origin) = rows.get_mut(row).and_then(|r| r.get_mut(cell))
                {
                    let span_now = origin["attrs"]["rowspan"].as_u64().unwrap_or(1);
                    origin["attrs"]["rowspan"] =
                        Value::from((span_now + 1).min(rich_text::MAX_SPAN));
                    column += usize::try_from(span).unwrap_or(1);
                    continue;
                }
                let header = header_row
                    || cell_props
                        .and_then(|p| p.child(Ns::W, "cnfStyle"))
                        .is_some_and(header_style);
                let mut content = self.blocks(tc, false)?;
                if content.is_empty() {
                    content.push(json!({ "type": "paragraph" }));
                }
                if merge == Some(Some("restart")) {
                    merges.insert(column, (rows.len(), cells.len()));
                } else {
                    merges.remove(&column);
                }
                cells.push(json!({
                    "type": if header { "tableHeader" } else { "tableCell" },
                    "attrs": { "colspan": span, "rowspan": 1 },
                    "content": content,
                }));
                column += usize::try_from(span).unwrap_or(1);
            }
            if !cells.is_empty() {
                rows.push(cells);
            }
        }
        if rows.is_empty() {
            return Ok(None);
        }
        Ok(Some(json!({
            "type": "table",
            "content": rows.into_iter().map(|cells| json!({ "type": "tableRow", "content": cells })).collect::<Vec<_>>(),
        })))
    }
}

/// Whether a cell's conditional formatting marks it as its table's first row or column.
fn header_style(cnf: &El) -> bool {
    let flag = |name: &str| {
        on(Some(cnf))
            && cnf
                .attr(Ns::W, name)
                .is_some_and(|v| v == "1" || v == "true")
    };
    let bits = cnf.val().unwrap_or_default().as_bytes();
    flag("firstRow")
        || flag("firstColumn")
        || bits.first() == Some(&b'1')
        || bits.get(2) == Some(&b'1')
}

/// The content of `mc:AlternateContent` to read: the first choice, or the fallback.
fn alternative(el: &El) -> Option<&El> {
    el.child(Ns::Mc, "Choice")
        .or_else(|| el.child(Ns::Mc, "Fallback"))
}

/// A code paragraph's text: its words, tabs and line breaks, without what tracked changes
/// take out.
fn code_text(el: &El, out: &mut String) {
    for c in el.elements() {
        match (c.ns, c.name.as_str()) {
            (Some(Ns::W), "t") => out.push_str(&c.text()),
            (Some(Ns::W), "tab") => out.push('\t'),
            (Some(Ns::W), "br" | "cr") => out.push('\n'),
            (Some(Ns::W), "del" | "moveFrom" | "pPr" | "rPr" | "instrText") => {}
            _ => code_text(c, out),
        }
    }
}

/// The words in an element, as for a mention's label.
fn plain_text(el: &El, out: &mut String) {
    for c in el.elements() {
        if c.is(Ns::W, "t") {
            out.push_str(&c.text());
        } else if !c.is(Ns::W, "del") && !c.is(Ns::W, "instrText") {
            plain_text(c, out);
        }
    }
}

/// The lists of a document made elsewhere, built from numbered paragraphs.
#[derive(Default)]
struct Lists {
    open: Vec<OpenList>,
    done: Vec<Value>,
    /// The items numbered so far by each numbering and level: Word goes on counting where a
    /// list is split by other paragraphs.
    counted: HashMap<(String, u8), u64>,
}

struct OpenList {
    level: u8,
    ordered: bool,
    start: u64,
    /// How far its items' text is set in.
    indent: u32,
    items: Vec<Vec<Value>>,
}

impl Lists {
    fn add(&mut self, para: Para, numbering: &Numbering) {
        let Some((id, level)) = para.numbering.clone() else {
            return;
        };
        let (ordered, first) = numbering.kind(&id, level);
        let indent = para
            .indent
            .or_else(|| numbering.indent(&id, level))
            .unwrap_or(720 * (u32::from(level) + 1));
        // An item at a level starts the levels under it again.
        self.counted
            .retain(|(other, l), _| *other != id || *l <= level);
        let counted = self.counted.entry((id, level)).or_insert(0);
        let start = first.saturating_add(*counted).min(rich_text::MAX_START);
        *counted += 1;
        while self
            .open
            .last()
            .is_some_and(|top| top.level > level || (top.level == level && top.ordered != ordered))
        {
            self.close();
        }
        if self.open.last().is_none_or(|top| top.level < level) {
            self.open.push(OpenList {
                level,
                ordered,
                start,
                indent,
                items: Vec::new(),
            });
        }
        if let Some(top) = self.open.last_mut() {
            top.items.push(vec![para.paragraph()]);
        }
    }

    /// Adds a paragraph to the item it is set in under, if any; otherwise gives it back.
    fn continued(&mut self, para: Para) -> Result<(), Para> {
        let Some(indent) = para.indent.filter(|i| *i > 0) else {
            return Err(para);
        };
        let Some(depth) = self.open.iter().rposition(|l| l.indent <= indent) else {
            return Err(para);
        };
        while self.open.len() > depth + 1 {
            self.close();
        }
        match self.open.last_mut().and_then(|l| l.items.last_mut()) {
            Some(item) => {
                item.push(para.block());
                Ok(())
            }
            None => Err(para),
        }
    }

    fn close(&mut self) {
        let Some(list) = self.open.pop() else {
            return;
        };
        let items: Vec<Value> = list
            .items
            .into_iter()
            .map(|blocks| json!({ "type": "listItem", "content": blocks }))
            .collect();
        let value = if list.ordered {
            json!({ "type": "orderedList", "attrs": { "start": list.start }, "content": items })
        } else {
            json!({ "type": "bulletList", "content": items })
        };
        match self.open.last_mut() {
            Some(parent) => {
                if parent.items.is_empty() {
                    parent.items.push(vec![json!({ "type": "paragraph" })]);
                }
                if let Some(last) = parent.items.last_mut() {
                    last.push(value);
                }
            }
            None => self.done.push(value),
        }
    }

    fn finish(&mut self, out: &mut Vec<Value>) {
        while !self.open.is_empty() {
            self.close();
        }
        out.append(&mut self.done);
    }
}
