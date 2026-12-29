//! Files: tickets for uploads and downloads (spec 5.9, decision 0031). The bytes themselves
//! travel over HTTPS, in `net`.

use std::rc::Rc;

use capnp::Error;
use scribant_files::{FilesError, UploadRequest};
use scribant_model::DeviceId;
use scribant_proto::convert::{self, BODY_CHUNK_BYTES, len, micros};
use scribant_proto::scribant_capnp::{content, file_version, files, upload};
use scribant_store::{
    Content, FileVersion, PART_BYTES, PermissionContext, Rendition, Upload, UploadTarget,
};
use uuid::Uuid;

use super::Conn;
use super::convert::{bad, object_id, refused};

/// A file service error, as the caller sees it. Failures of the server itself are logged and
/// reported without detail.
pub(crate) fn files_refused(error: FilesError) -> Error {
    match error {
        FilesError::Store(error) => refused(error),
        FilesError::Invalid(_)
        | FilesError::NoTicket
        | FilesError::Mismatch(_)
        | FilesError::Unsatisfiable(_)
        | FilesError::Incomplete(_) => Error::failed(error.to_string()),
        FilesError::Crypto(_)
        | FilesError::Random(_)
        | FilesError::Storage(_)
        | FilesError::Key(_)
        | FilesError::Converter(_) => {
            tracing::error!(%error, "file service failure");
            Error::failed("internal error".into())
        }
    }
}

/// The largest part of a PDF sent to a client's sink.
const PDF_PART_BYTES: usize = 512 * 1024;

pub(crate) struct FilesImpl {
    conn: Rc<Conn>,
    ctx: PermissionContext,
    device: DeviceId,
    session: Uuid,
}

impl FilesImpl {
    pub(crate) const fn new(
        conn: Rc<Conn>,
        ctx: PermissionContext,
        device: DeviceId,
        session: Uuid,
    ) -> Self {
        Self {
            conn,
            ctx,
            device,
            session,
        }
    }
}

fn upload_id(data: &[u8]) -> Result<Uuid, Error> {
    convert::uuid(data).map_err(bad)
}

fn write_upload(mut b: upload::Builder<'_>, u: &Upload) {
    b.set_id(u.id.as_bytes());
    b.set_name(&u.name);
    b.set_media_type(&u.media_type);
    b.set_size(u.size);
    b.set_sha256(&u.sha256);
    b.set_part_size(PART_BYTES);
    b.set_expires_at(micros(u.expires_at));
    match u.target {
        UploadTarget::NewFile { parent, id } => {
            b.set_parent(parent.as_uuid().as_bytes());
            if let Some(id) = id {
                b.set_new_file(id.as_uuid().as_bytes());
            }
        }
        UploadTarget::NewVersion { file } => b.set_file(file.as_uuid().as_bytes()),
    }
    let mut parts = b.init_parts(len(u.parts.len()));
    for (i, part) in u.parts.iter().enumerate() {
        parts.set(len(i), *part);
    }
}

fn write_content(mut b: content::Builder<'_>, c: &Content) {
    b.set_file(c.file.as_uuid().as_bytes());
    b.set_version(c.version);
    b.set_name(&c.name);
    b.set_media_type(&c.media_type);
    b.set_size(c.blob.size);
    b.set_sha256(&c.blob.sha256);
}

impl files::Server for FilesImpl {
    async fn begin_upload(
        self: Rc<Self>,
        params: files::BeginUploadParams,
        mut results: files::BeginUploadResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let parent = params.get_parent()?;
        let file = params.get_file()?;
        let target = match (parent.is_empty(), file.is_empty()) {
            (false, true) => {
                let chosen = params.get_new_file()?;
                UploadTarget::NewFile {
                    parent: object_id(parent)?,
                    id: if chosen.is_empty() {
                        None
                    } else {
                        Some(object_id(chosen)?)
                    },
                }
            }
            (true, false) => UploadTarget::NewVersion {
                file: object_id(file)?,
            },
            _ => {
                return Err(Error::failed(
                    "malformed request: name a parent or a file, not both".into(),
                ));
            }
        };
        let sha256: [u8; 32] = params
            .get_sha256()?
            .try_into()
            .map_err(|_| Error::failed("malformed request: a SHA-256 is 32 bytes".into()))?;
        let name = params
            .get_name()?
            .to_str()
            .map_err(|_| Error::failed("malformed request: the name is not UTF-8".into()))?;
        let media_type = params
            .get_media_type()?
            .to_str()
            .map_err(|_| Error::failed("malformed request: the media type is not UTF-8".into()))?;
        let begun = self
            .conn
            .shared
            .files
            .begin_upload(
                &self.ctx,
                self.device,
                UploadRequest {
                    target,
                    name: name.to_owned(),
                    media_type: media_type.to_owned(),
                    size: params.get_size(),
                    sha256,
                },
            )
            .await
            .map_err(files_refused)?;
        let mut r = results.get();
        r.set_ticket(begun.ticket.as_str());
        write_upload(r.init_upload(), &begun.upload);
        Ok(())
    }

    async fn upload(
        self: Rc<Self>,
        params: files::UploadParams,
        mut results: files::UploadResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let id = upload_id(params.get()?.get_id()?)?;
        let upload = self
            .conn
            .shared
            .files
            .upload(&self.ctx, id)
            .await
            .map_err(files_refused)?;
        write_upload(results.get().init_upload(), &upload);
        Ok(())
    }

