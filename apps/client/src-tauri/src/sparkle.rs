//! Sparkle, the Mac updater (spec 9.5, decision 0050), driven from Rust.
//!
//! Sparkle is not linked: the published build carries `Sparkle.framework` in
//! `Contents/Frameworks`, with Sparkle's settings in its `Info.plist` (`Updates.plist`), and
//! this module loads it when the app starts. A build without either, such as one made on a
//! developer's Mac, has no updater.
//!
//! Sparkle shows nothing of its own. Its user driver, the object it tells what to show, is
//! [`Driver`]: it says what is happening to [`crate::updates`], which the Settings window shows
//! in the person's language, and answers Sparkle's questions as spec 9.5 asks: check
//! automatically, download in the background, and install on quit. [`Delegate`] gives Sparkle
//! the channels this device takes, and learns when a release downloaded in the background is
//! ready.
//!
//! Every Sparkle object lives on the main thread, where Sparkle calls the driver and the
//! delegate. Commands reach them with `run_on_main_thread`.
//!
//! This is the second module of the app allowed `unsafe` (decision 0050, as decision 0048
//! allows it for notifications): loading the framework, defining the two Objective-C classes
//! Sparkle calls, and sending Sparkle's messages. Each block says why it is sound.

#![allow(
    unsafe_code,
    reason = "decision 0050: Sparkle, loaded when the app starts"
)]

use std::cell::RefCell;
use std::sync::Mutex;

use block2::{DynBlock, RcBlock};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject, NSObjectProtocol};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSBundle, NSDate, NSError, NSSet, NSString};
use scribant_client_core::updates::UpdateChannel;
use tauri::{AppHandle, Wry};

use crate::updates::{self, UpdateStatus};

/// Sparkle's error domain, and the code it gives a check that found nothing newer.
const ERROR_DOMAIN: &str = "SUSparkleErrorDomain";
const NO_UPDATE: isize = 1001;

/// `SPUUserUpdateChoice`.
const CHOICE_INSTALL: isize = 1;

/// `SPUUserUpdateStage`.
const STAGE_NOT_DOWNLOADED: isize = 0;
const STAGE_DOWNLOADED: isize = 1;

/// `SPUUpdateCheck` for a check the person did not ask for.
const CHECK_IN_BACKGROUND: isize = 1;

/// The channel this device takes, for the delegate.
static CHANNEL: Mutex<UpdateChannel> = Mutex::new(UpdateChannel::Stable);

/// What installs the release that is ready, now rather than on quit.
enum Pending {
    /// Sparkle's question, asked by the driver: answered with Install.
    Choice(RcBlock<dyn Fn(isize)>),
    /// The block Sparkle gave the delegate for a release downloaded in the background.
    Immediate(RcBlock<dyn Fn()>),
}

/// The updater and the objects it calls, kept on the main thread for the life of the app.
struct Sparkle {
    updater: Retained<AnyObject>,
    _driver: Retained<Driver>,
    _delegate: Retained<Delegate>,
}

thread_local! {
    static SPARKLE: RefCell<Option<Sparkle>> = const { RefCell::new(None) };
    static PENDING: RefCell<Option<Pending>> = const { RefCell::new(None) };
    /// The version of the release Sparkle last offered, for the driver's later steps.
    static FOUND: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Sparkle's two protocols, as they are declared to the Objective-C runtime.
mod protocols {
    #![allow(
        clippy::missing_safety_doc,
        reason = "extern_protocol! drops the Safety section it is given"
    )]

    use objc2::extern_protocol;
    use objc2::runtime::NSObjectProtocol;

    extern_protocol!(
        /// Sparkle's `SPUUserDriver`. The class below implements every method it requires.
        ///
        /// # Safety
        ///
        /// A class implementing it must implement each required method of `SPUUserDriver.h` with
        /// its exact selector and types.
        #[name = "SPUUserDriver"]
        pub(super) unsafe trait SpuUserDriver: NSObjectProtocol {}
    );

    extern_protocol!(
        /// Sparkle's `SPUUpdaterDelegate`, whose methods are all optional.
        ///
        /// # Safety
        ///
        /// Each method a class implements must have the selector and types of
        /// `SPUUpdaterDelegate.h`.
        #[name = "SPUUpdaterDelegate"]
        pub(super) unsafe trait SpuUpdaterDelegate: NSObjectProtocol {}
    );
}

