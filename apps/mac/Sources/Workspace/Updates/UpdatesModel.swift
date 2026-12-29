import Foundation
import Observation
import os

/// A release channel (spec 9.5). Each takes the steadier channels' releases too.
public enum UpdateChannel: String, Codable, CaseIterable, Identifiable, Sendable {
    case stable, beta, nightly

    public var id: String { rawValue }
}

/// What the updater is doing.
public enum UpdateStatus: Equatable, Sendable {
    /// Waiting for the next check.
    case idle
    /// Asking the appcast for a newer release.
    case checking
    /// The last check found nothing newer.
    case upToDate
    /// Downloading a release: the bytes so far, and in all once the server has said.
    case downloading(received: UInt64, total: UInt64?)
    /// Unpacking and checking what was downloaded.
    case preparing
    /// A release is ready: it is installed when the app quits, or now with a restart.
    case ready(version: String)
    /// Installing, with the app about to restart.
    case installing
    /// The last check or download failed. The details are in the log.
    case failed

    /// The step alone, for the log.
    var step: String {
        switch self {
        case .idle: "waiting"
        case .checking: "checking"
        case .upToDate: "up to date"
        case .downloading: "downloading"
        case .preparing: "preparing"
        case .ready(let version): "ready: \(version)"
        case .installing: "installing"
        case .failed: "failed"
        }
    }

    /// Whether a check asked for now would do nothing.
    var isBusy: Bool {
        switch self {
        case .checking, .downloading, .preparing, .installing: true
        case .idle, .upToDate, .ready, .failed: false
        }
    }
}

/// How far a release the updater found has come.
public enum UpdateStage: Sendable {
    case notDownloaded, downloaded, installing
}

/// How a check the person did not ask for ended.
public enum UpdateCheckEnd: Sendable {
    /// A release was found, or one is on its way: the updater says the rest.
    case found
    case nothingNewer
    case failed(String)
}

/// What does the updating in a published build (spec 9.5, decision 0050): the app's entry gives
/// the one that drives Sparkle. It shows nothing itself: it tells `UpdatesModel`, which the
/// Settings window shows.
public protocol UpdateEngine: AnyObject {
    /// Starts updating, telling `updates` what happens, if this build updates itself: whether
    /// it does. A build made on a developer's Mac does not.
    func start(telling updates: UpdatesModel) -> Bool
    /// Checks for a newer release now, as the person asked.
    func check()
    /// The channel this Mac takes has changed: the next check, soon, goes by it.
    func channelChanged()
    /// When the appcast was last checked, if ever.
    var lastChecked: Date? { get }
}

/// The updater as the Settings window shows it (spec 9.5): this build's version, the channel
/// this Mac takes, and what the updater is doing. The app checks every six hours, downloads a
/// newer release in the background and installs it when it quits; here the person can choose
/// a channel, check now, or restart to install at once.
///
/// The core keeps the channel and knows which of the appcast's channels come with it; the
/// engine does the updating and says what happens through the methods below.
@Observable
public final class UpdatesModel {
    /// Whether this build updates itself.
    public private(set) var available = false
    /// This build's version, such as `0.2.0-nightly.412`, and its number, which only grows.
    let version: String
    let build: String
    private(set) var channel = UpdateChannel.stable
    /// The appcast's channels this Mac takes, besides Stable's releases, which have none.
    public private(set) var appcastChannels: Set<String> = []
    private(set) var status = UpdateStatus.idle {
        didSet {
            // Each step, once: a download's progress is not a step.
            if status.step != oldValue.step { log.notice("the updater is \(self.status.step, privacy: .public)") }
        }
    }
    private(set) var lastChecked: Date?

    private let engine: (any UpdateEngine)?
    private var core: Core?
    private var started = false
    /// What installs the release that is ready now, rather than when the app quits.
    private var install: Install?
    /// The version of the release the updater last found, for its later steps.
    private var found = ""
    private let log = Logger(subsystem: Bundle.main.bundleIdentifier ?? "workspace", category: "updates")

    private enum Install {
        /// The updater's question, which it may withdraw: answered with Install.
        case answer(() -> Void)
        /// A release downloaded in the background, which installs on quit: this installs it now.
        case now(() -> Void)
    }

    /// What the core says of the channel.
    private struct Taken: Decodable {
        let channel: UpdateChannel
        let appcastChannels: [String]
    }

    public init(engine: (any UpdateEngine)? = nil, bundle: Bundle = .main) {
        self.engine = engine
        version = bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
        build = bundle.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? ""
    }

