//! Any bytes, as a request the relay reads from a server (decision 0143): three headers and a
//! body, split at the first three newlines. Checking it fails cleanly or verifies, and a body
//! that reads as a push writes and reads back the same.
#![no_main]

use scribant_push::wire::{self, Headers, PUSH_PATH, Push, Register};

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let parts: Vec<&[u8]> = data.splitn(4, |b| *b == b'\n').collect();
    let text = |i: usize| parts.get(i).and_then(|p| std::str::from_utf8(p).ok());
    let body = parts.get(3).copied().unwrap_or_default();
    let headers = Headers {
        instance: text(0),
        date: text(1),
        signature: text(2),
    };
    let _ = wire::verify(PUSH_PATH, headers, body, 1_800_000_000);
    if let Ok(push) = wire::read_body::<Push>(body) {
        let written = serde_json::to_vec(&push).expect("a push is written");
        assert_eq!(wire::read_body::<Push>(&written).expect("a written push reads"), push);
    }
    let _ = wire::read_body::<Register>(body);
});
