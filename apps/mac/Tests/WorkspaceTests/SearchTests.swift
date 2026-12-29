import Foundation
import Testing
@testable import Workspace

/// What Search and Go To ask and say, apart from the core.
@Suite struct SearchTests {
    private typealias Types = SearchRules.Types

    private func hit(_ type: String, in parent: String?, path: [String] = [], title: String? = nil, by author: String = "maya") -> SearchRules.Hit {
        SearchRules.Hit(id: "h", typeName: type, parent: parent, path: path, title: title, snippet: [], state: "live", createdBy: author, modifiedAt: .now)
    }

    private var places: SearchRules.Places {
        let containers = [
            SearchRules.Place(id: "root", parent: nil, typeName: "coldline.org", name: "Northwind"),
            SearchRules.Place(id: "harbor", parent: "root", typeName: Types.space, name: "Harbor"),
            SearchRules.Place(id: "plans", parent: "harbor", typeName: Types.folder, name: "Plans"),
        ]
        return SearchRules.Places(
            containers: Dictionary(uniqueKeysWithValues: containers.map { ($0.id, $0) }),
            conversation: { id in
                switch id {
                case "eng": ("engineering", false)
                case "dm": ("Maya Okafor", true)
                default: nil
                }
            }
        )
    }

    private func name(_ id: String) -> String { id == "maya" ? "Maya Okafor" : "Jonas" }

