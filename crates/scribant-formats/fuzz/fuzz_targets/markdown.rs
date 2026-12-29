//! Any text, as a Markdown file imported (decision 0111): it becomes a valid document or a
//! clean error, and a document exported reads back as a valid document too.
#![no_main]

use scribant_formats::markdown::{export, import};
use scribant_model::rich_text::validate_document;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if let Ok(doc) = import(text) {
        assert!(validate_document(&doc).is_ok());
        let again = import(&export(&doc)).expect("an exported document imports");
        assert!(validate_document(&again).is_ok());
    }
});
