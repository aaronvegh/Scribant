//! What the app can ask of Docs' browser (spec 8.4, decisions 0109, 0111, 0112): its places
//! and listings are live queries, read and watched like any other; these are what a person
//! does to folders, documents and files.

use std::path::{Path, PathBuf};

use scribant_client_core::Client;
use scribant_client_core::exchange::Format;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::protocol::Failure;

/// A request about an account's folders, documents and files, by its `op`.
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Request {
    /// Makes a folder in a space, a folder or My files. Its id.
    CreateFolder {
        account: String,
        parent: String,
        name: String,
    },
    /// Makes an empty document. Its id.
    CreateDocument {
        account: String,
        parent: String,
        title: String,
    },
    /// The user's own files' folder, made the first time it is asked for. Its id.
    MyFiles { account: String },
    /// The templates a new document in a space can start from: the space's own, then the
    /// starters every org has.
    Templates { account: String, space: String },
    /// Makes a document from a template: a document's id, or a starter's. Its id.
    CreateFromTemplate {
        account: String,
        parent: String,
        title: String,
        template: String,
        /// The person's language, for a starter's words.
        locale: String,
    },
    /// Makes a document of a Markdown or Word file at a path. Its id.
    ImportDocument {
        account: String,
        parent: String,
        title: String,
        format: Format,
        path: PathBuf,
    },
    /// Writes a document as Markdown, Word or PDF where the person asked for it.
    ExportDocument {
        account: String,
        document: String,
        format: Format,
        dest: PathBuf,
    },
    /// Says a document or a file was opened on this device, for Recent.
    DocsOpened { account: String, object: String },
    /// Stars a folder, a document or a file, for the user alone; or takes its star off.
    StarItem {
        account: String,
        item: String,
        starred: bool,
    },
    /// Moves a folder, a document or a file into another container.
    MoveObject {
        account: String,
        object: String,
        parent: String,
    },
    /// Renames a folder or a file, or retitles a document.
    RenameObject {
        account: String,
        object: String,
        name: String,
        /// Whether it is a document, whose name is its title.
        #[serde(default)]
        document: bool,
    },
    /// Moves an object to the trash.
    TrashObject { account: String, object: String },
    /// Brings an object back from the trash.
    RestoreObject { account: String, object: String },
    /// Gives a person or a group a role on an object: `coldline.viewer`, `.commenter`,
    /// `.editor` or `.manager`.
    Grant {
        account: String,
        object: String,
        principal: String,
        role: String,
    },
    /// Takes a grant back.
    Revoke {
        account: String,
        object: String,
        grant: String,
    },
    /// Whether a folder takes its access from the container it is in.
    SetInherits {
        account: String,
        object: String,
        inherits: bool,
    },
    /// Everyone who can reach an object, and through what, from the server.
    WhoHasAccess { account: String, object: String },
    /// Uploads the file at a path into a folder. The upload's id.
    #[serde(rename_all = "camelCase")]
    UploadFile {
        account: String,
        parent: String,
        path: String,
        #[serde(default)]
        media_type: Option<String>,
    },
    /// Uploads a copy of the file at a path into a folder as a new file whose id is chosen
    /// now: the file's id, which a document beside it names at once to show a picture.
    #[serde(rename_all = "camelCase")]
    UploadNamed {
        account: String,
        parent: String,
        path: String,
        #[serde(default)]
        media_type: Option<String>,
    },
    /// Opens a text or Markdown file to be changed as a document is (decision 0115): its
    /// name, how it is written back, the version the change builds on, and its content as
    /// rich text.
    OpenTextFile { account: String, file: String },
    /// Saves a text or Markdown file's content, rich text, as its next version. Nothing is
    /// saved if someone else saved one since it was opened: the answer names theirs.
    SaveTextFile {
        account: String,
        file: String,
        content: Value,
    },
    /// Uploads the file at a path as a file's next version. The upload's id.
    #[serde(rename_all = "camelCase")]
    UploadVersion {
        account: String,
        file: String,
        path: String,
        #[serde(default)]
        media_type: Option<String>,
    },
    /// Stops an upload.
    CancelUpload { account: String, upload: String },
    /// Tries an upload that stopped again.
    RetryUpload { account: String, upload: String },
    /// A file's versions, newest first, from the server.
    FileVersions { account: String, file: String },
    /// Makes one of a file's earlier versions its newest.
    RestoreFileVersion {
        account: String,
        file: String,
        version: u32,
    },
    /// Checks a file out to the user, so that others know not to change it; or back in.
    CheckOutFile {
        account: String,
        file: String,
        out: bool,
    },
}

/// Whether `op` is one of these.
pub(crate) fn asks(op: &str) -> bool {
    matches!(
        op,
        "createFolder"
            | "createDocument"
            | "myFiles"
            | "templates"
            | "createFromTemplate"
            | "importDocument"
            | "exportDocument"
            | "docsOpened"
            | "starItem"
            | "moveObject"
            | "renameObject"
            | "trashObject"
            | "restoreObject"
            | "grant"
            | "revoke"
            | "setInherits"
            | "whoHasAccess"
            | "uploadFile"
            | "uploadNamed"
            | "openTextFile"
            | "saveTextFile"
            | "uploadVersion"
            | "cancelUpload"
            | "retryUpload"
            | "fileVersions"
            | "restoreFileVersion"
            | "checkOutFile"
    )
}

/// A whole path, or a refusal: the app names files where they are.
fn whole(path: &Path) -> Result<(), Failure> {
    if path.is_absolute() {
        Ok(())
    } else {
        Err(Failure::not_allowed("a file is named by its whole path"))
    }
}

