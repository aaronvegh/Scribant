import SwiftUI

/// A message as the transcript shows it: where it stands in its author's run and its day.
struct Shown: Identifiable, Equatable {
    let message: Message
    let blocks: [Block]
    /// The first of a run of messages by one person.
    let startsRun: Bool
    /// The last of one.
    let endsRun: Bool
    /// Its day, when it is the first message of it.
    let day: Date?
    /// The first message the person has not read.
    let firstUnread: Bool
    let mine: Bool

    var id: String { message.id }

    /// A thread's replies stand apart from the message they reply to, under a rule: the
    /// message `apart` ends a run, and the one after it begins one.
    static func make(_ messages: [Message], me: String?, unreadAfter: String?, apart: String? = nil) -> [Shown] {
        let calendar = Calendar.current
        var marked = false
        return messages.enumerated().map { index, message in
            let before = index > 0 ? messages[index - 1] : nil
            let after = index + 1 < messages.count ? messages[index + 1] : nil
            func together(_ a: Message, _ b: Message) -> Bool {
                a.id != apart && a.author == b.author && a.notice == nil && b.notice == nil
                    && calendar.isDate(a.createdAt, inSameDayAs: b.createdAt)
                    && abs(b.createdAt.timeIntervalSince(a.createdAt)) < 5 * 60
            }
            let newDay = before.map { !calendar.isDate($0.createdAt, inSameDayAs: message.createdAt) } ?? true
            var unread = false
            if !marked, let unreadAfter, message.id > unreadAfter, message.author != me {
                unread = index > 0
                marked = true
            }
            return Shown(
                message: message,
                blocks: Block.blocks(of: message.body, people: true),
                startsRun: before.map { !together($0, message) } ?? true,
                endsRun: after.map { !together(message, $0) } ?? true,
                day: newDay ? message.createdAt : nil,
                firstUnread: unread,
                mine: message.author == me
            )
        }
    }
}

@Observable
final class ChatModel {
    var list = ConversationList()
    var entries: [String: Entry] = [:]
    var people: [String: Person] = [:]
    /// The org's groups, which an "@" can mean.
    var groups: [DirectoryGroup] = []
    var account: Account?
    var orgName = ""
    var loaded = false
    /// Why Chat cannot be shown.
    var failure: String?
    /// Why something the person asked for was not done, said over the window.
    var trouble: String?

    /// The conversation chosen in the sidebar.
    var selection: String?
    /// The conversation whose messages are shown: the one chosen, once its messages are in hand.
    var opened: String?
    var conversation: Conversation?
    var shown: [Shown] = []

    /// The thread open beside it.
    var threadRoot: String?
    var thread: [Shown] = []
    /// Whether something is shown beside the conversation: a thread, its details, or what
    /// is pinned in it.
    var sideOpen: Bool {
        get { threadRoot != nil || detailsOpen || showingPins }
        set {
            if !newValue {
                closeThread()
                closeDetails()
                closePins()
            }
        }
    }

    /// The pictures of attached files and of link previews.
    private(set) var pictures = Pictures()
    /// What to show of the links in messages, by link, once the core has said.
    private(set) var previews: [String: LinkPreview] = [:]
    @ObservationIgnored private var previewsAsked: Set<String> = []
    /// A plain copy of the file being looked at, in Quick Look.
    var looking: URL?

    /// How long the last switch of conversation took.
    var timing = ""
    /// A message being sent, while the app is measured: when, and the messages there before
    /// (decision 0089).
    @ObservationIgnored var measuringSend: [String: (began: ContinuousClock.Instant, known: Set<String>)] = [:]
    /// The conversation Chat chose itself as its window opened, not the person.
    @ObservationIgnored var opening: String?

    // What the person is doing to what is said (ChatWriting.swift).
    /// The user's own message being changed where it stands, and its words as typed.
    var editing: String?
    var editText = ""
    /// The message the user asked to delete, until they say yes or no.
    var deleting: Message?
    /// What the user may do in the open conversation.
    var verbs: Set<String> = []
    /// The files attached to what is being written, by where it will be said: a
    /// conversation, or the message a thread replies to.
    var attached: [String: [Attachment]] = [:]
    /// The files on their way to the server.
    var uploads: [DocsUpload] = []
    /// Whether the sheet that starts a conversation is shown.
    var startingConversation = false
    /// A conversation just made or asked for, chosen once the list has it.
    var wanted: String?
    /// What the composer of each conversation holds to discuss, from Discuss in Chat.
    var linked: [String: ChatRules.Linked] = [:]
    /// Something to discuss, asked for before Chat had its conversations.
    @ObservationIgnored var discussing: (linked: ChatRules.Linked, people: [String])?

