//! Versions and cursors (spec 8.4 and 5.8, decision 0108).
//!
//! Nothing deleted is ever collected ([`crate::new_doc`]), so a version is only a Yjs snapshot:
//! the state vector and the delete set at that moment, a few hundred bytes. The document shows
//! any version from that, compares two (the editor's binding renders what each adds and takes
//! out), and restores one.
//!
//! A cursor is a Yjs relative position, which names an item, never any words.

use yrs::types::Attrs;
use yrs::types::text::{Diff, YChange};
use yrs::updates::decoder::Decode as _;
use yrs::updates::encoder::{Encode as _, Encoder as _, EncoderV1};
use yrs::{
    Any, Out, ReadTxn as _, Snapshot, StickyIndex, Text as _, Transact as _, TransactionMut,
    XmlElementPrelim, XmlElementRef, XmlFragment, XmlOut, XmlTextPrelim, XmlTextRef,
};

use crate::{DocError, Document, FRAGMENT, MAX_UPDATE_BYTES, Result, guarded, writing};

/// The most one cursor's position may take, in bytes. A relative position is a client id and
/// a clock, or a type's name: a few bytes.
pub const MAX_CURSOR_BYTES: usize = 256;

/// Checks a version's snapshot from the network.
///
/// # Errors
/// [`DocError::Malformed`] or [`DocError::TooLarge`] if it cannot be read.
pub fn check_snapshot(bytes: &[u8]) -> Result<()> {
    decode_snapshot(bytes).map(|_| ())
}

fn decode_snapshot(bytes: &[u8]) -> Result<Snapshot> {
    if bytes.len() > MAX_UPDATE_BYTES {
        return Err(DocError::TooLarge(bytes.len()));
    }
    crate::counts::check_snapshot(bytes)?;
    guarded(|| Snapshot::decode_v1(bytes))?.map_err(|e| DocError::Malformed(e.to_string()))
}

/// Checks a cursor's position from the network: a Yjs relative position.
///
/// # Errors
/// [`DocError::Malformed`] or [`DocError::TooLarge`] if it cannot be read.
pub fn check_cursor(bytes: &[u8]) -> Result<()> {
    if bytes.len() > MAX_CURSOR_BYTES {
        return Err(DocError::TooLarge(bytes.len()));
    }
    guarded(|| StickyIndex::decode_v1(bytes))?
        .map(|_| ())
        .map_err(|e| DocError::Malformed(e.to_string()))
}

impl Document {
    /// This moment's version: a snapshot to show, compare or restore it by later.
    ///
    /// # Errors
    /// [`DocError::Failed`] if the document has failed.
    pub fn snapshot(&self) -> Result<Vec<u8>> {
        self.usable()?;
        guarded(|| self.doc.transact().snapshot().encode_v1())
    }

    /// The document as it was at a version.
    ///
    /// # Errors
    /// If the snapshot cannot be read, or names changes this document does not hold.
    pub fn at(&self, snapshot: &[u8]) -> Result<Self> {
        self.usable()?;
        let snapshot = decode_snapshot(snapshot)?;
        let doc = &self.doc;
        let then = guarded(|| -> Result<Vec<u8>> {
            let txn = doc.transact();
            let held = txn.state_vector();
            if snapshot
                .state_map
                .iter()
                .any(|(client, clock)| held.get(client) < *clock)
            {
                return Err(DocError::Malformed(
                    "the version holds changes this document does not".into(),
                ));
            }
            let mut encoder = EncoderV1::new();
            txn.encode_state_from_snapshot(&snapshot, &mut encoder)
                .map_err(|e| DocError::Malformed(e.to_string()))?;
            Ok(encoder.to_vec())
        })??;
        Self::from_updates([then.as_slice()])
    }

    /// Restores a version, as an update to send: the document's paragraphs are replaced with
    /// copies of the version's, with their marks, so its comments and suggestions come back
    /// with it. Everything since stays in the history. The update is applied here too.
    ///
    /// # Errors
    /// If the version cannot be read, or holds what cannot be copied.
    pub fn restore(&mut self, snapshot: &[u8]) -> Result<Vec<u8>> {
        let then = self.at(snapshot)?;
        let source = then.doc.get_or_insert_xml_fragment(FRAGMENT);
        let doc = &self.doc;
        let outcome = guarded(|| doc.get_or_insert_xml_fragment(FRAGMENT)).and_then(|target| {
            writing(doc, |txn| -> Result<Vec<u8>> {
                let read = then.doc.transact();
                let len = target.len(txn);
                target.remove_range(txn, 0, len);
                copy_children(&source, &read, &target, txn)?;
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
}

/// Copies every child of `from` to the end of `to`.
fn copy_children<F, T>(
    from: &F,
    read: &yrs::Transaction<'_>,
    to: &T,
    txn: &mut TransactionMut,
) -> Result<()>
where
    F: XmlFragment,
    T: XmlFragment,
{
    for child in from.children(read) {
        let at = to.len(txn);
        match child {
            XmlOut::Element(element) => {
                let copy: XmlElementRef =
                    to.insert(txn, at, XmlElementPrelim::empty(element.tag().clone()));
                copy_element(&element, read, &copy, txn)?;
            }
            XmlOut::Text(text) => {
                let copy: XmlTextRef = to.insert(txn, at, XmlTextPrelim::new(""));
                copy_text(&text, read, &copy, txn)?;
            }
            XmlOut::Fragment(_) => {
                return Err(DocError::Malformed("a fragment inside the text".into()));
            }
        }
    }
    Ok(())
}

fn copy_element(
    from: &XmlElementRef,
    read: &yrs::Transaction<'_>,
    to: &XmlElementRef,
    txn: &mut TransactionMut,
) -> Result<()> {
    use yrs::types::xml::Xml as _;
    for (key, value) in from.attributes(read) {
        let Out::Any(value) = value else {
            return Err(DocError::Malformed("a shared type as an attribute".into()));
        };
        to.insert_attribute(txn, key, value);
    }
    copy_children(from, read, to, txn)
}

fn copy_text(
    from: &XmlTextRef,
    read: &yrs::Transaction<'_>,
    to: &XmlTextRef,
    txn: &mut TransactionMut,
) -> Result<()> {
    let mut at = 0u32;
    for Diff {
        insert, attributes, ..
    } in from.diff(read, YChange::identity)
    {
        let attrs: Attrs = attributes.map(|a| *a).unwrap_or_default();
        match insert {
            Out::Any(Any::String(words)) => {
                to.insert_with_attributes(txn, at, &words, attrs);
                at += u32::try_from(words.encode_utf16().count()).unwrap_or(u32::MAX);
            }
            Out::Any(value) => {
                to.insert_embed_with_attributes(txn, at, value, attrs);
                at += 1;
            }
            _ => return Err(DocError::Malformed("a shared type inside text".into())),
        }
    }
    Ok(())
}
