#if os(macOS)
import AppKit
#else
import UIKit
#endif
import Observation

/// An org whose account has gone from this Mac in a way the person is told of, and what is
/// still known of it.
struct OrgGone: Equatable, Identifiable {
    enum Why: Equatable {
        /// The org turned this Mac down while it waited to be approved (spec 5.3, 10.2).
        case turnedDown
        /// It was a demo, and its time came (decision 0198).
        case demoEnded
    }

    /// The account's id, which the org's windows were opened with.
    let id: String
    /// The org's name.
    let org: String
    /// The name this Mac asked to join with.
    let device: String
    var why = Why.turnedDown
}

/// The app's one core, and the orgs this Mac has joined (spec 9.4): a separate account for
/// each, each with its own store and connection. Each of the app's windows shows one org's,
/// or joining when there is no org yet.
@Observable
final class Session {
    enum State: Equatable {
        /// The core is starting.
        case starting
        /// It could not start; why.
        case failed(String)
        /// This Mac holds no org: joining is shown.
        case joining
        /// This Mac is in one org or more: `orgs`.
        case ready
    }

    private(set) var state = State.starting
    /// Every org on this Mac, in the order the core lists them.
    private(set) var orgs: [Org] = []
    /// The orgs that turned this Mac down while it waited to be approved, and the demos that
    /// ended, until the person has been told of each: their accounts have gone.
    private(set) var gone: [OrgGone] = []
    /// The core, about no account: joining, and the updater, ask it.
    private(set) var core: Core?
    /// The app's updater, as Settings shows it. It belongs to this Mac, not to an org.
    let updates: UpdatesModel
    /// Every org's alerts, through the one notification centre, and the Dock's count.
    let alerts: OrgAlerts
    /// An invitation's link opened from outside the app, until joining takes it.
    var link: Invitation?
    /// An invitation's link was opened while this Mac is in an org: the window to add one
    /// should open, with the link.
    var addingFromLink = false

    private let settings: Settings
    private let defaults: UserDefaults
    /// The orgs in `gone` whose page has been brought forward.
    @ObservationIgnored private var brought: Set<String> = []
    /// Where the org whose window was last in front is remembered.
    static let frontKey = "frontOrg"
    /// Where the name this Mac joined each org with is kept while it waits to be approved,
    /// by the account's id: the account itself does not hold it.
    static let joinedAsKey = "joinedAs"

