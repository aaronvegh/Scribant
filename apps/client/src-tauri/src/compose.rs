//! Mail's compose windows (spec 8.3, decision 0075): each draft written in a window of its own,
//! as in a Mac mail app, rather than a sheet over Mail.
//!
//! A compose window shows one draft, named in its address, which the main window saves before
//! opening it; the draft is how the two windows hand mail over, and what keeps it if the app
//! stops. Closing the window, by its button or ⌘W, does not close it at once: the window is told,
//! and its page decides whether to ask Save Draft, Delete or Cancel, then closes itself.

use serde::Serialize;
use tauri::{
    AppHandle, Emitter as _, Manager as _, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use tauri_plugin_dialog::{
    DialogExt as _, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
};
use ts_rs::TS;

use crate::menu::Refused;

/// The start of every compose window's label; the rest is its draft's id.
pub(crate) const PREFIX: &str = "compose-";

/// The event that tells a compose window someone asked to close it.
pub(crate) const CLOSE_EVENT: &str = "composeClose";

/// The longest title or button label accepted.
const MAX_TEXT: usize = 200;

/// On iOS, the one compose window, which goes to each draft in turn (`sheet`, decision 0129).
const SHEET: &str = "compose-sheet";

/// Whether `label` is a compose window's: named by its draft, or on iOS the one for every draft.
pub(crate) fn is_compose(label: &str) -> bool {
    label == SHEET || label.strip_prefix(PREFIX).is_some_and(is_id)
}

/// An object id as the client writes it: hex digits and hyphens, so safe in a label and in the
/// page's address.
pub(crate) fn is_id(text: &str) -> bool {
    text.len() == 36 && text.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

pub(crate) fn check_text(what: &str, text: &str) -> Result<(), Refused> {
    if text.trim().is_empty() || text.len() > MAX_TEXT || text.chars().any(char::is_control) {
        return Err(Refused(format!(
            "{what} {text:?} is empty, too long or not plain text"
        )));
    }
    Ok(())
}

/// Opens the compose window for `draft` in `account`, titled `title`, or brings it forward if it
/// is open. `fresh` says the draft was made for this window, so closing it unchanged drops it.
pub(crate) fn open<R: Runtime>(
    app: &AppHandle<R>,
    account: &str,
    draft: &str,
    fresh: bool,
    title: &str,
) -> Result<(), Refused> {
    check_text("the title", title)?;
    if !is_id(account) || !is_id(draft) {
        return Err(Refused("an account or draft id is not valid".into()));
    }
    let failed = |e: tauri::Error| Refused(format!("the window could not be opened: {e}"));
    let fresh = if fresh { "&fresh" } else { "" };
    let page = format!("compose.html#account={account}&draft={draft}{fresh}");
    #[cfg(desktop)]
    let label = format!("{PREFIX}{draft}");
    #[cfg(desktop)]
    if let Some(window) = app.get_webview_window(&label) {
        window.unminimize().map_err(failed)?;
        return window.set_focus().map_err(failed);
    }
    // On iOS the sheet covers the app while a mail is written, so the window is closed whenever
    // another draft is opened: it goes to that one.
    #[cfg(mobile)]
    let label = SHEET;
    #[cfg(mobile)]
    if let Some(window) = app.get_webview_window(label) {
        return crate::sheet::reopen(&window, &page).map_err(failed);
    }
    let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
        .title(title)
        .inner_size(720.0, 640.0)
        .min_inner_size(480.0, 360.0);
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(16.0, 22.0));
    builder.build().map_err(failed)?;
    Ok(())
}

/// What the person chose when asked about a draft they were closing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) enum KeepChoice {
    Save,
    Delete,
    Cancel,
}

/// The words of the question, in the person's language (decision 0045).
#[derive(Debug, Clone, serde::Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct KeepQuestion {
    pub title: String,
    pub message: String,
    pub save: String,
    pub delete: String,
    pub cancel: String,
}

/// Asks, in a native alert on `window`, whether to save the draft it shows, delete it, or keep
/// writing.
pub(crate) async fn ask_to_keep<R: Runtime>(
    window: &WebviewWindow<R>,
    question: KeepQuestion,
) -> Result<KeepChoice, Refused> {
    if !is_compose(window.label()) {
        return Err(Refused("only a compose window asks this".into()));
    }
    for (what, text) in [
        ("the title", &question.title),
        ("the message", &question.message),
        ("a button", &question.save),
        ("a button", &question.delete),
        ("a button", &question.cancel),
    ] {
        check_text(what, text)?;
    }
    let (send, receive) = tokio::sync::oneshot::channel();
    let KeepQuestion {
        title,
        message,
        save,
        delete,
        cancel,
    } = question;
    let (saved, deleted) = (save.clone(), delete.clone());
    let dialog = window
        .dialog()
        .message(message)
        .title(title)
        .kind(MessageDialogKind::Warning);
    // A sheet on its window, on the Mac; iOS shows an alert over the app.
    #[cfg(desktop)]
    let dialog = dialog.parent(window);
    dialog
        .buttons(MessageDialogButtons::YesNoCancelCustom(
            save, delete, cancel,
        ))
        .show_with_result(move |result| {
            let choice = match result {
                MessageDialogResult::Yes => KeepChoice::Save,
                MessageDialogResult::No => KeepChoice::Delete,
                MessageDialogResult::Custom(label) if label == saved => KeepChoice::Save,
                MessageDialogResult::Custom(label) if label == deleted => KeepChoice::Delete,
                _ => KeepChoice::Cancel,
            };
            // The window may have gone; then nobody is waiting.
            let _unheard = send.send(choice);
        });
    Ok(receive.await.unwrap_or(KeepChoice::Cancel))
}

/// Tells a compose window that someone asked to close it, in place of closing it.
pub(crate) fn close_requested<R: Runtime>(window: &tauri::Window<R>) {
    if let Err(error) = window.emit_to(window.label(), CLOSE_EVENT, ()) {
        tracing::warn!(%error, "telling a compose window it was asked to close");
    }
}

/// Closes a compose window for good, once its page has decided.
pub(crate) fn finish<R: Runtime>(window: &WebviewWindow<R>) -> Result<(), Refused> {
    if !is_compose(window.label()) {
        return Err(Refused("only a compose window closes this way".into()));
    }
    crate::sheet::close(window).map_err(|e| Refused(format!("the window could not be closed: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_compose_window_is_named_by_its_draft() {
        assert!(is_compose("compose-0196a1e0-2000-7000-8000-000000000003"));
        assert!(is_compose(SHEET));
        for not in [
            "main",
            "settings",
            "compose-",
            "compose-../settings",
            "compose-0196a1e0-2000-7000-8000-00000000000g",
            "compose-0196a1e0-2000-7000-8000-0000000000033",
            "compose-sheets",
        ] {
            assert!(!is_compose(not), "{not}");
        }
    }

    #[test]
    fn the_question_is_plain_text() {
        assert!(check_text("the title", "Save this draft?").is_ok());
        for bad in ["", " ", "a\nb", &"x".repeat(MAX_TEXT + 1)] {
            assert!(check_text("the title", bad).is_err(), "{bad:?}");
        }
    }
}
