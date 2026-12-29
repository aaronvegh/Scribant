import Foundation

/// What Issues' places mean (decision 0104): which of a list's issues each view, milestone
/// and component shows, as the core's filter; how a list and a board lay them out; and how
/// an issue's history reads.
enum IssuePlace: Hashable, Codable {
    enum View: String, CaseIterable, Codable {
        case triage, open, mine, unassigned, closed
    }

    case view(View)
    case milestone(String)
    case component(String)

    static let notDone = ["triage", "open", "progress"]
}

/// What narrows a place's issues further: each chosen from a menu, and words to find.
struct IssueNarrowing: Equatable {
    /// A severity, or `none` for those with none set.
    var severity: String?
    var component: String?
    /// A milestone's id, or `none` for those in no milestone.
    var milestone: String?
    var text = ""

    /// The value that finds issues with the field empty.
    static let none = "none"
}

enum IssueRules {
    /// How long an issue fixed stays in a board's Fixed column.
    static let fixedLately: TimeInterval = 14 * 24 * 60 * 60

    /// The filter the core's `issueList` query takes for a place, narrowed. A board's Fixed
    /// column shows what was fixed in the last two weeks, beside what is still to do; a
    /// milestone's shows all it holds.
    static func filter(for place: IssuePlace, _ narrowing: IssueNarrowing = IssueNarrowing(), board: Bool = false, now: Date = .now) -> [String: Any] {
        var filter: [String: Any] = [:]
        switch place {
        case .view(.triage):
            filter["statuses"] = ["triage"]
        case .view(.open):
            filter["statuses"] = ["open", "progress"]
        case .view(.mine):
            filter["statuses"] = IssuePlace.notDone
            filter["assignee"] = "me"
        case .view(.unassigned):
            filter["statuses"] = IssuePlace.notDone
            filter["assignee"] = "none"
        case .view(.closed):
            filter["statuses"] = ["fixed", "wontfix"]
        case .milestone(let id):
            // A milestone shows all its issues, done ones too: its board has a Fixed column.
            filter["milestone"] = id
        case .component(let name):
            filter["statuses"] = IssuePlace.notDone
            filter["component"] = name
        }
        if board, let statuses = filter["statuses"] as? [String], statuses.contains("open") {
            filter["statuses"] = statuses + ["fixed"]
            filter["fixedSince"] = now.addingTimeInterval(-fixedLately).formatted(.iso8601)
        }
        if let severity = narrowing.severity { filter["severity"] = severity }
        if let component = narrowing.component, !place.isComponent { filter["component"] = component }
        if let milestone = narrowing.milestone, !place.isMilestone { filter["milestone"] = milestone }
        let text = narrowing.text.trimmed
        if !text.isEmpty { filter["text"] = text }
        return filter
    }

    /// Whether a place is still one of a list's: its milestone or component is still there.
    static func holds(_ place: IssuePlace, in list: IssueList) -> Bool {
        switch place {
        case .view: true
        case .milestone(let id): list.milestones.contains { $0.id == id }
        case .component(let name): list.components.contains(name)
        }
    }

    /// The statuses a list groups its issues under, in order: what is being worked on first.
    /// Only those it has.
    static func groups(of issues: [IssueSummary]) -> [String] {
        let has = Set(issues.map(\.status))
        return ["triage", "progress", "open", "fixed", "wontfix"].filter(has.contains)
    }

    /// The statuses a board shows as columns: open, in progress and fixed always, with triage
    /// and won't fix only when it has them.
    static func columns(of issues: [IssueSummary]) -> [String] {
        let has = Set(issues.map(\.status))
        return (has.contains("triage") ? ["triage"] : []) + ["open", "progress", "fixed"] + (has.contains("wontfix") ? ["wontfix"] : [])
    }

    /// A key suggested from a list's name: its words' first letters, or the first letters of
    /// its one word, in capitals. A capital, then one to nine capitals or digits.
    static func key(from name: String) -> String {
        let plain = name.folding(options: .diacriticInsensitive, locale: nil).uppercased()
        let words = plain.split { !($0.isASCII && ($0.isLetter || $0.isNumber)) }.map(String.init)
        let initials = words.count > 1 ? words.compactMap(\.first).map(String.init).joined() : String((words.first ?? "").prefix(4))
        let key = String(initials.drop { $0.isNumber }.prefix(10))
        if key.count >= 2 { return key }
        return String(words.joined().drop { $0.isNumber }.prefix(4))
    }

    /// Whether a key may be a list's.
    static func isKey(_ key: String) -> Bool {
        key.wholeMatch(of: /[A-Z][A-Z0-9]{1,9}/) != nil
    }
}

extension IssuePlace {
    var isMilestone: Bool {
        if case .milestone = self { return true }
        return false
    }

    var isComponent: Bool {
        if case .component = self { return true }
        return false
    }
}

/// Something that happened to an issue, as its history says it.
enum IssueEvent: Equatable {
    case filed
    case status(String)
    /// Given to someone, or to nobody.
    case assigned(String?)
    case severity(String?)
    case component(String?)
    /// Put in a milestone, by its id, or taken out of one.
    case milestone(String?)
    case title(String)
    case description

