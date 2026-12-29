//! An email address arrives from people who type it and from the SMTP gateway (spec 4.8, 8.3).
//! Any input must be refused cleanly or accepted; an accepted address is normalised, so reading
//! it again gives the same address, and it keeps the limits it was checked against.

#![no_main]

use scribant_model::EmailAddress;
use scribant_model::email::{MAX_ADDRESS_LEN, MAX_LOCAL_LEN};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let Ok(address) = EmailAddress::parse(text) else {
        return;
    };
    let again = EmailAddress::parse(address.as_str())
        .unwrap_or_else(|e| panic!("a normalised address was refused: {e}"));
    assert_eq!(again, address, "reading a normalised address changed it");
    let text = address.as_str();
    assert!(text.len() <= MAX_ADDRESS_LEN);
    assert!(address.local().len() <= MAX_LOCAL_LEN);
    assert_eq!(format!("{}@{}", address.local(), address.domain()), text);
    assert!(
        !text
            .bytes()
            .any(|b| b.is_ascii_uppercase() || !b.is_ascii_graphic())
    );
});
