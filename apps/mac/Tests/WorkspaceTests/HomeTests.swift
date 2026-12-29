import Foundation
import Testing
@testable import Workspace

private func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
    try Core.decoder.decode(type, from: Data(json.utf8))
}

private func mail(_ id: String, subject: String = "Budget", unread: Bool = false, onMe: String? = nil, onOthers: String? = nil, decision: Bool = false, ticket: String = "null", at: String = "2026-06-18T15:58:29Z") -> String {
    func time(_ value: String?) -> String { value.map { "\"\($0)\"" } ?? "null" }
    return """
    {"conversation": "\(id)", "item": "\(id)-2", "mailbox": "m1", "from": "ada-box", "author": "ada", "subject": "\(subject)", "snippet": "…",
     "at": "\(at)", "unread": \(unread), "starred": false, "waitingOnMe": \(time(onMe)), "waitingOnOthers": \(time(onOthers)),
     "awaitingDecision": \(decision), "ticket": \(ticket), "pending": false}
    """
}

private func conversation(_ id: String, kind: String = "open", name: String? = "engineering", participants: [String] = [], unread: Int = 0, mentions: Int = 0, at: String = "2026-06-18T14:00:00Z") -> String {
    """
    {"id": "\(id)", "kind": "\(kind)", "name": \(name.map { "\"\($0)\"" } ?? "null"), "topic": null, "space": "s1", "spaceName": "Harbor",
     "participants": [\(participants.map { "\"\($0)\"" }.joined(separator: ","))], "joined": true, "starred": false, "archived": false,
     "unread": \(unread), "mentions": \(mentions), "readThrough": null, "lastMessageAt": "\(at)", "pending": false}
    """
}

private func ticket(_ priority: String, _ status: String = "open") -> String {
    "{\"mailbox\": \"m2\", \"key\": \"SUPPORT\", \"number\": 1, \"status\": \"\(status)\", \"priority\": \"\(priority)\", \"at\": \"2026-06-18T15:58:29Z\", \"issues\": [], \"pending\": false}"
}

private func document(_ id: String, modified: String) -> String {
    """
    {"item": {"id": "\(id)", "parent": "f1", "name": "\(id)", "kind": "doc", "mediaType": null, "size": null, "items": null, "fileVersion": null,
     "thumbnail": false, "owner": "ada", "created": "2026-06-01T09:00:00Z", "modified": "\(modified)", "modifiedBy": "ada",
     "access": "space", "checkOut": null, "starred": false, "pending": false}, "path": [{"id": "s1", "name": "Harbor", "kind": "space"}]}
    """
}

@Suite struct HomeTests {
    private func names() throws -> Names {
        let names = Names()
        names.apply(try decode(Directory.self, """
        {"orgId": "o", "orgName": "Northwind", "people": [{"id": "ada", "name": "Ada Lovelace", "active": true}, {"id": "bob", "name": "Bob Stone", "active": true},
         {"id": "cy", "name": "Cy Young", "active": true}], "groups": [],
         "mailboxes": [{"audience": "ada-box", "id": "m0", "user": "ada", "address": null, "name": null}], "myGroups": [], "myOrgRoles": [], "navigation": []}
        """))
        return names
    }

    private let me = Account(id: "a", connection: .init(kind: "live"), orgName: "Northwind", user: "bob", userName: "Bob Stone")

