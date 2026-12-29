import Foundation
import Testing
@testable import Workspace

private func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
    try Core.decoder.decode(type, from: Data(json.utf8))
}

private func issue(_ number: Int, status: String, severity: String? = nil, assignee: String? = nil) -> String {
    """
    {"id": "i\(number)", "list": "l1", "key": "BUG-\(number)", "number": \(number), "title": "Issue \(number)", "status": "\(status)",
     "severity": \(severity.map { "\"\($0)\"" } ?? "null"), "assignee": \(assignee.map { "\"\($0)\"" } ?? "null"), "reporter": "ada",
     "component": "Sync", "milestone": "m1", "createdAt": "2026-06-18T15:58:29Z", "modifiedAt": "2026-06-19T09:00:00.25Z",
     "comments": 2, "attachments": 0, "version": 3, "pending": false, "refused": null}
    """
}

private let list = """
{"id": "l1", "space": "s1", "spaceName": "Harbor", "name": "Bugs", "key": "BUG", "description": "What is broken.",
 "components": ["Dispatch", "Sync"],
 "milestones": [{"id": "m1", "name": "Release 0.4", "due": "2026-12-18", "closed": false, "open": 4, "done": 2, "version": 2, "pending": false},
                {"id": "m0", "name": "Release 0.3", "due": null, "closed": true, "open": 0, "done": 9, "version": 4, "pending": false}],
 "counts": {"triage": 2, "open": 3, "progress": 2, "fixed": 9, "wontfix": 1}, "assignedToMe": 2, "unassigned": 1,
 "componentCounts": [{"name": "Dispatch", "open": 2}, {"name": "Sync", "open": 1}], "version": 5, "pending": false}
"""

@Suite struct IssueTests {
    @Test func aListIsReadWithItsViewsMilestonesAndComponents() throws {
        let navigation = try decode(IssuesNavigation.self, "{\"lists\": [\(list)], \"spaces\": [{\"id\": \"s1\", \"name\": \"Harbor\"}]}")
        let bugs = try #require(navigation.lists.first)
        #expect(bugs.key == "BUG" && bugs.spaceName == "Harbor" && navigation.spaces.map(\.name) == ["Harbor"])
        // Each view's count, as the sidebar shows it: All open is what is open and in progress.
        #expect(IssuePlace.View.allCases.map { IssueWords.count(of: $0, in: bugs) } == [2, 5, 2, 1, 0])
        #expect(IssueWords.title(of: .view(.mine), in: bugs) == "Assigned to me")
        #expect(IssueWords.title(of: .milestone("m1"), in: bugs) == "Release 0.4")
        #expect(IssueWords.title(of: .component("Sync"), in: bugs) == "Sync")
        #expect(IssueWords.due(bugs.milestones[0]).hasPrefix("Due ") && IssueWords.due(bugs.milestones[1]) == "Closed")
        // A place holds while its milestone or component is still the list's.
        #expect(IssueRules.holds(.milestone("m1"), in: bugs) && !IssueRules.holds(.milestone("gone"), in: bugs))
        #expect(IssueRules.holds(.component("Sync"), in: bugs) && !IssueRules.holds(.component("Billing"), in: bugs))
        #expect(IssueRules.holds(.view(.closed), in: bugs))
    }

