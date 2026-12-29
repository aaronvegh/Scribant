#![allow(clippy::unwrap_used, reason = "tests")]

use std::io::{Cursor, Write as _};

use proptest::prelude::*;
use scribant_model::rich_text::validate_document;
use serde_json::{Map, Value, json};

use super::*;
use crate::testing::{ID, document};

fn png() -> Vec<u8> {
    let mut bytes = Vec::new();
    image::RgbImage::new(3, 2)
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    bytes
}

#[allow(
    clippy::unnecessary_wraps,
    reason = "the writer asks for each picture, which may be missing"
)]
fn picture(_: &str) -> Option<Picture> {
    Some(Picture {
        bytes: png(),
        media_type: "image/png".into(),
    })
}

/// A document as an editor holds it, with every image shown as one file: neighbouring runs
/// with the same marks joined, and marks in one order.
fn normal(node: &Value) -> Value {
    let Some(map) = node.as_object() else {
        return node.clone();
    };
    let mut out = Map::new();
    for (key, value) in map {
        match key.as_str() {
            "content" => {
                let mut content: Vec<Value> = Vec::new();
                for child in value.as_array().unwrap().iter().map(normal) {
                    if let Some(last) = content.last_mut()
                        && last["type"] == "text"
                        && child["type"] == "text"
                        && last.get("marks") == child.get("marks")
                    {
                        let joined = format!(
                            "{}{}",
                            last["text"].as_str().unwrap(),
                            child["text"].as_str().unwrap()
                        );
                        last["text"] = Value::from(joined);
                    } else {
                        content.push(child);
                    }
                }
                out.insert(key.clone(), Value::Array(content));
            }
            "marks" => {
                let mut marks = value.as_array().unwrap().clone();
                marks.sort_by_key(|m| m["type"].as_str().unwrap().to_owned());
                out.insert(key.clone(), Value::Array(marks));
            }
            "attrs" if map["type"] == "image" => {
                out.insert(key.clone(), json!({ "file": ID, "alt": value["alt"] }));
            }
            _ => {
                out.insert(key.clone(), value.clone());
            }
        }
    }
    Value::Object(out)
}

fn round_trip(doc: &Value) -> Imported {
    let (doc, ..) = validate_document(doc).unwrap();
    let file = export(&doc, "A title", &mut picture).unwrap();
    let back = import(&file).unwrap();
    let (got, want) = (normal(&back.content), normal(&doc));
    if let Some(path) = difference(&got, &want, "doc") {
        panic!(
            "{path}\nread:  {}\nwrote: {}",
            pick(&got, &path),
            pick(&want, &path)
        );
    }
    back
}

/// Where two values first differ.
fn difference(left: &Value, right: &Value, path: &str) -> Option<String> {
    match (left, right) {
        (Value::Object(ours), Value::Object(theirs)) => {
            let keys: std::collections::BTreeSet<&String> =
                ours.keys().chain(theirs.keys()).collect();
            keys.into_iter()
                .find_map(|key| match (ours.get(key), theirs.get(key)) {
                    (Some(one), Some(other)) => difference(one, other, &format!("{path}.{key}")),
                    _ => Some(format!("{path}.{key}")),
                })
        }
        (Value::Array(ours), Value::Array(theirs)) => {
            (0..ours.len().max(theirs.len())).find_map(|at| match (ours.get(at), theirs.get(at)) {
                (Some(one), Some(other)) => difference(one, other, &format!("{path}[{at}]")),
                _ => Some(format!("{path}[{at}]")),
            })
        }
        _ => (left != right).then(|| path.to_owned()),
    }
}

/// The value at a path `difference` gave, or its parent.
fn pick(value: &Value, path: &str) -> String {
    let mut at = value;
    let parts: Vec<&str> = path.split(['.', '[']).skip(1).collect();
    for part in parts.iter().take(parts.len().saturating_sub(1)) {
        let next = match part.strip_suffix(']') {
            Some(i) => at.get(i.parse::<usize>().unwrap()),
            None => at.get(*part),
        };
        match next {
            Some(n) => at = n,
            None => break,
        }
    }
    at.to_string()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Whatever the format holds reads back as it was written.
    #[test]
    fn documents_round_trip(doc in document(true)) {
        round_trip(&doc);
    }
}

