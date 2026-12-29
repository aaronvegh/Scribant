import Foundation
import Observation

/// Issues' window: the lists the user can see, the one that is chosen, the place in it that
/// is shown, and the issue that is open (spec 8.11, decision 0104).
@Observable
final class IssuesModel {
    /// How a place's issues are laid out.
    enum Layout: String {
        case list, board
    }

    private(set) var navigation = IssuesNavigation()
    /// The chosen list's id. One list is shown at a time.
    private(set) var listID: String?
    private(set) var place = IssuePlace.view(.open)
    var narrowing = IssueNarrowing() {
        didSet { if narrowing != oldValue { follow() } }
    }
    var layout = Layout.list {
        didSet {
            remember()
            // A board asks for what was fixed lately, too.
            if layout != oldValue { follow() }
        }
    }
    /// The place's issues, newest first.
    private(set) var shown = IssueListView()
    private(set) var shownLoaded = false
    /// The issue chosen in the list or on the board.
    var selection: String? {
        didSet { if selection != oldValue { open(selection) } }
    }
    /// The issue that is open.
    private(set) var thread: IssueThread?
    /// Whether the user may change the chosen list: its name, components and milestones.
    private(set) var canEditList = false
    private(set) var loaded = false
    var failure: String?
    /// The list being made or changed, in a sheet over the window.
    var listSheet: ListSheet?

    /// Which list a sheet is about.
    enum ListSheet: Identifiable {
        case new
        case edit(IssueList)

        var id: String { list?.id ?? "new" }

        var list: IssueList? {
            if case .edit(let list) = self { return list }
            return nil
        }
    }

    private(set) var account: Account?
    private(set) var names = Names()
    private(set) var pictures = Pictures()
    private(set) var core: Core?
    private var navigationWatch: String?
    private var listWatch: String?
    /// Counts the lists asked for, so that an answer for one no longer shown is dropped.
    private var asked = 0
    /// A list just made, to show once the navigation holds it.
    private var made: String?

    // MARK: Starting

    /// Shows `account`'s issues, read through `core`; with no account, shows nothing.
    func use(_ core: Core?, _ account: Account?, names: Names, pictures: Pictures) async {
        guard let core, let account else {
            reset()
            return
        }
        if self.account?.id == account.id, self.core === core {
            self.account = account
            return
        }
        reset()
        self.core = core
        self.account = account
        self.names = names
        self.pictures = pictures
        if let kept = UserDefaults.standard.string(forKey: "issues.layout.\(account.id)").flatMap(Layout.init(rawValue:)) { layout = kept }
        do {
            let watched = try await core.watch(["kind": "issuesNavigation"], as: IssuesNavigation.self) { [weak self] in self?.apply($0) }
            navigationWatch = watched.id
            apply(watched.first)
            loaded = true
            Measure.ready("issues")
        } catch {
            failure = error.said
        }
    }

    private func reset() {
        thread?.stop()
        thread = nil
        core = nil
        account = nil
        navigation = IssuesNavigation()
        listID = nil
        place = .view(.open)
        narrowing = IssueNarrowing()
        shown = IssueListView()
        shownLoaded = false
        selection = nil
        canEditList = false
        loaded = false
        failure = nil
        navigationWatch = nil
        listWatch = nil
        made = nil
    }

    private func apply(_ navigation: IssuesNavigation) {
        let before = list
        self.navigation = navigation
        // What the user may do to the list is asked again as it changes: one just made is
        // theirs to edit only once the server has it.
        if let before, let now = list, now != before, now.pending != before.pending || !canEditList { readVerbs() }
        // A list just made is shown as soon as it is among the lists.
        if let made, navigation.lists.contains(where: { $0.id == made }) {
            self.made = nil
            choose(list: made)
            return
        }
        if let list, IssueRules.holds(place, in: list) { return }
        if let list {
            // Its milestone or component is gone: back to what is open.
            choose(.view(.open), in: list.id)
        } else if let kept = remembered, let list = navigation.lists.first(where: { $0.id == kept.list }) {
            choose(IssueRules.holds(kept.place, in: list) ? kept.place : .view(.open), in: list.id)
        } else if let first = navigation.lists.first {
            choose(.view(.open), in: first.id)
        } else {
            listID = nil
        }
    }

    // MARK: The list and the place

    /// The chosen list.
    var list: IssueList? { navigation.lists.first { $0.id == listID } }

    /// Whether the user may make a list: there is a space to make it in.
    var canMakeList: Bool { !navigation.spaces.isEmpty }

    private struct Remembered: Codable {
        let list: String
        let place: IssuePlace
    }

    private var rememberedKey: String? { account.map { "issues.place.\($0.id)" } }

