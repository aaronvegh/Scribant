import Foundation

/// One of the user's mailboxes, as Mail's sidebar shows it.
struct Mailbox: Decodable, Equatable, Identifiable {
    let id: String
    /// The principal mail to it is addressed to.
    let audience: String
    /// `personal` or `role`.
    let kind: String
    let user: String?
    let address: String?
    let name: String?
    /// The user's own mailbox, not one they are a delegate for or a role mailbox's.
    let own: Bool
    let unread: Int
    /// For the user's own mailbox, its delegates.
    let delegates: [String]
    /// For a support mailbox, the key its tickets are numbered after.
    let ticketKey: String?

    var isRole: Bool { kind == "role" }
}

/// One of the user's folders or labels.
struct MailTag: Decodable, Equatable, Identifiable {
    let id: String
    let name: String
    let pending: Bool
}

struct MailNavigation: Decodable, Equatable {
    /// The org's Mail container, once the device holds it: what reading back older mail reads.
    var container: String?
    var mailboxes: [Mailbox] = []
    var folders: [MailTag] = []
    var labels: [MailTag] = []
    var drafts = 0
    var quarantined = 0
    var atStart = true

    var own: Mailbox? { mailboxes.first(where: \.own) }
}

/// Which of a mailbox's lists is shown.
enum MailFolder: Hashable, Codable {
    case inbox, sent, archive, trash, starred
    case folder(String)
    case label(String)

    /// As the core's query names it.
    var query: [String: Any] {
        switch self {
        case .inbox: ["kind": "inbox"]
        case .sent: ["kind": "sent"]
        case .archive: ["kind": "archive"]
        case .trash: ["kind": "trash"]
        case .starred: ["kind": "starred"]
        case .folder(let id): ["kind": "folder", "id": id]
        case .label(let id): ["kind": "label", "id": id]
        }
    }

    /// Where filing puts mail that is in this list; nil for lists that are not places to file.
    var filedAs: String? {
        switch self {
        case .inbox: "inbox"
        case .archive: "archive"
        case .trash: "trash"
        case .folder(let id): id
        case .sent, .starred, .label: nil
        }
    }

    /// Whether mail filed in `folder` leaves this list: it leaves a list that is a place to
    /// file for another place, and stays in Sent, Starred and a label's list.
    func loses(filedIn folder: String) -> Bool {
        guard let filedAs else { return false }
        return filedAs != folder
    }
}

/// A claim on an item in a role mailbox: the earliest stands.
struct MailClaim: Decodable, Equatable {
    let mailbox: String
    let by: String
    let done: Bool
    let pending: Bool
}

/// An issue a ticket reports (decision 0106).
struct TicketIssue: Decodable, Equatable, Identifiable {
    let id: String
    /// Its key, such as `BUG-142`; empty until the device holds the issue.
    let key: String
    let title: String
    /// `triage`, `open`, `progress`, `fixed` or `wontfix`.
    let status: String
    /// How many customers wait on it.
    let waiting: Int
    let pending: Bool

    /// The work on it is over.
    var done: Bool { status == "fixed" || status == "wontfix" }
}

/// A customer's conversation in a support mailbox.
struct MailTicket: Decodable, Equatable {
    let mailbox: String
    let key: String
    let number: Int
    /// `new`, `open`, `waiting` or `solved`.
    let status: String
    /// `low`, `normal`, `high` or `urgent`.
    let priority: String
    /// The issues it reports.
    let issues: [TicketIssue]
    let pending: Bool

    static let statuses = ["new", "open", "waiting", "solved"]
    static let priorities = ["low", "normal", "high", "urgent"]
}

/// Which of a support mailbox's tickets its list shows.
enum TicketView: String, CaseIterable, Identifiable {
    case all, mine, new, open, waiting, solved

    var id: String { rawValue }

    /// Whether a row is in the view. Mine are those the user took that are not solved.
    func holds(_ row: MailRow, me: String) -> Bool {
        if self == .all { return true }
        guard let ticket = row.ticket else { return false }
        if self == .mine { return row.claim?.by == me && ticket.status != "solved" }
        return ticket.status == rawValue
    }
}

/// Something of the user's that Mail would not do, and the change to discard.
struct MailRefusal: Decodable, Equatable {
    let change: String
    let refusal: Refusal
}

/// One conversation in a mailbox's list.
struct MailRow: Decodable, Equatable, Identifiable {
    /// The conversation: its first item's id.
    let conversation: String
    /// The item it is shown by.
    let item: String
    /// Every item of the conversation the device holds, oldest first.
    let items: [String]
    /// The newest item someone else wrote: what Mark as Unread marks.
    let received: String?
    let from: String
    let author: String
    let to: [String]
    let subject: String
    let snippet: String
    let at: Date
    let count: Int
    let unread: Bool
    let starred: Bool
    let importance: String?
    let waitingOnMe: Date?
    let waitingOnOthers: Date?
    let awaitingDecision: Bool
    let claim: MailClaim?
    let ticket: MailTicket?
    let labels: [String]
    let attached: Bool
    let pending: Bool
    let refused: MailRefusal?
    /// In the Quarantine, why the gateway held it.
    let held: String?
    let undelivered: Bool
    let outside: Bool

    var id: String { conversation }
    var needsReply: Bool { waitingOnMe != nil || awaitingDecision }
}

