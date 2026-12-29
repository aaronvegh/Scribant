import Foundation
import Observation

/// Home's window: what needs the person, and the lists, for the org this Mac is in
/// (spec 8.6, decision 0078). The core decides what is in each and in what order.
@Observable
final class HomeModel {
    private(set) var overview = HomeOverview()
    private(set) var loaded = false
    var failure: String?

    private(set) var account: Account?
    private(set) var names = Names()
    private var core: Core?
    private var watch: String?

    /// The lists Home shows, in order (decision 0078).
    static let lists: [HomeList] = HomeList.allCases

    /// Shows `account`'s Home, read through `core`; with no account, shows nothing.
    func use(_ core: Core?, _ account: Account?, names: Names) async {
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
        do {
            let watched = try await core.watch(["kind": "home"], as: HomeOverview.self) { [weak self] in self?.apply($0) }
            watch = watched.id
            apply(watched.first)
            loaded = true
            Measure.ready("home")
        } catch {
            failure = error.said
        }
    }

    private func reset() {
        core = nil
        account = nil
        overview = HomeOverview()
        loaded = false
        failure = nil
        watch = nil
    }

    private func apply(_ overview: HomeOverview) {
        self.overview = overview
        // Mail is from a mailbox, which the directory names; a contact outside it is asked for.
        let mail = overview.waitingOnMe + overview.waitingOnOthers + overview.tickets
        names.need(mail.map(\.from) + overview.unread.flatMap(\.participants))
    }

    /// What needs the person, as cards: at most three.
    var needs: [HomeItem] {
        HomeWords.needs(in: overview, names: names, me: account)
    }

    /// The lists that have something in them, each with its rows.
    var lists: [(list: HomeList, items: [HomeItem])] {
        Self.lists.compactMap { list in
            let items = HomeWords.items(of: list, in: overview, names: names, me: account)
            return items.isEmpty ? nil : (list, items)
        }
    }
}
