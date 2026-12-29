//! The commands the React UI calls (spec 9.1). Each is a thin call into the client core.
//!
//! [`commands!`] takes each command once and makes three things from it: the Tauri command,
//! the handler that registers them all, and the description `@scribant/bridge` is generated
//! from (decision 0017). A command cannot be added without its typed function in the bridge.

use scribant_client_core::appearance::AppearanceView;
use scribant_client_core::contacts::ContactView;
use scribant_client_core::devices::{DeviceOfferView, DeviceView, EnrolmentLinkView, read_link};
use scribant_client_core::document_notes::{DocumentThread, DocumentVersion};
use scribant_client_core::exchange::{Format, TemplateView};
use scribant_client_core::issues::IssueChangeView;
use scribant_client_core::live::{LiveQuery, Watched};
use scribant_client_core::mail::{Composed, MailAway, MailRule, MailTagKind};
use scribant_client_core::previews::{LinkPreviewView, MAX_LINK};
use scribant_client_core::updates::{UpdateChannel, UpdateSettings};
use scribant_client_core::verbs::VerbsView;

use rustls_pki_types::CertificateDer;
use rustls_pki_types::pem::PemObject as _;
#[cfg(test)]
use scribant_client_core::view::Change;
use scribant_client_core::view::{
    AccessView, AccountView, DirectoryView, FileContentView, FileVersionView, GrantView,
    NotificationSettingsView, NotificationView, ObjectView, OrgPreview, OutboxEntryView,
    PresenceView, SavedSearchView, SearchPageView, SearchQueryView, SwitcherItemView, TextFileView,
    TextSaved, UploadView,
};
use scribant_client_core::{Client, ClientError, EnrolRequest};
use serde::{Deserialize, Serialize};
use tauri::Manager as _;
use ts_rs::TS;

use crate::attach;
use crate::compose::{self, KeepChoice, KeepQuestion};
use crate::docs;
use crate::links;
use crate::menu::{self, MenuBar, MenuEntry};
use crate::message::{self, FromWindow};
use crate::notify;
use crate::updates::{self, UpdatesView};

#[cfg(test)]
use crate::bridge::{Event, Signature, Ty};

/// The event that carries a [`Change`] to the UI.
pub(crate) const CHANGE_EVENT: &str = "change";

/// What kind of failure a command met, for the UI to choose what to say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ErrorKind {
    /// The server could not be reached.
    Unreachable,
    /// The server's certificate is not trusted.
    Untrusted,
    /// The server does not hold the org key the user confirmed, or the one pinned at enrolment.
    OrgKeyMismatch,
    /// The server refused: an enrolment code that is not valid, or a device it does not accept.
    Refused,
    /// The request is not valid, or not allowed now.
    NotAllowed,
    /// There is no such account on this device.
    NoAccount,
    /// Something on this device failed: its storage, its keys or the protocol.
    Failed,
}

/// Why a command failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CommandError {
    /// What kind of failure.
    pub kind: ErrorKind,
    /// What happened, in words, for the user and the log.
    pub message: String,
}

impl From<ClientError> for CommandError {
    fn from(error: ClientError) -> Self {
        let kind = match &error {
            ClientError::Network(_) => ErrorKind::Unreachable,
            ClientError::Tls(_) => ErrorKind::Untrusted,
            ClientError::OrgKeyMismatch => ErrorKind::OrgKeyMismatch,
            ClientError::Refused(_) => ErrorKind::Refused,
            ClientError::NotAllowed(_) => ErrorKind::NotAllowed,
            ClientError::NoAccount => ErrorKind::NoAccount,
            _ => ErrorKind::Failed,
        };
        tracing::debug!(?kind, %error, "a command failed");
        // A refusal's message is the server's reason alone: the UI's sentence already says the
        // server refused.
        let message = match error {
            ClientError::Refused(reason) => reason,
            other => other.to_string(),
        };
        Self { kind, message }
    }
}

type Result<T> = std::result::Result<T, CommandError>;

/// What attaching, opening or saving failed with, as the UI is told.
fn failed(error: attach::Failed) -> CommandError {
    match error {
        attach::Failed::Client(error) => error.into(),
        attach::Failed::Refused(message) => not_allowed(&message),
    }
}

/// A pasted file's media type, or the generic one when the page could not tell.
fn pasted_media_type(media_type: &str) -> String {
    let valid = media_type.split_once('/').is_some_and(|(a, b)| {
        let token = |t: &str| {
            !t.is_empty()
                && t.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "!#$&^_.+-".contains(c))
        };
        token(a) && token(b)
    });
    if valid {
        media_type.to_ascii_lowercase()
    } else {
        "application/octet-stream".to_owned()
    }
}

impl CommandError {
    /// The request is not valid, or not allowed now.
    pub(crate) fn not_allowed(message: &str) -> Self {
        not_allowed(message)
    }

    /// Something on this device failed.
    pub(crate) fn failed(message: &str) -> Self {
        Self {
            kind: ErrorKind::Failed,
            message: message.to_owned(),
        }
    }
}

fn not_allowed(message: &str) -> CommandError {
    CommandError {
        kind: ErrorKind::NotAllowed,
        message: message.to_owned(),
    }
}

/// Enrolling this device in an org with an invitation (spec 5.3).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EnrolInput {
    /// The org address, such as `scribant.example.gov`, with `:port` if not 443.
    pub address: String,
    /// The org key's fingerprint, as the user confirmed it.
    pub fingerprint: String,
    /// The enrolment code from the invitation.
    pub code: String,
    /// What to call this device.
    pub device_name: String,
    /// Certificate authorities to trust besides the system's, as PEM, for a self-hosted server
    /// with its own.
    pub certificates: Vec<String>,
}

/// A comment to post on a document: a new thread on the words marked with `id`, or, with
/// `thread`, a reply in it (decision 0114).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CommentInput {
    /// The document.
    pub document: String,
    /// The comment's new id; for a new thread, the id its words are marked with.
    pub id: String,
    /// What it says.
    pub text: String,
    /// The words marked, as they are, for a new thread.
    pub quote: Option<String>,
    /// The thread it replies in.
    pub thread: Option<String>,
    /// The people it mentions, by id, who are told.
    pub mentions: Vec<String>,
}

/// The certificates in `pem`, DER-encoded.
fn trust(pem: &[String]) -> Result<Vec<Vec<u8>>> {
    let mut roots = Vec::new();
    for text in pem {
        for cert in CertificateDer::pem_slice_iter(text.as_bytes()) {
            let cert = cert.map_err(|e| CommandError {
                kind: ErrorKind::NotAllowed,
                message: format!("that is not a PEM certificate: {e}"),
            })?;
            roots.push(cert.to_vec());
        }
    }
    Ok(roots)
}

/// `fn name(client, arg: Type, …) -> Returns { … }`, or `fn name(client; window, …)` for a
/// command that needs the window that called it, which Tauri passes and the bridge does not
/// show.
macro_rules! commands {
    ($(
        $(#[doc = $doc:literal])*
        fn $name:ident($client:ident $(; $window:ident)? $(, $arg:ident: $ty:ty)* $(,)?) -> $ret:ty $body:block
    )*) => {
        $(
            $(#[doc = $doc])*
            #[tauri::command(rename_all = "camelCase")]
            #[allow(
                clippy::used_underscore_binding,
                clippy::no_effect_underscore_binding,
                reason = "a command about windows names its unused client `_client`"
            )]
            pub(crate) async fn $name(
                $client: tauri::State<'_, Client>,
                $($window: tauri::WebviewWindow,)?
                $($arg: $ty),*
            ) -> Result<$ret> {
                let $client: &Client = &$client;
                $body
            }
        )*

        /// Registers every command with Tauri.
        pub(crate) fn handler(
        ) -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
            tauri::generate_handler![$($name,)* docs::open_document, docs::edit_document]
        }

        /// Every command, as the bridge describes it.
        #[cfg(test)]
        fn signatures() -> Vec<Signature> {
            vec![$(
                Signature {
                    name: stringify!($name),
                    docs: concat!($($doc, "\n"),*),
                    args: vec![$((stringify!($arg), Ty::of::<$ty>())),*],
                    returns: Ty::of::<$ret>(),
                }
            ),*]
        }
    };
}

