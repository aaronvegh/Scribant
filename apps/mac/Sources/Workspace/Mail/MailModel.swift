import Foundation
import Observation

/// Mail's window: the user's mailboxes, the list that is chosen, and the conversation that is
/// open (spec 8.3).
@Observable
final class MailModel {
    /// What the list shows.
    enum Place: Hashable, Codable {
        case list(mailbox: String, folder: MailFolder)
        /// The user's drafts, of every mailbox they write from.
        case drafts
        /// Mail from outside held for any of the user's mailboxes (decision 0100).
        case quarantine
    }

    /// Which of a list's conversations are shown.
    enum Filter: Hashable {
        case all, unread, needsReply
    }

    var navigation = MailNavigation()
    private(set) var place: Place?
    /// The chosen list, once it has been read. Until then, for a moment, it is the last one,
    /// kept on screen so that choosing a list does not blank the window; nothing acts on it.
    private(set) var list = MailList()
    /// Whether `list` is a Sent list, whose rows show who mail went to.
    private(set) var listIsSent = false
    /// The chosen list has been read.
    private(set) var listLoaded = false
    /// The chosen list is taking a while to read: the last one is cleared, and the wait shown.
    private(set) var listSlow = false
    /// Conversations filed out of the list shown, taken off it at once rather than when the
    /// list is next read, which on a large mailbox takes a moment.
    private var leaving: Set<String> = []
    /// Filings the core has not yet taken. Until it has, a list read may be from before
    /// them, and still hold what is leaving.
    private var filing = 0
    var filter = Filter.all
    /// Which of a support mailbox's tickets its Inbox shows.
    var ticketView = TicketView.all
    var search = ""
    /// The conversations chosen in the list.
    var selection: Set<String> = []
    /// The conversation shown: the one chosen, when one is.
    private(set) var thread: MailThread?
    /// A conversation opened from elsewhere, by a link or from an issue's report, whatever
    /// list is shown: on the iPhone and iPad it is shown over the list.
    private(set) var linked: MailThread?
    /// The user's drafts, the newest kept first; followed while Drafts is shown.
    private(set) var drafts: [MailDraft] = []
    /// The draft chosen in Drafts.
    var draft: String?
    private(set) var settings = MailSettings()
    private(set) var loaded = false
    private(set) var loadingOlder = false
    var failure: String?

    private(set) var account: Account?
    private(set) var names = Names()
    private(set) var core: Core?
    private var navigationWatch: String?
    private var listWatch: String?
    private var settingsWatch: String?
    private var askedForMailbox = false
    // MARK: Starting

