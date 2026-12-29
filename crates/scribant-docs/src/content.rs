//! A document's content as Scribant Rich Text (spec 8.1 and 8.4, decision 0111): read out of
//! the Yjs fragment for export, and written into a new document for import and templates.
//!
//! The fragment is laid out as Tiptap's binding (`y-prosemirror`) lays it out:
//!
//! - every node but text is an `XmlElement` named for the node, holding its attributes, except
//!   those that are null;
//! - text is an `XmlText`, one for each run of text nodes between other nodes, whose formatting
//!   attributes are its marks, each the mark's own attributes (`{}` for one with none).
//!
//! Reading leaves out what is the editor's rather than the text's: comment marks, and the
//! words a waiting suggestion would add. Words a waiting suggestion would take out stay, as
//! they are still the text's until it is accepted. The JSON read is not yet checked:
//! `scribant_model::rich_text::validate_document` does that, for the caller.

use serde_json::{Map, Value};
use yrs::any::Number;
use yrs::types::text::{Diff, YChange};
use yrs::types::xml::Xml as _;
use yrs::{
    Any, Doc, Out, ReadTxn, Text as _, Transact as _, TransactionMut, XmlElementPrelim,
    XmlElementRef, XmlFragment, XmlOut, XmlTextPrelim, XmlTextRef,
};

use crate::marks::{DELETION_MARK, INSERTION_MARK, is_comment};
use crate::{DocError, Document, FRAGMENT, MAX_UPDATE_BYTES, Result, guarded, new_doc, writing};

/// The deepest a document's nodes may nest when read, beyond anything the format allows, so a
/// hostile document cannot exhaust the stack.
const MAX_READ_DEPTH: usize = 64;

impl Document {
    /// The document as Scribant Rich Text JSON, not yet checked: a `doc` node holding what the
    /// editor shows, without comments or the words waiting suggestions would add.
    ///
    /// # Errors
    /// [`DocError::Failed`] if the document has failed; [`DocError::Malformed`] if the
    /// fragment holds what the binding never writes.
    pub fn rich_text(&self) -> Result<Value> {
        self.usable()?;
        let doc = &self.doc;
        guarded(|| {
            let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
            let txn = doc.transact();
            let content = children(&fragment, &txn, 0)?;
            let mut root = Map::new();
            root.insert("type".into(), Value::from("doc"));
            root.insert("content".into(), Value::Array(content));
            Ok(Value::Object(root))
        })?
    }
}

fn children<F: XmlFragment, T: ReadTxn>(node: &F, txn: &T, depth: usize) -> Result<Vec<Value>> {
    if depth > MAX_READ_DEPTH {
        return Err(DocError::Malformed("nodes nested too deep".into()));
    }
    let mut out = Vec::new();
    for child in node.children(txn) {
        match child {
            XmlOut::Element(element) => out.push(element_json(&element, txn, depth + 1)?),
            XmlOut::Text(text) => out.extend(text_json(&text, txn)?),
            XmlOut::Fragment(_) => {
                return Err(DocError::Malformed("a fragment inside the text".into()));
            }
        }
    }
    Ok(out)
}

fn element_json<T: ReadTxn>(element: &XmlElementRef, txn: &T, depth: usize) -> Result<Value> {
    let mut node = Map::new();
    node.insert("type".into(), Value::from(element.tag().to_string()));
    let mut attrs = Map::new();
    for (key, value) in element.attributes(txn) {
        let Out::Any(value) = value else {
            return Err(DocError::Malformed("a shared type as an attribute".into()));
        };
        attrs.insert(key.to_owned(), any_json(&value));
    }
    if !attrs.is_empty() {
        node.insert("attrs".into(), Value::Object(attrs));
    }
    let content = children(element, txn, depth)?;
    if !content.is_empty() {
        node.insert("content".into(), Value::Array(content));
    }
    Ok(Value::Object(node))
}

/// A text's runs as text nodes, with their marks.
fn text_json<T: ReadTxn>(text: &XmlTextRef, txn: &T) -> Result<Vec<Value>> {
    let mut out = Vec::new();
    for Diff {
        insert, attributes, ..
    } in text.diff(txn, YChange::identity)
    {
        let Out::Any(Any::String(words)) = insert else {
            return Err(DocError::Malformed(
                "something other than words in text".into(),
            ));
        };
        let attrs = attributes.map(|a| *a).unwrap_or_default();
        if attrs.contains_key(INSERTION_MARK) || words.is_empty() {
            continue;
        }
        let mut marks: Vec<(String, Value)> = attrs
            .iter()
            .filter(|(key, _)| !is_comment(key) && key.as_ref() != DELETION_MARK)
            .map(|(key, value)| (key.to_string(), any_json(value)))
            .collect();
        // Formatting attributes are kept in no order; the format's order is the one it reads.
        marks.sort_by_key(|(name, _)| mark_order(name));
        let mut node = Map::new();
        node.insert("type".into(), Value::from("text"));
        node.insert("text".into(), Value::from(words.to_string()));
        if !marks.is_empty() {
            node.insert(
                "marks".into(),
                Value::Array(
                    marks
                        .into_iter()
                        .map(|(name, attrs)| mark_json(&name, attrs))
                        .collect(),
                ),
            );
        }
        // A run that differs from the last only in what was left out joins it.
        if let Some(Value::Object(last)) = out.last_mut()
            && last.get("marks") == node.get("marks")
            && let Some(Value::String(before)) = last.get_mut("text")
        {
            before.push_str(&words);
            continue;
        }
        out.push(Value::Object(node));
    }
    Ok(out)
}

