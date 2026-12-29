#if os(macOS)
import AppKit
#else
import UIKit
#endif
import Foundation
import Observation

/// Docs' window: the places and the spaces' folders, the place that is shown, and the item
/// that is chosen in it (spec 8.4, decisions 0094, 0112, 0178).
@Observable
final class DocsModel {
    private(set) var navigation = DocsNavigation()
    private(set) var place: DocsPlace?
    private(set) var listing = DocsListing()
    private(set) var listingLoaded = false
    /// What the places shown lately held when another took their place, the latest last: a
    /// place shown again, as by going back to it, shows that until it is read anew.
    private var kept: [(place: DocsPlace, listing: DocsListing)] = []
    var layout = DocsRules.Layout.icons {
        didSet { remember() }
    }
    var filter = DocsRules.Filter.all
    var order = DocsRules.Order.name
    var ascending = true
    var search = ""
    /// The files this device is uploading.
    private(set) var uploads: [DocsUpload] = []
    /// The item chosen in the place.
    var selection: String? {
        didSet { if selection != oldValue { chose() } }
    }
    /// What the server says of the chosen item, while this device is online: a file's
    /// versions, and who can reach it.
    private(set) var versions: [DocsFileVersion]?
    private(set) var access: [DocsGrant]?
    /// What the user may do to the chosen item, and whether new things can be made in the
    /// folder that is shown.
    private(set) var itemVerbs: Set<String> = []
    private(set) var canCreate = false
    /// In the columns layout: each container on the way to the place, with what it holds.
    private(set) var columns: [(id: String, listing: DocsListing)] = []
    /// A plain copy of the file being looked at, in Quick Look.
    var looking: URL?
    /// A file opened in its app was saved there: the copy to offer as its next version.
    var saved: SavedCopy?
    /// The sheet over the window.
    var sheet: Sheet?
    /// The files the person is asked to choose: to upload, or to make a document of.
    var choosing: Choosing?

    enum Choosing: String, Identifiable {
        case upload, importing
        var id: String { rawValue }
    }
    private(set) var loaded = false
    var failure: String?

    /// A copy of a file that its app saved.
    struct SavedCopy: Equatable {
        let file: String
        let name: String
        let app: String
        let url: URL
        let version: Int
    }

    enum Sheet: Identifiable {
        case newFolder
        case rename(DocsItem)
        case move(DocsItem)
        case share(DocsItem)
        case template

        var id: String {
            switch self {
            case .newFolder: "new-folder"
            case .rename(let item): "rename-\(item.id)"
            case .move(let item): "move-\(item.id)"
            case .share(let item): "share-\(item.id)"
            case .template: "template"
            }
        }
    }

    private(set) var account: Account?
    private(set) var names = Names()
    private(set) var pictures = Pictures()
    private(set) var core: Core?
    private var navigationWatch: String?
    private var listingWatch: String?
    /// Whether the folder shown is on this Mac, and how far it has come while it arrives
    /// (decision 0184).
    private(set) var holding: Holding?
    private var holdingWatch: String?
    private var uploadsWatch: String?
    private var columnWatches: [String] = []
    /// Counts what was asked for, so that an answer for a place no longer shown is dropped.
    private var asked = 0
    private var chosen = 0
    /// The copies opened in their apps, watched for a save.
    private var watched: [String: Task<Void, Never>] = [:]

    // MARK: Starting

