#if os(iOS)
import QuickLook
import SwiftUI
import UniformTypeIdentifiers

/// What is pushed over Docs' places on the iPhone, and what is shown on the iPad.
enum DocsRoute: Hashable {
    /// A list or a folder.
    case place(DocsPlace)
    /// What is known of an item: a file's versions, who can reach it.
    case item(String)
    /// A document, to write in.
    case document(String)
    /// A text or Markdown file, to change in Docs.
    case textFile(String)

    /// One thing to read, which Search can show over its results (decision 0153); a place
    /// opens in Docs.
    var lendable: Bool { place == nil }

    /// The place it shows, if it shows one.
    var place: DocsPlace? {
        if case .place(let place) = self { place } else { nil }
    }

    /// Its screen, wherever it is pushed: in Docs' stack, or over Search's results.
    @MainActor @ViewBuilder
    var screen: some View {
        switch self {
        case .place(let place):
            PhoneDocsFolder(place: place)
        case .item(let id):
            PhoneDocsItemPage(id: id)
        case .document(let id):
            PhoneDocument(document: id)
                .id(id)
        case .textFile(let id):
            PhoneTextFile(file: id)
                .id(id)
        }
    }
}

/// What a document or a text file can be opened to change, beside the folder on the iPad.
enum DocsEditing: Hashable {
    case document(String)
    case textFile(String)
}

/// Where new files come from, to be uploaded into the folder shown.
enum DocsUploadSource {
    case photos, camera, files
}

/// What any of Docs' screens can ask of the whole: to show something, or to pick files.
struct DocsActions {
    var show: (DocsRoute) -> Void = { _ in }
    var upload: (DocsUploadSource) -> Void = { _ in }
    var importDocument: () -> Void = {}
    /// Shows an item where it is: its folder, with the item chosen.
    var reveal: (_ item: String, _ folder: String) -> Void = { _, _ in }
    /// Closes the document or the text file shown, as when it is trashed.
    var close: () -> Void = {}

    /// Where an item opens: a folder into its items, a document to write in, a file to what is
    /// known of it.
    func open(_ item: DocsItem) {
        if item.isFolder {
            show(.place(.folder(item.id)))
        } else if item.isDocument {
            show(.document(item.id))
        } else {
            show(.item(item.id))
        }
    }
}

extension EnvironmentValues {
    @Entry var docsActions = DocsActions()
}

/// Docs on the iPhone and iPad (mocked in spikes/6-native-mac/iOS, approved by Aaron on
/// 2026-12-21). With room for them, three columns, as the Mac's window: the places and the
/// spaces' folders, what the place holds, and what is known of the chosen item; a document or
/// a text file opens there to be changed, and the columns slide away for it. In the wide
/// layout, the places and folders beside what the place holds, and an item, a document or a
/// text file pushed over that (Aaron, 2026-12-22). In a compact width, a stack: it opens at
/// the place last shown, with the places behind it.
///
/// A folder opened from the place that holds it is pushed over it, in every layout, and going
/// back shows the place again (Aaron, 2026-12-23). A place chosen in a sidebar is where its
/// column begins anew. The place on top is the one the model reads.
struct PhoneDocs: View {
    @Environment(DocsModel.self) private var model
    @Environment(\.phoneLayout) private var layout
    /// What a stack has pushed over the places.
    @State private var stackPath: [DocsRoute] = []
    /// Where a sidebar's column of folders begins: the place chosen in the sidebar, or shown
    /// from elsewhere.
    @State private var root: DocsPlace?
    /// What the wide layout has pushed over that place: the folders opened from it, then what
    /// is open.
    @State private var widePath: [DocsRoute] = []
    /// The folders the columns' list has pushed over that place.
    @State private var listPath: [DocsRoute] = []

    /// What is pushed in the layout shown. Each layout's stack has a path of its own: a path
    /// changed as its stack is taken away, as when the iPhone Duo closes, stops the app.
    private var path: [DocsRoute] {
        get { layout == .stack ? stackPath : widePath }
        nonmutating set {
            if layout == .stack { stackPath = newValue } else { widePath = newValue }
        }
    }
    /// The places that lead to the one shown, as this layout has them, the first under the
    /// rest.
    private var trail: [DocsPlace] {
        let first = root.map { [$0] } ?? []
        return switch layout {
        case .stack: stackPath.compactMap(\.place)
        case .wide: first + widePath.compactMap(\.place)
        case .columns: first + listPath.compactMap(\.place)
        }
    }

