//! A document written as Markdown for export (decision 0111), so that [`super::import`] reads
//! back everything Markdown can hold. See the module's documentation for what is written how.

use std::fmt::Write as _;

use serde_json::Value;

/// Writes a checked Scribant Rich Text document as Markdown, ending with a newline.
#[must_use]
pub fn export(doc: &Value) -> String {
    let mut out = String::new();
    blocks(doc, &mut out, "");
    out.truncate(out.trim_end().len());
    out.push('\n');
    out
}

fn children(node: &Value) -> &[Value] {
    node.get("content")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn attr<'v>(node: &'v Value, name: &str) -> Option<&'v Value> {
    node.get("attrs").and_then(|a| a.get(name))
}

fn kind(node: &Value) -> &str {
    node.get("type").and_then(Value::as_str).unwrap_or_default()
}

/// Whether a block writes nothing: an empty paragraph, which Markdown has no way to hold.
fn is_blank(block: &Value) -> bool {
    kind(block) == "paragraph" && children(block).is_empty()
}

/// Writes the blocks in `node`, each line after the first starting with `indent`.
fn blocks(node: &Value, out: &mut String, indent: &str) {
    let mut first = true;
    let mut last_list: Option<(&str, bool)> = None;
    for block in children(node).iter().filter(|b| !is_blank(b)) {
        if !first {
            out.push('\n');
            out.push_str(indent.trim_end());
            out.push('\n');
            out.push_str(indent);
        }
        first = false;
        // Two lists of a kind one after the other stay two: the second takes the other marker.
        let list = kind(block);
        let alternate = match last_list {
            Some((previous, alternate)) if previous == list => !alternate,
            _ => false,
        };
        last_list = matches!(list, "bulletList" | "orderedList").then_some((list, alternate));
        block_markdown(block, out, indent, alternate);
    }
}

fn block_markdown(block: &Value, out: &mut String, indent: &str, alternate: bool) {
    match kind(block) {
        "heading" => {
            let level = attr(block, "level").and_then(Value::as_u64).unwrap_or(1);
            out.push_str(&"#".repeat(usize::try_from(level.clamp(1, 3)).unwrap_or(1)));
            let mut text = inline(block, Breaks::Html);
            // Closing `#`s are taken off a heading; one escaped keeps them.
            let hashes = text.len() - text.trim_end_matches('#').len();
            if hashes > 0 && !text[..text.len() - hashes].ends_with('\\') {
                text.insert(text.len() - hashes, '\\');
            }
            if !text.is_empty() {
                out.push(' ');
                out.push_str(&text);
            }
        }
        "blockquote" => {
            out.push('>');
            let inner = format!("{indent}> ");
            if children(block).iter().any(|b| !is_blank(b)) {
                out.push(' ');
                blocks(block, out, &inner);
            }
        }
        "bulletList" | "orderedList" => list(block, out, indent, alternate),
        "codeBlock" => code_block(block, out, indent),
        // Not `---` or `***`: after a list's marker, `- ---` and `* ***` are a rule of their
        // own, and `_` is never a marker.
        "horizontalRule" => out.push_str("___"),
        "table" => table(block, out, indent),
        _ => {
            let text = inline(block, Breaks::Lines);
            out.push_str(&text.replace('\n', &format!("\n{indent}")));
        }
    }
}

fn list(block: &Value, out: &mut String, indent: &str, alternate: bool) {
    let ordered = kind(block) == "orderedList";
    let start = attr(block, "start").and_then(Value::as_u64).unwrap_or(1);
    for (i, (number, item)) in (start..).zip(children(block)).enumerate() {
        if i > 0 {
            out.push('\n');
            out.push_str(indent);
        }
        let marker = match (ordered, alternate) {
            (true, false) => format!("{number}. "),
            (true, true) => format!("{number}) "),
            (false, false) => "- ".to_owned(),
            (false, true) => "* ".to_owned(),
        };
        let inner = format!("{indent}{}", " ".repeat(marker.len()));
        if children(item).iter().any(|b| !is_blank(b)) {
            out.push_str(&marker);
            blocks(item, out, &inner);
        } else {
            // Not a bare marker: after one, pulldown-cmark ends the lists around it at the next
            // blank line. `import` reads `<p></p>` as the empty paragraph it is.
            out.push_str(&marker);
            out.push_str("<p></p>");
        }
    }
}

fn code_block(block: &Value, out: &mut String, indent: &str) {
    let language = attr(block, "language")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let text: String = children(block)
        .iter()
        .filter_map(|t| t.get("text").and_then(Value::as_str))
        .collect();
    // A fence longer than any run of its character in the text; tildes if the language has a
    // backtick, which a backtick fence's info string cannot hold.
    let mark = if language.contains('`') { '~' } else { '`' };
    let fence = mark
        .to_string()
        .repeat((longest_run(&text, mark) + 1).max(3));
    out.push_str(&fence);
    out.push_str(language);
    if !text.is_empty() {
        for line in text.split('\n') {
            out.push('\n');
            out.push_str(indent);
            out.push_str(line);
        }
    }
    out.push('\n');
    out.push_str(indent);
    out.push_str(&fence);
}