#[test]
fn an_image_shown_twice_is_one_file() {
    let image = json!({ "type": "image", "attrs": { "file": ID, "alt": "A chart" } });
    let back = round_trip(&json!({ "type": "doc", "content": [
        { "type": "paragraph", "content": [image, { "type": "text", "text": " and " }, image] },
        { "type": "table", "content": [{ "type": "tableRow", "content": [{ "type": "tableCell", "content": [
            { "type": "table", "content": [{ "type": "tableRow", "content": [{ "type": "tableCell", "content": [{ "type": "paragraph" }] }] }] }
        ] }] }] }
    ] }));
    assert_eq!(back.images.len(), 1);
    assert_eq!(back.images[0].media_type, "image/png");
    assert_eq!(back.images[0].bytes, png());
    let placeholder = back.images[0].placeholder.to_string();
    assert_eq!(
        back.content["content"][0]["content"][0]["attrs"]["file"],
        placeholder
    );
    assert_eq!(
        back.content["content"][0]["content"][2]["attrs"]["file"],
        placeholder
    );
}

#[test]
fn an_image_without_its_file_keeps_its_description() {
    let doc = json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [
        { "type": "image", "attrs": { "file": ID, "alt": "A chart" } }
    ] }] });
    let (doc, ..) = validate_document(&doc).unwrap();
    let back = import(&export(&doc, "", &mut |_| None).unwrap()).unwrap();
    assert_eq!(
        back.content["content"][0]["content"],
        json!([{ "type": "text", "text": "A chart" }])
    );
    assert!(back.images.is_empty());
}

#[test]
fn one_document_always_makes_the_same_file() {
    let doc = json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Same" }] }] });
    assert_eq!(
        export(&doc, "t", &mut picture).unwrap(),
        export(&doc, "t", &mut picture).unwrap()
    );
}

