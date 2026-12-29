//! A bounce, from anyone's server (decision 0099). Any input is passed over or read; what is
//! read keeps its limits.

#![no_main]

use scribant_smtp::report::{self, MAX_DIAGNOSTIC, MAX_RECIPIENTS};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let checked = |recipients: &[report::Recipient]| {
        assert!(recipients.len() <= MAX_RECIPIENTS);
        for r in recipients {
            assert!(r.address.contains('@') && r.address.len() <= 254);
            assert_eq!(r.address, r.address.to_lowercase());
            assert!(matches!(r.status.as_bytes().first(), Some(b'2' | b'4' | b'5')));
            if let Some(d) = &r.diagnostic {
                assert!(d.chars().count() <= MAX_DIAGNOSTIC);
                assert!(!d.chars().any(char::is_control));
            }
        }
    };
    checked(&report::statuses(&String::from_utf8_lossy(data)));
    if let Some(read) = report::read(data) {
        assert!(!read.recipients.is_empty());
        checked(&read.recipients);
    }
});
