//! One org's index on disk, and the cursor into the org's events it has reached
//! (spec 6.4, decision 0035).
//!
//! The cursor is the commit's payload, so the documents and the cursor are always committed
//! together: after a crash the index resumes exactly where its last commit left it. An index
//! of another schema version, or one that cannot be read, is removed and built again from
//! PostgreSQL; nothing in it is kept anywhere else.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use scribant_model::ObjectId;
use scribant_store::IndexItem;
use serde::{Deserialize, Serialize};
use tantivy::directory::MmapDirectory;
use tantivy::{Index, IndexReader, IndexWriter, ReloadPolicy, Searcher, TantivyDocument, Term};

use crate::schema::{Fields, SCHEMA_VERSION, register_tokenizer};
use crate::{Result, SearchError};

/// The writer's memory before it writes a segment to disk.
const WRITER_MEMORY: usize = 32 * 1024 * 1024;

/// What each commit records.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct Payload {
    schema: u32,
    seq: u64,
}

/// One org's index.
pub(crate) struct OrgIndex {
    pub(crate) fields: Fields,
    index: Index,
    reader: IndexReader,
    writer: Mutex<IndexWriter<TantivyDocument>>,
    /// The last event reflected in the committed documents; `None` until first built.
    seq: Mutex<Option<u64>>,
    /// One catch-up at a time.
    pub(crate) indexing: tokio::sync::Mutex<()>,
}

fn create_dir(dir: &Path) -> Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(dir)
        .map_err(|e| SearchError::Io(format!("{}: {e}", dir.display())))
}

impl OrgIndex {
    /// Opens the index in `dir`, or makes an empty one there if there is none, or none that
    /// this version can use.
    pub(crate) fn open(dir: &Path) -> Result<Self> {
        match Self::open_existing(dir) {
            Ok(Some(index)) => return Ok(index),
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(dir = %dir.display(), %error, "the search index is unusable; building it again");
            }
        }
        if dir.exists() {
            std::fs::remove_dir_all(dir)
                .map_err(|e| SearchError::Io(format!("{}: {e}", dir.display())))?;
        }
        create_dir(dir)?;
        let (schema, fields) = Fields::schema();
        let index = Index::create_in_dir(dir, schema)?;
        Self::with(index, fields, None)
    }

    /// The index in `dir` if there is one of this schema version.
    fn open_existing(dir: &Path) -> Result<Option<Self>> {
        if !dir.join("meta.json").exists() {
            return Ok(None);
        }
        let directory = MmapDirectory::open(dir)?;
        let index = Index::open(directory)?;
        let (schema, fields) = Fields::schema();
        if index.schema() != schema {
            return Ok(None);
        }
        let payload = index
            .load_metas()?
            .payload
            .map(|p| serde_json::from_str::<Payload>(&p))
            .transpose()
            .map_err(|e| SearchError::Io(format!("the index's payload: {e}")))?;
        match payload {
            Some(p) if p.schema == SCHEMA_VERSION => {
                Self::with(index, fields, Some(p.seq)).map(Some)
            }
            _ => Ok(None),
        }
    }

    fn with(index: Index, fields: Fields, seq: Option<u64>) -> Result<Self> {
        register_tokenizer(&index);
        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()?;
        let writer = index.writer_with_num_threads(1, WRITER_MEMORY)?;
        Ok(Self {
            fields,
            index,
            reader,
            writer: Mutex::new(writer),
            seq: Mutex::new(seq),
            indexing: tokio::sync::Mutex::new(()),
        })
    }

    /// The last event the committed documents reflect, if the index has been built.
    pub(crate) fn seq(&self) -> Option<u64> {
        *self.seq.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn searcher(&self) -> Searcher {
        self.reader.searcher()
    }

    pub(crate) const fn index(&self) -> &Index {
        &self.index
    }

    /// Applies a batch and commits it with `seq`, or, with `clear`, replaces everything with
    /// it. Blocking: call it off the async runtime.
    pub(crate) fn apply(
        &self,
        clear: bool,
        upsert: &[IndexItem],
        remove: &[ObjectId],
        seq: Option<u64>,
    ) -> Result<()> {
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        if clear {
            writer.delete_all_documents()?;
        }
        for id in remove {
            writer.delete_term(Term::from_field_text(self.fields.id, &id.to_string()));
        }
        for item in upsert {
            writer.delete_term(Term::from_field_text(
                self.fields.id,
                &item.object.id.to_string(),
            ));
            writer.add_document(self.fields.document(item))?;
        }
        if let Some(seq) = seq {
            let mut commit = writer.prepare_commit()?;
            commit.set_payload(
                &serde_json::to_string(&Payload {
                    schema: SCHEMA_VERSION,
                    seq,
                })
                .map_err(|e| SearchError::Io(e.to_string()))?,
            );
            commit.commit()?;
            self.reader.reload()?;
            *self.seq.lock().unwrap_or_else(PoisonError::into_inner) = Some(seq);
        }
        Ok(())
    }

    /// Drops what has been applied since the last commit, after a batch failed halfway.
    pub(crate) fn roll_back(&self) -> Result<()> {
        self.writer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .rollback()?;
        Ok(())
    }
}

/// Where `org`'s index lives under `root`.
pub(crate) fn org_dir(root: &Path, org: scribant_model::OrgId) -> PathBuf {
    root.join(org.to_string())
}
