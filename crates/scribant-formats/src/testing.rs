//! Documents made at random for the converters' property tests.

#![allow(clippy::unwrap_used, reason = "tests")]

use proptest::prelude::*;
use serde_json::{Value, json};

/// The id the documents' mentions and images use.
pub(crate) const ID: &str = "0190a4e2-3c4d-7e8f-9a0b-1c2d3e4f5a6b";

/// A document of one to five blocks; with `spans`, tables have merged cells and header cells
/// in any row.
pub(crate) fn document(spans: bool) -> impl Strategy<Value = Value> {
    proptest::collection::vec(block(spans), 1..6)
        .prop_map(|content| json!({ "type": "doc", "content": content }))
}

/// Fits each cell's spans to the table, as an editor does: within its rows, and over no
/// other cell.
fn fit_rows(rows: &mut [Value]) {
    let count = rows.len();
    let mut taken = vec![vec![false; 64]; count];
    for r in 0..count {
        let mut c = 0;
        for cell in rows[r]["content"].as_array_mut().unwrap() {
            while taken[r][c] {
                c += 1;
            }
            let mut columns = usize::try_from(cell["attrs"]["colspan"].as_u64().unwrap()).unwrap();
            while columns > 1 && (c..c + columns).any(|x| taken[r][x]) {
                columns -= 1;
            }
            let mut down = usize::try_from(cell["attrs"]["rowspan"].as_u64().unwrap())
                .unwrap()
                .min(count - r);
            while down > 1 && (r..r + down).any(|y| (c..c + columns).any(|x| taken[y][x])) {
                down -= 1;
            }
            for row in taken.iter_mut().skip(r).take(down) {
                for slot in row.iter_mut().skip(c).take(columns) {
                    *slot = true;
                }
            }
            cell["attrs"]["colspan"] = Value::from(columns);
            cell["attrs"]["rowspan"] = Value::from(down);
            c += columns;
        }
    }
    // Rectangular, as the editor keeps a table: a hole is an empty cell.
    let width = taken
        .iter()
        .map(|r| r.iter().rposition(|t| *t).map_or(0, |i| i + 1))
        .max()
        .unwrap_or(0);
    let mut starts: Vec<Vec<(usize, Value)>> = vec![Vec::new(); count];
    let mut seen = vec![vec![false; 64]; count];
    for (r, row) in rows.iter().enumerate() {
        let mut c = 0;
        for cell in row["content"].as_array().unwrap() {
            while seen[r][c] {
                c += 1;
            }
            let columns = usize::try_from(cell["attrs"]["colspan"].as_u64().unwrap()).unwrap();
            let down = usize::try_from(cell["attrs"]["rowspan"].as_u64().unwrap()).unwrap();
            for row_seen in seen.iter_mut().skip(r).take(down) {
                for slot in row_seen.iter_mut().skip(c).take(columns) {
                    *slot = true;
                }
            }
            starts[r].push((c, cell.clone()));
            c += columns;
        }
    }
    for (r, row) in rows.iter_mut().enumerate() {
        for (c, filled) in seen[r].iter().enumerate().take(width) {
            if !filled {
                starts[r].push((c, json!({ "type": "tableCell", "attrs": { "colspan": 1, "rowspan": 1 }, "content": [{ "type": "paragraph" }] })));
            }
        }
        starts[r].sort_by_key(|(c, _)| *c);
        row["content"] = Value::Array(starts[r].drain(..).map(|(_, cell)| cell).collect());
    }
}

pub(crate) fn words() -> impl Strategy<Value = String> {
    "([a-z]|[A-Z0-9]| |  |\t|[-*_`~#+=|!&<>\\[\\]().\\\\:;]|é|👍){1,12}"
}

