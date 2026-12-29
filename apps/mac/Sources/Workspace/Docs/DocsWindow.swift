#if os(macOS)
import QuickLook
import SwiftUI
import UniformTypeIdentifiers

/// Docs' window: the places and the spaces' folders, what the chosen one holds, and what is
/// known of the chosen item (spec 8.4, decision 0178).
struct DocsWindow: View {
    @Environment(DocsModel.self) private var model
    /// Opens a document in a window of its own.
    let openDocument: (String) -> Void
    /// Opens a text or Markdown file in a window of its own, to be changed there.
    let openTextFile: (String) -> Void

    var body: some View {
        @Bindable var model = model
        NavigationSplitView {
            DocsSidebar()
                .navigationSplitViewColumnWidth(min: 200, ideal: 236, max: 300)
        } detail: {
            if let failure = model.failure, !model.loaded {
                ContentUnavailableView("Docs Could Not Be Shown", systemImage: "exclamationmark.triangle", description: Text(verbatim: failure))
            } else {
                HStack(spacing: 0) {
                    VStack(spacing: 0) {
                        DocsHeader()
                        Group {
                            switch model.layout {
                            case .icons: DocsIcons(open: open)
                            case .list: DocsList(open: open)
                            case .columns: DocsColumns(open: open)
                            }
                        }
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .holding(
                            model.holding,
                            what: model.holding?.name ?? model.listing.path.last.map(DocsWords.name(of:)) ?? "",
                            why: String(localized: "This Mac keeps the folders you’ve starred or opened lately. You can open this one when the Mac is online.")
                        )
                        // As in the Finder: what can be made here, from the folder's own menu.
                        .contextMenu {
                            if model.canCreate { DocsNewItems(model: model, openDocument: openDocument) }
                        }
                    }
                    .frame(minWidth: 380)
                    // Files dropped on the folder shown are uploaded into it.
                    .dropDestination(for: URL.self) { urls, _ in
                        let files = urls.filter(\.isFileURL)
                        guard model.canCreate, !files.isEmpty else { return false }
                        model.upload(files)
                        return true
                    }
                    if model.layout != .columns, let item = model.item {
                        Rectangle().fill(Brand.line).frame(width: 1)
                        DocsDetail(item: item, open: open)
                            .frame(width: 300)
                    }
                }
                .background(Brand.paper.ignoresSafeArea())
            }
        }
        .tint(Brand.tint)
        .navigationTitle(model.place.map { DocsWords.title(of: $0, listing: model.listing) } ?? String(localized: "Docs"))
        .toolbar { toolbar }
        .quickLookPreview($model.looking)
        .onChange(of: model.layout) { model.layoutChanged() }
        .sheet(item: $model.sheet) { sheet in
            switch sheet {
            case .newFolder: DocsNameSheet(title: "New Folder", label: "Name", confirm: "Create", name: model.freeFolderName) { model.newFolder($0) }
            case .rename(let item):
                DocsNameSheet(title: item.isDocument ? "Rename Document" : "Rename", label: item.isDocument ? "Title" : "Name", confirm: "Rename", name: item.name) { model.rename(item, to: $0) }
            case .move(let item): DocsMoveSheet(item: item)
            case .share(let item): DocsShareSheet(item: item)
            case .template: DocsTemplateSheet(openDocument: openDocument)
            }
        }
        .fileImporter(
            isPresented: Binding(get: { model.choosing != nil }, set: { if !$0 { model.choosing = nil } }),
            allowedContentTypes: model.choosing == .importing ? Self.imported : [.item],
            allowsMultipleSelection: model.choosing == .upload
        ) { result in
            let choosing = model.choosing
            model.choosing = nil
            guard case .success(let urls) = result else { return }
            if choosing == .importing, let url = urls.first {
                Task {
                    if let document = await model.importDocument(url) { openDocument(document) }
                }
            } else {
                model.upload(urls)
            }
        }
        .alert("Docs Could Not Do That", isPresented: Binding(get: { model.failure != nil && model.loaded }, set: { if !$0 { model.failure = nil } })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(verbatim: model.failure ?? "")
        }
    }

    /// What a document can be made of: Markdown and Word.
    static let imported: [UTType] = [UTType(filenameExtension: "md") ?? .plainText, UTType(filenameExtension: "markdown") ?? .plainText, UTType(filenameExtension: "docx") ?? .data]

