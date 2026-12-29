//! Writes Scribant Rich Text as a DOCX package. See the module above.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

use serde_json::Value;
use zip::write::SimpleFileOptions;

use super::read::{CELL_END_STYLE, TAG};
use super::{DocxError, Picture};

/// The width text is set in: a US Letter page with one-inch margins, in twentieths of a point.
const TEXT_WIDTH: u32 = 9360;

/// How far each level of quote or list is set in.
const INDENT: u32 = 720;

/// The widest and tallest an image is shown, in EMU: the width of the text, and eight inches.
const MAX_IMAGE_WIDTH: u64 = 5_943_600;
const MAX_IMAGE_HEIGHT: u64 = 7_315_200;

/// EMU in a pixel, at 96 to the inch.
const EMU_PER_PIXEL: u64 = 9_525;

/// Writes a checked Scribant Rich Text document as a DOCX file titled `title`. `picture` gives
/// an image's file, by its id; an image it does not give is written as its description.
///
/// # Errors
/// [`DocxError::Write`] if the package cannot be written.
pub fn export(
    doc: &Value,
    title: &str,
    picture: &mut dyn FnMut(&str) -> Option<Picture>,
) -> Result<Vec<u8>, DocxError> {
    let mut writer = Writer {
        out: String::new(),
        rels: Vec::new(),
        links: HashMap::new(),
        media: Vec::new(),
        images: HashMap::new(),
        lists: Vec::new(),
        shapes: 0,
        picture,
    };
    writer.blocks(doc, Place::default());
    // Word ends a body with a paragraph, and adds one after a table that ends it; this one is
    // not read back.
    if children(doc).last().is_some_and(|b| kind(b) == "table") {
        writer.end_paragraph();
    }
    writer.package(title)
}

fn children(node: &Value) -> &[Value] {
    node.get("content")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn kind(node: &Value) -> &str {
    node.get("type").and_then(Value::as_str).unwrap_or_default()
}

fn attr<'v>(node: &'v Value, name: &str) -> Option<&'v Value> {
    node.get("attrs").and_then(|a| a.get(name))
}

fn text_attr<'v>(node: &'v Value, name: &str) -> &'v str {
    attr(node, name).and_then(Value::as_str).unwrap_or_default()
}

/// Escapes text for XML, leaving out what XML 1.0 cannot hold.
fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if u32::from(c) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
}

fn escaped(text: &str) -> String {
    let mut out = String::new();
    escape(text, &mut out);
    out
}

/// Where a block is: how many quotes and lists it is in.
#[derive(Clone, Copy, Default)]
struct Place {
    quotes: u32,
    lists: u32,
}

impl Place {
    fn indent(self) -> u32 {
        INDENT * (self.quotes + self.lists)
    }
}

struct Writer<'f> {
    out: String,
    /// Each relationship after the styles and numbering: its type, target, and whether it is
    /// outside the package.
    rels: Vec<(&'static str, String, bool)>,
    links: HashMap<String, String>,
    media: Vec<(String, Vec<u8>)>,
    /// Each image file written, by its id: its relationship and size, or `None` if it could
    /// not be.
    images: HashMap<String, Option<(String, u64, u64)>>,
    /// Each list's numbering: whether it is numbered, its level and its start.
    lists: Vec<(bool, u32, u64)>,
    shapes: u32,
    picture: &'f mut dyn FnMut(&str) -> Option<Picture>,
}