    @Test func eachPlaceAsksTheCoreForItsIssues() {
        func filter(_ place: IssuePlace, _ narrowing: IssueNarrowing = IssueNarrowing()) -> NSDictionary {
            IssueRules.filter(for: place, narrowing) as NSDictionary
        }
        #expect(filter(.view(.triage)) == ["statuses": ["triage"]])
        #expect(filter(.view(.open)) == ["statuses": ["open", "progress"]])
        #expect(filter(.view(.mine)) == ["statuses": ["triage", "open", "progress"], "assignee": "me"])
        #expect(filter(.view(.unassigned)) == ["statuses": ["triage", "open", "progress"], "assignee": "none"])
        #expect(filter(.view(.closed)) == ["statuses": ["fixed", "wontfix"]])
        // A milestone shows its done issues too; a component those not done.
        #expect(filter(.milestone("m1")) == ["milestone": "m1"])
        #expect(filter(.component("Sync")) == ["statuses": ["triage", "open", "progress"], "component": "Sync"])
        // What is chosen under it narrows it, but never against the place itself.
        let narrowing = IssueNarrowing(severity: "high", component: "Dispatch", milestone: IssueNarrowing.none, text: "  sync ")
        #expect(filter(.view(.open), narrowing) == ["statuses": ["open", "progress"], "severity": "high", "component": "Dispatch", "milestone": "none", "text": "sync"])
        #expect(filter(.component("Sync"), narrowing)["component"] as? String == "Sync")
        #expect(filter(.milestone("m1"), narrowing)["milestone"] as? String == "m1")
        // On a board, what is still to do comes with what was fixed in the last two weeks.
        let now = Date(timeIntervalSince1970: 1_797_000_000)
        let board = IssueRules.filter(for: .component("Sync"), board: true, now: now) as NSDictionary
        #expect(board["statuses"] as? [String] == ["triage", "open", "progress", "fixed"])
        #expect(board["fixedSince"] as? String == now.addingTimeInterval(-14 * 24 * 60 * 60).formatted(.iso8601))
        #expect(IssueRules.filter(for: .view(.closed), board: true) as NSDictionary == ["statuses": ["fixed", "wontfix"]])
        #expect(IssueRules.filter(for: .view(.triage), board: true) as NSDictionary == ["statuses": ["triage"]])
    }

    @Test func aListGroupsAndABoardLaysOutByStatus() throws {
        let shown = try decode(IssueListView.self, """
        {"list": \(list), "issues": [\(issue(9, status: "open", severity: "high", assignee: "bob")), \(issue(8, status: "progress")),
                                    \(issue(7, status: "fixed")), \(issue(6, status: "open"))]}
        """)
        #expect(shown.issues.map(\.key) == ["BUG-9", "BUG-8", "BUG-7", "BUG-6"])
        #expect(shown.issues[0].severity == "high" && shown.issues[0].assignee == "bob" && !shown.issues[0].done && shown.issues[2].done)
        // A list groups by what it has, what is being worked on first.
        #expect(IssueRules.groups(of: shown.issues) == ["progress", "open", "fixed"])
        // A board always has its three columns; triage and won't fix only when it has them.
        #expect(IssueRules.columns(of: shown.issues) == ["open", "progress", "fixed"])
        let more = try decode(IssueListView.self, "{\"list\": null, \"issues\": [\(issue(3, status: "triage")), \(issue(2, status: "wontfix"))]}")
        #expect(IssueRules.columns(of: more.issues) == ["triage", "open", "progress", "fixed", "wontfix"])
        #expect(IssueRules.groups(of: more.issues) == ["triage", "wontfix"])
        #expect(IssueWords.status("progress") == "In progress" && IssueWords.severity(nil) == "Not set" && IssueWords.severity("critical") == "Critical")
        // A card dropped by someone who may not change the issue says why it stayed.
        #expect(IssueWords.cannotMove("BUG-9").hasPrefix("You can’t change BUG-9’s status."))
        // A card dragged carries the issue and the status it had.
        let drag = IssueDrag(issue: "i9", status: "open")
        let carried = try JSONDecoder().decode(IssueDrag.self, from: JSONEncoder().encode(drag))
        #expect(carried.issue == "i9" && carried.status == "open")
    }