    async fn finish_upload(
        self: Rc<Self>,
        params: files::FinishUploadParams,
        mut results: files::FinishUploadResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let id = upload_id(params.get()?.get_id()?)?;
        let finished = self
            .conn
            .shared
            .files
            .finish_upload(&self.ctx, id)
            .await
            .map_err(files_refused)?;
        let mut r = results.get();
        r.set_deduplicated(finished.deduplicated);
        convert::write_object(r.init_file(), &finished.file, BODY_CHUNK_BYTES);
        Ok(())
    }

    async fn cancel_upload(
        self: Rc<Self>,
        params: files::CancelUploadParams,
        _results: files::CancelUploadResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let id = upload_id(params.get()?.get_id()?)?;
        self.conn
            .shared
            .files
            .cancel_upload(&self.ctx, id)
            .await
            .map_err(files_refused)
    }

    async fn attachments(
        self: Rc<Self>,
        _params: files::AttachmentsParams,
        mut results: files::AttachmentsResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let container = self
            .conn
            .shared
            .store
            .attachments_container(&self.ctx)
            .await
            .map_err(refused)?;
        convert::write_object(results.get().init_container(), &container, BODY_CHUNK_BYTES);
        Ok(())
    }

    async fn my_files(
        self: Rc<Self>,
        _params: files::MyFilesParams,
        mut results: files::MyFilesResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let container = self
            .conn
            .shared
            .store
            .my_files(&self.ctx)
            .await
            .map_err(refused)?;
        convert::write_object(results.get().init_container(), &container, BODY_CHUNK_BYTES);
        Ok(())
    }

    async fn versions(
        self: Rc<Self>,
        params: files::VersionsParams,
        mut results: files::VersionsResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let file = object_id(params.get()?.get_file()?)?;
        let versions = self
            .conn
            .shared
            .store
            .file_versions(&self.ctx, file)
            .await
            .map_err(refused)?;
        let mut list = results.get().init_versions(len(versions.len()));
        for (i, v) in versions.iter().enumerate() {
            write_version(list.reborrow().get(len(i)), v);
        }
        Ok(())
    }

    async fn restore(
        self: Rc<Self>,
        params: files::RestoreParams,
        mut results: files::RestoreResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let file = object_id(params.get_file()?)?;
        let object = self
            .conn
            .shared
            .store
            .restore_file_version(&self.ctx, file, params.get_version())
            .await
            .map_err(refused)?;
        convert::write_object(results.get().init_file(), &object, BODY_CHUNK_BYTES);
        Ok(())
    }

    async fn check_out(
        self: Rc<Self>,
        params: files::CheckOutParams,
        mut results: files::CheckOutResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let file = object_id(params.get()?.get_file()?)?;
        let object = self
            .conn
            .shared
            .store
            .check_out_file(&self.ctx, file)
            .await
            .map_err(refused)?;
        convert::write_object(results.get().init_file(), &object, BODY_CHUNK_BYTES);
        Ok(())
    }

    async fn check_in(
        self: Rc<Self>,
        params: files::CheckInParams,
        mut results: files::CheckInResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let file = object_id(params.get()?.get_file()?)?;
        let object = self
            .conn
            .shared
            .store
            .check_in_file(&self.ctx, file)
            .await
            .map_err(refused)?;
        convert::write_object(results.get().init_file(), &object, BODY_CHUNK_BYTES);
        Ok(())
    }

    async fn download(
        self: Rc<Self>,
        params: files::DownloadParams,
        mut results: files::DownloadResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let file = object_id(params.get_file()?)?;
        let version = match params.get_version() {
            0 => None,
            v => Some(v),
        };
        let rendition = match (params.get_thumbnail(), params.get_preview()) {
            (false, false) => Rendition::Content,
            (true, false) => Rendition::Thumbnail,
            (false, true) => Rendition::Preview,
            (true, true) => return Err(Error::failed("a thumbnail or a preview, not both".into())),
        };
        let (ticket, content, expires_at) = self
            .conn
            .shared
            .files
            .download_ticket(
                &self.ctx,
                self.device,
                self.session,
                file,
                version,
                rendition,
            )
            .await
            .map_err(files_refused)?;
        let mut r = results.get();
        r.set_ticket(ticket.as_str());
        r.set_expires_at(micros(expires_at));
        write_content(r.init_content(), &content);
        Ok(())
    }

    async fn templates(
        self: Rc<Self>,
        params: files::TemplatesParams,
        mut results: files::TemplatesResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let space = object_id(params.get()?.get_space()?)?;
        let container = self
            .conn
            .shared
            .store
            .templates(&self.ctx, space)
            .await
            .map_err(refused)?;
        convert::write_object(results.get().init_container(), &container, BODY_CHUNK_BYTES);
        Ok(())
    }

    async fn export_pdf(
        self: Rc<Self>,
        params: files::ExportPdfParams,
        mut results: files::ExportPdfResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let document = object_id(params.get_document()?)?;
        let sink = params.get_sink()?;
        let pdf = self
            .conn
            .shared
            .files
            .document_pdf(&self.ctx, document)
            .await
            .map_err(files_refused)?;
        for part in pdf.chunks(PDF_PART_BYTES) {
            let mut request = sink.part_request();
            request.get().set_bytes(part);
            request.send().await?;
        }
        results.get().set_size(pdf.len() as u64);
        Ok(())
    }
}

/// One of a file's versions, as the protocol sends it.
fn write_version(mut b: file_version::Builder<'_>, v: &FileVersion) {
    b.set_version(v.version);
    b.set_name(v.name.as_str());
    b.set_media_type(v.media_type.as_str());
    b.set_size(v.size);
    b.set_sha256(&v.sha256);
    b.set_by(v.created_by.as_uuid().as_bytes());
    b.set_at(micros(v.created_at));
    b.set_restored_from(v.restored_from.unwrap_or(0));
    b.set_thumbnail(v.thumbnail);
}
