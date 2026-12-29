//! An enrolment link arrives from a camera, scanning whatever QR code it is pointed at, and
//! from any app that opens a `coldline:` link (spec 5.3, 10.3, decision 0136). Any input must be
//! refused cleanly or accepted; an accepted link is written in one form, which reads back as
//! the same link, and keeps within the limits it was read against.

#![no_main]

use scribant_model::EnrolmentLink;
use scribant_model::enrolment_link::MAX_LINK_LEN;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let Ok(link) = EnrolmentLink::parse(text) else {
        return;
    };
    let written = link.to_string();
    assert!(written.len() <= MAX_LINK_LEN, "a link read grew past the limit when written");
    let again = EnrolmentLink::parse(&written)
        .unwrap_or_else(|e| panic!("a written link was refused: {e}"));
    assert_eq!(again, link, "reading a written link changed it");
    assert_eq!(again.to_string(), written);
    assert!(
        written.bytes().all(|b| b.is_ascii_graphic() && !matches!(b, b'%' | b'#' | b'+')),
        "a written link holds a character that needs escaping"
    );
    assert!(!link.address().is_empty());
    assert!(!link.address().contains(['/', '@', '?', '#', '%', '&', '=']));
});