use protocols::{SpuUpdaterDelegate, SpuUserDriver};

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this class does not implement Drop.
    // Sparkle calls a user driver on the main thread only.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ScribantUpdateDriver"]
    struct Driver;

    // SAFETY: NSObjectProtocol's methods are inherited from NSObject, which implements them.
    unsafe impl NSObjectProtocol for Driver {}

    // SAFETY: each method's selector and argument types are those of `SPUUserDriver.h` in the
    // pinned Sparkle: objects as references, blocks as `DynBlock` of their C signature,
    // `NSInteger` as `isize`, `uint64_t` as `u64`, `double` as `f64` and `BOOL` as `Bool`.
    // Sparkle keeps each object alive for the call; a block kept longer is copied first.
    unsafe impl SpuUserDriver for Driver {
        /// Never shown: `Updates.plist` turns automatic checks on, so Sparkle does not ask.
        /// Answered the same way if it does.
        #[unsafe(method(showUpdatePermissionRequest:reply:))]
        fn permission(&self, _request: &AnyObject, reply: &DynBlock<dyn Fn(*mut AnyObject)>) {
            if let Some(response) = permission_response() {
                reply.call((Retained::as_ptr(&response).cast_mut(),));
            }
        }

        #[unsafe(method(showUserInitiatedUpdateCheckWithCancellation:))]
        fn checking(&self, _cancellation: &DynBlock<dyn Fn()>) {
            updates::status(UpdateStatus::Checking);
        }

        /// A newer release: downloaded at once, as with the checks the person did not ask for.
        /// One already installing waits for a restart or for Scribant to quit.
        #[unsafe(method(showUpdateFoundWithAppcastItem:state:reply:))]
        fn found(&self, item: &AnyObject, state: &AnyObject, reply: &DynBlock<dyn Fn(isize)>) {
            let version = display_version(item);
            FOUND.with_borrow_mut(|found| found.clone_from(&version));
            // SAFETY: `stage` is a read-only `SPUUserUpdateStage` (NSInteger) property of the
            // `SPUUserUpdateState` Sparkle passes.
            let stage: isize = unsafe { msg_send![state, stage] };
            match stage {
                STAGE_NOT_DOWNLOADED => {
                    updates::status(UpdateStatus::Downloading {
                        received: 0,
                        total: None,
                    });
                    reply.call((CHOICE_INSTALL,));
                }
                STAGE_DOWNLOADED => {
                    updates::status(UpdateStatus::Preparing);
                    reply.call((CHOICE_INSTALL,));
                }
                _ => {
                    PENDING.set(Some(Pending::Choice(reply.copy())));
                    updates::status(UpdateStatus::Ready { version });
                }
            }
        }

        /// Release notes are not shown; the appcast has none.
        #[unsafe(method(showUpdateReleaseNotesWithDownloadData:))]
        fn release_notes(&self, _data: &AnyObject) {}

        #[unsafe(method(showUpdateReleaseNotesFailedToDownloadWithError:))]
        fn release_notes_failed(&self, _error: &NSError) {}

        #[unsafe(method(showUpdateNotFoundWithError:acknowledgement:))]
        fn not_found(&self, _error: &NSError, acknowledgement: &DynBlock<dyn Fn()>) {
            updates::status(UpdateStatus::UpToDate);
            acknowledgement.call(());
        }

        #[unsafe(method(showUpdaterError:acknowledgement:))]
        fn failed(&self, error: &NSError, acknowledgement: &DynBlock<dyn Fn()>) {
            tracing::warn!(error = %describe(error), "the updater failed");
            updates::status(UpdateStatus::Failed);
            acknowledgement.call(());
        }

        #[unsafe(method(showDownloadInitiatedWithCancellation:))]
        fn downloading(&self, _cancellation: &DynBlock<dyn Fn()>) {
            updates::status(UpdateStatus::Downloading {
                received: 0,
                total: None,
            });
        }

        #[unsafe(method(showDownloadDidReceiveExpectedContentLength:))]
        fn expected(&self, length: u64) {
            updates::expected(length);
        }

        #[unsafe(method(showDownloadDidReceiveDataOfLength:))]
        fn received(&self, length: u64) {
            updates::received(length);
        }

        #[unsafe(method(showDownloadDidStartExtractingUpdate))]
        fn extracting(&self) {
            updates::status(UpdateStatus::Preparing);
        }

        #[unsafe(method(showExtractionReceivedProgress:))]
        fn extraction_progress(&self, _progress: f64) {}

        /// Ready: installed when Scribant quits, or at once if the person restarts.
        #[unsafe(method(showReadyToInstallAndRelaunch:))]
        fn ready(&self, reply: &DynBlock<dyn Fn(isize)>) {
            PENDING.set(Some(Pending::Choice(reply.copy())));
            let version = FOUND.with_borrow(Clone::clone);
            updates::status(UpdateStatus::Ready { version });
        }

        #[unsafe(method(showInstallingUpdateWithApplicationTerminated:retryTerminatingApplication:))]
        fn installing(&self, _terminated: Bool, _retry: &DynBlock<dyn Fn()>) {
            updates::status(UpdateStatus::Installing);
        }

        #[unsafe(method(showUpdateInstalledAndRelaunched:acknowledgement:))]
        fn installed(&self, _relaunched: Bool, acknowledgement: &DynBlock<dyn Fn()>) {
            updates::status(UpdateStatus::Idle);
            acknowledgement.call(());
        }

        /// The end of every session. A step left half-way goes back to waiting; what the
        /// session found (up to date, failed or ready) stays shown. A question Sparkle asked
        /// is withdrawn with it.
        #[unsafe(method(dismissUpdateInstallation))]
        fn dismissed(&self) {
            let withdrawn = PENDING.with_borrow_mut(|pending| {
                if matches!(pending, Some(Pending::Choice(_))) {
                    *pending = None;
                    true
                } else {
                    false
                }
            });
            match updates::view().map(|v| v.status) {
                Some(UpdateStatus::Ready { .. }) if withdrawn => {
                    updates::status(UpdateStatus::Idle);
                }
                Some(
                    UpdateStatus::Checking
                    | UpdateStatus::Downloading { .. }
                    | UpdateStatus::Preparing
                    | UpdateStatus::Installing,
                ) => updates::status(UpdateStatus::Idle),
                _ => {}
            }
            refresh_last_checked_here();
        }
    }
);

