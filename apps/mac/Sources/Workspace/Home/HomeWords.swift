import Foundation

/// How Home says what the core tells it (decisions 0078, 0103, 0113).
enum HomeWords {
    /// The greeting for the time of day, by the person's first name once it is known.
    static func greeting(at date: Date = .now, name: String, calendar: Calendar = .current) -> String {
        let hour = calendar.component(.hour, from: date)
        let first = name.split(separator: " ").first.map(String.init) ?? ""
        switch (hour, first.isEmpty) {
        case (..<12, true): return String(localized: "Good morning.")
        case (..<12, false): return String(localized: "Good morning, \(first).")
        case (..<18, true): return String(localized: "Good afternoon.")
        case (..<18, false): return String(localized: "Good afternoon, \(first).")
        case (_, true): return String(localized: "Good evening.")
        case (_, false): return String(localized: "Good evening, \(first).")
        }
    }

    /// Under the greeting: how much needs the person.
    static func summary(needs: Int, loaded: Bool) -> String {
        guard loaded else { return String(localized: "Loading what needs you…") }
        switch needs {
        case 0: return String(localized: "Nothing needs you right now.")
        case 1: return String(localized: "One thing needs you. Here’s where to start.")
        default: return String(localized: "\(needs) things need you. Here’s where to start.")
        }
    }

    static func title(of list: HomeList) -> String {
        switch list {
        case .unread: String(localized: "Unread")
        case .waitingOnMe: String(localized: "Waiting on me")
        case .tickets: String(localized: "Your tickets")
        case .issues: String(localized: "Your issues")
        case .waitingOnOthers: String(localized: "Waiting on others")
        case .documents: String(localized: "Recent documents")
        case .starred: String(localized: "Starred")
        }
    }

    /// A list's items, as rows. Lists of apps that are not built are left out by the caller.
    static func items(of list: HomeList, in overview: HomeOverview, names: Names, me: Account?) -> [HomeItem] {
        switch list {
        case .unread: overview.unread.map { conversation($0, names: names, me: me) }
        case .waitingOnMe: overview.waitingOnMe.map { mail($0, names: names) }
        case .tickets: overview.tickets.map { mail($0, names: names, asTicket: true) }
        case .issues: overview.issues.map(issue)
        case .waitingOnOthers: overview.waitingOnOthers.map { mail($0, names: names) }
        case .documents: overview.documents.map(document)
        case .starred:
            overview.starred.map { starred in
                switch starred {
                case .conversation(let entry): conversation(entry, names: names, me: me)
                case .mail(let mail): self.mail(mail, names: names)
                }
            }
        }
    }

    /// What needs the person, as cards.
    static func needs(in overview: HomeOverview, names: Names, me: Account?) -> [HomeItem] {
        overview.needsYou.map { need in
            switch need {
            case .approval(let mail), .reply(let mail): self.mail(mail, names: names)
            case .unread(let entry): conversation(entry, names: names, me: me)
            }
        }
    }

    // MARK: Each kind

    /// A conversation in Chat: "#name", or the others in a direct conversation, by their
    /// first names when there are several.
    static func conversation(_ entry: Entry, names: Names, me: Account?) -> HomeItem {
        let title: String
        if let name = entry.name, !entry.isDirect {
            title = "#\(name)"
        } else {
            let others = entry.participants.filter { $0 != me?.user }.map(names.name(of:))
            switch others.count {
            case 0: title = String(localized: "Just you")
            case 1: title = others[0]
            default: title = others.map { $0.split(separator: " ").first.map(String.init) ?? $0 }.joined(separator: ", ")
            }
        }
        let detail: String
        switch (entry.mentions, entry.unread) {
        case (1, _): detail = String(localized: "You were mentioned")
        case (2..., _): detail = String(localized: "\(entry.mentions) mentions of you")
        case (_, 1): detail = String(localized: "One new message")
        case (_, 2...): detail = String(localized: "\(entry.unread) new messages")
        default: detail = ""
        }
        return HomeItem(
            id: "chat-\(entry.id)", app: .chat, title: title, detail: detail, at: entry.lastMessageAt,
            bold: entry.mentions > 0 || (entry.isDirect && entry.unread > 0), target: .conversation(entry.id)
        )
    }

    /// Mail: why it waits, or who it is from; in Your tickets, the ticket and its customer.
    static func mail(_ mail: HomeMail, names: Names, asTicket: Bool = false) -> HomeItem {
        let from = names.name(of: mail.from)
        let detail: String
        if asTicket, let ticket = mail.ticket {
            detail = [
                "\(ticket.key)-\(ticket.number)", MailWords.ticketStatus(ticket.status), MailWords.ticketPriority(ticket.priority),
                String(localized: "From \(from)"),
            ].joined(separator: " · ")
        } else if mail.awaitingDecision {
            detail = day(mail.waitingOnMe).map { String(localized: "\(from) asks you to approve this by \($0)") } ?? String(localized: "\(from) asks you to approve this")
        } else if let by = mail.waitingOnMe {
            detail = day(by).map { String(localized: "\(from) asks for your reply by \($0)") } ?? String(localized: "\(from) waits on your reply")
        } else if let by = mail.waitingOnOthers {
            detail = day(by).map { String(localized: "Reply asked for by \($0)") } ?? String(localized: "Waiting on a reply")
        } else {
            detail = String(localized: "From \(from)")
        }
        return HomeItem(
            id: "mail-\(mail.conversation)-\(asTicket)", app: .mail, title: mail.subject.isEmpty ? String(localized: "(no subject)") : mail.subject,
            detail: detail, at: mail.at, bold: mail.unread, target: .mail(conversation: mail.conversation, mailbox: mail.mailbox)
        )
    }

    /// The day a time names, if it can be read.
    private static func day(_ time: String?) -> String? {
        time.flatMap(Core.date).map(MailWords.day)
    }

    /// An issue: its key, status, severity and list.
    static func issue(_ home: HomeIssue) -> HomeItem {
        let issue = home.issue
        var parts = [issue.key, IssueWords.status(issue.status)]
        if let severity = issue.severity { parts.append(IssueWords.severity(severity)) }
        parts.append(home.listName)
        return HomeItem(id: "issue-\(issue.id)", app: .issues, title: issue.title, detail: parts.joined(separator: " · "), at: issue.modifiedAt, bold: false, target: .issue(issue))
    }

    /// A document or a file: where it is.
    static func document(_ document: HomeDocument) -> HomeItem {
        let path = document.path.map { place in
            switch place.kind {
            case "myFiles": String(localized: "My files")
            case "templates": String(localized: "Templates")
            default: place.name
            }
        }
        return HomeItem(
            id: "doc-\(document.item.id)", app: .docs, title: document.item.name, detail: path.joined(separator: " › "),
            at: document.item.modified, bold: false, target: .document(document.item)
        )
    }
}
