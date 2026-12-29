//! Collaborative documents (spec 5.8, decision 0013): Yjs state held in `yrs`, checked and
//! merged the same way on the server and in the client core.
//!
//! Used by: Server, client core.
//!
//! A document is the merge of Yjs v1 updates. The server keeps them as a snapshot and the
//! updates since (decision 0107); the client core keeps them in its encrypted database, and its
//! editor holds a Yjs mirror. Both sides exchange state vectors when a session opens, and each
//! answers the other with what it lacks; after that, updates flow both ways.
//!
//! Everything here reads bytes that came over the network, so nothing panics on bad input:
//! [`check_update`] decodes an update without applying it, and [`Document`] turns a panic in
//! `yrs` into an error and refuses all later use. A count that claims more entries than its
//! bytes could hold is refused before `yrs` reserves room for them (decision 0117). All of it
//! is fuzzed.

mod content;
mod counts;
mod marks;
mod versions;

use std::panic::{AssertUnwindSafe, catch_unwind};

pub use content::update_from_rich_text;
pub use marks::{COMMENT_MARK, DELETION_MARK, INSERTION_MARK, Suggestion, SuggestionKind};
pub use versions::{MAX_CURSOR_BYTES, check_cursor, check_snapshot};

use yrs::updates::decoder::Decode as _;
use yrs::updates::encoder::Encode as _;
use yrs::{
    Doc, GetString as _, OffsetKind, Options, ReadTxn as _, StateVector, Transact as _,
    TransactionMut, Update,
};

/// The most one update may hold, in bytes: a session refuses a larger one. The editor sends a
/// small update for each change; a large one comes from pasting, or from edits made offline.
pub const MAX_UPDATE_BYTES: usize = 8 << 20;

/// The most of one update that crosses the connection at once, in bytes. Messages are at most
/// 1 MiB (spec 5.5), so a larger update, or a whole document, goes in parts of this size.
pub const PART_BYTES: usize = 512 << 10;

/// The name of the ProseMirror fragment, as Tiptap's Collaboration extension names it.
pub const FRAGMENT: &str = "default";

/// What is wrong with an update or a state vector.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum DocError {
    /// It could not be read.
    #[error("not a Yjs update or state vector: {0}")]
    Malformed(String),
    /// It is larger than [`MAX_UPDATE_BYTES`].
    #[error("an update of {0} bytes is larger than the most allowed, {MAX_UPDATE_BYTES}")]
    TooLarge(usize),
    /// `yrs` failed while applying it. The document is no longer used.
    #[error("the document could not take an update")]
    Failed,
    /// An update from someone who may only comment changes more than comments and their own
    /// suggestions (decision 0108).
    #[error("only comments and suggestions may be added: {0}")]
    NotAContribution(String),
}

/// The result of this crate's operations.
pub type Result<T, E = DocError> = std::result::Result<T, E>;

/// A new, empty `yrs` document whose text offsets count UTF-16 code units, as Yjs in the web
/// view does. `yrs` counts bytes by default, which puts every offset after a non-ASCII
/// character in the wrong place (decision 0013).
///
/// Deleted words are kept, never collected, so that every version can be shown, compared and
/// restored from the document itself (decision 0108). The editor's Yjs document must be made
/// the same way (`gc: false`).
#[must_use]
pub fn new_doc() -> Doc {
    Doc::with_options(Options {
        offset_kind: OffsetKind::Utf16,
        skip_gc: true,
        ..Options::default()
    })
}

/// Checks an update from the network: no larger than [`MAX_UPDATE_BYTES`], and readable as a
/// Yjs v1 update. It is not applied.
///
/// # Errors
/// [`DocError::TooLarge`] or [`DocError::Malformed`].
pub fn check_update(bytes: &[u8]) -> Result<()> {
    decode_update(bytes).map(|_| ())
}

/// Whether an update carries nothing: what a diff is when the other side lacks nothing.
///
/// # Errors
/// As [`check_update`].
pub fn is_empty_update(bytes: &[u8]) -> Result<bool> {
    decode_update(bytes).map(|u| u.is_empty())
}

fn decode_update(bytes: &[u8]) -> Result<Update> {
    if bytes.len() > MAX_UPDATE_BYTES {
        return Err(DocError::TooLarge(bytes.len()));
    }
    counts::check_update(bytes)?;
    guarded(|| Update::decode_v1(bytes))?.map_err(|e| DocError::Malformed(e.to_string()))
}