define_class!(
    // SAFETY: as for `Driver`. Sparkle calls its delegate on the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ScribantUpdaterDelegate"]
    struct Delegate;

    // SAFETY: NSObjectProtocol's methods are inherited from NSObject, which implements them.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: each method's selector, argument types and return type are those of
    // `SPUUpdaterDelegate.h` in the pinned Sparkle, mapped as for `Driver`. The set returned
    // is autoreleased, as Sparkle expects of a method not named for ownership.
    unsafe impl SpuUpdaterDelegate for Delegate {
        /// The appcast channels this device takes, besides Stable's items, which have none.
        #[unsafe(method_id(allowedChannelsForUpdater:))]
        fn allowed_channels(&self, _updater: &AnyObject) -> Retained<NSSet<NSString>> {
            let channel = CHANNEL.lock().map(|c| *c).unwrap_or_default();
            let names: Vec<Retained<NSString>> = channel
                .appcast_channels()
                .iter()
                .map(|name| NSString::from_str(name))
                .collect();
            NSSet::from_retained_slice(&names)
        }

        /// A release downloaded in the background: it installs when Scribant quits, which
        /// Sparkle sees to; the block installs it now, if the person restarts.
        #[unsafe(method(updater:willInstallUpdateOnQuit:immediateInstallationBlock:))]
        fn will_install_on_quit(
            &self,
            _updater: &AnyObject,
            item: &AnyObject,
            immediate: &DynBlock<dyn Fn()>,
        ) -> Bool {
            PENDING.set(Some(Pending::Immediate(immediate.copy())));
            updates::status(UpdateStatus::Ready {
                version: display_version(item),
            });
            Bool::YES
        }

        /// A check finished. One the person did not ask for tells the driver nothing, so its
        /// result is shown here, unless a release is already ready.
        #[unsafe(method(updater:didFinishUpdateCycleForUpdateCheck:error:))]
        fn finished(&self, _updater: &AnyObject, check: isize, error: Option<&NSError>) {
            refresh_last_checked_here();
            if check != CHECK_IN_BACKGROUND {
                return;
            }
            let quiet = matches!(
                updates::view().map(|v| v.status),
                Some(UpdateStatus::Idle | UpdateStatus::UpToDate | UpdateStatus::Failed)
            );
            match error {
                Some(error) if is_no_update(error) => {
                    if quiet {
                        updates::status(UpdateStatus::UpToDate);
                    }
                }
                Some(error) => {
                    tracing::warn!(error = %describe(error), "a background update check failed");
                    if quiet {
                        updates::status(UpdateStatus::Failed);
                    }
                }
                None => {}
            }
        }
    }
);

