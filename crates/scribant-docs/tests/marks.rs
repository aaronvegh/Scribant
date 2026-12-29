//! Comments, suggestions and versions in a document (decision 0108), edited as Tiptap's binding
//! would: each paragraph an `XmlElement` holding an `XmlText`, each mark a formatting attribute.

#![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

use std::collections::HashMap;
use std::sync::Arc;

use scribant_docs::{
    DocError, Document, FRAGMENT, Suggestion, SuggestionKind, check_cursor, check_snapshot,
};
use yrs::types::Attrs;
use yrs::updates::encoder::Encode as _;
use yrs::{
    Any, Assoc, IndexedSequence as _, Map as _, ReadTxn as _, Text as _, Transact as _,
    TransactionMut, XmlElementPrelim, XmlFragment as _, XmlOut, XmlTextPrelim, XmlTextRef,
};

const ADA: &str = "0190d5f2-0000-7000-8000-00000000000a";
const CY: &str = "0190d5f2-0000-7000-8000-00000000000c";

/// Runs an edit on `document` and returns it as an update.
fn edit(document: &Document, f: impl FnOnce(&mut TransactionMut, &[XmlTextRef])) -> Vec<u8> {
    let doc = document.doc().unwrap();
    let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
    let before = doc.transact().state_vector();
    {
        let mut txn = doc.transact_mut();
        let texts: Vec<XmlTextRef> = fragment
            .successors(&txn)
            .filter_map(|n| match n {
                XmlOut::Text(t) => Some(t),
                _ => None,
            })
            .collect();
        f(&mut txn, &texts);
    }
    doc.transact().encode_diff_v1(&before)
}

fn paragraph(document: &Document, words: &str) -> Vec<u8> {
    let doc = document.doc().unwrap();
    let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
    let before = doc.transact().state_vector();
    {
        let mut txn = doc.transact_mut();
        let at = fragment.len(&txn);
        let p = fragment.insert(&mut txn, at, XmlElementPrelim::empty("paragraph"));
        let text = p.insert(&mut txn, 0, XmlTextPrelim::new(""));
        text.insert(&mut txn, 0, words);
    }
    doc.transact().encode_diff_v1(&before)
}

fn mark(name: &str, fields: &[(&str, Any)]) -> Attrs {
    let map: HashMap<String, Any> = fields
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect();
    let mut attrs = Attrs::new();
    attrs.insert(Arc::from(name), Any::Map(Arc::new(map)));
    attrs
}

fn s(v: &str) -> Any {
    Any::String(Arc::from(v))
}

fn comment(id: &str) -> Attrs {
    mark("comment--AbCdEf12", &[("id", s(id))])
}

fn suggestion(kind: &str, id: &str, by: &str) -> Attrs {
    mark(
        kind,
        &[
            ("id", s(id)),
            ("by", s(by)),
            ("at", Any::from(1_700_000_000_000_i64)),
        ],
    )
}

/// A document with two paragraphs, as Ada wrote them, and Cy's replica of it.
fn written() -> (Document, Document) {
    let ada = Document::new();
    let one = paragraph(&ada, "We freeze on Tuesday.");
    let two = paragraph(&ada, "The gateway needs two weeks of real mail.");
    let cy = Document::from_updates([one.as_slice(), two.as_slice()]).unwrap();
    (ada, cy)
}

#[test]
fn comments_are_read_from_their_marks_and_survive_edits_around_them() {
    let (mut ada, _) = written();
    let c = edit(&ada, |txn, t| t[0].format(txn, 3, 6, comment("c1")));
    let e = edit(&ada, |txn, t| {
        t[0].insert(txn, 0, "Note: ");
        t[0].insert(txn, 18, " finally");
    });
    let _ = (c, e);
    let found = ada.comments().unwrap();
    assert_eq!(found.get("c1").map(String::as_str), Some("freeze"));
    // Overlapping comments each keep their words.
    edit(&ada, |txn, t| {
        t[0].format(txn, 9, 9, mark("comment--ZzZzZz99", &[("id", s("c2"))]));
    });
    let found = ada.comments().unwrap();
    assert_eq!(found["c1"], "freeze");
    assert_eq!(found["c2"], "freeze on");
    let _ = &mut ada;
}