    @State private var editing: DocsEditing?
    @State private var columns = NavigationSplitViewVisibility.all
    @State private var photos = false
    @State private var camera = false
    @State private var files = false
    @State private var importing = false
    @Environment(PhoneApps.self) private var apps

    /// Search shows an item of Docs' over its results.
    private var lent: Bool { apps.lent == .docs }

    var body: some View {
        Group {
            if let failure = model.failure, !model.loaded {
                ContentUnavailableView("Docs Could Not Be Shown", systemImage: "exclamationmark.triangle", description: Text(verbatim: failure))
                    .background(Brand.paper)
            } else {
                switch layout {
                case .stack: stack
                case .wide: wide
                case .columns: split
                }
            }
        }
        .environment(\.docsActions, DocsActions(show: show, upload: { source in
            switch source {
            case .photos: photos = true
            case .camera: camera = true
            case .files: files = true
            }
        }, importDocument: { importing = true }, reveal: { reveal($0, in: $1) }, close: close))
        .modifier(PhoneFilePickers(photos: $photos, camera: $camera, files: $files, picked: { model.upload($0) }, failed: { model.failure = $0 }))
        .fileImporter(isPresented: $importing, allowedContentTypes: PhoneDocs.importable) { result in
            guard case .success(let url) = result else { return }
            Task {
                if let document = await model.importDocument(url) { show(.document(document)) }
            }
        }
        // A document opened from elsewhere, as by a link.
        .onChange(of: model.opening, initial: true) { _, opening in
            guard let opening else { return }
            model.opening = nil
            show(.document(opening))
        }
        // Lent to Search, the stack leaves it what it shows: a document is not open twice.
        .onChange(of: lent) { _, lent in
            if lent, layout.pushes { path.removeAll { $0.lendable } }
        }
        // The window's room changed, as the iPhone Duo opening or closing: what is open stays
        // open, shown as the new layout shows it.
        .onChange(of: layout) { settle() }
        // Between the tab bar and a sidebar the shell makes the app anew: it shows what is open.
        .onAppear { settle() }
        // A place shown from elsewhere, as by a link, or the one Docs opens at.
        .onChange(of: model.place, initial: true) { _, place in
            follow(place)
        }
        // A path changed, as by going back: the place on top is the one shown. The places and
        // what is open over them are kept for the next layout, by the layout that shows them.
        .onChange(of: stackPath) { _, path in
            guard layout == .stack else { return }
            apps.docsOver = path.filter(\.lendable)
            followPath()
        }
        .onChange(of: widePath) { _, path in
            guard layout == .wide else { return }
            apps.docsOver = path.filter(\.lendable)
            followPath()
        }
        .onChange(of: listPath) {
            if layout == .columns { followPath() }
        }
        .onChange(of: root) {
            if layout.sidebar { apps.docsPlaces = trail }
        }
        .environment(\.docsChosen, layout == .columns ? editing.map(Self.id) ?? model.selection : nil)
        .onChange(of: editing) { _, editing in
            guard layout == .columns else { return }
            apps.docsOver = switch editing {
            case .document(let id): [.document(id)]
            case .textFile(let id): [.textFile(id)]
            case nil: []
            }
        }
    }

    /// The place on top of this layout's folders is the one the model reads; the places are
    /// kept for the next layout.
    private func followPath() {
        let trail = trail
        apps.docsPlaces = trail
        if let top = trail.last { model.choose(top) }
    }

    /// The model shows a place that this layout does not have on top: the folders begin anew
    /// at it.
    private func follow(_ place: DocsPlace?) {
        guard let place, trail.last != place else { return }
        switch layout {
        case .stack:
            stackPath = [.place(place)]
        case .wide:
            root = place
            widePath.removeAll { !$0.lendable }
        case .columns:
            root = place
            listPath = []
        }
    }

    /// A place chosen in a sidebar is where its column begins: nothing is over it.
    private func begin(at place: DocsPlace) {
        model.choose(place)
        root = place
        if layout == .wide {
            if !widePath.isEmpty { widePath = [] }
        } else {
            if !listPath.isEmpty { listPath = [] }
            editing = nil
            withAnimation { columns = .all }
        }
    }

