//! Scribant Rich Text (spec 8.1) to and from the formats people bring and take away (spec 8.4,
//! decision 0111): [`markdown`], [`docx`] for Word, and [`text`] for plain text files (decision 0115). Both readers take untrusted files, so
//! nothing here panics on bad input, and both are fuzzed.
//!
//! Used by: client core (import and export), server (PDF export).

use serde_json::Value;

pub mod docx;
pub mod markdown;
pub mod text;

/// The files a document's images show, each once, in the order they first appear: what to
/// fetch before exporting it as DOCX, or to keep beside its Markdown.
#[must_use]
pub fn image_files(doc: &Value) -> Vec<String> {
    fn walk(node: &Value, out: &mut Vec<String>) {
        if node.get("type").and_then(Value::as_str) == Some("image")
            && let Some(file) = node
                .get("attrs")
                .and_then(|a| a.get("file"))
                .and_then(Value::as_str)
            && !out.iter().any(|f| f == file)
        {
            out.push(file.to_owned());
        }
        if let Some(children) = node.get("content").and_then(Value::as_array) {
            for child in children {
                walk(child, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(doc, &mut out);
    out
}

#[cfg(test)]
mod testing;

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn image_files_are_listed_once_in_order() {
        let image = |f: &str| json!({ "type": "image", "attrs": { "file": f, "alt": "" } });
        let doc = json!({ "type": "doc", "content": [
            image("b"),
            { "type": "table", "content": [{ "type": "tableRow", "content": [
                { "type": "tableCell", "content": [image("a"), image("b")] }
            ] }] },
        ] });
        assert_eq!(super::image_files(&doc), ["b", "a"]);
    }
}