/// Checks a state vector from the network.
///
/// # Errors
/// [`DocError::Malformed`] if it cannot be read.
pub fn check_state_vector(bytes: &[u8]) -> Result<()> {
    decode_state_vector(bytes).map(|_| ())
}

fn decode_state_vector(bytes: &[u8]) -> Result<StateVector> {
    if bytes.len() > MAX_UPDATE_BYTES {
        return Err(DocError::TooLarge(bytes.len()));
    }
    counts::check_state_vector(bytes)?;
    guarded(|| StateVector::decode_v1(bytes))?.map_err(|e| DocError::Malformed(e.to_string()))
}

/// Runs `f`, turning a panic in `yrs` into [`DocError::Failed`].
fn guarded<T>(f: impl FnOnce() -> T) -> Result<T> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|_| DocError::Failed)
}

/// Runs `f` in a write transaction on `doc`, turning a panic in `yrs` into
/// [`DocError::Failed`]. What `doc` holds after one is no longer trusted.
///
/// A `yrs` transaction commits as it is dropped. After a panic the document is half changed,
/// and committing that can panic too. A second panic while the first unwinds ends the process,
/// whatever catches the first. So the transaction is kept clear of the first panic's unwinding
/// and dropped afterwards, under a guard of its own (decision 0117).
fn writing<T>(doc: &Doc, f: impl FnOnce(&mut TransactionMut<'_>) -> T) -> Result<T> {
    let mut txn = guarded(|| doc.transact_mut())?;
    let done = guarded(|| f(&mut txn));
    let committed = guarded(move || drop(txn));
    let value = done?;
    committed?;
    Ok(value)
}

/// One document's state.
pub struct Document {
    doc: Doc,
    /// Set once `yrs` has failed on this document: what it holds is no longer trusted.
    failed: bool,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for Document {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Document")
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

impl Document {
    /// An empty document.
    #[must_use]
    pub fn new() -> Self {
        Self {
            doc: new_doc(),
            failed: false,
        }
    }

    /// The merge of `updates`, in any order.
    ///
    /// # Errors
    /// The first update that cannot be read or applied.
    pub fn from_updates<'a>(updates: impl IntoIterator<Item = &'a [u8]>) -> Result<Self> {
        let mut document = Self::new();
        for update in updates {
            document.apply(update)?;
        }
        Ok(document)
    }

    /// The merge of a snapshot and the updates stored after it, leaving out any update `yrs`
    /// cannot apply though it was checked when stored, so that one bad update cannot stop a
    /// document from opening or being compacted. Returns the document and how many were left
    /// out.
    ///
    /// # Errors
    /// If the snapshot itself cannot be applied.
    pub fn merged<'a>(
        snapshot: &'a [u8],
        updates: impl IntoIterator<Item = &'a [u8]>,
    ) -> Result<(Self, usize)> {
        let mut taken: Vec<&[u8]> = vec![snapshot];
        let mut merged = Self::from_updates(taken.iter().copied())?;
        let mut left_out = 0;
        for update in updates {
            match merged.apply(update) {
                Ok(()) => taken.push(update),
                Err(DocError::Failed) => {
                    left_out += 1;
                    // What failed is no longer trusted: start again from what was taken.
                    merged = Self::from_updates(taken.iter().copied())?;
                }
                Err(_) => left_out += 1,
            }
        }
        Ok((merged, left_out))
    }

    fn usable(&self) -> Result<()> {
        if self.failed {
            Err(DocError::Failed)
        } else {
            Ok(())
        }
    }

    /// Applies an update. Applying one already held changes nothing; one that depends on
    /// updates not yet held waits inside the document until they come.
    ///
    /// # Errors
    /// [`DocError::Malformed`] or [`DocError::TooLarge`] if it cannot be read, leaving the
    /// document as it was; [`DocError::Failed`] if `yrs` failed applying it, after which the
    /// document refuses everything.
    pub fn apply(&mut self, bytes: &[u8]) -> Result<()> {
        self.usable()?;
        let update = decode_update(bytes)?;
        let doc = &self.doc;
        match writing(doc, |txn| txn.apply_update(update)) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => Err(DocError::Malformed(error.to_string())),
            Err(failed) => {
                self.failed = true;
                Err(failed)
            }
        }
    }

    /// Checks that an update follows on from what this document holds: for each replica it
    /// comes from, it starts at or before that replica's last change held. An update that
    /// skips some of a replica's changes, such as one made after an edit that was refused,
    /// would leave a gap that hides it from every version (decision 0108).
    ///
    /// # Errors
    /// [`DocError::Malformed`] if it cannot be read or skips changes; [`DocError::Failed`] if
    /// the document has failed.
    pub fn check_continues(&self, update: &[u8]) -> Result<()> {
        self.usable()?;
        let update = decode_update(update)?;
        let held = guarded(|| self.doc.transact().state_vector())?;
        let skips = update
            .state_vector_lower()
            .iter()
            .any(|(client, first)| *first > held.get(client));
        if skips {
            return Err(DocError::Malformed(
                "it skips changes not held; the editor is out of step".into(),
            ));
        }
        Ok(())
    }

    /// The document's state vector, for the other side to answer with what it lacks.
    ///
    /// # Errors
    /// [`DocError::Failed`] if the document has failed.
    pub fn state_vector(&self) -> Result<Vec<u8>> {
        self.usable()?;
        guarded(|| self.doc.transact().state_vector().encode_v1())
    }

    /// Whether this document holds everything a replica with `state_vector` holds: what was
    /// sent of it has all arrived.
    ///
    /// # Errors
    /// If the state vector cannot be read, or the document has failed.
    pub fn holds(&self, state_vector: &[u8]) -> Result<bool> {
        self.usable()?;
        let theirs = decode_state_vector(state_vector)?;
        guarded(|| {
            let ours = self.doc.transact().state_vector();
            theirs
                .iter()
                .all(|(client, clock)| ours.get(client) >= *clock)
        })
    }

    /// What a replica with `state_vector` lacks of this document, as one update.
    ///
    /// # Errors
    /// If the state vector cannot be read, or the document has failed.
    pub fn diff(&self, state_vector: &[u8]) -> Result<Vec<u8>> {
        self.usable()?;
        let sv = decode_state_vector(state_vector)?;
        guarded(|| self.doc.transact().encode_diff_v1(&sv))
    }

    /// The whole document as one update.
    ///
    /// # Errors
    /// [`DocError::Failed`] if the document has failed.
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.usable()?;
        guarded(|| {
            self.doc
                .transact()
                .encode_state_as_update_v1(&StateVector::default())
        })
    }

    /// The ProseMirror fragment as XML: everything the editor shows, with its formatting.
    ///
    /// # Errors
    /// [`DocError::Failed`] if the document has failed.
    pub fn xml(&self) -> Result<String> {
        self.usable()?;
        guarded(|| {
            let fragment = self.doc.get_or_insert_xml_fragment(FRAGMENT);
            fragment.get_string(&self.doc.transact())
        })
    }

    /// The `yrs` document, to edit as the editor would.
    ///
    /// # Errors
    /// [`DocError::Failed`] if the document has failed.
    pub fn doc(&self) -> Result<&Doc> {
        self.usable()?;
        Ok(&self.doc)
    }
}