    init(settings: Settings = .fromEnvironment(), updates: UpdatesModel = UpdatesModel(), alerts: OrgAlerts = OrgAlerts(), defaults: UserDefaults = .standard) {
        self.settings = settings
        self.updates = updates
        self.alerts = alerts
        self.defaults = defaults
        // The core is stopped as the app quits, whichever windows are open, so that each
        // account's store is closed.
        #if os(macOS)
        let quitting = NSApplication.willTerminateNotification
        #else
        let quitting = UIApplication.willTerminateNotification
        #endif
        NotificationCenter.default.addObserver(forName: quitting, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.stop() }
        }
    }

    /// The org with this id, if it is on this Mac.
    func org(_ id: String?) -> Org? {
        guard let id else { return nil }
        return orgs.first { $0.id == id }
    }

    /// The orgs this Mac has been let into: every one but those it waits to be approved for,
    /// of which it holds nothing.
    var entered: [Org] {
        orgs.filter { !$0.waiting }
    }

    /// The org whose window was last in front, or the first, while there is one. One this
    /// Mac waits to be approved for is in front only when it is in no other.
    var front: Org? {
        let entered = entered
        return entered.first { $0.id == defaults.string(forKey: Self.frontKey) } ?? entered.first ?? orgs.first
    }

    /// An org's window came in front: its org is the one the app opens next.
    func cameForward(_ org: Org) {
        guard !org.waiting else { return }
        defaults.set(org.id, forKey: Self.frontKey)
    }

    /// The name this Mac asked to join `org` with, which the org's Owners and Admins see while
    /// it waits; this Mac's own name if that was not kept.
    func deviceName(in org: Org) -> String {
        joinedAs[org.id] ?? JoinModel.thisDevice
    }

    private var joinedAs: [String: String] {
        get { defaults.dictionary(forKey: Self.joinedAsKey) as? [String: String] ?? [:] }
        set {
            if newValue.isEmpty {
                defaults.removeObject(forKey: Self.joinedAsKey)
            } else {
                defaults.set(newValue, forKey: Self.joinedAsKey)
            }
        }
    }

    /// Starts the core, once, and finds the orgs this Mac has joined.
    func start() async {
        guard core == nil, state == .starting else { return }
        Files.clearOpened()
        do {
            try FileManager.default.createDirectory(at: settings.dataDirectory, withIntermediateDirectories: true)
            let core = try Core(dataDirectory: settings.dataDirectory, keys: settings.keys)
            self.core = core
            core.onAccountChange = { [weak self] id in
                Task { await self?.readAccount(id) }
            }
            core.onAccountRemoved = { [weak self] id, reason in
                Task { await self?.left(id, because: reason) }
            }
            // The updater starts with the core, which keeps its channel, whether or not this
            // Mac is in an org yet.
            await updates.use(core)
            let accounts: [Account] = try await core.request("accounts")
            for account in accounts {
                add(account)
            }
            state = orgs.isEmpty ? .joining : .ready
        } catch {
            state = .failed(error.said)
        }
    }

    /// Stops the core, which closes each account's store.
    func stop() {
        core?.stop()
        core = nil
    }

    /// This Mac has joined an org, with the name `deviceName`: it is shown, and the org it is.
    /// Where the org approves each new device, it has only asked to join, and waits.
    @discardableResult
    func joined(_ account: Account, as deviceName: String? = nil) -> Org? {
        link = nil
        if account.waiting, let deviceName { joinedAs[account.id] = deviceName }
        let org = add(account)
        state = .ready
        if let org { cameForward(org) }
        return org
    }

    @discardableResult
    private func add(_ account: Account) -> Org? {
        if let known = org(account.id) {
            known.took(account)
            return known
        }
        guard let core else { return nil }
        let org = Org(account: account, core: core.about(account.id), notifications: NotificationsModel(alerts: alerts.of(account.id, device: account.device)))
        orgs.append(org)
        Task { await org.start() }
        return org
    }

    /// Takes an org off this Mac, with its data and its key (spec 5.11). The device stays
    /// enrolled until it is signed out from another device, or by an admin.
    func remove(_ org: Org) async throws {
        guard let core else { return }
        try await core.perform("remove", ["account": org.id])
        await left(org.id, because: "removed")
    }

    /// Takes back this Mac's request to join an org that has not approved it yet (spec 5.3):
    /// the org removes it from its devices, and the account goes from here. Nothing changes
    /// if the server cannot be reached.
    func withdraw(_ org: Org) async throws {
        try await org.core.withdrawRequest()
        await left(org.id, because: "withdrawn")
    }

    /// The person has read why an org has gone.
    func told(_ turnedDown: OrgGone) {
        gone.removeAll { $0.id == turnedDown.id }
        brought.remove(turnedDown.id)
    }

    /// An org that has gone, for a window in front to bring the page that says so
    /// forward: each is given once, so the page comes forward once.
    func goneToShow() -> OrgGone? {
        guard let next = gone.first(where: { !brought.contains($0.id) }) else { return nil }
        brought.insert(next.id)
        return next
    }

    /// Takes a link the system opened the app with. Only an invitation's link is kept
    /// (decision 0136); it holds a code, so it is never logged. While this Mac is in an org,
    /// it is for the window that adds one.
    func open(_ url: URL) async {
        guard let core, let invitation = try? await core.readLink(url.absoluteString) else { return }
        link = invitation
        if state == .ready { addingFromLink = true }
    }

    private func readAccount(_ id: String) async {
        guard let org = org(id), let account: Account = try? await org.core.request("account") else { return }
        org.took(account)
        // Approved: the name it asked with is the org's to say from now on.
        if !org.waiting, joinedAs[id] != nil { joinedAs[id] = nil }
    }

    /// An account left this Mac, and why: `removed` here, `revoked` by the server, `turnedDown`
    /// by an org that approves each new device, its request to join `withdrawn` here, or
    /// `demoEnded` once a demo's time came. Its data is gone. One turned down, and a demo that
    /// ended, are kept to tell the person of; one the person withdrew they know of.
    func left(_ id: String, because reason: String?) async {
        guard let org = org(id) else { return }
        if reason == "turnedDown" {
            gone.append(OrgGone(id: id, org: org.name, device: deviceName(in: org)))
        }
        if reason == "demoEnded" {
            gone.append(OrgGone(id: id, org: org.name, device: deviceName(in: org), why: .demoEnded))
        }
        if joinedAs[id] != nil { joinedAs[id] = nil }
        orgs.removeAll { $0.id == id }
        alerts.forget(id)
        if defaults.string(forKey: Self.frontKey) == id { defaults.removeObject(forKey: Self.frontKey) }
        if orgs.isEmpty { state = .joining }
        await org.stop()
    }
}