    // Search (ChatSearch.swift).
    var search = "" {
        didSet { if search != oldValue { searchChanged() } }
    }
    var scope = ChatRules.Scope.everywhere {
        didSet { if scope != oldValue { searchChanged() } }
    }
    /// What the search found; nil while nothing is searched for, or the first answer is awaited.
    var found: ChatRules.Page?
    var searchFailure: String?
    @ObservationIgnored var searching: Task<Void, Never>?
    /// The message a search led to: brought into view, and marked for a moment.
    var landed: String?
    /// The message the open conversation is shown back to, when it is older than what shows.
    @ObservationIgnored var through: (conversation: String, message: String)?

    // Kept for later, and who is writing (ChatKeeping.swift).
    /// Whether Saved is shown in place of a conversation.
    var showingSaved = false
    var saved = SavedMessages()
    /// What is pinned in the open conversation, newest first, while the list is shown.
    var pins: [KeptMessage] = []
    var showingPins = false
    /// The others writing in the open conversation now.
    var typing: [String] = []
    /// A time being chosen: to send something later, or to be reminded of a message.
    var choosingTime: ChatRules.TimeChoice?
    @ObservationIgnored var savedWatch: String?
    @ObservationIgnored var pinsWatch: String?
    /// The conversation whose presence is followed: the open one.
    @ObservationIgnored var presenceOf: String?
    @ObservationIgnored var presenceListener: Int?
    /// Who is online in the org, and whether they are using a device now, while a person's
    /// card is shown; nil until the server has said.
    var online: [String: Bool]?
    /// How many cards are shown.
    @ObservationIgnored var cards = 0

    // Drafts and sending later (ChatLater.swift).
    /// What is being written, by where it will be said.
    var writing: [String: String] = [:]
    /// When each scheduled draft is to be sent, by where it will be said.
    var scheduled: [String: Date] = [:]
    /// Where the draft kept on the user's devices was put in the composer.
    @ObservationIgnored var restored: Set<String> = []
    @ObservationIgnored var draftSaves: [String: Task<Void, Never>] = [:]
    /// Where the user has a draft kept, to drop once what it holds is sent.
    @ObservationIgnored var drafted: Set<String> = []

    // Channels (ChatChannels.swift).
    /// Whether the open conversation's details are shown beside it.
    var detailsOpen = false
    var details: ChannelDetails?
    var makingChannel = false
    /// A private channel the user asked to leave, until they say yes or no.
    var leaving: Entry?
    @ObservationIgnored var detailsWatches: [String] = []
    /// The org's #home, which everyone is in and nobody leaves (decision 0061).
    var home: String?
    /// The org's spaces the user can see.
    var spaces: [DirectoryPlace] = []
    /// The channels the user can see, joined or not, archived ones too: a new name is checked
    /// against them (POL-4).
    var channels: [DirectoryPlace] = []
    /// How the user is notified of the open conversation, while a screen that offers to change
    /// it follows it: the level chosen there, if any, and the one it follows otherwise.
    var openLevel: (chosen: String?, inherited: String)?
    @ObservationIgnored var levelWatch: String?

    private(set) var core: Core?
    private var conversationWatch: String?
    /// Whether the open conversation is on this Mac, and how far it has come while it arrives
    /// (decision 0184).
    private(set) var holding: Holding?
    private var holdingWatch: String?
    private var threadWatch: String?
    private var uploadsWatch: String?
    private var window = 50
    var unreadAfter: String?
    private var kept: [String: [Shown]] = [:]
    private var keptOrder: [String] = []

    var openedEntry: Entry? { opened.flatMap { entries[$0] } }

    /// What waits for the person in Chat, as a count on its tab: the unread messages in their
    /// direct conversations, and the mentions of them in channels they have joined.
    var waiting: Int {
        list.direct.reduce(0) { $0 + $1.unread } + list.spaces.flatMap(\.channels).filter(\.joined).reduce(0) { $0 + $1.mentions }
    }

