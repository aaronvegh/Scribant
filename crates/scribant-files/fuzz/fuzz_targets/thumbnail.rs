//! Any bytes, as an uploaded image to make a thumbnail of: decoding stays within its limits.
#![no_main]
libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let _ = scribant_files::thumbnail::thumbnail(data);
});
