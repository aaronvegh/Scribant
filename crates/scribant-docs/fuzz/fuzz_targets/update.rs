//! Any bytes, as an update and a state vector an editor sends (decision 0107): reading them,
//! applying them to an empty document and to one with text in it, and answering them as a
//! state vector, fail cleanly unless they are genuine. So do checking them as a commenter's
//! contribution, and reading them as a version's snapshot and a cursor (decision 0108).
//!
//! `yrs` panics on some bytes that are not genuine. `scribant-docs` catches that, answers with
//! an error, and stops using the document (decision 0107), and this target holds it to that:
//! a panic caught there is not a fault here, and what the sanitizer then sees is checked,
//! such as the half-changed document being dropped. The fuzzer's own hook would stop at any
//! panic, so it is taken away. A panic that nothing catches still ends the run (decision 0117).
//! Set `SCRIBANT_FUZZ_PANICS` to print each panic while looking into one input.
#![no_main]

use scribant_docs::{
    Document, check_cursor, check_snapshot, check_state_vector, check_update, is_empty_update,
};

libfuzzer_sys::fuzz_target!(
    init: {
        let print = std::env::var_os("SCRIBANT_FUZZ_PANICS").is_some();
        std::panic::set_hook(Box::new(move |panic| {
            if print {
                eprintln!("{panic}");
            }
        }));
    },
    |data: &[u8]| {
        every_use(data);
    }
);

fn every_use(data: &[u8]) {
    let _ = check_update(data);
    let _ = is_empty_update(data);
    let _ = check_state_vector(data);
    let _ = check_snapshot(data);
    let _ = check_cursor(data);
    let mut empty = Document::new();
    let _ = empty.apply(data);
    let _ = empty.xml();
    let _ = empty.encode();
    // A document with text, edited by two replicas, so that the update can refer to it.
    let Ok(mut held) = Document::from_updates([TEXT]) else {
        return;
    };
    let _ = held.diff(data);
    let _ = held.check_contribution(data, "0190d5f2-0000-7000-8000-00000000000c");
    if let Ok(then) = held.at(data) {
        let _ = then.xml();
    }
    let _ = held.apply(data);
    let _ = held.xml();
    let _ = held.state_vector();
    let _ = held.comments();
    let _ = held.suggestions();
    let _ = held.resolve_suggestion("s1", true);
}

/// "Hello, café ☕" in one paragraph, as Tiptap writes it: from `make_seeds`.
static TEXT: &[u8] = include_bytes!("../seeds/update/text");
