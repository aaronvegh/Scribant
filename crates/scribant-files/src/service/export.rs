//! A document exported as a PDF (spec 8.4, decision 0111): its content read as the user, made
//! into a Word file with the images they may see, and that made into a PDF by the preview
//! converter, which is where Office files are opened (decision 0110).

use scribant_converter::service::{CONVERT_TIMEOUT, Connection};
use scribant_converter::{Kind, Reply, Request};
use scribant_docs::Document;
use scribant_formats::docx::{self, MAX_IMAGE_BYTES, Picture};
use scribant_model::ObjectId;
use scribant_store::{PermissionContext, StoreError};
use std::collections::HashMap;

use super::Files;
use crate::blobs::{BlobRef, part_count};
use crate::crypto::PART_SIZE;
use crate::error::FilesError;

/// The most bytes of images one PDF is made with.
const MAX_IMAGES_BYTES: u64 = 256 << 20;

impl Files {
    /// `document` as a PDF, for `ctx`'s actor. Needs `view` on the document; an image shows
    /// only if the actor may view its file, and is otherwise left out as on export to Word.
    ///
    /// # Errors
    /// [`FilesError::Store`] if the actor cannot see the document; [`FilesError::Invalid`] if
    /// this server has no converter, or the document cannot be made into one;
    /// [`FilesError::Converter`] if the converter fails.
    #[tracing::instrument(skip(self), fields(org = %ctx.org()))]
    pub async fn document_pdf(
        &self,
        ctx: &PermissionContext,
        document: ObjectId,
    ) -> Result<Vec<u8>, FilesError> {
        let Some(socket) = self.converter.clone() else {
            return Err(FilesError::Invalid(
                "this server has no converter, so it cannot make a PDF".into(),
            ));
        };
        let object = self.store.get(ctx, document).await?;
        let title = object
            .body
            .get("title")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let state = self.store.document_state(ctx, document).await?;
        let content = content_of(document, &state.parts)?;
        let pictures = self.pictures(ctx, &content).await?;
        let file = docx::export(&content, &title, &mut |id| pictures.get(id).cloned())
            .map_err(|e| FilesError::Invalid(e.to_string()))?;
        let request = Request {
            kind: Kind::Office,
            extension: "docx".to_owned(),
            size: file.len() as u64,
        };
        let reply = tokio::time::timeout(CONVERT_TIMEOUT, async {
            let mut connection = Connection::open(&socket, &request).await?;
            for part in file.chunks(PART_SIZE) {
                connection.send(part).await?;
            }
            connection.finish().await
        })
        .await
        .map_err(|_| FilesError::Converter("it took too long".into()))?
        .map_err(|e| FilesError::Converter(e.to_string()))?;
        match reply {
            // The reply comes from where hostile files are opened: keep only what is a PDF.
            Reply::Made { pdf, .. } if pdf.starts_with(b"%PDF-") => {
                tracing::info!(%document, bytes = pdf.len(), "document exported as a PDF");
                Ok(pdf)
            }
            Reply::Made { .. } => Err(FilesError::Converter("it sent no PDF".into())),
            Reply::NotMade(why) => {
                tracing::warn!(%why, %document, "no PDF of a document");
                Err(FilesError::Invalid(
                    "the document could not be made into a PDF".into(),
                ))
            }
        }
    }

    /// The images `content` shows that the actor may see, by file id: each within the
    /// limits on images in a Word file, and all of them within [`MAX_IMAGES_BYTES`].
    async fn pictures(
        &self,
        ctx: &PermissionContext,
        content: &serde_json::Value,
    ) -> Result<HashMap<String, Picture>, FilesError> {
        let mut pictures = HashMap::new();
        let mut total = 0u64;
        for id in scribant_formats::image_files(content) {
            let Ok(file) = id.parse::<ObjectId>() else {
                continue;
            };
            let found = match self.store.file_content(ctx, file).await {
                Ok(found) => found,
                // One the actor may not see, or that is gone, is left out.
                Err(StoreError::NotFound(_) | StoreError::Forbidden { .. }) => continue,
                Err(other) => return Err(other.into()),
            };
            let size = found.blob.size;
            if !found.media_type.starts_with("image/")
                || size > MAX_IMAGE_BYTES
                || total + size > MAX_IMAGES_BYTES
            {
                continue;
            }
            total += size;
            let key = self
                .data_key(
                    ctx.org(),
                    found.blob.id,
                    found.blob.key_version,
                    &found.blob.data_key,
                )
                .await?;
            let blob = BlobRef {
                org: ctx.org().as_uuid(),
                id: found.blob.id,
                key: &key,
                size,
            };
            let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
            for part in 0..part_count(size) {
                bytes.extend_from_slice(&self.blobs.part(&blob, part).await?);
            }
            pictures.insert(
                id,
                Picture {
                    bytes,
                    media_type: found.media_type,
                },
            );
        }
        Ok(pictures)
    }
}

/// A document's content as Scribant Rich Text, from its snapshot and the updates after it.
fn content_of(document: ObjectId, parts: &[Vec<u8>]) -> Result<serde_json::Value, FilesError> {
    let corrupt = |why: String| FilesError::Store(StoreError::Corrupt(why));
    let (snapshot, updates) = parts
        .split_first()
        .ok_or_else(|| corrupt(format!("document {document} has no content")))?;
    let (merged, left_out) = Document::merged(snapshot, updates.iter().map(Vec::as_slice))
        .map_err(|e| corrupt(format!("document {document}: {e}")))?;
    if left_out > 0 {
        tracing::warn!(%document, left_out, "stored updates could not be applied");
    }
    merged
        .rich_text()
        .map_err(|e| corrupt(format!("document {document}: {e}")))
}
