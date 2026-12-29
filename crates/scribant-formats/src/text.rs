//! Scribant Rich Text to and from a plain text file, for editing `.txt` files in Docs
//! (decision 0115): each line is a paragraph, and each paragraph is written back as a line.

use scribant_model::rich_text;
use serde_json::{Value, json};

/// Why a text file cannot be edited as a document.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TextError {
    /// The document made breaks the format's limits: it is too long.
    #[error("the text is too long to edit as a document: {0}")]
    Invalid(String),
}

/// A document of `text`: a paragraph for each line, an empty one for an empty line. Tabs are
/// kept; other control characters are dropped. A last line ending adds no empty paragraph.
///
/// # Errors
/// [`TextError::Invalid`] if the document breaks the format's limits.
pub fn import(text: &str) -> Result<Value, TextError> {
    let text = text
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let body = text.strip_suffix('\n').unwrap_or(&text);
    let content: Vec<Value> = body
        .split('\n')
        .map(|line| {
            let line: String = line
                .chars()
                .filter(|c| *c == '\t' || !c.is_control())
                .collect();
            if line.is_empty() {
                json!({ "type": "paragraph" })
            } else {
                json!({ "type": "paragraph", "content": [{ "type": "text", "text": line }] })
            }
        })
        .collect();
    let doc = json!({ "type": "doc", "content": content });
    rich_text::validate_document(&doc)
        .map(|(canonical, ..)| canonical)
        .map_err(|errors| {
            TextError::Invalid(
                errors
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; "),
            )
        })
}

/// The text of a valid document: each block on its own line, ending with a line end. Formatting
/// is left out; a list's items, a table's cells and a hard break each start a line. Spaces are
/// kept as they are.
#[must_use]
pub fn export(doc: &Value) -> String {
    let mut out = String::new();
    for block in children(doc) {
        let mut line = String::new();
        write(block, &mut line);
        if line.ends_with('\n') {
            line.pop();
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}

fn children(node: &Value) -> impl Iterator<Item = &Value> {
    node.get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn write(node: &Value, out: &mut String) {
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
            for child in children(node) {
                write(child, out);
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn lines_come_back_as_they_went_in() {
        for text in [
            "One line\n",
            "First\n\nThird, after an empty line\n",
            "\tIndented with a tab\n  and spaces, and after  \n",
            "\n",
        ] {
            let doc = import(text).unwrap();
            assert_eq!(export(&doc), text, "{text:?}");
        }
    }

    #[test]
    fn a_missing_last_line_end_is_added_and_crlf_becomes_lf() {
        let doc = import("a\r\nb").unwrap();
        assert_eq!(export(&doc), "a\nb\n");
    }

    #[test]
    fn an_empty_file_is_one_empty_paragraph() {
        let doc = import("").unwrap();
        assert_eq!(doc["content"].as_array().map(Vec::len), Some(1));
        assert_eq!(export(&doc), "\n");
    }

    #[test]
    fn control_characters_are_dropped_and_a_bom_too() {
        let doc = import("\u{feff}bell\u{7} here\n").unwrap();
        assert_eq!(export(&doc), "bell here\n");
    }

    #[test]
    fn formatting_is_left_out_and_lists_are_lines() {
        let doc = json!({ "type": "doc", "content": [
            { "type": "heading", "attrs": { "level": 1 }, "content": [{ "type": "text", "text": "Title", "marks": [{ "type": "bold" }] }] },
            { "type": "bulletList", "content": [
                { "type": "listItem", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "one" }] }] },
                { "type": "listItem", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "two" }] }] }
            ] },
            { "type": "paragraph", "content": [{ "type": "text", "text": "a" }, { "type": "hardBreak" }, { "type": "text", "text": "b" }] }
        ] });
        assert_eq!(export(&doc), "Title\none\ntwo\na\nb\n");
    }

    #[test]
    fn text_past_the_limits_is_refused() {
        let long = "x".repeat(usize::try_from(rich_text::MAX_DOCUMENT_CHARS).unwrap() + 10);
        assert!(matches!(import(&long), Err(TextError::Invalid(_))));
    }
}