#[test]
fn a_contribution_may_comment_and_suggest_but_change_nothing_else() {
    let (ada, cy) = written();
    let check = |update: &[u8]| ada.check_contribution(update, CY);
    let not_a = |r: Result<(), DocError>| matches!(r, Err(DocError::NotAContribution(_)));

    // Comments, and Cy's own suggestions: taken.
    let commented = edit(&cy, |txn, t| t[0].format(txn, 3, 6, comment("c1")));
    check(&commented).unwrap();
    ada.doc().unwrap();
    let mut ada = ada;
    ada.apply(&commented).unwrap();
    let inserted = edit(&cy, |txn, t| {
        t[1].insert_with_attributes(txn, 18, "at least ", suggestion("insertion", "s1", CY));
    });
    ada.check_contribution(&inserted, CY).unwrap();
    ada.apply(&inserted).unwrap();
    let deleted = edit(&cy, |txn, t| {
        t[1].format(txn, 27, 9, suggestion("deletion", "s2", CY));
    });
    ada.check_contribution(&deleted, CY).unwrap();
    ada.apply(&deleted).unwrap();
    // Taking back her own suggested words is hers to do.
    let withdrawn = edit(&cy, |txn, t| t[1].remove_range(txn, 18, 9));
    ada.check_contribution(&withdrawn, CY).unwrap();

    let ada_ref = &ada;
    let refused = |update: Vec<u8>| not_a(ada_ref.check_contribution(&update, CY));
    // Changing the words, or formatting them.
    let cy2 = Document::from_updates([ada.encode().unwrap().as_slice()]).unwrap();
    assert!(refused(edit(&cy2, |txn, t| t[0].insert(txn, 0, "Hi "))));
    assert!(refused(edit(&cy2, |txn, t| t[0].remove_range(txn, 0, 3))));
    let mut bold = Attrs::new();
    bold.insert(Arc::from("bold"), Any::Bool(true));
    assert!(refused(edit(&cy2, |txn, t| t[0].format(
        txn,
        0,
        2,
        bold.clone()
    ))));
    // Suggesting as someone else, or marking existing words as her insertion.
    assert!(refused(edit(&cy2, |txn, t| {
        t[0].insert_with_attributes(txn, 0, "x", suggestion("insertion", "s3", ADA));
    })));
    assert!(refused(edit(&cy2, |txn, t| {
        t[0].format(txn, 0, 2, suggestion("deletion", "s4", ADA));
    })));
    assert!(refused(edit(&cy2, |txn, t| {
        t[0].format(txn, 0, 2, suggestion("insertion", "s5", CY));
    })));
    // Taking a comment away.
    assert!(refused(edit(&cy2, |txn, t| {
        let mut unmark = Attrs::new();
        unmark.insert(Arc::from("comment--AbCdEf12"), Any::Null);
        t[0].format(txn, 3, 6, unmark);
    })));
    // A new paragraph.
    assert!(refused(paragraph(&cy2, "Mine")));
    // Another root type.
    let other = {
        let doc = cy2.doc().unwrap();
        let before = doc.transact().state_vector();
        doc.get_or_insert_map("elsewhere")
            .insert(&mut doc.transact_mut(), "k", "v");
        doc.transact().encode_diff_v1(&before)
    };
    assert!(refused(other));
    // An update that waits on changes not yet held.
    let ahead = Document::from_updates([ada.encode().unwrap().as_slice()]).unwrap();
    let skipped = edit(&ahead, |txn, t| t[0].format(txn, 3, 6, comment("c9")));
    let after_skipped = edit(&ahead, |txn, t| t[0].format(txn, 0, 2, comment("c10")));
    let _ = skipped;
    assert!(refused(after_skipped));
}

