//! Files the person attaches, and attachments they open or save (spec 5.11, decision 0076).
//!
//! The web view never names a path. A file is attached from one of two places only:
//!
//! - **the system's Open panel**, which Rust shows and reads, for Attach and ⇧⌘A;
//! - **a drop from Finder**, whose paths Tauri hands to Rust. Rust keeps them under a drop id,
//!   tells the window where the drop landed, and attaches them when the page asks for that
//!   drop, so the page decides which composer takes them without ever holding a path;
//! - **on iOS, the system's photo picker and camera**, which the shell shows. It writes each
//!   photo or video into a folder of its own in the app's temporary folder, named by a random
//!   id, and gives the page only the ids; Rust attaches each by its id and removes it
//!   (decision 0142).
//!
//! Pasted content arrives as bytes, from the page's paste event. Either way the client core
//! copies it, sealed, into the encrypted cache, and uploads it from there.
//!
//! Opening an attachment writes a plain copy into a folder of the app's own, inside its
//! sandbox, and hands it to the file's default app; the folder is emptied when Scribant starts
//! and quits. Save As writes a plain copy where the person chooses, in the Save panel.

#![cfg_attr(
    mobile,
    allow(
        dead_code,
        reason = "files are dragged in on the Mac alone, but the UI is one: the drop's commands and types stay, unused on iOS"
    )
)]

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::Engine as _;
use scribant_client_core::view::UploadView;
use scribant_client_core::{Client, ClientError};
use serde::Serialize;
use tauri::{DragDropEvent, Emitter as _, Manager as _, Runtime, WebviewWindow};
use tauri_plugin_dialog::DialogExt as _;
use ts_rs::TS;
use uuid::Uuid;

/// Why attaching, opening or saving failed: the client core's error, with its kind, or a
/// refusal of the app's own.
#[derive(Debug)]
pub(crate) enum Failed {
    /// The client core's.
    Client(ClientError),
    /// The app's.
    Refused(String),
}

/// The event that tells a window a drag of files is over it, has left, or was dropped.
pub(crate) const DROP_EVENT: &str = "filesDrop";

/// The most drops held for the page to take; an older one it never took is forgotten.
const HELD_DROPS: usize = 8;

/// The most a paste may hold, so a stray paste of something huge cannot fill the cache.
const MAX_PASTE: usize = 256 * 1024 * 1024;

/// The folder plain copies are opened from, inside the app's sandbox.
const OPEN_FOLDER: &str = "Scribant Open";

/// Where a drag of files is, in the window's own coordinates, as the page measures them.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FilesDrop {
    /// `over` while files are dragged over the window, `left` when they leave it, and
    /// `dropped` when they are let go.
    pub(crate) phase: DropPhase,
    /// For `dropped`, the id to attach them by.
    pub(crate) drop: Option<String>,
    /// How many files, when known.
    pub(crate) count: u32,
    /// Where, in CSS pixels from the window's top left.
    pub(crate) x: f64,
    /// Where, down.
    pub(crate) y: f64,
}

/// Where a drag of files is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) enum DropPhase {
    /// Over the window.
    Over,
    /// Gone from it, without dropping.
    Left,
    /// Let go on it.
    Dropped,
}

/// One drop the page has yet to take.
struct Held {
    id: String,
    window: String,
    paths: Vec<PathBuf>,
}

/// The drops held for the pages to take, newest last, and the windows files are dragged over.
#[derive(Default)]
pub(crate) struct Drops {
    held: Mutex<VecDeque<Held>>,
    /// Windows a drag of files is over now. A drag within the page, such as of a tab, carries
    /// no files, and the page is not told of it.
    dragging: Mutex<HashSet<String>>,
}

impl Drops {
    /// Notes whether a drag over `window` carries files; whether it does.
    fn entered(&self, window: &str, files: bool) -> bool {
        let mut dragging = self
            .dragging
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if files {
            dragging.insert(window.to_owned());
        } else {
            dragging.remove(window);
        }
        files
    }

    /// Whether the drag over `window` carries files.
    fn carries_files(&self, window: &str) -> bool {
        self.dragging
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(window)
    }

    /// The drag over `window` ended; whether it carried files.
    fn ended(&self, window: &str) -> bool {
        self.dragging
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(window)
    }

    fn hold(&self, window: &str, paths: Vec<PathBuf>) -> String {
        let id = Uuid::now_v7().to_string();
        let mut held = self
            .held
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if held.len() == HELD_DROPS {
            held.pop_front();
        }
        held.push_back(Held {
            id: id.clone(),
            window: window.to_owned(),
            paths,
        });
        id
    }

