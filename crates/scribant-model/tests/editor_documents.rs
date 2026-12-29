//! The editor's documents pass the validator (decisions 0027 and 0049).
//!
//! `packages/ui/src/composer/editor-documents.json` holds a document for every node, mark and
//! attribute of Scribant Rich Text, as the editor's schema makes it; the component library's
//! tests keep it in step with the editor. Each must be accepted, already in canonical form, and
//! counted as the editor counts it against the cap.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

use scribant_model::rich_text::validate;
use serde_json::Value;

#[test]
fn every_document_the_editor_makes_is_valid_and_canonical() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packages/ui/src/composer/editor-documents.json"
    );
    let entries: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert!(
        entries.len() >= 15,
        "the fixtures cover every node and mark"
    );
    for entry in entries {
        let name = entry["name"].as_str().unwrap();
        let doc = &entry["doc"];
        let (canonical, summary, _) = validate(doc).unwrap_or_else(|errors| {
            panic!(
                "{name}: refused: {}",
                errors
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        });
        assert_eq!(
            &canonical, doc,
            "{name}: the editor's form is the canonical form"
        );
        assert_eq!(
            summary.chars,
            entry["chars"].as_u64().unwrap(),
            "{name}: counted alike"
        );
    }
}
