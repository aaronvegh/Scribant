import Foundation

/// Every org's alerts through the one notification centre (spec 9.4): each org posts its own,
/// grouped under it; the Dock's count is the sum of every org's unread notifications; and a
/// click goes to the org whose alert it was.
///
/// On an iPhone or iPad each org's count is also kept in the App Group, by its device, for the
/// Notification Service Extension: a push names only the device, and the badge the extension
/// sets is every org's count, its own just fetched (spec 5.10, decision 0144).
final class OrgAlerts {
    /// The App Group the app and the Notification Service Extension share.
    static let appGroup = "group.com.innoveghtive.coldline"
    /// What each org's count is kept under there: this, then its device.
    static let unreadKey = "unread."

    private let centre: (any Alerting)?
    /// Where the counts are kept for the extension: the App Group on an iPhone or iPad, none
    /// on the Mac.
    private let shared: UserDefaults?
    private var counts: [String: Int] = [:]
    private var devices: [String: String] = [:]
    private var opens: [String: (String, String) -> Void] = [:]
    /// A click for an org whose model has not said yet how it opens one.
    private var waiting: [String: (notification: String, object: String)] = [:]

    init(centre: (any Alerting)? = SystemAlerts.shared, shared: UserDefaults? = OrgAlerts.extensionShares) {
        self.centre = centre
        self.shared = shared
        centre?.onOpen = { [weak self] notification, object, group in
            self?.clicked(notification, object, org: group)
        }
    }

    /// The App Group's defaults, where the app runs on an iPhone or iPad as an app.
    static var extensionShares: UserDefaults? {
        #if os(iOS)
        SystemAlerts.shared == nil ? nil : UserDefaults(suiteName: appGroup)
        #else
        nil
        #endif
    }

    /// What one org's notifications post through. `device` is this device's id in the org.
    func of(_ org: String, device: String = "") -> any Alerting {
        devices[org] = device
        return Alerts(org: org, all: self)
    }

    /// The org left this Mac: its count goes, and nothing of it is opened.
    func forget(_ org: String) {
        counts[org] = nil
        devices[org] = nil
        opens[org] = nil
        waiting[org] = nil
        centre?.badge(total)
        share()
    }

    /// The Dock's count: every org's unread notifications.
    var total: Int {
        counts.values.reduce(0, +)
    }

    private func clicked(_ notification: String, _ object: String, org: String) {
        if let open = opens[org] {
            open(notification, object)
        } else {
            waiting[org] = (notification, object)
        }
    }

    fileprivate func count(_ count: Int, of org: String) {
        counts[org] = count
        centre?.badge(total)
        share()
    }

    /// Keeps each org's count for the extension under its device, and forgets those of devices
    /// no longer here.
    private func share() {
        guard let shared else { return }
        var keep: [String: Int] = [:]
        for (org, count) in counts {
            if let device = devices[org], !device.isEmpty { keep[Self.unreadKey + device] = count }
        }
        for key in shared.dictionaryRepresentation().keys where key.hasPrefix(Self.unreadKey) && keep[key] == nil {
            shared.removeObject(forKey: key)
        }
        for (key, count) in keep where shared.object(forKey: key) as? Int != count {
            shared.set(count, forKey: key)
        }
    }

    fileprivate func opens(_ open: ((String, String) -> Void)?, for org: String) {
        opens[org] = open
        if let open, let clicked = waiting.removeValue(forKey: org) {
            open(clicked.notification, clicked.object)
        }
    }

    fileprivate func authorize() {
        centre?.authorize()
    }

    fileprivate func post(_ alert: AlertText, id: String, group: String, notification: String, object: String) {
        centre?.post(alert, id: id, group: group, notification: notification, object: object)
    }

    fileprivate func turnedOff() async -> Bool {
        await centre?.turnedOff() ?? false
    }

    /// One org's part of the centre.
    private final class Alerts: Alerting {
        let org: String
        let all: OrgAlerts

        init(org: String, all: OrgAlerts) {
            self.org = org
            self.all = all
        }

        var onOpen: ((String, String, String) -> Void)? {
            didSet {
                all.opens(onOpen.map { open in { open($0, $1, self.org) } }, for: org)
            }
        }

        func authorize() { all.authorize() }

        func post(_ alert: AlertText, id: String, group: String, notification: String, object: String) {
            // Grouped under its org, whatever the model asked: a click finds the org by it.
            all.post(alert, id: id, group: org, notification: notification, object: object)
        }

        func badge(_ count: Int) { all.count(count, of: org) }

        func turnedOff() async -> Bool { await all.turnedOff() }
    }
}
