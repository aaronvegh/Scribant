//! The index's schema and how an object becomes a document (spec 6.4, decision 0035).

use scribant_model::State;
use scribant_store::IndexItem;
use tantivy::schema::{
    DateOptions, DateTimePrecision, FAST, Field, INDEXED, IndexRecordOption, STORED, STRING,
    Schema, TextFieldIndexing, TextOptions,
};
use tantivy::tokenizer::{
    AsciiFoldingFilter, LowerCaser, RemoveLongFilter, SimpleTokenizer, TextAnalyzer,
};
use tantivy::{DateTime, Index, TantivyDocument};

/// Changes whenever the schema or the way documents are made changes; an index of another
/// version is built again.
pub(crate) const SCHEMA_VERSION: u32 = 1;

/// The tokenizer for titles and text: words of letters and digits, lower-cased, with accents
/// folded to ASCII, so `café` finds `cafe`. No stemming or stop words, which are one language's.
pub(crate) const TOKENIZER: &str = "coldline";

/// Words longer than this are left out: they are not words people type.
const LONGEST_WORD: usize = 40;

/// The fields of a document.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Fields {
    pub(crate) id: Field,
    pub(crate) type_name: Field,
    pub(crate) acl_root: Field,
    pub(crate) owner: Field,
    pub(crate) is_root: Field,
    pub(crate) path: Field,
    pub(crate) author: Field,
    pub(crate) modified: Field,
    pub(crate) trashed: Field,
    pub(crate) lifecycle: Field,
    pub(crate) attachment: Field,
    pub(crate) title: Field,
    pub(crate) text: Field,
}

impl Fields {
    pub(crate) fn schema() -> (Schema, Self) {
        let mut builder = Schema::builder();
        let words = TextOptions::default().set_stored().set_indexing_options(
            TextFieldIndexing::default()
                .set_tokenizer(TOKENIZER)
                .set_index_option(IndexRecordOption::WithFreqsAndPositions),
        );
        let fields = Self {
            id: builder.add_text_field("id", STRING | STORED),
            type_name: builder.add_text_field("type", STRING | STORED),
            acl_root: builder.add_text_field("acl_root", STRING | STORED),
            owner: builder.add_text_field("owner", STRING | STORED),
            is_root: builder.add_u64_field("is_root", INDEXED | STORED),
            path: builder.add_text_field("path", STRING | STORED),
            author: builder.add_text_field("author", STRING | STORED),
            modified: builder.add_date_field(
                "modified",
                // To the microsecond, as PostgreSQL keeps it, so that "newest first" orders
                // changes made within the same second.
                DateOptions::from(INDEXED | FAST | STORED)
                    .set_precision(DateTimePrecision::Microseconds),
            ),
            trashed: builder.add_u64_field("trashed", INDEXED | STORED),
            lifecycle: builder.add_text_field("lifecycle", STRING | STORED),
            attachment: builder.add_u64_field("attachment", INDEXED | STORED),
            title: builder.add_text_field("title", words.clone()),
            text: builder.add_text_field("text", words),
        };
        (builder.build(), fields)
    }

    /// The document for `item`.
    pub(crate) fn document(&self, item: &IndexItem) -> TantivyDocument {
        let object = &item.object;
        let mut doc = TantivyDocument::default();
        doc.add_text(self.id, object.id.to_string());
        doc.add_text(self.type_name, object.type_ref.name.as_str());
        doc.add_text(self.acl_root, item.acl_root.to_string());
        doc.add_text(self.owner, object.owner.to_string());
        doc.add_u64(self.is_root, u64::from(object.parent.is_none()));
        for ancestor in &object.path {
            doc.add_text(self.path, ancestor.to_string());
        }
        doc.add_text(self.author, object.created_by.to_string());
        doc.add_date(self.modified, date(object.modified_at));
        doc.add_u64(self.trashed, u64::from(object.state != State::Live));
        if let Some(state) = &object.lifecycle_state {
            doc.add_text(self.lifecycle, state);
        }
        doc.add_u64(self.attachment, u64::from(item.has_attachment));
        if let Some(title) = &item.found.title {
            doc.add_text(self.title, title);
        }
        if !item.found.text.is_empty() {
            doc.add_text(self.text, &item.found.text);
        }
        doc
    }
}

/// A moment, as the index keeps it: to the microsecond.
pub(crate) fn date(at: time::OffsetDateTime) -> DateTime {
    let micros = at.unix_timestamp_nanos() / 1000;
    DateTime::from_timestamp_micros(i64::try_from(micros).unwrap_or(i64::MAX))
}

/// Registers the tokenizer on `index`.
pub(crate) fn register_tokenizer(index: &Index) {
    index.tokenizers().register(
        TOKENIZER,
        TextAnalyzer::builder(SimpleTokenizer::default())
            .filter(RemoveLongFilter::limit(LONGEST_WORD))
            .filter(LowerCaser)
            .filter(AsciiFoldingFilter)
            .build(),
    );
}
