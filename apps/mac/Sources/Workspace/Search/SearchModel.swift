import Foundation
import Observation

/// Search across every app, in a window of its own (spec 8.6; decisions 0035, 0078): the words
/// and filters, what the server found for them, and the person's saved and recent searches,
/// which are read live, so a change made on another device shows.
@Observable
final class SearchModel {
    /// What is searched for. A change asks again a moment later, so that typing a word is one
    /// question.
    var query = SearchRules.Query() {
        didSet { if query != oldValue { changed() } }
    }

    /// The period the dates were chosen as. Dates that came another way, as in a saved
    /// search, are chosen ones.
    private(set) var period = SearchRules.Period.any

    /// What was found for `query`; nothing until it has been asked.
    private(set) var found: SearchRules.Page?
    /// The query `found` is for.
    private(set) var foundFor: SearchRules.Query?
    private(set) var loadingMore = false
    private(set) var searching = false
    var failure: String?

    private(set) var saved: [SearchRules.Saved] = []
    private(set) var recent: [SearchRules.Query] = []
    /// The saved search shown, while its query is unchanged.
    private(set) var chosenSaved: String?
    /// The containers the person can see, to search within.
    private(set) var containers: [SearchRules.Place] = []
    /// The people in the org, to search by.
    private(set) var people: [Person] = []
    /// The result last opened, or moved to with the arrow keys.
    var selected: String?

    private var core: Core?
    private var account: Account?
    private var watches: [String] = []
    private var asking: Task<Void, Never>?

    private struct Directory: Decodable {
        let navigation: [SearchRules.Place]
        let people: [Person]
    }

    var me: String? { account?.user }
    var orgName: String { account?.orgName ?? "" }

    /// The saved search shown, if the query is still its.
    var shownSaved: SearchRules.Saved? {
        guard let chosenSaved, let saved = saved.first(where: { $0.id == chosenSaved }), saved.query == query else { return nil }
        return saved
    }

    /// Follows `account`'s saved and recent searches and directory through `core`; with no
    /// account, shows nothing.
    func use(_ core: Core?, _ account: Account?) async {
        guard let core, let account else {
            reset()
            return
        }
        guard self.account?.id != account.id || self.core !== core else { return }
        reset()
        self.core = core
        self.account = account
        do {
            let saved = try await core.watch(["kind": "savedSearches"], as: [SearchRules.Saved].self) { [weak self] in self?.saved = $0 }
            watches.append(saved.id)
            self.saved = saved.first
            let recent = try await core.watch(["kind": "recentSearches"], as: [SearchRules.Query].self) { [weak self] in self?.recent = $0 }
            watches.append(recent.id)
            self.recent = recent.first
            let directory = try await core.watch(["kind": "directory"], as: Directory?.self) { [weak self] in self?.apply($0) }
            watches.append(directory.id)
            apply(directory.first)
        } catch {
            failure = error.said
        }
        // A search asked for before the account was ready is asked now.
        if !query.isEmpty { changed(at: .zero) }
    }