    /// Shows `account`'s folders, documents and files, read through `core`.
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
        if let kept = UserDefaults.standard.string(forKey: "docs.layout.\(account.id)").flatMap(DocsRules.Layout.init(rawValue:)) { layout = kept }
        do {
            let watched = try await core.watch(["kind": "docsNavigation"], as: DocsNavigation.self) { [weak self] in self?.apply($0) }
            navigationWatch = watched.id
            let uploads = try await core.watch(["kind": "uploads"], as: [DocsUpload].self) { [weak self] in self?.uploads = $0 }
            uploadsWatch = uploads.id
            self.uploads = uploads.first
            apply(watched.first)
            loaded = true
            Measure.ready("docs")
        } catch {
            failure = error.said
        }
    }

    private func reset() {
        watched.values.forEach { $0.cancel() }
        watched = [:]
        core = nil
        account = nil
        navigation = DocsNavigation()
        place = nil
        listing = DocsListing()
        listingLoaded = false
        kept = []
        filter = .all
        search = ""
        uploads = []
        selection = nil
        versions = nil
        access = nil
        itemVerbs = []
        canCreate = false
        columns = []
        looking = nil
        saved = nil
        sheet = nil
        loaded = false
        failure = nil
        navigationWatch = nil
        listingWatch = nil
        holdingWatch = nil
        holding = nil
        uploadsWatch = nil
        columnWatches = []
        #if os(iOS)
        toSave = nil
        toShare = nil
        opening = nil
        #endif
    }

    private func apply(_ navigation: DocsNavigation) {
        self.navigation = navigation
        guard place == nil else { return }
        if let rememberedKey, let data = UserDefaults.standard.data(forKey: rememberedKey), let kept = try? JSONDecoder().decode(DocsPlace.self, from: data) {
            choose(kept)
        } else if let first = navigation.spaces.first {
            choose(.folder(first.id))
        } else {
            choose(.recent)
        }
    }

    private var rememberedKey: String? { account.map { "docs.place.\($0.id)" } }

    private func remember() {
        guard let account else { return }
        UserDefaults.standard.set(layout.rawValue, forKey: "docs.layout.\(account.id)")
        if let rememberedKey, let place, let data = try? JSONEncoder().encode(place) {
            UserDefaults.standard.set(data, forKey: rememberedKey)
        }
    }

    // MARK: The place

    /// Shows a place: a list, or a folder.
    func choose(_ place: DocsPlace) {
        guard place != self.place, let core else { return }
        if let listingWatch { core.unwatch(listingWatch) }
        listingWatch = nil
        if let holdingWatch { core.unwatch(holdingWatch) }
        holdingWatch = nil
        holding = nil
        if let left = self.place, listingLoaded { keep(listing, of: left) }
        self.place = place
        listing = kept.last { $0.place == place }?.listing ?? DocsListing()
        listingLoaded = false
        filter = .all
        selection = nil
        canCreate = false
        remember()
        asked += 1
        let asking = asked
        let request = core.begin("watch", ["query": ["kind": "docsListing", "place": place.query] as [String: Any]])
        Task {
            do {
                let watched = try await core.watch(begun: request, as: DocsListing.self) { [weak self] listing in
                    guard self?.asked == asking else { return }
                    self?.apply(listing)
                }
                guard asked == asking else {
                    core.unwatch(watched.id)
                    return
                }
                listingWatch = watched.id
                apply(watched.first)
                listingLoaded = true
            } catch {
                // A place that is gone, as a folder trashed elsewhere, gives way to Recent.
                if asked == asking, place != .recent {
                    self.place = nil
                    choose(.recent)
                } else {
                    failure = error.said
                }
            }
        }
        if let folder = place.folder { watchHolding(folder, asking: asking) }
        readFolderVerbs()
    }

    /// Keeps what a place held as another takes its place: a few places, the latest.
    private func keep(_ listing: DocsListing, of place: DocsPlace) {
        kept.removeAll { $0.place == place }
        kept.append((place, listing))
        if kept.count > 12 { kept.removeFirst(kept.count - 12) }
    }

    /// What is known of a place: what is read of the one shown, or what a place shown lately
    /// held. A screen under another's, as a folder under the one opened from it, shows that.
    func listing(of place: DocsPlace) -> DocsListing? {
        place == self.place ? listing : kept.last { $0.place == place }?.listing
    }

    /// A place's items, as the words typed and the order show them, and for the place shown
    /// its filter.
    func items(of place: DocsPlace) -> [DocsItem] {
        if place == self.place { return items }
        guard let listing = listing(of: place) else { return [] }
        let shown = DocsRules.filtered(listing.items, by: .all, search: search, me: account?.user ?? "")
        return place == .recent ? shown : DocsRules.sorted(shown, by: order, ascending: ascending)
    }

    /// Shows an item where it is: its folder, with the item chosen once the folder's
    /// listing has it.
    func reveal(_ item: String, in parent: String?) {
        guard let parent else { return }
        wanted = item
        if place == .folder(parent) {
            apply(listing)
        } else {
            choose(.folder(parent))
        }
    }

    /// The item to choose once the place that holds it is shown.
    private var wanted: String?

    /// Whether an item is shown away from its folder, as in Recent, Starred or Shared with
    /// me, where it is chosen there and its folder is a step away.
    func isAway(_ item: DocsItem) -> Bool {
        place?.folder == nil && item.parent != nil
    }

    /// The user's own files: made the first time they are asked for.
    func chooseMyFiles() {
        if let mine = navigation.myFiles {
            choose(.folder(mine.id))
            return
        }
        guard let core else { return }
        Task {
            do {
                let id: String = try await core.request("myFiles")
                choose(.folder(id))
            } catch {
                failure = error.said
            }
        }
    }

    private func apply(_ listing: DocsListing) {
        self.listing = listing
        names.need(listing.items.flatMap { [$0.owner] + ($0.checkOut.map { [$0.by] } ?? []) })
        if let selection, !listing.items.contains(where: { $0.id == selection }), !selection.hasPrefix("upload:") { self.selection = nil }
        if let wanted, listing.items.contains(where: { $0.id == wanted }) {
            selection = wanted
            self.wanted = nil
        }
        // The chosen file gained a version, or was checked out or in: what the server says of
        // it is read again.
        if let item, stamp(of: item) != chosenStamp { readChosen() }
        if layout == .columns { followColumns() }
    }

    /// What of an item tells that the server has more to say of it.
    private func stamp(of item: DocsItem) -> String {
        "\(item.id) \(item.fileVersion ?? 0) \(item.checkOut?.by ?? "")"
    }

    /// Whether new things can be made in the folder shown.
    private func readFolderVerbs() {
        guard let core, let folder = place?.folder else { return }
        let asking = asked
        Task {
            let verbs = await Self.verbs(of: folder, core: core)
            if asked == asking { canCreate = verbs.contains("create_child") }
        }
    }

    private static func verbs(of object: String, core: Core) async -> Set<String> {
        struct Verbs: Decodable {
            let verbs: [String]
        }
        let verbs: Verbs? = try? await core.request("verbs", ["object": object])
        return Set(verbs?.verbs ?? [])
    }

    /// The place's items, as the filter, the words typed and the order show them. Recent
    /// keeps the core's order: the newest first.
    var items: [DocsItem] {
        let shown = DocsRules.filtered(listing.items, by: filter, search: search, me: account?.user ?? "")
        return place == .recent ? shown : DocsRules.sorted(shown, by: order, ascending: ascending)
    }

    /// The new files on their way into the folder shown.
    var uploading: [DocsUpload] {
        place?.folder.map { DocsRules.uploading(into: $0, uploads) } ?? []
    }

    /// The chosen item.
    var item: DocsItem? { selection.flatMap { id in listing.items.first { $0.id == id } } }

    /// The space the place is in, if it is in one: where its templates are.
    var space: String? { listing.path.first { $0.kind == "space" }?.id }

    // MARK: The chosen item

    private func chose() {
        versions = nil
        access = nil
        itemVerbs = []
        readChosen()
    }

    /// Reads what the server says of the chosen item, keeping what is shown until it answers.
    private func readChosen() {
        chosen += 1
        chosenStamp = item.map(stamp(of:))
        guard let core, let item else { return }
        let asking = chosen
        Task {
            let verbs = await Self.verbs(of: item.id, core: core)
            guard chosen == asking else { return }
            itemVerbs = verbs
            // From the server: there is neither offline.
            let access: [DocsGrant]? = try? await core.request("whoHasAccess", ["object": item.id])
            guard chosen == asking else { return }
            self.access = access
            names.need((access ?? []).flatMap { [$0.grant.principal, $0.grant.grantedBy] })
            if item.isFile {
                let versions: [DocsFileVersion]? = try? await core.request("fileVersions", ["file": item.id])
                guard chosen == asking else { return }
                self.versions = versions?.sorted { $0.version > $1.version }
                names.need((versions ?? []).map(\.by))
            }
        }
    }

    private var chosenStamp: String?

    /// Reads again what the server says of the chosen item, after a change to it.
    func refresh() {
        readChosen()
    }

    /// A container's name, and whether it is a space: for where a grant comes from.
    func container(_ id: String) -> (name: String, space: Bool)? {
        if let entry = listing.path.first(where: { $0.id == id }) { return (DocsWords.name(of: entry), entry.kind == "space") }
        let roots = navigation.spaces + (navigation.myFiles.map { [$0] } ?? [])
        return DocsRules.path(to: id, in: roots)?.last.map { (DocsWords.name(of: $0), $0.kind == "space") }
    }

    // MARK: Columns

    /// In columns, each container on the way to the place is listed beside the next.
    private func followColumns() {
        guard let core else { return }
        let path = listing.path.dropLast().map(\.id)
        guard path != columns.map(\.id) else { return }
        columnWatches.forEach { core.unwatch($0) }
        columnWatches = []
        columns = path.map { ($0, DocsListing()) }
        let asking = asked
        for id in path {
            Task {
                guard let watched = try? await core.watch(["kind": "docsListing", "place": ["kind": "folder", "id": id]], as: DocsListing.self, onChange: { [weak self] listing in
                    guard let self, let index = self.columns.firstIndex(where: { $0.id == id }) else { return }
                    self.columns[index].listing = listing
                }) else { return }
                guard asked == asking, let index = columns.firstIndex(where: { $0.id == id }) else {
                    core.unwatch(watched.id)
                    return
                }
                columnWatches.append(watched.id)
                columns[index].listing = watched.first
            }
        }
    }

    /// Watches whether the folder `id` is on this Mac, which the listing's watch has opened,
    /// so the window says how far it has come (decision 0184).
    private func watchHolding(_ id: String, asking: Int) {
        guard let core else { return }
        Task {
            guard let watched = try? await core.watch(Holding.query(id), as: Holding.self, onChange: { [weak self] in
                guard self?.asked == asking else { return }
                self?.holding = $0
            }) else { return }
            guard asked == asking else {
                core.unwatch(watched.id)
                return
            }
            holdingWatch = watched.id
            holding = watched.first
        }
    }

    /// The layout changed: columns need their listings.
    func layoutChanged() {
        if layout == .columns {
            followColumns()
        } else if let core {
            columnWatches.forEach { core.unwatch($0) }
            columnWatches = []
            columns = []
        }
    }

    // MARK: What the person does

    func perform(_ op: String, _ parameters: [String: Any] = [:], then: (() -> Void)? = nil) {
        guard let core else { return }
        Task {
            do {
                try await core.perform(op, parameters)
                then?()
            } catch {
                failure = error.said
            }
        }
    }

    /// Opens an item: into a folder, or a file in Quick Look. A document opens in a window
    /// of its own, which the caller opens.
    func open(_ item: DocsItem) {
        if item.isFolder {
            choose(.folder(item.id))
        } else if item.isFile {
            look(item)
        }
    }

    /// Looks at a file without leaving Docs.
    func look(_ item: DocsItem) {
        guard let core, item.isFile else { return }
        Task {
            do {
                looking = try await Files(core: core).copy(item.id)
                try? await core.perform("docsOpened", ["object": item.id])
            } catch {
                failure = error.said
            }
        }
    }

    /// Makes an empty document in the folder shown, under a name that is free. Its id.
    func newDocument() async -> String? {
        guard let core, let folder = place?.folder, canCreate else { return nil }
        do {
            let title = DocsRules.freeName(String(localized: "Untitled"), among: listing.items.map(\.name))
            let document: String = try await core.request("createDocument", ["parent": folder, "title": title])
            DocumentModel.naming.insert(document)
            return document
        } catch {
            failure = error.said
            return nil
        }
    }

    /// A name for a new folder that is free in the folder shown.
    var freeFolderName: String {
        DocsRules.freeName(String(localized: "Untitled folder"), among: listing.items.map(\.name))
    }

    func newFolder(_ name: String) {
        guard let folder = place?.folder, !name.trimmed.isEmpty else { return }
        perform("createFolder", ["parent": folder, "name": name.trimmed])
    }

    /// Makes a document from a template, named after it. Its id.
    func newDocument(from template: DocsTemplate) async -> String? {
        guard let core, let folder = place?.folder else { return nil }
        do {
            let title = DocsRules.freeName(template.starter.map(DocsWords.starter) ?? template.title, among: listing.items.map(\.name))
            let locale = Locale.current.identifier(.bcp47)
            let document: String = try await core.request("createFromTemplate", ["parent": folder, "title": title, "template": template.id, "locale": locale])
            DocumentModel.naming.insert(document)
            return document
        } catch {
            failure = error.said
            return nil
        }
    }

    /// The templates a new document in the place's space can start from; the starters
    /// alone outside a space.
    func templates() async -> [DocsTemplate] {
        guard let core else { return [] }
        if let space, let found: [DocsTemplate] = try? await core.request("templates", ["space": space]) { return found }
        return ["meeting-notes", "project-brief", "spec"].map { DocsTemplate(id: "starter:\($0)", title: DocsWords.starter($0), starter: $0) }
    }

    /// A copy of a document beside it, named as a copy. Its id.
    func duplicate(_ item: DocsItem) async -> String? {
        guard let core, item.isDocument, let parent = item.parent else { return nil }
        do {
            return try await core.request("createFromTemplate", [
                "parent": parent, "title": String(localized: "Copy of \(item.name)"), "template": item.id, "locale": Locale.current.identifier(.bcp47),
            ])
        } catch {
            failure = error.said
            return nil
        }
    }

    func rename(_ item: DocsItem, to name: String) {
        guard !name.trimmed.isEmpty, name.trimmed != item.name else { return }
        perform("renameObject", ["object": item.id, "name": name.trimmed, "document": item.isDocument])
    }

    func move(_ item: DocsItem, to parent: String) {
        guard parent != item.parent else { return }
        move([item.id], into: parent)
    }

    /// Moves items into a folder, as Move and dragging do, once the core says the user may:
    /// moving takes what deleting does, and the folder must take new things. The server
    /// would refuse it later, out of sight; what cannot be moved is said now, and stays.
    private func move(_ items: [String], into folder: String) {
        guard let core, !items.isEmpty else { return }
        Task {
            let adds = await Self.verbs(of: folder, core: core).contains("create_child")
            var refused: String?
            for item in items {
                if adds, await Self.verbs(of: item, core: core).contains("delete") {
                    perform("moveObject", ["object": item, "parent": folder])
                } else if refused == nil {
                    refused = item
                }
            }
            guard let refused else { return }
            let folderName = DocsRules.path(to: folder, in: roots)?.last.map(DocsWords.name(of:)) ?? listing.items.first { $0.id == folder }?.name
            failure = DocsWords.cannotMove(listing.items.first { $0.id == refused }?.name, into: folderName, adds: adds)
        }
    }

    /// The folders something can be moved into: the user's own files and the spaces.
    var roots: [DocsFolderNode] { (navigation.myFiles.map { [$0] } ?? []) + navigation.spaces }

    /// What is being dragged, from when its drag begins: the folders it cannot go into do
    /// not take it.
    private(set) var dragging: DocsDrag?
    #if os(iOS)
    /// The drag whose load was read, on the iPhone and iPad (`sees`).
    @ObservationIgnored var seenDrag: ObjectIdentifier?
    #endif

    /// What is being dragged is known, or no longer is. On the iPhone and iPad it is read from
    /// the drag itself, since a row there is asked what it would carry whenever a drag passes
    /// over it.
    func dragBegan(_ drag: DocsDrag?) {
        if dragging?.item != drag?.item || dragging?.parent != drag?.parent { dragging = drag }
    }

    /// What a drag of an item carries; asked for as the drag begins.
    func dragged(_ item: DocsItem) -> DocsDrag {
        dragged(item.id, in: item.parent)
    }

    /// What a drag of a folder in the sidebar's tree carries.
    func dragged(_ item: String, in parent: String?) -> DocsDrag {
        let drag = DocsDrag(item: item, parent: parent)
        dragging = drag
        return drag
    }

    /// Whether what is dragged can be dropped in a folder.
    func accepts(_ drag: DocsDrag, into folder: String) -> Bool {
        DocsRules.canDrop(drag.item, from: drag.parent, into: folder, roots: roots)
    }

    /// Whether a folder takes what is being dragged: until the drag is known, it may.
    func takesDragged(into folder: String) -> Bool {
        dragging.map { accepts($0, into: folder) } ?? true
    }

    /// Something dragged was dropped in a folder: it moves there.
    func drop(_ drags: [DocsDrag], into folder: String) {
        dragging = nil
        move(drags.filter { accepts($0, into: folder) }.map(\.item), into: folder)
    }

    func star(_ item: DocsItem) {
        perform("starItem", ["item": item.id, "starred": !item.starred])
    }

    func trash(_ item: DocsItem) {
        if selection == item.id { selection = nil }
        perform("trashObject", ["object": item.id])
    }

    /// Copies a link to an item, which opens it in Docs.
    func copyLink(to item: DocsItem) {
        Clipboard.copy(Self.link + item.id)
    }

    /// How rich text names an object of the org (decision 0027).
    static let link = "coldline:"

    // MARK: Sharing

    func share(_ item: DocsItem, with principal: String, as role: DocsRole) {
        perform("grant", ["object": item.id, "principal": principal, "role": role.name]) { [weak self] in self?.readAccess(of: item) }
    }

    func unshare(_ item: DocsItem, _ grant: DocsGrant) {
        perform("revoke", ["object": item.id, "grant": grant.id]) { [weak self] in self?.readAccess(of: item) }
    }

    /// Gives someone another role: their grant is taken back and given again.
    func change(_ grant: DocsGrant, on item: DocsItem, to role: DocsRole) {
        guard let core, grant.grant.role != role.name else { return }
        Task {
            do {
                try await core.perform("revoke", ["object": item.id, "grant": grant.id])
                try await core.perform("grant", ["object": item.id, "principal": grant.grant.principal, "role": role.name])
            } catch {
                failure = error.said
            }
            readAccess(of: item)
        }
    }

    func setInherits(_ item: DocsItem, _ inherits: Bool) {
        perform("setInherits", ["object": item.id, "inherits": inherits]) { [weak self] in self?.readAccess(of: item) }
    }

    /// Who can reach an item, for the sharing sheet: read from the server once the change
    /// has had a moment to arrive there.
    private(set) var sharing: [DocsGrant]?
    private(set) var sharingInherits: Bool?
    private(set) var sharingVerbs: Set<String> = []

    func readAccess(of item: DocsItem) {
        guard let core else { return }
        Task {
            struct Object: Decodable {
                struct Value: Decodable {
                    let inherits: Bool
                }
                let value: Value?
            }
            sharingVerbs = await Self.verbs(of: item.id, core: core)
            for attempt in 0..<4 {
                if attempt > 0 { try? await Task.sleep(for: .milliseconds(400)) }
                let found: [DocsGrant]? = try? await core.request("whoHasAccess", ["object": item.id])
                if let found {
                    sharing = found
                    names.need(found.flatMap { [$0.grant.principal, $0.grant.grantedBy] })
                }
                let object: Object? = try? await core.request("read", ["query": ["kind": "object", "id": item.id]])
                sharingInherits = object?.value?.inherits
            }
            if selection == item.id { access = sharing }
        }
    }

    func closeSharing() {
        sharing = nil
        sharingInherits = nil
        sharingVerbs = []
    }

    // MARK: Files

    /// Uploads files into the folder shown.
    func upload(_ urls: [URL]) {
        guard let core, let folder = place?.folder, canCreate else { return }
        Task {
            let scoped = urls.filter { $0.startAccessingSecurityScopedResource() }
            for url in urls where url.isFileURL {
                do {
                    try await core.perform("uploadFile", ["parent": folder, "path": url.path])
                } catch {
                    failure = error.said
                }
            }
            scoped.forEach { $0.stopAccessingSecurityScopedResource() }
        }
    }

    /// Makes a document of a Markdown or Word file, named after it. Its id.
    func importDocument(_ url: URL) async -> String? {
        guard let core, let folder = place?.folder, canCreate else { return nil }
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        let format = url.pathExtension.lowercased() == "docx" ? "docx" : "markdown"
        let title = DocsRules.freeName(url.deletingPathExtension().lastPathComponent, among: listing.items.map(\.name))
        do {
            return try await core.request("importDocument", ["parent": folder, "title": title, "format": format, "path": url.path])
        } catch {
            failure = error.said
            return nil
        }
    }

    func retry(_ upload: DocsUpload) {
        perform("retryUpload", ["upload": upload.id])
    }

    func cancel(_ upload: DocsUpload) {
        perform("cancelUpload", ["upload": upload.id])
    }

    func checkOut(_ item: DocsItem, _ out: Bool) {
        perform("checkOutFile", ["file": item.id, "out": out])
    }

    func restore(_ version: DocsFileVersion, of item: DocsItem) {
        perform("restoreFileVersion", ["file": item.id, "version": version.version]) { [weak self] in self?.refresh() }
    }

    #if os(macOS)
    /// Saves a file, or one of its earlier versions, where the person chooses.
    func download(_ item: DocsItem, version: Int? = nil) {
        guard let core else { return }
        Task {
            let panel = NSSavePanel()
            panel.nameFieldStringValue = Files.safeName(item.name)
            panel.canCreateDirectories = true
            guard await panel.begin() == .OK, let chosen = panel.url else { return }
            do {
                var request: [String: Any] = ["file": item.id, "dest": chosen.path]
                request["version"] = version
                try await core.perform("exportFile", request)
            } catch {
                failure = error.said
            }
        }
    }

    /// Writes a document out as Markdown, Word or PDF where the person chooses.
    func export(_ item: DocsItem, as format: String) {
        guard let core, item.isDocument else { return }
        Task {
            let panel = NSSavePanel()
            let ending = format == "markdown" ? "md" : format
            panel.nameFieldStringValue = Files.safeName(item.name) + "." + ending
            panel.canCreateDirectories = true
            guard await panel.begin() == .OK, let chosen = panel.url else { return }
            do {
                try await core.perform("exportDocument", ["document": item.id, "format": format, "dest": chosen.path])
            } catch {
                failure = error.said
            }
        }
    }

    #else
    /// A copy written for the person to keep, which they then put where they choose in Files.
    var toSave: URL?
    /// A plain copy of a file, for the person to hand to another app.
    var toShare: URL?
    /// A document opened from elsewhere, as by a link: shown over Docs on the iPhone and iPad.
    var opening: String?

    /// Writes a file, or one of its earlier versions, to a copy the person saves in Files.
    func download(_ item: DocsItem, version: Int? = nil) {
        guard let core else { return }
        Task {
            do {
                let copy = try Self.exportFolder().appending(path: Files.safeName(item.name))
                var request: [String: Any] = ["file": item.id, "dest": copy.path]
                request["version"] = version
                try await core.perform("exportFile", request)
                toSave = copy
            } catch {
                failure = error.said
            }
        }
    }

    /// Writes a document out as Markdown, Word or PDF, for the person to save in Files.
    func export(_ item: DocsItem, as format: String) {
        guard let core, item.isDocument else { return }
        Task {
            do {
                let ending = format == "markdown" ? "md" : format
                let copy = try Self.exportFolder().appending(path: Files.safeName(item.name) + "." + ending)
                try await core.perform("exportDocument", ["document": item.id, "format": format, "dest": copy.path])
                toSave = copy
            } catch {
                failure = error.said
            }
        }
    }

    /// A plain copy of a file, for another app: the system's sheet offers the apps that open it.
    func openIn(_ item: DocsItem) {
        guard let core, item.isFile else { return }
        Task {
            do {
                toShare = try await Files(core: core).copy(item.id)
                try? await core.perform("docsOpened", ["object": item.id])
            } catch {
                failure = error.said
            }
        }
    }

    /// Uploads a file the person chose as a file's next version: one changed in another app.
    func uploadVersion(of item: DocsItem, from url: URL) {
        guard let core, item.isFile else { return }
        Task {
            let scoped = url.startAccessingSecurityScopedResource()
            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
            do {
                try await core.perform("uploadVersion", ["file": item.id, "path": url.path])
            } catch {
                failure = error.said
            }
        }
    }

    /// A folder of its own for one copy, among those the system clears.
    private static func exportFolder() throws -> URL {
        let folder = Files.opened.appending(path: UUID().uuidString, directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder
    }
    #endif

    /// Where an item is, as words: the containers above it, outermost first.
    func whereIs(_ item: DocsItem) -> String {
        if place?.folder != nil { return listing.path.map(DocsWords.name(of:)).joined(separator: " › ") }
        let roots = navigation.spaces + (navigation.myFiles.map { [$0] } ?? [])
        return item.parent.flatMap { DocsRules.path(to: $0, in: roots) }.map { $0.map(DocsWords.name(of:)).joined(separator: " › ") } ?? ""
    }

    #if os(macOS)
    /// The app that opens a file of this name, asked for once for each kind of file.
    func appName(for name: String) -> String? {
        let ending = (name as NSString).pathExtension.lowercased()
        if let known = apps[ending] { return known }
        let found = Self.app(for: name)
        apps[ending] = .some(found)
        return found
    }

    @ObservationIgnored private var apps: [String: String?] = [:]

    /// The app that opens a file of this name, by its name: "Preview".
    static func app(for name: String) -> String? {
        let probe = FileManager.default.temporaryDirectory.appending(path: "probe-\(UUID().uuidString)").appendingPathExtension((name as NSString).pathExtension)
        guard FileManager.default.createFile(atPath: probe.path, contents: nil) else { return nil }
        defer { try? FileManager.default.removeItem(at: probe) }
        guard let app = NSWorkspace.shared.urlForApplication(toOpen: probe) else { return nil }
        return FileManager.default.displayName(atPath: app.path).replacingOccurrences(of: ".app", with: "")
    }

    /// Opens a file in the app that opens its kind, from a plain copy, and watches the copy:
    /// once the app saves it, the save is offered as the file's next version (decision 0112).
    func openInApp(_ item: DocsItem) {
        guard let core, item.isFile else { return }
        Task {
            do {
                let copy = try await Files(core: core).copy(item.id)
                guard NSWorkspace.shared.open(copy) else {
                    failure = String(localized: "No app could open the file.")
                    return
                }
                try? await core.perform("docsOpened", ["object": item.id])
                watch(copy, of: item)
            } catch {
                failure = error.said
            }
        }
    }


    private func watch(_ copy: URL, of item: DocsItem) {
        func changed() -> Date? {
            (try? FileManager.default.attributesOfItem(atPath: copy.path))?[.modificationDate] as? Date
        }
        let opened = changed()
        watched[item.id]?.cancel()
        watched[item.id] = Task { [weak self] in
            var seen = opened
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(2))
                guard let now = changed() else { return }
                // A save that has settled: changed since it was last looked at, and not since.
                if now != opened, now == seen, self?.saved?.url != copy || self?.savedAt != now {
                    self?.savedAt = now
                    self?.saved = SavedCopy(file: item.id, name: item.name, app: self?.appName(for: item.name) ?? String(localized: "its app"), url: copy, version: (item.fileVersion ?? 1) + 1)
                }
                seen = now
            }
        }
    }
    #endif

    private var savedAt: Date?

    /// Uploads the saved copy as the file's next version.
    func uploadSaved() {
        guard let saved else { return }
        self.saved = nil
        perform("uploadVersion", ["file": saved.file, "path": saved.url.path])
    }
}
