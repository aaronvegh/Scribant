//! `scribant://enrol` links opened from outside the app (spec 5.3, decision 0136): an
//! invitation's link tapped in Mail or Messages, or the camera's. The system gives the app the
//! link as it opens it, or as it comes to the front; the link is read strictly, kept until the
//! main window's page takes it, and the page is told. The page shows the org it names, to join
//! only once the person chooses to.

use std::sync::Mutex;

use scribant_client_core::devices::{EnrolmentLinkView, read_link};
use tauri::{AppHandle, Emitter as _, Manager as _};

use crate::menu::MAIN_WINDOW;

/// Raised in the main window when a link is opened; the page then takes it with `openedLink`.
pub(crate) const LINK_EVENT: &str = "enrolmentLink";

/// The link last opened, until the page takes it. A link opened as the app starts arrives
/// before the page is there to hear of it.
#[derive(Default)]
pub(crate) struct Opened(Mutex<Option<EnrolmentLinkView>>);

impl Opened {
    /// The link last opened, taken: the page asks once it is ready, and again when told.
    pub(crate) fn take(&self) -> Option<EnrolmentLinkView> {
        self.0.lock().ok().and_then(|mut held| held.take())
    }

    fn keep(&self, link: EnrolmentLinkView) {
        if let Ok(mut held) = self.0.lock() {
            *held = Some(link);
        }
    }
}

/// Links the system opened the app with. Anything but an enrolment link is left alone; the
/// link holds a code, so it is never logged.
pub(crate) fn opened(app: &AppHandle, urls: &[tauri::Url]) {
    for url in urls {
        // `scribant`, and `scribant` for links written before the product was renamed (decision 0161).
        if !matches!(url.scheme(), "scribant" | "coldline") {
            continue;
        }
        let Ok(link) = read_link(url.as_str()) else {
            tracing::warn!("a link to the app that is not an enrolment link was opened");
            continue;
        };
        tracing::info!(address = %link.address, "an enrolment link was opened");
        app.state::<Opened>().keep(link);
        if let Err(error) = app.emit_to(MAIN_WINDOW, LINK_EVENT, ()) {
            tracing::warn!(%error, "telling the page a link was opened");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_taken_once() {
        let opened = Opened::default();
        let link = read_link(&format!(
            "scribant://enrol?address=scribant.example.org&fingerprint={}&code=7K3QD-M0XWE-4RT9B-HZ2NV",
            "ab".repeat(32)
        ))
        .expect("a link");
        opened.keep(link.clone());
        assert_eq!(opened.take(), Some(link));
        assert_eq!(opened.take(), None);
    }
}