    @Test func theGreetingFollowsTheTimeOfDayAndThePersonsFirstName() throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try #require(TimeZone(identifier: "UTC"))
        func greeting(_ time: String, _ name: String = "Bob Stone") throws -> String {
            HomeWords.greeting(at: try #require(Core.date(time)), name: name, calendar: calendar)
        }
        #expect(try greeting("2026-06-18T08:00:00Z") == "Good morning, Bob.")
        #expect(try greeting("2026-06-18T12:00:00Z") == "Good afternoon, Bob.")
        #expect(try greeting("2026-06-18T18:00:00Z") == "Good evening, Bob.")
        // Before the person's name is known, it greets nobody by name.
        #expect(try greeting("2026-06-18T08:00:00Z", "") == "Good morning.")
        #expect(HomeWords.summary(needs: 0, loaded: false) == "Loading what needs you…")
        #expect(HomeWords.summary(needs: 0, loaded: true) == "Nothing needs you right now.")
        #expect(HomeWords.summary(needs: 1, loaded: true).hasPrefix("One thing needs you."))
        #expect(HomeWords.summary(needs: 3, loaded: true).hasPrefix("3 things need you."))
    }

    @Test func whatNeedsThePersonSaysWhy() throws {
        let names = try names()
        let ticket = "{\"mailbox\": \"m2\", \"key\": \"SUPPORT\", \"number\": 318, \"status\": \"open\", \"priority\": \"high\", \"at\": \"2026-06-18T15:58:29Z\", \"issues\": [], \"pending\": false}"
        let overview = try decode(HomeOverview.self, """
        {"needsYou": [{"reason": "approval", "mail": \(mail("a", onMe: "2026-06-20T12:00:00Z", decision: true))},
                      {"reason": "reply", "mail": \(mail("b", subject: "", unread: true, onMe: "not a time"))},
                      {"reason": "unread", "conversation": \(conversation("c1", mentions: 2))}],
         "unread": [\(conversation("c1", unread: 5, mentions: 2)), \(conversation("c2", kind: "direct", name: nil, participants: ["bob", "ada"], unread: 1)),
                    \(conversation("c3", kind: "direct", name: nil, participants: ["bob", "ada", "cy"], unread: 3)), \(conversation("c4", unread: 6)),
                    \(conversation("c5", kind: "direct", name: nil, participants: ["bob"], mentions: 1))],
         "waitingOnMe": [\(mail("a", onMe: "2026-06-20T12:00:00Z", decision: true)), \(mail("d", decision: true))],
         "waitingOnOthers": [\(mail("e", onOthers: "2026-06-22T12:00:00Z"))],
         "tickets": [\(mail("t", subject: "Invoices", ticket: ticket))],
         "issues": [], "documents": [],
         "starred": [{"kind": "conversation", "conversation": \(conversation("c9", name: "releases"))}, {"kind": "mail", "mail": \(mail("s", subject: "Contract"))}]}
        """)
        let needs = HomeWords.needs(in: overview, names: names, me: me)
        #expect(needs.map(\.app) == [.mail, .mail, .chat])
        #expect(needs[0].title == "Budget" && needs[0].detail.hasPrefix("Ada Lovelace asks you to approve this by "))
        // Mail with no subject says so; a time that cannot be read still says a reply is owed.
        #expect(needs[1].title == "(no subject)" && needs[1].detail == "Ada Lovelace waits on your reply" && needs[1].bold)
        #expect(needs[2].title == "#engineering" && needs[2].detail == "2 mentions of you" && needs[2].bold)
        #expect(needs[0].target == .mail(conversation: "a", mailbox: "m1") && needs[2].target == .conversation("c1"))

        let unread = HomeWords.items(of: .unread, in: overview, names: names, me: me)
        // A channel by its name; a direct conversation by the others in it, first names when several.
        #expect(unread.map(\.title) == ["#engineering", "Ada Lovelace", "Ada, Cy", "#engineering", "Just you"])
        #expect(unread.map(\.detail) == ["2 mentions of you", "One new message", "3 new messages", "6 new messages", "You were mentioned"])
        // A mention and a direct message are drawn in bold; a busy channel is not.
        #expect(unread.map(\.bold) == [true, true, true, false, true])
        let waiting = HomeWords.items(of: .waitingOnMe, in: overview, names: names, me: me)
        #expect(waiting[1].detail == "Ada Lovelace asks you to approve this")
        #expect(HomeWords.items(of: .waitingOnOthers, in: overview, names: names, me: me)[0].detail.hasPrefix("Reply asked for by "))
        let tickets = HomeWords.items(of: .tickets, in: overview, names: names, me: me)
        #expect(tickets[0].detail == "SUPPORT-318 · Open · High · From Ada Lovelace")
        let starred = HomeWords.items(of: .starred, in: overview, names: names, me: me)
        #expect(starred.map(\.title) == ["#releases", "Contract"] && starred[0].detail.isEmpty && starred[1].detail == "From Ada Lovelace")
        #expect(HomeList.allCases.map(HomeWords.title(of:)) == ["Unread", "Waiting on me", "Your tickets", "Your issues", "Waiting on others", "Recent documents", "Starred"])
    }

