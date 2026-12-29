import Foundation

/// A notification of the user's (spec 8.6, decision 0033), as the core lists them: a private
/// annotation the server made for them, about an object.
struct OrgNotification: Decodable, Equatable, Identifiable {
    let id: String
    /// What it is about.
    let object: String
    /// Why it was made: `mention`, `share`, `message`, `reply`, `activity`, `mail`, `reminder`,
    /// `not_sent`, `app`, or one the app does not know yet.
    let trigger: String
    /// Who caused it, if anyone did.
    let actor: String?
    /// An app's own title and text, for an app's notification.
    let title: String?
    let text: String?
    /// Whether it alerts, or is only listed.
    let alert: Bool
    let read: Bool
    /// Whether some of it is the user's own change, not yet final.
    let pending: Bool
}

/// What a notification is about, from what this Mac holds (the bridge's `notificationAbout`).
struct NotificationAbout: Decodable, Equatable {
    /// Where it is: the nearest of the object and its containers with a name, as a message's
    /// channel (decision 0048: "in Roadmap").
    enum Place: Decodable, Equatable {
        case named(String)
        /// A direct conversation, which has no name to give.
        case direct
        /// None of them has a name, or the Mac does not hold them.
        case nameless

        private enum Keys: String, CodingKey { case kind, name }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: Keys.self)
            switch try container.decode(String.self, forKey: .kind) {
            case "named": self = .named(try container.decode(String.self, forKey: .name))
            case "direct": self = .direct
            default: self = .nameless
            }
        }
    }

    /// The object's own name, if it has one.
    let name: String?
    let place: Place

    static let unknown = NotificationAbout(name: nil, place: .nameless)
}

/// An alert, as the notification centre shows it.
struct AlertText: Equatable {
    /// What happened: "Ada mentioned you".
    let title: String
    /// The org it happened in (decision 0048).
    let subtitle: String
    /// Where, or what: "in Roadmap".
    let body: String
}

/// The words of an alert (decision 0048), chosen as the phone's are for what is pushed to it
/// (`crates/scribant-push-extension`), so that a notification reads the same on both.
enum AlertWords {
    /// The alert for what arrived together: `newest`, and `count` in all. A burst is one alert,
    /// saying how many, with the newest's title under it.
    static func alert(for newest: OrgNotification, count: Int, actor: String?, about: NotificationAbout, org: String) -> AlertText {
        let one = words(for: newest, actor: actor, about: about)
        guard count > 1 else { return AlertText(title: one.title, subtitle: org, body: one.body) }
        return AlertText(title: several(count), subtitle: org, body: one.title)
    }

    static func several(_ count: Int) -> String {
        String(localized: "\(count) new notifications")
    }

    /// One notification's title and body.
    static func words(for notification: OrgNotification, actor: String?, about: NotificationAbout) -> (title: String, body: String) {
        let untitled = String(localized: "Untitled")
        let object = about.name ?? untitled
        // Where it is, under the title. A direct conversation's title says enough.
        let place: String? = switch about.place {
        case .named(let name): name
        case .direct: nil
        case .nameless: untitled
        }
        let inPlace = place.map { String(localized: "in \($0)") } ?? ""
        switch notification.trigger {
        case "mention":
            return (actor.map { String(localized: "\($0) mentioned you") } ?? String(localized: "You were mentioned"), inPlace)
        case "share":
            return (actor.map { String(localized: "\($0) shared something with you") } ?? String(localized: "Something was shared with you"), object)
        case "message":
            return (actor.map { String(localized: "\($0) sent you a message") } ?? String(localized: "You have a new message"), inPlace)
        case "reply":
            return (actor.map { String(localized: "\($0) replied in a thread") } ?? String(localized: "New reply in a thread"), inPlace)
        case "activity":
            return (actor.map { String(localized: "\($0) posted") } ?? String(localized: "New message"), inPlace)
        case "mail":
            return (actor.map { String(localized: "\($0) sent you mail") } ?? String(localized: "You have new mail"), object)
        case "reminder":
            return (String(localized: "Reminder"), object)
        case "not_sent":
            return (
                String(localized: "Your scheduled message wasn’t sent"),
                place.map { String(localized: "It’s still a draft in \($0)") } ?? String(localized: "It’s still a draft")
            )
        case "device_waiting":
            // For those who run the org (spec 5.3, 10.2): the actor is whose device it is.
            return (
                actor.map { String(localized: "\($0)’s new device is waiting for approval") } ?? String(localized: "A new device is waiting for approval"),
                String(localized: "Approve it or turn it down in Admin, under Devices.")
            )
        case "emergency_access":
            // For whoever manages what was opened, and the others who run the org (spec 4.11).
            return (actor.map { String(localized: "\($0) took emergency access") } ?? String(localized: "Someone took emergency access"), object)
        case "emergency_request":
            return (
                actor.map { String(localized: "\($0) asks for emergency access") } ?? String(localized: "Someone asks for emergency access"),
                String(localized: "Approve or refuse it in Admin, under Emergency Access.")
            )
        case "app":
            // An app's own title and text are its own words, shown as they are.
            return (notification.title ?? String(localized: "An app notified you"), notification.text ?? object)
        default:
            return (String(localized: "New notification"), object)
        }
    }
}