    private var remembered: Remembered? {
        guard let rememberedKey, let data = UserDefaults.standard.data(forKey: rememberedKey) else { return nil }
        return try? JSONDecoder().decode(Remembered.self, from: data)
    }

    private func remember() {
        guard let account else { return }
        UserDefaults.standard.set(layout.rawValue, forKey: "issues.layout.\(account.id)")
        if let rememberedKey, let listID, let data = try? JSONEncoder().encode(Remembered(list: listID, place: place)) {
            UserDefaults.standard.set(data, forKey: rememberedKey)
        }
    }

    /// Shows another list, at what is open in it.
    func choose(list id: String) {
        guard id != listID else { return }
        choose(.view(.open), in: id)
    }

    /// Shows a place of the chosen list. What narrowed the last place is let go, and the
    /// open issue is closed.
    func choose(_ place: IssuePlace) {
        guard let listID, place != self.place else { return }
        choose(place, in: listID)
    }

    private func choose(_ place: IssuePlace, in list: String) {
        let changed = list != listID
        listID = list
        self.place = place
        selection = nil
        shown = IssueListView()
        shownLoaded = false
        if narrowing != IssueNarrowing() {
            // Setting it follows the place.
            narrowing = IssueNarrowing()
        } else {
            follow()
        }
        remember()
        if changed {
            canEditList = false
            readVerbs()
        }
    }

    /// Reads the place's issues, and follows them.
    private func follow() {
        guard let core, let listID else { return }
        if let listWatch { core.unwatch(listWatch) }
        listWatch = nil
        asked += 1
        let asking = asked
        let query: [String: Any] = ["kind": "issueList", "list": listID, "filter": IssueRules.filter(for: place, narrowing, board: layout == .board)]
        let request = core.begin("watch", ["query": query])
        Task {
            do {
                let watched = try await core.watch(begun: request, as: IssueListView.self) { [weak self] shown in
                    guard self?.asked == asking else { return }
                    self?.apply(shown)
                }
                guard asked == asking else {
                    core.unwatch(watched.id)
                    return
                }
                listWatch = watched.id
                apply(watched.first)
                shownLoaded = true
            } catch {
                failure = error.said
            }
        }
    }

    private func apply(_ shown: IssueListView) {
        self.shown = shown
        names.need(shown.issues.flatMap { [$0.reporter] + ($0.assignee.map { [$0] } ?? []) })
    }

    /// Whether the user may edit the chosen list.
    private func readVerbs() {
        guard let core, let listID else {
            canEditList = false
            return
        }
        Task {
            struct Verbs: Decodable {
                let verbs: [String]
            }
            let verbs: Verbs? = try? await core.request("verbs", ["object": listID])
            if self.listID == listID { canEditList = verbs?.verbs.contains("edit") ?? false }
        }
    }

    /// The milestone that is shown, when the place is one.
    var milestone: IssueMilestone? {
        guard case .milestone(let id) = place else { return nil }
        return list?.milestones.first { $0.id == id }
    }

    /// The milestones the sidebar lists: those that are open, and the one shown if it is closed.
    var milestones: [IssueMilestone] {
        (list?.milestones ?? []).filter { !$0.closed || place == .milestone($0.id) }
    }

    /// The place's issues in a status, as a list's group or a board's column.
    func issues(in status: String) -> [IssueSummary] {
        shown.issues.filter { $0.status == status }
    }

    /// Moves the selection through the list, in the order it shows its issues.
    func move(by step: Int) {
        let order = IssueRules.groups(of: shown.issues).flatMap { issues(in: $0) }.map(\.id)
        guard !order.isEmpty else { return }
        guard let current = selection.flatMap(order.firstIndex(of:)) else {
            selection = step > 0 ? order.first : order.last
            return
        }
        selection = order[min(max(current + step, 0), order.count - 1)]
    }

    // MARK: The issue

    private func open(_ id: String?) {
        guard id != thread?.id else { return }
        thread?.stop()
        thread = nil
        guard let id, let thread = self.thread(for: id) else { return }
        self.thread = thread
        thread.start()
    }

    /// An issue's model, for the window or for a window that edits it.
    func thread(for issue: String) -> IssueThread? {
        guard let core else { return nil }
        return IssueThread(issue, issues: self, core: core)
    }

    /// Shows an issue wherever it is: its list, at what is open or closed, and the issue.
    func reveal(_ issue: IssueSummary) {
        if issue.list != listID || !shown.issues.contains(where: { $0.id == issue.id }) {
            choose(issue.done ? .view(.closed) : (issue.status == "triage" ? .view(.triage) : .view(.open)), in: issue.list)
        }
        selection = issue.id
    }

