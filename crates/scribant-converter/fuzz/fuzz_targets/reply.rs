//! Any bytes, as a reply the server reads from the converter (decision 0110), which is where
//! hostile files are opened: a valid one reads back the same, and anything else fails cleanly
//! without holding more than its limits.
#![no_main]

use scribant_converter::protocol::parse_reply;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    if let Ok(reply) = parse_reply(data) {
        let encoded = reply.encode().expect("a parsed reply encodes");
        assert_eq!(encoded.as_slice(), data);
    }
});
