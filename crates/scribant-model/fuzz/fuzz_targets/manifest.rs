//! A plugin manifest arrives from a client when a plugin is installed (spec 4.4, 4.9). Any input
//! must be refused cleanly or accepted. An accepted type must survive the JSON round trip the
//! store makes, unchanged; an accepted role must come back the same from what the store keeps of
//! it (its verbs and types). The same text is also read as a whole plugin manifest, with
//! `[plugin]` and `[scopes]` (decision 0029): if accepted, the declarations it passes on for
//! registering must read back as the same declarations.

#![no_main]

use scribant_model::{Manifest, PluginManifest, RawRoleDecl, RoleDecl, TypeDecl};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if let Ok(plugin) = PluginManifest::parse(text) {
        let passed_on = Manifest::parse(&plugin.declarations_text)
            .unwrap_or_else(|e| panic!("a plugin's declarations were refused on reading: {e}"));
        let names = |m: &Manifest| {
            (
                m.types.iter().map(|t| t.to_json()).collect::<Vec<_>>(),
                m.roles.clone(),
                m.annotations.iter().map(|k| k.to_json()).collect::<Vec<_>>(),
            )
        };
        assert_eq!(names(&passed_on), names(&plugin.declarations));
    }
    let Ok(manifest) = Manifest::parse(text) else {
        return;
    };
    for decl in manifest.types {
        let stored = decl.to_json();
        let reread = TypeDecl::from_json(stored.clone())
            .unwrap_or_else(|e| panic!("a stored declaration was refused on reading: {e}"));
        assert_eq!(
            reread.raw(),
            decl.raw(),
            "the JSON round trip changed the declaration"
        );
        assert_eq!(reread.to_json(), stored);
    }
    for role in manifest.roles {
        let kept = RawRoleDecl {
            verbs: role.verbs.iter().cloned().collect(),
            types: role
                .types
                .as_ref()
                .map(|t| t.iter().map(ToString::to_string).collect()),
        };
        let reread = RoleDecl::from_raw(role.name.as_str(), kept)
            .unwrap_or_else(|e| panic!("a stored role was refused on reading: {e}"));
        assert_eq!(reread, role, "the stored form changed the role");
    }
});
