//! Comments and suggestions, read from the marks on the text (spec 5.8, decisions 0013 and
//! 0108).
//!
//! The editor's marks are formatting attributes on each paragraph's `XmlText`, named as
//! Tiptap's binding names them:
//!
//! - **A comment** is a `comment` mark carrying the comment's id. Comments may overlap, so the
//!   binding names each `comment--` and a hash of the mark; any attribute named `comment` or
//!   `comment--…` is one.
//! - **A suggestion** is an `insertion` mark on the words it adds, or a `deletion` mark on the
//!   words it takes out, each carrying the suggestion's id, who made it (`by`) and when (`at`,
//!   milliseconds since 1970). One suggestion may cover several paragraphs.
//!
//! Someone who may comment but not edit sends a *contribution*: an update that only adds
//! comments, and suggests words of their own. [`Document::check_contribution`] checks one.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yrs::any::Number;
use yrs::types::Attrs;
use yrs::types::text::{Diff, YChange};
use yrs::types::xml::Xml as _;
use yrs::{
    Any, Out, ReadTxn, Text as _, Transact as _, TransactionMut, XmlFragment as _, XmlFragmentRef,
    XmlOut, XmlTextRef,
};

use crate::{DocError, Document, FRAGMENT, Result, guarded, writing};

/// The name of a comment mark, or the start of one's name when comments overlap.
pub const COMMENT_MARK: &str = "comment";

/// The mark on words a suggestion adds.
pub const INSERTION_MARK: &str = "insertion";

/// The mark on words a suggestion takes out.
pub const DELETION_MARK: &str = "deletion";

/// Whether an attribute is a comment mark.
pub(crate) fn is_comment(key: &str) -> bool {
    key == COMMENT_MARK
        || key
            .strip_prefix(COMMENT_MARK)
            .is_some_and(|rest| rest.starts_with("--"))
}

/// A string field of a mark's attributes.
fn field<'a>(value: &'a Any, name: &str) -> Option<&'a str> {
    match value {
        Any::Map(map) => match map.get(name) {
            Some(Any::String(s)) => Some(s),
            _ => None,
        },
        _ => None,
    }
}

/// What a suggestion does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SuggestionKind {
    /// It adds words.
    Insertion,
    /// It takes words out.
    Deletion,
}

/// One suggestion, as the marks show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    /// Its id.
    pub id: String,
    /// What it does. A suggestion that replaces words is two: a deletion and an insertion,
    /// each with its own id.
    pub kind: SuggestionKind,
    /// Who made it: their principal id, as the mark carries it.
    pub by: String,
    /// When, in milliseconds since 1970, as the mark carries it.
    pub at: Option<i64>,
    /// The words it adds or takes out, each paragraph's on a line of its own.
    pub text: String,
}

/// One run of a paragraph's text: its words, and its marks.
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Text(String),
    /// Anything else the text holds: an embedded value.
    Embed(Any),
}

impl Piece {
    /// Its length in UTF-16 code units, as Yjs counts.
    fn len(&self) -> u32 {
        match self {
            Self::Text(s) => u32::try_from(s.encode_utf16().count()).unwrap_or(u32::MAX),
            Self::Embed(_) => 1,
        }
    }
}

/// A paragraph's text as runs, each with its marks, in order.
fn runs<T: ReadTxn>(text: &XmlTextRef, txn: &T) -> Result<Vec<(Piece, Attrs)>> {
    text.diff(txn, YChange::identity)
        .into_iter()
        .map(
            |Diff {
                 insert, attributes, ..
             }| {
                let piece = match insert {
                    Out::Any(Any::String(s)) => Piece::Text(s.to_string()),
                    Out::Any(other) => Piece::Embed(other),
                    // Tiptap's binding never puts a shared type inside text; nothing here can read
                    // one, so a document holding one takes no contributions.
                    _ => return Err(DocError::Malformed("a shared type inside text".into())),
                };
                Ok((piece, attributes.map(|a| *a).unwrap_or_default()))
            },
        )
        .collect()
}

