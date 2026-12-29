//! A command line from anyone on the internet (decision 0098). Any input is refused cleanly or
//! read; what is read keeps the limits it was checked against.

#![no_main]

use scribant_smtp::command::{self, Command};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(command) = command::parse(data) else {
        return;
    };
    assert!(data.len() <= command::MAX_COMMAND_LEN);
    match command {
        Command::Mail { from: Some(mailbox), .. } | Command::Rcpt(mailbox) => {
            assert!(!mailbox.local.is_empty());
            assert!(mailbox.local.len() <= 66, "a local part is at most 64 octets, with quotes");
            assert!(mailbox.domain.len() <= 255);
            assert_eq!(mailbox.domain, mailbox.domain.to_lowercase());
        }
        Command::Ehlo(name) | Command::Helo(name) => {
            assert!(!name.is_empty() && name.len() <= 255 && !name.contains(' '));
        }
        _ => {}
    }
});