    /// The paths of drop `id` on `window`, which only that window may take, once.
    fn take(&self, window: &str, id: &str) -> Option<Vec<PathBuf>> {
        let mut held = self
            .held
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let at = held.iter().position(|h| h.id == id && h.window == window)?;
        held.remove(at).map(|h| h.paths)
    }
}

/// What a drag's position is divided by to give CSS pixels.
///
/// Tauri calls the position physical pixels, but on macOS it is not: wry 0.57 takes it from
/// `NSDraggingInfo.draggingLocation`, which is in points, as CSS pixels are. Dividing it by a
/// Retina display's scale of 2 halved it, so files dropped on a thread, at the right of the
/// window, went to the conversation in the middle of it. Check this when wry is updated.
#[cfg(target_os = "macos")]
fn position_scale<R: Runtime>(_window: &tauri::Window<R>) -> f64 {
    1.0
}

/// What a drag's position is divided by to give CSS pixels: the window's scale, where the
/// position is in physical pixels.
#[cfg(not(target_os = "macos"))]
fn position_scale<R: Runtime>(window: &tauri::Window<R>) -> f64 {
    window.scale_factor().unwrap_or(1.0)
}

/// Tells a window about files dragged over it or dropped on it, holding a drop's paths.
pub(crate) fn dragged<R: Runtime>(window: &tauri::Window<R>, event: &DragDropEvent) {
    let scale = position_scale(window);
    let at = |p: &tauri::PhysicalPosition<f64>| (p.x / scale, p.y / scale);
    let count = |paths: &[PathBuf]| u32::try_from(paths.len()).unwrap_or(u32::MAX);
    let drops = window.state::<Drops>();
    let label = window.label();
    let told = match event {
        DragDropEvent::Enter { paths, position } => {
            if !drops.entered(label, !paths.is_empty()) {
                return;
            }
            let (x, y) = at(position);
            FilesDrop {
                phase: DropPhase::Over,
                drop: None,
                count: count(paths),
                x,
                y,
            }
        }
        DragDropEvent::Over { position } => {
            if !drops.carries_files(label) {
                return;
            }
            let (x, y) = at(position);
            FilesDrop {
                phase: DropPhase::Over,
                drop: None,
                count: 0,
                x,
                y,
            }
        }
        DragDropEvent::Drop { paths, position } => {
            if !drops.ended(label) && paths.is_empty() {
                return;
            }
            let (x, y) = at(position);
            let files: Vec<PathBuf> = paths.iter().filter(|p| p.is_file()).cloned().collect();
            let drop = (!files.is_empty()).then(|| drops.hold(label, files.clone()));
            FilesDrop {
                phase: DropPhase::Dropped,
                drop,
                count: count(&files),
                x,
                y,
            }
        }
        DragDropEvent::Leave if drops.ended(label) => FilesDrop {
            phase: DropPhase::Left,
            drop: None,
            count: 0,
            x: 0.0,
            y: 0.0,
        },
        _ => return,
    };
    if let Err(error) = window.emit_to(label, DROP_EVENT, told) {
        tracing::warn!(%error, "telling a window about a drop");
    }
}

async fn attach_paths(
    client: &Client,
    account: &str,
    paths: Vec<PathBuf>,
) -> Result<Vec<UploadView>, Failed> {
    let account = client.account(account).map_err(Failed::Client)?;
    let mut attached = Vec::with_capacity(paths.len());
    for path in paths {
        let text = path.to_str().ok_or_else(|| {
            Failed::Refused(format!(
                "{} is not a name Scribant can read",
                path.display()
            ))
        })?;
        attached.push(
            account
                .attach_file(text, None)
                .await
                .map_err(Failed::Client)?,
        );
    }
    Ok(attached)
}

/// Shows the Open panel on `window`, and attaches each file the person picks. None if they
/// cancel.
pub(crate) async fn choose(
    client: &Client,
    window: &WebviewWindow,
    account: &str,
    title: &str,
) -> Result<Vec<UploadView>, Failed> {
    let (send, receive) = tokio::sync::oneshot::channel();
    file_dialog(window)
        .set_title(title)
        .pick_files(move |picked| {
            let _unheard = send.send(picked);
        });
    let picked = receive.await.ok().flatten().unwrap_or_default();
    let paths = picked
        .iter()
        .filter_map(|p| p.as_path().map(Path::to_path_buf))
        .collect();
    attach_paths(client, account, paths).await
}