/// Answers one of these requests.
pub(crate) async fn answer(client: &Client, request: Value) -> Result<Value, Failure> {
    let request: Request = serde_json::from_value(request)
        .map_err(|error| Failure::not_allowed(format!("not a request: {error}")))?;
    let account = |id: &str| client.account(id).map_err(Failure::from);
    match request {
        Request::CreateFolder {
            account: id,
            parent,
            name,
        } => Ok(json!(account(&id)?.create_folder(&parent, &name).await?)),
        Request::CreateDocument {
            account: id,
            parent,
            title,
        } => Ok(json!(account(&id)?.create_document(&parent, &title).await?)),
        Request::MyFiles { account: id } => Ok(json!(account(&id)?.my_files().await?)),
        Request::Templates { account: id, space } => {
            Ok(json!(account(&id)?.templates(&space).await?))
        }
        Request::CreateFromTemplate {
            account: id,
            parent,
            title,
            template,
            locale,
        } => Ok(json!(
            account(&id)?
                .create_from_template(&parent, &title, &template, &locale)
                .await?
        )),
        Request::ImportDocument {
            account: id,
            parent,
            title,
            format,
            path,
        } => {
            whole(&path)?;
            let bytes = tokio::fs::read(&path)
                .await
                .map_err(|error| Failure::not_allowed(format!("the file was not read: {error}")))?;
            Ok(json!(
                account(&id)?
                    .import_document(&parent, &title, format, bytes)
                    .await?
            ))
        }
        Request::ExportDocument {
            account: id,
            document,
            format,
            dest,
        } => {
            whole(&dest)?;
            let bytes = account(&id)?.export_document(&document, format).await?;
            tokio::fs::write(&dest, bytes).await.map_err(|error| {
                Failure::not_allowed(format!("the file was not written: {error}"))
            })?;
            Ok(Value::Null)
        }
        other => change(client, other).await,
    }
}

/// Answers a request that changes what is there, or asks the server about it.
async fn change(client: &Client, request: Request) -> Result<Value, Failure> {
    let account = |id: &str| client.account(id).map_err(Failure::from);
    match request {
        Request::DocsOpened {
            account: id,
            object,
        } => account(&id)?.docs_opened(&object).await?,
        Request::StarItem {
            account: id,
            item,
            starred,
        } => account(&id)?.star_item(&item, starred).await?,
        Request::MoveObject {
            account: id,
            object,
            parent,
        } => account(&id)?.move_object(&object, &parent).await?,
        Request::RenameObject {
            account: id,
            object,
            name,
            document,
        } => {
            let mut patch = Map::new();
            patch.insert(
                if document { "title" } else { "name" }.to_owned(),
                json!(name),
            );
            account(&id)?.update(&object, patch).await?;
        }
        Request::TrashObject {
            account: id,
            object,
        } => account(&id)?.trash(&object).await?,
        Request::RestoreObject {
            account: id,
            object,
        } => account(&id)?.restore(&object).await?,
        Request::Grant {
            account: id,
            object,
            principal,
            role,
        } => account(&id)?.grant(&object, &principal, &role).await?,
        Request::Revoke {
            account: id,
            object,
            grant,
        } => account(&id)?.revoke(&object, &grant).await?,
        Request::SetInherits {
            account: id,
            object,
            inherits,
        } => account(&id)?.set_inherits(&object, inherits).await?,
        Request::WhoHasAccess {
            account: id,
            object,
        } => return Ok(json!(account(&id)?.who_has_access(&object).await?)),
        other => return files(client, other).await,
    }
    Ok(Value::Null)
}

/// Answers a request about a file's uploads, versions and check-out.
async fn files(client: &Client, request: Request) -> Result<Value, Failure> {
    let account = |id: &str| client.account(id).map_err(Failure::from);
    match request {
        Request::UploadFile {
            account: id,
            parent,
            path,
            media_type,
        } => {
            return Ok(json!(
                account(&id)?
                    .upload_file(&parent, &path, media_type.as_deref())
                    .await?
            ));
        }
        Request::UploadNamed {
            account: id,
            parent,
            path,
            media_type,
        } => {
            return Ok(json!(
                account(&id)?
                    .upload_named(&parent, &path, media_type.as_deref())
                    .await?
            ));
        }
        Request::OpenTextFile { account: id, file } => {
            return Ok(json!(account(&id)?.open_text_file(&file).await?));
        }
        Request::SaveTextFile {
            account: id,
            file,
            content,
        } => {
            return Ok(json!(account(&id)?.save_text_file(&file, content).await?));
        }
        Request::UploadVersion {
            account: id,
            file,
            path,
            media_type,
        } => {
            return Ok(json!(
                account(&id)?
                    .upload_version(&file, &path, media_type.as_deref())
                    .await?
            ));
        }
        Request::CancelUpload {
            account: id,
            upload,
        } => account(&id)?.cancel_upload(&upload).await?,
        Request::RetryUpload {
            account: id,
            upload,
        } => account(&id)?.retry_upload(&upload).await?,
        Request::FileVersions { account: id, file } => {
            return Ok(json!(account(&id)?.file_versions(&file).await?));
        }
        Request::RestoreFileVersion {
            account: id,
            file,
            version,
        } => account(&id)?.restore_file_version(&file, version).await?,
        Request::CheckOutFile {
            account: id,
            file,
            out,
        } => {
            let account = account(&id)?;
            if out {
                account.check_out_file(&file).await?;
            } else {
                account.check_in_file(&file).await?;
            }
        }
        _ => return Err(Failure::not_allowed("not a request about a file")),
    }
    Ok(Value::Null)
}