/// A package of the parts given, as Word would zip them.
fn package(parts: &[(&str, &str)], extra: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, text) in parts {
        zip.start_file(*name, options).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    for (name, bytes) in extra {
        zip.start_file(*name, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#;

fn word_file(body: &str) -> Vec<u8> {
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document {W}><w:body>{body}<w:sectPr/></w:body></w:document>"#
    );
    let styles = format!(
        r#"<w:styles {W}>
        <w:style w:type="paragraph" w:styleId="Titre1"><w:name w:val="heading 1"/></w:style>
        <w:style w:type="paragraph" w:styleId="Sub"><w:name w:val="Sub heading"/><w:basedOn w:val="Titre2"/></w:style>
        <w:style w:type="paragraph" w:styleId="Titre2"><w:name w:val="Heading 2"/></w:style>
        <w:style w:type="paragraph" w:styleId="Citation"><w:name w:val="Quote"/></w:style>
        <w:style w:type="paragraph" w:styleId="Puce"><w:name w:val="List Bullet"/><w:pPr><w:numPr><w:numId w:val="2"/></w:numPr></w:pPr></w:style>
        <w:style w:type="character" w:styleId="Fort"><w:name w:val="Strong"/></w:style>
        <w:style w:type="character" w:styleId="Lien"><w:name w:val="Hyperlink"/><w:rPr><w:u w:val="single"/></w:rPr></w:style>
        </w:styles>"#
    );
    let numbering = format!(
        r#"<w:numbering {W}>
        <w:abstractNum w:abstractNumId="7"><w:lvl w:ilvl="0"><w:start w:val="4"/><w:numFmt w:val="decimal"/></w:lvl><w:lvl w:ilvl="1"><w:numFmt w:val="bullet"/></w:lvl></w:abstractNum>
        <w:abstractNum w:abstractNumId="8"><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/></w:lvl></w:abstractNum>
        <w:num w:numId="1"><w:abstractNumId w:val="7"/></w:num>
        <w:num w:numId="2"><w:abstractNumId w:val="8"/></w:num>
        </w:numbering>"#
    );
    package(
        &[
            ("[Content_Types].xml", "<Types/>"),
            (
                "_rels/.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="/word/document.xml"/></Relationships>"#,
            ),
            (
                "word/_rels/document.xml.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
                <Relationship Id="s" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
                <Relationship Id="n" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/>
                <Relationship Id="web" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/a" TargetMode="External"/>
                <Relationship Id="bad" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="javascript:alert(1)" TargetMode="External"/>
                <Relationship Id="pic" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/../media/chart.png"/>
                <Relationship Id="emf" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/logo.emf"/>
                </Relationships>"#,
            ),
            ("word/document.xml", &document),
            ("word/styles.xml", &styles),
            ("word/numbering.xml", &numbering),
            ("word/media/logo.emf", "not an image"),
        ],
        &[("word/media/chart.png", &png())],
    )
}

fn read_body(body: &str) -> Value {
    import(&word_file(body)).unwrap().content["content"].clone()
}

#[test]
fn a_word_document_reads_by_its_styles_and_numbering() {
    let content = read_body(concat!(
        r#"<w:p><w:pPr><w:pStyle w:val="Titre1"/></w:pPr><w:r><w:t>Plan</w:t></w:r></w:p>"#,
        r#"<w:p><w:pPr><w:pStyle w:val="Sub"/></w:pPr><w:r><w:t>Based on a heading</w:t></w:r></w:p>"#,
        r#"<w:p><w:pPr><w:outlineLvl w:val="4"/></w:pPr><w:r><w:t>Deep</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:rPr><w:rStyle w:val="Fort"/></w:rPr><w:t xml:space="preserve">Strong </w:t></w:r><w:r><w:rPr><w:b w:val="0"/><w:i/></w:rPr><w:t>not bold</w:t></w:r><w:r><w:rPr><w:rFonts w:ascii="Consolas"/></w:rPr><w:t>code</w:t></w:r></w:p>"#,
        r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>four</w:t></w:r></w:p>"#,
        r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>under</w:t></w:r></w:p>"#,
        r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>five</w:t></w:r></w:p>"#,
        r#"<w:p><w:pPr><w:pStyle w:val="Puce"/></w:pPr><w:r><w:t>by style</w:t></w:r></w:p>"#,
        r#"<w:p><w:pPr><w:pStyle w:val="Citation"/></w:pPr><w:r><w:t>one</w:t></w:r></w:p>"#,
        r#"<w:p><w:pPr><w:pStyle w:val="Citation"/></w:pPr><w:r><w:t>two</w:t></w:r></w:p>"#,
        r#"<w:p><w:pPr><w:pBdr><w:bottom w:val="single"/></w:pBdr></w:pPr></w:p>"#,
    ));
    assert_eq!(
        content,
        json!([
            { "type": "heading", "attrs": { "level": 1 }, "content": [{ "type": "text", "text": "Plan" }] },
            { "type": "heading", "attrs": { "level": 2 }, "content": [{ "type": "text", "text": "Based on a heading" }] },
            { "type": "heading", "attrs": { "level": 3 }, "content": [{ "type": "text", "text": "Deep" }] },
            { "type": "paragraph", "content": [
                { "type": "text", "text": "Strong ", "marks": [{ "type": "bold" }] },
                { "type": "text", "text": "not bold", "marks": [{ "type": "italic" }] },
                { "type": "text", "text": "code", "marks": [{ "type": "code" }] }
            ] },
            { "type": "orderedList", "attrs": { "start": 4 }, "content": [
                { "type": "listItem", "content": [
                    { "type": "paragraph", "content": [{ "type": "text", "text": "four" }] },
                    { "type": "bulletList", "content": [{ "type": "listItem", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "under" }] }] }] }
                ] },
                { "type": "listItem", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "five" }] }] }
            ] },
            { "type": "bulletList", "content": [{ "type": "listItem", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "by style" }] }] }] },
            { "type": "blockquote", "content": [
                { "type": "paragraph", "content": [{ "type": "text", "text": "one" }] },
                { "type": "paragraph", "content": [{ "type": "text", "text": "two" }] }
            ] },
            { "type": "horizontalRule" }
        ])
    );
}

#[test]
fn links_fields_and_tracked_changes_read_as_shown() {
    let content = read_body(concat!(
        r#"<w:p><w:hyperlink r:id="web"><w:r><w:rPr><w:rStyle w:val="Lien"/></w:rPr><w:t>site</w:t></w:r></w:hyperlink>"#,
        r#"<w:hyperlink r:id="bad"><w:r><w:t> unsafe</w:t></w:r></w:hyperlink>"#,
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> HYPERLINK "https://example.com/b" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t xml:space="preserve"> field</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
        r#"<w:ins><w:r><w:t xml:space="preserve"> kept</w:t></w:r></w:ins><w:del><w:r><w:delText>gone</w:delText></w:r></w:del>"#,
        r#"<w:r><w:rPr><w:vanish/></w:rPr><w:t>hidden</w:t></w:r><w:r><w:br/><w:t>after</w:t><w:br w:type="page"/></w:r></w:p>"#,
    ));
    assert_eq!(
        content,
        json!([{ "type": "paragraph", "content": [
            { "type": "text", "text": "site", "marks": [{ "type": "link", "attrs": { "href": "https://example.com/a" } }] },
            { "type": "text", "text": " unsafe" },
            { "type": "text", "text": " field", "marks": [{ "type": "link", "attrs": { "href": "https://example.com/b" } }] },
            { "type": "text", "text": " kept" },
            { "type": "hardBreak" },
            { "type": "text", "text": "after" }
        ] }])
    );
}