    @Test func anIssuesHistoryReadsAsWhatHappened() throws {
        let history = try decode([IssueChange].self, """
        [{"version": 1, "at": "2026-06-18T15:00:00Z", "by": "ada", "change": "create", "changes": {}},
         {"version": 2, "at": "2026-06-18T16:00:00Z", "by": "bob", "change": "update",
          "changes": {"assignee": {"new": "bob"}, "severity": {"new": "high"}, "milestone": {"new": "m1"}, "component": {"new": null}}},
         {"version": 3, "at": "2026-06-18T16:00:01Z", "by": "bob", "change": "transition", "changes": {"lifecycle_state": {"new": "open"}}},
         {"version": 4, "at": "2026-06-19T09:00:00Z", "by": "ada", "change": "update",
          "changes": {"assignee": {"new": "bob2"}, "title": {"new": "A better title"}, "description": {"new": {"type": "doc"}}}},
         {"version": 5, "at": "2026-06-19T10:00:00Z", "by": "ada", "change": "update", "changes": {"assignee": {"new": null}}},
         {"version": 6, "at": "2026-06-19T11:00:00Z", "by": "ada", "change": "trash", "changes": {}}]
        """)
        let events = IssueEvent.events(of: history)
        #expect(events.map(\.event) == [
            .filed, .assigned("bob"), .severity("high"), .component(nil), .milestone("m1"), .status("open"),
            .assigned("bob2"), .title("A better title"), .description, .assigned(nil),
        ])
        func said(_ index: Int) -> String {
            IssueWords.event(events[index].event, by: events[index].by, name: { $0 == "bob2" ? "Bob Two" : $0 }, milestone: { $0 == "m1" ? "Release 0.4" : nil })
        }
        #expect(said(0) == "filed it")
        // Taking an issue oneself reads differently from being given it.
        #expect(said(1) == "took it" && said(6) == "assigned it to Bob Two" && said(9) == "unassigned it")
        #expect(said(2) == "set its severity to High" && said(3) == "took it out of its component")
        #expect(said(4) == "put it in Release 0.4" && said(5) == "moved it to Open")
        #expect(said(7) == "retitled it “A better title”" && said(8) == "changed its description")
    }

    @Test func anIssueIsReadWithItsCommentsAndWhoReportedIt() throws {
        let detail = try decode(IssueDetail.self, """
        {"issue": \(issue(212, status: "progress", severity: "high", assignee: "bob")),
         "description": {"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Five steps."}]}]},
         "attachments": [], "list": \(list), "waiting": 1,
         "comments": [{"id": "c1", "author": "ada", "createdAt": "2026-06-18T16:00:00Z", "edited": true, "version": 2, "pending": false, "attachments": [],
                       "body": {"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Agreed."}]}]}}],
         "reports": [{"ticket": "SUPPORT-318", "status": "open", "mailbox": "m2", "conversation": "t1", "customer": "dana"},
                     {"ticket": "SUPPORT-322", "status": "solved", "mailbox": "m2", "conversation": null, "customer": null}]}
        """)
        #expect(detail.issue.key == "BUG-212" && detail.comments.first?.edited == true && detail.list?.name == "Bugs")
        #expect(Block.blocks(of: detail.description?.node).count == 1 && detail.comments[0].body.node.plain == "Agreed.")
        #expect(detail.reports.map(\.ticket) == ["SUPPORT-318", "SUPPORT-322"] && detail.reports[1].conversation == nil)
        // One customer is said in the singular by the string catalogue (CatalogueTests).
        #expect(IssueWords.reports(3, waiting: 2, done: false) == "2 customers are waiting on this")
        // Once it is done, or nobody waits, it says who reported it.
        #expect(IssueWords.reports(2, waiting: 1, done: true) == "2 customers reported this")
        #expect(IssueWords.reports(3, waiting: 0, done: false) == "3 customers reported this")
    }

    @Test func aListsKeyIsSuggestedFromItsName() {
        #expect(IssueRules.key(from: "Bugs") == "BUGS")
        #expect(IssueRules.key(from: "Harbor polish ideas") == "HPI")
        #expect(IssueRules.key(from: "Idées") == "IDEE")
        // Initials that make no key give way to the words run together.
        #expect(IssueRules.key(from: "2026 plans") == "PLAN")
        #expect(IssueRules.key(from: "") == "")
        #expect(IssueRules.isKey("BUG") && IssueRules.isKey("A1") && IssueRules.isKey("ABCDEFGHI9"))
        for bad in ["B", "bug", "1BUG", "BUG-1", "ABCDEFGHIJK", ""] {
            #expect(!IssueRules.isKey(bad), "\(bad)")
        }
    }

    @Test func anIssueIsDiscussedWithItsReporterAndAssignee() throws {
        let people = ["ada": Person(id: "ada", name: "Ada", active: true), "bob": Person(id: "bob", name: "Bob", active: true), "cy": Person(id: "cy", name: "Cy", active: false)]
        let assigned = try decode(IssueSummary.self, issue(1, status: "open", assignee: "bob"))
        #expect(IssueRules.discussWith(assigned, people: people, me: "me") == ["ada", "bob"])
        #expect(IssueRules.discussWith(assigned, people: people, me: "bob") == ["ada"])
        let mine = try decode(IssueSummary.self, issue(2, status: "open", assignee: "ada"))
        #expect(IssueRules.discussWith(mine, people: people, me: "ada").isEmpty)
        let left = try decode(IssueSummary.self, issue(3, status: "open", assignee: "cy"))
        #expect(IssueRules.discussWith(left, people: people, me: "bob") == ["ada"])
    }
}
