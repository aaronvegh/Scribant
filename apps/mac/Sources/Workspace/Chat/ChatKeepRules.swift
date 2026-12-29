import Foundation

/// The rules of what is kept for later, sent later, and of a channel's people, apart from how
/// they look: the times offered, what is said of them, and who is listed in a channel.
extension ChatRules {
    /// A time being chosen in the time sheet: to send what is written later, or to be
    /// reminded of a message.
    enum TimeChoice: Identifiable, Equatable {
        case sendLater(target: String)
        case remind(message: String)

        var id: String {
            switch self {
            case .sendLater(let target): "send-\(target)"
            case .remind(let message): "remind-\(message)"
            }
        }
    }

    /// The furthest Chat sends a message or a reminder: a year ahead. The server allows a day
    /// more, for clocks that differ.
    static func furthest(from now: Date = .now) -> Date {
        now.addingTimeInterval(365 * 24 * 60 * 60)
    }

    /// The times offered for sending later: tomorrow morning, and Monday morning when that
    /// is another day (as Mail offers).
    static func laterTimes(now: Date = .now, calendar: Calendar = .current) -> [Date] {
        MailWriting.laterTimes(now: now, calendar: calendar)
    }

    /// A time offered for a reminder, and what the menu calls it.
    struct Offered: Equatable, Hashable {
        let title: String
        let time: Date
    }

    /// The times offered for a reminder: in twenty minutes, in an hour, tomorrow morning, and
    /// next week on Monday morning.
    static func reminderTimes(now: Date = .now, calendar: Calendar = .current) -> [Offered] {
        var offered = [
            Offered(title: String(localized: "In 20 Minutes"), time: now.addingTimeInterval(20 * 60)),
            Offered(title: String(localized: "In 1 Hour"), time: now.addingTimeInterval(60 * 60)),
        ]
        let today = calendar.startOfDay(for: now)
        if let tomorrow = calendar.date(byAdding: .day, value: 1, to: today).flatMap({ calendar.date(bySettingHour: 9, minute: 0, second: 0, of: $0) }) {
            offered.append(Offered(title: MailWords.whenTitle(tomorrow, now: now, calendar: calendar), time: tomorrow))
            if let monday = calendar.nextDate(after: tomorrow, matching: DateComponents(hour: 9, minute: 0, weekday: 2), matchingPolicy: .nextTime) {
                offered.append(Offered(title: String(localized: "Next Week"), time: monday))
            }
        }
        return offered
    }

    /// When a scheduled message goes: "Sends tomorrow at 9:00 AM".
    static func sends(_ time: Date, now: Date = .now, calendar: Calendar = .current) -> String {
        String(localized: "Sends \(MailWords.when(time, now: now, calendar: calendar))")
    }

    /// The mark on a message the user is to be reminded of: "Reminder tomorrow at 9:00 AM".
    static func reminder(_ time: Date, now: Date = .now, calendar: Calendar = .current) -> String {
        String(localized: "Reminder \(MailWords.when(time, now: now, calendar: calendar))")
    }

    /// Who is writing, under the messages: one, two, or several of them.
    static func typing(_ names: [String]) -> String? {
        switch names.count {
        case 0: nil
        case 1: String(localized: "\(names[0]) is typing…")
        case 2: String(localized: "\(names[0]) and \(names[1]) are typing…")
        default: String(localized: "Several people are typing…")
        }
    }

    /// What Saved holds, under its title: "2 reminders, 4 saved".
    static func savedSummary(_ saved: SavedMessages) -> String {
        let reminders = saved.reminders.count
        let kept = saved.saved.count
        switch (reminders, kept) {
        case (0, 0): return String(localized: "Nothing saved")
        case (0, _): return String(localized: "\(kept) saved")
        case (_, 0): return String(localized: "\(reminders) reminders")
        default:
            let first = String(localized: "\(reminders) reminders")
            return String(localized: "\(first), \(kept) saved")
        }
    }

    /// A link to a message, as rich text writes one: following it lands on the message.
    static func link(to message: String) -> String {
        "coldline:\(message)"
    }

    /// A channel's name as typed, as it is kept: without a "#" in front, or space around it.
    static func channelName(_ typed: String) -> String {
        var name = typed.trimmed
        while name.hasPrefix("#") { name.removeFirst() }
        return name.trimmed
    }

    /// Whether another channel in a space the person can see already has a name, whatever its
    /// case: the server refuses it (POL-4).
    static func nameTaken(_ typed: String, in space: String, among channels: [DirectoryPlace], except: String? = nil) -> Bool {
        let wanted = channelName(typed).lowercased()
        return !wanted.isEmpty && channels.contains {
            $0.parent == space && $0.id != except && $0.typeName == channelType && $0.name.trimmed.lowercased() == wanted
        }
    }

    static let channelType = "coldline.chat.channel"

    // MARK: A channel's people

    /// The roles that run a channel: its managers and owners.
    static let managing: Set<String> = ["coldline.manager", "coldline.owner"]
    static let poster = "coldline.chat.poster"

    /// Someone listed among a channel's people, or a group added to it.
    struct Member: Equatable, Identifiable {
        enum Note: Equatable {
            case you, manager, group
        }

        let id: String
        let note: Note?
    }

    /// Who a channel's people are: those added to a private channel, and in any other the
    /// people who joined (decision 0062). Grants are the server's and come only online, so a
    /// private channel offline lists the people who joined it. The user is first, then the
    /// others by name; groups last.
    static func members(kind: String, joined: [String], grants: [Grant]?, me: String, isGroup: (String) -> Bool, name: (String) -> String) -> [Member] {
        let added = (grants ?? []).filter { $0.field == nil && $0.role != poster }.map(\.principal)
        let ids = kind == "private" && grants != nil ? added : joined
        let managers = Set((grants ?? []).filter { $0.field == nil && managing.contains($0.role) }.map(\.principal))
        var seen = Set<String>()
        let unique = ids.filter { seen.insert($0).inserted }
        let groups = unique.filter(isGroup).sorted { name($0).localizedStandardCompare(name($1)) == .orderedAscending }
        let people = unique.filter { !isGroup($0) && $0 != me }.sorted { name($0).localizedStandardCompare(name($1)) == .orderedAscending }
        let mine = unique.contains(me) ? [Member(id: me, note: .you)] : []
        return mine
            + people.map { Member(id: $0, note: managers.contains($0) ? .manager : nil) }
            + groups.map { Member(id: $0, note: .group) }
    }

    /// Who posts in an announcement channel: those named posters.
    static func posters(_ grants: [Grant]?) -> [String] {
        var seen = Set<String>()
        return (grants ?? []).filter { $0.field == nil && $0.role == poster }.map(\.principal).filter { seen.insert($0).inserted }
    }
}