fn mark_order(name: &str) -> usize {
    ["link", "bold", "italic", "underline", "strike", "code"]
        .iter()
        .position(|m| *m == name)
        .unwrap_or(usize::MAX)
}

fn mark_json(name: &str, attrs: Value) -> Value {
    let mut mark = Map::new();
    mark.insert("type".into(), Value::from(name));
    // A link keeps its address only: the editor's `target` and `rel` are its own.
    let attrs = match (name, attrs) {
        ("link", Value::Object(all)) => {
            let mut kept = Map::new();
            if let Some(href) = all.get("href") {
                kept.insert("href".into(), href.clone());
            }
            Value::Object(kept)
        }
        (_, attrs) => attrs,
    };
    if attrs.as_object().is_some_and(|a| !a.is_empty()) {
        mark.insert("attrs".into(), attrs);
    }
    Value::Object(mark)
}

fn any_json(value: &Any) -> Value {
    match value {
        Any::Null | Any::Undefined | Any::Buffer(_) => Value::Null,
        Any::Bool(b) => Value::Bool(*b),
        Any::Number(Number::Int(n)) => Value::from(*n),
        Any::Number(Number::Float(f)) => {
            // Whole numbers as integers, as the format reads them; Yjs in the web view sends
            // every number as a float.
            #[allow(
                clippy::cast_possible_truncation,
                reason = "only a whole number well within i64 is made an integer"
            )]
            if f.fract() == 0.0 && f.abs() < 9.0e15 {
                Value::from(*f as i64)
            } else {
                serde_json::Number::from_f64(*f).map_or(Value::Null, Value::Number)
            }
        }
        Any::String(s) => Value::from(s.to_string()),
        Any::Array(items) => Value::Array(items.iter().map(any_json).collect()),
        Any::Map(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), any_json(v))).collect()),
    }
}

fn json_any(value: &Value) -> Any {
    match value {
        Value::Null => Any::Null,
        Value::Bool(b) => Any::Bool(*b),
        Value::Number(n) => n.as_i64().map_or_else(
            || Any::Number(Number::Float(n.as_f64().unwrap_or(0.0))),
            |i| Any::Number(Number::Int(i)),
        ),
        Value::String(s) => Any::from(s.as_str()),
        Value::Array(items) => Any::from(items.iter().map(json_any).collect::<Vec<_>>()),
        Value::Object(map) => Any::from(
            map.iter()
                .map(|(k, v)| (k.clone(), json_any(v)))
                .collect::<std::collections::HashMap<_, _>>(),
        ),
    }
}

/// The first update of a new document holding `rich_text`, a checked Scribant Rich Text
/// document, laid out as the editor's binding lays it out.
///
/// # Errors
/// [`DocError::Malformed`] if `rich_text` is not a `doc` node; [`DocError::TooLarge`] if the
/// update would be larger than [`MAX_UPDATE_BYTES`].
pub fn update_from_rich_text(rich_text: &Value) -> Result<Vec<u8>> {
    if rich_text.get("type").and_then(Value::as_str) != Some("doc") {
        return Err(DocError::Malformed("not a document".into()));
    }
    let doc: Doc = new_doc();
    let fragment = guarded(|| doc.get_or_insert_xml_fragment(FRAGMENT))?;
    let update = writing(&doc, |txn| -> Result<Vec<u8>> {
        write_children(&fragment, txn, content_of(rich_text), 0)?;
        Ok(txn.encode_update_v1())
    })??;
    if update.len() > MAX_UPDATE_BYTES {
        return Err(DocError::TooLarge(update.len()));
    }
    Ok(update)
}

