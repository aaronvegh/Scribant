#if os(macOS)
import AppKit
#else
import UIKit
#endif
import Foundation
import Observation

/// A document open in a window of its own (decision 0178). The core holds the document; the
/// window's page mirrors it. This is the window's side of both: the session with the core,
/// what the page says of the selection and of the comments in the words, and the comments
/// and versions the core keeps.
@Observable
final class DocumentModel: DocumentPageOwner {
    let document: String

    /// A comment being written on words just marked, not yet posted.
    struct Draft: Equatable {
        let id: String
        let quote: String
    }

    enum Panel: String {
        case comments, versions
    }

    /// What is known of the document as a file.
    private let file: DocsItemWatch
    var item: DocsItem? { file.item }
    var path: [DocsPathEntry] { file.path }
    private var parent: String? { file.parent }
    private(set) var verbs: Set<String>?

    // Its session.
    private(set) var ready = false
    /// The server said the user can no longer see it.
    private(set) var ended = false
    private var serverAccess: String?
    var failure: String?
    /// What could not be done, said over the window.
    var trouble: String?

    /// How the user chose to change the words.
    var mode = DocumentRules.Mode.editing {
        didSet { if mode != oldValue { tellAccess() } }
    }
    var panel: Panel? {
        didSet { if panel != oldValue { panelChanged(from: oldValue) } }
    }

    // What the page says.
    private(set) var state = DocumentPageState()
    private var order: [DocumentNote] = []
    private var suggestions: [DocumentSuggestion] = []

    // What the core keeps beside the words.
    private(set) var threads: [DocumentThread] = []
    /// The versions, newest first, while the device is online; nil until read.
    private(set) var versions: [DocumentVersion]?
    /// The version the document is shown against.
    private(set) var comparing: DocumentVersion?
    /// The comment chosen: lit on the page, with a box to reply.
    var active: String? {
        didSet { if active != oldValue { send(["kind": "activeComment", "id": active ?? NSNull()]) } }
    }
    private(set) var draft: Draft?
    var showResolved = false
    /// The others reading it.
    private(set) var others: [String] = []

    private(set) var account: Account?
    private(set) var names = Names()
    private(set) var core: Core?
    /// Says something to the window's page.
    @ObservationIgnored var toPage: (([String: Any]) -> Void)?
    @ObservationIgnored weak var pageHost: AnyObject?
    /// Opens a link in the words to something in the org.
    @ObservationIgnored var openInOrg: ((String) -> Void)?
    private var pageReady = false
    private var viewer: Int?
    private var stream: String?
    /// What the page changed before the core gave the window its number.
    private var waiting: [String] = []
    /// The core's updates that came before the page had the document.
    private var early: [String] = []
    private var listeners: [Int] = []
    private var watchingPresence = false
    private var reading: Task<Void, Never>?

    init(document: String) {
        self.document = document
        file = DocsItemWatch(document)
        file.changed = { [weak self] in self?.tellHead() }
    }

    // MARK: What the window shows

    var title: String { file.name }

    var access: DocumentRules.Access {
        DocumentRules.access(server: serverAccess, verbs: verbs, ended: ended)
    }

    /// How the words are changed now.
    var shownMode: DocumentRules.Mode { DocumentRules.mode(mode, access: access) }

    var me: String { account?.user ?? "" }

    /// The panel's comments and suggestions, as they show.
    var items: [DocumentRules.Item] {
        DocumentRules.shown(allItems, resolved: showResolved, active: active)
    }

    var resolvedCount: Int { DocumentRules.resolvedCount(allItems) }

    private var allItems: [DocumentRules.Item] {
        DocumentRules.items(order: order, suggestions: suggestions, threads: threads, draft: draft?.id)
    }

    /// Whether the user may delete a comment: their own, or any if they manage the document.
    func canDelete(_ comment: DocumentComment) -> Bool {
        comment.author == me || verbs?.contains("manage") == true
    }

    // MARK: Starting and stopping

    /// Follows the document for `account`, through `core`. The session opens once the page
    /// is ready for it.
    func use(_ core: Core?, _ account: Account?, names: Names) async {
        guard let core, let account else {
            close()
            return
        }
        if self.account?.id == account.id, self.core === core {
            self.account = account
            return
        }
        close()
        self.core = core
        self.account = account
        self.names = names
        do {
            guard try await file.start(core, names: names) else {
                failure = ThisDevice.says(mac: String(localized: "This document is not on this Mac, or you can no longer see it."), pad: String(localized: "This document is not on this iPad, or you can no longer see it."), phone: String(localized: "This document is not on this iPhone, or you can no longer see it."))
                return
            }
        } catch {
            failure = error.said
            return
        }
        await readVerbs()
        listeners.append(core.listen(for: .objects) { [weak self] _ in self?.readSoon() })
        listeners.append(core.listen(for: .presence) { [weak self] container in
            if container == self?.document { self?.readPresence() }
        })
        if pageReady { open() }
    }

