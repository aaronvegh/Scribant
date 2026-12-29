//! What is a window of its own on the Mac, a mail being written or Settings, is a sheet of the
//! system's on iOS (decision 0129). The windows are made as on the Mac, and the shell's Swift
//! side shows each one's web view in a sheet while it shows a page.
//!
//! Tauri on iOS never lets go of a window's web view, nor forgets its label: tao reports a window
//! destroyed only as the app ends, and only the Mac can close a web view by itself. So on iOS a
//! window is never closed. Each kind has one, which goes to the page it is opened on, and which
//! closing sends to a blank page: the page's memory is freed, and the sheet goes.

#[cfg(mobile)]
use tauri::Manager as _;
use tauri::{Runtime, WebviewWindow};

/// Where a closed window's web view waits, on iOS, until it is opened again.
#[cfg(mobile)]
const CLOSED: &str = "about:blank";

/// Shows `page`, an address of the app's such as `settings.html#updates`, in `window`: on iOS,
/// in the window kept for it, which the shell then shows as a sheet again.
#[cfg(mobile)]
pub(crate) fn reopen<R: Runtime>(window: &WebviewWindow<R>, page: &str) -> tauri::Result<()> {
    // A closed window is at a blank page, so the app's address is the main window's.
    let main = window
        .app_handle()
        .get_webview_window("main")
        .ok_or(tauri::Error::WindowNotFound)?;
    let address = main.url()?.join(page).map_err(tauri::Error::InvalidUrl)?;
    window.navigate(address)
}

/// Closes `window` for good, without asking. On iOS its page goes, and its sheet with it, but the
/// window stays to be opened again.
pub(crate) fn close<R: Runtime>(window: &WebviewWindow<R>) -> tauri::Result<()> {
    #[cfg(mobile)]
    {
        let blank = tauri::Url::parse(CLOSED).map_err(tauri::Error::InvalidUrl)?;
        window.navigate(blank)
    }
    #[cfg(desktop)]
    window.destroy()
}

/// A window asked to close that closes as it is asked, such as Settings: on iOS it is closed as
/// `close` does, since Tauri's own closing would leave its page, and its sheet, in place.
#[cfg(mobile)]
pub(crate) fn close_asked<R: Runtime>(window: &tauri::Window<R>) {
    let Some(webview) = window.app_handle().get_webview_window(window.label()) else {
        return;
    };
    if let Err(error) = close(&webview) {
        tracing::warn!(%error, "closing a sheet's window");
    }
}
