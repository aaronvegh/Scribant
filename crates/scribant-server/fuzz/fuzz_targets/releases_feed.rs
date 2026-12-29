//! Any bytes, as a releases feed: reading them never panics, what is read keeps within the
//! feed's rules, and nothing is read of a feed that is not signed with our key (decision 0189).
#![no_main]
libfuzzer_sys::fuzz_target!(|data: &[u8]| scribant_server::fuzzing::releases_feed(data));
