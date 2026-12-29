#if os(macOS)
import AppKit
#else
import UIKit
#endif
import os
import UserNotifications

/// What shows alerts and keeps the count on the Dock's icon: Apple's notification centre in
/// the app, or a stand-in in the tests.
protocol Alerting: AnyObject {
    /// Asks the person, once, whether the app may alert them, badge its icon and play a sound
    /// (decision 0048). Their answer is kept by macOS, in System Settings.
    func authorize()
    /// Shows an alert, under `id`, grouped with the org's others under `group`, the org's
    /// account. A click on it is given to `onOpen` with `notification`, `object` and `group`.
    func post(_ alert: AlertText, id: String, group: String, notification: String, object: String)
    /// The count on the Dock's icon; none at 0.
    func badge(_ count: Int)
    /// Whether the person has turned the app's alerts off in System Settings.
    func turnedOff() async -> Bool
    /// Called with the notification the person clicked, what it is about, and its group: the
    /// org it is in.
    var onOpen: ((_ notification: String, _ object: String, _ group: String) -> Void)? { get set }
}

/// The notification centre (decision 0048): alerts posted through `UNUserNotificationCenter`,
/// which says when one is clicked, and the Dock's count set through it, so that it follows
/// the person's choice in System Settings.
///
/// It is the centre's delegate from before the app has finished launching, so that a click
/// that launched the app is heard. A click heard before the app can open anything waits.
public final class SystemAlerts: NSObject, Alerting {
    /// The app's, when it runs as an app: a process without a bundle, as the tests are, has no
    /// notification centre.
    public static let shared: SystemAlerts? = Bundle.main.bundleURL.pathExtension == "app" ? SystemAlerts() : nil

    private let log = Logger(subsystem: Bundle.main.bundleIdentifier ?? "workspace", category: "notifications")
    private var asked = false
    private var clicked: (notification: String, object: String, group: String)?

    var onOpen: ((_ notification: String, _ object: String, _ group: String) -> Void)? {
        didSet {
            if let clicked, let onOpen {
                self.clicked = nil
                onOpen(clicked.notification, clicked.object, clicked.group)
            }
        }
    }

    /// Becomes the centre's delegate. The app's delegate calls this as the app launches.
    public func attach() {
        UNUserNotificationCenter.current().delegate = self
    }

    func authorize() {
        guard !asked else { return }
        asked = true
        Task {
            do {
                let allowed = try await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .badge, .sound])
                log.info("alerts allowed: \(allowed)")
            } catch {
                log.error("asking to alert: \(error.localizedDescription, privacy: .public)")
            }
        }
    }

    func post(_ alert: AlertText, id: String, group: String, notification: String, object: String) {
        let content = UNMutableNotificationContent()
        content.title = alert.title
        content.subtitle = alert.subtitle
        content.body = alert.body
        content.sound = .default
        content.threadIdentifier = group
        content.userInfo = ["notification": notification, "object": object]
        let request = UNNotificationRequest(identifier: id, content: content, trigger: nil)
        UNUserNotificationCenter.current().add(request) { [log] error in
            if let error { log.error("posting an alert: \(error.localizedDescription, privacy: .public)") }
        }
    }

    func badge(_ count: Int) {
        UNUserNotificationCenter.current().setBadgeCount(count) { [log] error in
            if let error { log.error("setting the Dock's count: \(error.localizedDescription, privacy: .public)") }
        }
    }

    func turnedOff() async -> Bool {
        await UNUserNotificationCenter.current().notificationSettings().authorizationStatus == .denied
    }

    /// Opens the app's own page in the system's notification settings.
    public static func openSystemSettings() {
        #if os(macOS)
        let id = Bundle.main.bundleIdentifier ?? ""
        let page = URL(string: "x-apple.systempreferences:com.apple.Notifications-Settings.extension?id=\(id)")
        #else
        let page = URL(string: UIApplication.openNotificationSettingsURLString)
        #endif
        if let page { Outside.open(page) }
    }

    private func opened(notification: String, object: String, group: String) {
        if let onOpen {
            onOpen(notification, object, group)
        } else {
            clicked = (notification, object, group)
        }
    }
}

extension SystemAlerts: UNUserNotificationCenterDelegate {
    /// An alert is shown even while the app is in front, as it is in the list.
    public nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping @Sendable (UNNotificationPresentationOptions) -> Void
    ) {
        completionHandler([.banner, .list, .sound])
    }

    public nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping @Sendable () -> Void
    ) {
        let content = response.notification.request.content
        if response.actionIdentifier == UNNotificationDefaultActionIdentifier,
           let tapped = Self.tapped(content.userInfo, group: content.threadIdentifier) {
            Task { @MainActor in self.opened(notification: tapped.notification, object: tapped.object, group: tapped.group) }
        }
        completionHandler()
    }

    /// What an alert is for: one posted here says it at the top of its `userInfo`, with its
    /// org as its group; one pushed to an iPhone or iPad carries it under `scribant`, as the
    /// Notification Service Extension wrote it, with its account (decision 0144).
    nonisolated static func tapped(_ info: [AnyHashable: Any], group: String) -> (notification: String, object: String, group: String)? {
        if let pushed = info["scribant"] as? [String: Any] {
            guard let account = pushed["account"] as? String,
                  let notification = pushed["notification"] as? String,
                  let object = pushed["object"] as? String else { return nil }
            return (notification, object, account)
        }
        guard let notification = info["notification"] as? String, let object = info["object"] as? String else { return nil }
        return (notification, object, group)
    }
}