    /// Shows `account`'s mail, read through `core`; with no account, shows nothing.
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
            let watched = try await core.watch(["kind": "mailNavigation"], as: MailNavigation.self) { [weak self] in self?.apply($0) }
            navigationWatch = watched.id
            apply(watched.first)
            let settings = try await core.watch(["kind": "mailSettings"], as: MailSettings.self) { [weak self] in self?.settings = $0 }
            settingsWatch = settings.id
            self.settings = settings.first
            loaded = true
        } catch {
            failure = error.said
        }
    }

    private func reset() {
        thread?.stop()
        thread = nil
        closeLinked()
        core = nil
        account = nil
        navigation = MailNavigation()
        place = nil
        list = MailList()
        listIsSent = false
        listLoaded = false
        listSlow = false
        leaving = []
        drafts = []
        draft = nil
        filter = .all
        search = ""
        selection = []
        loaded = false
        loadingOlder = false
        failure = nil
        navigationWatch = nil
        listWatch = nil
        settingsWatch = nil
        settings = MailSettings()
        askedForMailbox = false
    }

    private func apply(_ navigation: MailNavigation) {
        self.navigation = navigation
        // Opening Mail makes the user's own mailbox, once.
        if navigation.own == nil, !askedForMailbox {
            askedForMailbox = true
            perform("openMailbox")
        }
        if let place, Self.holds(place, in: navigation) { return }
        if let remembered = remembered, Self.holds(remembered, in: navigation) {
            choose(remembered, asked: false)
        } else if let own = navigation.own {
            choose(.list(mailbox: own.id, folder: .inbox), asked: false)
        }
    }

    /// Whether a place is still one of the user's: its mailbox, and its folder or label.
    static func holds(_ place: Place, in navigation: MailNavigation) -> Bool {
        if place == .drafts { return navigation.own != nil }
        // The Quarantine is a place only while something is held.
        if place == .quarantine { return navigation.quarantined > 0 }
        guard case .list(let mailbox, let folder) = place, let box = navigation.mailboxes.first(where: { $0.id == mailbox }) else { return false }
        switch folder {
        case .folder(let id): return box.own && navigation.folders.contains { $0.id == id }
        case .label(let id): return box.own && navigation.labels.contains { $0.id == id }
        case .trash: return box.own
        case .inbox, .sent, .archive, .starred: return true
        }
    }

    // MARK: The place

    private var rememberedKey: String? { account.map { "mail.place.\($0.id)" } }

    /// The place last chosen for this account, kept across launches.
    private var remembered: Place? {
        guard let rememberedKey, let data = UserDefaults.standard.data(forKey: rememberedKey) else { return nil }
        return try? JSONDecoder().decode(Place.self, from: data)
    }

    var mailbox: Mailbox? {
        guard case .list(let id, _) = place else { return nil }
        return navigation.mailboxes.first { $0.id == id }
    }

    var folder: MailFolder? {
        guard case .list(_, let folder) = place else { return nil }
        return folder
    }

    /// Shows a place's list: one the person `asked` for, or the one Mail opens at.
    func choose(_ place: Place, asked: Bool = true) {
        guard place != self.place, let core else { return }
        let began = ContinuousClock.now
        if let listWatch { core.unwatch(listWatch) }
        listWatch = nil
        self.place = place
        listLoaded = false
        listSlow = false
        leaving = []
        drafts = []
        draft = nil
        filter = .all
        ticketView = .all
        selection = []
        open(nil)
        if let rememberedKey, let data = try? JSONEncoder().encode(place) {
            UserDefaults.standard.set(data, forKey: rememberedKey)
        }
        Task {
            try? await Task.sleep(for: .milliseconds(250))
            guard self.place == place, !listLoaded else { return }
            list = MailList()
            listSlow = true
        }
        let query: [String: Any]
        switch place {
        case .drafts:
            list = MailList()
            followDrafts()
            return
        case .quarantine:
            query = ["kind": "mailQuarantine"]
        case .list(let mailbox, let folder):
            query = ["kind": "mailList", "mailbox": mailbox, "folder": folder.query]
        }
        let request = core.begin("watch", ["query": query])
        Task {
            do {
                let watched = try await core.watch(begun: request, as: MailList.self) { [weak self] list in
                    guard self?.place == place else { return }
                    self?.apply(list)
                }
                guard self.place == place else {
                    core.unwatch(watched.id)
                    return
                }
                listWatch = watched.id
                let arrived = ContinuousClock.now
                apply(watched.first)
                listLoaded = true
                listSlow = false
                if asked {
                    Measure.shown("switch-mailbox", since: began, arrived: arrived)
                } else {
                    Measure.ready("mail")
                }
            } catch {
                failure = error.said
            }
        }
    }

    /// Reads the user's drafts, and follows them, while Drafts is shown.
    private func followDrafts() {
        guard let core else { return }
        let request = core.begin("watch", ["query": ["kind": "mailDrafts"]])
        Task {
            do {
                let watched = try await core.watch(begun: request, as: [MailDraft].self) { [weak self] drafts in
                    guard self?.place == .drafts else { return }
                    self?.apply(drafts)
                }
                guard place == .drafts else {
                    core.unwatch(watched.id)
                    return
                }
                listWatch = watched.id
                apply(watched.first)
                listLoaded = true
                listSlow = false
            } catch {
                failure = error.said
            }
        }
    }

    private func apply(_ drafts: [MailDraft]) {
        self.drafts = drafts
        names.need(drafts.flatMap { $0.mail.to + $0.mail.cc + $0.mail.bcc }.filter { !MailWriting.looksLikeAddress($0) })
        if let draft, !drafts.contains(where: { $0.id == draft }) { self.draft = nil }
    }

    /// The drafts the search lets through.
    var draftsShown: [MailDraft] {
        let words = search.trimmed.lowercased()
        guard !words.isEmpty else { return drafts }
        return drafts.filter { draft in
            draft.mail.subject.lowercased().contains(words) || draft.words.lowercased().contains(words)
                || (draft.mail.to + draft.mail.cc + draft.mail.bcc).contains { names.name(of: $0).lowercased().contains(words) || $0.lowercased().contains(words) }
        }
    }

    /// Deletes a draft, and what it was scheduled for with it.
    func delete(draft id: String) {
        if draft == id {
            let shown = draftsShown
            let index = shown.firstIndex { $0.id == id }
            draft = index.flatMap { shown.indices.contains($0 + 1) ? shown[$0 + 1].id : ($0 > 0 ? shown[$0 - 1].id : nil) }
        }
        settle(id)
        perform("clearMailDraft", ["draft": id])
    }

    private func apply(_ list: MailList) {
        // Once every filing is taken, the list read is the truth: what the server refused is
        // back in it.
        if filing == 0 { leaving = [] }
        var list = list
        if !leaving.isEmpty { list.rows.removeAll { leaving.contains($0.id) } }
        self.list = list
        listIsSent = folder == .sent
        var principals: [String] = []
        for row in list.rows {
            principals += [row.from, row.author]
            principals += row.to
        }
        names.need(principals)
        // What left the list is no longer chosen.
        let held = Set(list.rows.map(\.id))
        if !selection.isSubset(of: held) { selection.formIntersection(held) }
    }

    // MARK: The list

    /// The list's conversations that the filter and the search let through.
    var rows: [MailRow] {
        let rows = Self.filtered(list.rows, by: showsTickets ? .all : filter, search: search, sent: listIsSent, names: names)
        guard showsTickets, let me = account?.user else { return rows }
        return rows.filter { ticketView.holds($0, me: me) }
    }

    /// A support mailbox's Inbox is shown by its tickets' states, in place of the usual filter.
    var showsTickets: Bool { mailbox?.ticketKey != nil && folder == .inbox }

    /// How many of the list's conversations a ticket view holds.
    func count(in view: TicketView) -> Int {
        guard let me = account?.user else { return 0 }
        return list.rows.count { view.holds($0, me: me) }
    }

    static func filtered(_ rows: [MailRow], by filter: Filter, search: String, sent: Bool, names: Names) -> [MailRow] {
        let words = search.trimmed.lowercased()
        return rows.filter { row in
            switch filter {
            case .all: break
            case .unread: guard row.unread else { return false }
            case .needsReply: guard sent ? row.waitingOnOthers != nil : row.needsReply else { return false }
            }
            guard !words.isEmpty else { return true }
            return row.subject.lowercased().contains(words) || row.snippet.lowercased().contains(words)
                || names.name(of: row.from).lowercased().contains(words)
        }
    }

    /// Where a run of chosen rows starts, and the end of it that the arrow keys move.
    private var anchor: String?
    private var lead: String?

    /// A click on a row. Alone, it is chosen; with ⌘, it is added or taken out; with ⇧, every
    /// row from the last one chosen to it is.
    func click(_ id: String, command: Bool, shift: Bool) {
        guard listLoaded else { return }
        selection = Self.clicked(id, command: command, shift: shift, selection: selection, anchor: &anchor, order: rows.map(\.id))
        lead = id
    }

    static func clicked(_ id: String, command: Bool, shift: Bool, selection: Set<String>, anchor: inout String?, order: [String]) -> Set<String> {
        if shift, let from = anchor.flatMap(order.firstIndex(of:)), let to = order.firstIndex(of: id) {
            return Set(order[min(from, to)...max(from, to)])
        }
        anchor = id
        guard command else { return [id] }
        var selection = selection
        if selection.remove(id) == nil { selection.insert(id) }
        return selection
    }

    /// The arrow keys: the next row or the one before is chosen; with ⇧, the run of chosen
    /// rows reaches to it.
    func move(by step: Int, extending: Bool) {
        let order = rows.map(\.id)
        guard listLoaded, !order.isEmpty else { return }
        guard let current = (lead ?? anchor).flatMap(order.firstIndex(of:)), !selection.isEmpty else {
            let first = step > 0 ? order[0] : order[order.count - 1]
            selection = [first]
            anchor = first
            lead = first
            return
        }
        let next = min(max(current + step, 0), order.count - 1)
        lead = order[next]
        if extending, let from = anchor.flatMap(order.firstIndex(of:)) {
            selection = Set(order[min(from, next)...max(from, next)])
        } else {
            anchor = order[next]
            selection = [order[next]]
        }
    }

    func selectAll() {
        guard listLoaded else { return }
        selection = Set(rows.map(\.id))
    }

    /// The row the arrow keys last moved to, to keep on screen.
    var leading: String? { lead }

    /// The rows chosen, in the list's order.
    var chosen: [MailRow] { list.rows.filter { selection.contains($0.id) } }

    /// The selection changed: one conversation chosen is shown.
    func selectionChanged() {
        open(selection.count == 1 ? selection.first : nil)
    }

    /// The row to choose once `leaving` have left the list: the one after them, or before.
    static func next(after leaving: Set<String>, in rows: [MailRow]) -> String? {
        guard let first = rows.firstIndex(where: { leaving.contains($0.id) }) else { return nil }
        if let after = rows[first...].first(where: { !leaving.contains($0.id) }) { return after.id }
        return rows[..<first].last?.id
    }

    /// Reads older mail back from the server, when the device does not hold it all.
    func loadOlder() {
        guard let core, let container = navigation.container, !loadingOlder else { return }
        loadingOlder = true
        Task {
            defer { loadingOlder = false }
            do {
                _ = try await core.request("loadOlder", ["conversation": container], as: Bool.self)
            } catch {
                failure = error.said
            }
        }
    }

    // MARK: The conversation

    var opened: String? { thread?.id }

    private func open(_ id: String?) {
        guard id != thread?.id else { return }
        thread?.stop()
        thread = nil
        guard let id, let thread = self.thread(for: id, in: mailbox?.id) else { return }
        self.thread = thread
        thread.start()
    }

    /// Opens a conversation from elsewhere, in the mailbox it is in.
    func show(conversation: String, in mailbox: String?) {
        guard linked?.id != conversation else { return }
        closeLinked()
        guard let thread = thread(for: conversation, in: mailbox) else { return }
        linked = thread
        thread.start()
    }

    /// Closes the conversation opened from elsewhere.
    func closeLinked() {
        linked?.stop()
        linked = nil
    }

    /// A conversation's model, for Mail's window or for a window of the conversation's own.
    func thread(for conversation: String, in mailbox: String?) -> MailThread? {
        guard let core else { return nil }
        return MailThread(conversation, in: navigation.mailboxes.first { $0.id == mailbox }, mail: self, core: core)
    }

    // MARK: What the person does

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

    /// Files conversations in the mailbox shown, and chooses the next one in the list.
    func file(_ rows: [MailRow], in folder: String) {
        guard let mailbox, !rows.isEmpty else { return }
        let ids = Set(rows.map(\.id))
        // Moved back to the Inbox from the Inbox's own list, or archived from Starred,
        // nothing leaves.
        let leaves = self.folder?.loses(filedIn: folder) ?? false
        if leaves, !selection.isDisjoint(with: ids) {
            selection = Self.next(after: ids, in: self.rows).map { [$0] } ?? []
            selectionChanged()
        }
        if leaves, let core {
            leaving.formUnion(ids)
            list.rows.removeAll { ids.contains($0.id) }
            filing += 1
            let items = rows.flatMap(\.items)
            Task {
                do {
                    try await core.perform("fileMail", ["items": items, "mailbox": mailbox.id, "folder": folder])
                } catch {
                    failure = error.said
                    leaving.subtract(ids)
                }
                filing -= 1
            }
            return
        }
        perform("fileMail", ["items": rows.flatMap(\.items), "mailbox": mailbox.id, "folder": folder])
    }

    func archive(_ rows: [MailRow]) { file(rows, in: "archive") }

    /// Whether conversations dragged from the list can be dropped on a list in the sidebar:
    /// the lists of the user's own mailbox that mail is filed in, and their labels. Nothing
    /// is dropped where it already is.
    func accepts(dropOn target: MailFolder) -> Bool {
        guard mailbox?.own == true, target != folder else { return false }
        if case .label = target { return true }
        return target.filedAs != nil
    }

    /// Conversations dragged from the list were dropped on a list in the sidebar: they are
    /// filed there, or given the label.
    @discardableResult
    func drop(_ conversations: [String], on target: MailFolder) -> Bool {
        guard listLoaded, accepts(dropOn: target) else { return false }
        let rows = list.rows.filter { conversations.contains($0.id) }
        guard !rows.isEmpty else { return false }
        if case .label(let id) = target {
            label(rows, with: id, on: true)
        } else if let folder = target.filedAs {
            file(rows, in: folder)
        }
        return true
    }

    /// What a drag of a row carries: every chosen row when it is one of them, or it alone.
    func dragged(from row: MailRow) -> MailDrag {
        MailDrag(conversations: selection.contains(row.id) ? chosen.map(\.id) : [row.id])
    }

    /// Chooses a conversation again when its list comes back, as it was when the window was
    /// last used.
    func restore(_ conversation: String?) {
        guard selection.isEmpty, let conversation, list.rows.contains(where: { $0.id == conversation }) else { return }
        click(conversation, command: false, shift: false)
    }

    /// Deletes conversations: to the Trash, or from the Trash for good, which the person is
    /// asked about first.
    func delete(_ rows: [MailRow]) { file(rows, in: folder == .trash ? "deleted" : "trash") }

    func emptyTrash() {
        guard listLoaded, folder == .trash else { return }
        file(list.rows, in: "deleted")
    }

    /// Lets held mail through to the Inbox, or deletes it; either way for everyone it
    /// reached. The next one held is chosen.
    func settle(held rows: [MailRow], release: Bool) {
        guard place == .quarantine, !rows.isEmpty else { return }
        let leaving = Set(rows.map(\.id))
        if !selection.isDisjoint(with: leaving) {
            selection = Self.next(after: leaving, in: self.rows).map { [$0] } ?? []
            selectionChanged()
        }
        for row in rows {
            perform(release ? "releaseHeldMail" : "deleteHeldMail", ["item": row.item])
        }
    }

    /// Marks conversations read, every item of them; or unread, the newest item someone else
    /// wrote, since what the person wrote is always read.
    func mark(_ rows: [MailRow], read: Bool) {
        let items = read ? rows.flatMap(\.items) : rows.compactMap(\.received)
        guard !items.isEmpty else { return }
        if !read { thread?.keepUnread(items) }
        perform("markMailRead", ["items": items, "read": read])
    }

    /// Stars conversations, on their newest item; or takes the star off every item.
    func star(_ rows: [MailRow], on: Bool) {
        for item in on ? rows.map(\.item) : rows.flatMap(\.items) {
            perform("starMail", ["item": item, "on": on])
        }
    }

    /// Labels conversations, on their newest item; or takes the label off every item.
    func label(_ rows: [MailRow], with label: String, on: Bool) {
        for item in on ? rows.map(\.item) : rows.flatMap(\.items) {
            perform("labelMail", ["item": item, "label": label, "on": on])
        }
    }

    // MARK: Writing in a window

    /// The mailbox new mail is from: the one mail is read in, or the user's own.
    private var sender: String? { mailbox?.id ?? navigation.own?.id }

    /// New mail, with its mailbox's signature under room to write.
    func newMail() async -> (mail: MailComposed, text: String) {
        var words = ""
        if let core, let signature = settings.signatures.first(where: { $0.mailbox == sender }),
           let text: String = try? await core.request("toMarkdown", ["body": signature.body.any]) {
            words = MailWriting.opening(signature: text)
        }
        return (MailComposed(from: sender), words)
    }

    /// A reply to an item, to its sender or to everyone on it, or a forward of it, to go on
    /// with in a window: from the mailbox the item is read in.
    func writing(_ kind: MailWriting.Kind, all: Bool = true, of item: MailItem, from mailbox: String? = nil) -> MailComposed {
        let from = mailbox ?? sender
        switch kind {
        case .reply:
            return MailWriting.reply(to: item, all: all, from: from, mine: MailWriting.mine(me: account?.user ?? "", navigation: navigation))
        case .forward:
            return MailWriting.forward(item, body: item.body?.json, from: from)
        }
    }

    /// Begins new mail. The draft to open a window on.
    func beginNew(to people: [String] = []) async -> String? {
        var opening = await newMail()
        opening.mail.to = people
        return await begin(opening.mail, text: opening.text)
    }

    /// Begins a reply to a conversation's newest item, to its sender or to everyone on it,
    /// or a forward of it. The draft to open a window on.
    func begin(_ kind: MailWriting.Kind, all: Bool = false, in thread: MailThread) async -> String? {
        guard let item = thread.answered else { return nil }
        let mail = writing(kind, all: all, of: item, from: thread.mailbox?.id)
        guard kind == .reply else { return await begin(mail) }
        return await begin(mail, text: await quoted(item, in: thread))
    }

    /// The words of mail being answered, quoted under room to write.
    private func quoted(_ item: MailItem, in thread: MailThread) async -> String? {
        guard let core, let body = item.body,
              let words: String = try? await core.request("toMarkdown", ["body": body.json.any])
        else { return nil }
        let text = MailWriting.quoting(words, by: thread.address(of: item), at: item.at)
        return text.isEmpty ? nil : text
    }

    /// Keeps mail as a new draft, for a window to open on. The draft's id.
    func begin(_ mail: MailComposed, text: String? = nil) async -> String? {
        guard let core else { return nil }
        do {
            var request: [String: Any] = ["mail": mail.parameters]
            request["text"] = text
            let draft: String = try await core.request("saveMailDraft", request)
            begun = begun.union([draft])
            return draft
        } catch {
            failure = error.said
            return nil
        }
    }

    /// A window's model for a draft.
    func compose(_ draft: String, fresh: Bool) -> ComposeModel? {
        core.map { ComposeModel(core: $0, draft: draft, fresh: fresh) }
    }

    /// A window's model for a draft: one begun for a window and not written in since is
    /// fresh, and closing its window deletes it.
    func compose(_ draft: String) -> ComposeModel? {
        guard let model = compose(draft, fresh: begun.contains(draft)) else { return nil }
        model.settled = { [weak self] in self?.settle(draft) }
        model.closed = { [weak self, weak model] in
            // Sent or deleted, it is gone, though its conversation lists it a moment longer.
            if model?.gone == true { self?.gone.insert(draft) }
            self?.composing.remove(draft)
        }
        composing.insert(draft)
        // A reply box that was going on with this draft leaves it to the window.
        for thread in threads.values { thread()?.yield(draft) }
        return model
    }

    /// The drafts open in windows: a conversation's reply box leaves those alone.
    private(set) var composing: Set<String> = []
    /// The drafts a window sent or deleted. A conversation still lists one until the server's
    /// word of it arrives, and its reply box must not take it up as a reply being written:
    /// the box showed what had just been sent (Aaron, 2026-12-22).
    private(set) var gone: Set<String> = []
    /// The conversations that are open, in any window.
    private var threads: [ObjectIdentifier: () -> MailThread?] = [:]

    func opened(_ thread: MailThread) {
        threads[ObjectIdentifier(thread)] = { [weak thread] in thread }
    }

    func closed(_ thread: MailThread) {
        threads[ObjectIdentifier(thread)] = nil
    }

    /// A plain copy of the draft's file being looked at, in Quick Look.
    var looking: URL?

    /// Looks at, opens or saves a file a draft attaches.
    func file(_ file: Attachment, _ what: FileAction) {
        guard let core, !file.restricted else { return }
        Task {
            do {
                switch what {
                case .look: looking = try await Files(core: core).copy(file.id)
                #if os(macOS)
                case .open: try await Files(core: core).open(file.id)
                case .save: _ = try await Files(core: core).save(file.id)
                #else
                // Quick Look on an iPhone or iPad opens a file in another app, or saves it.
                case .open, .save: looking = try await Files(core: core).copy(file.id)
                #endif
                }
            } catch {
                failure = error.said
            }
        }
    }

    enum FileAction {
        case look, open, save
    }

    private var begunKey: String? { account.map { "mail.begun.\($0.id)" } }

    /// The drafts begun for a window and not written in since. Kept across launches: a
    /// window that comes back with the app still knows its draft holds nothing of the
    /// person's.
    private var begun: Set<String> {
        get { Set(begunKey.flatMap { UserDefaults.standard.stringArray(forKey: $0) } ?? []) }
        set {
            guard let begunKey else { return }
            UserDefaults.standard.set(newValue.sorted(), forKey: begunKey)
        }
    }

    private func settle(_ draft: String) {
        if begun.contains(draft) { begun = begun.subtracting([draft]) }
    }

    /// The row of the conversation that is open.
    var openedRow: MailRow? { opened.flatMap { id in list.rows.first { $0.id == id } } }
}
