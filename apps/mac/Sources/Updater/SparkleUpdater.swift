import Foundation
import os
import Sparkle
import Workspace

/// Sparkle, the Mac updater (spec 9.5, decision 0050), as the app's `UpdateEngine`.
///
/// Sparkle shows nothing of its own. This is its user driver, the object it tells what to
/// show, and its delegate: each passes what is happening to `UpdatesModel`, which the Settings
/// window shows, and answers Sparkle as spec 9.5 asks: check automatically, download in the
/// background, install on quit. How often it checks, and the release key every appcast and
/// archive must be signed with, are in the app's `Info.plist` (`Release/Updates.plist`).
///
/// A build with no feed there, such as one made on a developer's Mac, never starts it.
public final class SparkleUpdater: NSObject, UpdateEngine {
    private var updater: SPUUpdater?
    private weak var updates: UpdatesModel?
    private let log = Logger(subsystem: Bundle.main.bundleIdentifier ?? "workspace", category: "updates")

    override public init() {}

    public func start(telling updates: UpdatesModel) -> Bool {
        if updater != nil { return true }
        guard Bundle.main.object(forInfoDictionaryKey: "SUFeedURL") != nil else {
            log.info("this build has no updater (one made on a developer's Mac)")
            return false
        }
        self.updates = updates
        // Sparkle keeps the driver for as long as the updater lives, which is as long as the
        // app does.
        let updater = SPUUpdater(hostBundle: .main, applicationBundle: .main, userDriver: self, delegate: self)
        do {
            try updater.start()
        } catch {
            log.error("Sparkle's updater did not start: \(Self.describe(error), privacy: .public)")
            return false
        }
        self.updater = updater
        log.info("the updater started")
        // Checked at every start, and not only when six hours have passed. While a release waits
        // for the app to quit, Sparkle looks for no other, so the one just installed may be days
        // old. Asked for here, straight after the start, it takes the place of Sparkle's own
        // first check.
        if updater.automaticallyChecksForUpdates { updater.checkForUpdatesInBackground() }
        return true
    }

    public func check() {
        guard let updater else { return }
        if updater.canCheckForUpdates {
            updater.checkForUpdates()
        } else {
            log.debug("an update session is already running")
        }
    }

    public func channelChanged() {
        guard let updater else { return }
        updater.resetUpdateCycleAfterShortDelay()
        if !updater.sessionInProgress {
            updater.checkForUpdatesInBackground()
        }
    }

    public var lastChecked: Date? {
        updater?.lastUpdateCheckDate
    }

    private static func describe(_ error: any Error) -> String {
        let error = error as NSError
        return "\(error.localizedDescription) (\(error.domain) \(error.code))"
    }

    private static func isNothingNewer(_ error: any Error) -> Bool {
        let error = error as NSError
        return error.domain == SUSparkleErrorDomain && error.code == Int(SUError.noUpdateError.rawValue)
    }
}

extension SparkleUpdater: SPUUserDriver {
    /// Never shown: the app's `Info.plist` turns automatic checks on, so Sparkle does not ask.
    /// Answered the same way if it does, and no system profile is sent.
    public func show(_ request: SPUUpdatePermissionRequest, reply: @escaping (SUUpdatePermissionResponse) -> Void) {
        reply(SUUpdatePermissionResponse(automaticUpdateChecks: true, sendSystemProfile: false))
    }

    public func showUserInitiatedUpdateCheck(cancellation: @escaping () -> Void) {
        updates?.checking()
    }

    public func showUpdateFound(with appcastItem: SUAppcastItem, state: SPUUserUpdateState, reply: @escaping (SPUUserUpdateChoice) -> Void) {
        let stage: UpdateStage = switch state.stage {
        case .notDownloaded: .notDownloaded
        case .downloaded: .downloaded
        case .installing: .installing
        @unknown default: .installing
        }
        guard let updates else {
            // Nobody to show it to: what spec 9.5 asks is done all the same.
            reply(.install)
            return
        }
        updates.found(version: appcastItem.displayVersionString, stage: stage) { reply(.install) }
    }

    /// Release notes are not shown; the appcast has none.
    public func showUpdateReleaseNotes(with downloadData: SPUDownloadData) {}

    public func showUpdateReleaseNotesFailedToDownloadWithError(_ error: any Error) {}

    public func showUpdateNotFoundWithError(_ error: any Error, acknowledgement: @escaping () -> Void) {
        updates?.nothingNewer()
        acknowledgement()
    }

    public func showUpdaterError(_ error: any Error, acknowledgement: @escaping () -> Void) {
        updates?.failed(Self.describe(error))
        acknowledgement()
    }

    public func showDownloadInitiated(cancellation: @escaping () -> Void) {
        updates?.downloading()
    }

    public func showDownloadDidReceiveExpectedContentLength(_ expectedContentLength: UInt64) {
        updates?.expected(expectedContentLength)
    }

    public func showDownloadDidReceiveData(ofLength length: UInt64) {
        updates?.received(length)
    }

    public func showDownloadDidStartExtractingUpdate() {
        updates?.preparing()
    }

    public func showExtractionReceivedProgress(_ progress: Double) {}

    /// Ready: installed when the app quits, or at once if the person restarts.
    public func showReady(toInstallAndRelaunch reply: @escaping (SPUUserUpdateChoice) -> Void) {
        updates?.ready { reply(.install) }
    }

    public func showInstallingUpdate(withApplicationTerminated applicationTerminated: Bool, retryTerminatingApplication: @escaping () -> Void) {
        updates?.installing()
    }

    public func showUpdateInstalledAndRelaunched(_ relaunched: Bool, acknowledgement: @escaping () -> Void) {
        updates?.installed()
        acknowledgement()
    }

    public func dismissUpdateInstallation() {
        updates?.dismissed()
    }
}

extension SparkleUpdater: SPUUpdaterDelegate {
    /// The appcast's channels this Mac takes, besides Stable's releases, which have none.
    public func allowedChannels(for updater: SPUUpdater) -> Set<String> {
        updates?.appcastChannels ?? []
    }

    /// A release downloaded in the background: it installs when the app quits, which Sparkle
    /// sees to; the handler installs it now, if the person restarts.
    public func updater(_ updater: SPUUpdater, willInstallUpdateOnQuit item: SUAppcastItem, immediateInstallationBlock immediateInstallHandler: @escaping () -> Void) -> Bool {
        guard let updates else { return false }
        updates.readyOnQuit(version: item.displayVersionString, install: immediateInstallHandler)
        return true
    }

    /// A check finished. One the person did not ask for tells the driver nothing, so its
    /// result is passed on from here.
    public func updater(_ updater: SPUUpdater, didFinishUpdateCycleFor updateCheck: SPUUpdateCheck, error: (any Error)?) {
        guard updateCheck == .updatesInBackground else {
            updates?.finished()
            return
        }
        if let error {
            updates?.finishedInBackground(Self.isNothingNewer(error) ? .nothingNewer : .failed(Self.describe(error)))
        } else {
            updates?.finishedInBackground(.found)
        }
    }
}
