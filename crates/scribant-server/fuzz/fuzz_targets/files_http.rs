//! The file routes, fed with arbitrary uploads and downloads, with real tickets and made-up ones.
#![no_main]
libfuzzer_sys::fuzz_target!(|data: &[u8]| scribant_server::fuzzing::files_http(data));
