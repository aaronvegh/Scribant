//! Docs on the Mac (spec 8.4, decisions 0013, 0094 and 0112).
//!
//! - **Open in its app:** a file is written as a plain copy into the app's own folder, as an
//!   attachment is, and handed to its default app. Scribant then watches the copy; when the
//!   app saves it, the main window hears `fileSaved` and offers to upload it as a new version.
//!   Copies are forgotten, and their folder emptied, when Scribant quits.
//! - **The app a file opens in** is named by asking Launch Services through `osascript`, so
//!   the shell needs no `unsafe` code of its own. Each kind of file is asked about once.
//! - **Import and export** show the Open and Save panels, so the page never names a path.
//! - **An open document** sends its events on a channel: the whole document first, then each
//!   update made elsewhere, as raw bytes, and its access and end as JSON. The editor's own
//!   updates come back as raw bytes too (decision 0013).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use scribant_client_core::Client;
use scribant_client_core::documents::{DocumentAccess, DocumentEvent};
use scribant_client_core::exchange::Format;
use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, InvokeBody, InvokeResponseBody, Request};
use tauri::{AppHandle, Emitter as _, Manager as _, WebviewWindow};
use ts_rs::TS;

use crate::attach::{self, Failed};
use crate::commands::CommandError;
use crate::menu::MAIN_WINDOW;

/// The event that tells the main window a file opened in its app was saved there.
pub(crate) const SAVED_EVENT: &str = "fileSaved";

/// How often the copies opened in their apps are looked at.
const WATCH_EVERY: Duration = Duration::from_secs(2);

/// The largest Word file imported; Markdown has its own, smaller limit in the core.
const MAX_IMPORT: u64 = 128 * 1024 * 1024;

/// A copy of a file, opened in its app, was saved there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FileSaved {
    /// The account.
    pub(crate) account: String,
    /// The file.
    pub(crate) file: String,
    /// The copy's name.
    pub(crate) name: String,
}

/// A copy opened in its app.
struct Opened {
    account: String,
    file: String,
    path: PathBuf,
    /// Its modification time and size when last uploaded or opened.
    known: (SystemTime, u64),
    /// What it was at the last look, if it differed from `known`: a save is told once the
    /// copy has stopped changing.
    changing: Option<(SystemTime, u64)>,
    /// Saved in its app and not yet uploaded.
    saved: bool,
}

impl Opened {
    fn told(&self) -> FileSaved {
        FileSaved {
            account: self.account.clone(),
            file: self.file.clone(),
            name: self
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        }
    }
}

/// The copies opened in their apps, and the apps each kind of file opens in.
#[derive(Default)]
pub(crate) struct Copies {
    opened: Mutex<Vec<Opened>>,
    apps: Mutex<HashMap<String, Option<String>>>,
}

fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn refused(message: impl Into<String>) -> Failed {
    Failed::Refused(message.into())
}

/// Starts watching the copies opened in their apps.
pub(crate) fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut every = tokio::time::interval(WATCH_EVERY);
        loop {
            every.tick().await;
            let saved = look(&app.state::<Copies>());
            for told in saved {
                if let Err(error) = app.emit_to(MAIN_WINDOW, SAVED_EVENT, told) {
                    tracing::warn!(%error, "telling the window a file was saved");
                }
            }
        }
    });
}

/// Looks at each copy, and returns those just saved: changed, then unchanged for a look.
fn look(copies: &Copies) -> Vec<FileSaved> {
    let Ok(mut opened) = copies.opened.lock() else {
        return Vec::new();
    };
    let mut saved = Vec::new();
    for copy in opened.iter_mut() {
        let Some(now) = stamp(&copy.path) else {
            continue;
        };
        if now == copy.known {
            copy.changing = None;
        } else if copy.changing == Some(now) {
            copy.known = now;
            copy.changing = None;
            copy.saved = true;
            saved.push(copy.told());
        } else {
            copy.changing = Some(now);
        }
    }
    saved
}