/// Every paragraph's text in the fragment, in document order.
fn texts<T: ReadTxn>(fragment: &XmlFragmentRef, txn: &T) -> Vec<XmlTextRef> {
    let mut found = Vec::new();
    for node in fragment.successors(txn) {
        if let XmlOut::Text(text) = node {
            found.push(text);
        }
    }
    found
}

impl Document {
    /// The comments anchored in the text, each with the words it covers: the phrase the comment
    /// is about, each paragraph's on a line of its own. A comment whose words were all deleted
    /// is not listed.
    ///
    /// # Errors
    /// [`DocError::Failed`] if the document has failed.
    pub fn comments(&self) -> Result<BTreeMap<String, String>> {
        self.usable()?;
        let doc = &self.doc;
        guarded(|| {
            // Before the transaction: getting a root type takes a write lock.
            let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
            let txn = doc.transact();
            let mut found: BTreeMap<String, (usize, String)> = BTreeMap::new();
            for (paragraph, text) in texts(&fragment, &txn).iter().enumerate() {
                for (piece, attrs) in runs(text, &txn)? {
                    let Piece::Text(words) = piece else { continue };
                    for (key, value) in &attrs {
                        if is_comment(key)
                            && let Some(id) = field(value, "id")
                        {
                            append(found.entry(id.to_owned()).or_default(), paragraph, &words);
                        }
                    }
                }
            }
            Ok(found
                .into_iter()
                .map(|(id, (_, text))| (id, text))
                .collect())
        })?
    }