impl Writer<'_> {
    fn relationship(&mut self, kind: &'static str, target: String, external: bool) -> String {
        self.rels.push((kind, target, external));
        // rId1 and rId2 are the styles and the numbering.
        format!("rId{}", self.rels.len() + 2)
    }

    fn blocks(&mut self, node: &Value, place: Place) {
        for block in children(node) {
            self.block(block, place);
        }
    }

    fn paragraph_properties(
        &mut self,
        style: Option<&str>,
        number: Option<(usize, u32)>,
        place: Place,
    ) {
        let indent = place.indent();
        if style.is_none() && number.is_none() && indent == 0 {
            return;
        }
        self.out.push_str("<w:pPr>");
        if let Some(style) = style {
            let _ = write!(self.out, "<w:pStyle w:val=\"{style}\"/>");
        }
        if let Some((id, level)) = number {
            let _ = write!(
                self.out,
                "<w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"{id}\"/></w:numPr>"
            );
        }
        match (indent, number.is_some()) {
            (0, false) => {}
            (left, false) => {
                let _ = write!(self.out, "<w:ind w:left=\"{left}\"/>");
            }
            (left, true) => {
                let _ = write!(self.out, "<w:ind w:left=\"{left}\" w:hanging=\"360\"/>");
            }
        }
        self.out.push_str("</w:pPr>");
    }

    fn paragraph(
        &mut self,
        block: &Value,
        style: Option<&str>,
        number: Option<(usize, u32)>,
        place: Place,
    ) {
        self.out.push_str("<w:p>");
        self.paragraph_properties(style, number, place);
        self.inline(block);
        self.out.push_str("</w:p>");
    }

    fn open_control(&mut self, tag: &str) {
        self.out.push_str("<w:sdt><w:sdtPr><w:tag w:val=\"");
        escape(&format!("{TAG}{tag}"), &mut self.out);
        self.out
            .push_str("\"/><w15:appearance w15:val=\"hidden\"/></w:sdtPr><w:sdtContent>");
    }

    fn close_control(&mut self) {
        self.out.push_str("</w:sdtContent></w:sdt>");
    }

    fn block(&mut self, block: &Value, place: Place) {
        let quote_style = (place.quotes > 0).then_some("Quote");
        match kind(block) {
            "heading" => {
                let level = attr(block, "level")
                    .and_then(Value::as_u64)
                    .unwrap_or(1)
                    .clamp(1, 3);
                self.paragraph(block, Some(&format!("Heading{level}")), None, place);
            }
            "blockquote" => {
                self.open_control("blockquote");
                let inner = Place {
                    quotes: place.quotes + 1,
                    ..place
                };
                self.blocks(block, inner);
                self.close_control();
            }
            "bulletList" | "orderedList" => self.list(block, place),
            "codeBlock" => self.code(block, place),
            "horizontalRule" => {
                self.out.push_str("<w:p>");
                self.paragraph_properties(Some("Rule"), None, place);
                self.out.push_str("</w:p>");
            }
            "table" => self.table(block, place),
            _ => self.paragraph(block, quote_style, None, place),
        }
    }

    fn list(&mut self, block: &Value, place: Place) {
        let ordered = kind(block) == "orderedList";
        let start = attr(block, "start").and_then(Value::as_u64).unwrap_or(1);
        let level = place.lists.min(8);
        self.lists.push((ordered, level, start));
        let id = self.lists.len();
        self.open_control(kind(block));
        let inner = Place {
            lists: place.lists + 1,
            ..place
        };
        let quote_style = (place.quotes > 0).then_some("Quote");
        for item in children(block) {
            let blocks = children(item);
            // An item starts with a paragraph, numbered; what follows is set in with it.
            if let Some(first) = blocks.first() {
                self.paragraph(
                    first,
                    quote_style.or(Some("ListParagraph")),
                    Some((id, level)),
                    inner,
                );
            }
            for rest in blocks.iter().skip(1) {
                self.block(rest, inner);
            }
        }
        self.close_control();
    }

    fn code(&mut self, block: &Value, place: Place) {
        let language = text_attr(block, "language");
        if language.is_empty() {
            self.open_control("codeBlock");
        } else {
            self.open_control(&format!("codeBlock:{language}"));
        }
        self.out.push_str("<w:p>");
        self.paragraph_properties(Some("Code"), None, place);
        let text: String = children(block)
            .iter()
            .filter_map(|t| t.get("text").and_then(Value::as_str))
            .collect();
        if !text.is_empty() {
            self.out.push_str("<w:r>");
            self.words(&text);
            self.out.push_str("</w:r>");
        }
        self.out.push_str("</w:p>");
        self.close_control();
    }

    /// Words in a run: text, with tabs and line breaks as Word's own.
    fn words(&mut self, text: &str) {
        let mut first = true;
        for line in text.split('\n') {
            if !first {
                self.out.push_str("<w:br/>");
            }
            first = false;
            let mut first_piece = true;
            for piece in line.split('\t') {
                if !first_piece {
                    self.out.push_str("<w:tab/>");
                }
                first_piece = false;
                if !piece.is_empty() {
                    self.out.push_str("<w:t xml:space=\"preserve\">");
                    escape(piece, &mut self.out);
                    self.out.push_str("</w:t>");
                }
            }
        }
    }

    fn table(&mut self, block: &Value, place: Place) {
        let rows = children(block);
        let (placed, width) = layout(rows);
        let column =
            u32::try_from((TEXT_WIDTH.saturating_sub(place.indent()) as usize / width).max(200))
                .unwrap_or(200);
        let all_header = |r: usize| {
            placed
                .iter()
                .filter(|p| p.0 == r)
                .all(|p| kind(p.4) == "tableHeader")
        };
        let first_row_header = !rows.is_empty() && all_header(0);
        self.out.push_str(
            "<w:tbl><w:tblPr><w:tblStyle w:val=\"Table\"/><w:tblW w:w=\"0\" w:type=\"auto\"/>",
        );
        if place.indent() > 0 {
            let _ = write!(
                self.out,
                "<w:tblInd w:w=\"{}\" w:type=\"dxa\"/>",
                place.indent()
            );
        }
        let _ = write!(
            self.out,
            "<w:tblLook w:val=\"{:04X}\" w:firstRow=\"{}\" w:lastRow=\"0\" w:firstColumn=\"0\" w:lastColumn=\"0\" w:noHBand=\"1\" w:noVBand=\"1\"/></w:tblPr><w:tblGrid>",
            // The bits Word reads: no banding, and the first row if it is headers.
            0x0600 | if first_row_header { 0x0020 } else { 0 },
            u8::from(first_row_header)
        );
        for _ in 0..width {
            let _ = write!(self.out, "<w:gridCol w:w=\"{column}\"/>");
        }
        self.out.push_str("</w:tblGrid>");
        let mut leading = true;
        for r in 0..rows.len() {
            let header_row = all_header(r) && placed.iter().any(|p| p.0 == r);
            leading &= header_row;
            self.out.push_str("<w:tr>");
            if leading {
                self.out.push_str("<w:trPr><w:tblHeader/></w:trPr>");
            }
            for c in 0..width {
                if let Some(&(_, _, columns, down, cell)) =
                    placed.iter().find(|p| p.0 == r && p.1 == c)
                {
                    let header = kind(cell) == "tableHeader";
                    self.cell_start(
                        column,
                        columns,
                        (down > 1).then_some("restart"),
                        header,
                        header_row,
                    );
                    self.blocks(cell, Place::default());
                    // A cell ends with a paragraph.
                    if children(cell).last().is_some_and(|b| kind(b) == "table") {
                        self.end_paragraph();
                    }
                    self.out.push_str("</w:tc>");
                } else if let Some(&(_, _, columns, _, cell)) =
                    placed.iter().find(|p| p.1 == c && p.0 < r && p.0 + p.3 > r)
                {
                    // A cell merged with the one above.
                    let header = kind(cell) == "tableHeader";
                    self.cell_start(column, columns, Some("continue"), header, header_row);
                    self.out.push_str("<w:p/></w:tc>");
                } else if !placed
                    .iter()
                    .any(|p| p.0 <= r && p.0 + p.3 > r && p.1 < c && p.1 + p.2 > c)
                {
                    // A hole in the grid is an empty cell, as the editor makes one, so that the
                    // cells after it keep their columns.
                    self.cell_start(column, 1, None, false, header_row);
                    self.out.push_str("<w:p/></w:tc>");
                }
            }
            self.out.push_str("</w:tr>");
        }
        self.out.push_str("</w:tbl>");
    }

    /// A paragraph that is only there because Word needs one, which is not read back.
    fn end_paragraph(&mut self) {
        let _ = write!(
            self.out,
            "<w:p><w:pPr><w:pStyle w:val=\"{CELL_END_STYLE}\"/></w:pPr></w:p>"
        );
    }

    fn cell_start(
        &mut self,
        column: u32,
        columns: usize,
        merge: Option<&str>,
        header: bool,
        header_row: bool,
    ) {
        let width = column.saturating_mul(u32::try_from(columns).unwrap_or(1));
        self.out.push_str("<w:tc><w:tcPr>");
        if header {
            let which = if header_row {
                "firstRow"
            } else {
                "firstColumn"
            };
            let _ = write!(
                self.out,
                "<w:cnfStyle w:val=\"000000000000\" w:{which}=\"1\"/>"
            );
        }
        let _ = write!(self.out, "<w:tcW w:w=\"{width}\" w:type=\"dxa\"/>");
        if columns > 1 {
            let _ = write!(self.out, "<w:gridSpan w:val=\"{columns}\"/>");
        }
        match merge {
            Some("restart") => self.out.push_str("<w:vMerge w:val=\"restart\"/>"),
            Some(_) => self.out.push_str("<w:vMerge/>"),
            None => {}
        }
        if header {
            self.out
                .push_str("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F2F2F2\"/>");
        }
        self.out.push_str("</w:tcPr>");
    }

    /// Writes inline content: runs of text, with neighbouring runs of one link in one
    /// hyperlink, and breaks, mentions and images.
    fn inline(&mut self, node: &Value) {
        let content = children(node);
        let mut i = 0;
        while i < content.len() {
            let child = &content[i];
            match kind(child) {
                "text" => {
                    let href = link_of(child);
                    let mut end = i;
                    while href.is_some()
                        && content
                            .get(end + 1)
                            .is_some_and(|n| kind(n) == "text" && link_of(n) == href)
                    {
                        end += 1;
                    }
                    if let Some(href) = href {
                        let id = self.link(href);
                        let _ = write!(self.out, "<w:hyperlink r:id=\"{id}\">");
                    }
                    for run in &content[i..=end] {
                        self.text_run(run, href.is_some());
                    }
                    if href.is_some() {
                        self.out.push_str("</w:hyperlink>");
                    }
                    i = end;
                }
                "hardBreak" => self.out.push_str("<w:r><w:br/></w:r>"),
                "mention" => {
                    let mention_kind = text_attr(child, "kind");
                    let target = match mention_kind {
                        "user" | "group" => {
                            format!("coldline:{mention_kind}/{}", text_attr(child, "id"))
                        }
                        other => format!("coldline:{other}"),
                    };
                    let id = self.link(&target);
                    let _ = write!(
                        self.out,
                        "<w:hyperlink r:id=\"{id}\"><w:r><w:rPr><w:rStyle w:val=\"Mention\"/></w:rPr><w:t xml:space=\"preserve\">@"
                    );
                    escape(text_attr(child, "label"), &mut self.out);
                    self.out.push_str("</w:t></w:r></w:hyperlink>");
                }
                "image" => self.image(child),
                _ => {}
            }
            i += 1;
        }
    }

    fn link(&mut self, href: &str) -> String {
        if let Some(id) = self.links.get(href) {
            return id.clone();
        }
        let id = self.relationship("hyperlink", href.to_owned(), true);
        self.links.insert(href.to_owned(), id.clone());
        id
    }

    fn text_run(&mut self, node: &Value, linked: bool) {
        let words = node.get("text").and_then(Value::as_str).unwrap_or_default();
        let has = |name: &str| {
            node.get("marks")
                .and_then(Value::as_array)
                .is_some_and(|m| m.iter().any(|m| kind(m) == name))
        };
        self.out.push_str("<w:r>");
        let mut props = String::new();
        if has("code") {
            props.push_str("<w:rStyle w:val=\"CodeChar\"/>");
        } else if linked {
            props.push_str("<w:rStyle w:val=\"Hyperlink\"/>");
        }
        if has("bold") {
            props.push_str("<w:b/>");
        }
        if has("italic") {
            props.push_str("<w:i/>");
        }
        if has("strike") {
            props.push_str("<w:strike/>");
        }
        if has("underline") {
            props.push_str("<w:u w:val=\"single\"/>");
        }
        if !props.is_empty() {
            let _ = write!(self.out, "<w:rPr>{props}</w:rPr>");
        }
        self.words(words);
        self.out.push_str("</w:r>");
    }

    fn image(&mut self, node: &Value) {
        let file = text_attr(node, "file");
        let alt = text_attr(node, "alt");
        if !self.images.contains_key(file) {
            let written = (self.picture)(file).and_then(|picture| self.embed(picture));
            self.images.insert(file.to_owned(), written);
        }
        let Some(Some((id, cx, cy))) = self.images.get(file).cloned() else {
            if !alt.is_empty() {
                self.out.push_str("<w:r>");
                self.words(alt);
                self.out.push_str("</w:r>");
            }
            return;
        };
        self.shapes += 1;
        let n = self.shapes;
        let alt = escaped(alt);
        let _ = write!(
            self.out,
            "<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{n}\" name=\"Picture {n}\" descr=\"{alt}\"/><wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect=\"1\"/></wp:cNvGraphicFramePr><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic><pic:nvPicPr><pic:cNvPr id=\"{n}\" name=\"Picture {n}\" descr=\"{alt}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"{id}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"
        );
    }

    /// Adds an image to the package: its relationship, and its size on the page.
    fn embed(&mut self, picture: Picture) -> Option<(String, u64, u64)> {
        let extension = match picture.media_type.as_str() {
            "image/png" => "png",
            "image/jpeg" => "jpeg",
            "image/gif" => "gif",
            "image/webp" => "webp",
            _ => return None,
        };
        let (width, height) = image::ImageReader::new(Cursor::new(&picture.bytes))
            .with_guessed_format()
            .ok()?
            .into_dimensions()
            .ok()?;
        let (mut cx, mut cy) = (
            u64::from(width.max(1)) * EMU_PER_PIXEL,
            u64::from(height.max(1)) * EMU_PER_PIXEL,
        );
        if cx > MAX_IMAGE_WIDTH {
            cy = (cy * MAX_IMAGE_WIDTH / cx).max(1);
            cx = MAX_IMAGE_WIDTH;
        }
        if cy > MAX_IMAGE_HEIGHT {
            cx = (cx * MAX_IMAGE_HEIGHT / cy).max(1);
            cy = MAX_IMAGE_HEIGHT;
        }
        let name = format!("media/image{}.{extension}", self.media.len() + 1);
        self.media.push((name.clone(), picture.bytes));
        let id = self.relationship("image", name, false);
        Some((id, cx, cy))
    }

    fn package(self, title: &str) -> Result<Vec<u8>, DocxError> {
        let mut rels = String::from(concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
            r#"<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#,
            r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/>"#,
        ));
        for (n, (kind, target, external)) in self.rels.iter().enumerate() {
            let _ = write!(
                rels,
                r#"<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}" Target="{}"{}/>"#,
                n + 3,
                escaped(target),
                if *external {
                    r#" TargetMode="External""#
                } else {
                    ""
                }
            );
        }
        rels.push_str("</Relationships>");
        let document = format!(
            "{DOCUMENT_HEAD}{}<w:sectPr><w:pgSz w:w=\"12240\" w:h=\"15840\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"720\" w:footer=\"720\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>",
            self.out
        );
        let core = format!(
            "{CORE_HEAD}<dc:title>{}</dc:title></cp:coreProperties>",
            escaped(title)
        );
        let numbering = numbering(&self.lists);
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        // A fixed time, so one document always makes the same file.
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .last_modified_time(zip::DateTime::default());
        let mut parts: Vec<(&str, &[u8])> = vec![
            ("[Content_Types].xml", CONTENT_TYPES.as_bytes()),
            ("_rels/.rels", PACKAGE_RELS.as_bytes()),
            ("docProps/core.xml", core.as_bytes()),
            ("word/document.xml", document.as_bytes()),
            ("word/_rels/document.xml.rels", rels.as_bytes()),
            ("word/styles.xml", STYLES.as_bytes()),
            ("word/numbering.xml", numbering.as_bytes()),
        ];
        let media: Vec<(String, &[u8])> = self
            .media
            .iter()
            .map(|(name, bytes)| (format!("word/{name}"), bytes.as_slice()))
            .collect();
        parts.extend(media.iter().map(|(n, b)| (n.as_str(), *b)));
        let fail = |e: &dyn std::fmt::Display| DocxError::Write(e.to_string());
        for (name, bytes) in parts {
            zip.start_file(name, options).map_err(|e| fail(&e))?;
            zip.write_all(bytes).map_err(|e| fail(&e))?;
        }
        Ok(zip.finish().map_err(|e| fail(&e))?.into_inner())
    }
}

