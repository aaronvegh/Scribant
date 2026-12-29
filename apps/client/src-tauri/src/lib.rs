//! The Scribant app for macOS, iOS and iPadOS (spec 9.1, 9.2): a window for the React UI, and
//! the client core behind it. Everything the app does with data, keys and the network is in
//! `scribant-client-core`; this crate only connects the two.
//!
//! It is a library so that iOS can load it: there the app's own `main` is Xcode's, which calls
//! [`run`] (decision 0006). On the Mac, `main.rs` does.

mod attach;
mod blob;
#[cfg(test)]
mod bridge;
mod commands;
mod compose;
mod docs;
mod links;
mod measure;
mod menu;
mod message;
mod notify;
mod sheet;
mod shell;
#[cfg(target_os = "macos")]
mod sparkle;
#[cfg(not(target_os = "macos"))]
#[path = "store_updates.rs"]
mod sparkle;
mod telemetry;
mod updates;

use std::sync::Arc;

use anyhow::Context as _;
use scribant_client_core::keys::enclave::EnclaveVault;
use scribant_client_core::secrets::keychain::KeychainSecrets;
use scribant_client_core::view::Change;
use scribant_client_core::{Client, ClientConfig};
use tauri::{Emitter as _, Manager as _};

/// Where iOS comes in: Xcode's `main` calls this, through the name Tauri gives it.
#[cfg(mobile)]
mod entry {
    #![allow(
        missing_docs,
        reason = "Tauri's macro writes the function Xcode calls, and gives it no documentation"
    )]

    /// There is nobody to return an error to, so one that stops the app starting is logged, for
    /// the device's console.
    #[tauri::mobile_entry_point]
    fn ios() {
        if let Err(error) = super::run() {
            tracing::error!(error = format!("{error:#}"), "Scribant could not start");
        }
    }
}

/// The keychain group the device key is kept in. On the Mac, the app's own.
#[cfg(not(target_os = "ios"))]
const fn shared_keychain_group() -> Option<String> {
    None
}

/// The keychain group the device key is kept in: on iOS, the one the app shares with its
/// Notification Service Extension, as the build wrote it in `Info.plist` with the team's
/// prefix. Without one, as in a build that is not signed, the app's own.
#[cfg(target_os = "ios")]
fn shared_keychain_group() -> Option<String> {
    use objc2_foundation::{NSBundle, NSString};

    NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&NSString::from_str("ScribantKeychainGroup"))
        .and_then(|value| value.downcast::<NSString>().ok())
        .map(|group| group.to_string())
        // An unsigned build leaves the prefix empty, and a group without one is no group.
        .filter(|group| !group.starts_with("com."))
}

/// Where each account's sign-in details are kept for the Notification Service Extension: on
/// iOS, the keychain group it shares (spec 5.10, decision 0144). Nowhere on the Mac, which is
/// not pushed to, or in a build with no shared group.
fn push_accounts() -> Option<Arc<dyn scribant_client_core::push::PushAccounts>> {
    #[cfg(target_os = "ios")]
    {
        shared_keychain_group().map(|group| {
            Arc::new(scribant_client_core::push::KeychainPushAccounts::new(Some(
                group,
            ))) as Arc<dyn scribant_client_core::push::PushAccounts>
        })
    }
    #[cfg(not(target_os = "ios"))]
    {
        None
    }
}

