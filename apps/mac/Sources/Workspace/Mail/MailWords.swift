import SwiftUI

/// How Mail words what the core tells it.
enum MailWords {
    /// A time in a list: the hour today, then the day, then the date.
    static func short(_ date: Date, now: Date = .now, calendar: Calendar = .current) -> String {
        if calendar.isDate(date, inSameDayAs: now) {
            return date.formatted(date: .omitted, time: .shortened)
        }
        if let yesterday = calendar.date(byAdding: .day, value: -1, to: now), calendar.isDate(date, inSameDayAs: yesterday) {
            return String(localized: "Yesterday")
        }
        if let week = calendar.date(byAdding: .day, value: -6, to: calendar.startOfDay(for: now)), date >= week, date <= now {
            return date.formatted(.dateTime.weekday(.wide))
        }
        if calendar.isDate(date, equalTo: now, toGranularity: .year) {
            return date.formatted(.dateTime.month(.abbreviated).day())
        }
        return date.formatted(.dateTime.year().month(.abbreviated).day())
    }

    /// A time on an item: the day in words when it is near, and the hour.
    static func stamp(_ date: Date, now: Date = .now, calendar: Calendar = .current) -> String {
        let time = date.formatted(date: .omitted, time: .shortened)
        if calendar.isDate(date, inSameDayAs: now) { return String(localized: "Today, \(time)") }
        if let yesterday = calendar.date(byAdding: .day, value: -1, to: now), calendar.isDate(date, inSameDayAs: yesterday) {
            return String(localized: "Yesterday, \(time)")
        }
        let day = calendar.isDate(date, equalTo: now, toGranularity: .year)
            ? date.formatted(.dateTime.weekday(.abbreviated).month(.abbreviated).day())
            : date.formatted(.dateTime.year().month(.abbreviated).day())
        return "\(day), \(time)"
    }

    /// When something is to happen, in a sentence: "tomorrow at 9:00 AM".
    static func when(_ date: Date, now: Date = .now, calendar: Calendar = .current) -> String {
        let time = date.formatted(date: .omitted, time: .shortened)
        if calendar.isDate(date, inSameDayAs: now) { return String(localized: "today at \(time)") }
        if let tomorrow = calendar.date(byAdding: .day, value: 1, to: now), calendar.isDate(date, inSameDayAs: tomorrow) {
            return String(localized: "tomorrow at \(time)")
        }
        let today = calendar.startOfDay(for: now)
        if let week = calendar.date(byAdding: .day, value: 7, to: today), date > now, date < week {
            return String(localized: "\(date.formatted(.dateTime.weekday(.wide))) at \(time)")
        }
        let day = calendar.isDate(date, equalTo: now, toGranularity: .year)
            ? date.formatted(.dateTime.weekday(.abbreviated).month(.abbreviated).day())
            : date.formatted(.dateTime.year().month(.abbreviated).day())
        return String(localized: "\(day) at \(time)")
    }

    /// The same, to begin a line: "Tomorrow at 9:00 AM".
    static func whenTitle(_ date: Date, now: Date = .now, calendar: Calendar = .current) -> String {
        let words = when(date, now: now, calendar: calendar)
        return words.prefix(1).uppercased() + words.dropFirst()
    }

    /// A day something is asked for by.
    static func day(_ date: Date) -> String {
        date.formatted(.dateTime.weekday(.abbreviated).month(.abbreviated).day())
    }

    static func ticketStatus(_ status: String) -> String {
        switch status {
        case "new": String(localized: "New")
        case "open": String(localized: "Open")
        case "waiting": String(localized: "Waiting")
        case "solved": String(localized: "Solved")
        default: status
        }
    }

    static func ticketTone(_ status: String) -> Color {
        switch status {
        case "new": Brand.tint
        case "open": .green
        case "waiting": .orange
        default: .secondary
        }
    }

    static func ticketPriority(_ priority: String) -> String {
        switch priority {
        case "low": String(localized: "Low")
        case "normal": String(localized: "Normal")
        case "high": String(localized: "High")
        case "urgent": String(localized: "Urgent")
        default: priority
        }
    }

    static func ticketView(_ view: TicketView) -> String {
        switch view {
        case .all: String(localized: "All")
        case .mine: String(localized: "Mine")
        case .new: String(localized: "New")
        case .open: String(localized: "Open")
        case .waiting: String(localized: "Waiting")
        case .solved: String(localized: "Solved")
        }
    }

    /// Why mail is held in quarantine, in a row's mark.
    static func held(_ reason: String) -> String {
        switch reason {
        case "spam": String(localized: "Likely spam")
        case "forged": String(localized: "Failed its sender’s checks")
        case "failed": String(localized: "Not checked")
        default: reason
        }
    }

    /// Why mail is held, said in full above it. `domain` is where it says it is from.
    static func heldBecause(_ reason: String, domain: String) -> String {
        switch reason {
        case "spam":
            String(localized: "\(Product.name) held this mail back because it looks like spam. Its links and attachments are turned off until it is released.")
        case "forged":
            String(localized: "\(Product.name) held this mail back because it claims to be from \(domain) but failed that domain’s checks. Its links and attachments are turned off until it is released.")
        default:
            String(localized: "\(Product.name) held this mail back because its sender could not be checked. Its links and attachments are turned off until it is released.")
        }
    }

    /// What one of the gateway's checks found.
    static func check(_ result: String) -> (words: String, symbol: String, tone: Color) {
        switch result {
        case "pass": (String(localized: "passed"), "checkmark", Brand.green)
        case "fail": (String(localized: "failed"), "xmark", Brand.red)
        default: (String(localized: "none"), "minus", .secondary)
        }
    }

    /// A file's size, as Finder words it.
    static func size(_ bytes: Int) -> String {
        ByteCountFormatter.string(fromByteCount: Int64(bytes), countStyle: .file)
    }

    /// What a list is called.
    static func title(of folder: MailFolder, in navigation: MailNavigation) -> String {
        switch folder {
        case .inbox: String(localized: "Inbox")
        case .sent: String(localized: "Sent")
        case .archive: String(localized: "Archive")
        case .trash: String(localized: "Trash")
        case .starred: String(localized: "Starred")
        case .folder(let id): navigation.folders.first { $0.id == id }?.name ?? ""
        case .label(let id): navigation.labels.first { $0.id == id }?.name ?? ""
        }
    }
}