/// Where each cell of a table goes on its grid: the row and column it starts at, the columns
/// and rows it spans, kept within the table, and the cell; and how many columns the grid has.
#[allow(
    clippy::type_complexity,
    reason = "a cell's place, used where it is made"
)]
fn layout(rows: &[Value]) -> (Vec<(usize, usize, usize, usize, &Value)>, usize) {
    let mut taken: Vec<Vec<bool>> = vec![Vec::new(); rows.len()];
    let mut placed: Vec<(usize, usize, usize, usize, &Value)> = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        let mut c = 0;
        for cell in children(row) {
            while taken[r].get(c).copied().unwrap_or(false) {
                c += 1;
            }
            let span = |name| {
                attr(cell, name)
                    .and_then(Value::as_u64)
                    .and_then(|n| usize::try_from(n).ok())
                    .unwrap_or(1)
                    .max(1)
            };
            let columns = span("colspan");
            let down = span("rowspan").min(rows.len() - r);
            for row_taken in taken.iter_mut().skip(r).take(down) {
                if row_taken.len() < c + columns {
                    row_taken.resize(c + columns, false);
                }
                for slot in row_taken.iter_mut().skip(c).take(columns) {
                    *slot = true;
                }
            }
            placed.push((r, c, columns, down, cell));
            c += columns;
        }
    }
    let width = taken.iter().map(Vec::len).max().unwrap_or(1).max(1);
    (placed, width)
}