#[test]
fn suggestions_are_listed_and_accepted_or_rejected() {
    let (mut ada, _) = written();
    ada.apply(&edit(&ada, |txn, t| {
        t[1].insert_with_attributes(txn, 18, "at least ", suggestion("insertion", "s1", CY));
        t[0].format(txn, 3, 6, suggestion("deletion", "s2", CY));
    }))
    .unwrap();
    let listed = ada.suggestions().unwrap();
    assert_eq!(
        listed,
        vec![
            Suggestion {
                id: "s2".into(),
                kind: SuggestionKind::Deletion,
                by: CY.into(),
                at: Some(1_700_000_000_000),
                text: "freeze".into(),
            },
            Suggestion {
                id: "s1".into(),
                kind: SuggestionKind::Insertion,
                by: CY.into(),
                at: Some(1_700_000_000_000),
                text: "at least ".into(),
            },
        ]
    );
    let mut replica = Document::from_updates([ada.encode().unwrap().as_slice()]).unwrap();
    // Accepting the insertion keeps its words; rejecting the deletion keeps its words too.
    let accepted = ada.resolve_suggestion("s1", true).unwrap();
    let rejected = ada.resolve_suggestion("s2", false).unwrap();
    assert!(ada.suggestions().unwrap().is_empty());
    let xml = ada.xml().unwrap();
    assert!(xml.contains("needs at least two weeks"), "{xml}");
    assert!(xml.contains("We freeze on"), "{xml}");
    assert!(
        !xml.contains("insertion") && !xml.contains("deletion"),
        "{xml}"
    );
    replica.apply(&accepted).unwrap();
    replica.apply(&rejected).unwrap();
    assert_eq!(replica.xml().unwrap(), xml);

    // The other way round: rejecting an insertion removes its words; accepting a deletion too.
    let (mut bea, _) = written();
    bea.apply(&edit(&bea, |txn, t| {
        t[1].insert_with_attributes(txn, 18, "at least ", suggestion("insertion", "s1", CY));
        t[0].format(txn, 3, 7, suggestion("deletion", "s2", CY));
    }))
    .unwrap();
    bea.resolve_suggestion("s1", false).unwrap();
    bea.resolve_suggestion("s2", true).unwrap();
    let xml = bea.xml().unwrap();
    assert!(xml.contains("We on Tuesday."), "{xml}");
    assert!(xml.contains("needs two weeks"), "{xml}");
    // One that is not there changes nothing.
    let none = bea.resolve_suggestion("gone", true).unwrap();
    assert!(scribant_docs::is_empty_update(&none).unwrap());
}

#[test]
fn a_version_is_shown_and_restored_from_its_snapshot() {
    let (mut ada, _) = written();
    ada.apply(&edit(&ada, |txn, t| t[0].format(txn, 3, 6, comment("c1"))))
        .unwrap();
    let sent = ada.snapshot().unwrap();
    check_snapshot(&sent).unwrap();
    let then = ada.xml().unwrap();
    ada.apply(&edit(&ada, |txn, t| {
        t[0].remove_range(txn, 0, 10);
        t[1].insert(txn, 0, "Later: ");
    }))
    .unwrap();
    ada.apply(&paragraph(&ada, "A third paragraph.")).unwrap();
    let now = ada.xml().unwrap();
    assert_ne!(now, then);

    // Shown as it was.
    assert_eq!(ada.at(&sent).unwrap().xml().unwrap(), then);
    // Restored, with its comment: an update another replica takes the same way.
    let mut replica = Document::from_updates([ada.encode().unwrap().as_slice()]).unwrap();
    let restore = ada.restore(&sent).unwrap();
    assert_eq!(ada.xml().unwrap(), then);
    assert_eq!(ada.comments().unwrap()["c1"], "freeze");
    replica.apply(&restore).unwrap();
    assert_eq!(replica.xml().unwrap(), then);
    // What came between is still there to show.
    let later = replica.snapshot().unwrap();
    assert_eq!(replica.at(&later).unwrap().xml().unwrap(), then);

    // A version from a document that holds more is refused, not made up.
    let elsewhere = Document::new();
    paragraph(&elsewhere, "Something else entirely, and longer");
    let foreign = elsewhere.snapshot().unwrap();
    assert!(ada.at(&foreign).is_err());
    assert!(check_snapshot(&[0xff; 9]).is_err());
}

#[test]
fn a_cursor_is_a_relative_position() {
    let (ada, _) = written();
    let doc = ada.doc().unwrap();
    let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
    let txn = doc.transact();
    let Some(XmlOut::Text(text)) = fragment
        .successors(&txn)
        .find(|n| matches!(n, XmlOut::Text(_)))
    else {
        unreachable!()
    };
    let position = text.sticky_index(&txn, 4, Assoc::After).unwrap();
    check_cursor(&position.encode_v1()).unwrap();
    assert!(check_cursor(&[0xff; 4]).is_err());
    assert!(check_cursor(&[0; 300]).is_err());
}

#[test]
fn an_update_that_skips_changes_is_refused() {
    let (ada, cy) = written();
    // Cy's first change is refused and never stored; her next follows it, so it skips it.
    let refused = edit(&cy, |txn, t| t[0].insert(txn, 0, "Hi "));
    let next = edit(&cy, |txn, t| t[0].format(txn, 6, 6, comment("c1")));
    assert!(ada.check_continues(&refused).is_ok());
    assert!(ada.check_continues(&next).is_err());
    assert!(matches!(
        ada.check_contribution(&next, CY),
        Err(DocError::NotAContribution(_))
    ));
    // Once the first is held, the next follows on.
    let mut held =
        Document::from_updates([ada.encode().unwrap().as_slice(), refused.as_slice()]).unwrap();
    held.check_continues(&next).unwrap();
    held.apply(&next).unwrap();
}