    private func apply(_ directory: Directory?) {
        containers = (directory?.navigation ?? []).filter { $0.parent != nil }.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
        people = (directory?.people ?? []).filter(\.active).sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    private func reset() {
        for watch in watches { core?.unwatch(watch) }
        watches = []
        asking?.cancel()
        core = nil
        account = nil
        saved = []
        recent = []
        containers = []
        people = []
        found = nil
        foundFor = nil
        failure = nil
        chosenSaved = nil
    }

    // MARK: Asking

    private func changed(at delay: Duration = .milliseconds(300)) {
        asking?.cancel()
        failure = nil
        let asked = query
        guard !asked.isEmpty else {
            found = nil
            foundFor = nil
            searching = false
            return
        }
        guard let core else { return }
        searching = true
        asking = Task { [weak self] in
            if delay > .zero { try? await Task.sleep(for: delay) }
            guard !Task.isCancelled else { return }
            do {
                let began = ContinuousClock.now
                let page: SearchRules.Page = try await core.request("search", ["query": asked.asked])
                guard !Task.isCancelled, let self, self.query == asked else { return }
                Measure.record("search", since: began)
                self.found = page
                self.foundFor = asked
                self.selected = nil
            } catch {
                guard !Task.isCancelled, let self, self.query == asked else { return }
                self.found = SearchRules.Page()
                self.foundFor = asked
                self.failure = error.said
            }
            self?.searching = false
        }
    }

    /// Reads the next page of what was found.
    func more() {
        guard let page = found, let next = page.next, let asked = foundFor, !loadingMore, let core else { return }
        loadingMore = true
        Task {
            defer { loadingMore = false }
            do {
                let more: SearchRules.Page = try await core.request("search", ["query": asked.asked, "after": next])
                guard foundFor == asked else { return }
                found = SearchRules.Page(hits: page.hits + more.hits, next: more.next)
            } catch {
                failure = error.said
            }
        }
    }

    // MARK: Filters

    func choose(_ kind: SearchRules.Kind) {
        query.types = kind.types
        // Only channels have the states searched by.
        if kind != .channels { query.states = [] }
    }

    func choose(_ period: SearchRules.Period, now: Date = .now) {
        self.period = period
        guard period != .chosen else { return }
        query.modifiedFrom = period.start(now: now).map(SearchRules.stamp)
        query.modifiedTo = nil
    }

    /// Dates chosen by hand: changed from the start of `from`, and before the end of `before`.
    func choose(from: Date?, before: Date?, calendar: Calendar = .current) {
        period = from == nil && before == nil ? .any : .chosen
        query.modifiedFrom = from.map { SearchRules.stamp(calendar.startOfDay(for: $0)) }
        query.modifiedTo = before.flatMap { calendar.date(byAdding: .day, value: 1, to: calendar.startOfDay(for: $0)) }.map(SearchRules.stamp)
    }

    func clearFilters() {
        query = query.unfiltered
        period = .any
    }

    // MARK: Saved and recent searches

    /// Shows a search asked for from elsewhere: Go To's words, say.
    func show(_ asked: SearchRules.Query) {
        chosenSaved = nil
        period = asked.modifiedFrom == nil && asked.modifiedTo == nil ? .any : .chosen
        query = asked
        if !asked.isEmpty { changed(at: .zero) }
    }

    func open(_ search: SearchRules.Saved) {
        show(search.query)
        chosenSaved = search.id
    }

    /// Opens a saved search by its id: Go To's entry.
    func open(saved id: String) {
        if let search = saved.first(where: { $0.id == id }) { open(search) }
    }

    /// Keeps the search among the recent ones: the person acted on it.
    func remember() {
        let asked = query
        guard !asked.isEmpty, let core else { return }
        Task {
            do {
                try await core.perform("rememberSearch", ["query": asked.asked])
            } catch {
                failure = error.said
            }
        }
    }

    /// Saves the search under a name. It is then the one shown.
    func save(as name: String) {
        let name = name.trimmed
        guard !name.isEmpty, !query.isEmpty, let core else { return }
        let asked = query
        Task {
            do {
                let id: String = try await core.request("saveSearch", ["name": name, "query": asked.asked])
                if query == asked { chosenSaved = id }
            } catch {
                failure = error.said
            }
        }
    }

    func delete(_ search: SearchRules.Saved) {
        guard let core else { return }
        if chosenSaved == search.id { chosenSaved = nil }
        Task {
            do {
                try await core.perform("deleteSavedSearch", ["saved": search.id])
            } catch {
                failure = error.said
            }
        }
    }

    func clearRecent() {
        guard let core else { return }
        Task {
            do {
                try await core.perform("clearRecentSearches")
            } catch {
                failure = error.said
            }
        }
    }

    // MARK: Moving through the results

    /// Moves the chosen result up or down.
    func move(by step: Int) {
        guard let hits = found?.hits, !hits.isEmpty else { return }
        let at = selected.flatMap { id in hits.firstIndex { $0.id == id } }
        let next = at.map { min(max($0 + step, 0), hits.count - 1) } ?? (step > 0 ? 0 : hits.count - 1)
        selected = hits[next].id
    }
}
