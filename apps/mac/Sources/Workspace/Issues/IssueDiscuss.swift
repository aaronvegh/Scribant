import SwiftUI

/// Discuss in Chat from Issues (spec 8.3, 9.x; decision 0069): the direct conversation with the
/// issue's reporter and assignee, its composer holding a link to the issue.
extension IssueRules {
    /// Whom to discuss an issue with: its reporter and its assignee, but the user, and nobody
    /// who has left.
    static func discussWith(_ issue: IssueSummary, people: [String: Person], me: String) -> [String] {
        var found: [String] = []
        for person in [issue.reporter] + (issue.assignee.map { [$0] } ?? []) where person != me && people[person]?.active == true && !found.contains(person) {
            found.append(person)
        }
        return found
    }

    /// What Discuss in Chat opens for an issue: the link its composer holds, and whom with.
    static func discussion(of issue: IssueSummary, in list: IssueList?, people: [String: Person], me: String) -> (linked: ChatRules.Linked, people: [String]) {
        let place = list.map { String(localized: "Issues · \($0.name)") } ?? String(localized: "Issues")
        let linked = ChatRules.Linked(id: issue.id, kind: .issue, title: "\(issue.key): \(issue.title)", place: place)
        return (linked, discussWith(issue, people: people, me: me))
    }
}

extension IssueThread {
    /// What Discuss in Chat opens for the issue: the link its composer holds, and whom with.
    var discussion: (linked: ChatRules.Linked, people: [String])? {
        guard let issue else { return nil }
        return IssueRules.discussion(of: issue, in: list, people: issues.names.people, me: issues.account?.user ?? "")
    }

    /// Whether there is anyone to discuss the issue with.
    var canDiscuss: Bool { discussion?.people.isEmpty == false }

    #if os(macOS)
    func discuss(with discussInChat: DiscussInChat) {
        guard let discussion else { return }
        discussInChat(discussion.linked, with: discussion.people)
    }
    #endif
}