fn link_of(node: &Value) -> Option<&str> {
    node.get("marks")
        .and_then(Value::as_array)?
        .iter()
        .find(|m| kind(m) == "link")
        .and_then(|m| attr(m, "href"))
        .and_then(Value::as_str)
}

/// The numbering part: one abstract definition for bullets and one for numbers, and a
/// numbering of its own for each list, so that each starts where it says.
fn numbering(lists: &[(bool, u32, u64)]) -> String {
    let mut out = String::from(concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        r#"<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#,
    ));
    for (id, ordered) in [(0, false), (1, true)] {
        let _ = write!(
            out,
            "<w:abstractNum w:abstractNumId=\"{id}\"><w:multiLevelType w:val=\"multilevel\"/>"
        );
        for level in 0..9u32 {
            let (format, text) = if ordered {
                ("decimal", format!("%{}.", level + 1))
            } else {
                (
                    "bullet",
                    ["\u{2022}", "\u{25E6}", "\u{25AA}"][level as usize % 3].to_owned(),
                )
            };
            let _ = write!(
                out,
                "<w:lvl w:ilvl=\"{level}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{format}\"/><w:lvlText w:val=\"{text}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr></w:lvl>",
                INDENT * (level + 1)
            );
        }
        out.push_str("</w:abstractNum>");
    }
    for (n, (ordered, level, start)) in lists.iter().enumerate() {
        let _ = write!(
            out,
            "<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"{}\"/><w:lvlOverride w:ilvl=\"{level}\"><w:startOverride w:val=\"{start}\"/></w:lvlOverride></w:num>",
            n + 1,
            u8::from(*ordered)
        );
    }
    out.push_str("</w:numbering>");
    out
}

