#if os(macOS)
import AppKit
#else
import UIKit
#endif
import Observation
import os

/// The org's notifications on this Mac (spec 8.6; decisions 0033, 0048, 0145): an alert for
/// what the core says should alert, the count of unread ones on the Dock's icon, and a click
/// on an alert opening what it is about, marked read. It also tells the server whether the
/// person is using this Mac, so that it pushes to their phone while they are away
/// (decision 0144).
///
/// The core decides what alerts: not what arrives with an account's first sync, nor what the
/// person muted, and one alert for whatever arrives together. Here it is only worded.
@Observable
final class NotificationsModel {
    /// How many of the org's notifications are unread: the Dock's count.
    private(set) var unread = 0

    private let alerts: (any Alerting)?
    private let away: Away
    private let log = Logger(subsystem: Bundle.main.bundleIdentifier ?? "workspace", category: "notifications")
    private var core: Core?
    private var account: Account?
    private var names = Names()
    private var watch: String?
    /// The unread notifications last marked read if seen, so that each list is looked at once.
    private var unseen: Set<String> = []
    /// What opens an object in its app's window, once a window has said how.
    private var opens: ((String) async -> Void)?
    /// An object to open, clicked before any window could.
    private var waiting: String?

    init(alerts: (any Alerting)? = SystemAlerts.shared, away: Away = Away()) {
        self.alerts = alerts
        self.away = away
    }

    /// Follows `account`'s notifications through `core`; with no account, stops.
    func use(_ core: Core?, _ account: Account?, names: Names) async {
        guard let core, let account else {
            reset()
            return
        }
        if self.account?.id == account.id, self.core === core {
            self.account = account
            return
        }
        reset()
        self.core = core
        self.account = account
        self.names = names
        // On an iPhone or iPad the person is asked once the org has caught up, as the app
        // registers for push, not as it first opens (decision 0144).
        #if os(macOS)
        alerts?.authorize()
        #endif
        alerts?.onOpen = { [weak self] notification, object, _ in self?.clicked(notification, object) }
        core.onNotified = { [weak self] notified in
            Task { await self?.notified(notified) }
        }
        away.start { [weak core] active in
            Task { try? await core?.perform("setActive", ["active": active]) }
        }
        do {
            let watched = try await core.watch(["kind": "notifications"], as: [OrgNotification].self) { [weak self] in self?.apply($0) }
            watch = watched.id
            apply(watched.first)
        } catch {
            log.error("watching notifications: \(error.said, privacy: .public)")
        }
    }

    /// Says how an object is opened: in a window, by `open`. A window says it as it appears.
    func opensWith(_ open: @escaping (String) async -> Void) {
        opens = open
        if let waiting {
            self.waiting = nil
            Task { await open(waiting) }
        }
    }

    private func reset() {
        if let watch { core?.unwatch(watch) }
        core?.onNotified = nil
        away.stop()
        core = nil
        account = nil
        watch = nil
        unseen = []
        unread = 0
        alerts?.badge(0)
    }

    /// Takes the org's notifications as they now are.
    func apply(_ notifications: [OrgNotification]) {
        unread = notifications.count { !$0.read }
        alerts?.badge(unread)
        // A notification about what the person has already seen is read: one made before
        // reading marked them, or read on a device that did not (decision 0145).
        let now = Set(notifications.filter { !$0.read }.map(\.id))
        if !now.isEmpty, now != unseen, let core {
            Task { try? await core.perform("readSeenNotifications") }
        }
        unseen = now
    }

    /// Words what arrived and shows it.
    private func notified(_ notified: Core.Notified) async {
        guard let core, let account, notified.account == account.id else { return }
        let newest = notified.latest
        let about = (try? await core.request("notificationAbout", ["object": newest.object], as: NotificationAbout.self)) ?? .unknown
        let actor: String? = if let id = newest.actor { await names.resolve(id) } else { nil }
        // The org may have gone while the words were found.
        guard self.account?.id == account.id else { return }
        let alert = AlertWords.alert(for: newest, count: notified.count, actor: actor, about: about, org: account.orgName)
        alerts?.post(alert, id: "\(account.id)/\(newest.id)", group: account.id, notification: newest.id, object: newest.object)
    }

    /// The person clicked an alert: the app comes forward on what it is about, and it is read.
    private func clicked(_ notification: String, _ object: String) {
        #if os(macOS)
        NSApp?.activate()
        #endif
        if let core {
            Task { try? await core.perform("markNotification", ["notification": notification, "read": true]) }
        }
        if let opens {
            Task { await opens(object) }
        } else {
            waiting = object
        }
    }
}
