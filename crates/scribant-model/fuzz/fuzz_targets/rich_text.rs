//! A rich-text document arrives from a client in every message and mail body (spec 8.1,
//! decision 0027). Any input must be refused cleanly or accepted; an accepted document is in
//! canonical form, so checking it again must give the same result, and its plain text can be
//! taken without failing.

#![no_main]

use scribant_model::rich_text::{plain_text, validate};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(data) else {
        return;
    };
    let Ok((canonical, summary, refs)) = validate(&value) else {
        return;
    };
    let again = validate(&canonical)
        .unwrap_or_else(|e| panic!("a canonical document was refused: {e:?}"));
    assert_eq!(
        again,
        (canonical.clone(), summary, refs),
        "checking a canonical document changed it"
    );
    let _ = plain_text(&canonical);
});