fn longest_run(text: &str, c: char) -> usize {
    let (mut longest, mut run) = (0, 0);
    for ch in text.chars() {
        run = if ch == c { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    longest
}

/// A table as GitHub writes one: a header row, then the others. A cell's blocks are written on
/// one line, apart; merged cells are written as one.
fn table(block: &Value, out: &mut String, indent: &str) {
    let rows: Vec<Vec<String>> = children(block)
        .iter()
        .map(|row| {
            children(row)
                .iter()
                .map(|cell| {
                    children(cell)
                        .iter()
                        .filter(|b| !is_blank(b))
                        .map(|b| inline(b, Breaks::Cell))
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect()
        })
        .collect();
    let width = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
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

/// How a hard break is written.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Breaks {
    /// As a backslash at a line's end, where another line follows; otherwise `<br>`.
    Lines,
    /// As `<br>`, in a heading, which is one line.
    Html,
    /// As `<br>`, in a table cell, where a `|` in code is escaped too.
    Cell,
}

/// A piece of inline content: a run of text with its marks, or one of the other nodes.
enum Piece<'v> {
    Text(String, Vec<&'v str>, Option<&'v str>),
    Break,
    Other(&'v Value),
}

/// Inline content as pieces, with neighbouring runs whose marks are the same joined.
fn pieces(node: &Value) -> Vec<Piece<'_>> {
    let mut out: Vec<Piece<'_>> = Vec::new();
    for child in children(node) {
        match kind(child) {
            "text" => {
                let words = child
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .replace('\n', " ");
                let marks: Vec<&Value> = child
                    .get("marks")
                    .and_then(Value::as_array)
                    .map(|m| m.iter().collect())
                    .unwrap_or_default();
                let mut names: Vec<&str> = marks
                    .iter()
                    .filter_map(|m| m.get("type").and_then(Value::as_str))
                    .filter(|m| *m != "link")
                    .collect();
                names.sort_unstable();
                let href = marks
                    .iter()
                    .find(|m| kind(m) == "link")
                    .and_then(|m| attr(m, "href"))
                    .and_then(Value::as_str);
                if let Some(Piece::Text(before, last, last_href)) = out.last_mut()
                    && *last == names
                    && *last_href == href
                {
                    before.push_str(&words);
                } else {
                    out.push(Piece::Text(words, names, href));
                }
            }
            "hardBreak" => out.push(Piece::Break),
            _ => out.push(Piece::Other(child)),
        }
    }
    out
}

/// Writes inline content; with [`Breaks::Lines`], its lines are apart by `\n`, for the caller
/// to indent.
fn inline(node: &Value, breaks: Breaks) -> String {
    let pieces = pieces(node);
    // The content between hard breaks, each written as a line.
    let mut lines: Vec<String> = vec![String::new()];
    let mut i = 0;
    while i < pieces.len() {
        let line_start = lines.last().is_some_and(String::is_empty);
        match &pieces[i] {
            Piece::Break => lines.push(String::new()),
            Piece::Other(node) => {
                if let Some(current) = lines.last_mut() {
                    other(node, current);
                }
            }
            Piece::Text(_, _, href) => {
                // Runs with the same link are written inside one.
                let mut end = i;
                while let Some(Piece::Text(_, _, next)) = pieces.get(end + 1)
                    && href.is_some()
                    && next == href
                {
                    end += 1;
                }
                let current = lines.last_mut();
                if let Some(current) = current {
                    if href.is_some() {
                        current.push('[');
                    }
                    for piece in &pieces[i..=end] {
                        if let Piece::Text(words, marks, _) = piece {
                            let at_start = line_start && href.is_none() && current.is_empty();
                            run(words, marks, at_start, breaks == Breaks::Cell, current);
                        }
                    }
                    if let Some(href) = href {
                        current.push_str("](");
                        destination(href, current);
                        current.push(')');
                    }
                }
                i = end;
            }
        }
        i += 1;
    }
    let lines: Vec<String> = lines.iter().map(|l| edges(l)).collect();
    let mut out = String::new();
    for (n, line) in lines.iter().enumerate() {
        if n > 0 {
            // A backslash break needs words on both sides; otherwise `<br>`, which `import` reads.
            let words_follow = lines[n..].iter().any(|l| !l.is_empty());
            if breaks == Breaks::Lines && !lines[n - 1].is_empty() && words_follow {
                out.push_str("\\\n");
            } else {
                out.push_str("<br>");
            }
        }
        out.push_str(line);
    }
    out
}

/// A line with the spaces and tabs at its ends written as references, which Markdown keeps.
fn edges(line: &str) -> String {
    let trimmed = line.trim_matches([' ', '\t']);
    if trimmed.len() == line.len() {
        return line.to_owned();
    }
    let lead = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
    let trail = if trimmed.is_empty() {
        ""
    } else {
        &line[line.trim_end_matches([' ', '\t']).len()..]
    };
    let entity = |s: &str| -> String {
        s.chars()
            .map(|c| if c == '\t' { "&#9;" } else { "&#32;" })
            .collect()
    };
    format!("{}{trimmed}{}", entity(lead), entity(trail))
}

/// Writes a run of text with its marks other than a link.
fn run(words: &str, marks: &[&str], at_start: bool, cell: bool, out: &mut String) {
    if marks.contains(&"code") {
        code_span(words, cell, out);
        return;
    }
    let has = |m: &str| marks.contains(&m);
    // Markdown's own marks read back only around words that begin and end with a letter or
    // digit, not straight after another mark's delimiter, and alone, or bold with italic as
    // one run of `***`: nested runs of different delimiters are punctuation to each other.
    let plain = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let together = [has("bold"), has("italic"), has("strike")];
    let alone = together.iter().filter(|m| **m).count() == 1;
    let own = (alone || together == [true, true, false])
        && plain(words.chars().next())
        && plain(words.chars().next_back())
        && !out.ends_with(['*', '~', '_']);
    let mut open = String::new();
    let mut close = String::new();
    if has("underline") {
        open.push_str("<u>");
    }
    for (mark, md, html) in [
        ("bold", "**", "b"),
        ("italic", "*", "i"),
        ("strike", "~~", "s"),
    ] {
        if has(mark) {
            if own {
                open.push_str(md);
                close.insert_str(0, md);
            } else {
                let _ = write!(open, "<{html}>");
                close.insert_str(0, &format!("</{html}>"));
            }
        }
    }
    if has("underline") {
        close.push_str("</u>");
    }
    let at_start = at_start && open.is_empty();
    out.push_str(&open);
    escape(words, at_start, out);
    out.push_str(&close);
}

/// Writes text so that none of it reads as Markdown.
fn escape(words: &str, at_start: bool, out: &mut String) {
    let chars: Vec<char> = words.chars().collect();
    // At a line's start, what would begin a block: a heading, list, rule or setext underline.
    let mut skip_to = 0;
    if at_start {
        let digits = chars.iter().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 && matches!(chars.get(digits), Some('.' | ')')) {
            out.extend(&chars[..digits]);
            out.push('\\');
            out.push(chars[digits]);
            skip_to = digits + 1;
        } else if matches!(chars.first(), Some('#' | '-' | '+' | '=')) {
            out.push('\\');
        }
    }
    for (i, &c) in chars.iter().enumerate().skip(skip_to) {
        let next = chars.get(i + 1);
        let needed = match c {
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '~' | '|' => true,
            // `![` would start an image, and the next piece may start with `[`.
            '!' => next.is_none_or(|n| *n == '['),
            // A character reference, such as `&amp;`.
            '&' => next.is_none_or(|n| n.is_ascii_alphanumeric() || *n == '#'),
            _ => false,
        };
        if needed {
            out.push('\\');
        }
        out.push(c);
    }
}

fn code_span(words: &str, cell: bool, out: &mut String) {
    let ticks = "`".repeat(longest_run(words, '`') + 1);
    // Markdown takes one space off each end of a code span that has one at both, and a
    // backtick at either end needs one between it and the fence.
    let pad = words.starts_with('`')
        || words.ends_with('`')
        || (words.starts_with(' ') && words.ends_with(' ') && !words.trim_matches(' ').is_empty());
    out.push_str(&ticks);
    if pad {
        out.push(' ');
    }
    if cell {
        // A table's cells are split at every `|` not escaped, even in code.
        out.push_str(&words.replace('|', "\\|"));
    } else {
        out.push_str(words);
    }
    if pad {
        out.push(' ');
    }
    out.push_str(&ticks);
}

/// A link's address, between angle brackets if it has what a bare one cannot hold.
fn destination(href: &str, out: &mut String) {
    let bare = !href
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '(' | ')' | '<' | '>'));
    if !bare {
        out.push('<');
    }
    for c in href.chars() {
        if matches!(c, '\\' | '<' | '>') {
            out.push('\\');
        }
        out.push(c);
    }
    if !bare {
        out.push('>');
    }
}

/// A mention or an image, as a `coldline:` link.
fn other(node: &Value, out: &mut String) {
    let text = |name: &str| attr(node, name).and_then(Value::as_str).unwrap_or_default();
    match kind(node) {
        "mention" => {
            let kind = text("kind");
            out.push_str("[@");
            escape(text("label"), false, out);
            out.push_str("](coldline:");
            match kind {
                "user" | "group" => {
                    let _ = write!(out, "{kind}/{}", text("id"));
                }
                _ => out.push_str(kind),
            }
            out.push(')');
        }
        "image" => {
            out.push_str("![");
            escape(text("alt"), false, out);
            let _ = write!(out, "](coldline:{})", text("file"));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use proptest::prelude::*;
    use serde_json::{Map, json};

    use super::super::import;
    use super::*;

    use crate::testing::{ID, document};

    /// A document as Markdown holds it: no empty paragraphs (but a container never empty),
    /// newlines in words as spaces, neighbouring runs with the same marks joined, marks in
    /// one order.
    fn normal(node: &Value) -> Value {
        let kind = kind(node);
        let mut out = Map::new();
        out.insert("type".into(), Value::from(kind));
        if let Some(attrs) = node.get("attrs") {
            out.insert("attrs".into(), attrs.clone());
        }
        let mut content: Vec<Value> = Vec::new();
        for child in children(node) {
            if kind != "codeBlock" && is_blank(child) {
                continue;
            }
            if kind_of(child) == "text" {
                let mut text = child["text"].as_str().unwrap().to_owned();
                if kind != "codeBlock" {
                    text = text.replace('\n', " ");
                }
                let mut marks: Vec<Value> = child
                    .get("marks")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                marks.sort_by_key(|m| m["type"].as_str().unwrap().to_owned());
                if let Some(last) = content.last_mut()
                    && last["type"] == "text"
                    && last.get("marks").cloned().unwrap_or(json!([])) == json!(marks)
                {
                    let joined = format!("{}{text}", last["text"].as_str().unwrap());
                    last["text"] = Value::from(joined);
                    continue;
                }
                let mut t = json!({ "type": "text", "text": text });
                if !marks.is_empty() {
                    t["marks"] = Value::Array(marks);
                }
                content.push(t);
            } else {
                content.push(normal(child));
            }
        }
        let needs_paragraph = matches!(kind, "doc" | "blockquote" | "tableCell" | "tableHeader")
            && content.is_empty()
            || kind == "listItem" && content.first().is_none_or(|c| c["type"] != "paragraph");
        if needs_paragraph {
            content.insert(0, json!({ "type": "paragraph" }));
        }
        if !content.is_empty() {
            out.insert("content".into(), Value::Array(content));
        }
        Value::Object(out)
    }

    fn kind_of(node: &Value) -> &str {
        kind(node)
    }

    fn round_trip(doc: &Value) {
        let (doc, ..) = scribant_model::rich_text::validate_document(doc).unwrap();
        let markdown = export(&doc);
        let back = import(&markdown).unwrap();
        assert_eq!(normal(&back), normal(&doc), "{markdown}");
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        /// What Markdown can hold reads back as it was written.
        #[test]
        fn documents_round_trip(doc in document(false)) {
            round_trip(&doc);
        }
    }

    #[test]
    fn each_kind_of_content_reads_back() {
        round_trip(&json!({ "type": "doc", "content": [
            { "type": "heading", "attrs": { "level": 1 }, "content": [{ "type": "text", "text": "# Plan #" }] },
            { "type": "paragraph", "content": [
                { "type": "text", "text": " Under", "marks": [{ "type": "underline" }] },
                { "type": "text", "text": "both", "marks": [{ "type": "bold" }, { "type": "italic" }] },
                { "type": "hardBreak" },
                { "type": "mention", "attrs": { "kind": "group", "id": ID, "label": "Design" } },
                { "type": "image", "attrs": { "file": ID, "alt": "chart" } },
                { "type": "hardBreak" }
            ] },
            { "type": "bulletList", "content": [{ "type": "listItem", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "1. not a list" }] }] }] },
            { "type": "bulletList", "content": [{ "type": "listItem", "content": [{ "type": "paragraph" }] }] },
            { "type": "paragraph", "content": [{ "type": "hardBreak" }] }
        ] }));
    }

    #[test]
    fn what_markdown_cannot_hold_is_written_as_text() {
        let doc = json!({ "type": "doc", "content": [{ "type": "table", "content": [{ "type": "tableRow", "content": [
            { "type": "tableCell", "attrs": { "colspan": 2, "rowspan": 1 }, "content": [
                { "type": "paragraph", "content": [{ "type": "text", "text": "a" }] },
                { "type": "paragraph", "content": [{ "type": "text", "text": "b" }] }
            ] }
        ] }] }] });
        let markdown = export(&doc);
        assert_eq!(markdown, "| a b |\n| --- |\n");
        assert!(import(&markdown).is_ok());
    }
}
