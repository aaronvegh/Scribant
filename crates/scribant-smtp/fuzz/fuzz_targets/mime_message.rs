//! A whole message from anyone on the internet, read and its HTML sanitised (decision 0098):
//! whatever arrives is read or refused without panicking, what is read keeps the item's limits,
//! and nothing that loads or runs survives in the HTML.

#![no_main]

use scribant_smtp::message::{self, MAX_ATTACHMENTS, MAX_SUBJECT};
use libfuzzer_sys::fuzz_target;

/// A kept tag's attributes as the sanitiser writes them, `name="value"`: what stands before
/// each value (its name, after any attributes that have no value), and the value.
fn attributes(tag: &str) -> Vec<(&str, &str)> {
    let mut rest = tag.split_once(' ').map_or("", |(_, rest)| rest);
    let mut found = Vec::new();
    while let Some((names, after)) = rest.split_once("=\"") {
        let (value, next) = after.split_once('"').unwrap_or((after, ""));
        found.push((names, value));
        rest = next;
    }
    // Attributes with no value after the last one that has.
    found.push((rest, ""));
    found
}

fuzz_target!(|data: &[u8]| {
    let Some(m) = message::read(data) else {
        return;
    };
    assert!(m.subject.chars().count() <= MAX_SUBJECT);
    assert!(m.attachments.len() <= MAX_ATTACHMENTS);
    assert!(m.attachment_count >= m.attachments.len());
    for a in &m.attachments {
        assert!(!a.name.is_empty() && !a.name.contains('/') && !a.name.contains('\\'));
    }
    if let Some(html) = m.html {
        // Text has every `<` escaped, so each `<` left starts a tag the sanitiser kept.
        for tag in html.html.to_lowercase().split('<').skip(1) {
            let tag = tag.split('>').next().unwrap_or_default();
            assert!(!tag.starts_with("script") && !tag.starts_with("iframe"));
            // What a browser would act on is an attribute's name and an address's scheme,
            // which it reads past spaces and control characters. The same letters inside a
            // value are only words: `alt="read on"` runs nothing, and
            // `https://x.example/javascript:` loads no script.
            for (names, value) in attributes(tag) {
                for name in names.split_whitespace() {
                    assert!(
                        !name.starts_with("on"),
                        "an event attribute survived: {tag}"
                    );
                }
                let scheme: String = value
                    .chars()
                    .filter(|c| !c.is_ascii_whitespace() && !c.is_ascii_control())
                    .collect();
                assert!(
                    !scheme.starts_with("javascript:"),
                    "a script's address survived: {tag}"
                );
            }
            for attribute in [" src=\"http", " src=\"//", " background="] {
                assert!(!tag.contains(attribute), "something loads by itself: {tag}");
            }
        }
    }
});