/// An update cut into parts of at most [`PART_BYTES`], to send one after another. There is
/// always at least one part, so an empty update is still sent.
pub fn parts(update: &[u8]) -> impl Iterator<Item = (&[u8], bool)> {
    let count = update.len().div_ceil(PART_BYTES).max(1);
    (0..count).map(move |i| {
        let start = i * PART_BYTES;
        let end = (start + PART_BYTES).min(update.len());
        (&update[start..end], i + 1 < count)
    })
}

/// Puts an update back together from its parts.
#[derive(Debug, Default)]
pub struct Assembler {
    held: Vec<u8>,
}

impl Assembler {
    /// Takes the next part. Returns the whole update with its last part (`more` unset).
    ///
    /// # Errors
    /// [`DocError::TooLarge`] once the parts pass [`MAX_UPDATE_BYTES`]; what was held is
    /// dropped, and the next part starts a new update.
    pub fn push(&mut self, part: &[u8], more: bool) -> Result<Option<Vec<u8>>> {
        if self.held.len() + part.len() > MAX_UPDATE_BYTES {
            let size = self.held.len() + part.len();
            self.held = Vec::new();
            return Err(DocError::TooLarge(size));
        }
        self.held.extend_from_slice(part);
        if more {
            Ok(None)
        } else {
            Ok(Some(std::mem::take(&mut self.held)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use yrs::{Text as _, XmlFragment as _, XmlTextPrelim};

    /// A replica's edit: `text` appended as a new paragraph's text.
    fn typed(document: &Document, text: &str) -> Vec<u8> {
        let doc = document.doc().unwrap();
        let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
        let before = doc.transact().state_vector();
        {
            let mut txn = doc.transact_mut();
            let at = fragment.len(&txn);
            let node = fragment.insert(&mut txn, at, XmlTextPrelim::new(""));
            node.insert(&mut txn, 0, text);
        }
        doc.transact().encode_diff_v1(&before)
    }

    #[test]
    fn replicas_converge_through_state_vectors() {
        let mut a = Document::new();
        let mut b = Document::new();
        let from_a = typed(&a, "café ☕");
        let from_b = typed(&b, "naïve 🎉");
        // Each answers the other's state vector with what it lacks.
        let for_b = a.diff(&b.state_vector().unwrap()).unwrap();
        let for_a = b.diff(&a.state_vector().unwrap()).unwrap();
        a.apply(&for_a).unwrap();
        b.apply(&for_b).unwrap();
        assert_eq!(a.xml().unwrap(), b.xml().unwrap());
        assert!(a.xml().unwrap().contains("café ☕"));
        // Nothing is lacking now, and the same updates again change nothing.
        assert!(is_empty_update(&a.diff(&b.state_vector().unwrap()).unwrap()).unwrap());
        a.apply(&from_a).unwrap();
        a.apply(&from_b).unwrap();
        assert_eq!(a.xml().unwrap(), b.xml().unwrap());
    }

    #[test]
    fn holds_says_whether_what_was_sent_has_arrived() {
        let a = Document::new();
        let mut b = Document::new();
        assert!(b.holds(&a.state_vector().unwrap()).unwrap());
        let one = typed(&a, "one");
        let two = typed(&a, "two");
        assert!(!b.holds(&a.state_vector().unwrap()).unwrap());
        b.apply(&one).unwrap();
        assert!(!b.holds(&a.state_vector().unwrap()).unwrap());
        b.apply(&two).unwrap();
        assert!(b.holds(&a.state_vector().unwrap()).unwrap());
        // And more than was sent still holds it.
        typed(&b, "three");
        assert!(b.holds(&a.state_vector().unwrap()).unwrap());
        assert!(!a.holds(&b.state_vector().unwrap()).unwrap());
    }

    #[test]
    fn a_merged_document_holds_every_update() {
        let a = Document::new();
        let one = typed(&a, "one");
        let two = typed(&a, "two");
        let merged = Document::from_updates([two.as_slice(), one.as_slice()]).unwrap();
        assert_eq!(merged.xml().unwrap(), a.xml().unwrap());
        let whole = Document::from_updates([merged.encode().unwrap().as_slice()]).unwrap();
        assert_eq!(whole.xml().unwrap(), a.xml().unwrap());
    }

    #[test]
    fn a_merge_leaves_out_what_cannot_be_applied() {
        let a = Document::new();
        let snapshot = a.encode().unwrap();
        let one = typed(&a, "one");
        let (merged, left_out) =
            Document::merged(&snapshot, [one.as_slice(), &[0xff, 0xff, 0xff][..]]).unwrap();
        assert_eq!(left_out, 1);
        assert_eq!(merged.xml().unwrap(), a.xml().unwrap());
        assert!(Document::merged(&[0xff], []).is_err());
    }

    #[test]
    fn refuses_what_is_not_an_update() {
        assert!(matches!(
            check_update(&[0xff; 9]),
            Err(DocError::Malformed(_))
        ));
        assert!(matches!(
            check_update(&vec![0; MAX_UPDATE_BYTES + 1]),
            Err(DocError::TooLarge(_))
        ));
        assert!(check_state_vector(&[0xff, 0xff]).is_err());
        let mut document = Document::new();
        assert!(document.apply(&[1, 2, 3]).is_err());
        // A bad update leaves the document usable.
        assert!(document.xml().is_ok());
    }

    #[test]
    fn a_wide_character_among_an_arrays_values_does_not_hang() {
        // Found by the fuzzer (decision 0118): an array in the fragment, one of whose values is
        // a string with a character past U+FFFF. `yrs` counted the string in UTF-16 units and
        // read it in characters, and never stopped looking for the unit it had not read.
        // Without the fix in our copy of `yrs`, this test does not end.
        let update = include_bytes!("../fuzz/seeds/update/a-wide-character-among-an-arrays-values");
        // It refers to the text of the fuzz target's document, so it is applied to that.
        let text = include_bytes!("../fuzz/seeds/update/text");
        let mut held = Document::from_updates([&text[..]]).unwrap();
        held.apply(update).unwrap();
        assert_eq!(held.xml(), Err(DocError::Failed));
    }

    #[test]
    fn a_subdocument_is_refused() {
        // Found by the fuzzer on Linux, where the sanitizer looks for leaks: an update that
        // puts a subdocument in the document. `yrs` then keeps a reference to the document
        // inside an item the document owns, and neither is ever freed: every time such a
        // document was opened, all of it stayed in memory. Our copy of `yrs` refuses a
        // subdocument as it reads the update. Without that, this update is applied.
        let update = include_bytes!("../fuzz/seeds/update/a-subdocument");
        assert!(matches!(check_update(update), Err(DocError::Malformed(_))));
        let text = include_bytes!("../fuzz/seeds/update/text");
        let mut held = Document::from_updates([&text[..]]).unwrap();
        let before = held.encode().unwrap();
        assert!(matches!(held.apply(update), Err(DocError::Malformed(_))));
        assert_eq!(held.encode().unwrap(), before);
    }

    #[test]
    fn an_update_yrs_fails_on_twice_is_an_error() {
        // Found by the fuzzer (decision 0117): `yrs` panics applying this, and again
        // committing what it left half done. The second panic came while the first unwound,
        // which ended the process.
        const UPDATE: [u8; 90] = [
            0x08, 0x00, 0x01, 0x02, 0x00, 0x00, 0x01, 0x01, 0x0b, 0x01, 0x01, 0x01, 0x01, 0x01,
            0x7f, 0x00, 0x00, 0x00, 0x01, 0x01, 0xf8, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f,
            0x01, 0x01, 0x01, 0x01, 0x99, 0x02, 0x00, 0x00, 0x01, 0x01, 0x01, 0x01, 0x00, 0x01,
            0x01, 0x09, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0xff, 0xff, 0x01, 0x02, 0x00,
            0x00, 0x01, 0x01, 0x01, 0x01, 0x01, 0x99, 0x99, 0x99, 0x99, 0x99, 0x02, 0x00, 0x00,
            0x00, 0xfb, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x01, 0x00, 0x01,
        ];
        let mut empty = Document::new();
        assert!(empty.apply(&UPDATE).is_err());
        let mut held = Document::new();
        let text = typed(&held, "held");
        held.apply(&text).unwrap();
        assert!(held.apply(&UPDATE).is_err());
        // Whichever of them failed refuses what comes next, and both are dropped cleanly.
        for document in [&mut empty, &mut held] {
            if document.xml() == Err(DocError::Failed) {
                assert_eq!(document.apply(&text), Err(DocError::Failed));
            }
        }
    }

    #[test]
    fn parts_put_back_together() {
        let update: Vec<u8> = (0..PART_BYTES * 2 + 7)
            .map(|i| u8::try_from(i % 251).unwrap())
            .collect();
        let mut assembler = Assembler::default();
        let mut whole = None;
        let mut count = 0;
        for (part, more) in parts(&update) {
            count += 1;
            whole = assembler.push(part, more).unwrap();
            assert_eq!(whole.is_none(), more);
        }
        assert_eq!(count, 3);
        assert_eq!(whole.unwrap(), update);
        // An empty update is one empty part.
        assert_eq!(parts(&[]).collect::<Vec<_>>(), vec![(&[][..], false)]);
    }

    #[test]
    fn an_assembler_refuses_too_much() {
        let mut assembler = Assembler::default();
        let part = vec![0; PART_BYTES];
        let mut refused = false;
        for _ in 0..=(MAX_UPDATE_BYTES / PART_BYTES) {
            if assembler.push(&part, true).is_err() {
                refused = true;
                break;
            }
        }
        assert!(refused);
        // It starts again afterwards.
        assert_eq!(assembler.push(b"x", false).unwrap(), Some(b"x".to_vec()));
    }

    proptest! {
        #[test]
        fn never_panics_on_any_bytes(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
            let _ = check_update(&bytes);
            let _ = check_state_vector(&bytes);
            let mut document = Document::new();
            let _ = document.apply(&bytes);
            let _ = document.diff(&bytes);
        }

        #[test]
        fn edits_in_any_order_converge(texts in proptest::collection::vec("[a-zé☕ ]{0,12}", 1..6)) {
            let source = Document::new();
            let updates: Vec<Vec<u8>> = texts.iter().map(|t| typed(&source, t)).collect();
            let forwards = Document::from_updates(updates.iter().map(Vec::as_slice)).unwrap();
            let backwards = Document::from_updates(updates.iter().rev().map(Vec::as_slice)).unwrap();
            prop_assert_eq!(forwards.xml().unwrap(), source.xml().unwrap());
            prop_assert_eq!(backwards.xml().unwrap(), source.xml().unwrap());
        }
    }
}