    @Test func aQueryIsAskedWithOnlyWhatIsSetAndEmptyWithNothingToAsk() throws {
        var query = SearchRules.Query(text: "  invoice ")
        #expect(!query.isEmpty && !query.filtered)
        #expect(query.asked["text"] as? String == "invoice")
        #expect(query.asked["within"] == nil && query.asked["order"] as? String == "relevance")
        query.within = "harbor"
        query.order = .newest
        #expect(query.filtered && query.asked["within"] as? String == "harbor")
        #expect(query.unfiltered == { var q = SearchRules.Query(text: "  invoice "); q.order = .newest; return q }())
        // The order alone asks nothing.
        var ordered = SearchRules.Query()
        ordered.order = .newest
        #expect(ordered.isEmpty)
        // A saved search holds only what is set; the rest is as a new search has it.
        let kept = try JSONDecoder().decode(SearchRules.Query.self, from: Data(#"{"text":"invoice","types":["coldline.docs.document"]}"#.utf8))
        #expect(kept.types == [Types.document] && kept.order == .relevance && !kept.hasAttachment)
    }

    @Test func eachKindIsItsTypesInAnyOrder() {
        #expect(SearchRules.Kind.of([]) == .any)
        #expect(SearchRules.Kind.of([Types.issueComment, Types.issue]) == .issues)
        #expect(SearchRules.Kind.of([Types.document]) == .documents)
        #expect(SearchRules.Kind.of([Types.document, Types.file]) == nil)
        for kind in SearchRules.Kind.allCases { #expect(SearchRules.Kind.of(kind.types) == kind) }
    }

    @Test func aPeriodRunsBackFromNow() throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try #require(TimeZone(identifier: "UTC"))
        let now = Date(timeIntervalSince1970: 1_800_000_000) // 2027-01-15 08:00 UTC
        #expect(SearchRules.Period.any.start(now: now, calendar: calendar) == nil)
        #expect(SearchRules.Period.today.start(now: now, calendar: calendar) == Date(timeIntervalSince1970: 1_799_971_200))
        #expect(SearchRules.Period.week.start(now: now, calendar: calendar) == now.addingTimeInterval(-7 * 86_400))
        #expect(SearchRules.date(SearchRules.stamp(now)) == now)
    }

    @Test func aResultIsCalledByItsTitleAndAMessageByWhoSaidItAndWhere() {
        #expect(SearchRules.title(of: hit(Types.document, in: "plans", title: "Invoicing"), places: places, name: name) == "Invoicing")
        #expect(SearchRules.title(of: hit(Types.channel, in: "harbor", title: "engineering"), places: places, name: name) == "#engineering")
        #expect(SearchRules.title(of: hit(Types.message, in: "eng", path: ["root", "harbor", "eng"]), places: places, name: name) == "Maya Okafor in #engineering")
        // A reply's parent is the message it replies to; its conversation is above that.
        #expect(SearchRules.title(of: hit(Types.message, in: "m1", path: ["root", "harbor", "eng"]), places: places, name: name) == "Maya Okafor in #engineering")
        #expect(SearchRules.title(of: hit(Types.message, in: "dm", path: ["root"]), places: places, name: name) == "Maya Okafor")
        #expect(SearchRules.title(of: hit(Types.mail, in: "box", title: "  "), places: places, name: name) == "Untitled")
    }

    @Test func aResultIsPlacedByTheNamedPlacesAboveIt() {
        #expect(SearchRules.place(of: hit(Types.document, in: "plans", path: ["root", "harbor"]), places: places) == "Harbor › Plans")
        #expect(SearchRules.place(of: hit(Types.message, in: "eng", path: ["root", "harbor", "eng"]), places: places) == "Harbor › #engineering")
        #expect(SearchRules.place(of: hit(Types.message, in: "dm", path: ["root"]), places: places) == "Direct message with Maya Okafor")
        // Where nothing above it is known, the app it is in.
        #expect(SearchRules.place(of: hit(Types.mail, in: "box", path: ["root"]), places: places) == "Mail")
        #expect(SearchRules.app(of: Types.issueComment) == .issues && SearchRules.app(of: Types.file) == .docs && SearchRules.app(of: "acme.thing") == .search)
    }

    @Test func whenSaysTheTimeTodayThenTheDay() throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .current
        let now = try #require(calendar.date(from: DateComponents(year: 2026, month: 12, day: 14, hour: 15)))
        let yesterday = now.addingTimeInterval(-86_400)
        #expect(SearchRules.when(yesterday, now: now, calendar: calendar) == "Yesterday")
        #expect(SearchRules.when(now.addingTimeInterval(-3_600), now: now, calendar: calendar) == now.addingTimeInterval(-3_600).formatted(date: .omitted, time: .shortened))
        let lastYear = try #require(calendar.date(from: DateComponents(year: 2025, month: 3, day: 2)))
        #expect(SearchRules.when(lastYear, now: now, calendar: calendar).contains("2025"))
        #expect(SearchRules.count(2, more: false) == "2 results" && SearchRules.count(50, more: true) == "More than 50 results")
    }

    @Test func aSearchIsDescribedByItsWordsThenItsFilters() {
        var query = SearchRules.Query(text: "invoice")
        #expect(SearchRules.describe(query, places: places, name: name) == "invoice")
        query.types = SearchRules.Kind.documents.types
        query.within = "harbor"
        query.author = "maya"
        query.hasAttachment = true
        #expect(SearchRules.describe(query, places: places, name: name) == "invoice · Documents · in Harbor · from Maya Okafor · with attachments")
        #expect(SearchRules.describe(SearchRules.Query(), places: places, name: name) == "Everything")
    }

    @Test func goToGroupsItsEntriesAndSaysWhatAndWhereEachIs() {
        let items = [
            GoToRules.Item(kind: .object, id: "d", name: "Invoicing", typeName: Types.document, parent: "plans"),
            GoToRules.Item(kind: .container, id: "eng", name: "engineering", typeName: Types.channel, parent: "harbor"),
            GoToRules.Item(kind: .person, id: "maya", name: "Maya Okafor", typeName: nil, parent: nil),
            GoToRules.Item(kind: .savedSearch, id: "s", name: "Maya’s documents", typeName: nil, parent: nil),
        ]
        let sections = GoToRules.sections(items)
        #expect(sections.map(\.title) == ["Places", "People", "Saved Searches", "Found on the Server"])
        #expect(sections.flatMap(\.items).map(\.id) == ["eng", "maya", "s", "d"])
        #expect(GoToRules.name(of: items[1]) == "#engineering")
        #expect(GoToRules.detail(of: items[1], places: places, saved: [], name: name) == "Channel in Harbor")
        #expect(GoToRules.detail(of: items[0], places: places, saved: [], name: name) == "Document in Plans")
        var query = SearchRules.Query()
        query.author = "maya"
        query.types = SearchRules.Kind.documents.types
        let saved = [SearchRules.Saved(id: "s", name: "Maya’s documents", query: query, pending: false)]
        #expect(GoToRules.detail(of: items[3], places: places, saved: saved, name: name) == "Documents · from Maya Okafor")
        #expect(GoToRules.detail(of: items[2], places: places, saved: [], name: name) == "")
    }

    @Test func goToMovesThroughItsRowsToSearchingEverything() {
        let model = GoToModel()
        #expect(model.everythingChosen)
        model.move(by: 1)
        model.move(by: -3)
        #expect(model.chosen == 0)
    }

    @Test func searchMovesThroughWhatWasFoundAndClearsItsFilters() {
        let model = SearchModel()
        model.query.text = "invoice"
        model.choose(.channels)
        model.query.states = ["archived"]
        model.choose(.documents)
        #expect(model.query.states.isEmpty && model.query.types == [Types.document])
        model.choose(.week, now: Date(timeIntervalSince1970: 1_800_000_000))
        #expect(model.query.modifiedFrom != nil && model.period == .week)
        model.clearFilters()
        #expect(model.query == SearchRules.Query(text: "invoice") && model.period == .any)
        model.choose(from: nil, before: nil)
        #expect(model.period == .any && model.query.modifiedFrom == nil)
    }
}