struct MailList: Decodable, Equatable {
    var rows: [MailRow] = []
    var atStart = true
}

struct MailDecision: Decodable, Equatable {
    let by: String
    /// `approved` or `declined`.
    let decision: String
    let pending: Bool
}

struct MailReceipt: Decodable, Equatable {
    let reader: String
    let at: Date
}

struct MailFiling: Decodable, Equatable {
    let mailbox: String
    /// `archive`, `trash`, or a folder's id.
    let folder: String
}

/// What happened to mail sent to someone outside.
struct MailDelivery: Decodable, Equatable {
    let contact: String
    /// `waiting`, `sent` or `failed`.
    let status: String
    let reply: String?
    let next: Date?
}

/// What the gateway found in mail from outside.
struct MailFromOutside: Decodable, Equatable {
    struct Checks: Decodable, Equatable {
        let spf: String
        let dkim: String
        let dmarc: String
        /// The spam score, of which 5 or more is held.
        let score: Double?
        /// The checks could not run.
        let failed: Bool
        let relayed: Bool

        /// The checks that passed, by name.
        var passed: [String] {
            [("SPF", spf), ("DKIM", dkim), ("DMARC", dmarc)].filter { $0.1 == "pass" }.map(\.0)
        }
    }
    let checks: Checks
    /// Its sanitised HTML, a file, if it had any.
    let html: String?
    let remoteImages: [String]
    /// `spam`, `forged` or `failed`, if it is held in quarantine.
    let quarantine: String?
    /// Where its sender asks for answers to go (its Reply-To), when that is not to the
    /// sender: a reply is addressed to these.
    let answerTo: [AnswerTo]

    struct AnswerTo: Decodable, Equatable {
        let address: String
        let name: String?
    }
}

/// An item's body: as the reader shows it, and as it is, to pass on in a forward.
struct MailBody: Decodable, Equatable {
    let node: RichNode
    let json: JSON

    init(from decoder: Decoder) throws {
        node = try RichNode(from: decoder)
        json = try JSON(from: decoder)
    }
}

/// One item, as a conversation shows it.
struct MailItem: Decodable, Equatable, Identifiable {
    let id: String
    let conversation: String
    let author: String
    /// The audience of the mailbox it was sent from.
    let from: String
    let to: [String]
    let cc: [String]
    let bcc: [String]
    let subject: String
    let body: MailBody?
    let attachments: [Attachment]
    let at: Date
    let forwarded: String?
    /// `away` or `forwarded` for mail Mail sent by itself.
    let auto: String?
    let importance: String?
    let respondBy: Date?
    let approval: Bool
    let decisions: [MailDecision]
    let claims: [MailClaim]
    let tickets: [MailTicket]
    /// An internal note in a ticket, which only the mailbox's people read.
    let note: Bool
    let read: Bool
    let starred: Bool
    let labels: [String]
    let filed: [MailFiling]
    let receipts: [MailReceipt]
    let pending: Bool
    let refused: MailRefusal?
    let outside: MailFromOutside?
    let delivery: [MailDelivery]
}

struct MailConversation: Decodable, Equatable {
    var items: [MailItem] = []
    /// The user's drafts replying to or forwarding one of them.
    var drafts: [MailDraft] = []
}

/// A mailbox's signature: what new mail from it ends with.
struct MailSignature: Decodable, Equatable {
    let mailbox: String
    let body: JSON
}

/// Words kept to start mail from.
struct MailTemplate: Decodable, Equatable, Identifiable {
    let id: String
    let name: String
    let subject: String?
    let body: JSON?
}

/// A rule that files the user's incoming mail (decision 0067): every condition given must
/// hold, and rules run in the order they were made.
struct MailRule: Codable, Equatable, Identifiable {
    /// Empty for a rule not yet made.
    var id = ""
    /// Sent by any of these people or mailboxes.
    var from: [String] = []
    /// Its subject contains this, ignoring case.
    var subject: String?
    /// Addressed to this mailbox of the user's.
    var mailbox: String?
    /// Files it here: `archive` or a folder's id.
    var folder: String?
    /// Puts this label on it.
    var label: String?
    var star = false
    var read = false

    /// It asks for something, and does something.
    var complete: Bool {
        let asks = !from.isEmpty || !(subject ?? "").trimmed.isEmpty || mailbox != nil
        return asks && (folder != nil || label != nil || star || read)
    }

    /// As a request's parameter.
    var parameters: [String: Any] {
        var all: [String: Any] = ["id": id, "from": from, "star": star, "read": read]
        all["subject"] = subject.flatMap { $0.trimmed.isEmpty ? nil : $0.trimmed }
        all["mailbox"] = mailbox
        all["folder"] = folder
        all["label"] = label
        return all
    }
}

/// The user's out-of-office reply: sent once to each person who writes while it runs.
struct MailAway: Decodable, Equatable {
    let starts: Date
    let ends: Date
    let subject: String
    let body: JSON?
}

/// What the user set up for their mail.
struct MailSettings: Decodable, Equatable {
    var signatures: [MailSignature] = []
    var templates: [MailTemplate] = []
    /// Their rules, in the order they run.
    var rules: [MailRule] = []
    var away: MailAway?
    /// Who their mail is forwarded to.
    var forwarding: [String] = []
    /// The domains whose remote images load without asking.
    var images: [String] = []
    /// One of their changes to these is not final yet.
    var pending = false
}
