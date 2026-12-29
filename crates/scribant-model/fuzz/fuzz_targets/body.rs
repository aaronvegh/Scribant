//! An object body arrives from a client on every create and edit (spec 4.2). It is checked
//! against a type that uses every field kind. Any input must be refused cleanly or accepted; an
//! accepted body is in canonical form, so checking it again must give the same result.

#![no_main]

use std::sync::LazyLock;

use scribant_model::{Manifest, TypeDecl, validate_body};
use libfuzzer_sys::fuzz_target;

const MANIFEST: &str = r#"
[type."fuzz.everything"]
version = 1

[type."fuzz.everything".fields]
title    = { kind = "text", required = true, min = 1, max = 50, pattern = "[A-Za-z0-9 ]+" }
notes    = { kind = "markdown", max = 2000 }
body     = { kind = "rich_text", max = 2000 }
count    = { kind = "integer", min = -5, max = 1000, default = 0 }
price    = { kind = "decimal", min = "0", max = "99999.99" }
done     = { kind = "boolean" }
due      = { kind = "date" }
at       = { kind = "datetime" }
took     = { kind = "duration", min = 0, max = 86400000 }
status   = { kind = "enum", options = ["open", "closed"], default = "open" }
labels   = { kind = "tags", max = 5 }
fixed    = { kind = "tags", options = ["a", "b", "c"] }
related  = { kind = "ref", to = ["fuzz.everything"] }
anything = { kind = "ref" }
who      = { kind = "principal" }
file     = { kind = "file" }
steps    = { kind = "list", max = 10, of = { kind = "record", fields = { name = { kind = "text", required = true }, owner = { kind = "principal" }, sub = { kind = "list", of = { kind = "integer" } } } } }
"#;

static DECL: LazyLock<TypeDecl> = LazyLock::new(|| {
    Manifest::parse(MANIFEST)
        .expect("the fuzz type is valid")
        .types
        .remove(0)
});

fuzz_target!(|data: &[u8]| {
    let Ok(body) = serde_json::from_slice::<serde_json::Value>(data) else {
        return;
    };
    let Ok(valid) = validate_body(&DECL, &body) else {
        return;
    };
    let again = validate_body(&DECL, &valid.body)
        .unwrap_or_else(|e| panic!("a canonical body was refused: {e}"));
    assert_eq!(again, valid, "checking a canonical body changed it");
});