commands! {
    /// Every account on this device.
    fn accounts(client) -> Vec<AccountView> {
        Ok(client.accounts().await?)
    }

    /// Looks up the org at `address` before enrolling (spec 5.2), so the user can check its
    /// name and key fingerprint against what their admin gave them.
    fn preview(client, address: String, certificates: Vec<String>) -> OrgPreview {
        Ok(client.preview(&address, trust(&certificates)?, None).await?)
    }

    /// Enrols this device with an invitation's code (spec 5.3) and starts the account.
    fn enrol(client, input: EnrolInput) -> AccountView {
        let extra_roots = trust(&input.certificates)?;
        Ok(client
            .enrol(EnrolRequest {
                address: input.address,
                fingerprint: input.fingerprint,
                code: input.code,
                device_name: input.device_name,
                extra_roots,
                connect_to: None,
            })
            .await?)
    }

    /// How the app looks on this device: theme, density and accent (spec 9.7). A change raises
    /// `appearance`.
    fn appearance(client) -> AppearanceView {
        Ok(client.appearance()?)
    }

    /// Saves how the app looks on this device.
    fn set_appearance(client, settings: AppearanceView) -> () {
        Ok(client.set_appearance(settings)?)
    }

    /// Makes `bar` the Mac menu bar (decision 0047). Only the main window sets it; choosing an
    /// item raises `menu`.
    fn set_menu(_client; window, bar: MenuBar) -> () {
        if window.label() != menu::MAIN_WINDOW {
            return Err(not_allowed("only the main window sets the menu bar"));
        }
        menu::set(window.app_handle(), &bar).map_err(|e| not_allowed(&e.0))
    }

    /// Shows `entries` as a native menu at the pointer, in place of the web view's own: standard
    /// items and separators only, which macOS acts on itself (Cut, Copy, Paste, Select All).
    fn context_menu(_client; window, entries: Vec<MenuEntry>) -> () {
        menu::pop_up(&window, &entries).map_err(|e| not_allowed(&e.0))
    }

    /// Opens Mail's compose window for draft `draft`, titled `title`, or brings it forward
    /// (decision 0075). `fresh` says the draft was just made for it.
    fn open_compose(_client; window, account: String, draft: String, fresh: bool, title: String) -> () {
        compose::open(window.app_handle(), &account, &draft, fresh, &title).map_err(|e| not_allowed(&e.0))
    }

    /// Opens Mail's message window for `conversation`, read in `mailbox`, titled `title`, or
    /// brings it forward: what a double-click on a conversation does.
    fn open_mail_window(
        _client;
        window,
        account: String,
        conversation: String,
        mailbox: Option<String>,
        title: String,
    ) -> () {
        message::open(window.app_handle(), &account, &conversation, mailbox.as_deref(), &title)
            .map_err(|e| not_allowed(&e.0))
    }

    /// Hands what a message window asks to the main window, which raises `mailWindow`.
    fn tell_main_window(_client; window, message: FromWindow) -> () {
        message::tell_main(&window, message).map_err(|e| not_allowed(&e.0))
    }

    /// Asks, in a native alert on the compose window that calls it, whether to save its draft,
    /// delete it or keep writing.
    fn ask_to_keep_draft(_client; window, question: KeepQuestion) -> KeepChoice {
        compose::ask_to_keep(&window, question).await.map_err(|e| not_allowed(&e.0))
    }

    /// Closes the compose window that calls it, once it has dealt with its draft.
    fn finish_compose(_client; window) -> () {
        compose::finish(&window).map_err(|e| not_allowed(&e.0))
    }

    /// Opens the Settings window on `section`, such as `updates`, titled `title`; or brings it
    /// forward and raises `settingsSection` in it.
    fn open_settings(_client; window, title: String, section: String) -> () {
        menu::open_settings(window.app_handle(), &title, &section).map_err(|e| not_allowed(&e.0))
    }

    /// Shows an OS notification (decision 0048), worded by the UI, for a notification the core
    /// raised in `notified`. Clicking it raises `notificationOpened`.
    fn notify(
        _client,
        account: String,
        notification: String,
        title: String,
        subtitle: String,
        body: String,
    ) -> () {
        notify::post(&account, &notification, &title, &subtitle, &body).map_err(|e| not_allowed(&e))
    }

    /// Sets the badge to the count of unread notifications, or clears it at zero. `unread` is
    /// each account's, by its device: on iOS the push extension counts them with the one it
    /// fetches (decision 0144).
    fn set_badge(_client, unread: Vec<crate::notify::Unread>) -> () {
        let count = unread.iter().fold(0_u32, |sum, u| sum.saturating_add(u.count));
        #[cfg(target_os = "ios")]
        notify::share_unread(
            &unread.iter().map(|u| (u.device.clone(), u.count)).collect::<Vec<_>>(),
        );
        notify::badge(count);
        Ok(())
    }

    /// Gives the account's server this phone's push token and the environment the app is
    /// signed for, or an empty token once the person has said no, so that nothing is pushed
    /// (decision 0144).
    fn register_push(client, account: String, token: String, environment: String) -> () {
        Ok(client.account(&account)?.register_push(&token, &environment).await?)
    }

    /// The updater (decision 0050): this build's version, the channel this device takes, and
    /// what the updater is doing. A change raises `updates`.
    fn updates(_client) -> UpdatesView {
        updates::view().ok_or_else(|| not_allowed("the updater has not started"))
    }

    /// Takes releases from `channel` from now on (spec 9.5), and checks it soon.
    fn set_update_channel(client; window, channel: UpdateChannel) -> () {
        if client.set_update_settings(UpdateSettings { channel })? {
            updates::channel_changed(window.app_handle(), channel);
        }
        Ok(())
    }

    /// Checks for a newer release now. What it finds raises `updates`.
    fn check_for_updates(_client; window) -> () {
        updates::check_now(window.app_handle()).map_err(|e| not_allowed(&e))
    }

    /// Installs the release that is ready, and restarts Scribant.
    fn install_update(_client; window) -> () {
        updates::install_now(window.app_handle()).map_err(|e| not_allowed(&e))
    }

    /// Whether the app was started to take timings for the performance budgets (decision 0089).
    fn measuring(_client) -> bool {
        Ok(crate::measure::on())
    }

    /// Logs a timing the page took, when timings are being taken (decision 0089).
    fn measured(_client, kind: String, millis: f64, detail: String) -> () {
        crate::measure::record(&kind, millis, &detail).map_err(|e| not_allowed(&e))
    }

    /// Says the first usable view has been painted: the cold start ends, once (decision 0089).
    fn measure_usable(_client) -> () {
        crate::measure::usable();
        Ok(())
    }

    /// What the page is running on, for the one choice it makes by it: whose shell to draw
    /// (decision 0126).
    fn platform(_client) -> crate::shell::Platform {
        Ok(crate::shell::Platform::current())
    }

    /// Closes the window that calls it: ⌘W in the main window with no app open, which quits.
    fn close_window(_client; window) -> () {
        window.close().map_err(|e| not_allowed(&e.to_string()))
    }

    /// Opens a web or mail link in the system's browser or mail app, as when a link in a
    /// message is chosen. Only `http`, `https` and `mailto` links are opened; a `coldline:`
    /// link opens in the app, and nothing else leaves it (decision 0060).
    fn open_link(_client, url: String) -> () {
        let lower = url.to_ascii_lowercase();
        let allowed = ["http://", "https://", "mailto:"].iter().any(|s| lower.starts_with(s));
        if !allowed || url.len() > MAX_LINK || url.chars().any(char::is_control) {
            return Err(not_allowed("only http, https and mailto links open outside the app"));
        }
        open_outside(&url)
    }

    /// A new id for something the user makes through an app, such as a channel or a direct
    /// conversation: a `UUIDv7`, the only kind the server takes from a client (decision 0010).
    fn new_id(_client) -> String {
        Ok(scribant_client_core::chat::new_id())
    }

    /// Titles the window that calls it: the Settings window names the section it shows.
    fn set_title(_client; window, title: String) -> () {
        if title.trim().is_empty() || title.chars().any(char::is_control) {
            return Err(not_allowed("a window's title is plain text"));
        }
        window.set_title(&title).map_err(|e| not_allowed(&e.to_string()))
    }

    /// Removes an account from this device, with its data and keys (spec 5.11).
    fn remove_account(client, account: String) -> () {
        Ok(client.remove(&account).await?)
    }

    /// This person's devices that can sign in, this one first (spec 5.3, decision 0136).
    fn own_devices(client, account: String) -> Vec<DeviceView> {
        Ok(client.account(&account)?.own_devices().await?)
    }

    /// Offers a code for this person's next device: once, for ten minutes, with the QR code of
    /// the link it stands for (decision 0136).
    fn offer_a_device(client, account: String) -> DeviceOfferView {
        Ok(client.account(&account)?.offer_a_device().await?)
    }

    /// Signs one of this person's other devices out for good: it never signs in again (spec 5.3).
    fn sign_out_device(client, account: String, device: String) -> () {
        Ok(client.account(&account)?.revoke_device(&device).await?)
    }

    /// Reads what a code scanned on this device holds: an enrolment link, or a refusal.
    fn read_enrolment_link(_client, text: String) -> EnrolmentLinkView {
        Ok(read_link(&text)?)
    }

    /// The enrolment link last opened from outside the app, taken, if one is waiting: asked for
    /// as the page starts, and again when `enrolmentLink` says one has come.
    fn opened_link(_client; window) -> Option<EnrolmentLinkView> {
        Ok(window.app_handle().state::<links::Opened>().take())
    }

    /// The org's directory: people, groups and navigation; `null` until it first arrives.
    fn directory(client, account: String) -> Option<DirectoryView> {
        Ok(client.account(&account)?.directory().await?)
    }

    /// The objects in `parent`, with the user's pending changes shown.
    fn children(client, account: String, parent: String, include_trashed: bool) -> Vec<ObjectView> {
        Ok(client
            .account(&account)?
            .children(&parent, include_trashed)
            .await?)
    }

    /// One object, with the user's pending changes shown; `null` if it is not on this device.
    fn object(client, account: String, id: String) -> Option<ObjectView> {
        Ok(client.account(&account)?.object(&id).await?)
    }

    /// The changes not yet final, and those the server refused.
    fn outbox(client, account: String) -> Vec<OutboxEntryView> {
        Ok(client.account(&account)?.outbox().await?)
    }

    /// Starts a live query (spec 9.2): returns its id and its result now. Each later change to
    /// the result arrives as a `live` change naming the id, until `unwatch`.
    fn watch(client, account: String, query: LiveQuery) -> Watched {
        Ok(client.account(&account)?.watch(query).await?)
    }

    /// Ends a live query.
    fn unwatch(client, account: String, watch: String) -> () {
        Ok(client.account(&account)?.unwatch(&watch).await?)
    }

    /// Creates a space in the org root. Returns its id. It is shown at once and sent when the
    /// device is online (spec 5.7). A restricted space does not inherit grants (spec 4.10).
    fn create_space(
        client,
        account: String,
        name: String,
        description: Option<String>,
        restricted: bool,
    ) -> String {
        Ok(client
            .account(&account)?
            .create_space(&name, description.as_deref(), restricted)
            .await?)
    }

    /// Grants a person or group a role on an object, such as `coldline.viewer` (spec 4.10).
    fn grant(client, account: String, object: String, principal: String, role: String) -> () {
        Ok(client
            .account(&account)?
            .grant(&object, &principal, &role)
            .await?)
    }

    /// Removes a grant from an object.
    fn revoke(client, account: String, object: String, grant: String) -> () {
        Ok(client.account(&account)?.revoke(&object, &grant).await?)
    }

    /// The grants made on an object itself, from the server; fails when offline.
    fn grants(client, account: String, object: String) -> Vec<GrantView> {
        Ok(client.account(&account)?.grants(&object).await?)
    }

    /// The user's verbs on an object, so that a screen offers only what they may do: from the
    /// server when online, otherwise as last asked (decision 0059).
    fn verbs(client, account: String, object: String) -> VerbsView {
        Ok(client.account(&account)?.verbs(&object).await?)
    }

    /// Of the principals `ids` names, the external contacts the user may read: kept on this
    /// device, or named by the server now (decision 0100).
    fn contacts(client, account: String, ids: Vec<String>) -> Vec<ContactView> {
        Ok(client.account(&account)?.contacts(&ids).await?)
    }

    /// Changes fields of an object's body; a `null` value removes a field.
    fn update(
        client,
        account: String,
        object: String,
        patch: serde_json::Map<String, serde_json::Value>,
    ) -> () {
        Ok(client.account(&account)?.update(&object, patch).await?)
    }

    /// Moves an object to the trash.
    fn trash(client, account: String, object: String) -> () {
        Ok(client.account(&account)?.trash(&object).await?)
    }

    /// Brings an object back from the trash.
    fn restore(client, account: String, object: String) -> () {
        Ok(client.account(&account)?.restore(&object).await?)
    }

    /// Discards a change the server refused.
    fn discard(client, account: String, change: String) -> () {
        Ok(client.account(&account)?.discard(&change).await?)
    }

    /// Connects again now, without waiting for the back-off.
    fn reconnect(client, account: String) -> () {
        client.account(&account)?.reconnect();
        Ok(())
    }

    /// Uploads the file at `path` into the container `parent` (spec 5.9). Returns the upload's
    /// id. It is sent while the device is online and resumes after a drop or a restart; the
    /// file arrives by sync when it finishes. Without a media type, one is chosen from the
    /// file's extension.
    fn upload_file(
        client,
        account: String,
        parent: String,
        path: String,
        media_type: Option<String>,
    ) -> String {
        Ok(client
            .account(&account)?
            .upload_file(&parent, &path, media_type.as_deref())
            .await?)
    }

    /// Uploads the file at `path` as a new version of `file`. Returns the upload's id.
    fn upload_version(
        client,
        account: String,
        file: String,
        path: String,
        media_type: Option<String>,
    ) -> String {
        Ok(client
            .account(&account)?
            .upload_version(&file, &path, media_type.as_deref())
            .await?)
    }

    /// The uploads from this device that have not finished.
    fn uploads(client, account: String) -> Vec<UploadView> {
        Ok(client.account(&account)?.uploads().await?)
    }

    /// Cancels an upload.
    fn cancel_upload(client, account: String, upload: String) -> () {
        Ok(client.account(&account)?.cancel_upload(&upload).await?)
    }

    /// Tries a stopped upload again, from the start.
    fn retry_upload(client, account: String, upload: String) -> () {
        Ok(client.account(&account)?.retry_upload(&upload).await?)
    }

    /// Opens a text or Markdown file for editing as a document (decision 0115).
    fn open_text_file(client, account: String, file: String) -> TextFileView {
        Ok(client.account(&account)?.open_text_file(&file).await?)
    }

    /// Saves an edited text or Markdown file as a new version of it, written as Markdown or
    /// text; nothing is saved if someone else's version is newer, which the answer names.
    fn save_text_file(client, account: String, file: String, content: serde_json::Value) -> TextSaved {
        Ok(client.account(&account)?.save_text_file(&file, content).await?)
    }

    /// Shows the Open panel, titled `title`, and attaches each file the person picks
    /// (decision 0076): copied, sealed, into the cache, and uploaded to the org's Attachments
    /// container. Each upload's `attachment` is the file's id, for a message or mail to name
    /// at once. Empty if they cancel.
    fn attach_chosen(client; window, account: String, title: String) -> Vec<UploadView> {
        attach::choose(client, &window, &account, &title).await.map_err(failed)
    }

    /// Attaches the photos and videos iOS's photo picker or camera gave, by the ids the shell
    /// answered `shellPickPhotos` or `shellTakePhoto` with (decision 0142).
    fn attach_picked(client, account: String, ids: Vec<String>) -> Vec<UploadView> {
        attach::take_picked(client, &account, &ids).await.map_err(failed)
    }

    /// Uploads into `parent` the photos and videos iOS's photo picker or camera gave, by the ids
    /// the shell answered `shellPickPhotos` or `shellTakePhoto` with (decision 0150).
    fn upload_picked(client, account: String, parent: String, ids: Vec<String>) -> Vec<String> {
        attach::upload_picked(client, &account, &parent, &ids).await.map_err(failed)
    }

    /// Attaches the files of a drop on this window, by the id its `filesDrop` event gave.
    fn attach_dropped(client; window, account: String, drop: String) -> Vec<UploadView> {
        attach::take_drop(client, &window, &account, &drop).await.map_err(failed)
    }

    /// Attaches pasted content, `data` in base64, named `name`.
    fn attach_pasted(
        client,
        account: String,
        name: String,
        media_type: String,
        data: String,
    ) -> UploadView {
        attach::paste(client, &account, &name, &pasted_media_type(&media_type), &data)
            .await
            .map_err(failed)
    }

    /// Stops uploading a file the person took out before sending.
    fn cancel_attachment(client, account: String, file: String) -> () {
        Ok(client.account(&account)?.cancel_attachment(&file).await?)
    }

    /// Opens an attachment in its default app, from a plain copy in the app's own folder.
    fn open_attachment(client, account: String, file: String) -> () {
        attach::open(client, &account, &file).await.map_err(failed)
    }

    /// Shows the Save panel for an attachment, and saves a plain copy where the person
    /// chooses. Whether they saved it.
    fn save_attachment(client; window, account: String, file: String) -> bool {
        attach::save_as(client, &window, &account, &file).await.map_err(failed)
    }

    /// Makes a version of a file's content, or its thumbnail, available on this device,
    /// downloading it into the encrypted cache if needed (spec 5.11). Without a version, the
    /// latest. Its bytes are then shown from `blobUrl`.
    fn open_file(
        client,
        account: String,
        file: String,
        version: Option<u32>,
        thumbnail: bool,
    ) -> FileContentView {
        Ok(client
            .account(&account)?
            .open_file(
                &file,
                version,
                if thumbnail {
                    scribant_client_core::cache::Rendition::Thumbnail
                } else {
                    scribant_client_core::cache::Rendition::Content
                },
            )
            .await?)
    }

    /// Starts watching a container's presence: who is online who can view it, and who is
    /// typing there (spec 5.8). A `presence` change follows each change.
    fn watch_presence(client, account: String, container: String) -> () {
        Ok(client.account(&account)?.watch_presence(&container).await?)
    }

    /// Stops watching a container's presence.
    fn unwatch_presence(client, account: String, container: String) -> () {
        Ok(client.account(&account)?.unwatch_presence(&container).await?)
    }

    /// A watched container's presence; none while offline, or not yet known.
    fn presence(client, account: String, container: String) -> Option<PresenceView> {
        Ok(client.account(&account)?.presence(&container).await?)
    }

    /// Whether the user is using this device, or it has gone idle (spec 8.6).
    fn set_active(client, account: String, active: bool) -> () {
        Ok(client.account(&account)?.set_active(active).await?)
    }

    /// The user is typing in a watched container. Call it on each keystroke; it is sent at
    /// most once every 3 seconds.
    fn typing(client, account: String, container: String) -> () {
        Ok(client.account(&account)?.typing(&container).await?)
    }

    /// The user has stopped typing in a container, such as when the message is sent.
    fn stop_typing(client, account: String, container: String) -> () {
        Ok(client.account(&account)?.stop_typing(&container).await?)
    }

    /// The user's notifications, newest first (spec 8.6). A `notified` change says when new
    /// ones should alert.
    fn notifications(client, account: String) -> Vec<NotificationView> {
        Ok(client.account(&account)?.notifications().await?)
    }

    /// Marks a notification read or unread.
    fn mark_notification(client, account: String, id: String, read: bool) -> () {
        Ok(client.account(&account)?.mark_notification(&id, read).await?)
    }

    /// Marks read the user's notifications on an object and everything under it, as when a
    /// thread is open (decision 0088); returns how many.
    fn read_notifications_under(client, account: String, object: String) -> u32 {
        Ok(client.account(&account)?.read_notifications_under(&object).await?)
    }

    /// Marks read the user's notifications about what they have already seen: messages before
    /// their read marks, mail they have read, and what is gone (decision 0145); returns how
    /// many.
    fn read_seen_notifications(client, account: String) -> u32 {
        Ok(client.account(&account)?.read_seen_notifications().await?)
    }

    /// Clears a notification.
    fn clear_notification(client, account: String, id: String) -> () {
        Ok(client.account(&account)?.clear_notification(&id).await?)
    }

    /// The level set on a container itself (`everything`, `mentions` or `nothing`), or none
    /// if it follows the container above.
    fn notification_level(client, account: String, container: String) -> Option<String> {
        Ok(client.account(&account)?.notification_level(&container).await?)
    }

    /// Sets a container's level, or with none lets it follow the container above.
    fn set_notification_level(
        client,
        account: String,
        container: String,
        level: Option<String>,
    ) -> () {
        Ok(client
            .account(&account)?
            .set_notification_level(&container, level.as_deref())
            .await?)
    }

    /// The user's notification settings: quiet hours, time zone, and whether this device is
    /// muted.
    fn notification_settings(client, account: String) -> NotificationSettingsView {
        Ok(client.account(&account)?.notification_settings().await?)
    }

    /// Sets the user's notification settings.
    fn set_notification_settings(
        client,
        account: String,
        settings: NotificationSettingsView,
    ) -> () {
        Ok(client
            .account(&account)?
            .set_notification_settings(settings)
            .await?)
    }

    /// A page of what matches `query` that the user can view, from the server: up to `limit`
    /// results (1 to 50), from `after`, 0 or a previous page's `next`.
    fn search(
        client,
        account: String,
        query: SearchQueryView,
        after: u32,
        limit: u32,
    ) -> SearchPageView {
        Ok(client.account(&account)?.search(query, after, limit).await?)
    }

    /// The quick switcher's entries for `text`: the user's containers, people and saved
    /// searches whose names match, then titles from the server when online.
    fn switcher(client, account: String, text: String) -> Vec<SwitcherItemView> {
        Ok(client.account(&account)?.switcher(&text).await?)
    }

    /// The user's saved searches, by name.
    fn saved_searches(client, account: String) -> Vec<SavedSearchView> {
        Ok(client.account(&account)?.saved_searches().await?)
    }

    /// Saves a search under `name`, replacing the saved search `id` if given; returns its id.
    fn save_search(
        client,
        account: String,
        id: Option<String>,
        name: String,
        query: SearchQueryView,
    ) -> String {
        Ok(client
            .account(&account)?
            .save_search(id.as_deref(), &name, query)
            .await?)
    }

    /// Deletes a saved search.
    fn delete_saved_search(client, account: String, id: String) -> () {
        Ok(client.account(&account)?.delete_saved_search(&id).await?)
    }

    /// The user's recent searches, newest first.
    fn recent_searches(client, account: String) -> Vec<SearchQueryView> {
        Ok(client.account(&account)?.recent_searches().await?)
    }

    /// Records a search the user ran, first among the recent ones.
    fn remember_search(client, account: String, query: SearchQueryView) -> () {
        Ok(client.account(&account)?.remember_search(query).await?)
    }

    /// Forgets the user's recent searches.
    fn clear_recent_searches(client, account: String) -> () {
        Ok(client.account(&account)?.clear_recent_searches().await?)
    }

    /// Posts a message in a conversation, or a reply when `conversation` is a message, with
    /// the files it attaches; with `alsoInChannel`, a reply shows in the conversation too.
    /// Returns the message's id. It shows as pending until Chat has posted it (decision
    /// 0054), and waits for its files to upload (decision 0076).
    fn post_message(
        client,
        account: String,
        conversation: String,
        body: serde_json::Value,
        attachments: Vec<String>,
        also_in_channel: bool,
    ) -> String {
        Ok(client
            .account(&account)?
            .post_message(&conversation, body, &attachments, also_in_channel)
            .await?)
    }

    /// Changes the body of the user's own message, and with `attachments`, the files it
    /// attaches.
    fn edit_message(
        client,
        account: String,
        message: String,
        body: serde_json::Value,
        attachments: Option<Vec<String>>,
    ) -> () {
        Ok(client
            .account(&account)?
            .edit_message(&message, body, attachments.as_deref())
            .await?)
    }

    /// Moves a message to the trash.
    fn delete_message(client, account: String, message: String) -> () {
        Ok(client.account(&account)?.delete_message(&message).await?)
    }

    /// Sets or clears the user's reaction with an emoji.
    fn react(client, account: String, message: String, emoji: String, on: bool) -> () {
        Ok(client.account(&account)?.react(&message, &emoji, on).await?)
    }

    /// Pins or unpins a message in its conversation.
    fn pin(client, account: String, message: String, on: bool) -> () {
        Ok(client.account(&account)?.pin(&message, on).await?)
    }

    /// Keeps the user's draft in a conversation, or in a thread when `on` is a message, on
    /// all their devices (decision 0056). Saving again replaces a save not yet sent.
    fn save_draft(
        client,
        account: String,
        on: String,
        body: serde_json::Value,
        attachments: Vec<String>,
    ) -> () {
        Ok(client.account(&account)?.save_draft(&on, body, &attachments).await?)
    }

    /// Schedules the user's draft to be sent by the server at `sendAt`, an RFC 3339 time.
    /// Returns the id the message will have.
    fn schedule_message(
        client,
        account: String,
        on: String,
        body: serde_json::Value,
        attachments: Vec<String>,
        send_at: String,
    ) -> String {
        Ok(client
            .account(&account)?
            .schedule_message(&on, body, &attachments, &send_at)
            .await?)
    }

    /// Drops the user's draft in a conversation or thread, and any message it was scheduled
    /// to send.
    fn clear_draft(client, account: String, on: String) -> () {
        Ok(client.account(&account)?.clear_draft(&on).await?)
    }

    /// Stars a conversation, keeping it at the top of the user's list, or unstars it.
    fn star(client, account: String, conversation: String, on: bool) -> () {
        Ok(client.account(&account)?.star(&conversation, on).await?)
    }

    /// Marks a conversation read through `through`, one of its messages; an earlier one marks
    /// the rest unread.
    fn mark_read(client, account: String, conversation: String, through: String) -> () {
        Ok(client
            .account(&account)?
            .mark_read(&conversation, &through)
            .await?)
    }

    /// Saves a message for the user, or unsaves it.
    fn save_message(client, account: String, message: String, on: bool) -> () {
        Ok(client.account(&account)?.save_message(&message, on).await?)
    }

    /// Reminds the user of a message at `at`, an RFC 3339 time, or with none, no longer.
    fn remind(client, account: String, message: String, at: Option<String>) -> () {
        Ok(client
            .account(&account)?
            .remind(&message, at.as_deref())
            .await?)
    }

    /// Asks an app to do something, through the outbox: `about` is the object it concerns,
    /// if any. Returns the change's id, whose outcome the outbox shows.
    fn act(
        client,
        account: String,
        app: String,
        name: String,
        about: Option<String>,
        input: serde_json::Value,
    ) -> String {
        Ok(client
            .account(&account)?
            .act(&app, &name, about.as_deref(), input)
            .await?)
    }

    /// Makes the user's own mailbox, if it is new: what opening Mail does (decision 0068).
    fn open_mailbox(client, account: String) -> () {
        Ok(client.account(&account)?.open_mailbox().await?)
    }

    /// Sends mail, as draft `id` if it was one, which it clears, or as new. Returns the item's
    /// id; it shows as pending until Mail has sent it.
    fn send_mail(client, account: String, id: Option<String>, mail: Composed) -> String {
        Ok(client
            .account(&account)?
            .send_mail(id.as_deref(), &mail)
            .await?)
    }

    /// Keeps a mail draft on all the user's devices, new when `id` is none; with `sendAt`, an
    /// RFC 3339 time, the server sends it then. Returns the draft's id.
    fn save_mail_draft(
        client,
        account: String,
        id: Option<String>,
        mail: Composed,
        send_at: Option<String>,
    ) -> String {
        Ok(client
            .account(&account)?
            .save_mail_draft(id.as_deref(), &mail, send_at.as_deref())
            .await?)
    }

    /// Drops a mail draft, and anything it was scheduled to send.
    fn clear_mail_draft(client, account: String, id: String) -> () {
        Ok(client.account(&account)?.clear_mail_draft(&id).await?)
    }

    /// Marks mail items read, which tells their senders once, or unread again.
    fn mark_mail_read(client, account: String, items: Vec<String>, read: bool) -> () {
        Ok(client.account(&account)?.mark_mail_read(&items, read).await?)
    }

    /// Stars a mail item for the user, or no longer.
    fn star_mail(client, account: String, item: String, on: bool) -> () {
        Ok(client.account(&account)?.star_mail(&item, on).await?)
    }

    /// Files mail items in one of the user's mailboxes: `inbox`, `archive` or a folder's id.
    fn file_mail(
        client,
        account: String,
        items: Vec<String>,
        mailbox: String,
        folder: String,
    ) -> () {
        Ok(client
            .account(&account)?
            .file_mail(&items, &mailbox, &folder)
            .await?)
    }

    /// Puts one of the user's labels on a mail item, or takes it off.
    fn label_mail(client, account: String, item: String, label: String, on: bool) -> () {
        Ok(client
            .account(&account)?
            .label_mail(&item, &label, on)
            .await?)
    }

    /// Makes one of the user's mail folders or labels, new when `id` is none, or renames it.
    /// Returns its id.
    fn save_mail_tag(
        client,
        account: String,
        kind: MailTagKind,
        id: Option<String>,
        name: String,
    ) -> String {
        Ok(client
            .account(&account)?
            .save_mail_tag(kind, id.as_deref(), &name)
            .await?)
    }

    /// Deletes one of the user's mail folders, whose items show in the Archive, or labels.
    fn delete_mail_tag(client, account: String, kind: MailTagKind, id: String) -> () {
        Ok(client.account(&account)?.delete_mail_tag(kind, &id).await?)
    }

    /// Approves or declines a mail item that asks for it. It is final.
    fn decide_mail(client, account: String, item: String, approve: bool) -> () {
        Ok(client.account(&account)?.decide_mail(&item, approve).await?)
    }

    /// Claims a mail item in a role mailbox, or lets it go.
    fn claim_mail(client, account: String, item: String, mailbox: String, on: bool) -> () {
        Ok(client
            .account(&account)?
            .claim_mail(&item, &mailbox, on)
            .await?)
    }

    /// Sets a ticket's status, priority, or both, by its conversation (decision 0103).
    fn set_ticket(
        client,
        account: String,
        conversation: String,
        mailbox: String,
        status: Option<String>,
        priority: Option<String>,
    ) -> () {
        Ok(client
            .account(&account)?
            .set_ticket(&conversation, &mailbox, status.as_deref(), priority.as_deref())
            .await?)
    }

    /// Says a ticket reports an issue, or no longer does, by its conversation (decision 0106).
    fn link_ticket_issue(
        client,
        account: String,
        conversation: String,
        mailbox: String,
        issue: String,
        linked: bool,
    ) -> () {
        Ok(client
            .account(&account)?
            .link_ticket_issue(&conversation, &mailbox, &issue, linked)
            .await?)
    }

    /// The issues the device holds whose key or title has `text` in it, for a ticket to link
    /// to (decision 0106).
    fn find_issues(client, account: String, text: String) -> Vec<scribant_client_core::reports::TicketIssue> {
        Ok(client.account(&account)?.find_issues(&text).await?)
    }

    /// Makes an issue list in a space, with the key its issues' keys start with (decision
    /// 0104). Returns its id.
    fn create_issue_list(
        client,
        account: String,
        space: String,
        name: String,
        key: String,
        description: Option<String>,
        components: Vec<String>,
    ) -> String {
        Ok(client
            .account(&account)?
            .create_issue_list(&space, &name, &key, description, components)
            .await?)
    }

    /// Changes an issue list: any of `name`, `key`, `description` and `components`.
    fn update_issue_list(
        client,
        account: String,
        list: String,
        changes: serde_json::Value,
    ) -> () {
        Ok(client
            .account(&account)?
            .update_issue_list(&list, &changes)
            .await?)
    }

    /// Makes a milestone in an issue list. Returns its id.
    fn create_milestone(
        client,
        account: String,
        list: String,
        name: String,
        due: Option<String>,
    ) -> String {
        Ok(client
            .account(&account)?
            .create_milestone(&list, &name, due)
            .await?)
    }

    /// Changes a milestone: any of `name`, `due` and `closed`.
    fn update_milestone(
        client,
        account: String,
        milestone: String,
        changes: serde_json::Value,
    ) -> () {
        Ok(client
            .account(&account)?
            .update_milestone(&milestone, &changes)
            .await?)
    }

    /// Files an issue in a list: its `title`, and any of its other fields. Returns its id.
    fn file_issue(client, account: String, list: String, fields: serde_json::Value) -> String {
        Ok(client.account(&account)?.file_issue(&list, &fields).await?)
    }

    /// Changes an issue's fields; a null clears one.
    fn update_issue(
        client,
        account: String,
        issue: String,
        changes: serde_json::Value,
    ) -> () {
        Ok(client
            .account(&account)?
            .update_issue(&issue, &changes)
            .await?)
    }

    /// Moves an issue to `triage`, `open`, `progress`, `fixed` or `wontfix`.
    fn set_issue_status(client, account: String, issue: String, status: String) -> () {
        Ok(client
            .account(&account)?
            .set_issue_status(&issue, &status)
            .await?)
    }

    /// Comments on an issue. Returns the comment's id.
    fn post_issue_comment(
        client,
        account: String,
        issue: String,
        body: serde_json::Value,
        attachments: Vec<String>,
    ) -> String {
        Ok(client
            .account(&account)?
            .post_issue_comment(&issue, body, &attachments)
            .await?)
    }

    /// Changes the user's own comment on an issue, and its files if `attachments` says.
    fn edit_issue_comment(
        client,
        account: String,
        comment: String,
        body: serde_json::Value,
        attachments: Option<Vec<String>>,
    ) -> () {
        Ok(client
            .account(&account)?
            .edit_issue_comment(&comment, body, attachments)
            .await?)
    }

    /// Moves a comment on an issue to the trash.
    fn delete_issue_comment(client, account: String, comment: String) -> () {
        Ok(client
            .account(&account)?
            .delete_issue_comment(&comment)
            .await?)
    }

    /// An issue's history from the server, oldest first: who changed what, and when.
    fn issue_history(client, account: String, issue: String) -> Vec<IssueChangeView> {
        Ok(client.account(&account)?.issue_history(&issue).await?)
    }

    /// Marks the mail item the user claimed in a role mailbox done, or not.
    fn mail_done(client, account: String, item: String, mailbox: String, done: bool) -> () {
        Ok(client
            .account(&account)?
            .mail_done(&item, &mailbox, done)
            .await?)
    }

    /// Adds a delegate to the user's mailbox, or removes one.
    fn set_mail_delegate(
        client,
        account: String,
        mailbox: String,
        delegate: String,
        on: bool,
    ) -> () {
        Ok(client
            .account(&account)?
            .set_mail_delegate(&mailbox, &delegate, on)
            .await?)
    }

    /// Sets the user's signature in one of their mailboxes, or with none, clears it.
    fn set_mail_signature(
        client,
        account: String,
        mailbox: String,
        body: Option<serde_json::Value>,
    ) -> () {
        Ok(client
            .account(&account)?
            .set_mail_signature(&mailbox, body)
            .await?)
    }

    /// Makes one of the user's mail templates, new when `id` is none, or changes it. Returns
    /// its id.
    fn save_mail_template(
        client,
        account: String,
        id: Option<String>,
        name: String,
        subject: Option<String>,
        body: Option<serde_json::Value>,
    ) -> String {
        Ok(client
            .account(&account)?
            .save_mail_template(id.as_deref(), &name, subject.as_deref(), body)
            .await?)
    }

    /// Deletes one of the user's mail templates.
    fn delete_mail_template(client, account: String, id: String) -> () {
        Ok(client.account(&account)?.delete_mail_template(&id).await?)
    }

    /// Makes one of the user's filing rules, new when its id is empty, or changes it. Returns
    /// its id.
    fn save_mail_rule(client, account: String, rule: MailRule) -> String {
        Ok(client.account(&account)?.save_mail_rule(&rule).await?)
    }

    /// Deletes one of the user's filing rules.
    fn delete_mail_rule(client, account: String, id: String) -> () {
        Ok(client.account(&account)?.delete_mail_rule(&id).await?)
    }

    /// Sets the user's out-of-office reply, or with none, ends it.
    fn set_mail_away(client, account: String, away: Option<MailAway>) -> () {
        Ok(client
            .account(&account)?
            .set_mail_away(away.as_ref())
            .await?)
    }

    /// Forwards the user's mail to people, groups and outside addresses, or with none, no
    /// longer.
    fn set_mail_forwarding(client, account: String, to: Vec<String>) -> () {
        Ok(client.account(&account)?.set_mail_forwarding(&to).await?)
    }

    /// Lets mail held in quarantine through, for everyone it reached (decision 0100).
    fn release_held_mail(client, account: String, item: String) -> () {
        Ok(client.account(&account)?.release_held_mail(&item).await?)
    }

    /// Deletes mail held in quarantine, for everyone it reached (decision 0100).
    fn delete_held_mail(client, account: String, item: String) -> () {
        Ok(client.account(&account)?.delete_held_mail(&item).await?)
    }

    /// Whether remote images in mail from a domain load without asking (decision 0100).
    fn set_mail_images(client, account: String, domain: String, always: bool) -> () {
        Ok(client.account(&account)?.set_mail_images(&domain, always).await?)
    }

    /// The sanitised HTML of mail from outside, if it has any (decision 0098).
    fn mail_html(client, account: String, item: String) -> Option<String> {
        Ok(client.account(&account)?.mail_html(&item).await?)
    }

    /// The preview of a link: a `coldline:` link from what the user may see, or an http or https
    /// one fetched by the server (decision 0055).
    fn link_preview(client, account: String, link: String) -> LinkPreviewView {
        Ok(client.account(&account)?.link_preview(&link).await?)
    }

    /// Reads back the page of a conversation's messages before the oldest held. Returns
    /// whether it is now held back to its first message; fails when offline.
    fn load_older(client, account: String, conversation: String) -> bool {
        Ok(client.account(&account)?.load_older(&conversation).await?)
    }

    /// Makes sure the device holds `object`, reading its conversation, or Mail, back to it if
    /// it is older than what is held, so it opens where it is. Returns whether it is held.
    fn reveal(client, account: String, object: String) -> bool {
        Ok(client.account(&account)?.reveal(&object).await?)
    }

    // -- Docs (spec 8.4, decisions 0094, 0108 to 0112) -------------------------------------

    /// Makes a folder in a space, My files or another folder. Returns its id; works offline.
    fn create_folder(client, account: String, parent: String, name: String) -> String {
        Ok(client.account(&account)?.create_folder(&parent, &name).await?)
    }

    /// Makes an empty document in a space, My files, a folder or a space's templates. Returns
    /// its id; works offline.
    fn create_document(client, account: String, parent: String, title: String) -> String {
        Ok(client.account(&account)?.create_document(&parent, &title).await?)
    }

    /// The templates New from template offers in a space: its own, then the built-in
    /// starters (decision 0111).
    fn templates(client, account: String, space: String) -> Vec<TemplateView> {
        Ok(client.account(&account)?.templates(&space).await?)
    }

    /// A space's templates container, made the first time anyone asks.
    fn templates_folder(client, account: String, space: String) -> String {
        Ok(client.account(&account)?.templates_folder(&space).await?)
    }

    /// Makes a document from a template, or from a built-in starter in `locale`. Returns its
    /// id.
    fn create_from_template(
        client,
        account: String,
        parent: String,
        title: String,
        template: String,
        locale: String,
    ) -> String {
        Ok(client
            .account(&account)?
            .create_from_template(&parent, &title, &template, &locale)
            .await?)
    }

    /// The user's My files, made the first time they ask (decision 0109).
    fn my_files(client, account: String) -> String {
        Ok(client.account(&account)?.my_files().await?)
    }

    /// Shows the Open panel for a Markdown or Word file and imports it into `parent`, titled
    /// by its name. The new document's id; none if the person cancels.
    fn import_document(client; window, account: String, parent: String, title: String) -> Option<String> {
        docs::import_chosen(client, &window, &account, &parent, &title)
            .await
            .map_err(failed)
    }

    /// Exports a document as Markdown, Word or PDF, and shows the Save panel for it, named
    /// `name`. Whether the person saved it. A PDF needs the device to be online.
    fn export_document(
        client;
        window,
        account: String,
        document: String,
        format: Format,
        name: String,
    ) -> bool {
        docs::export_chosen(client, &window, &account, &document, format, &name)
            .await
            .map_err(failed)
    }

    /// Shows the Open panel, titled `title`, and uploads each file the person picks into
    /// `parent`. The uploads' ids; empty if they cancel.
    fn upload_chosen(client; window, account: String, parent: String, title: String) -> Vec<String> {
        attach::upload_chosen(client, &window, &account, &parent, &title)
            .await
            .map_err(failed)
    }

    /// Uploads the files of a drop on this window into `parent`, by the id its `filesDrop`
    /// event gave.
    fn upload_dropped(client; window, account: String, parent: String, drop: String) -> Vec<String> {
        attach::upload_dropped(client, &window, &account, &parent, &drop)
            .await
            .map_err(failed)
    }

    /// Remembers that the person opened a document or file, for Docs' Recent.
    fn docs_opened(client, account: String, object: String) -> () {
        Ok(client.account(&account)?.docs_opened(&object).await?)
    }

    /// Stars a folder, document or file for the user, or unstars it.
    fn star_item(client, account: String, item: String, starred: bool) -> () {
        Ok(client.account(&account)?.star_item(&item, starred).await?)
    }

    /// Moves an object into another container.
    fn move_object(client, account: String, object: String, parent: String) -> () {
        Ok(client.account(&account)?.move_object(&object, &parent).await?)
    }

    /// Lets a folder inherit its container's access, or stops it, keeping what it had.
    fn set_inherits(client, account: String, object: String, inherits: bool) -> () {
        Ok(client.account(&account)?.set_inherits(&object, inherits).await?)
    }

    /// Everyone with access to an object through a grant, for the sharing dialog: each
    /// grant's `object` is where it comes from. Needs the device to be online.
    fn who_has_access(client, account: String, object: String) -> Vec<AccessView> {
        Ok(client.account(&account)?.who_has_access(&object).await?)
    }

    /// A file's versions, newest first. Needs the device to be online.
    fn file_versions(client, account: String, file: String) -> Vec<FileVersionView> {
        Ok(client.account(&account)?.file_versions(&file).await?)
    }

    /// Makes an earlier version of a file current again, as a new version.
    fn restore_file_version(client, account: String, file: String, version: u32) -> () {
        Ok(client.account(&account)?.restore_file_version(&file, version).await?)
    }

    /// Checks a file out to the user, so only they add versions until it is checked in.
    fn check_out_file(client, account: String, file: String) -> () {
        Ok(client.account(&account)?.check_out_file(&file).await?)
    }

    /// Checks a file in: the user's own, or anyone's if they may manage it.
    fn check_in_file(client, account: String, file: String) -> () {
        Ok(client.account(&account)?.check_in_file(&file).await?)
    }

    /// Writes a plain copy of a file for iOS's share sheet, and answers with the id
    /// `shellShareFile` shows it by (decision 0150).
    fn share_copy(client, account: String, file: String) -> String {
        attach::share_copy(client, &account, &file).await.map_err(failed)
    }

    /// Opens a file in its app on this Mac, from a plain copy Scribant watches: when the app
    /// saves it, `fileSaved` offers to upload it.
    fn open_in_app(client; window, account: String, file: String) -> () {
        docs::open_in_app(client, &window.state::<docs::Copies>(), &account, &file)
            .await
            .map_err(failed)
    }

    /// Uploads the saved copy of a file opened in its app as the file's new version. The
    /// upload's id.
    fn upload_saved(client; window, account: String, file: String) -> String {
        docs::upload_saved(client, &window.state::<docs::Copies>(), &account, &file)
            .await
            .map_err(failed)
    }

    /// The files opened in their apps, saved there and not yet uploaded.
    fn saved_copies(_client; window, account: String) -> Vec<docs::FileSaved> {
        Ok(docs::saved(&window.state::<docs::Copies>(), &account))
    }

    /// The name of the app a file named `name` opens in on this Mac, if any.
    fn app_for(_client; window, name: String) -> Option<String> {
        let app = window.app_handle().clone();
        Ok(tauri::async_runtime::spawn_blocking(move || {
            docs::app_for(&app.state::<docs::Copies>(), &name)
        })
        .await
        .ok()
        .flatten())
    }

    /// Closes a document in one editor.
    fn close_document(client, account: String, document: String, viewer: u32) -> () {
        Ok(client
            .account(&account)?
            .close_document(&document, u64::from(viewer))
            .await?)
    }

    /// Accepts or rejects a suggestion in an open document.
    fn resolve_suggestion(
        client,
        account: String,
        document: String,
        suggestion: String,
        accept: bool,
    ) -> () {
        Ok(client
            .account(&account)?
            .resolve_suggestion(&document, &suggestion, accept)
            .await?)
    }

    /// Restores a version of an open document, by its snapshot.
    fn restore_document_version(client, account: String, document: String, snapshot: String) -> () {
        Ok(client
            .account(&account)?
            .restore_document_version(&document, &snapshot)
            .await?)
    }

    /// A document's comment threads as the device holds them, oldest first, each with the
    /// words its mark covers now.
    fn document_threads(client, account: String, document: String) -> Vec<DocumentThread> {
        Ok(client.account(&account)?.document_threads(&document).await?)
    }

    /// Starts a comment thread on the words marked with `id`, or replies in `thread`; those
    /// in `mentions` are told.
    fn post_document_comment(client, account: String, comment: CommentInput) -> () {
        Ok(client
            .account(&account)?
            .post_document_comment(
                &comment.document,
                &comment.id,
                &comment.text,
                comment.quote.as_deref(),
                comment.thread.as_deref(),
                &comment.mentions,
            )
            .await?)
    }

    /// Changes the user's own comment.
    fn edit_document_comment(
        client,
        account: String,
        document: String,
        comment: String,
        text: String,
    ) -> () {
        Ok(client
            .account(&account)?
            .edit_document_comment(&document, &comment, &text)
            .await?)
    }

    /// Deletes a comment: the user's own, or any if they may manage the document.
    fn delete_document_comment(client, account: String, document: String, comment: String) -> () {
        Ok(client
            .account(&account)?
            .delete_document_comment(&document, &comment)
            .await?)
    }

    /// Resolves a comment thread, or reopens it.
    fn resolve_document_thread(
        client,
        account: String,
        document: String,
        thread: String,
        resolved: bool,
    ) -> () {
        Ok(client
            .account(&account)?
            .resolve_document_thread(&document, &thread, resolved)
            .await?)
    }

    /// Names one of a document's versions, or with none, takes its name away.
    fn name_document_version(
        client,
        account: String,
        document: String,
        version: u32,
        name: Option<String>,
    ) -> () {
        Ok(client
            .account(&account)?
            .name_document_version(&document, u64::from(version), name.as_deref())
            .await?)
    }

    /// A document's versions, newest first, with their snapshots. Needs the device to be
    /// online.
    fn document_versions(client, account: String, document: String) -> Vec<DocumentVersion> {
        Ok(client.account(&account)?.document_versions(&document).await?)
    }

    /// Places the user's cursor in a document others are watching, as two Yjs relative
    /// positions; an empty anchor takes it away (decision 0108).
    fn set_cursor(client, account: String, document: String, anchor: Vec<u8>, head: Vec<u8>) -> () {
        Ok(client
            .account(&account)?
            .set_cursor(&document, &anchor, &head)
            .await?)
    }
}