    // MARK: The sidebar

    /// A part of the sidebar: the starred, a space, or the direct conversations.
    struct Section: Identifiable {
        let id: String
        let title: String
        let rows: [Entry]
        /// How many more there are than are shown.
        let more: Int
    }

    /// What the search field holds: only conversations it names are listed.
    var filter = ""
    var everyDirect = false
    /// A conversation the sidebar is asked to bring into view: one reached from the keyboard.
    var revealed: String?
    var collapsed = Set(UserDefaults.standard.stringArray(forKey: "collapsedSections") ?? [])

    func isOpen(_ section: String) -> Bool { !filter.isEmpty || !collapsed.contains(section) }

    func toggle(_ section: String) {
        if collapsed.contains(section) { collapsed.remove(section) } else { collapsed.insert(section) }
        UserDefaults.standard.set(Array(collapsed), forKey: "collapsedSections")
    }

    private func listed(_ entry: Entry) -> Bool {
        if filter.isEmpty { return entry.joined && !entry.archived }
        return title(of: entry).localizedCaseInsensitiveContains(filter)
            || (entry.spaceName ?? "").localizedCaseInsensitiveContains(filter)
    }

    var sections: [Section] {
        var sections: [Section] = []
        let starred = list.starred.filter(listed)
        if !starred.isEmpty { sections.append(Section(id: "starred", title: "Starred", rows: starred, more: 0)) }
        for space in list.spaces {
            let channels = space.channels.filter(listed)
            if !channels.isEmpty { sections.append(Section(id: space.id, title: space.name, rows: channels, more: 0)) }
        }
        let directs = list.direct.filter(listed).sorted { ($0.lastMessageAt ?? .distantPast) > ($1.lastMessageAt ?? .distantPast) }
        if !directs.isEmpty {
            let few = everyDirect || !filter.isEmpty ? directs : Array(directs.prefix(12))
            sections.append(Section(id: "direct", title: "Direct Messages", rows: few, more: directs.count - few.count))
        }
        // Open channels the user is not in, to read and join.
        let others = list.others.filter { !$0.joined && !$0.archived && !$0.isDirect && (filter.isEmpty || listed($0)) }
            .sorted { title(of: $0).localizedStandardCompare(title(of: $1)) == .orderedAscending }
        if !others.isEmpty { sections.append(Section(id: "others", title: "Channels to Join", rows: others, more: 0)) }
        return sections
    }

    /// Opens the conversation after the one open, or before it, as the sidebar lists them.
    func move(by step: Int) {
        var seen = Set<String>()
        let rows = sections.filter { isOpen($0.id) }.flatMap(\.rows).filter { seen.insert($0.id).inserted }
        guard !rows.isEmpty else { return }
        let at = rows.firstIndex { $0.id == selection } ?? (step > 0 ? -1 : rows.count)
        selection = rows[min(max(at + step, 0), rows.count - 1)].id
        revealed = selection
    }

    func name(of person: String) -> String { people[person]?.name ?? "Someone" }

    /// What a conversation is called: a channel's name, or the others in a direct conversation.
    func title(of entry: Entry) -> String {
        if let name = entry.name { return name }
        let others = entry.participants.filter { $0 != account?.user }
        return others.isEmpty ? (account?.userName ?? "") : others.map(name(of:)).joined(separator: ", ")
    }

    // MARK: Starting

    /// Shows `account`'s conversations, read through `core`; with no account, shows nothing.
    /// The same account given again only brings its connection up to date.
    func use(_ core: Core?, _ account: Account?, pictures: Pictures? = nil) async {
        if let pictures { self.pictures = pictures }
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
        orgName = account.orgName
        do {
            let directory = try await core.watch(["kind": "directory"], as: Directory?.self) { [weak self] in self?.apply($0) }
            apply(directory.first)
            let list = try await core.watch(["kind": "conversations"], as: ConversationList.self) { [weak self] in self?.apply($0) }
            apply(list.first)
            if let uploads = try? await core.watch(["kind": "uploads"], as: [DocsUpload].self, onChange: { [weak self] in self?.uploads = $0 }) {
                uploadsWatch = uploads.id
                self.uploads = uploads.first
            }
            presenceListener = core.listen(for: .presence) { [weak self] container in
                guard let self, let container else { return }
                if container == presenceOf { readPresence() }
                if container == home { readPeople() }
            }
            loaded = true
            startDiscussion()
        } catch {
            failure = error.said
        }
    }

