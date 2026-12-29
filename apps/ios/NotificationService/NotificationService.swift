// The Notification Service Extension (spec 5.10, decision 0144).
//
// A push names only a device ("a") and a notification ("n"). Woken with it, the extension asks
// the Rust core to sign in as that device, fetch the notification and word its alert, from the
// app's own Fluent messages, and shows it: what happened, in which org, and where. It sets the
// badge to the unread notifications of every account on the phone, and keeps in the alert what
// a tap on it opens, which the app reads (SystemAlerts). If the fetch has not finished when iOS
// calls time, it shows "New activity in" and the org's name, worded before the fetch began.
import ScribantPush
import Foundation
import UserNotifications

// Unchecked: what iOS's deadline and the fetch share is read and written only under `lock`.
final class NotificationService: UNNotificationServiceExtension, @unchecked Sendable {
    /// The App Group the app and the extension share, for each account's unread count, which
    /// the app keeps under "unread." and its device (OrgAlerts).
    static let appGroup = "group.com.innoveghtive.coldline"

    private let lock = NSLock()
    private var handler: ((UNNotificationContent) -> Void)?
    /// What is shown: the fallback, until the fetch words it.
    private var content: UNMutableNotificationContent?

    override func didReceive(_ request: UNNotificationRequest, withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void) {
        guard let content = request.content.mutableCopy() as? UNMutableNotificationContent,
              let device = content.userInfo["a"] as? String,
              let notification = content.userInfo["n"] as? String else {
            contentHandler(request.content)
            return
        }
        let group = Self.keychainGroup()
        content.body = Self.fallback(device: device, group: group)
        lock.withLock {
            handler = contentHandler
            self.content = content
        }
        DispatchQueue.global(qos: .userInitiated).async {
            self.finish(Self.alert(device: device, notification: notification, group: group), device: device)
        }
    }

    override func serviceExtensionTimeWillExpire() {
        finish(nil, device: "")
    }

    /// Shows the alert worded, or the fallback without one, once: whichever of the fetch and
    /// iOS's deadline comes first.
    private func finish(_ alert: Alert?, device: String) {
        let (handler, content) = lock.withLock {
            defer {
                self.handler = nil
                self.content = nil
            }
            return (self.handler, self.content)
        }
        guard let handler, let content else { return }
        if let alert {
            content.title = alert.title
            content.subtitle = alert.subtitle
            content.body = alert.body
            content.threadIdentifier = alert.account
            content.userInfo["scribant"] = [
                "account": alert.account,
                "notification": alert.notification,
                "object": alert.object,
            ]
            // A badge of 0 tells iOS nothing is unread, and it clears every notification of the
            // app, this one among them. The one being shown is unread, so a 0 is a count gone
            // wrong, such as from a server that sends none: the badge is left as it was.
            let badge = Self.badge(device: device, unread: alert.unread)
            if badge > 0 {
                content.badge = NSNumber(value: badge)
            }
        }
        handler(content)
    }

    /// The keychain group the app shares, as the build wrote it with the team's prefix. Without
    /// one, as in a build that is not signed, none.
    static func keychainGroup() -> String {
        let group = Bundle.main.object(forInfoDictionaryKey: "ScribantKeychainGroup") as? String ?? ""
        return group.hasPrefix("com.") ? "" : group
    }

    struct Alert: Decodable {
        let title: String
        let subtitle: String
        let body: String
        let unread: UInt32
        let account: String
        let notification: String
        let object: String
    }

    private struct Answer: Decodable {
        let alert: Alert?
        let error: String?
    }

    /// The alert the Rust core worded, or none if it could not fetch it.
    static func alert(device: String, notification: String, group: String) -> Alert? {
        guard let text = scribant_push_alert(device, notification, group) else { return nil }
        defer { scribant_push_free(text) }
        let answer = try? JSONDecoder().decode(Answer.self, from: Data(String(cString: text).utf8))
        if let error = answer?.error {
            NSLog("push: %@", error)
        }
        return answer?.alert
    }

    static func fallback(device: String, group: String) -> String {
        guard let text = scribant_push_fallback(device, group) else { return "" }
        defer { scribant_push_free(text) }
        return String(cString: text)
    }

    /// The badge: this account's unread count, just fetched, with the others' as the app last
    /// kept them.
    static func badge(device: String, unread: UInt32) -> Int {
        guard let shared = UserDefaults(suiteName: appGroup) else { return Int(unread) }
        shared.set(Int(unread), forKey: "unread.\(device)")
        return shared.dictionaryRepresentation()
            .filter { $0.key.hasPrefix("unread.") }
            .compactMap { $0.value as? Int }
            .reduce(0, +)
    }
}