    /// What this layout shows, for the places that lead to the one shown and what Docs has
    /// open over it.
    private func settle() {
        let over = lent ? [] : apps.docsOver
        // The places kept lead to the place shown, or it stands alone.
        let places = apps.docsPlaces.last == model.place ? apps.docsPlaces : (model.place.map { [$0] } ?? [])
        let pushed = places.dropFirst().map(DocsRoute.place)
        switch layout {
        case .stack:
            let wanted = places.map(DocsRoute.place) + over
            if stackPath != wanted { stackPath = wanted }
        case .wide:
            if root != places.first { root = places.first }
            if widePath != pushed + over { widePath = pushed + over }
        case .columns:
            if root != places.first { root = places.first }
            if listPath != pushed { listPath = pushed }
            editing = over.compactMap { route in
                switch route {
                case .document(let id): DocsEditing.document(id)
                case .textFile(let id): DocsEditing.textFile(id)
                case .place, .item: nil
                }
            }.last
            columns = editing == nil ? .all : .detailOnly
        }
    }

    /// What can be made into a document: Markdown and Word files.
    static let importable: [UTType] = [UTType(filenameExtension: "md"), UTType(filenameExtension: "markdown"), UTType(filenameExtension: "docx")].compactMap(\.self)

    private func show(_ route: DocsRoute) {
        if layout == .wide {
            switch route {
            case .place(let place):
                // A folder opened from the one shown is pushed over it.
                guard trail.last != place else { return }
                model.choose(place)
                path = path.filter { !$0.lendable } + [route]
            case .item(let id):
                model.selection = id
                if path.last != route { path = path.filter { !$0.lendable } + [route] }
            case .document, .textFile:
                if path.last != route { path.append(route) }
            }
        } else if layout == .stack {
            switch route {
            case .place(let place):
                guard trail.last != place else { return }
                model.choose(place)
                path.append(.place(place))
            case .item(let id):
                model.selection = id
                path.append(.item(id))
            case .document, .textFile:
                path.append(route)
            }
        } else {
            switch route {
            case .place(let place):
                if trail.last != place {
                    model.choose(place)
                    listPath.append(route)
                }
                editing = nil
                withAnimation { columns = .all }
            case .item(let id):
                model.selection = id
                editing = nil
                withAnimation { columns = .all }
            case .document(let id):
                model.selection = id
                editing = .document(id)
                withAnimation { columns = .detailOnly }
            case .textFile(let id):
                model.selection = id
                editing = .textFile(id)
                withAnimation { columns = .detailOnly }
            }
        }
    }

    private func reveal(_ item: String, in folder: String) {
        switch layout {
        case .stack:
            path = [.place(.folder(folder))]
        case .wide:
            root = .folder(folder)
            path = []
        case .columns:
            root = .folder(folder)
            listPath = []
            editing = nil
            withAnimation { columns = .all }
        }
        model.reveal(item, in: folder)
    }

    private func close() {
        if layout.pushes {
            if let last = path.last, case .place = last {} else if !path.isEmpty { path.removeLast() }
        } else {
            editing = nil
            withAnimation { columns = .all }
        }
    }

    // MARK: The iPhone

    private var stack: some View {
        NavigationStack(path: $stackPath) {
            PhoneDocsPlaces(choose: { place in
                model.choose(place)
                path = [.place(place)]
            })
            .navigationDestination(for: DocsRoute.self) { route in
                route.screen
            }
        }
        // An item shown from elsewhere, once its folder has it, is pushed over the folder.
        .onChange(of: model.selection) { _, chosen in
            guard !lent, let chosen, path.last != .item(chosen), path.last == model.place.map(DocsRoute.place) else { return }
            if model.item?.isFile == true { path.append(.item(chosen)) }
        }
    }

    // MARK: The wide layout

    private var wide: some View {
        NavigationSplitView {
            PhoneDocsPlaces(choose: begin(at:))
                .modifier(WideSidebar())
        } detail: {
            NavigationStack(path: $widePath) {
                first
                    .navigationDestination(for: DocsRoute.self) { route in
                        route.screen
                    }
            }
        }
        .navigationSplitViewStyle(.balanced)
        // An item shown from elsewhere, once its folder has it, is pushed over the folder.
        .onChange(of: model.selection) { _, chosen in
            guard !lent, let chosen, !path.contains(where: \.lendable) else { return }
            if model.item?.isFile == true { path.append(.item(chosen)) }
        }
    }

