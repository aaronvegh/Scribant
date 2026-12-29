//! Writes the seeds for the `update` target into `seeds/update`: genuine updates and state
//! vectors, a version's snapshot, a cursor and a comment mark, from which libFuzzer starts.
//!
//!     cargo run --bin make_seeds

use std::fs;

use scribant_docs::{Document, FRAGMENT};
use std::collections::HashMap;
use std::sync::Arc;

use yrs::types::Attrs;
use yrs::updates::encoder::Encode as _;
use yrs::{
    Any, Assoc, IndexedSequence as _, ReadTxn as _, Text as _, Transact as _, XmlFragment as _,
    XmlOut, XmlTextPrelim,
};

fn main() -> std::io::Result<()> {
    let dir = std::path::Path::new("seeds/update");
    fs::create_dir_all(dir)?;
    let document = Document::new();
    let doc = document.doc().map_err(std::io::Error::other)?;
    let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
    {
        let mut txn = doc.transact_mut();
        let text = fragment.insert(&mut txn, 0, XmlTextPrelim::new(""));
        text.insert(&mut txn, 0, "Hello, café ☕");
    }
    fs::write(dir.join("text"), doc.transact().encode_state_as_update_v1(&Default::default()))?;
    let before = doc.transact().state_vector();
    {
        let mut txn = doc.transact_mut();
        let text = fragment.insert(&mut txn, 1, XmlTextPrelim::new(""));
        text.insert(&mut txn, 0, "naïve 🎉");
        fragment.remove_range(&mut txn, 0, 1);
    }
    fs::write(dir.join("edit"), doc.transact().encode_diff_v1(&before))?;
    fs::write(dir.join("state_vector"), doc.transact().state_vector().encode_v1())?;
    fs::write(dir.join("empty"), [0u8, 0])?;
    fs::write(dir.join("snapshot"), document.snapshot().map_err(std::io::Error::other)?)?;
    let cursor = {
        let txn = doc.transact();
        match fragment.get(&txn, 0) {
            Some(XmlOut::Text(text)) => text
                .sticky_index(&txn, 2, Assoc::After)
                .map(|i| i.encode_v1()),
            _ => None,
        }
    };
    if let Some(cursor) = cursor {
        fs::write(dir.join("cursor"), cursor)?;
    }
    // A commenter's mark, as Tiptap writes it.
    let before = doc.transact().state_vector();
    {
        let mut txn = doc.transact_mut();
        if let Some(XmlOut::Text(text)) = fragment.get(&txn, 0) {
            let mut fields = HashMap::new();
            fields.insert("id".to_owned(), Any::from("01a20000-0000-7000-8000-000000000001"));
            let mut attrs = Attrs::new();
            attrs.insert("comment".into(), Any::Map(Arc::new(fields)));
            text.format(&mut txn, 0, 5, attrs);
        }
    }
    fs::write(dir.join("comment"), doc.transact().encode_diff_v1(&before))?;
    Ok(())
}