/// Writes a plain copy of `file` into the app's own folder, opens it in its default app and
/// watches it. A file already open is opened again from the same copy, with its changes.
pub(crate) async fn open_in_app(
    client: &Client,
    copies: &Copies,
    account_id: &str,
    file: &str,
) -> Result<(), Failed> {
    let held = copies
        .opened
        .lock()
        .map_err(|_| refused("the opened files could not be read"))?
        .iter()
        .find(|c| c.account == account_id && c.file == file && c.path.exists())
        .map(|c| c.path.clone());
    if let Some(path) = held {
        return attach::open_with_default_app(&path);
    }
    let path = attach::write_copy(client, account_id, file).await?;
    let known = stamp(&path).ok_or_else(|| refused("the copy could not be written"))?;
    copies
        .opened
        .lock()
        .map_err(|_| refused("the opened files could not be read"))?
        .push(Opened {
            account: account_id.to_owned(),
            file: file.to_owned(),
            path: path.clone(),
            known,
            changing: None,
            saved: false,
        });
    attach::open_with_default_app(&path)
}

/// Uploads the saved copy of `file` as its new version. Returns the upload's id.
pub(crate) async fn upload_saved(
    client: &Client,
    copies: &Copies,
    account_id: &str,
    file: &str,
) -> Result<String, Failed> {
    let (path, known) = {
        let opened = copies
            .opened
            .lock()
            .map_err(|_| refused("the opened files could not be read"))?;
        let copy = opened
            .iter()
            .find(|c| c.account == account_id && c.file == file)
            .ok_or_else(|| refused("that file is not open in its app"))?;
        (copy.path.clone(), stamp(&copy.path))
    };
    let text = path
        .to_str()
        .ok_or_else(|| refused("the copy has a name Scribant cannot read"))?;
    let upload = client
        .account(account_id)
        .map_err(Failed::Client)?
        .upload_version(file, text, None)
        .await
        .map_err(Failed::Client)?;
    if let Ok(mut opened) = copies.opened.lock()
        && let Some(copy) = opened
            .iter_mut()
            .find(|c| c.account == account_id && c.file == file)
    {
        if let Some(known) = known {
            copy.known = known;
        }
        copy.saved = false;
    }
    Ok(upload)
}

/// The copies saved in their apps and not yet uploaded.
pub(crate) fn saved(copies: &Copies, account_id: &str) -> Vec<FileSaved> {
    copies
        .opened
        .lock()
        .map(|opened| {
            opened
                .iter()
                .filter(|c| c.account == account_id && c.saved)
                .map(Opened::told)
                .collect()
        })
        .unwrap_or_default()
}

/// The extension of a file's name that Launch Services is asked about: letters and digits.
fn extension(name: &str) -> Option<String> {
    let (_, ext) = name.rsplit_once('.')?;
    (!ext.is_empty() && ext.len() <= 16 && ext.chars().all(|c| c.is_ascii_alphanumeric()))
        .then(|| ext.to_ascii_lowercase())
}

/// The name of the app a file named `name` opens in on this Mac, if any.
pub(crate) fn app_for(copies: &Copies, name: &str) -> Option<String> {
    let ext = extension(name)?;
    if let Some(known) = copies.apps.lock().ok()?.get(&ext) {
        return known.clone();
    }
    let found = ask_launch_services(&ext);
    if let Ok(mut apps) = copies.apps.lock() {
        apps.insert(ext, found.clone());
    }
    found
}

/// The script that asks Launch Services which app opens a file, by its path.
#[cfg(target_os = "macos")]
const WHICH_APP: &str = r#"function run(argv) {
  ObjC.import("AppKit");
  const app = $.NSWorkspace.sharedWorkspace.URLForApplicationToOpenURL($.NSURL.fileURLWithPath(argv[0]));
  if (!app || app.isNil()) return "";
  return ObjC.unwrap($.NSFileManager.defaultManager.displayNameAtPath(app.path));
}"#;

/// Asks Launch Services, through `osascript`, which app opens files with extension `ext`,
/// for an empty file of that kind in the app's own folder. The script is fixed and the path
/// is passed as an argument, never read by a shell.
#[cfg(target_os = "macos")]
fn ask_launch_services(ext: &str) -> Option<String> {
    let folder = std::env::temp_dir().join("Scribant Kinds");
    std::fs::create_dir_all(&folder).ok()?;
    let probe = folder.join(format!("file.{ext}"));
    std::fs::write(&probe, b"").ok()?;
    let output = std::process::Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e", WHICH_APP, "--"])
        .arg(&probe)
        .output()
        .ok()?;
    let _gone = std::fs::remove_file(&probe);
    let name = String::from_utf8(output.stdout).ok()?;
    let name = name.trim().trim_end_matches(".app");
    (output.status.success() && !name.is_empty()).then(|| name.to_owned())
}