    private func readVerbs() async {
        struct Verbs: Decodable {
            let verbs: [String]
        }
        guard let core else { return }
        if let found: Verbs = try? await core.request("verbs", ["object": document]) {
            verbs = Set(found.verbs)
            tellAccess()
        }
    }

    /// The window closed, or the account left: the session ends.
    func close() {
        reading?.cancel()
        reading = nil
        if let core {
            if let viewer { Task { try? await core.perform("closeDocument", ["document": document, "viewer": viewer]) } }
            if watchingPresence {
                Task {
                    try? await core.perform("setCursor", ["document": document])
                    try? await core.perform("unwatchPresence", ["container": document])
                }
            }
            if let stream { core.endStream(stream) }
            listeners.forEach(core.stopListening)
        }
        core = nil
        account = nil
        viewer = nil
        stream = nil
        file.stop()
        listeners = []
        watchingPresence = false
        waiting = []
        early = []
        ready = false
    }

    // MARK: The session

    /// The page is loaded and listening. A page that says so again is a new one, made by the
    /// window or loaded afresh: the document is opened for it again, as for the first.
    private func pageIsReady() {
        pageReady = true
        guard let core, failure == nil else { return }
        if let stream {
            if let viewer { Task { try? await core.perform("closeDocument", ["document": document, "viewer": viewer]) } }
            core.endStream(stream)
            self.stream = nil
            viewer = nil
            ready = false
            early = []
        }
        open()
    }

    private func open() {
        guard let core, stream == nil else { return }
        let stream = core.stream { [weak self] in self?.heard($0) }
        self.stream = stream
        Task {
            do {
                let opened: DocumentOpened = try await core.request("openDocument", ["document": document, "stream": stream])
                guard self.stream == stream else {
                    try? await core.perform("closeDocument", ["document": document, "viewer": opened.viewer])
                    return
                }
                viewer = opened.viewer
                // An event may have said it already, and more recently.
                serverAccess = serverAccess ?? opened.access
                send([
                    "kind": "open", "state": opened.state, "me": me,
                    "editable": access != .view, "suggesting": shownMode == .suggesting,
                    "renamable": renamable, "naming": Self.naming.remove(document) != nil && renamable,
                    "head": head, "people": people, "look": DocumentLook.properties(),
                ])
                ready = true
                for update in early { send(["kind": "update", "update": update]) }
                early = []
                for update in waiting { edit(update) }
                waiting = []
                readNotes()
                watchPresence()
            } catch {
                core.endStream(stream)
                self.stream = nil
                failure = error.said
            }
        }
    }

    private func heard(_ event: Core.DocumentEvent) {
        if let update = event.update {
            if ready { send(["kind": "update", "update": update]) } else { early.append(update) }
            readSoon()
        }
        if let access = event.access {
            serverAccess = access
            tellAccess()
        }
        if event.ended == true {
            ended = true
            tellAccess()
        }
    }

    private func edit(_ update: String) {
        guard let core, let viewer else {
            waiting.append(update)
            return
        }
        Task {
            do {
                try await core.perform("editDocument", ["document": document, "viewer": viewer, "update": update])
            } catch {
                trouble = error.said
            }
        }
    }

    /// Renames the document, from its title on the page. Should it fail, the page is told the
    /// title again, in place of what was typed.
    private func rename(to name: String) {
        let name = name.trimmed
        guard let core, renamable, !name.isEmpty, name != title else { return }
        Task {
            do {
                try await core.perform("renameObject", ["object": document, "name": name, "document": true])
            } catch {
                trouble = error.said
                tellHead()
            }
        }
    }

    /// The others' cursors are followed once the server has the document: one just made is
    /// not there yet, so it is tried again.
    private func watchPresence() {
        guard let core, !watchingPresence else { return }
        Task {
            for attempt in 0..<6 {
                if attempt > 0 { try? await Task.sleep(for: .seconds(2)) }
                guard self.core === core else { return }
                if (try? await core.perform("watchPresence", ["container": document])) != nil {
                    watchingPresence = true
                    readPresence()
                    return
                }
            }
        }
    }