#[test]
fn merged_cells_and_images_read_from_word() {
    let drawing = |id: &str| {
        format!(
            r#"<w:r><w:drawing><wp:inline><wp:docPr id="1" name="p" descr="Chart"/><a:graphic><a:graphicData><a:blip r:embed="{id}"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
        )
    };
    let content = read_body(&format!(
        concat!(
            r#"<w:tbl><w:tr><w:trPr><w:tblHeader/></w:trPr><w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr><w:p><w:r><w:t>wide</w:t></w:r></w:p></w:tc></w:tr>"#,
            r#"<w:tr><w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr><w:p>{}</w:p></w:tc><w:tc><w:p/></w:tc></w:tr>"#,
            r#"<w:tr><w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc><w:tc><w:p>{}</w:p></w:tc></w:tr></w:tbl>"#,
        ),
        drawing("pic"),
        drawing("emf"),
    ));
    let file =
        content[0]["content"][1]["content"][0]["content"][0]["content"][0]["attrs"]["file"].clone();
    assert!(file.is_string());
    assert_eq!(
        content,
        json!([{ "type": "table", "content": [
            { "type": "tableRow", "content": [
                { "type": "tableHeader", "attrs": { "colspan": 2, "rowspan": 1 }, "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "wide" }] }] }
            ] },
            { "type": "tableRow", "content": [
                { "type": "tableCell", "attrs": { "colspan": 1, "rowspan": 2 }, "content": [{ "type": "paragraph", "content": [{ "type": "image", "attrs": { "file": file, "alt": "Chart" } }] }] },
                { "type": "tableCell", "attrs": { "colspan": 1, "rowspan": 1 }, "content": [{ "type": "paragraph" }] }
            ] },
            { "type": "tableRow", "content": [
                { "type": "tableCell", "attrs": { "colspan": 1, "rowspan": 1 }, "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Chart" }] }] }
            ] }
        ] }])
    );
}

#[test]
fn what_is_not_a_word_document_is_refused() {
    assert!(matches!(
        import(b"plain text"),
        Err(DocxError::Malformed(_))
    ));
    assert!(matches!(
        import(&package(&[("readme.txt", "hi")], &[])),
        Err(DocxError::Malformed(_))
    ));
    let deep = format!("{}{}", "<w:p>".repeat(300), "</w:p>".repeat(300));
    assert!(matches!(
        import(&word_file(&deep)),
        Err(DocxError::Malformed(_))
    ));
    // A document's own entities are never expanded.
    let entity = r#"<?xml version="1.0"?><!DOCTYPE d [<!ENTITY x "boom">]><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>&x;&amp;</w:t></w:r></w:p></w:body></w:document>"#;
    let file = package(&[("word/document.xml", entity)], &[]);
    assert_eq!(
        import(&file).unwrap().content["content"],
        json!([{ "type": "paragraph", "content": [{ "type": "text", "text": "&" }] }])
    );
}

#[test]
fn a_part_too_large_is_refused_before_it_is_read() {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    zip.start_file("word/document.xml", options).unwrap();
    let block = vec![b' '; 1 << 20];
    for _ in 0..65 {
        zip.write_all(&block).unwrap();
    }
    let file = zip.finish().unwrap().into_inner();
    assert!(file.len() < 1 << 20);
    assert_eq!(
        import(&file),
        Err(DocxError::TooLarge("a part is too large"))
    );
}

#[test]
fn a_list_keeps_its_set_in_paragraphs_and_goes_on_counting() {
    let item = |text: &str, level: u8| {
        format!(
            r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#
        )
    };
    let content = read_body(&format!(
        "{}{}{}{}",
        item("four", 0),
        r#"<w:p><w:pPr><w:ind w:left="720"/></w:pPr><w:r><w:t>more of four</w:t></w:r></w:p>"#,
        "<w:p><w:r><w:t>apart</w:t></w:r></w:p>",
        item("five", 0),
    ));
    let text = |t: &str| json!({ "type": "paragraph", "content": [{ "type": "text", "text": t }] });
    assert_eq!(
        content,
        json!([
            { "type": "orderedList", "attrs": { "start": 4 }, "content": [{ "type": "listItem", "content": [text("four"), text("more of four")] }] },
            text("apart"),
            { "type": "orderedList", "attrs": { "start": 5 }, "content": [{ "type": "listItem", "content": [text("five")] }] }
        ])
    );
}