    /// Lets go of everything an account showed. Its watches ended with it.
    private func reset() {
        if let presenceListener { core?.stopListening(presenceListener) }
        presenceListener = nil
        stopPresence()
        cards = 0
        online = nil
        closeSaved()
        closePins()
        closeDetails()
        draftSaves.values.forEach { $0.cancel() }
        draftSaves = [:]
        writing = [:]
        scheduled = [:]
        restored = []
        drafted = []
        choosingTime = nil
        makingChannel = false
        leaving = nil
        home = nil
        spaces = []
        channels = []
        core = nil
        account = nil
        orgName = ""
        list = ConversationList()
        entries = [:]
        people = [:]
        loaded = false
        failure = nil
        trouble = nil
        selection = nil
        opened = nil
        conversation = nil
        shown = []
        threadRoot = nil
        thread = []
        conversationWatch = nil
        holdingWatch = nil
        holding = nil
        threadWatch = nil
        unreadAfter = nil
        kept = [:]
        keptOrder = []
        previews = [:]
        previewsAsked = []
        looking = nil
        groups = []
        editing = nil
        editText = ""
        deleting = nil
        verbs = []
        attached = [:]
        uploads = []
        uploadsWatch = nil
        startingConversation = false
        wanted = nil
        linked = [:]
        discussing = nil
        searching?.cancel()
        search = ""
        found = nil
        searchFailure = nil
        landed = nil
        through = nil
    }

    // MARK: Files and links

    /// Looks at a file a message attaches, without leaving Chat.
    func look(_ file: Attachment) {
        guard let core, !file.restricted else { return }
        Task {
            do {
                looking = try await Files(core: core).copy(file.id)
            } catch {
                trouble = error.said
            }
        }
    }

    #if os(macOS)
    /// Opens a file in the app that opens its kind.
    func open(_ file: Attachment) {
        guard let core, !file.restricted else { return }
        Task {
            do {
                try await Files(core: core).open(file.id)
            } catch {
                trouble = error.said
            }
        }
    }
    #endif

    #if os(macOS)
    /// Saves a file where the person chooses.
    func save(_ file: Attachment) {
        guard let core, !file.restricted else { return }
        Task {
            do {
                _ = try await Files(core: core).save(file.id)
            } catch {
                trouble = error.said
            }
        }
    }
    #endif

    /// The links in a message's words, once each, in order: those to pages, and those to
    /// things in the org.
    static func links(in body: RichNode?) -> [String] {
        var found: [String] = []
        func walk(_ node: RichNode) {
            for mark in node.marks ?? [] where mark.type == "link" {
                if let href = mark.attrs?["href"]?.text, !found.contains(href),
                   href.hasPrefix("https://") || href.hasPrefix("http://") || href.hasPrefix("coldline:") {
                    found.append(href)
                }
            }
            (node.content ?? []).forEach(walk)
        }
        if let body { walk(body) }
        return found
    }

    /// What to show of a link, once the core has said; asked for the first time it is wanted.
    /// A link with nothing to show, or asked for offline with nothing kept, shows nothing.
    func preview(of link: String) -> LinkPreview? {
        if let preview = previews[link] { return preview }
        guard let core, previewsAsked.insert(link).inserted else { return nil }
        Task {
            if let preview: LinkPreview = try? await core.request("linkPreview", ["link": link]), self.core === core {
                previews[link] = preview
            }
        }
        return nil
    }