#[cfg(not(target_os = "macos"))]
fn ask_launch_services(_ext: &str) -> Option<String> {
    None
}

/// The format of a file the person chose to import, by its extension.
fn import_format(path: &Path) -> Option<Format> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "md" | "markdown" => Some(Format::Markdown),
        "docx" => Some(Format::Docx),
        _ => None,
    }
}

/// Shows the Open panel for Markdown and Word files, and imports the one the person picks
/// into `parent`, titled by its name. The new document's id; none if they cancel.
pub(crate) async fn import_chosen(
    client: &Client,
    window: &WebviewWindow,
    account_id: &str,
    parent: &str,
    title: &str,
) -> Result<Option<String>, Failed> {
    let (send, receive) = tokio::sync::oneshot::channel();
    crate::attach::file_dialog(window)
        .set_title(title)
        .add_filter("Markdown or Word", &["md", "markdown", "docx"])
        .pick_file(move |picked| {
            let _unheard = send.send(picked);
        });
    let Some(path) = receive
        .await
        .ok()
        .flatten()
        .and_then(|p| p.into_path().ok())
    else {
        return Ok(None);
    };
    let format =
        import_format(&path).ok_or_else(|| refused("only Markdown and Word files are imported"))?;
    let size = std::fs::metadata(&path)
        .map_err(|e| refused(e.to_string()))?
        .len();
    if size > MAX_IMPORT {
        return Err(refused("that file is too large to import"));
    }
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|e| refused(e.to_string()))?;
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Imported".to_owned());
    let id = client
        .account(account_id)
        .map_err(Failed::Client)?
        .import_document(parent, &name, format, bytes)
        .await
        .map_err(Failed::Client)?;
    Ok(Some(id))
}

/// Shows the Save panel for a document exported as `format`, named `name` with the format's
/// extension, and writes it where the person chooses. Whether they saved it.
pub(crate) async fn export_chosen(
    client: &Client,
    window: &WebviewWindow,
    account_id: &str,
    document: &str,
    format: Format,
    name: &str,
) -> Result<bool, Failed> {
    let bytes = client
        .account(account_id)
        .map_err(Failed::Client)?
        .export_document(document, format)
        .await
        .map_err(Failed::Client)?;
    let ext = match format {
        Format::Markdown => "md",
        Format::Docx => "docx",
        Format::Pdf => "pdf",
    };
    let (send, receive) = tokio::sync::oneshot::channel();
    crate::attach::file_dialog(window)
        .set_file_name(format!("{}.{ext}", attach::safe_name(name)))
        .set_can_create_directories(true)
        .save_file(move |chosen| {
            let _unheard = send.send(chosen);
        });
    let Some(dest) = receive
        .await
        .ok()
        .flatten()
        .and_then(|p| p.into_path().ok())
    else {
        return Ok(false);
    };
    tokio::fs::write(&dest, bytes)
        .await
        .map_err(|e| refused(e.to_string()))?;
    Ok(true)
}

/// What an open document's channel carries besides updates, as JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum DocumentMessage {
    /// What the user may do with it, as the server said.
    Access {
        /// Edit, comment or only view.
        access: DocumentAccess,
    },
    /// The user can no longer see it.
    Ended,
}

/// A document opened in an editor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OpenedView {
    /// The editor's number, to edit and close it by.
    #[ts(type = "number")]
    pub(crate) viewer: u64,
    /// What the user may do, as the server last said; none until a session opens.
    pub(crate) access: Option<DocumentAccess>,
}

fn json_message(message: &DocumentMessage) -> InvokeResponseBody {
    InvokeResponseBody::Json(serde_json::to_string(message).unwrap_or_else(|_| "null".into()))
}