    /// An issue's history as events, oldest first: what each change did, field by field.
    static func events(of changes: [IssueChange]) -> [(event: IssueEvent, at: Date, by: String)] {
        var events: [(IssueEvent, Date, String)] = []
        for change in changes {
            func new(_ field: String) -> (changed: Bool, value: String?) {
                guard case .object(let fields) = change.changes, case .object(let entry)? = fields[field], let value = entry["new"] else { return (false, nil) }
                if case .string(let text) = value, !text.isEmpty { return (true, text) }
                return (true, nil)
            }
            switch change.change {
            case "create":
                events.append((.filed, change.at, change.by))
            case "transition":
                if let status = new("lifecycle_state").value { events.append((.status(status), change.at, change.by)) }
            case "update":
                let assignee = new("assignee")
                if assignee.changed { events.append((.assigned(assignee.value), change.at, change.by)) }
                let severity = new("severity")
                if severity.changed { events.append((.severity(severity.value), change.at, change.by)) }
                let component = new("component")
                if component.changed { events.append((.component(component.value), change.at, change.by)) }
                let milestone = new("milestone")
                if milestone.changed { events.append((.milestone(milestone.value), change.at, change.by)) }
                if let title = new("title").value { events.append((.title(title), change.at, change.by)) }
                if new("description").changed { events.append((.description, change.at, change.by)) }
            default:
                break
            }
        }
        return events.map { (event: $0.0, at: $0.1, by: $0.2) }
    }
}

/// How Issues words what the core tells it.
enum IssueWords {
    /// Why a card dropped on another column kept its status.
    static func cannotMove(_ key: String?) -> String {
        key.map { String(localized: "You can’t change \($0)’s status. Only the list’s editors, and whoever it’s assigned to, can.") }
            ?? String(localized: "You can’t change that issue’s status. Only the list’s editors, and whoever it’s assigned to, can.")
    }

    /// Why an issue changed from the list kept what it had.
    static func cannotChange(_ key: String) -> String {
        String(localized: "You can’t change \(key). Only the list’s editors, and whoever it’s assigned to, can.")
    }

    static func status(_ status: String) -> String {
        switch status {
        case "triage": String(localized: "Triage")
        case "open": String(localized: "Open")
        case "progress": String(localized: "In progress")
        case "fixed": String(localized: "Fixed")
        case "wontfix": String(localized: "Won’t fix")
        default: status
        }
    }

    static func severity(_ severity: String?) -> String {
        switch severity {
        case "low": String(localized: "Low")
        case "medium": String(localized: "Medium")
        case "high": String(localized: "High")
        case "critical": String(localized: "Critical")
        case nil, "none": String(localized: "Not set")
        default: severity ?? ""
        }
    }

    static func view(_ view: IssuePlace.View) -> String {
        switch view {
        case .triage: String(localized: "Needs triage")
        case .open: String(localized: "All open")
        case .mine: String(localized: "Assigned to me")
        case .unassigned: String(localized: "Unassigned")
        case .closed: String(localized: "Closed")
        }
    }

    /// What a place is called, in a list.
    static func title(of place: IssuePlace, in list: IssueList) -> String {
        switch place {
        case .view(let chosen): view(chosen)
        case .milestone(let id): list.milestones.first { $0.id == id }?.name ?? ""
        case .component(let name): name
        }
    }

    /// How many of a list's issues a view holds, to show beside it; nothing for Closed.
    static func count(of view: IssuePlace.View, in list: IssueList) -> Int {
        switch view {
        case .triage: list.counts.triage
        case .open: list.counts.open + list.counts.progress
        case .mine: list.assignedToMe
        case .unassigned: list.unassigned
        case .closed: 0
        }
    }

    /// What an event says, after who did it: "moved it to In progress". `name` names a
    /// person; `milestone` a milestone, by its id.
    static func event(_ event: IssueEvent, by: String, name: (String) -> String, milestone: (String) -> String?) -> String {
        switch event {
        case .filed: String(localized: "filed it")
        case .status(let status): String(localized: "moved it to \(self.status(status))")
        case .assigned(let to?): to == by ? String(localized: "took it") : String(localized: "assigned it to \(name(to))")
        case .assigned(nil): String(localized: "unassigned it")
        case .severity(let severity): String(localized: "set its severity to \(self.severity(severity))")
        case .component(let component?): String(localized: "put it in \(component)")
        case .component(nil): String(localized: "took it out of its component")
        case .milestone(let id?): String(localized: "put it in \(milestone(id) ?? String(localized: "a milestone"))")
        case .milestone(nil): String(localized: "took it out of its milestone")
        case .title(let title): String(localized: "retitled it “\(title)”")
        case .description: String(localized: "changed its description")
        }
    }

    /// How many customers reported an issue, and whether they still wait on it.
    static func reports(_ count: Int, waiting: Int, done: Bool) -> String {
        if !done, waiting > 0 {
            return String(localized: "\(waiting) customers are waiting on this")
        }
        return String(localized: "\(count) customers reported this")
    }

    /// A milestone's day, as its list says it.
    static func due(_ milestone: IssueMilestone) -> String {
        if milestone.closed { return String(localized: "Closed") }
        guard let due = milestone.due, let day = try? Date(due, strategy: .iso8601.year().month().day()) else { return String(localized: "No due date") }
        return String(localized: "Due \(day.formatted(.dateTime.month(.abbreviated).day()))")
    }
}