const DOCUMENT_HEAD: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
    r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#,
    r#" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#,
    r#" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing""#,
    r#" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#,
    r#" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture""#,
    r#" xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml""#,
    r#" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" mc:Ignorable="w15">"#,
    "<w:body>",
);

const CORE_HEAD: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
    r#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties""#,
    r#" xmlns:dc="http://purl.org/dc/elements/1.1/">"#,
);

const CONTENT_TYPES: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
    r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">"#,
    r#"<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>"#,
    r#"<Default Extension="xml" ContentType="application/xml"/>"#,
    r#"<Default Extension="png" ContentType="image/png"/>"#,
    r#"<Default Extension="jpeg" ContentType="image/jpeg"/>"#,
    r#"<Default Extension="gif" ContentType="image/gif"/>"#,
    r#"<Default Extension="webp" ContentType="image/webp"/>"#,
    r#"<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>"#,
    r#"<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>"#,
    r#"<Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/>"#,
    r#"<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>"#,
    "</Types>",
);

const PACKAGE_RELS: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
    r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    r#"<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>"#,
    r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/>"#,
    "</Relationships>",
);

/// The styles: Word's own names, so that Word, Pages and LibreOffice treat each as theirs. The
/// fonts are metric-compatible with those the preview converter has (decision 0110).
const STYLES: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
    r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#,
    r#"<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Calibri" w:cs="Calibri"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="en-US"/></w:rPr></w:rPrDefault>"#,
    r#"<w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="264" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>"#,
    r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>"#,
    r#"<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="360" w:after="120"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="36"/><w:szCs w:val="36"/></w:rPr></w:style>"#,
    r#"<w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="280" w:after="100"/><w:outlineLvl w:val="1"/></w:pPr><w:rPr><w:b/><w:sz w:val="30"/><w:szCs w:val="30"/></w:rPr></w:style>"#,
    r#"<w:style w:type="paragraph" w:styleId="Heading3"><w:name w:val="heading 3"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="80"/><w:outlineLvl w:val="2"/></w:pPr><w:rPr><w:b/><w:sz w:val="26"/><w:szCs w:val="26"/></w:rPr></w:style>"#,
    r#"<w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:pBdr><w:left w:val="single" w:sz="18" w:space="8" w:color="BFBFBF"/></w:pBdr></w:pPr><w:rPr><w:color w:val="404040"/></w:rPr></w:style>"#,
    r#"<w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:contextualSpacing/></w:pPr></w:style>"#,
    r#"<w:style w:type="paragraph" w:styleId="Code"><w:name w:val="Code"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:shd w:val="clear" w:color="auto" w:fill="F2F2F2"/><w:spacing w:after="160" w:line="240" w:lineRule="auto"/></w:pPr><w:rPr><w:rFonts w:ascii="Courier New" w:hAnsi="Courier New" w:cs="Courier New"/><w:sz w:val="20"/><w:szCs w:val="20"/></w:rPr></w:style>"#,
    r#"<w:style w:type="paragraph" w:styleId="Rule"><w:name w:val="Horizontal Rule"/><w:basedOn w:val="Normal"/><w:pPr><w:pBdr><w:bottom w:val="single" w:sz="6" w:space="1" w:color="BFBFBF"/></w:pBdr></w:pPr></w:style>"#,
    r#"<w:style w:type="paragraph" w:styleId="ColdlineCellEnd"><w:name w:val="Scribant Cell End"/><w:basedOn w:val="Normal"/><w:semiHidden/><w:pPr><w:spacing w:after="0" w:line="20" w:lineRule="exact"/></w:pPr><w:rPr><w:vanish/><w:sz w:val="2"/></w:rPr></w:style>"#,
    r#"<w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/><w:uiPriority w:val="1"/><w:semiHidden/></w:style>"#,
    r#"<w:style w:type="character" w:styleId="CodeChar"><w:name w:val="Code Char"/><w:basedOn w:val="DefaultParagraphFont"/><w:rPr><w:rFonts w:ascii="Courier New" w:hAnsi="Courier New" w:cs="Courier New"/><w:sz w:val="20"/><w:szCs w:val="20"/><w:shd w:val="clear" w:color="auto" w:fill="F2F2F2"/></w:rPr></w:style>"#,
    r#"<w:style w:type="character" w:styleId="Hyperlink"><w:name w:val="Hyperlink"/><w:basedOn w:val="DefaultParagraphFont"/><w:rPr><w:color w:val="0563C1"/><w:u w:val="single"/></w:rPr></w:style>"#,
    r#"<w:style w:type="character" w:styleId="Mention"><w:name w:val="Mention"/><w:basedOn w:val="DefaultParagraphFont"/><w:rPr><w:color w:val="0563C1"/></w:rPr></w:style>"#,
    r#"<w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:semiHidden/><w:tblPr><w:tblInd w:w="0" w:type="dxa"/><w:tblCellMar><w:top w:w="0" w:type="dxa"/><w:left w:w="108" w:type="dxa"/><w:bottom w:w="0" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style>"#,
    r#"<w:style w:type="table" w:styleId="Table"><w:name w:val="Table Grid"/><w:basedOn w:val="TableNormal"/><w:pPr><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="BFBFBF"/><w:left w:val="single" w:sz="4" w:space="0" w:color="BFBFBF"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="BFBFBF"/><w:right w:val="single" w:sz="4" w:space="0" w:color="BFBFBF"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="BFBFBF"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="BFBFBF"/></w:tblBorders></w:tblPr><w:tblStylePr w:type="firstRow"><w:rPr><w:b/></w:rPr></w:tblStylePr></w:style>"#,
    "</w:styles>",
);