/// Opens a document for an editor in the page. Its whole state is the channel's first
/// message, as raw bytes; each update made elsewhere follows, as raw bytes; and its access
/// and end come as JSON (decision 0013).
#[tauri::command(rename_all = "camelCase")]
pub(crate) async fn open_document(
    client: tauri::State<'_, Client>,
    account: String,
    document: String,
    channel: Channel<InvokeResponseBody>,
) -> Result<OpenedView, CommandError> {
    let account = client.account(&account)?;
    let events = channel.clone();
    let sink = Arc::new(move |event: DocumentEvent| {
        let sent = match event {
            DocumentEvent::Updated(update) => events.send(InvokeResponseBody::Raw(update)),
            DocumentEvent::Access(access) => {
                events.send(json_message(&DocumentMessage::Access { access }))
            }
            DocumentEvent::Ended => events.send(json_message(&DocumentMessage::Ended)),
        };
        if let Err(error) = sent {
            tracing::warn!(%error, "sending a document's event to its editor");
        }
    });
    let opened = account.open_document(&document, sink).await?;
    channel
        .send(InvokeResponseBody::Raw(opened.state))
        .map_err(|e| CommandError::failed(&e.to_string()))?;
    let _recent = account.docs_opened(&document).await;
    Ok(OpenedView {
        viewer: opened.viewer,
        access: opened.access,
    })
}

/// A header of a raw request, as text.
fn header<'a>(request: &'a Request<'_>, name: &str) -> Result<&'a str, CommandError> {
    request
        .headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| CommandError::not_allowed(&format!("the request has no {name}")))
}

/// Takes an edit the editor made: its Yjs v1 update as the raw body, with the account, the
/// document and the editor's number as headers (decision 0013).
#[tauri::command]
pub(crate) async fn edit_document(
    client: tauri::State<'_, Client>,
    request: Request<'_>,
) -> Result<(), CommandError> {
    let InvokeBody::Raw(update) = request.body() else {
        return Err(CommandError::not_allowed("an edit is sent as raw bytes"));
    };
    let account = header(&request, "account")?;
    let document = header(&request, "document")?;
    let viewer: u64 = header(&request, "viewer")?
        .parse()
        .map_err(|_| CommandError::not_allowed("the editor's number is not a number"))?;
    client
        .account(account)?
        .edit_document(document, viewer, update.clone())
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;
    use uuid::Uuid;

    #[test]
    fn only_a_plain_extension_is_asked_about() {
        assert_eq!(extension("Plan.DOCX").as_deref(), Some("docx"));
        assert_eq!(extension("banner.af").as_deref(), Some("af"));
        assert_eq!(extension("README"), None);
        assert_eq!(extension("x.tar.gz").as_deref(), Some("gz"));
        assert_eq!(extension("odd.\"; rm"), None);
        assert_eq!(extension("trailing."), None);
    }

    #[test]
    fn a_save_is_told_once_the_copy_stops_changing() {
        let dir = std::env::temp_dir().join(format!("scribant-docs-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("banner.af");
        std::fs::write(&path, b"one").unwrap();
        let copies = Copies::default();
        copies.opened.lock().unwrap().push(Opened {
            account: "a".into(),
            file: "f".into(),
            path: path.clone(),
            known: stamp(&path).unwrap(),
            changing: None,
            saved: false,
        });
        assert!(look(&copies).is_empty(), "nothing changed");
        std::fs::write(&path, b"two, longer").unwrap();
        assert!(look(&copies).is_empty(), "still being written");
        let told = look(&copies);
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].name, "banner.af");
        assert_eq!(saved(&copies, "a").len(), 1);
        assert!(saved(&copies, "b").is_empty());
        assert!(look(&copies).is_empty(), "told once");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_markdown_and_word_files_are_imported() {
        assert_eq!(
            import_format(Path::new("/x/Notes.MD")),
            Some(Format::Markdown)
        );
        assert_eq!(
            import_format(Path::new("/x/a.markdown")),
            Some(Format::Markdown)
        );
        assert_eq!(import_format(Path::new("/x/Plan.docx")), Some(Format::Docx));
        assert_eq!(import_format(Path::new("/x/Plan.doc")), None);
        assert_eq!(import_format(Path::new("/x/plan")), None);
    }
}