    private func readPresence() {
        guard let core, watchingPresence else { return }
        Task {
            let presence: DocumentPresence? = try? await core.request("presence", ["container": document])
            others = DocumentRules.others(presence, me: me)
            names.need(others)
            send(["kind": "cursors", "cursors": DocumentRules.cursors(presence, me: me).map { ["person": $0.user, "anchor": $0.anchor, "head": $0.head] }])
            tellPeople()
        }
    }

    // MARK: What the page is told

    private func send(_ message: [String: Any]) {
        toPage?(message)
    }

    private var head: [String: Any] {
        let byline = item.map { DocumentWords.byline(owner: names.name(of: $0.owner), modified: $0.modified) } ?? ""
        return ["title": title, "byline": byline, "owner": item?.owner ?? NSNull()]
    }

    /// The people the page may name: beside a cursor, in a suggestion, or after an `@`.
    private var people: [[String: Any]] {
        names.people.values.filter(\.active).sorted { $0.name < $1.name }.map { ["id": $0.id, "name": $0.name, "color": DocumentLook.person($0.id)] }
    }

    /// Whether the title on the page renames the document: as Rename… in the window's menu.
    private var renamable: Bool { access == .edit && comparing == nil }

    /// Documents just made, whose windows open with the title chosen to be named first.
    static var naming: Set<String> = []

    private func tellHead() {
        guard ready else { return }
        send(["kind": "head", "head": head])
    }

    func tellPeople() {
        guard ready else { return }
        send(["kind": "people", "people": people])
        tellHead()
    }

    private func tellAccess() {
        guard ready else { return }
        send(["kind": "access", "editable": access != .view && comparing == nil, "suggesting": shownMode == .suggesting, "renamable": renamable])
    }

    /// The window's colours changed, as when the system goes dark.
    func lookChanged() {
        guard ready else { return }
        send(["kind": "look", "look": DocumentLook.properties()])
    }

    /// Does something from the window's bar to the selection.
    func command(_ name: String, _ more: [String: Any] = [:]) {
        var message = more
        message["kind"] = "command"
        message["name"] = name
        send(message)
    }

    // MARK: What the page says

    /// Takes a message the page posted.
    func received(_ message: [String: Any]) {
        guard let kind = message["kind"] as? String else { return }
        switch kind {
        case "ready":
            pageIsReady()
        case "update":
            if let update = message["update"] as? String { edit(update) }
        case "selection":
            guard let core, watchingPresence else { return }
            let anchor = message["anchor"] as? String ?? ""
            let head = message["head"] as? String ?? ""
            Task { try? await core.perform("setCursor", ["document": document, "anchor": anchor, "head": head]) }
        case "state":
            if let state: DocumentPageState = Self.read(message["state"]) { self.state = state }
        case "notes":
            order = Self.read(message["order"]) ?? []
            suggestions = Self.read(message["suggestions"]) ?? []
            names.need(suggestions.map(\.by))
        case "commentBegun":
            guard let id = message["id"] as? String, let quote = message["quote"] as? String else { return }
            draft = Draft(id: id, quote: quote)
            panel = .comments
            active = id
        case "chooseComment":
            guard let id = message["id"] as? String else { return }
            panel = .comments
            active = id
        case "rename":
            guard let title = message["title"] as? String else { return }
            rename(to: title)
        case "openLink":
            guard let link = message["href"] as? String else { return }
            if OrgLinks.object(link) != nil {
                openInOrg?(link)
            } else if let url = DocumentRules.opensOutside(link) {
                Outside.open(url)
            }
        default:
            break
        }
    }

    private static func read<T: Decodable>(_ value: Any?) -> T? {
        guard let value, JSONSerialization.isValidJSONObject(value), let data = try? JSONSerialization.data(withJSONObject: value) else { return nil }
        return try? JSONDecoder().decode(T.self, from: data)
    }

    // MARK: Comments and suggestions