impl Driver {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: `init` is NSObject's designated initialiser, called once on a fresh
        // allocation, and the class adds no state of its own to initialise.
        unsafe { msg_send![super(this), init] }
    }
}

impl Delegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: as for `Driver::new`.
        unsafe { msg_send![super(this), init] }
    }
}

/// `SUUpdatePermissionResponse` allowing automatic checks and sending no system profile.
fn permission_response() -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"SUUpdatePermissionResponse")?;
    // SAFETY: `alloc` then the designated initialiser `initWithAutomaticUpdateChecks:
    // sendSystemProfile:`, which takes two BOOLs and returns the initialised object.
    unsafe {
        let allocated: Allocated<AnyObject> = msg_send![class, alloc];
        msg_send![allocated, initWithAutomaticUpdateChecks: Bool::YES, sendSystemProfile: Bool::NO]
    }
}

/// An appcast item's version, as people read it.
fn display_version(item: &AnyObject) -> String {
    // SAFETY: `displayVersionString` is a non-null, read-only NSString property of the
    // `SUAppcastItem` Sparkle passes.
    let version: Retained<NSString> = unsafe { msg_send![item, displayVersionString] };
    version.to_string()
}

fn is_no_update(error: &NSError) -> bool {
    error.code() == NO_UPDATE && error.domain().to_string() == ERROR_DOMAIN
}

fn describe(error: &NSError) -> String {
    format!(
        "{} ({} {})",
        error.localizedDescription(),
        error.domain(),
        error.code()
    )
}

/// This build's number (`CFBundleVersion`), or the package version without a bundle.
pub(crate) fn build_number() -> String {
    NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&NSString::from_str("CFBundleVersion"))
        .and_then(|value| value.downcast::<NSString>().ok())
        .map_or_else(|| env!("CARGO_PKG_VERSION").to_owned(), |v| v.to_string())
}

/// Loads Sparkle and starts the updater on `channel`, if this build has one: whether it did.
/// Called from the app's setup, on the main thread.
pub(crate) fn start(_app: &AppHandle<Wry>, channel: UpdateChannel) -> bool {
    if let Ok(mut current) = CHANNEL.lock() {
        *current = channel;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        tracing::error!("the updater was not started on the main thread");
        return false;
    };
    let bundle = NSBundle::mainBundle();
    let has_feed = bundle
        .objectForInfoDictionaryKey(&NSString::from_str("SUFeedURL"))
        .is_some();
    let framework = bundle
        .privateFrameworksPath()
        .map(|dir| format!("{dir}/Sparkle.framework"));
    let (true, Some(framework)) = (has_feed, framework) else {
        tracing::info!("this build has no updater (one made on a developer's Mac)");
        return false;
    };
    let Some(sparkle) = NSBundle::bundleWithPath(&NSString::from_str(&framework)) else {
        tracing::info!("this build has no updater (no Sparkle.framework)");
        return false;
    };
    // SAFETY: loading runs the framework's initialisers. It is Sparkle, at the version and
    // checksum `scripts/sparkle.sh` pins, inside this signed app; the hardened runtime's
    // library validation refuses it unless it is signed by the same team.
    if !unsafe { sparkle.load() } {
        tracing::error!("Sparkle.framework could not be loaded");
        return false;
    }
    let Some(class) = AnyClass::get(c"SPUUpdater") else {
        tracing::error!("Sparkle.framework has no SPUUpdater");
        return false;
    };

    let driver = Driver::new(mtm);
    let delegate = Delegate::new(mtm);
    // SAFETY: `alloc`, then SPUUpdater's designated initialiser with the main bundle as both
    // the host and the application bundle, and objects implementing `SPUUserDriver` and
    // `SPUUpdaterDelegate`. The updater holds the driver strongly and the delegate weakly;
    // both are kept beside it in `SPARKLE` for the life of the app.
    let updater: Option<Retained<AnyObject>> = unsafe {
        let allocated: Allocated<AnyObject> = msg_send![class, alloc];
        msg_send![
            allocated,
            initWithHostBundle: &*bundle,
            applicationBundle: &*bundle,
            userDriver: &*driver,
            delegate: &*delegate
        ]
    };
    let Some(updater) = updater else {
        tracing::error!("Sparkle's updater could not be made");
        return false;
    };
    // SAFETY: `startUpdater:` takes an `NSError **` and returns whether it started; objc2
    // turns that into a `Result`.
    let started: Result<(), Retained<NSError>> = unsafe { msg_send![&*updater, startUpdater: _] };
    if let Err(error) = started {
        tracing::error!(error = %describe(&error), "Sparkle's updater did not start");
        return false;
    }
    tracing::info!(?channel, "the updater started");
    SPARKLE.set(Some(Sparkle {
        updater,
        _driver: driver,
        _delegate: delegate,
    }));
    true
}

