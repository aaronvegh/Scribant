//! Any bytes, as a stored part and a wrapped data key handed back by object storage: opening
//! them fails cleanly unless they are genuine.
#![no_main]

use scribant_files::crypto::{DataKey, OrgKey, open_part, open_segments, part_salt};

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let [a, b, c, rest @ ..] = data else {
        return;
    };
    let blob = uuid::Uuid::from_bytes([9; 16]);
    let org = uuid::Uuid::from_bytes([8; 16]);
    // The first 61 bytes, as a wrapped data key.
    let _ = OrgKey::from_bytes([1; 32], 1).unwrap(org, blob, &rest[..rest.len().min(61)]);
    let key = DataKey::from_bytes([2; 32]);
    let plain_len = usize::from(u16::from_le_bytes([*a, *b])) * 16;
    let part = u32::from(*c);
    let _ = open_part(&key, blob, part, plain_len, rest);
    if let Ok(salt) = part_salt(rest) {
        let first = usize::from(*c % 4);
        let _ = open_segments(&key, blob, part, &salt, plain_len, first, rest.get(36..).unwrap_or_default());
    }
});
