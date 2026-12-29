//! Any bytes, as a Word file imported (decision 0111): a valid document and its images, or a
//! clean error; and a document read exports, and imports again.
#![no_main]

use scribant_formats::docx::{Picture, export, import};
use scribant_model::rich_text::validate_document;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    if let Ok(read) = import(data) {
        assert!(validate_document(&read.content).is_ok());
        let mut picture = |file: &str| {
            read.images
                .iter()
                .find(|i| i.placeholder.to_string() == file)
                .map(|i| Picture {
                    bytes: i.bytes.clone(),
                    media_type: i.media_type.to_owned(),
                })
        };
        let file = export(&read.content, "fuzz", &mut picture).expect("a document read exports");
        let again = import(&file).expect("an exported document imports");
        assert!(validate_document(&again.content).is_ok());
    }
});
