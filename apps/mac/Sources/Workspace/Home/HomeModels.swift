import Foundation

/// Mail on Home: a conversation in a mailbox that makes it the person's.
struct HomeMail: Decodable, Equatable {
    /// The conversation: its first item's id.
    let conversation: String
    /// Its newest item in the mailbox.
    let item: String
    let mailbox: String
    /// The audience of the mailbox it was sent from.
    let from: String
    let subject: String
    let at: Date
    let unread: Bool
    /// The time the person's reply is asked for by, when one is owed; and the same of a
    /// reply the person asked for. As the core gives them: a time that cannot be read still
    /// says that a reply is owed.
    let waitingOnMe: String?
    let waitingOnOthers: String?
    /// It asks the person to approve or decline it.
    let awaitingDecision: Bool
    let ticket: MailTicket?
    let pending: Bool
}

/// Why something is among what needs the person, in the order the rules take them.
enum HomeNeed: Decodable, Equatable {
    case approval(HomeMail)
    case reply(HomeMail)
    case unread(Entry)

    private enum Keys: String, CodingKey {
        case reason, mail, conversation
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: Keys.self)
        switch try container.decode(String.self, forKey: .reason) {
        case "approval": self = .approval(try container.decode(HomeMail.self, forKey: .mail))
        case "reply": self = .reply(try container.decode(HomeMail.self, forKey: .mail))
        default: self = .unread(try container.decode(Entry.self, forKey: .conversation))
        }
    }
}

/// Something the person starred: a conversation in Chat, or mail.
enum HomeStarred: Decodable, Equatable {
    case conversation(Entry)
    case mail(HomeMail)

    private enum Keys: String, CodingKey {
        case kind, mail, conversation
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: Keys.self)
        if try container.decode(String.self, forKey: .kind) == "mail" {
            self = .mail(try container.decode(HomeMail.self, forKey: .mail))
        } else {
            self = .conversation(try container.decode(Entry.self, forKey: .conversation))
        }
    }
}

struct HomeIssue: Decodable, Equatable {
    let issue: IssueSummary
    let listName: String
}

/// A document or a file the person opened, made or changed lately.
struct HomeDocument: Decodable, Equatable {
    struct Item: Decodable, Equatable {
        let id: String
        /// The folder it is in.
        let parent: String?
        let name: String
        /// `doc` or `file`.
        let kind: String
        let modified: Date
    }

    struct Place: Decodable, Equatable {
        let id: String
        let name: String
        /// `space`, `folder`, `myFiles` or `templates`.
        let kind: String
    }

    let item: Item
    /// The containers it is in, outermost first.
    let path: [Place]
}

/// What Home shows for an org (decision 0078): the core decides what is in each list and in
/// what order.
struct HomeOverview: Decodable, Equatable {
    /// At most three.
    var needsYou: [HomeNeed] = []
    var unread: [Entry] = []
    var waitingOnMe: [HomeMail] = []
    var waitingOnOthers: [HomeMail] = []
    var tickets: [HomeMail] = []
    var issues: [HomeIssue] = []
    var documents: [HomeDocument] = []
    var starred: [HomeStarred] = []
}

/// Something on Home, in a card or a row: what it is, why it is there, and what opens it.
struct HomeItem: Equatable, Identifiable {
    /// What opening it shows.
    enum Target: Equatable {
        case conversation(String)
        /// A conversation of mail, in the mailbox that makes it the person's.
        case mail(conversation: String, mailbox: String)
        case issue(IssueSummary)
        /// A document, or a file in Docs.
        case document(HomeDocument.Item)
    }

    let id: String
    let app: ScribantApp
    let title: String
    /// Why it is here, or where it is. Empty when there is nothing to add.
    let detail: String
    let at: Date?
    /// Drawn in bold: mail that is unread, a mention, a direct message.
    let bold: Bool
    let target: Target
}

/// One of Home's lists, in the order they are shown.
enum HomeList: String, CaseIterable, Identifiable {
    case unread, waitingOnMe, tickets, issues, waitingOnOthers, documents, starred

    var id: String { rawValue }
}