/// The whole generated bridge.
#[cfg(test)]
pub(crate) fn bridge() -> String {
    crate::bridge::typescript(
        &signatures(),
        // The iOS shell's commands (decision 0126), which pass its gate and then go to Swift.
        &crate::shell::bridge_commands(),
        &[
            Event {
                function: "onChange",
                name: CHANGE_EVENT,
                docs: " Calls `handler` whenever something the UI shows has changed: a live query's new\n \
                       result, or a change to read again. Returns the function that stops listening.",
                payload: Ty::of::<Change>(),
            },
            Event {
                function: "onEnrolmentLink",
                name: links::LINK_EVENT,
                docs: " Calls `handler` in the main window when an enrolment link has been opened from\n \
                       outside the app, to take with `openedLink`. Returns the function that stops\n \
                       listening.",
                payload: Ty::of::<()>(),
            },
            Event {
                function: "onMenu",
                name: menu::MENU_EVENT,
                docs: " Calls `handler` when a menu item the UI described is chosen. Returns the function\n \
                       that stops listening.",
                payload: Ty::of::<menu::MenuChosen>(),
            },
            Event {
                function: "onSettingsSection",
                name: menu::SECTION_EVENT,
                docs: " Calls `handler` with the section an open Settings window should show. Returns the\n \
                       function that stops listening.",
                payload: Ty::of::<String>(),
            },
            Event {
                function: "onFileSaved",
                name: docs::SAVED_EVENT,
                docs: " Calls `handler` in the main window when a file opened in its app is saved there,\n \
                       to offer uploading it. Returns the function that stops listening.",
                payload: Ty::of::<docs::FileSaved>(),
            },
            Event {
                function: "onFilesDrop",
                name: attach::DROP_EVENT,
                docs: " Calls `handler` when files are dragged over this window, leave it, or are dropped\n \
                       on it; a drop's id attaches them. Returns the function that stops listening.",
                payload: Ty::of::<attach::FilesDrop>(),
            },
            Event {
                function: "onComposeClose",
                name: compose::CLOSE_EVENT,
                docs: " Calls `handler` in a compose window when someone asks to close it, which it then\n \
                       does itself. Returns the function that stops listening.",
                payload: Ty::of::<()>(),
            },
            Event {
                function: "onMailWindow",
                name: message::FROM_EVENT,
                docs: " Calls `handler` in the main window when a message window asks something of it.\n \
                       Returns the function that stops listening.",
                payload: Ty::of::<message::WindowMessage>(),
            },
            Event {
                function: "onWindowFocused",
                name: message::FOCUS_EVENT,
                docs: " Calls `handler` in the main window with the label of the window that has just come\n \
                       to the front. Returns the function that stops listening.",
                payload: Ty::of::<String>(),
            },
            Event {
                function: "onUpdates",
                name: updates::UPDATES_EVENT,
                docs: " Calls `handler` whenever the updater's state changes. Returns the function that\n \
                       stops listening.",
                payload: Ty::of::<UpdatesView>(),
            },
            Event {
                function: "onNotificationOpened",
                name: notify::OPENED_EVENT,
                docs: " Calls `handler` when the person clicks an OS notification. Returns the function\n \
                       that stops listening.",
                payload: Ty::of::<notify::NotificationOpened>(),
            },
        ],
        // The types of the document commands written by hand in the bridge, which carry raw
        // bytes (decision 0013).
        &[
            Ty::of::<CommandError>(),
            Ty::of::<docs::DocumentMessage>(),
            Ty::of::<docs::OpenedView>(),
        ],
    )
}

/// Hands a checked link to macOS's `open`, which gives it to the person's default browser or
/// mail app. The link is one argument, never read by a shell, and starts with its scheme, so
/// `open` cannot take it for an option.
#[cfg(target_os = "macos")]
fn open_outside(url: &str) -> Result<()> {
    std::process::Command::new("/usr/bin/open")
        .arg(url)
        .status()
        .map_err(|e| not_allowed(&e.to_string()))
        .and_then(|status| {
            if status.success() {
                Ok(())
            } else {
                Err(not_allowed("the link could not be opened"))
            }
        })
}

/// The iPhone and iPad open links through `UIKit`, which their shell adds in its step.
#[cfg(not(target_os = "macos"))]
fn open_outside(_url: &str) -> Result<()> {
    Err(not_allowed(
        "links open outside the app on the Mac only, for now",
    ))
}