    /// Shows an issue by its id, from somewhere else in the app: a ticket that reports it.
    func show(issue id: String) async {
        guard let core else { return }
        struct Read: Decodable {
            let value: IssueDetail?
        }
        let read: Read? = try? await core.request("read", ["query": ["kind": "issue", "issue": id]])
        if let issue = read?.value?.issue {
            reveal(issue)
        } else {
            failure = ThisDevice.says(mac: String(localized: "That issue is not on this Mac, or you can no longer see it."), pad: String(localized: "That issue is not on this iPad, or you can no longer see it."), phone: String(localized: "That issue is not on this iPhone, or you can no longer see it."))
        }
    }

    // MARK: What the person does

    // MARK: The board

    /// Cards dropped on a column take its status, once the core says the user may change
    /// them: the list's editors, and the issue's assignee. What may not be changed is said,
    /// and stays where it was.
    func move(_ drags: [IssueDrag], to status: String) {
        guard let core else { return }
        let moving = drags.filter { $0.status != status }
        guard !moving.isEmpty else { return }
        Task {
            var refused: String?
            for drag in moving {
                struct Verbs: Decodable {
                    let verbs: [String]
                }
                let verbs: Verbs? = try? await core.request("verbs", ["object": drag.issue])
                if verbs?.verbs.contains("edit") == true {
                    perform("setIssueStatus", ["issue": drag.issue, "status": status])
                } else if refused == nil {
                    refused = drag.issue
                }
            }
            guard let refused else { return }
            let key = shown.issues.first { $0.id == refused }?.key
            failure = IssueWords.cannotMove(key)
        }
    }

    // MARK: From the list

    /// Changes an issue from the list or a card, without opening it, once the core says the
    /// user may: the list's editors, and the issue's assignee. What may not be changed is said.
    private func change(_ issue: IssueSummary, _ op: String, _ parameters: [String: Any]) {
        guard let core else { return }
        Task {
            struct Verbs: Decodable {
                let verbs: [String]
            }
            let verbs: Verbs? = try? await core.request("verbs", ["object": issue.id])
            if verbs?.verbs.contains("edit") == true {
                perform(op, parameters)
            } else {
                failure = IssueWords.cannotChange(issue.key)
            }
        }
    }

    func setStatus(_ status: String, of issue: IssueSummary) {
        guard status != issue.status else { return }
        change(issue, "setIssueStatus", ["issue": issue.id, "status": status])
    }

    func setSeverity(_ severity: String?, of issue: IssueSummary) {
        guard severity != issue.severity else { return }
        change(issue, "updateIssue", ["issue": issue.id, "changes": ["severity": severity ?? NSNull()] as [String: Any]])
    }

    func assignToMe(_ issue: IssueSummary) {
        guard let me = account?.user, issue.assignee != me, !issue.done else { return }
        change(issue, "updateIssue", ["issue": issue.id, "changes": ["assignee": me]])
    }

    /// Whether an issue can be marked fixed from the list: it is being worked on, not waiting
    /// for triage. Whether the user may is asked as it is done.
    func canMarkFixed(_ issue: IssueSummary) -> Bool { !issue.done && issue.status != "triage" }

    func canTake(_ issue: IssueSummary) -> Bool { issue.assignee != account?.user && !issue.done }

    // MARK: Mentions

    /// Whom an "@" being typed in an issue or a comment could mean: the org's people. A group
    /// is not offered, since Issues tells the people a mention names, not a group's members.
    func mentions(for text: String) -> [ChatRules.Mention] {
        ChatRules.mentions(for: text, people: Array(names.people.values), groups: [], me: account?.user ?? "", channel: false)
    }

    /// The names a mention can be of, to show those written as mentions.
    var mentionNames: [String] { names.people.values.filter(\.active).map(\.name) }

    func perform(_ op: String, _ parameters: [String: Any] = [:]) {
        guard let core else { return }
        Task {
            do {
                try await core.perform(op, parameters)
            } catch {
                failure = error.said
            }
        }
    }

    /// Files an issue in a list, in typed words. Its id, and the issue is shown.
    @discardableResult
    func file(_ written: IssueWritten, in list: String) async -> String? {
        guard let core, written.canFile else { return nil }
        do {
            var fields: [String: Any] = ["title": written.title.trimmed, "attachments": written.files.map(\.id)]
            if !written.text.trimmed.isEmpty { fields["text"] = written.text }
            fields["component"] = written.component
            fields["milestone"] = written.milestone
            let id: String = try await core.request("fileIssue", ["list": list, "fields": fields])
            if list != listID { choose(.view(.triage), in: list) }
            selection = id
            return id
        } catch {
            failure = error.said
            return nil
        }
    }

