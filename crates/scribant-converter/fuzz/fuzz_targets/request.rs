//! Any bytes, as a request the converter reads (decision 0110): a valid one reads back the
//! same, and anything else fails cleanly.
#![no_main]

use scribant_converter::protocol::parse_request;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    if let Ok((request, used)) = parse_request(data) {
        let encoded = request.encode().expect("a parsed request encodes");
        assert_eq!(encoded.as_slice(), &data[..used]);
    }
});
