import Foundation

/// Home with every org on this Mac together (spec 9.4): each org's lists put together by the
/// rules each org's follow (decision 0078), as the other apps put them, each item with its org.
enum HomeTogether {
    /// One org's Home, and what names its people.
    struct Source {
        let org: String
        let overview: HomeOverview
        let names: Names
        let me: Account?
    }

    /// An item, and the org it is in.
    struct Shown: Identifiable, Equatable {
        let org: String
        let item: HomeItem
        var id: String { "\(org)/\(item.id)" }
    }

    /// At most this many cards in "Needs you", across every org as in one.
    static let needsMost = 3
    /// At most this many recent documents, across every org as in one.
    static let documentsMost = 5

    /// What needs the person in any org: approvals, then replies soonest due, then unread
    /// newest; at most three.
    static func needs(_ sources: [Source]) -> [Shown] {
        let keyed = sources.flatMap { source in
            source.overview.needsYou.map { need -> Keyed in
                switch need {
                case .approval(let mail): Keyed(source, HomeWords.mail(mail, names: source.names), first: 0, due: mail.waitingOnMe)
                case .reply(let mail): Keyed(source, HomeWords.mail(mail, names: source.names), first: 1, due: mail.waitingOnMe)
                case .unread(let entry): Keyed(source, HomeWords.conversation(entry, names: source.names, me: source.me), first: 2)
                }
            }
        }
        return Array(ordered(keyed).prefix(needsMost))
    }

    /// The lists that have something in them, each with its rows from every org.
    static func lists(_ sources: [Source]) -> [(list: HomeList, items: [Shown])] {
        HomeModel.lists.compactMap { list in
            let items = items(of: list, in: sources)
            return items.isEmpty ? nil : (list, items)
        }
    }

    static func items(of list: HomeList, in sources: [Source]) -> [Shown] {
        let keyed: [Keyed] = sources.flatMap { source -> [Keyed] in
            let overview = source.overview
            let names = source.names
            switch list {
            case .unread:
                return overview.unread.map { Keyed(source, HomeWords.conversation($0, names: names, me: source.me)) }
            case .waitingOnMe:
                return overview.waitingOnMe.map { Keyed(source, HomeWords.mail($0, names: names), due: $0.waitingOnMe) }
            case .waitingOnOthers:
                return overview.waitingOnOthers.map { Keyed(source, HomeWords.mail($0, names: names), due: $0.waitingOnOthers) }
            case .tickets:
                // The most urgent first, waiting on the customer last, then newest.
                return overview.tickets.map { mail in
                    let urgency = mail.ticket.map { urgencies.firstIndex(of: $0.priority) ?? urgencies.firstIndex(of: "normal") ?? 0 } ?? 0
                    let waiting = mail.ticket?.status == "waiting" ? 1 : 0
                    return Keyed(source, HomeWords.mail(mail, names: names, asTicket: true), first: urgency, second: waiting)
                }
            case .issues:
                // The most severe first, none last, then the most lately changed.
                return overview.issues.map { home in
                    let severity = home.issue.severity.flatMap { severities.firstIndex(of: $0) } ?? severities.count
                    return Keyed(source, HomeWords.issue(home), first: severity)
                }
            case .documents:
                return overview.documents.map { Keyed(source, HomeWords.document($0)) }
            case .starred:
                return overview.starred.map { starred in
                    switch starred {
                    case .conversation(let entry): Keyed(source, HomeWords.conversation(entry, names: names, me: source.me))
                    case .mail(let mail): Keyed(source, HomeWords.mail(mail, names: names))
                    }
                }
            }
        }
        let shown = ordered(keyed)
        return list == .documents ? Array(shown.prefix(documentsMost)) : shown
    }

    private static let urgencies = ["urgent", "high", "normal", "low"]
    private static let severities = ["critical", "high", "medium", "low"]

    /// An item and what orders it: `first`, then `second`, then the soonest due (those due by
    /// no time after them), then the newest (those with no time last).
    private struct Keyed {
        let shown: Shown
        let first: Int
        let second: Int
        let due: Date?

        init(_ source: Source, _ item: HomeItem, first: Int = 0, second: Int = 0, due: String? = nil) {
            shown = Shown(org: source.org, item: item)
            self.first = first
            self.second = second
            self.due = due.flatMap(Core.date)
        }
    }

    /// In order; items the rules cannot tell apart keep the order they came in, each org's
    /// in its own order and the orgs in this Mac's.
    private static func ordered(_ keyed: [Keyed]) -> [Shown] {
        keyed.enumerated().sorted { a, b in
            let (x, y) = (a.element, b.element)
            if x.first != y.first { return x.first < y.first }
            if x.second != y.second { return x.second < y.second }
            switch (x.due, y.due) {
            case (let p?, let q?) where p != q: return p < q
            case (.some, nil): return true
            case (nil, .some): return false
            default: break
            }
            let (p, q) = (x.shown.item.at ?? .distantPast, y.shown.item.at ?? .distantPast)
            if p != q { return p > q }
            return a.offset < b.offset
        }
        .map(\.element.shown)
    }
}
