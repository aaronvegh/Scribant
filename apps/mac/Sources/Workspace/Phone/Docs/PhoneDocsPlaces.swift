#if os(iOS)
import SwiftUI

/// Docs' places, as the Mac's sidebar: Recent, Starred, Shared with me and My files, then the
/// spaces. On the iPad each space's folders show under it, as the Mac's tree, the way to the
/// place shown kept open.
struct PhoneDocsPlaces: View {
    @Environment(DocsModel.self) private var model
    /// A place was chosen: on the iPhone, it is pushed.
    let choose: (DocsPlace) -> Void
    /// The spaces and folders whose folders show, on the iPad.
    @State private var open: Set<String> = []

    @Environment(\.phoneLayout) private var layout

    /// A stack's screen of places has roomy rows; a sidebar has the folders as a tree.
    private var roomy: Bool { layout == .stack }

    var body: some View {
        @Bindable var model = model
        List {
            ListTop(app: .docs, filter: $model.search, filtering: "Filter Documents")
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
                .listRowInsets(EdgeInsets(top: 4, leading: 20, bottom: 8, trailing: 20))
            if !model.loaded {
                ProgressView()
                    .tint(Brand.cream)
                    .frame(maxWidth: .infinity)
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
            } else {
                Section {
                    entry(symbol: "clock", title: String(localized: "Recent"), chosen: model.place == .recent) { choose(.recent) }
                    entry(symbol: "star", title: String(localized: "Starred"), chosen: model.place == .starred) { choose(.starred) }
                    entry(symbol: "person.2", title: String(localized: "Shared with me"), chosen: model.place == .shared) { choose(.shared) }
                    entry(symbol: "internaldrive", title: String(localized: "My files"), chosen: model.navigation.myFiles.map { model.place == .folder($0.id) } ?? false, folder: model.navigation.myFiles?.id) {
                        if let mine = model.navigation.myFiles {
                            choose(.folder(mine.id))
                        } else {
                            // Made the first time it is asked for; the stack follows the place.
                            model.chooseMyFiles()
                        }
                    }
                }
                if !model.navigation.spaces.isEmpty {
                    Section {
                        ForEach(rows) { row in
                            PhoneDocsTreeRow(row: row, roomy: roomy, toggle: {
                                if open.remove(row.node.id) == nil { open.insert(row.node.id) }
                            }, choose: { choose(.folder(row.node.id)) })
                        }
                    } header: {
                        Text("Spaces")
                            .textCase(.uppercase)
                            .font(.caption.weight(.semibold))
                            .tracking(0.8)
                            .foregroundStyle(Brand.cream.opacity(0.6))
                            .padding(.top, 10)
                            .accessibilityAddTraits(.isHeader)
                    }
                }
            }
        }
        .listStyle(.plain)
        .listSectionSpacing(4)
        .modifier(SidebarLook())
        .navigationTitle("Docs")
        .toolbarTitleDisplayMode(.inline)
        .toolbar {
            // The list's own top names the app; the bar holds only its buttons.
            ToolbarItem(placement: .principal) { Color.clear.frame(width: 1, height: 1) }
            ToolbarItem(placement: .topBarTrailing) { PhoneDocsNewMenu() }
        }
        // The way to the place that is shown is kept open.
        .onChange(of: model.listing.path, initial: true) {
            open.formUnion(model.listing.path.dropLast().map(\.id))
        }
    }

    /// The tree, flattened to the rows that show: on the iPhone, the spaces alone.
    private var rows: [PhoneDocsTreeRow.Row] {
        func rows(of nodes: [DocsFolderNode], in parent: String?, depth: Int) -> [PhoneDocsTreeRow.Row] {
            nodes.flatMap { node -> [PhoneDocsTreeRow.Row] in
                let shown = !roomy && open.contains(node.id)
                return [PhoneDocsTreeRow.Row(node: node, parent: parent, depth: depth, open: shown)] + (shown ? rows(of: node.children, in: node.id, depth: depth + 1) : [])
            }
        }
        return rows(of: model.navigation.spaces, in: nil, depth: 0)
    }

    private func entry(symbol: String, title: String, chosen: Bool, folder: String? = nil, action: @escaping () -> Void) -> some View {
        PhoneDocsPlaceEntry(symbol: symbol, title: title, chosen: chosen, roomy: roomy, folder: folder, action: action)
    }
}

/// One of the lists above the spaces, or the user's own files, which take what is dragged to
/// them once they are made.
private struct PhoneDocsPlaceEntry: View {
    let symbol: String
    let title: String
    let chosen: Bool
    let roomy: Bool
    /// The folder it shows, if it is one.
    let folder: String?
    let action: () -> Void
    @State private var targeted = false

    var body: some View {
        PhoneDocsPlaceRow(symbol: symbol, title: title, roomy: roomy)
            .padding(.leading, roomy ? 0 : 22)
            .contentShape(Rectangle())
            .onTapGesture(perform: action)
            .accessibilityAddTraits(chosen ? [.isButton, .isSelected] : .isButton)
            .accessibilityAction { action() }
            .modifier(PhoneDocsTaking(folder: folder, targeted: $targeted))
            .modifier(PlaceRowLook(chosen: chosen, roomy: roomy, targeted: targeted))
    }
}

