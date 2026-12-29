//! OS notifications on the Mac (spec 8.6, 9.2, decision 0048), through the system's
//! notification centre, `UNUserNotificationCenter`.
//!
//! The core decides what alerts (decision 0033): it raises `Change::Notified` for what arrives
//! unread, outside quiet hours, with this device not muted. The UI words the alert in the
//! person's language and asks for it with `notify`; this module posts it, keeps the Dock badge
//! at the count of unread notifications the UI gives, and, when the person clicks one, brings
//! the main window forward and tells the UI which notification it was.
//!
//! This is the one module of the app allowed `unsafe` (decision 0048, as decision 0005 allows
//! it for the platform key module): defining the notification centre's delegate, an
//! Objective-C class, and reading the error a completion handler is given. Each block says
//! why it is sound.

#![allow(
    unsafe_code,
    reason = "decision 0048: the notification centre's delegate"
)]

use std::sync::OnceLock;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread as _, define_class, msg_send};
use objc2_foundation::{NSBundle, NSDictionary, NSError, NSString};
use objc2_user_notifications::{
    UNMutableNotificationContent, UNNotification, UNNotificationPresentationOptions,
    UNNotificationRequest, UNNotificationResponse, UNNotificationSound, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter as _, Manager as _, Wry};
use ts_rs::TS;

use crate::menu::MAIN_WINDOW;

/// The event that tells the UI a notification was clicked.
pub(crate) const OPENED_EVENT: &str = "notificationOpened";

/// A notification the person clicked, as the `notificationOpened` event carries it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NotificationOpened {
    /// The account it came to.
    pub account: String,
    /// The notification, as the core lists it.
    pub notification: String,
}

/// One account's unread notifications, for the badge: its device, which is how a push names
/// the account, and how many.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Unread {
    /// The account's device on this phone.
    pub device: String,
    /// How many of its notifications are unread.
    pub count: u32,
}

/// What separates the account from the notification in a request's identifier. Neither id
/// holds it: both are UUIDs.
const SEPARATOR: char = '/';

/// The request identifier for a notification: its account and id, so a click says both.
pub(crate) fn identifier(account: &str, notification: &str) -> Option<String> {
    let plain = |id: &str| {
        !id.is_empty()
            && id.len() <= 64
            && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    (plain(account) && plain(notification)).then(|| format!("{account}{SEPARATOR}{notification}"))
}

/// The account and notification an identifier names, if it is one of ours.
pub(crate) fn parse(identifier: &str) -> Option<NotificationOpened> {
    let (account, notification) = identifier.split_once(SEPARATOR)?;
    self::identifier(account, notification).map(|_| NotificationOpened {
        account: account.to_owned(),
        notification: notification.to_owned(),
    })
}

/// The app, for the delegate, which the notification centre calls with no way to carry it.
static APP: OnceLock<AppHandle<Wry>> = OnceLock::new();

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this class does not implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "ScribantNotificationDelegate"]
    struct Delegate;

    // SAFETY: NSObjectProtocol's methods are inherited from NSObject, which implements them.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: each method's selector and signature are those objc2-user-notifications declares
    // for the protocol, which match Apple's headers.
    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        /// While Scribant is in front the alert still shows: until the notifications list
        /// arrives (step 17), there is nowhere else in the app to see it.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            completion: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            completion.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            completion: &block2::DynBlock<dyn Fn()>,
        ) {
            let request = response.notification().request();
            let identifier = request.identifier().to_string();
            // One posted here names itself; one pushed to the phone carries what the
            // extension wrote in it (decision 0144).
            let opened = parse(&identifier).or_else(|| pushed(&request.content().userInfo()));
            if let (Some(opened), Some(app)) = (opened, APP.get()) {
                opened_in(app, opened);
            }
            completion.call(());
        }
    }
);

impl Delegate {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(());
        // SAFETY: `init` is NSObject's designated initialiser, called once on a fresh
        // allocation, and the class adds no state of its own to initialise.
        unsafe { msg_send![super(this), init] }
    }
}

/// The notification a pushed alert is for, as the Notification Service Extension wrote it in
/// the alert's `scribant` entry: its account and id (decision 0144).
fn pushed(info: &NSDictionary) -> Option<NotificationOpened> {
    let entry = info
        .objectForKey(&NSString::from_str("scribant"))?
        .downcast::<NSDictionary>()
        .ok()?;
    let text = |key: &str| {
        entry
            .objectForKey(&NSString::from_str(key))
            .and_then(|value| value.downcast::<NSString>().ok())
            .map(|value| value.to_string())
    };
    let (account, notification) = (text("account")?, text("notification")?);
    parse(&identifier(&account, &notification)?)
}

/// Brings the main window forward and tells the UI which notification was clicked.
fn opened_in(app: &AppHandle<Wry>, opened: NotificationOpened) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        // A window in the Dock, on the Mac; iOS has none to bring back.
        #[cfg(desktop)]
        let _ = window.unminimize();
        let _ = window.show();
        if let Err(error) = window.set_focus() {
            tracing::warn!(%error, "bringing the window forward for a notification");
        }
    }
    if let Err(error) = app.emit(OPENED_EVENT, opened) {
        tracing::warn!(%error, "telling the UI a notification was opened");
    }
}

/// The notification centre, if this process may use one. It needs an app bundle with an
/// identifier, which a development build run from the command line does not have; asking for
/// the centre there ends the process, so this asks the bundle first.
fn center() -> Option<Retained<UNUserNotificationCenter>> {
    NSBundle::mainBundle().bundleIdentifier()?;
    Some(UNUserNotificationCenter::currentNotificationCenter())
}

