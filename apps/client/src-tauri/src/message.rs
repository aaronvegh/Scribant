//! Mail's message windows (spec 8.3): a conversation opened in a window of its own, as a
//! double-click opens one in a Mac mail app.
//!
//! A message window shows one conversation, named in its address with the account and the
//! mailbox it was read in. It is one per conversation: opening one that is open brings it
//! forward. The main window keeps the menu bar (decision 0047), so a message window tells it
//! what the menu shows of the conversation, and hands it what only it can do: starting a Chat
//! conversation, and opening a link.

use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Emitter as _, Manager as _, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use ts_rs::TS;

use crate::compose::{check_text, is_id};
use crate::menu::{MAIN_WINDOW, Refused};

/// The start of every message window's label; the rest is its conversation's id.
pub(crate) const PREFIX: &str = "message-";

/// The event that tells the main window what a message window asks of it.
pub(crate) const FROM_EVENT: &str = "mailWindow";

/// The event that tells the main window which window is now in front.
pub(crate) const FOCUS_EVENT: &str = "windowFocused";

/// The most people a conversation in Chat is started with from a message window.
const MAX_PEOPLE: usize = 200;

/// Whether `label` is a message window's.
pub(crate) fn is_message(label: &str) -> bool {
    label.strip_prefix(PREFIX).is_some_and(is_id)
}

/// Opens the message window for `conversation` in `account`, read in `mailbox`, titled `title`;
/// or brings it forward if it is open.
pub(crate) fn open<R: Runtime>(
    app: &AppHandle<R>,
    account: &str,
    conversation: &str,
    mailbox: Option<&str>,
    title: &str,
) -> Result<(), Refused> {
    check_text("the title", title)?;
    if !is_id(account) || !is_id(conversation) || mailbox.is_some_and(|m| !is_id(m)) {
        return Err(Refused(
            "an account, conversation or mailbox id is not valid".into(),
        ));
    }
    // On iOS a window of Tauri's lies over the whole app with no way to close it: there a
    // conversation is a screen of the app's own navigation stack (decision 0127).
    if cfg!(mobile) {
        return Err(Refused(
            "a conversation has no window of its own on this device".into(),
        ));
    }
    let failed = |e: tauri::Error| Refused(format!("the window could not be opened: {e}"));
    let label = format!("{PREFIX}{conversation}");
    if let Some(window) = app.get_webview_window(&label) {
        #[cfg(desktop)]
        window.unminimize().map_err(failed)?;
        return window.set_focus().map_err(failed);
    }
    let mailbox = mailbox.map(|m| format!("&mailbox={m}")).unwrap_or_default();
    let builder = WebviewWindowBuilder::new(
        app,
        &label,
        WebviewUrl::App(
            format!("message.html#account={account}&conversation={conversation}{mailbox}").into(),
        ),
    )
    .title(title)
    .inner_size(760.0, 720.0)
    .min_inner_size(480.0, 360.0);
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(16.0, 22.0));
    builder.build().map_err(failed)?;
    Ok(())
}

/// What the menu bar shows of a message window's conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReadingView {
    pub starred: bool,
    /// Whether it is read in a mailbox, and so can be filed.
    pub archivable: bool,
}

/// What a message window asks of the main window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub(crate) enum FromWindow {
    /// What the menu bar shows of its conversation; none once it has closed it.
    Reading { state: Option<ReadingView> },
    /// Starts a Chat conversation with `people`, its composer holding `body`.
    Discuss {
        account: String,
        people: Vec<String>,
        #[ts(type = "JsonValue")]
        body: serde_json::Value,
    },
    /// Opens `object`, from a link, in the app that shows it.
    Open { account: String, object: String },
}

/// A message window's request, as the `mailWindow` event carries it to the main window.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WindowMessage {
    /// The message window's label.
    pub window: String,
    pub message: FromWindow,
}

/// Checks what message window `window` asks and hands it to the main window, which comes
/// forward for anything but the menu's state.
pub(crate) fn tell_main<R: Runtime>(
    window: &WebviewWindow<R>,
    message: FromWindow,
) -> Result<(), Refused> {
    if !is_message(window.label()) {
        return Err(Refused("only a message window asks this".into()));
    }
    let forward = match &message {
        FromWindow::Reading { .. } => false,
        FromWindow::Discuss {
            account, people, ..
        } => {
            if !is_id(account) || people.len() > MAX_PEOPLE || !people.iter().all(|p| is_id(p)) {
                return Err(Refused("an account or person id is not valid".into()));
            }
            true
        }
        FromWindow::Open { account, object } => {
            if !is_id(account) || !is_id(object) {
                return Err(Refused("an account or object id is not valid".into()));
            }
            true
        }
    };
    let failed = |e: tauri::Error| Refused(format!("the main window could not be told: {e}"));
    let app = window.app_handle();
    if forward && let Some(main) = app.get_webview_window(MAIN_WINDOW) {
        #[cfg(desktop)]
        main.unminimize().map_err(failed)?;
        main.set_focus().map_err(failed)?;
    }
    app.emit_to(
        MAIN_WINDOW,
        FROM_EVENT,
        WindowMessage {
            window: window.label().to_owned(),
            message,
        },
    )
    .map_err(failed)
}

/// Tells the main window that `label`'s window is now in front, so that the menu bar acts on a
/// message window's conversation while it is.
pub(crate) fn focused<R: Runtime>(window: &tauri::Window<R>) {
    if let Err(error) = window.emit_to(MAIN_WINDOW, FOCUS_EVENT, window.label()) {
        tracing::warn!(%error, "telling the main window which window is in front");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_window_is_named_by_its_conversation() {
        assert!(is_message("message-0196a1e0-2000-7000-8000-000000000003"));
        for not in [
            "main",
            "compose-0196a1e0-2000-7000-8000-000000000003",
            "message-",
            "message-../settings",
            "message-0196a1e0-2000-7000-8000-00000000000g",
        ] {
            assert!(!is_message(not), "{not}");
        }
    }
}