/// Attaches the files of drop `drop` on `window`.
pub(crate) async fn take_drop(
    client: &Client,
    window: &WebviewWindow,
    account: &str,
    drop: &str,
) -> Result<Vec<UploadView>, Failed> {
    let paths = window
        .state::<Drops>()
        .take(window.label(), drop)
        .ok_or_else(|| Failed::Refused("those files are no longer held; drop them again".into()))?;
    attach_paths(client, account, paths).await
}

/// Uploads each of `paths` into the container `parent`, as Docs does. A folder is refused:
/// only files are uploaded. The uploads' ids.
///
/// On the Mac the upload reads the person's own file as it is sent. On iOS what Files gives is
/// a copy in a temporary folder the system may empty, so each is copied, sealed, into the cache
/// first (decision 0150).
async fn upload_paths(
    client: &Client,
    account: &str,
    parent: &str,
    paths: Vec<PathBuf>,
) -> Result<Vec<String>, Failed> {
    if let Some(folder) = paths.iter().find(|p| p.is_dir()) {
        return Err(Failed::Refused(format!(
            "{} is a folder; upload the files in it",
            folder.display()
        )));
    }
    let account = client.account(account).map_err(Failed::Client)?;
    let mut uploads = Vec::with_capacity(paths.len());
    for path in paths {
        let text = path.to_str().ok_or_else(|| {
            Failed::Refused(format!(
                "{} is not a name Scribant can read",
                path.display()
            ))
        })?;
        let upload = if cfg!(target_os = "ios") {
            account.upload_copy(parent, text, None).await
        } else {
            account.upload_file(parent, text, None).await
        };
        uploads.push(upload.map_err(Failed::Client)?);
    }
    Ok(uploads)
}

/// Shows the Open panel on `window`, and uploads each file the person picks into `parent`.
/// None if they cancel.
pub(crate) async fn upload_chosen(
    client: &Client,
    window: &WebviewWindow,
    account: &str,
    parent: &str,
    title: &str,
) -> Result<Vec<String>, Failed> {
    let (send, receive) = tokio::sync::oneshot::channel();
    file_dialog(window)
        .set_title(title)
        .pick_files(move |picked| {
            let _unheard = send.send(picked);
        });
    let picked = receive.await.ok().flatten().unwrap_or_default();
    let paths = picked
        .iter()
        .filter_map(|p| p.as_path().map(Path::to_path_buf))
        .collect();
    upload_paths(client, account, parent, paths).await
}

/// Uploads the files of drop `drop` on `window` into `parent`.
pub(crate) async fn upload_dropped(
    client: &Client,
    window: &WebviewWindow,
    account: &str,
    parent: &str,
    drop: &str,
) -> Result<Vec<String>, Failed> {
    let paths = window
        .state::<Drops>()
        .take(window.label(), drop)
        .ok_or_else(|| Failed::Refused("those files are no longer held; drop them again".into()))?;
    upload_paths(client, account, parent, paths).await
}

/// Attaches pasted content: `data` in base64, named `name`.
pub(crate) async fn paste(
    client: &Client,
    account: &str,
    name: &str,
    media_type: &str,
    data: &str,
) -> Result<UploadView, Failed> {
    if data.len() > MAX_PASTE.div_ceil(3) * 4 {
        return Err(Failed::Refused(
            "that is too much to paste; attach it instead".into(),
        ));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| Failed::Refused("the pasted content could not be read".into()))?;
    client
        .account(account)
        .map_err(Failed::Client)?
        .attach_data(name, media_type, bytes)
        .await
        .map_err(Failed::Client)
}

/// A name for a plain copy: the file's own, without anything that would make it a path.
pub(crate) fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c == '/' || c == ':' || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim_start_matches('.').trim();
    let cleaned: String = cleaned.chars().take(200).collect();
    if cleaned.is_empty() {
        "Attachment".to_owned()
    } else {
        cleaned
    }
}

fn open_folder() -> PathBuf {
    std::env::temp_dir().join(OPEN_FOLDER)
}

fn picked_folder() -> PathBuf {
    std::env::temp_dir().join(crate::shell::PICKED_FOLDER)
}

/// Attaches the photos and videos the shell's picker or camera wrote, by the ids it gave the
/// page, and removes each plain copy once it is sealed in the cache (decision 0142). An id is
/// only ever a folder's name: the page cannot name a path.
pub(crate) async fn take_picked(
    client: &Client,
    account: &str,
    ids: &[String],
) -> Result<Vec<UploadView>, Failed> {
    let mut paths = Vec::with_capacity(ids.len());
    for id in ids {
        paths.push(picked(id)?);
    }
    let attached = attach_paths(client, account, paths).await;
    for id in ids {
        if let Ok(id) = Uuid::parse_str(id) {
            remove_picked(&picked_folder().join(id.hyphenated().to_string()));
        }
    }
    attached
}