    /// Reads the channel this Mac takes from the core, and starts the updater on it, once.
    func use(_ core: Core) async {
        self.core = core
        do {
            take(try await core.request("updateSettings"))
        } catch {
            // Stable's releases alone are the safe way to be wrong.
            log.error("the update channel could not be read: \(error.said, privacy: .public)")
        }
        guard !started else { return }
        started = true
        available = engine?.start(telling: self) ?? false
        lastChecked = engine?.lastChecked
    }

    /// Takes releases from `channel` from now on.
    func choose(_ channel: UpdateChannel) async {
        guard available, channel != self.channel, let core else { return }
        do {
            take(try await core.request("setUpdateChannel", ["channel": channel.rawValue]))
            engine?.channelChanged()
        } catch {
            log.error("the update channel could not be kept: \(error.said, privacy: .public)")
        }
    }

    /// Checks for a newer release now.
    func check() {
        guard available, !status.isBusy else { return }
        engine?.check()
    }

    /// Installs the release that is ready, restarting the app.
    func restart() {
        guard case .ready = status, let install else { return }
        self.install = nil
        switch install {
        case .answer(let run), .now(let run): run()
        }
    }

    private func take(_ taken: Taken) {
        channel = taken.channel
        appcastChannels = Set(taken.appcastChannels)
    }

    // MARK: What the updater says

    /// A check the person asked for has begun.
    public func checking() {
        status = .checking
    }

    /// A newer release. One not yet ready is downloaded and prepared at once, as with the
    /// checks the person did not ask for; one already prepared waits for a restart or for the
    /// app to quit. `install` answers the updater's question with Install.
    public func found(version: String, stage: UpdateStage, install: @escaping () -> Void) {
        found = version
        switch stage {
        case .notDownloaded:
            status = .downloading(received: 0, total: nil)
            install()
        case .downloaded:
            status = .preparing
            install()
        case .installing:
            self.install = .answer(install)
            status = .ready(version: version)
        }
    }

    /// The check found nothing newer.
    public func nothingNewer() {
        status = .upToDate
    }

    /// The check or the download failed: `why` is for the log.
    public func failed(_ why: String) {
        log.error("the updater failed: \(why, privacy: .public)")
        status = .failed
    }

    public func downloading() {
        status = .downloading(received: 0, total: nil)
    }

    /// The download holds `bytes` in all.
    public func expected(_ bytes: UInt64) {
        guard case .downloading(let received, _) = status else { return }
        status = .downloading(received: received, total: bytes)
    }

    /// `bytes` more of the download have come.
    public func received(_ bytes: UInt64) {
        guard case .downloading(let received, let total) = status else { return }
        let (sum, overflowed) = received.addingReportingOverflow(bytes)
        status = .downloading(received: overflowed ? .max : sum, total: total)
    }

    public func preparing() {
        status = .preparing
    }

    /// The release is ready: installed when the app quits, or at once if the person restarts,
    /// which `install` does.
    public func ready(install: @escaping () -> Void) {
        self.install = .answer(install)
        status = .ready(version: found)
    }

    /// A release downloaded in the background is ready, and installs when the app quits;
    /// `install` installs it now.
    public func readyOnQuit(version: String, install: @escaping () -> Void) {
        self.install = .now(install)
        status = .ready(version: version)
    }

    public func installing() {
        status = .installing
    }

    public func installed() {
        status = .idle
    }

    /// The end of every session with the updater. A step left half-way goes back to waiting;
    /// what the session found (up to date, failed or ready) stays shown. A question the
    /// updater asked is withdrawn with it.
    public func dismissed() {
        var withdrawn = false
        if case .answer = install {
            install = nil
            withdrawn = true
        }
        switch status {
        case .ready where withdrawn:
            status = .idle
        case .checking, .downloading, .preparing, .installing:
            status = .idle
        case .idle, .upToDate, .ready, .failed:
            break
        }
        lastChecked = engine?.lastChecked
    }

    /// A check the person did not ask for has finished. It tells the updater's other methods
    /// nothing, so its result is shown from here, unless more is already showing.
    public func finishedInBackground(_ end: UpdateCheckEnd) {
        lastChecked = engine?.lastChecked
        let quiet = switch status {
        case .idle, .upToDate, .failed: true
        case .checking, .downloading, .preparing, .ready, .installing: false
        }
        switch end {
        case .found:
            break
        case .nothingNewer:
            if quiet { status = .upToDate }
        case .failed(let why):
            log.error("a background update check failed: \(why, privacy: .public)")
            if quiet { status = .failed }
        }
    }

    /// A check the person asked for has finished: when it was is read again.
    public func finished() {
        lastChecked = engine?.lastChecked
    }
}