    /// Opens an item: into a folder, a document or a text file in a window of its own, any
    /// other file in Quick Look.
    private func open(_ item: DocsItem) {
        if item.isDocument {
            openDocument(item.id)
        } else if item.isFile, DocsRules.textFormat(name: item.name, mediaType: item.mediaType) != nil {
            openTextFile(item.id)
        } else {
            model.open(item)
        }
    }

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        @Bindable var model = model
        ToolbarItem {
            Picker("Show as", selection: $model.layout) {
                Label("Icons", systemImage: "square.grid.2x2").accessibilityLabel("Icons").tag(DocsRules.Layout.icons)
                Label("List", systemImage: "list.bullet").accessibilityLabel("List").tag(DocsRules.Layout.list)
                Label("Columns", systemImage: "rectangle.split.3x1").accessibilityLabel("Columns").tag(DocsRules.Layout.columns)
            }
            .pickerStyle(.segmented)
            .help("Show as Icons, a List or Columns")
        }
        ToolbarSpacer(.fixed)
        ToolbarItemGroup {
            Button("Share", systemImage: "person.crop.circle.badge.plus") {
                if let item = model.item { model.sheet = .share(item) }
            }
            .disabled(model.item == nil)
            Menu("New", systemImage: "plus") {
                DocsNewItems(model: model, openDocument: openDocument)
            }
            .disabled(!model.canCreate)
            .help(model.canCreate ? "New" : "Nothing can be made here")
        }
    }
}

/// What can be made in the folder shown: in the toolbar's menu and in the File menu, which
/// has the shortcuts.
struct DocsNewItems: View {
    let model: DocsModel
    let openDocument: (String) -> Void
    var shortcuts = false

    var body: some View {
        Button("New Document") {
            Task {
                if let document = await model.newDocument() { openDocument(document) }
            }
        }
        .keyboardShortcut(shortcuts ? KeyboardShortcut("n", modifiers: .command) : nil)
        Button("New from Template…") { model.sheet = .template }
        Button("New Folder") { model.sheet = .newFolder }
            .keyboardShortcut(shortcuts ? KeyboardShortcut("n", modifiers: [.shift, .command]) : nil)
        Divider()
        Button("Import…") { model.choosing = .importing }
        Button("Upload…") { model.choosing = .upload }
            .keyboardShortcut(shortcuts ? KeyboardShortcut("u", modifiers: [.shift, .command]) : nil)
    }
}

extension FocusedValues {
    /// The window in front is Docs' browser.
    @Entry var inDocs: Bool?
}

/// Opens a document, or a text file, in a window of its own.
struct DocumentOpener {
    static let window = "document"
    static let textWindow = "text-file"
    let openWindow: OpenWindowAction
    /// The org's account.
    let org: String

    func open(_ document: String) {
        openWindow(id: Self.window, value: OrgItem(org: org, id: document))
    }

    func openText(_ file: String) {
        openWindow(id: Self.textWindow, value: OrgItem(org: org, id: file))
    }
}

/// Above what the place holds: the way to it, and which of its items show.
private struct DocsHeader: View {
    @Environment(DocsModel.self) private var model