/// Uploads the photos and videos the shell's picker or camera wrote into the container `parent`,
/// by the ids it gave the page, as Docs' Upload does (decision 0150). Each is copied, sealed,
/// into the cache, and its plain copy removed.
pub(crate) async fn upload_picked(
    client: &Client,
    account: &str,
    parent: &str,
    ids: &[String],
) -> Result<Vec<String>, Failed> {
    let mut paths = Vec::with_capacity(ids.len());
    for id in ids {
        paths.push(picked(id)?);
    }
    let account = client.account(account).map_err(Failed::Client)?;
    let mut uploads = Vec::with_capacity(paths.len());
    let mut failure = None;
    for path in paths {
        let Some(text) = path.to_str() else {
            failure = Some(Failed::Refused(format!(
                "{} is not a name Scribant can read",
                path.display()
            )));
            break;
        };
        match account.upload_copy(parent, text, None).await {
            Ok(upload) => uploads.push(upload),
            Err(error) => {
                failure = Some(Failed::Client(error));
                break;
            }
        }
    }
    for id in ids {
        if let Ok(id) = Uuid::parse_str(id) {
            remove_picked(&picked_folder().join(id.hyphenated().to_string()));
        }
    }
    failure.map_or(Ok(uploads), Err)
}

/// The one file in the folder of picked id `id`.
fn picked(id: &str) -> Result<PathBuf, Failed> {
    let gone = || Failed::Refused("that photo is no longer held; choose it again".into());
    let id = Uuid::parse_str(id).map_err(|_| gone())?;
    let folder = picked_folder().join(id.hyphenated().to_string());
    let mut entries = std::fs::read_dir(&folder).map_err(|_| gone())?;
    let entry = entries.next().ok_or_else(gone)?.map_err(|_| gone())?;
    if entries.next().is_some() || !entry.file_type().map_err(|_| gone())?.is_file() {
        return Err(gone());
    }
    Ok(entry.path())
}

fn remove_picked(folder: &Path) {
    match std::fs::remove_dir_all(folder) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => tracing::warn!(%error, "removing a picked photo's plain copy"),
    }
}

/// Empties the folder the shell writes picked photos into, when Scribant starts: any there
/// were chosen and never attached.
pub(crate) fn clear_picked() {
    remove_picked(&picked_folder());
}

/// Empties the folder plain copies are opened from: when Scribant starts, and when it quits.
pub(crate) fn clear_opened() {
    match std::fs::remove_dir_all(open_folder()) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => tracing::warn!(%error, "emptying the folder of opened attachments"),
    }
}

/// Writes a plain copy of `file` into the app's own folder and opens it in its default app.
pub(crate) async fn open(client: &Client, account: &str, file: &str) -> Result<(), Failed> {
    let dest = write_copy(client, account, file).await?;
    open_with_default_app(&dest)
}

/// Writes a plain copy of `file`'s latest version into a folder of its own in the app's own
/// folder. Where it is.
pub(crate) async fn write_copy(
    client: &Client,
    account: &str,
    file: &str,
) -> Result<PathBuf, Failed> {
    write_copy_in(client, account, file, &open_folder(), Uuid::now_v7()).await
}

/// Writes a plain copy of `file`'s latest version for iOS's share sheet, to open in another app
/// or send, in a folder of [`SHARED_FOLDER`](crate::shell::SHARED_FOLDER) named by a random id,
/// which the page gives `share_file`; the shell removes it once the sheet is closed (decision
/// 0150). The id.
pub(crate) async fn share_copy(
    client: &Client,
    account: &str,
    file: &str,
) -> Result<String, Failed> {
    let id = Uuid::now_v7();
    write_copy_in(client, account, file, &shared_folder(), id).await?;
    Ok(id.hyphenated().to_string())
}

/// Empties the folder of copies for the share sheet, when Scribant starts: any there are from a
/// sheet the app was closed under.
pub(crate) fn clear_shared() {
    remove_picked(&shared_folder());
}

fn shared_folder() -> PathBuf {
    std::env::temp_dir().join(crate::shell::SHARED_FOLDER)
}

async fn write_copy_in(
    client: &Client,
    account: &str,
    file: &str,
    within: &Path,
    id: Uuid,
) -> Result<PathBuf, Failed> {
    let account = client.account(account).map_err(Failed::Client)?;
    let content = account
        .open_file(file, None, scribant_client_core::cache::Rendition::Content)
        .await
        .map_err(Failed::Client)?;
    let folder = within.join(id.hyphenated().to_string());
    std::fs::create_dir_all(&folder).map_err(|e| Failed::Refused(e.to_string()))?;
    let dest = folder.join(safe_name(&content.name));
    account
        .export_file(file, Some(content.version), &dest)
        .await
        .map_err(Failed::Client)?;
    Ok(dest)
}

