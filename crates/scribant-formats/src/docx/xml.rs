//! A part of a DOCX package read into a small tree, with each name's namespace resolved, so
//! that transitional and strict files read alike. Untrusted input: the tree's depth and size
//! are limited, entities other than XML's own are never expanded, and nothing here panics.

use quick_xml::events::Event;
use quick_xml::name::ResolveResult;
use quick_xml::reader::NsReader;

use super::DocxError;

/// The deepest elements may nest.
const MAX_DEPTH: usize = 256;

/// The most elements and texts a part may hold.
const MAX_NODES: usize = 4_000_000;

/// The namespaces this reader knows; every other is [`Ns::Other`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ns {
    /// No namespace, as a relationship's attributes have.
    None,
    /// `WordprocessingML`.
    W,
    /// Relationships, as attributes name them (`r:id`, `r:embed`).
    R,
    /// A package's relationships part.
    Rels,
    /// Drawings placed in text.
    Wp,
    /// `DrawingML`.
    A,
    /// Markup compatibility (`mc:AlternateContent`).
    Mc,
    /// Word 2012's additions, such as a content control's appearance.
    W15,
    /// Anything else.
    Other,
}

fn namespace(uri: &str) -> Ns {
    match uri {
        "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
        | "http://purl.oclc.org/ooxml/wordprocessingml/main" => Ns::W,
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
        | "http://purl.oclc.org/ooxml/officeDocument/relationships" => Ns::R,
        "http://schemas.openxmlformats.org/package/2006/relationships" => Ns::Rels,
        "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
        | "http://purl.oclc.org/ooxml/drawingml/wordprocessingDrawing" => Ns::Wp,
        "http://schemas.openxmlformats.org/drawingml/2006/main"
        | "http://purl.oclc.org/ooxml/drawingml/main" => Ns::A,
        "http://schemas.openxmlformats.org/markup-compatibility/2006" => Ns::Mc,
        "http://schemas.microsoft.com/office/word/2012/wordml" => Ns::W15,
        _ => Ns::Other,
    }
}

fn resolved(result: &ResolveResult<'_>) -> Ns {
    match result {
        ResolveResult::Bound(ns) => namespace(ns.0),
        ResolveResult::Unbound => Ns::None,
        ResolveResult::Unknown(_) => Ns::Other,
    }
}

/// An element, with its attributes and what it holds.
#[derive(Debug, Default)]
pub(super) struct El {
    pub(super) ns: Option<Ns>,
    pub(super) name: String,
    pub(super) attrs: Vec<(Ns, String, String)>,
    pub(super) children: Vec<Node>,
}

/// What an element holds: elements and text.
#[derive(Debug)]
pub(super) enum Node {
    El(El),
    Text(String),
}

impl El {
    /// Whether this is `name` in `ns`.
    pub(super) fn is(&self, ns: Ns, name: &str) -> bool {
        self.ns == Some(ns) && self.name == name
    }

