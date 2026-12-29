//! A reply line from a server Scribant sends mail to (decision 0099), which may be anyone's.
//! Any input is refused cleanly or read; what is read is a code from 200 to 599 and one line
//! of text, within the limit.

#![no_main]

use scribant_smtp::client::{self, ServerReply};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(line) = client::parse_reply_line(data) else {
        return;
    };
    assert!((200..600).contains(&line.code));
    assert!(line.text.len() <= client::MAX_REPLY_LINE);
    assert!(!line.text.contains(['\r', '\n', '\0']));
    let reply = ServerReply {
        code: line.code,
        text: line.text.to_owned(),
    };
    if let Some(enhanced) = reply.enhanced() {
        assert!(reply.text.starts_with(enhanced));
    }
    let _ = client::Offers::read(&["mx".to_owned(), line.text.to_owned()]);
});