/// Shows the Save panel on `window`, named for the file, and writes a plain copy where the
/// person chooses. Whether they saved it.
pub(crate) async fn save_as(
    client: &Client,
    window: &WebviewWindow,
    account: &str,
    file: &str,
) -> Result<bool, Failed> {
    let account = client.account(account).map_err(Failed::Client)?;
    let content = account
        .open_file(file, None, scribant_client_core::cache::Rendition::Content)
        .await
        .map_err(Failed::Client)?;
    let (send, receive) = tokio::sync::oneshot::channel();
    file_dialog(window)
        .set_file_name(safe_name(&content.name))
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
    account
        .export_file(file, Some(content.version), &dest)
        .await
        .map_err(Failed::Client)?;
    Ok(true)
}

/// Hands a plain copy to its default app, through macOS's `open`: one argument, a path in
/// the app's own folder, never read by a shell.
#[cfg(target_os = "macos")]
pub(crate) fn open_with_default_app(path: &Path) -> Result<(), Failed> {
    let status = std::process::Command::new("/usr/bin/open")
        .arg("--")
        .arg(path)
        .status()
        .map_err(|e| Failed::Refused(e.to_string()))?;
    if status.success() {
        Ok(())
    } else {
        Err(Failed::Refused("no app could open the file".into()))
    }
}

/// The iPhone and iPad have no default app to hand a file to: there a file is shown in Docs'
/// viewer, and reaches another app through the share sheet (decisions 0150, 0151), so the page
/// never asks this.
#[cfg(not(target_os = "macos"))]
pub(crate) fn open_with_default_app(_path: &Path) -> Result<(), Failed> {
    Err(Failed::Refused(
        "on iOS a file opens in the viewer, and in another app through the share sheet".into(),
    ))
}

/// A file dialog for `window`: on the Mac, a sheet on it. iOS presents its own picker, and gives
/// what was chosen as a `file:` address, which is why the answers are read with `into_path`.
pub(crate) fn file_dialog<R: Runtime>(
    window: &WebviewWindow<R>,
) -> tauri_plugin_dialog::FileDialogBuilder<R> {
    let dialog = window.dialog().file();
    #[cfg(desktop)]
    let dialog = dialog.set_parent(window);
    dialog
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    /// A picked photo is found by its id alone: anything else names no folder.
    #[test]
    fn a_picked_photo_is_found_by_its_id_alone() {
        let id = Uuid::now_v7().hyphenated().to_string();
        let folder = picked_folder().join(&id);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("IMG_0001.HEIC"), b"photo").unwrap();
        assert_eq!(picked(&id).unwrap(), folder.join("IMG_0001.HEIC"));
        assert!(picked(&id.to_uppercase()).is_ok());
        for not_an_id in [
            "../Scribant Open",
            "",
            "..",
            "/etc/passwd",
            &format!("{id}/.."),
        ] {
            assert!(picked(not_an_id).is_err(), "{not_an_id}");
        }
        // A folder holding two files, or none, holds no one photo.
        std::fs::write(folder.join("second"), b"").unwrap();
        assert!(picked(&id).is_err());
        remove_picked(&folder);
        assert!(picked(&id).is_err());
    }

    #[test]
    fn a_copy_is_named_for_its_file_but_never_as_a_path() {
        assert_eq!(safe_name("plan.pdf"), "plan.pdf");
        assert_eq!(safe_name("../../etc/passwd"), "-..-etc-passwd");
        assert_eq!(safe_name(".hidden"), "hidden");
        assert_eq!(safe_name("a:b\u{0}c"), "a-b-c");
        assert_eq!(safe_name("   "), "Attachment");
        assert_eq!(safe_name(&"x".repeat(300)).len(), 200);
    }

    #[test]
    fn a_drop_is_taken_once_and_only_by_its_window() {
        let drops = Drops::default();
        let id = drops.hold("main", vec![PathBuf::from("/tmp/a")]);
        assert!(drops.take("compose-1", &id).is_none());
        assert_eq!(
            drops.take("main", &id).unwrap(),
            vec![PathBuf::from("/tmp/a")]
        );
        assert!(drops.take("main", &id).is_none());
        // Only the newest are held.
        let first = drops.hold("main", Vec::new());
        for _ in 0..HELD_DROPS {
            drops.hold("main", Vec::new());
        }
        assert!(drops.take("main", &first).is_none());
    }
}