    /// The suggestions waiting in the text, in the order they first appear.
    ///
    /// # Errors
    /// [`DocError::Failed`] if the document has failed.
    pub fn suggestions(&self) -> Result<Vec<Suggestion>> {
        self.usable()?;
        let doc = &self.doc;
        guarded(|| {
            let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
            let txn = doc.transact();
            let mut found: Vec<(Suggestion, usize)> = Vec::new();
            for (paragraph, text) in texts(&fragment, &txn).iter().enumerate() {
                for (piece, attrs) in runs(text, &txn)? {
                    let Piece::Text(words) = piece else { continue };
                    for (mark, kind) in [
                        (INSERTION_MARK, SuggestionKind::Insertion),
                        (DELETION_MARK, SuggestionKind::Deletion),
                    ] {
                        let Some(value) = attrs.get(mark) else {
                            continue;
                        };
                        let (Some(id), Some(by)) = (field(value, "id"), field(value, "by")) else {
                            continue;
                        };
                        let at = match value {
                            Any::Map(map) => match map.get("at") {
                                Some(Any::Number(Number::Int(n))) => Some(*n),
                                #[allow(
                                    clippy::cast_possible_truncation,
                                    reason = "a time in milliseconds; a fraction is dropped"
                                )]
                                Some(Any::Number(Number::Float(n))) if n.is_finite() => {
                                    Some(*n as i64)
                                }
                                _ => None,
                            },
                            _ => None,
                        };
                        if let Some((existing, last)) =
                            found.iter_mut().find(|(s, _)| s.id == id && s.kind == kind)
                        {
                            if *last != paragraph {
                                existing.text.push('\n');
                            }
                            existing.text.push_str(&words);
                            *last = paragraph;
                        } else {
                            found.push((
                                Suggestion {
                                    id: id.to_owned(),
                                    kind,
                                    by: by.to_owned(),
                                    at,
                                    text: words.clone(),
                                },
                                paragraph,
                            ));
                        }
                    }
                }
            }
            Ok(found.into_iter().map(|(s, _)| s).collect())
        })?
    }

    /// Accepts or rejects a suggestion, as an update to send. Accepting an insertion keeps its
    /// words and rejecting one removes them; accepting a deletion removes its words and
    /// rejecting one keeps them. The update is applied here too. A suggestion that is not in
    /// the text gives an empty update.
    ///
    /// # Errors
    /// [`DocError::Failed`] if the document has failed.
    pub fn resolve_suggestion(&mut self, id: &str, accept: bool) -> Result<Vec<u8>> {
        self.usable()?;
        let doc = &self.doc;
        let outcome = guarded(|| doc.get_or_insert_xml_fragment(FRAGMENT)).and_then(|fragment| {
            writing(doc, |txn| -> Result<Vec<u8>> {
                for text in texts(&fragment, txn) {
                    resolve_in(&text, txn, id, accept)?;
                }
                // Only what this change did, not the whole delete set.
                Ok(txn.encode_update_v1())
            })
        });
        match outcome {
            Ok(result) => result,
            Err(failed) => {
                self.failed = true;
                Err(failed)
            }
        }
    }

    /// Checks a contribution: an update from `by`, who may comment on the document but not
    /// edit it. It may only:
    ///
    /// - add comment marks, never take one away;
    /// - add words marked as `by`'s suggested insertion, and take them out again;
    /// - mark words as `by`'s suggested deletion, and take that mark away again.
    ///
    /// Everything else must stay as it is: the words, their other marks, the paragraphs and
    /// their attributes, and other people's suggestions. The update must not wait on others not
    /// yet held, and the document must hold nothing but the editor's fragment. The update is
    /// not applied here.
    ///
    /// # Errors
    /// [`DocError::Malformed`] or [`DocError::TooLarge`] if it cannot be read;
    /// [`DocError::NotAContribution`] if it changes anything else; [`DocError::Failed`] if
    /// `yrs` fails.
    pub fn check_contribution(&self, update: &[u8], by: &str) -> Result<()> {
        self.usable()?;
        self.check_continues(update)
            .map_err(|_| refuse("it depends on changes the server does not have"))?;
        let before = project(&self.doc, by)?;
        let mut after_doc = Self::from_updates([self.encode()?.as_slice()])?;
        after_doc.apply(update)?;
        let doc = &after_doc.doc;
        let (pending, roots) = guarded(|| {
            let txn = doc.transact();
            let roots: BTreeSet<String> =
                txn.root_refs().map(|(name, _)| name.to_owned()).collect();
            (txn.has_missing_updates(), roots)
        })?;
        if pending {
            return Err(refuse("it depends on changes the server does not have"));
        }
        if roots.iter().any(|name| name != FRAGMENT) {
            return Err(refuse("the document holds more than the editor's text"));
        }
        let after = project(doc, by)?;
        if before.nodes != after.nodes {
            return Err(refuse(
                "it changes the document's words, marks or paragraphs",
            ));
        }
        for (key, ranges) in &before.comments {
            let kept = after.comments.get(key).map_or(&[][..], Vec::as_slice);
            if !ranges.iter().all(|r| covered(*r, kept)) {
                return Err(refuse("it takes away a comment"));
            }
        }
        Ok(())
    }
}

fn refuse(why: &str) -> DocError {
    DocError::NotAContribution(why.to_owned())
}

/// Adds a run's words to what was found, starting a new line in a new paragraph.
fn append(found: &mut (usize, String), paragraph: usize, words: &str) {
    if !found.1.is_empty() && found.0 != paragraph {
        found.1.push('\n');
    }
    found.0 = paragraph;
    found.1.push_str(words);
}

/// Accepts or rejects the suggestion `id` within one paragraph.
fn resolve_in(text: &XmlTextRef, txn: &mut TransactionMut, id: &str, accept: bool) -> Result<()> {
    // Where the suggestion's runs are, found first and changed from the end, so that removing
    // words does not move what is still to change.
    let mut found = Vec::new();
    let mut at = 0u32;
    for (piece, attrs) in runs(text, txn)? {
        let len = piece.len();
        for mark in [INSERTION_MARK, DELETION_MARK] {
            if attrs.get(mark).and_then(|v| field(v, "id")) == Some(id) {
                found.push((at, len, mark));
            }
        }
        at += len;
    }
    for (at, len, mark) in found.into_iter().rev() {
        let keep = (mark == INSERTION_MARK) == accept;
        if keep {
            let mut unmark = Attrs::new();
            unmark.insert(Arc::from(mark), Any::Null);
            text.format(txn, at, len, unmark);
        } else {
            text.remove_range(txn, at, len);
        }
    }
    Ok(())
}