pub(crate) fn text() -> impl Strategy<Value = Value> {
    let marks = prop_oneof![
        4 => proptest::sample::subsequence(vec!["bold", "italic", "underline", "strike"], 0..=4)
            .prop_map(|m| m.into_iter().map(|t| json!({ "type": t })).collect::<Vec<_>>()),
        1 => Just(vec![json!({ "type": "code" })]),
    ];
    let link = proptest::option::weighted(
        0.2,
        prop_oneof![
            Just("https://example.com/a"),
            Just("https://example.com/(a)"),
            Just("mailto:a@b.c")
        ],
    );
    (words(), marks, link).prop_map(|(text, mut marks, link)| {
        if let Some(href) = link.filter(|_| marks.first().is_none_or(|m| m["type"] != "code")) {
            marks.insert(0, json!({ "type": "link", "attrs": { "href": href } }));
        }
        let mut node = json!({ "type": "text", "text": text });
        if !marks.is_empty() {
            node["marks"] = Value::Array(marks);
        }
        node
    })
}

pub(crate) fn inline_node() -> impl Strategy<Value = Value> {
    prop_oneof![
        8 => text(),
        1 => Just(json!({ "type": "hardBreak" })),
        1 => "[a-zA-Z][a-zA-Z *_\\[\\]]{0,8}[a-zA-Z]".prop_map(|label| json!({ "type": "mention", "attrs": { "kind": "user", "id": ID, "label": label } })),
        1 => Just(json!({ "type": "mention", "attrs": { "kind": "here", "id": null, "label": "here" } })),
        1 => "[a-zA-Z *\\]!]{0,10}".prop_map(|alt| json!({ "type": "image", "attrs": { "file": ID, "alt": alt } })),
    ]
}

pub(crate) fn paragraph() -> impl Strategy<Value = Value> {
    proptest::collection::vec(inline_node(), 0..6)
        .prop_map(|content| json!({ "type": "paragraph", "content": content }))
}

/// A cell of one paragraph. With `spans`, it may span rows and columns, and be a header
/// cell whatever `header` says.
pub(crate) fn cell(header: bool, spans: bool) -> impl Strategy<Value = Value> {
    let most = if spans { 3u64 } else { 1 };
    (paragraph(), 1..=most, 1..=most, any::<bool>()).prop_map(move |(p, colspan, rowspan, any)| {
        let kind = if (spans && any) || (!spans && header) {
            "tableHeader"
        } else {
            "tableCell"
        };
        json!({ "type": kind, "attrs": { "colspan": colspan, "rowspan": rowspan }, "content": [p] })
    })
}

pub(crate) fn block(spans: bool) -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        6 => paragraph(),
        1 => (1u64..=3, proptest::collection::vec(inline_node(), 0..4))
            .prop_map(|(level, content)| json!({ "type": "heading", "attrs": { "level": level }, "content": content })),
        1 => (proptest::option::of("[a-z]{1,6}"), "([a-z `~]|\n){0,20}").prop_map(|(language, text)| {
            let content = if text.is_empty() { json!([]) } else { json!([{ "type": "text", "text": text }]) };
            json!({ "type": "codeBlock", "attrs": { "language": language }, "content": content })
        }),
        1 => Just(json!({ "type": "horizontalRule" })),
        1 => (1usize..4).prop_flat_map(move |width| (
            proptest::collection::vec(cell(true, spans), width),
            proptest::collection::vec(proptest::collection::vec(cell(false, spans), width), 0..3),
        )).prop_map(|(head, body)| {
            let mut rows = vec![json!({ "type": "tableRow", "content": head })];
            rows.extend(body.into_iter().map(|r| json!({ "type": "tableRow", "content": r })));
            fit_rows(&mut rows);
            json!({ "type": "table", "content": rows })
        }),
    ];
    leaf.prop_recursive(3, 24, 4, |inner| {
        let item = (paragraph(), proptest::collection::vec(inner.clone(), 0..3)).prop_map(|(p, mut rest)| {
            rest.insert(0, p);
            json!({ "type": "listItem", "content": rest })
        }).boxed();
        prop_oneof![
            proptest::collection::vec(inner.clone(), 1..3)
                .prop_map(|c| json!({ "type": "blockquote", "content": c })),
            proptest::collection::vec(item.clone(), 1..3)
                .prop_map(|c| json!({ "type": "bulletList", "content": c })),
            (1u64..12, proptest::collection::vec(item, 1..3))
                .prop_map(|(start, c)| json!({ "type": "orderedList", "attrs": { "start": start }, "content": c })),
        ]
    })
}