    private func apply(_ directory: Directory?) {
        guard let directory else { return }
        orgName = directory.orgName
        people = Dictionary(directory.people.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        groups = directory.groups
        home = directory.home?.channel
        spaces = (directory.navigation ?? []).filter(\.isSpace)
        channels = (directory.navigation ?? []).filter { $0.typeName == ChatRules.channelType }
    }

    func apply(_ list: ConversationList) {
        self.list = list
        var entries: [String: Entry] = [:]
        for entry in list.spaces.flatMap(\.channels) + list.direct + list.others + list.starred {
            entries[entry.id] = entry
        }
        self.entries = entries
        follow(list.moved)
        Measure.ready("chat")
        // A conversation just started is chosen once the list has it.
        if let wanted, entries[wanted] != nil {
            self.wanted = nil
            selection = wanted
        }
    }

    /// A conversation started here that the people already had is theirs (spec 8.2): what was
    /// chosen, waited for, or being written in the first goes to the second.
    private func follow(_ moved: [String: String]) {
        guard !moved.isEmpty else { return }
        if let selection, let to = moved[selection] { self.selection = to }
        if let wanted, let to = moved[wanted] { self.wanted = to }
        for (from, to) in moved {
            ChatRules.move(&writing, from: from, to: to)
            ChatRules.move(&scheduled, from: from, to: to)
            ChatRules.move(&attached, from: from, to: to)
            ChatRules.move(&linked, from: from, to: to)
        }
    }

    // MARK: A conversation

    /// Opens a conversation: one the person `asked` for, or the one Chat opens at.
    func open(_ id: String?, asked: Bool = true) {
        if let conversationWatch { core?.unwatch(conversationWatch) }
        conversationWatch = nil
        if let holdingWatch { core?.unwatch(holdingWatch) }
        holdingWatch = nil
        holding = nil
        closeThread()
        // What is pinned stays beside it, for the conversation opened next.
        stopPins()
        stopPresence()
        window = 50
        cancelEdit()
        verbs = []
        if through?.conversation != id { through = nil }
        guard let id else {
            closePins()
            opened = nil
            conversation = nil
            shown = []
            return
        }
        unreadAfter = entries[id]?.readThrough
        let began = ContinuousClock.now
        // What was shown last time is there at once. Otherwise what is open stays until the
        // core's answer is in hand, a few milliseconds on, so the window is drawn once.
        if let kept = kept[id] {
            opened = id
            conversation = nil
            shown = kept
            if asked { Measure.shown("switch-conversation", since: began) }
        }
        watch(id, began: began, asked: asked)
        watchHolding(id)
    }

    /// Watches whether the conversation `id` is on this Mac: watching it opens it, so a channel
    /// not joined comes to the Mac, and the window says how far it has come (decision 0184).
    private func watchHolding(_ id: String) {
        guard let core else { return }
        Task {
            guard let watched = try? await core.watch(Holding.query(id), as: Holding.self, onChange: { [weak self] in
                guard self?.selection == id else { return }
                self?.holding = $0
            }) else { return }
            guard selection == id else {
                core.unwatch(watched.id)
                return
            }
            if let holdingWatch { core.unwatch(holdingWatch) }
            holdingWatch = watched.id
            holding = watched.first
        }
    }

    func watch(_ id: String, began: ContinuousClock.Instant?, asked: Bool = false) {
        guard let core else { return }
        // Sent now: the core reads the conversation while the sidebar draws its selection.
        var query: [String: Any] = ["kind": "conversation", "conversation": id, "newest": window]
        if let through, through.conversation == id { query["through"] = through.message }
        let request = core.begin("watch", ["query": query])
        Task {
            do {
                let watched = try await core.watch(begun: request, as: Conversation.self) { [weak self] in
                    self?.apply($0, to: id)
                }
                guard selection == id else {
                    core.unwatch(watched.id)
                    return
                }
                if let conversationWatch { core.unwatch(conversationWatch) }
                conversationWatch = watched.id
                let arrived = ContinuousClock.now
                apply(watched.first, to: id)
                if asked, let began { Measure.shown("switch-conversation", since: began, arrived: arrived) }
                readVerbs(of: id)
                watchPresence(of: id)
                if detailsOpen { showDetails() }
                if showingPins { openPins() }
                if let began {
                    let data = began.duration(to: .now)
                    DispatchQueue.main.async {
                        let drawn = began.duration(to: .now)
                        self.timing = "\(Self.milliseconds(data)) ms to the messages, \(Self.milliseconds(drawn)) ms to the screen"
                    }
                    markRead()
                }
            } catch {
                failure = error.said
            }
        }
    }

    private static func milliseconds(_ duration: Duration) -> String {
        let seconds = Double(duration.components.seconds) + Double(duration.components.attoseconds) / 1e18
        return String(format: "%.0f", seconds * 1000)
    }

    private func apply(_ conversation: Conversation, to id: String) {
        guard selection == id else { return }
        opened = id
        self.conversation = conversation
        took(conversation.draft, for: id)
        shown = Shown.make(conversation.messages, me: account?.user, unreadAfter: unreadAfter)
        if let sending = measuringSend[id], conversation.messages.contains(where: { $0.author == me && !sending.known.contains($0.id) }) {
            measuringSend[id] = nil
            Measure.shown("send", since: sending.began)
        }
        kept[id] = Array(shown.suffix(50))
        keptOrder.removeAll { $0 == id }
        keptOrder.append(id)
        if keptOrder.count > 40 { kept[keptOrder.removeFirst()] = nil }
    }

    /// Whether there are messages before those shown.
    var hasEarlier: Bool {
        guard let conversation else { return false }
        return conversation.olderHeld || !conversation.atStart
    }

    func showEarlier() {
        guard let id = opened, let conversation, let core else { return }
        window += 50
        if conversation.olderHeld {
            watch(id, began: nil)
        } else {
            Task {
                _ = try? await core.request("loadOlder", ["conversation": id], as: Bool.self)
                watch(id, began: nil)
            }
        }
    }

    func markRead() {
        guard let id = opened, let last = conversation?.messages.last, (entries[id]?.unread ?? 0) > 0 else { return }
        Task { try? await core?.perform("markRead", ["conversation": id, "through": last.id]) }
    }

    /// Marks a conversation read through its newest message, from the list, without opening it.
    func markRead(_ entry: Entry) {
        guard let last = entry.last, entry.unread > 0 else { return }
        Task { try? await core?.perform("markRead", ["conversation": entry.id, "through": last.id]) }
    }

    /// What a notice says happened: "Maya joined".
    func noticeText(_ notice: String?, subject: String?, text: String?, by author: String) -> String {
        let name = name(of: author)
        let subject = subject.map(name(of:))
        switch notice {
        case "created": return String(localized: "\(name) made this channel")
        case "joined": return String(localized: "\(name) joined")
        case "left": return String(localized: "\(name) left")
        case "added": return String(localized: "\(name) added \(subject ?? String(localized: "someone"))")
        case "removed": return String(localized: "\(name) removed \(subject ?? String(localized: "someone"))")
        case "renamed": return String(localized: "\(name) renamed this channel to \(text ?? "")")
        case "topic": return String(localized: "\(name) set the topic: \(text ?? "")")
        default: return [name, notice ?? "", text ?? ""].filter { !$0.isEmpty }.joined(separator: " ")
        }
    }

    func noticeText(_ message: Message) -> String {
        noticeText(message.notice, subject: message.noticeSubject, text: message.noticeText, by: message.author)
    }

    func toggleStar(_ entry: Entry) {
        Task { try? await core?.perform("star", ["conversation": entry.id, "on": !entry.starred]) }
    }

    func react(_ message: Message, _ emoji: String) {
        let mine = message.reactions.first { $0.emoji == emoji }?.mine ?? false
        Task { try? await core?.perform("react", ["message": message.id, "emoji": emoji, "on": !mine]) }
    }

    // MARK: A thread

    func openThread(_ message: Message) {
        openThread(root: message.id)
    }

    /// Opens the thread under a message, by the message's id.
    func openThread(root: String) {
        closeThread()
        closeDetails()
        closePins()
        guard let core else { return }
        threadRoot = root
        Task {
            do {
                let watched = try await core.watch(["kind": "thread", "message": root], as: ThreadView.self) { [weak self] in
                    self?.apply($0, to: root)
                }
                guard threadRoot == root else {
                    core.unwatch(watched.id)
                    return
                }
                threadWatch = watched.id
                apply(watched.first, to: root)
            } catch {
                failure = error.said
            }
        }
    }

    private func apply(_ thread: ThreadView, to root: String) {
        guard threadRoot == root else { return }
        took(thread.draft, for: root)
        self.thread = Shown.make((thread.root.map { [$0] } ?? []) + thread.replies, me: account?.user, unreadAfter: nil, apart: root)
    }

    func closeThread() {
        if let threadWatch { core?.unwatch(threadWatch) }
        threadWatch = nil
        threadRoot = nil
        thread = []
    }
}