/// The document as a contribution from `by` must leave it: with `by`'s suggested words left
/// out, and without comment marks or `by`'s deletion marks; and, apart, where each comment
/// covers.
struct Projection {
    nodes: Vec<Node>,
    /// For each paragraph's text in order and each comment id, the ranges it covers.
    comments: BTreeMap<(usize, String), Vec<(u32, u32)>>,
}

#[derive(Debug, PartialEq)]
enum Node {
    Element {
        tag: String,
        attributes: BTreeMap<String, Any>,
        children: Vec<Node>,
    },
    Text(Vec<(Piece, Vec<(String, Any)>)>),
}

fn project(doc: &yrs::Doc, by: &str) -> Result<Projection> {
    guarded(|| {
        let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
        let txn = doc.transact();
        let mut projection = Projection {
            nodes: Vec::new(),
            comments: BTreeMap::new(),
        };
        let mut paragraph = 0;
        let mut nodes = Vec::new();
        for child in fragment.children(&txn) {
            nodes.push(project_node(
                child,
                &txn,
                by,
                &mut paragraph,
                &mut projection,
            )?);
        }
        projection.nodes = nodes;
        Ok(projection)
    })?
}

fn project_node<T: ReadTxn>(
    node: XmlOut,
    txn: &T,
    by: &str,
    paragraph: &mut usize,
    projection: &mut Projection,
) -> Result<Node> {
    match node {
        XmlOut::Element(element) => {
            let mut attributes = BTreeMap::new();
            for (key, value) in element.attributes(txn) {
                let Out::Any(value) = value else {
                    return Err(DocError::Malformed("a shared type as an attribute".into()));
                };
                attributes.insert(key.to_owned(), value);
            }
            let mut children = Vec::new();
            for child in element.children(txn) {
                children.push(project_node(child, txn, by, paragraph, projection)?);
            }
            Ok(Node::Element {
                tag: element.tag().to_string(),
                attributes,
                children,
            })
        }
        XmlOut::Fragment(_) => Err(DocError::Malformed("a fragment inside the text".into())),
        XmlOut::Text(text) => {
            let index = *paragraph;
            *paragraph += 1;
            let mut kept: Vec<(Piece, Vec<(String, Any)>)> = Vec::new();
            let mut at = 0u32;
            for (piece, attrs) in runs(&text, txn)? {
                let mine = |mark: &str| attrs.get(mark).and_then(|v| field(v, "by")) == Some(by);
                if mine(INSERTION_MARK) {
                    continue;
                }
                let len = piece.len();
                let mut marks = Vec::new();
                for (key, value) in &attrs {
                    if is_comment(key) {
                        if let Some(id) = field(value, "id") {
                            add_range(
                                projection
                                    .comments
                                    .entry((index, id.to_owned()))
                                    .or_default(),
                                (at, at + len),
                            );
                        }
                    } else if !(key.as_ref() == DELETION_MARK && mine(DELETION_MARK)) {
                        marks.push((key.to_string(), value.clone()));
                    }
                }
                marks.sort_by(|a, b| a.0.cmp(&b.0));
                at += len;
                // Runs that differed only in what was left out are one run now.
                match (kept.last_mut(), &piece) {
                    (Some((Piece::Text(last), last_marks)), Piece::Text(words))
                        if *last_marks == marks =>
                    {
                        last.push_str(words);
                    }
                    _ => kept.push((piece, marks)),
                }
            }
            Ok(Node::Text(kept))
        }
    }
}

/// Adds a range, joining it to the last if they touch.
fn add_range(ranges: &mut Vec<(u32, u32)>, range: (u32, u32)) {
    match ranges.last_mut() {
        Some(last) if last.1 >= range.0 => last.1 = last.1.max(range.1),
        _ => ranges.push(range),
    }
}

/// Whether `range` lies inside one of `ranges`.
fn covered(range: (u32, u32), ranges: &[(u32, u32)]) -> bool {
    ranges.iter().any(|r| r.0 <= range.0 && range.1 <= r.1)
}