/// Runs `f` with the updater, on the main thread.
fn on_main(app: &AppHandle<Wry>, f: impl FnOnce(&AnyObject) + Send + 'static) {
    if let Err(error) = app.run_on_main_thread(move || {
        SPARKLE.with_borrow(|sparkle| {
            if let Some(sparkle) = sparkle {
                f(&sparkle.updater);
            }
        });
    }) {
        tracing::warn!(%error, "reaching the updater");
    }
}

/// Takes releases from `channel` from now on, and checks it soon.
pub(crate) fn set_channel(app: &AppHandle<Wry>, channel: UpdateChannel) {
    if let Ok(mut current) = CHANNEL.lock() {
        *current = channel;
    }
    on_main(app, |updater| {
        // SAFETY: `resetUpdateCycleAfterShortDelay` and `checkForUpdatesInBackground` take
        // nothing and return nothing; `sessionInProgress` is a read-only BOOL property. All
        // are called on the main thread.
        unsafe {
            let _: () = msg_send![updater, resetUpdateCycleAfterShortDelay];
            let busy: bool = msg_send![updater, sessionInProgress];
            if !busy {
                let _: () = msg_send![updater, checkForUpdatesInBackground];
            }
        }
    });
}

/// Checks for a newer release now, through the driver.
pub(crate) fn check_now(app: &AppHandle<Wry>) {
    on_main(app, |updater| {
        // SAFETY: `canCheckForUpdates` is a read-only BOOL property, and `checkForUpdates`
        // takes nothing and returns nothing; both on the main thread.
        unsafe {
            let can: bool = msg_send![updater, canCheckForUpdates];
            if can {
                let _: () = msg_send![updater, checkForUpdates];
            } else {
                tracing::debug!("an update session is already running");
            }
        }
    });
}

/// Installs the release that is ready and restarts.
pub(crate) fn install_now(app: &AppHandle<Wry>) {
    if let Err(error) = app.run_on_main_thread(|| match PENDING.take() {
        Some(Pending::Choice(reply)) => reply.call((CHOICE_INSTALL,)),
        Some(Pending::Immediate(install)) => install.call(()),
        None => tracing::warn!("no update was ready to install"),
    }) {
        tracing::warn!(%error, "reaching the updater");
    }
}

/// Reads when the appcast was last checked, from the main thread.
pub(crate) fn refresh_last_checked(app: &AppHandle<Wry>) {
    if let Err(error) = app.run_on_main_thread(refresh_last_checked_here) {
        tracing::warn!(%error, "reaching the updater");
    }
}

/// Reads when the appcast was last checked. On the main thread.
fn refresh_last_checked_here() {
    SPARKLE.with_borrow(|sparkle| {
        let Some(sparkle) = sparkle else {
            return;
        };
        // SAFETY: `lastUpdateCheckDate` is a read-only, nullable NSDate property, read on the
        // main thread.
        let date: Option<Retained<NSDate>> =
            unsafe { msg_send![&*sparkle.updater, lastUpdateCheckDate] };
        let millis = date.and_then(|date| {
            let seconds = date.timeIntervalSince1970();
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a time after 1970, in milliseconds, fits in a u64"
            )]
            (seconds.is_finite() && seconds >= 0.0).then_some((seconds * 1000.0) as u64)
        });
        updates::checked_at(millis);
    });
}