    /// Reads the comments again a moment after something changed, and the versions while
    /// they show.
    private func readSoon() {
        reading?.cancel()
        reading = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(300))
            guard !Task.isCancelled else { return }
            self?.readNotes()
        }
    }

    private func readNotes() {
        guard let core else { return }
        Task {
            if let found: [DocumentThread] = try? await core.request("documentThreads", ["document": document]) {
                threads = found
                names.need(found.flatMap { $0.comments.map(\.author) })
            }
            if panel == .versions { await readVersions() }
        }
    }

    private func perform(_ op: String, _ parameters: [String: Any], then: (() -> Void)? = nil) {
        guard let core else { return }
        var request = parameters
        request["document"] = document
        Task {
            do {
                try await core.perform(op, request)
                then?()
                readSoon()
            } catch {
                trouble = error.said
            }
        }
    }

    /// Begins a comment on the selected words: the page marks them and says what they are.
    func beginComment() {
        guard access != .view, comparing == nil, state.selected else { return }
        cancelDraft()
        send(["kind": "comment", "id": UUID().uuidString.lowercased()])
    }

    func post(_ text: String) {
        guard let draft, !text.trimmed.isEmpty else { return }
        self.draft = nil
        perform("postDocumentComment", ["comment": draft.id, "text": text.trimmed, "quote": draft.quote])
    }

    /// A comment begun and not posted: its mark comes off the words.
    func cancelDraft() {
        guard let draft else { return }
        self.draft = nil
        if active == draft.id { active = nil }
        send(["kind": "removeComment", "id": draft.id])
    }

    func reply(to thread: String, _ text: String) {
        guard !text.trimmed.isEmpty else { return }
        perform("postDocumentComment", ["comment": UUID().uuidString.lowercased(), "text": text.trimmed, "thread": thread])
    }

    func resolve(_ thread: DocumentThread, _ resolved: Bool) {
        perform("resolveDocumentThread", ["thread": thread.id, "resolved": resolved])
        if resolved, active == thread.id { active = nil }
    }

    func delete(_ comment: DocumentComment) {
        perform("deleteDocumentComment", ["comment": comment.id])
    }

    func settle(_ suggestion: DocumentSuggestion, accept: Bool) {
        perform("resolveSuggestion", ["suggestion": suggestion.id, "accept": accept])
    }

    // MARK: Versions

    private func panelChanged(from old: Panel?) {
        if old == .comments { cancelDraft() }
        if old == .versions, !showingComparison { compare(nil) }
        if panel == .versions {
            versions = nil
            Task { await readVersions() }
        }
    }

    private func readVersions() async {
        guard let core else { return }
        // From the server: there are none offline.
        let found: [DocumentVersion]? = try? await core.request("documentVersions", ["document": document])
        versions = found
        names.need((found ?? []).flatMap(\.editors))
        if let comparing, found?.contains(where: { $0.version == comparing.version }) != true { compare(nil) }
    }

    /// Shows the document against a version; the newest, or none, shows it as it is.
    /// Leaving the versions ends the comparison, but for this: on the iPhone, where the
    /// versions are pushed over the page, the page is shown again compared with the version
    /// chosen.
    func showComparison() {
        showingComparison = true
        panel = nil
        showingComparison = false
    }

    @ObservationIgnored private var showingComparison = false

    func compare(_ version: DocumentVersion?) {
        let chosen = version?.version == versions?.first?.version ? nil : version
        guard chosen != comparing else { return }
        comparing = chosen
        send(["kind": "compare", "snapshot": chosen?.snapshot ?? NSNull()])
        tellAccess()
    }

    func restore() {
        guard let comparing else { return }
        compare(nil)
        perform("restoreDocumentVersion", ["snapshot": comparing.snapshot])
    }

    /// The version a name is given to: the one compared with, or the newest.
    var nameable: DocumentVersion? { comparing ?? versions?.first }

    func name(_ version: DocumentVersion, _ name: String) {
        perform("nameDocumentVersion", ["version": version.version, "name": name.trimmed.isEmpty ? NSNull() : name.trimmed]) { [weak self] in
            Task { await self?.readVersions() }
        }
    }

    // MARK: Pictures

    /// Whether pictures can be put in the words now: by someone who may edit, changing the
    /// words themselves, with the document shown as it is.
    var takesPictures: Bool { ready && access == .edit && shownMode == .editing && comparing == nil && parent != nil }

    /// Pictures dropped on the page go where they were dropped: the caret is put there first.
    func dropPictures(_ urls: [URL], at point: CGPoint) {
        let pictures = DocumentRules.pictures(among: urls)
        guard takesPictures, !pictures.isEmpty else { return }
        send(["kind": "caret", "x": point.x, "y": point.y])
        insertPictures(pictures)
    }

    /// Puts pictures in the words at the selection: each is uploaded beside the document,
    /// under an id the words name at once.
    func insertPictures(_ urls: [URL]) {
        guard let core, let parent, takesPictures else { return }
        Task {
            var files: [String] = []
            for url in urls where url.isFileURL {
                let scoped = url.startAccessingSecurityScopedResource()
                defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                do {
                    files.append(try await core.request("uploadNamed", ["parent": parent, "path": url.path]))
                } catch {
                    trouble = error.said
                }
            }
            if !files.isEmpty { command("image", ["files": files]) }
        }
    }
}