/// Runs the app until it quits.
///
/// # Errors
/// If telemetry or the app itself cannot start.
pub fn run() -> anyhow::Result<()> {
    measure::started();
    // Trace export needs a runtime; Tauri runs its own async work on another.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .context("starting the telemetry runtime")?;
    let _telemetry = runtime.block_on(async { telemetry::init() })?;
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "Scribant starting");

    let builder = tauri::Builder::default()
        .setup(|app| {
            let identifier = app.config().identifier.clone();
            let data_dir = app
                .path()
                .app_data_dir()
                .context("finding the app's data folder")?;
            let handle = app.handle().clone();
            let on_change = Arc::new(move |change: Change| {
                if let Err(error) = handle.emit(commands::CHANGE_EVENT, change) {
                    tracing::warn!(%error, "telling the UI about a change");
                }
            });
            // The keychain's data protection items, in the app's default access group; the
            // device key in the Secure Enclave (spec 5.3, decision 0005), on iOS in the group
            // the Notification Service Extension shares (spec 5.10).
            let client = Client::start(ClientConfig {
                data_dir,
                secrets: Arc::new(KeychainSecrets::new(identifier, None)),
                vault: Arc::new(EnclaveVault::new(shared_keychain_group())),
                on_change,
                push_accounts: push_accounts(),
            })
            .context("starting the client core")?;
            // The updater (decision 0050), on the channel this device takes.
            let channel = client
                .update_settings()
                .map(|s| s.channel)
                .unwrap_or_default();
            app.manage(client);
            app.manage(attach::Drops::default());
            app.manage(docs::Copies::default());
            app.manage(links::Opened::default());
            attach::clear_opened();
            attach::clear_picked();
            attach::clear_shared();
            notify::start(app.handle());
            docs::start(app.handle());
            updates::start(app.handle(), channel);
            Ok(())
        })
        .register_asynchronous_uri_scheme_protocol(blob::SCHEME, |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            tauri::async_runtime::spawn(async move {
                let client = app.state::<Client>();
                responder.respond(blob::answer(&client, request).await);
            });
        })
        .plugin(tauri_plugin_dialog::init())
        // What the page tells iOS's own bars passes this plugin's gate (decision 0126).
        .plugin(shell::plugin());
    // The menu bar is the Mac's (spec 9.2).
    #[cfg(desktop)]
    let builder = builder.on_menu_event(|app, event| menu::chosen(app, event.id().as_ref()));
    builder
        // A compose window decides for itself how it closes: it may ask about its draft first.
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. }
                if compose::is_compose(window.label()) =>
            {
                api.prevent_close();
                compose::close_requested(window);
            }
            // On iOS, Settings is a sheet, closed for good as it is asked (decision 0129).
            #[cfg(mobile)]
            tauri::WindowEvent::CloseRequested { api, .. }
                if window.label() == menu::SETTINGS_WINDOW =>
            {
                api.prevent_close();
                sheet::close_asked(window);
            }
            // The menu bar acts on a message window's conversation while it is in front.
            tauri::WindowEvent::Focused(true) => message::focused(window),
            // Files dragged from Finder: the page is told where, never what (decision 0076).
            #[cfg(desktop)]
            tauri::WindowEvent::DragDrop(drag) => attach::dragged(window, drag),
            _ => {}
        })
        .invoke_handler(commands::handler())
        .build(tauri::generate_context!())
        .context("starting the app")?
        .run(|app, event| {
            // Tauri ends the process without dropping what it manages: each account's thread
            // is stopped here, so that none is cut off half-way through a write.
            match event {
                // In front again after a time in the background, where iOS lets the app run
                // little or not at all and closes its sockets unseen: every account checks its
                // connection at once (spec 5.13, decisions 0006 and 0121). The event is UIKit's
                // "will enter foreground"; a glance at Control Centre does not send it.
                #[cfg(mobile)]
                tauri::RunEvent::Resumed => app.state::<Client>().resumed(),
                // An invitation's link, or the camera's, opened from outside (decision 0136).
                tauri::RunEvent::Opened { urls } => links::opened(app, &urls),
                tauri::RunEvent::Exit => {
                    app.state::<Client>().shutdown();
                    attach::clear_opened();
                }
                // Scribant has one main window; closing it quits, as with other single-window
                // Mac apps, rather than leave the Settings window alone with no menu to act on.
                tauri::RunEvent::WindowEvent {
                    label,
                    event: tauri::WindowEvent::Destroyed,
                    ..
                } if label == menu::MAIN_WINDOW => app.exit(0),
                _ => {}
            }
        });
    Ok(())
}