fn content_of(node: &Value) -> &[Value] {
    node.get("content")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn write_children<F: XmlFragment>(
    parent: &F,
    txn: &mut TransactionMut,
    content: &[Value],
    depth: usize,
) -> Result<()> {
    if depth > MAX_READ_DEPTH {
        return Err(DocError::Malformed("nodes nested too deep".into()));
    }
    // The text written to since the last other node, which the next text joins.
    let mut text: Option<(XmlTextRef, u32)> = None;
    for node in content {
        let kind = node.get("type").and_then(Value::as_str).unwrap_or_default();
        if kind == "text" {
            let words = node.get("text").and_then(Value::as_str).unwrap_or_default();
            if words.is_empty() {
                continue;
            }
            let (target, at) = text.get_or_insert_with(|| {
                let at = parent.len(txn);
                (parent.insert(txn, at, XmlTextPrelim::new("")), 0)
            });
            let mut attrs = yrs::types::Attrs::new();
            for mark in node
                .get("marks")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice)
            {
                let Some(name) = mark.get("type").and_then(Value::as_str) else {
                    continue;
                };
                let value = mark.get("attrs").map_or_else(
                    || Any::from(std::collections::HashMap::<String, Any>::new()),
                    json_any,
                );
                attrs.insert(name.into(), value);
            }
            target.insert_with_attributes(txn, *at, words, attrs);
            *at += u32::try_from(words.encode_utf16().count()).unwrap_or(u32::MAX);
            continue;
        }
        text = None;
        let at = parent.len(txn);
        let element: XmlElementRef = parent.insert(txn, at, XmlElementPrelim::empty(kind));
        if let Some(attrs) = node.get("attrs").and_then(Value::as_object) {
            for (key, value) in attrs {
                if !value.is_null() {
                    element.insert_attribute(txn, key.as_str(), json_any(value));
                }
            }
        }
        write_children(&element, txn, content_of(node), depth + 1)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use proptest::prelude::*;
    use scribant_model::rich_text;
    use serde_json::json;

    use super::*;

    fn round_trip(value: &Value) -> Value {
        let update = update_from_rich_text(value).unwrap();
        Document::from_updates([update.as_slice()])
            .unwrap()
            .rich_text()
            .unwrap()
    }

    #[test]
    fn every_node_and_mark_reads_back_as_written() {
        let id = "0190a4e2-3c4d-7e8f-9a0b-1c2d3e4f5a6b";
        let doc = json!({ "type": "doc", "content": [
            { "type": "heading", "attrs": { "level": 2 }, "content": [{ "type": "text", "text": "Plan" }] },
            { "type": "paragraph", "content": [
                { "type": "text", "text": "Read " },
                { "type": "text", "text": "this", "marks": [{ "type": "link", "attrs": { "href": "https://example.com" } }, { "type": "bold" }] },
                { "type": "hardBreak" },
                { "type": "mention", "attrs": { "kind": "user", "id": id, "label": "Ada" } },
                { "type": "text", "text": " and ", "marks": [{ "type": "italic" }] },
                { "type": "image", "attrs": { "file": id, "alt": "A chart" } }
            ] },
            { "type": "orderedList", "attrs": { "start": 3 }, "content": [
                { "type": "listItem", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "one" }] }] }
            ] },
            { "type": "codeBlock", "attrs": { "language": "rust" }, "content": [{ "type": "text", "text": "fn main() {}" }] },
            { "type": "table", "content": [{ "type": "tableRow", "content": [
                { "type": "tableHeader", "attrs": { "colspan": 2, "rowspan": 1 }, "content": [{ "type": "paragraph" }] }
            ] }] },
            { "type": "blockquote", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "q", "marks": [{ "type": "code" }] }] }] },
            { "type": "horizontalRule" }
        ] });
        assert_eq!(round_trip(&doc), doc);
    }

    #[test]
    fn comments_and_suggested_insertions_are_left_out() {
        let doc = new_doc();
        {
            let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
            let mut txn = doc.transact_mut();
            let p: XmlElementRef =
                fragment.insert(&mut txn, 0, XmlElementPrelim::empty("paragraph"));
            let text: XmlTextRef = p.insert(&mut txn, 0, XmlTextPrelim::new(""));
            let mark = |pairs: &[(&str, Any)]| {
                let mut a = yrs::types::Attrs::new();
                for (k, v) in pairs {
                    a.insert((*k).into(), v.clone());
                }
                a
            };
            let id = Any::from(std::collections::HashMap::from([(
                "id".to_owned(),
                Any::from("c1"),
            )]));
            text.insert_with_attributes(&mut txn, 0, "kept ", mark(&[("comment--a1", id.clone())]));
            text.insert_with_attributes(
                &mut txn,
                5,
                "added ",
                mark(&[(INSERTION_MARK, id.clone())]),
            );
            text.insert_with_attributes(&mut txn, 11, "removed", mark(&[(DELETION_MARK, id)]));
        }
        let document = Document::from_updates([doc
            .transact()
            .encode_state_as_update_v1(&yrs::StateVector::default())
            .as_slice()])
        .unwrap();
        assert_eq!(
            document.rich_text().unwrap(),
            json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [
                { "type": "text", "text": "kept removed" }
            ] }] })
        );
    }

    fn inline() -> BoxedStrategy<Value> {
        let id = "0190a4e2-3c4d-7e8f-9a0b-1c2d3e4f5a6b";
        prop_oneof![
            6 => ("[a-zé👍 ]{1,6}", proptest::sample::subsequence(vec!["bold", "italic", "underline", "strike"], 0..=4), any::<bool>())
                .prop_map(|(text, marks, link)| {
                    let mut marks: Vec<Value> = marks.into_iter().map(|m| json!({ "type": m })).collect();
                    if link {
                        marks.insert(0, json!({ "type": "link", "attrs": { "href": "https://example.com" } }));
                    }
                    json!({ "type": "text", "text": text, "marks": marks })
                }),
            1 => "[a-z]{1,4}".prop_map(|text| json!({ "type": "text", "text": text, "marks": [{ "type": "code" }] })),
            1 => Just(json!({ "type": "hardBreak" })),
            1 => Just(json!({ "type": "mention", "attrs": { "kind": "user", "id": id, "label": "Ada" } })),
            1 => Just(json!({ "type": "mention", "attrs": { "kind": "here", "id": null, "label": "here" } })),
            1 => Just(json!({ "type": "image", "attrs": { "file": id, "alt": "" } })),
        ]
        .boxed()
    }

    fn block() -> impl Strategy<Value = Value> {
        let paragraph = proptest::collection::vec(inline(), 0..5)
            .prop_map(|c| json!({ "type": "paragraph", "content": c }))
            .boxed();
        let leaf = prop_oneof![
            4 => paragraph.clone(),
            1 => (1u8..=3, proptest::collection::vec(inline(), 0..3))
                .prop_map(|(level, c)| json!({ "type": "heading", "attrs": { "level": level }, "content": c })),
            1 => (proptest::option::of("[a-z]{1,5}"), "[a-z \n]{0,10}").prop_map(|(language, text)| {
                let c = if text.is_empty() { json!([]) } else { json!([{ "type": "text", "text": text }]) };
                json!({ "type": "codeBlock", "attrs": { "language": language }, "content": c })
            }),
            1 => Just(json!({ "type": "horizontalRule" })),
            1 => (1u8..=3, paragraph.clone()).prop_map(|(span, p)| json!({ "type": "table", "content": [{ "type": "tableRow", "content": [
                { "type": "tableHeader", "attrs": { "colspan": span, "rowspan": 1 }, "content": [p] }
            ] }] })),
        ];
        leaf.prop_recursive(3, 16, 3, move |inner| {
            let item = (paragraph.clone(), proptest::collection::vec(inner.clone(), 0..2))
                .prop_map(|(p, mut rest)| {
                    rest.insert(0, p);
                    json!({ "type": "listItem", "content": rest })
                })
                .boxed();
            prop_oneof![
                proptest::collection::vec(inner, 1..3).prop_map(|c| json!({ "type": "blockquote", "content": c })),
                proptest::collection::vec(item.clone(), 1..3).prop_map(|c| json!({ "type": "bulletList", "content": c })),
                (1u32..5, proptest::collection::vec(item, 1..3))
                    .prop_map(|(start, c)| json!({ "type": "orderedList", "attrs": { "start": start }, "content": c })),
            ]
        })
    }

    /// Neighbouring runs with the same marks joined, as an editor holds them.
    fn joined(mut node: Value) -> Value {
        if let Some(Value::Array(content)) = node.get_mut("content") {
            let mut out: Vec<Value> = Vec::new();
            for child in content.drain(..).map(joined) {
                if let Some(last) = out.last_mut()
                    && last["type"] == "text"
                    && child["type"] == "text"
                    && last.get("marks") == child.get("marks")
                {
                    let text = format!(
                        "{}{}",
                        last["text"].as_str().unwrap(),
                        child["text"].as_str().unwrap()
                    );
                    last["text"] = Value::from(text);
                } else {
                    out.push(child);
                }
            }
            *content = out;
        }
        node
    }

    proptest! {
        /// A document made from rich text reads back as the same rich text.
        #[test]
        fn rich_text_round_trips(content in proptest::collection::vec(block(), 1..5)) {
            let (canonical, ..) = rich_text::validate_document(&json!({ "type": "doc", "content": content })).unwrap();
            let (back, ..) = rich_text::validate_document(&round_trip(&canonical)).unwrap();
            prop_assert_eq!(back, joined(canonical));
        }
    }

    #[test]
    fn what_is_not_a_document_is_refused() {
        assert!(update_from_rich_text(&json!({ "type": "paragraph" })).is_err());
    }
}
