//! A relay's delivery event, posted to the server by anyone (decision 0102). Any input is
//! passed over or read; what is read keeps its limits.

#![no_main]

use scribant_smtp::relay_events::{self, MAX_MESSAGE_ID, MAX_TOKEN, MAX_WORDS};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Some(event) = relay_events::read(data) {
        assert!(!event.signed.token.is_empty() && event.signed.token.len() <= MAX_TOKEN);
        assert!(event.recipient.contains('@') && event.recipient.len() <= 254);
        assert_eq!(event.recipient, event.recipient.to_lowercase());
        assert!(!event.message_id.is_empty() && event.message_id.len() <= MAX_MESSAGE_ID);
        assert!(!event.message_id.starts_with('<'));
        assert!(event.words.chars().count() <= MAX_WORDS);
        assert!(!event.words.chars().any(char::is_control));
    }
});