    var body: some View {
        @Bindable var model = model
        VStack(alignment: .leading, spacing: 8) {
            if let saved = model.saved {
                HStack(spacing: 8) {
                    Image(systemName: "square.and.arrow.down").foregroundStyle(Brand.tint).accessibilityHidden(true)
                    Text("“\(saved.name)” was saved in \(saved.app).")
                        .font(.system(size: 12.5, weight: .medium))
                    Spacer(minLength: 8)
                    Button("Later") { model.saved = nil }
                    Button("Upload as Version \(saved.version)") { model.uploadSaved() }
                }
                .controlSize(.small)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(Brand.tint.opacity(0.1), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
            }
            HStack(spacing: 8) {
                if model.listing.path.count > 1 {
                    // The way to the folder: each container above it goes there.
                    HStack(spacing: 4) {
                        ForEach(model.listing.path.dropLast()) { entry in
                            Button(DocsWords.name(of: entry)) { model.choose(.folder(entry.id)) }
                                .buttonStyle(.plain)
                                .foregroundStyle(Brand.tint)
                            Image(systemName: "chevron.right").font(.system(size: 8, weight: .bold)).foregroundStyle(.tertiary).accessibilityHidden(true)
                        }
                        Text(verbatim: model.listing.path.last.map(DocsWords.name(of:)) ?? "")
                            .foregroundStyle(.secondary)
                    }
                    .font(.system(size: 12.5))
                    .lineLimit(1)
                }
                Spacer(minLength: 8)
                Picker("Show", selection: $model.filter) {
                    Text("All").tag(DocsRules.Filter.all)
                    Text("Mine").tag(DocsRules.Filter.mine)
                    Text("This week").tag(DocsRules.Filter.week)
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .fixedSize()
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
        .background(Brand.paperShade)
        .overlay(alignment: .bottom) { Brand.line.frame(height: 1) }
    }
}

/// Docs' sidebar: its lists, the user's own files, and each space with its folders.
private struct DocsSidebar: View {
    @Environment(DocsModel.self) private var model
    /// The spaces and folders whose folders show.
    @State private var open: Set<String> = []

    var body: some View {
        @Bindable var model = model
        SidebarShell(app: .docs, org: model.names.orgName.isEmpty ? (model.account?.orgName ?? "") : model.names.orgName, filter: $model.search, filtering: "Filter Documents") {
            SidebarItem(symbol: "clock", title: String(localized: "Recent"), selected: model.place == .recent) { model.choose(.recent) }
            SidebarItem(symbol: "star", title: String(localized: "Starred"), selected: model.place == .starred) { model.choose(.starred) }
            SidebarItem(symbol: "person.2", title: String(localized: "Shared with me"), selected: model.place == .shared) { model.choose(.shared) }
            SidebarItem(symbol: "internaldrive", title: String(localized: "My files"), selected: model.navigation.myFiles.map { model.place == .folder($0.id) } ?? false) {
                model.chooseMyFiles()
            }
            .modifier(DocsMyFilesDropping())
            if !model.navigation.spaces.isEmpty {
                SidebarHeading(title: "Spaces")
                ForEach(rows) { row in
                    DocsTreeRow(row: row, selected: model.place == .folder(row.node.id), toggle: { toggle(row.node.id) }) {
                        model.choose(.folder(row.node.id))
                    }
                    .modifier(DocsDropping(folder: row.node.id, inSidebar: true))
                }
            }
        }
        // The way to the place that is shown is kept open.
        .onChange(of: model.listing.path, initial: true) {
            open.formUnion(model.listing.path.dropLast().map(\.id))
        }
    }

    /// A node of the tree as a row: how deep it is, and whether its folders show.
    struct Row: Identifiable {
        let node: DocsFolderNode
        let depth: Int
        let open: Bool
        var id: String { node.id }
    }

    /// The tree, flattened to the rows that show.
    private var rows: [Row] {
        func rows(of nodes: [DocsFolderNode], depth: Int) -> [Row] {
            nodes.flatMap { node -> [Row] in
                let shown = open.contains(node.id)
                return [Row(node: node, depth: depth, open: shown)] + (shown ? rows(of: node.children, depth: depth + 1) : [])
            }
        }
        return rows(of: model.navigation.spaces, depth: 0)
    }

    private func toggle(_ id: String) {
        if open.remove(id) == nil { open.insert(id) }
    }
}

/// A space or a folder in the sidebar's tree.
private struct DocsTreeRow: View {
    let row: DocsSidebar.Row
    let selected: Bool
    let toggle: () -> Void
    let choose: () -> Void
    @State private var hovered = false

    private var symbol: String {
        switch row.node.kind {
        case "space": "square.stack.3d.up"
        case "templates": "doc.on.doc"
        default: "folder"
        }
    }

    var body: some View {
        HStack(spacing: 2) {
            Button(action: toggle) {
                Image(systemName: row.open ? "chevron.down" : "chevron.right")
                    .font(.system(size: 9, weight: .bold))
                    .frame(width: 14, height: 18)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .opacity(row.node.children.isEmpty ? 0 : 0.6)
            .disabled(row.node.children.isEmpty)
            .accessibilityLabel(row.open ? "Hide its folders" : "Show its folders")
            Button(action: choose) {
                HStack(spacing: 7) {
                    Image(systemName: symbol)
                        .font(.system(size: 12, weight: .medium))
                        .frame(width: 18)
                        .opacity(0.7)
                        .accessibilityHidden(true)
                    Text(verbatim: DocsWords.name(of: row.node))
                        .lineLimit(1)
                    Spacer(minLength: 4)
                }
                .font(.system(size: 13.5))
                .opacity(selected ? 1 : 0.82)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
        }
        .padding(.leading, CGFloat(row.depth) * 14 + 2)
        .padding(.trailing, 8)
        .padding(.vertical, 4)
        .background(.white.opacity(selected ? 0.2 : hovered ? 0.08 : 0), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
        .opacity(row.node.pending ? 0.6 : 1)
        .onHover { hovered = $0 }
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

/// My files takes what is dragged to it, once it is made.
private struct DocsMyFilesDropping: ViewModifier {
    @Environment(DocsModel.self) private var model

    func body(content: Content) -> some View {
        if let mine = model.navigation.myFiles {
            content.modifier(DocsDropping(folder: mine.id, inSidebar: true))
        } else {
            content
        }
    }
}
#endif
