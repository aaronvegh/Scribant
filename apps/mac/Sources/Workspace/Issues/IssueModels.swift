import Foundation

/// How many of a list's issues are in each status.
struct IssueCounts: Decodable, Equatable {
    var triage = 0
    var open = 0
    var progress = 0
    var fixed = 0
    var wontfix = 0
}

/// A milestone of a list: issues are put in it to be done by a day, and it is closed when
/// they are.
struct IssueMilestone: Decodable, Equatable, Identifiable {
    let id: String
    let name: String
    /// The day it is due, such as `2026-12-04`.
    let due: String?
    let closed: Bool
    /// Its issues that are not done, and those that are.
    let open: Int
    let done: Int
    let pending: Bool
}

struct IssueComponentCount: Decodable, Equatable {
    let name: String
    /// Its issues that are not done.
    let open: Int
}

/// An issue list: where a space's bugs, or its work to be done, are filed (decision 0104).
struct IssueList: Decodable, Equatable, Identifiable {
    let id: String
    let space: String
    let spaceName: String?
    let name: String
    /// What its issues are numbered from: `BUG` gives `BUG-142`.
    let key: String
    let description: String?
    let components: [String]
    /// Open first, by the day they are due, then closed.
    let milestones: [IssueMilestone]
    let counts: IssueCounts
    /// Of its issues that are not done.
    let assignedToMe: Int
    let unassigned: Int
    let componentCounts: [IssueComponentCount]
    let pending: Bool
}

/// A space a new list may go in.
struct IssueSpace: Decodable, Equatable, Identifiable {
    let id: String
    let name: String
}

struct IssuesNavigation: Decodable, Equatable {
    /// The lists the user can see, by space and then by name.
    var lists: [IssueList] = []
    /// The spaces they may make a list in.
    var spaces: [IssueSpace] = []
}

/// An issue, as a list's row and a board's card show it.
struct IssueSummary: Decodable, Equatable, Identifiable {
    let id: String
    let list: String
    /// `BUG-142`, or `BUG` until the server has numbered it.
    let key: String
    let number: Int?
    let title: String
    /// `triage`, `open`, `progress`, `fixed` or `wontfix`.
    let status: String
    /// `low`, `medium`, `high` or `critical`, once it is set.
    let severity: String?
    let assignee: String?
    let reporter: String
    let component: String?
    /// Its milestone's id.
    let milestone: String?
    let createdAt: Date
    let modifiedAt: Date
    /// How many comments it has, and how many files it attaches.
    let comments: Int
    let attachments: Int
    let pending: Bool
    /// Why the server would not file it, if it would not.
    let refused: Refusal?

    static let statuses = ["triage", "open", "progress", "fixed", "wontfix"]
    static let severities = ["low", "medium", "high", "critical"]

    /// The work on it is over.
    var done: Bool { status == "fixed" || status == "wontfix" }
}

struct IssueListView: Decodable, Equatable {
    var list: IssueList?
    /// Newest first.
    var issues: [IssueSummary] = []
}

struct IssueComment: Decodable, Equatable, Identifiable {
    let id: String
    let author: String
    let createdAt: Date
    let edited: Bool
    let body: MailBody
    let attachments: [Attachment]
    let pending: Bool
}

/// A customer's ticket that reports an issue (decision 0106).
struct IssueReport: Decodable, Equatable {
    /// `SUPPORT-318`.
    let ticket: String
    /// `new`, `open`, `waiting` or `solved`.
    let status: String
    let mailbox: String
    /// The ticket's conversation in Mail, where the user may read it.
    let conversation: String?
    let customer: String?
}

/// The issue that is open.
struct IssueDetail: Decodable, Equatable {
    let issue: IssueSummary
    let description: MailBody?
    let attachments: [Attachment]
    /// Oldest first.
    let comments: [IssueComment]
    let list: IssueList?
    let reports: [IssueReport]
    /// How many customers wait on it: its tickets that are not solved.
    let waiting: Int
}

/// One change to an issue, from the server's history of it.
struct IssueChange: Decodable, Equatable {
    let at: Date
    let by: String
    /// `create`, `update`, `transition`, …
    let change: String
    /// What changed, field by field: `{field: {new: …}}`.
    let changes: JSON
}