/// What an error passed to a completion handler says.
fn describe(error: *mut NSError) -> Option<String> {
    // SAFETY: the notification centre passes either null or a valid NSError, alive for the
    // handler's call, which is when this reads it.
    unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string())
}

/// Sets the delegate and asks for permission to alert and badge. The system asks the person
/// once; later launches are answered from their choice in System Settings.
pub(crate) fn start(app: &AppHandle<Wry>) {
    let Some(center) = center() else {
        tracing::info!("no app bundle, so no OS notifications (a development build)");
        return;
    };
    let _ = APP.set(app.clone());
    let delegate = Delegate::new();
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // The centre holds its delegate weakly; this one lives as long as the app.
    let _ = Retained::into_raw(delegate);
    // On iOS the person is asked once the first sync is done, as the app registers for push
    // (decision 0144), not as it first opens, before there is anything to notify them of.
    #[cfg(desktop)]
    ask(&center);
}

/// Asks the person, once, whether Scribant may alert and badge.
#[cfg(desktop)]
fn ask(center: &UNUserNotificationCenter) {
    use objc2::runtime::Bool;
    use objc2_user_notifications::UNAuthorizationOptions;

    let options = UNAuthorizationOptions::Alert
        | UNAuthorizationOptions::Sound
        | UNAuthorizationOptions::Badge;
    let answered = RcBlock::new(|granted: Bool, error: *mut NSError| {
        if let Some(error) = describe(error) {
            tracing::warn!(%error, "asking to show notifications");
        } else if !granted.as_bool() {
            tracing::info!("the person has not allowed notifications");
        }
    });
    center.requestAuthorizationWithOptions_completionHandler(options, &answered);
}

/// Posts a notification, grouped with the rest of its account's.
pub(crate) fn post(
    account: &str,
    notification: &str,
    title: &str,
    subtitle: &str,
    body: &str,
) -> Result<(), String> {
    let identifier = identifier(account, notification).ok_or("that is not a notification's id")?;
    for text in [title, subtitle, body] {
        if text.len() > 2_000 || text.chars().any(|c| c.is_control() && c != '\n') {
            return Err("a notification's text is plain and at most 2,000 bytes".into());
        }
    }
    if title.trim().is_empty() {
        return Err("a notification has a title".into());
    }
    let Some(center) = center() else {
        tracing::debug!("no app bundle, so the notification is not shown");
        return Ok(());
    };
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setSubtitle(&NSString::from_str(subtitle));
    content.setBody(&NSString::from_str(body));
    content.setThreadIdentifier(&NSString::from_str(account));
    content.setSound(Some(&UNNotificationSound::defaultSound()));
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&identifier),
        &content,
        None,
    );
    let added = RcBlock::new(|error: *mut NSError| {
        if let Some(error) = describe(error) {
            tracing::warn!(%error, "posting a notification");
        }
    });
    center.addNotificationRequest_withCompletionHandler(&request, Some(&added));
    Ok(())
}

/// Where the app and its extension share each account's unread count (decision 0144).
#[cfg(target_os = "ios")]
const APP_GROUP: &str = "group.com.innoveghtive.coldline";

/// The prefix of each account's unread count there, followed by its device's id.
#[cfg(target_os = "ios")]
const UNREAD_KEY: &str = "unread.";

/// Tells the Notification Service Extension each account's unread count, by its device, so that
/// the badge it sets counts every account on the phone; an account no longer here is
/// forgotten.
#[cfg(target_os = "ios")]
pub(crate) fn share_unread(unread: &[(String, u32)]) {
    use objc2::AllocAnyThread as _;
    use objc2_foundation::NSUserDefaults;

    let Some(shared) = NSUserDefaults::initWithSuiteName(
        NSUserDefaults::alloc(),
        Some(&NSString::from_str(APP_GROUP)),
    ) else {
        tracing::warn!("no App Group to share the unread counts in");
        return;
    };
    let keep: Vec<String> = unread
        .iter()
        .map(|(device, _)| format!("{UNREAD_KEY}{device}"))
        .collect();
    for key in shared.dictionaryRepresentation().allKeys() {
        let key = key.to_string();
        if key.starts_with(UNREAD_KEY) && !keep.contains(&key) {
            shared.removeObjectForKey(&NSString::from_str(&key));
        }
    }
    for ((_, count), key) in unread.iter().zip(&keep) {
        shared.setInteger_forKey(
            isize::try_from(*count).unwrap_or(isize::MAX),
            &NSString::from_str(key),
        );
    }
}

/// Sets the Dock badge: the count of unread notifications, or none at zero.
pub(crate) fn badge(count: u32) {
    let Some(center) = center() else {
        return;
    };
    let set = RcBlock::new(|error: *mut NSError| {
        if let Some(error) = describe(error) {
            tracing::warn!(%error, "setting the Dock badge");
        }
    });
    center.setBadgeCount_withCompletionHandler(
        isize::try_from(count).unwrap_or(isize::MAX),
        Some(&set),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_names_the_account_and_notification_it_was_posted_with() {
        let account = "6f0c1e0a-58b4-4c3e-9e0f-3d2a1b4c5d6e";
        let id = identifier(account, "n-1").expect("plain ids");
        assert_eq!(
            parse(&id),
            Some(NotificationOpened {
                account: account.into(),
                notification: "n-1".into()
            })
        );
        for bad in ["", "a", "/n", "a/", "a/b/c", "a b/c", "a/b\n"] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
        assert_eq!(identifier("a/b", "c"), None);
    }

    #[test]
    fn a_notification_with_text_that_is_not_plain_is_refused() {
        assert!(post("a", "b", "", "", "").is_err());
        assert!(post("a", "b", "Title", "Org", "bad\u{0007}").is_err());
        assert!(post("a/b", "c", "Title", "Org", "").is_err());
    }
}
