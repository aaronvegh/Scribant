//! Any bytes, as a page fetched for a link preview: reading its head never panics, and what it
//! gives keeps within its limits (decision 0055).
#![no_main]
libfuzzer_sys::fuzz_target!(|data: &[u8]| scribant_server::fuzzing::preview_head(data));