    /// An attribute's value.
    pub(super) fn attr(&self, ns: Ns, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(n, k, _)| *n == ns && k == name)
            .map(|(_, _, v)| v.as_str())
    }

    /// `w:val`, which most of `WordprocessingML`'s properties carry.
    pub(super) fn val(&self) -> Option<&str> {
        self.attr(Ns::W, "val")
    }

    /// The elements this holds.
    pub(super) fn elements(&self) -> impl Iterator<Item = &El> {
        self.children.iter().filter_map(|c| match c {
            Node::El(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    /// The first element held that is `name` in `ns`.
    pub(super) fn child(&self, ns: Ns, name: &str) -> Option<&El> {
        self.elements().find(|e| e.is(ns, name))
    }

    /// The text this holds, directly.
    pub(super) fn text(&self) -> String {
        self.children
            .iter()
            .filter_map(|c| match c {
                Node::Text(t) => Some(t.as_str()),
                Node::El(_) => None,
            })
            .collect()
    }

    /// The first element at any depth that is `name` in `ns`.
    pub(super) fn find(&self, ns: Ns, name: &str) -> Option<&El> {
        for e in self.elements() {
            if e.is(ns, name) {
                return Some(e);
            }
            if let Some(found) = e.find(ns, name) {
                return Some(found);
            }
        }
        None
    }
}

/// Reads a part into its root element.
///
/// # Errors
/// [`DocxError::Malformed`] if it is not well-formed XML, or nests too deep;
/// [`DocxError::TooLarge`] if it holds too much.
pub(super) fn parse(bytes: &[u8]) -> Result<El, DocxError> {
    let text = decode(bytes)?;
    let mut reader = NsReader::from_str(&text);
    let config = reader.config_mut();
    config.trim_text(false);
    config.expand_empty_elements = false;
    let mut stack: Vec<El> = vec![El::default()];
    let mut nodes = 0usize;
    loop {
        let (_, event) = reader.read_resolved_event().map_err(|e| bad(&e))?;
        match event {
            Event::Start(start) => {
                nodes += 1;
                stack.push(open(&reader, &start, nodes)?);
                if stack.len() > MAX_DEPTH {
                    return Err(DocxError::Malformed("elements nest too deep".into()));
                }
            }
            Event::Empty(start) => {
                nodes += 1;
                let el = open(&reader, &start, nodes)?;
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(Node::El(el));
                }
            }
            Event::End(_) => {
                if stack.len() <= 1 {
                    return Err(DocxError::Malformed("an element closed twice".into()));
                }
                close(&mut stack);
            }
            Event::Text(t) => push_text(&mut stack, &t.xml10_content(), &mut nodes)?,
            Event::CData(t) => {
                let t = t.into_inner().into_owned();
                push_text(&mut stack, &t, &mut nodes)?;
            }
            Event::GeneralRef(r) => {
                let resolved = match r.resolve_char_ref() {
                    Ok(Some(c)) => Some(c.to_string()),
                    _ => quick_xml::escape::resolve_predefined_entity(&r.xml10_content())
                        .map(str::to_owned),
                };
                // An entity of the file's own is never expanded.
                if let Some(text) = resolved {
                    push_text(&mut stack, &text, &mut nodes)?;
                }
            }
            Event::Eof => break,
            Event::Comment(_) | Event::Decl(_) | Event::PI(_) | Event::DocType(_) => {}
        }
    }
    if stack.len() != 1 {
        return Err(DocxError::Malformed("an element is not closed".into()));
    }
    stack
        .pop()
        .and_then(|doc| {
            doc.children.into_iter().find_map(|c| match c {
                Node::El(e) => Some(e),
                Node::Text(_) => None,
            })
        })
        .ok_or_else(|| DocxError::Malformed("an empty part".into()))
}

fn bad(e: &dyn std::fmt::Display) -> DocxError {
    DocxError::Malformed(format!("bad XML: {e}"))
}

/// An element as it opens, with its name and attributes resolved.
fn open(
    reader: &NsReader<&[u8]>,
    start: &quick_xml::events::BytesStart<'_>,
    nodes: usize,
) -> Result<El, DocxError> {
    if nodes > MAX_NODES {
        return Err(DocxError::TooLarge("a part holds too much"));
    }
    let (ns, local) = reader.resolver().resolve_element(start.name());
    let mut el = El {
        ns: Some(resolved(&ns)),
        name: local.as_ref().to_owned(),
        ..El::default()
    };
    for attr in start.attributes() {
        let attr = attr.map_err(|e| bad(&e))?;
        // Namespace declarations are the reader's, not the document's.
        let key = attr.key.as_ref();
        if key == "xmlns" || key.starts_with("xmlns:") {
            continue;
        }
        let (attr_ns, local) = reader.resolver().resolve_attribute(attr.key);
        let value = attr
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .map_err(|e| bad(&e))?;
        el.attrs.push((
            resolved(&attr_ns),
            local.as_ref().to_owned(),
            value.into_owned(),
        ));
    }
    Ok(el)
}

/// Closes the element on top, adding it to its parent.
fn close(stack: &mut Vec<El>) {
    if let Some(el) = stack.pop()
        && let Some(parent) = stack.last_mut()
    {
        parent.children.push(Node::El(el));
    }
}

fn push_text(stack: &mut [El], text: &str, nodes: &mut usize) -> Result<(), DocxError> {
    let Some(el) = stack.last_mut() else {
        return Ok(());
    };
    // Space between elements is the file's layout, except in text.
    if text.trim().is_empty() && !matches!(el.name.as_str(), "t" | "instrText") {
        return Ok(());
    }
    if let Some(Node::Text(last)) = el.children.last_mut() {
        last.push_str(text);
        return Ok(());
    }
    *nodes += 1;
    if *nodes > MAX_NODES {
        return Err(DocxError::TooLarge("a part holds too much"));
    }
    el.children.push(Node::Text(text.to_owned()));
    Ok(())
}

/// A part's text: UTF-8, or UTF-16 with its byte-order mark, as XML allows.
fn decode(bytes: &[u8]) -> Result<String, DocxError> {
    let utf16 = |bytes: &[u8], little: bool| -> Result<String, DocxError> {
        let (pairs, _) = bytes.as_chunks::<2>();
        let units: Vec<u16> = pairs
            .iter()
            .map(|pair| {
                if little {
                    u16::from_le_bytes(*pair)
                } else {
                    u16::from_be_bytes(*pair)
                }
            })
            .collect();
        String::from_utf16(&units).map_err(|_| DocxError::Malformed("bad UTF-16".into()))
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, true),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, false),
        [0xEF, 0xBB, 0xBF, rest @ ..] => std::str::from_utf8(rest)
            .map(str::to_owned)
            .map_err(|_| DocxError::Malformed("bad UTF-8".into())),
        _ => std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|_| DocxError::Malformed("bad UTF-8".into())),
    }
}
