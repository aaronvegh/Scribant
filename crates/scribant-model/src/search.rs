//! What search reads of an object (spec 4.4, 6.4, decision 0035): its title and the text of the
//! fields its type marks `searchable`.
//!
//! The title is a searchable plain-text field named `name` or `title`, which every built-in
//! type with a name has; it is shown with each result and weighs more in ranking. Everything
//! else searchable is the object's text. Rich text is read as its plain text, so formatting
//! and node names are never matched. Fields in records, and in records in lists, are read when
//! marked searchable. A hidden field (decision 0030) is never in the body, and holds people,
//! never text, so nothing here can show it.

use serde_json::Value;

use crate::rich_text;
use crate::schema::{FieldKind, Fields, TypeDecl};

/// The fields that can be an object's title, in the order they are tried.
const TITLE_FIELDS: [&str; 2] = ["name", "title"];

/// What search reads of an object.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Searchable {
    /// Its title, if its type has one and it is set.
    pub title: Option<String>,
    /// The text of its other searchable fields, one field to a line.
    pub text: String,
}

/// What search reads of `body`, an object of the type `decl` declares.
#[must_use]
pub fn searchable(decl: &TypeDecl, body: &Value) -> Searchable {
    let mut found = Searchable::default();
    let title_field = TITLE_FIELDS.into_iter().find(|name| {
        decl.fields.iter().any(|(field_name, field)| {
            field_name.as_str() == *name
                && field.searchable
                && matches!(field.kind, FieldKind::Text { .. })
        })
    });
    for (name, field) in &decl.fields {
        let Some(value) = body.get(name.as_str()) else {
            continue;
        };
        if Some(name.as_str()) == title_field {
            found.title = value.as_str().map(str::to_owned);
            continue;
        }
        read_field(&field.kind, field.searchable, value, &mut found.text);
    }
    found
}

/// Adds what `value`, of `kind`, holds to search, if it is `searchable`, or what its records'
/// searchable fields hold.
fn read_field(kind: &FieldKind, searchable: bool, value: &Value, out: &mut String) {
    match kind {
        FieldKind::Record { fields } => read_record(fields, value, out),
        FieldKind::List { of, .. } => {
            for item in value.as_array().into_iter().flatten() {
                read_field(of, searchable, item, out);
            }
        }
        _ if searchable => {
            let text = match kind {
                FieldKind::RichText { .. } => rich_text::plain_text(value),
                FieldKind::Tags { .. } => value
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" "),
                _ => value.as_str().unwrap_or_default().to_owned(),
            };
            if !text.is_empty() {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&text);
            }
        }
        _ => {}
    }
}

fn read_record(fields: &Fields, value: &Value, out: &mut String) {
    for (name, field) in fields {
        if let Some(inner) = value.get(name.as_str()) {
            read_field(&field.kind, field.searchable, inner, out);
        }
    }
}

/// The longest word kept, in bytes, as the index keeps it: longer ones are not words people
/// type.
pub const MAX_WORD_BYTES: usize = 40;

/// Letters that do not decompose into a base letter and marks, folded as the index folds them.
fn fold_letter(c: char, out: &mut String) {
    match c {
        'ø' => out.push('o'),
        'ß' => out.push_str("ss"),
        'æ' => out.push_str("ae"),
        'œ' => out.push_str("oe"),
        'đ' | 'ð' => out.push('d'),
        'ł' => out.push('l'),
        'þ' => out.push_str("th"),
        'ı' => out.push('i'),
        'ħ' => out.push('h'),
        'ŧ' => out.push('t'),
        _ => out.push(c),
    }
}

/// The words of `text` as search matches them: split at anything that is not a letter or a
/// digit, lowercased, with accents removed, and words longer than [`MAX_WORD_BYTES`] dropped.
/// The server's index splits and folds the same way, so a client matching names locally, as
/// the quick switcher does, agrees with it.
#[must_use]
pub fn words(text: &str) -> Vec<String> {
    use unicode_normalization::UnicodeNormalization as _;
    use unicode_normalization::char::is_combining_mark;
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && w.len() <= MAX_WORD_BYTES)
        .map(|w| {
            let mut folded = String::with_capacity(w.len());
            for c in w.to_lowercase().nfd().filter(|c| !is_combining_mark(*c)) {
                fold_letter(c, &mut folded);
            }
            folded
        })
        .collect()
}

/// Whether `name` matches `query` as search does: every word of the query is a word of the
/// name, and the last may be the start of one. An empty query matches nothing.
#[must_use]
pub fn name_matches(query: &str, name: &str) -> bool {
    let wanted = words(query);
    let have = words(name);
    let Some((last, rest)) = wanted.split_last() else {
        return false;
    };
    rest.iter().all(|w| have.contains(w)) && have.iter().any(|h| h.starts_with(last.as_str()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use serde_json::json;

    use super::*;
    use crate::Manifest;

    fn decl(fields: &str) -> TypeDecl {
        let text =
            format!("[type.\"acme.note\"]\nversion = 1\n\n[type.\"acme.note\".fields]\n{fields}");
        Manifest::parse(&text).unwrap().types.remove(0)
    }

    #[test]
    fn the_title_and_searchable_text_are_read_and_nothing_else() {
        let decl = decl(concat!(
            "title  = { kind = \"text\", searchable = true }\n",
            "body   = { kind = \"rich_text\", searchable = true }\n",
            "labels = { kind = \"tags\", searchable = true }\n",
            "secret = { kind = \"text\" }\n",
            "steps  = { kind = \"list\", of = { kind = \"record\", fields = { what = { kind = \"text\", searchable = true }, code = { kind = \"text\" } } } }\n",
        ));
        let body = json!({
            "title": "Launch plan",
            "body": { "type": "doc", "content": [{ "type": "paragraph", "content": [
                { "type": "text", "text": "Ship ", "marks": [{ "type": "bold" }] },
                { "type": "text", "text": "Friday" }
            ] }] },
            "labels": ["urgent", "ops"],
            "secret": "hunter2",
            "steps": [{ "what": "freeze", "code": "x1" }, { "what": "deploy", "code": "x2" }]
        });
        let found = searchable(&decl, &body);
        assert_eq!(found.title.as_deref(), Some("Launch plan"));
        for word in ["Ship Friday", "urgent ops", "freeze", "deploy"] {
            assert!(found.text.contains(word), "{word} in {:?}", found.text);
        }
        for word in ["hunter2", "x1", "bold", "paragraph", "Launch"] {
            assert!(!found.text.contains(word), "{word} in {:?}", found.text);
        }
    }

    #[test]
    fn a_title_must_be_searchable_plain_text() {
        let decl =
            decl("name = { kind = \"text\" }\nsummary = { kind = \"text\", searchable = true }\n");
        let found = searchable(&decl, &json!({ "name": "Hidden name", "summary": "Shown" }));
        assert_eq!(found.title, None);
        assert_eq!(found.text, "Shown");
    }

    #[test]
    fn words_are_split_lowercased_and_folded() {
        assert_eq!(
            words("Café Ørsted—STRASSE straße"),
            ["cafe", "orsted", "strasse", "strasse"]
        );
        assert_eq!(words("re: Q3-plan, v2!"), ["re", "q3", "plan", "v2"]);
        assert!(words(&"x".repeat(41)).is_empty());
        assert!(name_matches("orsted caf", "Café Ørsted"));
        assert!(!name_matches("orst caf", "Café Ørsted"));
        assert!(name_matches("cafe ors", "Café Ørsted"));
        assert!(!name_matches("ors cafx", "Café Ørsted"));
        assert!(!name_matches("", "Café"));
    }
}