    @Test func issuesAndDocumentsSayWhereTheyAre() throws {
        let overview = try decode(HomeOverview.self, """
        {"needsYou": [], "unread": [], "waitingOnMe": [], "waitingOnOthers": [], "tickets": [], "starred": [],
         "issues": [{"listName": "Bugs", "issue": {"id": "i1", "list": "l1", "key": "BUG-142", "number": 142, "title": "Sync stalls", "status": "progress",
                     "severity": "critical", "assignee": "bob", "reporter": "ada", "component": null, "milestone": null, "createdAt": "2026-06-18T15:58:29Z",
                     "modifiedAt": "2026-06-19T09:00:00Z", "comments": 0, "attachments": 0, "version": 3, "pending": false, "refused": null}},
                    {"listName": "Bugs", "issue": {"id": "i2", "list": "l1", "key": "BUG-150", "number": 150, "title": "A typo", "status": "open",
                     "severity": null, "assignee": "bob", "reporter": "ada", "component": null, "milestone": null, "createdAt": "2026-06-18T15:58:29Z",
                     "modifiedAt": "2026-06-19T09:00:00Z", "comments": 0, "attachments": 0, "version": 1, "pending": false, "refused": null}}],
         "documents": [{"item": {"id": "d1", "parent": "f1", "name": "Offline mode", "kind": "doc", "mediaType": null, "size": null, "items": null, "fileVersion": null,
                        "thumbnail": false, "owner": "ada", "created": "2026-06-01T09:00:00Z", "modified": "2026-06-18T09:00:00Z", "modifiedBy": "ada",
                        "access": "space", "checkOut": null, "starred": false, "pending": false},
                        "path": [{"id": "s1", "name": "Harbor", "kind": "space"}, {"id": "f1", "name": "Product", "kind": "folder"}]},
                       {"item": {"id": "d2", "parent": "mine", "name": "notes.txt", "kind": "file", "mediaType": "text/plain", "size": 10, "items": null, "fileVersion": 1,
                        "thumbnail": false, "owner": "bob", "created": "2026-06-01T09:00:00Z", "modified": "2026-06-18T09:00:00Z", "modifiedBy": "bob",
                        "access": "private", "checkOut": null, "starred": false, "pending": false},
                        "path": [{"id": "mine", "name": "", "kind": "myFiles"}]}]}
        """)
        let names = try names()
        let issues = HomeWords.items(of: .issues, in: overview, names: names, me: me)
        #expect(issues.map(\.detail) == ["BUG-142 · In progress · Critical · Bugs", "BUG-150 · Open · Bugs"])
        #expect(issues[0].app == .issues && !issues[0].bold)
        let documents = HomeWords.items(of: .documents, in: overview, names: names, me: me)
        #expect(documents.map(\.detail) == ["Harbor › Product", "My files"] && documents[0].app == .docs)
        // A document opens in its own window; a file is shown in the folder it is in.
        if case .document(let item) = documents[0].target { #expect(item.id == "d1" && item.kind == "doc" && item.parent == "f1") } else { Issue.record("a document's target") }
    }

    @Test func everyOrgIsPutTogetherByTheRulesEachOrgFollows() throws {
        let names = try names()
        let north = try decode(HomeOverview.self, """
        {"needsYou": [{"reason": "reply", "mail": \(mail("n-reply", onMe: "2026-06-22T12:00:00Z"))},
                      {"reason": "unread", "conversation": \(conversation("n-chat", unread: 2))}],
         "unread": [\(conversation("n-old", unread: 1, at: "2026-06-17T10:00:00Z"))],
         "waitingOnMe": [\(mail("n-later", onMe: "2026-06-25T12:00:00Z")), \(mail("n-whenever", onMe: "when you can"))],
         "waitingOnOthers": [], "tickets": [\(mail("n-high", ticket: ticket("high")))], "issues": [],
         "documents": [\(document("n1", modified: "2026-06-18T09:00:00Z")), \(document("n2", modified: "2026-06-16T09:00:00Z")),
                       \(document("n3", modified: "2026-06-14T09:00:00Z")), \(document("n4", modified: "2026-06-12T09:00:00Z"))],
         "starred": [{"kind": "mail", "mail": \(mail("n-star"))}]}
        """)
        let harbour = try decode(HomeOverview.self, """
        {"needsYou": [{"reason": "approval", "mail": \(mail("h-approve", onMe: "2026-06-25T12:00:00Z", decision: true))},
                      {"reason": "reply", "mail": \(mail("h-reply", onMe: "2026-06-20T12:00:00Z"))}],
         "unread": [\(conversation("h-new", unread: 1, at: "2026-06-19T10:00:00Z"))],
         "waitingOnMe": [\(mail("h-soon", onMe: "2026-06-21T12:00:00Z"))],
         "waitingOnOthers": [], "tickets": [\(mail("h-urgent", ticket: ticket("urgent"))), \(mail("h-waiting", ticket: ticket("urgent", "waiting")))],
         "issues": [],
         "documents": [\(document("h1", modified: "2026-06-17T09:00:00Z")), \(document("h2", modified: "2026-06-15T09:00:00Z")),
                       \(document("h3", modified: "2026-06-13T09:00:00Z"))],
         "starred": [{"kind": "mail", "mail": \(mail("h-star"))}]}
        """)
        let sources = [
            HomeTogether.Source(org: "north", overview: north, names: names, me: me),
            HomeTogether.Source(org: "harbour", overview: harbour, names: names, me: me),
        ]
        // Approvals, then replies soonest due, then unread: at most three, across every org.
        let needs = HomeTogether.needs(sources)
        #expect(needs.map(\.item.id) == ["mail-h-approve-false", "mail-h-reply-false", "mail-n-reply-false"])
        #expect(needs.map(\.org) == ["harbour", "harbour", "north"])
        func ids(_ list: HomeList) -> [String] {
            HomeTogether.items(of: list, in: sources).map(\.item.id)
        }
        // Unread newest first; replies owed soonest first, one due by no time it can read last.
        #expect(ids(.unread) == ["chat-h-new", "chat-n-old"])
        #expect(ids(.waitingOnMe) == ["mail-h-soon-false", "mail-n-later-false", "mail-n-whenever-false"])
        // Tickets the most urgent first, then those waiting on the customer.
        #expect(ids(.tickets) == ["mail-h-urgent-true", "mail-h-waiting-true", "mail-n-high-true"])
        // At most five documents, newest first.
        #expect(ids(.documents) == ["doc-n1", "doc-h1", "doc-n2", "doc-h2", "doc-n3"])
        // What the rules cannot tell apart keeps the orgs' order.
        #expect(ids(.starred) == ["mail-n-star-false", "mail-h-star-false"])
        // Each item is the org's own: the same mail in two orgs is two items.
        let lists = HomeTogether.lists(sources)
        #expect(lists.map(\.list) == [.unread, .waitingOnMe, .tickets, .documents, .starred])
        #expect(Set(lists.flatMap(\.items).map(\.id)).count == lists.flatMap(\.items).count)
    }
}