/// A space or a folder in the sidebar's tree. A folder is dragged to another to move there,
/// and each takes what is dragged to it.
private struct PhoneDocsTreeRow: View {
    @Environment(DocsModel.self) private var model
    let row: Row
    let roomy: Bool
    let toggle: () -> Void
    let choose: () -> Void
    @State private var targeted = false

    /// A node of the tree as a row: the folder it is in, how deep it is, and whether its
    /// folders show.
    struct Row: Identifiable {
        let node: DocsFolderNode
        let parent: String?
        let depth: Int
        let open: Bool
        var id: String { node.id }
    }

    var body: some View {
        let symbol = switch row.node.kind {
        case "space": "square.stack.3d.up"
        case "templates": "doc.on.doc"
        default: "folder"
        }
        let chosen = model.place == .folder(row.node.id)
        HStack(spacing: 0) {
            if !roomy {
                Button(action: toggle) {
                    Image(systemName: row.open ? "chevron.down" : "chevron.right")
                        .font(.system(size: 11, weight: .bold))
                        .frame(width: 22, height: 30)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .foregroundStyle(Brand.cream)
                .opacity(row.node.children.isEmpty ? 0 : 0.6)
                .disabled(row.node.children.isEmpty)
                .accessibilityLabel(row.open ? "Hide its folders" : "Show its folders")
            }
            PhoneDocsPlaceRow(symbol: symbol, title: DocsWords.name(of: row.node), roomy: roomy)
                .contentShape(Rectangle())
                .onTapGesture(perform: choose)
                .accessibilityAddTraits(chosen ? [.isButton, .isSelected] : .isButton)
                .accessibilityAction { choose() }
        }
        .padding(.leading, CGFloat(row.depth) * 18)
        .opacity(row.node.pending ? 0.6 : 1)
        .modifier(Dragged(folder: row.node.kind == "folder" ? row.node.id : nil, parent: row.parent, name: DocsWords.name(of: row.node)))
        .modifier(PhoneDocsTaking(folder: row.node.id, targeted: $targeted))
        .modifier(PlaceRowLook(chosen: chosen, roomy: roomy, targeted: targeted))
    }

    /// A folder is dragged; a space and its templates stay where they are.
    private struct Dragged: ViewModifier {
        let folder: String?
        let parent: String?
        let name: String

        func body(content: Content) -> some View {
            if let folder {
                content.modifier(PhoneDocsDragged(item: folder, parent: parent) {
                    Label {
                        Text(verbatim: name)
                            .font(.system(size: 17))
                            .lineLimit(1)
                    } icon: {
                        Image(systemName: "folder.fill")
                            .foregroundStyle(Brand.gold)
                    }
                    .foregroundStyle(Brand.text)
                })
            } else {
                content
            }
        }
    }
}

/// A place's row, chosen or not, in the org's colour; marked while what is dragged over it
/// would move into it.
private struct PlaceRowLook: ViewModifier {
    let chosen: Bool
    let roomy: Bool
    var targeted = false

    func body(content: Content) -> some View {
        content
            .listRowBackground(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .fill(.white.opacity(targeted || (chosen && !roomy) ? 0.2 : 0))
                    .strokeBorder(Brand.cream, lineWidth: targeted ? 2 : 0)
                    .padding(.horizontal, 10)
            )
            .listRowSeparator(.hidden)
            .listRowInsets(EdgeInsets(top: roomy ? 4 : 1, leading: roomy ? 20 : 10, bottom: roomy ? 4 : 1, trailing: 20))
    }
}

private struct PhoneDocsPlaceRow: View {
    let symbol: String
    let title: String
    let roomy: Bool

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: symbol)
                .font(.system(size: roomy ? 18 : 16))
                .frame(width: 26)
                .opacity(0.8)
                .accessibilityHidden(true)
            Text(verbatim: title)
                .font(.system(size: 17))
                .lineLimit(1)
            Spacer(minLength: 4)
        }
        .foregroundStyle(Brand.cream)
        .padding(.vertical, roomy ? 6 : 4)
        .accessibilityElement(children: .combine)
    }
}

/// What can be made in the folder shown, as the Mac's + menu: a document, blank or from a
/// template, a folder, files uploaded from Photos, the camera or Files, and a Markdown or Word
/// file made into a document.
struct PhoneDocsNewMenu: View {
    @Environment(DocsModel.self) private var model
    @Environment(\.docsActions) private var actions

    var body: some View {
        Menu("New", systemImage: "plus") {
            Button("New Document", systemImage: "doc.badge.plus") {
                Task {
                    if let document = await model.newDocument() { actions.show(.document(document)) }
                }
            }
            Button("New from Template…", systemImage: "doc.on.doc") { model.sheet = .template }
            Button("New Folder", systemImage: "folder.badge.plus") { model.sheet = .newFolder }
            Divider()
            Menu("Upload", systemImage: "arrow.up.doc") {
                Button("Photos", systemImage: "photo.on.rectangle") { actions.upload(.photos) }
                Button("Camera", systemImage: "camera") { actions.upload(.camera) }
                Button("Files", systemImage: "folder") { actions.upload(.files) }
            }
            Button("Import as a Document…", systemImage: "square.and.arrow.down") { actions.importDocument() }
        }
        .disabled(!model.canCreate)
    }
}
#endif