    /// Makes an issue list in a space, and shows it.
    func makeList(_ written: IssueListWritten, in space: String) async {
        guard let core, written.valid else { return }
        do {
            var request: [String: Any] = ["space": space, "name": written.name.trimmed, "key": written.key, "components": written.cleanComponents]
            request["description"] = written.description.trimmed.isEmpty ? nil : written.description.trimmed
            let id: String = try await core.request("createIssueList", request)
            for milestone in written.milestones where !milestone.name.trimmed.isEmpty {
                var made: [String: Any] = ["list": id, "name": milestone.name.trimmed]
                made["due"] = milestone.due.map(IssueListWritten.day)
                try await core.perform("createMilestone", made)
            }
            if navigation.lists.contains(where: { $0.id == id }) {
                choose(list: id)
            } else {
                made = id
            }
        } catch {
            failure = error.said
        }
    }

    /// Saves what was changed of a list, and of its milestones: new ones are made, and
    /// those whose name, day or closing changed are changed.
    func save(_ written: IssueListWritten, of list: IssueList) {
        guard written.valid else { return }
        var changes: [String: Any] = [:]
        if written.name.trimmed != list.name { changes["name"] = written.name.trimmed }
        if written.key != list.key { changes["key"] = written.key }
        if written.description.trimmed != (list.description ?? "") { changes["description"] = written.description.trimmed }
        if written.cleanComponents != list.components { changes["components"] = written.cleanComponents }
        if !changes.isEmpty { perform("updateIssueList", ["list": list.id, "changes": changes]) }
        for milestone in written.milestones where !milestone.name.trimmed.isEmpty {
            let due = milestone.due.map(IssueListWritten.day)
            guard let id = milestone.id, let before = list.milestones.first(where: { $0.id == id }) else {
                var made: [String: Any] = ["list": list.id, "name": milestone.name.trimmed]
                made["due"] = due
                perform("createMilestone", made)
                continue
            }
            var changed: [String: Any] = [:]
            if milestone.name.trimmed != before.name { changed["name"] = milestone.name.trimmed }
            if due != before.due { changed["due"] = due ?? NSNull() }
            if milestone.closed != before.closed { changed["closed"] = milestone.closed }
            if !changed.isEmpty { perform("updateMilestone", ["milestone": id, "changes": changed]) }
        }
    }
}

/// An issue as it is written, to file or to save.
struct IssueWritten: Equatable {
    var title = ""
    var text = ""
    var component: String?
    var milestone: String?
    var files: [Attachment] = []

    var canFile: Bool { !title.trimmed.isEmpty && title.trimmed.count <= IssueWritten.longestTitle }
    var isEmpty: Bool { title.trimmed.isEmpty && text.trimmed.isEmpty && files.isEmpty }

    static let longestTitle = 200
    /// The most files an issue or a comment attaches (decision 0104).
    static let mostFiles = 20
}

/// An issue list as it is written, to make or to save.
struct IssueListWritten: Equatable {
    struct Milestone: Equatable, Identifiable {
        /// Its id, once it is made.
        var id: String?
        var name = ""
        var due: Date?
        var closed = false
        /// What tells the rows apart while they are edited.
        let row = UUID()
    }

    var name = ""
    var key = ""
    /// Whether the key was typed: until it is, it follows the name.
    var keyTyped = false
    var description = ""
    var components: [String] = []
    var milestones: [Milestone] = []

    static let mostComponents = 50

    init() {}

    /// A list as it is, to edit.
    init(_ list: IssueList) {
        name = list.name
        key = list.key
        keyTyped = true
        description = list.description ?? ""
        components = list.components
        milestones = list.milestones.map { Milestone(id: $0.id, name: $0.name, due: $0.due.flatMap(IssueListWritten.date), closed: $0.closed) }
    }

    /// Its components as they are kept: named, each once, in order.
    var cleanComponents: [String] {
        var seen = Set<String>()
        return components.map(\.trimmed).filter { !$0.isEmpty && seen.insert($0).inserted }
    }

    var valid: Bool {
        !name.trimmed.isEmpty && name.trimmed.count <= 80 && IssueRules.isKey(key) && cleanComponents.count <= Self.mostComponents
    }

    /// The name changed: the key follows it until one is typed.
    mutating func named() {
        if !keyTyped { key = IssueRules.key(from: name) }
    }

    /// A day as the core keeps it: `2026-12-04`.
    static func day(_ date: Date) -> String {
        let parts = Calendar(identifier: .gregorian).dateComponents([.year, .month, .day], from: date)
        return String(format: "%04d-%02d-%02d", parts.year ?? 0, parts.month ?? 0, parts.day ?? 0)
    }

    static func date(_ day: String) -> Date? {
        let calendar = Calendar(identifier: .gregorian)
        let parts = day.split(separator: "-").compactMap { Int($0) }
        guard parts.count == 3 else { return nil }
        return calendar.date(from: DateComponents(year: parts[0], month: parts[1], day: parts[2], hour: 12))
    }
}