    /// The place a sidebar's column begins at, under the folders opened from it.
    @ViewBuilder private var first: some View {
        if let root {
            PhoneDocsFolder(place: root)
        } else {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Brand.paper)
        }
    }

    // MARK: The columns

    private var split: some View {
        NavigationSplitView(columnVisibility: $columns) {
            PhoneDocsPlaces(choose: begin(at:))
                .safeAreaInset(edge: .bottom, spacing: 0) { AppSwitcher() }
                // The sidebar's button shows the columns again once a document has the window.
                .toolbar(removing: columns == .detailOnly ? nil : .sidebarToggle)
                .navigationSplitViewColumnWidth(min: 240, ideal: 280, max: 340)
        } content: {
            NavigationStack(path: $listPath) {
                first
                    .navigationDestination(for: DocsRoute.self) { route in
                        // The list pushes folders alone; what else opens has the detail.
                        if let place = route.place { PhoneDocsFolder(place: place) }
                    }
            }
            .navigationSplitViewColumnWidth(min: 320, ideal: 400, max: 460)
        } detail: {
            switch editing {
            case .document(let id):
                // With a stack of its own, for its inspector.
                PhoneDocument(document: id)
                    .id(id)
            case .textFile(let id):
                NavigationStack {
                    PhoneTextFile(file: id)
                }
                .id(id)
            case nil:
                NavigationStack {
                    if let item = model.item {
                        PhoneDocsItemPage(id: item.id)
                    } else {
                        ContentUnavailableView("Nothing Chosen", systemImage: "doc.text", description: Text("Choose a document or a file in the folder."))
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                            .background(Brand.paper)
                    }
                }
            }
        }
        .navigationSplitViewStyle(.balanced)
        // The sidebar's button over a document shows every column, the apps' with them.
        .onChange(of: columns) { before, now in
            if before == .detailOnly, now == .doubleColumn { columns = .all }
        }
        // An item chosen elsewhere, as by a link, is what the detail shows.
        .onChange(of: model.selection) { _, chosen in
            if let editing, Self.id(editing) != chosen { self.editing = nil }
        }
    }

    private static func id(_ editing: DocsEditing) -> String {
        switch editing {
        case .document(let id), .textFile(let id): id
        }
    }
}

/// Docs' sheets and alerts, wherever its screens are shown: in Docs, or over Search's results
/// (decision 0153).
struct PhoneDocsHost: ViewModifier {
    @Environment(DocsModel.self) private var model

    func body(content: Content) -> some View {
        @Bindable var model = model
        content
            .sheet(item: $model.sheet) { sheet in
                switch sheet {
                case .newFolder:
                    PhoneDocsName(title: "New Folder", label: "Name", confirm: "Create", name: model.freeFolderName) { model.newFolder($0) }
                case .rename(let item):
                    PhoneDocsName(title: item.isDocument ? "Rename Document" : "Rename", label: item.isDocument ? "Title" : "Name", confirm: "Rename", name: item.name) { model.rename(item, to: $0) }
                case .move(let item):
                    PhoneDocsMove(item: item)
                case .share(let item):
                    PhoneDocsShare(item: item)
                case .template:
                    // Opened by Docs, as a document opened from elsewhere is.
                    PhoneDocsTemplates { model.opening = $0 }
                }
            }
            .quickLookPreview($model.looking)
            .fileMover(isPresented: Binding(get: { model.toSave != nil }, set: { if !$0 { model.toSave = nil } }), file: model.toSave) { _ in
                model.toSave = nil
            }
            .background {
                // A sheet of its own, apart from the others above.
                Color.clear.sheet(isPresented: Binding(get: { model.toShare != nil }, set: { if !$0 { model.toShare = nil } })) {
                    if let url = model.toShare {
                        PhoneShareFile(url: url)
                            .presentationDetents([.medium, .large])
                            .ignoresSafeArea()
                    }
                }
            }
            .alert("Docs Could Not Do That", isPresented: Binding(get: { model.failure != nil && model.loaded }, set: { if !$0 { model.failure = nil } })) {
                Button("OK", role: .cancel) {}
            } message: {
                Text(verbatim: model.failure ?? "")
            }
    }
}

/// The system's sheet for handing a file to another app.
struct PhoneShareFile: UIViewControllerRepresentable {
    let url: URL

    func makeUIViewController(context: Context) -> UIActivityViewController {
        UIActivityViewController(activityItems: [url], applicationActivities: nil)
    }

    func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}
#endif
