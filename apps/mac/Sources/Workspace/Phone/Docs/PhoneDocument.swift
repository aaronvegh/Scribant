#if os(iOS)
import SwiftUI

/// A document, to write in (decision 0178). Its page is the web editor, as on the Mac; round it
/// are the app's own bars. On the iPad the formatting bar floats over the top of the page, and
/// Editing or Suggesting is chosen beside the panels' buttons; the comments or the versions open
/// in an inspector beside the page. On the iPhone the formatting bar rides over the keyboard,
/// and the comments and versions are pushed over the page.
struct PhoneDocument: View {
    @Environment(Org.self) private var org
    @Environment(DocsModel.self) private var docs
    @Environment(\.docsActions) private var actions
    @Environment(\.phoneShow) private var phoneShow
    @Environment(\.phoneLayout) private var layout
    @Environment(\.colorScheme) private var colorScheme
    @State private var model: DocumentModel
    @State private var naming: DocumentVersion?
    @State private var keyboard = false

    init(document: String) {
        _model = State(initialValue: DocumentModel(document: document))
    }

    private var pad: Bool { UIDevice.current.userInterfaceIdiom == .pad }
    /// Pushed over its folder, with the bars a stack's screen has; otherwise it has the window.
    private var compact: Bool { layout.pushes }

    var body: some View {
        if compact {
            page
                // On the iPhone the comments and the versions are pushed over the page.
                .navigationDestination(isPresented: Binding(get: { model.panel != nil }, set: { if !$0 { model.panel = nil } })) {
                    PhoneDocumentPanel(model: model, beside: false) { naming = model.nameable }
                }
        } else {
            // On the iPad the page has a stack of its own, with the comments or the versions in
            // an inspector beside it: inside the stack, the inspector would take the page's bar.
            NavigationStack { page }
                .inspector(isPresented: Binding(get: { model.panel != nil }, set: { if !$0 { model.panel = nil } })) {
                    PhoneDocumentPanel(model: model, beside: true) { naming = model.nameable }
                        .inspectorColumnWidth(min: 320, ideal: 360, max: 420)
                }
        }
    }

    private var page: some View {
        @Bindable var model = model
        return Group {
            if let failure = model.failure {
                ContentUnavailableView("This Document Could Not Be Opened", systemImage: "doc.badge.ellipsis", description: Text(verbatim: failure))
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                DocumentPageView(model: model)
                    .overlay {
                        if !model.ready {
                            ZStack {
                                Brand.paper
                                ProgressView()
                            }
                        }
                    }
                    .safeAreaInset(edge: .top, spacing: 0) { top }
                    .safeAreaInset(edge: .bottom, spacing: 0) {
                        if compact, keyboard, model.access != .view, model.comparing == nil {
                            PhoneDocumentFormatBar(
                                state: model.state, suggesting: model.shownMode == .suggesting, wide: false,
                                command: { model.command($0, $1) }, pictures: { model.insertPictures($0) }, comment: { model.beginComment() }
                            )
                        }
                    }
            }
        }
        .foregroundStyle(Brand.text)
        .background(Brand.paper.ignoresSafeArea())
        .tint(Brand.tint)
        .navigationTitle(model.title.isEmpty ? String(localized: "Document") : model.title)
        .toolbarTitleDisplayMode(.inline)
        .toolbarVisibility(.hidden, for: .tabBar)
        .toolbar { toolbar }
        .task(id: org.account) {
            model.openInOrg = { link in
                if let object = OrgLinks.object(link) { phoneShow.object(object) }
            }
            await model.use(org.core, org.account, names: org.names)
        }
        .onChange(of: org.names.people) { model.tellPeople() }
        .onChange(of: colorScheme) {
            // Once the page has taken the new look on.
            Task { model.lookChanged() }
        }
        // The session ends when the page goes, but not while its panel is pushed over it.
        .onDisappear {
            if !(compact && model.panel != nil) { model.close() }
        }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillShowNotification)) { _ in keyboard = true }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in keyboard = false }
        .sheet(item: $naming) { version in
            PhoneDocsName(title: "Name This Version", label: "Name", confirm: "Save", name: version.name ?? "", allowsEmpty: true) { model.name(version, $0) }
        }
        .alert("That Could Not Be Done", isPresented: Binding(get: { model.trouble != nil }, set: { if !$0 { model.trouble = nil } })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(verbatim: model.trouble ?? "")
        }
    }

    // MARK: Over the page

    @ViewBuilder private var top: some View {
        if let version = model.comparing {
            PhoneCompareBanner(model: model, version: version, compact: compact)
        } else {
            VStack(spacing: 0) {
                if model.ended {
                    Label("You can no longer see this document. What is here is as it was.", systemImage: "eye.slash")
                        .font(.system(size: 15, weight: .medium))
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 16)
                        .padding(.vertical, 10)
                        .background(Brand.red.opacity(0.12))
                }
                if !compact, model.access != .view, model.ready {
                    PhoneDocumentFormatBar(
                        state: model.state, suggesting: model.shownMode == .suggesting, wide: true,
                        command: { model.command($0, $1) }, pictures: { model.insertPictures($0) }, comment: { model.beginComment() }
                    )
                }
            }
        }
    }

    // MARK: The toolbar

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        @Bindable var model = model
        ToolbarItem(placement: .principal) {
            VStack(spacing: 0) {
                Text(verbatim: model.title.isEmpty ? String(localized: "Document") : model.title)
                    .font(.heading(17))
                    .lineLimit(1)
                if let subtitle {
                    Text(verbatim: subtitle)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
            .frame(maxWidth: pad ? 360 : 200)
            .accessibilityElement(children: .combine)
        }
        ToolbarItemGroup(placement: .topBarTrailing) {
            if !compact {
                if !model.others.isEmpty {
                    HStack(spacing: -6) {
                        ForEach(model.others.prefix(4), id: \.self) { person in
                            Avatar(id: person, name: model.names.name(of: person), size: 26)
                                .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(Brand.paper, lineWidth: 2))
                        }
                    }
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel("Also here: \(model.others.map(model.names.name(of:)).formatted(.list(type: .and)))")
                }
                if model.access == .edit {
                    Picker("Mode", selection: $model.mode) {
                        Text("Editing").tag(DocumentRules.Mode.editing)
                        Text("Suggesting").tag(DocumentRules.Mode.suggesting)
                    }
                    .pickerStyle(.segmented)
                    .fixedSize()
                }
            }
            Button("Comments", systemImage: "text.bubble") {
                model.panel = model.panel == .comments ? nil : .comments
            }
            if !compact {
                Button("Versions", systemImage: "clock.arrow.circlepath") {
                    model.panel = model.panel == .versions ? nil : .versions
                }
                Button("Share", systemImage: "person.crop.circle.badge.plus") {
                    if let item = model.item { docs.sheet = .share(item) }
                }
                .disabled(model.item == nil)
            }
            Menu("More", systemImage: "ellipsis") { more }
                .disabled(model.item == nil)
        }
    }

    /// Under the title: how the words are changed, when it is not plain editing, and who else
    /// is here, on the iPhone.
    private var subtitle: String? {
        switch model.access {
        case .view: return String(localized: "View only")
        case .comment: return String(localized: "Suggesting")
        case .edit:
            if model.shownMode == .suggesting { return String(localized: "Suggesting") }
            if compact, !model.others.isEmpty {
                return String(localized: "Also here: \(model.others.map(model.names.name(of:)).formatted(.list(type: .and)))")
            }
            return nil
        }
    }

    /// What can be done to the document as a file.
    @ViewBuilder private var more: some View {
        @Bindable var model = model
        if let item = model.item {
            let manages = model.verbs?.contains("edit") ?? true
            if compact {
                if model.access == .edit {
                    Toggle("Suggest Changes", systemImage: "pencil.line", isOn: Binding(get: { model.mode == .suggesting }, set: { model.mode = $0 ? .suggesting : .editing }))
                }
                Button("Versions", systemImage: "clock.arrow.circlepath") { model.panel = .versions }
                Button("Share…", systemImage: "person.crop.circle.badge.plus") { docs.sheet = .share(item) }
                Divider()
            }
            Button("Rename…", systemImage: "pencil") { docs.sheet = .rename(item) }.disabled(!manages)
            Button("Move…", systemImage: "folder") { docs.sheet = .move(item) }.disabled(!manages)
            Button("Duplicate", systemImage: "plus.square.on.square") {
                Task {
                    if let copy = await docs.duplicate(item) { actions.show(.document(copy)) }
                }
            }
            Button(item.starred ? "Remove Star" : "Star", systemImage: item.starred ? "star.slash" : "star") { docs.star(item) }
            Menu("Download", systemImage: "arrow.down.circle") {
                Button("PDF") { docs.export(item, as: "pdf") }
                Button("Word") { docs.export(item, as: "docx") }
                Button("Markdown") { docs.export(item, as: "markdown") }
            }
            if let folder = model.path.last {
                Button("Show in \(DocsWords.name(of: folder))", systemImage: "folder") { actions.reveal(item.id, folder.id) }
            }
            Button("Copy Link", systemImage: "link") { docs.copyLink(to: item) }
            Divider()
            Button("Move to Trash", systemImage: "trash", role: .destructive) {
                docs.trash(item)
                actions.close()
            }
            .disabled(!manages)
        }
    }
}

/// An earlier version, compared with now: what was added since and what was taken out, and a
/// way back to it for whoever may edit.
private struct PhoneCompareBanner: View {
    let model: DocumentModel
    let version: DocumentVersion
    let compact: Bool

    var body: some View {
        let words = VStack(alignment: .leading, spacing: 2) {
            Text("Comparing with \(DocumentWords.version(version, newest: false))")
                .font(.system(size: 15, weight: .semibold))
                .lineLimit(2)
            HStack(spacing: 8) {
                Text("added").foregroundStyle(Brand.green).underline()
                Text("removed").foregroundStyle(Brand.red).strikethrough()
            }
            .font(.system(size: 14))
        }
        let buttons = HStack(spacing: 8) {
            Button("Stop Comparing") { model.compare(nil) }
                .buttonStyle(.glass)
            if model.access == .edit {
                Button("Restore This Version") { model.restore() }
                    .buttonStyle(.glassProminent)
                    .foregroundStyle(.white)
                    .tint(Brand.plum)
            }
        }
        Group {
            if compact {
                VStack(alignment: .leading, spacing: 10) {
                    HStack(spacing: 10) {
                        Image(systemName: "clock.arrow.circlepath").foregroundStyle(Brand.tint).accessibilityHidden(true)
                        words
                    }
                    buttons
                }
            } else {
                HStack(spacing: 10) {
                    Image(systemName: "clock.arrow.circlepath").foregroundStyle(Brand.tint).accessibilityHidden(true)
                    words
                    Spacer(minLength: 8)
                    buttons
                }
            }
        }
        .foregroundStyle(Brand.text)
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Brand.paperShade)
        .overlay(alignment: .bottom) { Brand.line.frame(height: 1) }
    }
}

/// What can be done to the words: Undo and Redo first, then the paragraph's style and the
/// marks, and a comment on what is chosen. It shows what is in force where the selection is,
/// as the page tells it. While suggesting only words change, so it keeps Undo, Redo and
/// Comment. On the iPad it floats over the top of the page, its tools in groups on Liquid
/// Glass; on the iPhone it is a bar over the keyboard, the rarer tools in a menu. A Markdown
/// file's bar neither puts pictures in nor begins comments.
struct PhoneDocumentFormatBar: View {
    let state: DocumentPageState
    var suggesting = false
    let wide: Bool
    /// Does something to the selection, in the page.
    let command: (String, [String: Any]) -> Void
    /// Puts the pictures chosen in the words.
    var pictures: (([URL]) -> Void)?
    var comment: (() -> Void)?
    @State private var linking = false
    @State private var address = ""
    @State private var photos = false
    @State private var camera = false
    @State private var files = false
    @State private var failed: String?

    var body: some View {
        Group {
            if wide { floating } else { keyboardBar }
        }
        .modifier(PhoneFilePickers(photos: $photos, camera: $camera, files: $files, picked: { urls in
            let chosen = DocumentRules.pictures(among: urls)
            if !chosen.isEmpty { pictures?(chosen) }
        }, failed: { failed = $0 }))
        .alert(state.link == nil ? "Add a Link" : "Change the Link", isPresented: $linking) {
            TextField("Address", text: $address, prompt: Text(verbatim: "https://"))
                .keyboardType(.URL)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
            if state.link != nil {
                Button("Remove Link", role: .destructive) { command("link", ["href": NSNull()]) }
            }
            Button("Cancel", role: .cancel) {}
            Button(state.link == nil ? "Add Link" : "Change") {
                if let href = DocumentRules.address(address) { command("link", ["href": href]) }
            }
        }
        .alert("The Picture Could Not Be Added", isPresented: Binding(get: { failed != nil }, set: { if !$0 { failed = nil } })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(verbatim: failed ?? "")
        }
    }

    // MARK: The iPad's

    /// The whole bar where the page has room for it; beside the inspector, the rarer tools in a
    /// menu, and Comment as its symbol.
    private var floating: some View {
        ViewThatFits(in: .horizontal) {
            floatingBar(roomy: true)
            floatingBar(roomy: false)
        }
        .padding(.vertical, 10)
        .padding(.horizontal, 12)
        .frame(maxWidth: .infinity)
    }

    private func floatingBar(roomy: Bool) -> some View {
        GlassEffectContainer(spacing: 10) {
            HStack(spacing: 10) {
                cluster {
                    tool("Undo", "arrow.uturn.backward", enabled: state.canUndo) { command("undo", [:]) }
                    tool("Redo", "arrow.uturn.forward", enabled: state.canRedo) { command("redo", [:]) }
                }
                if suggesting {
                    Label("Suggesting: only words change", systemImage: "pencil.line")
                        .font(.system(size: 15, weight: .medium))
                        .foregroundStyle(Brand.text.opacity(0.8))
                        .padding(.horizontal, 16)
                        .frame(height: 42)
                        .glassEffect(.regular, in: .capsule)
                } else {
                    styleMenu(wide: true)
                        .glassEffect(.regular.interactive(), in: .capsule)
                    cluster {
                        mark("Bold", "bold", state.bold, "bold")
                        mark("Italic", "italic", state.italic, "italic")
                        mark("Underline", "underline", state.underline, "underline")
                        if roomy { mark("Strikethrough", "strikethrough", state.strike, "strike") }
                    }
                    if roomy {
                        cluster {
                            tool("Link", "link", on: state.link != nil) { startLink() }
                            mark("Bulleted List", "list.bullet", state.bulletList, "bulletList")
                            mark("Numbered List", "list.number", state.orderedList, "orderedList")
                        }
                        cluster {
                            tool("Insert Table", "tablecells", enabled: !state.table) { command("table", [:]) }
                            if pictures != nil {
                                Menu {
                                    pictureSources
                                } label: {
                                    Image(systemName: "photo")
                                        .font(.system(size: 17, weight: .medium))
                                        .foregroundStyle(Brand.text)
                                        .frame(width: 40, height: 42)
                                        .contentShape(Rectangle())
                                }
                                .accessibilityLabel("Insert Picture")
                            }
                        }
                    } else {
                        cluster { moreFormatting }
                    }
                }
                if let comment {
                    Button(action: comment) {
                        Label("Comment", systemImage: "plus.bubble")
                            .labelStyle(.adaptive(roomy))
                            .font(.system(size: 15, weight: .semibold))
                            .foregroundStyle(.white)
                            .padding(.horizontal, roomy ? 16 : 13)
                            .frame(height: 42)
                            .contentShape(Capsule())
                    }
                    .buttonStyle(.plain)
                    .glassEffect(.regular.tint(Brand.plum).interactive(), in: .capsule)
                    .disabled(!state.selected)
                    .accessibilityIdentifier("doc-comment-begin")
                    .accessibilityLabel("Comment")
                    .opacity(state.selected ? 1 : 0.55)
                    .accessibilityHint(state.selected ? "" : String(localized: "Select some words to comment on them"))
                }
            }
        }
    }

    /// The rarer tools, in a menu of their own.
    private var moreFormatting: some View {
        Menu {
            Button("Strikethrough", systemImage: "strikethrough") { command("strike", [:]) }
            Button(state.link == nil ? "Link…" : "Change Link…", systemImage: "link") { startLink() }
            Button("Bulleted List", systemImage: "list.bullet") { command("bulletList", [:]) }
            Button("Numbered List", systemImage: "list.number") { command("orderedList", [:]) }
            Button("Insert Table", systemImage: "tablecells") { command("table", [:]) }
                .disabled(state.table)
            if pictures != nil {
                Menu("Insert Picture", systemImage: "photo") { pictureSources }
            }
        } label: {
            Image(systemName: "textformat")
                .font(.system(size: 17, weight: .medium))
                .foregroundStyle(Brand.text)
                .frame(width: 40, height: 42)
                .contentShape(Rectangle())
        }
        .accessibilityLabel("More Formatting")
    }

    private func cluster<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        HStack(spacing: 0) { content() }
            .padding(.horizontal, 5)
            .glassEffect(.regular.interactive(), in: .capsule)
    }

    /// One of the bar's buttons: lit while what it does is in force at the selection.
    private func mark(_ title: LocalizedStringKey, _ symbol: String, _ on: Bool, _ name: String) -> some View {
        tool(title, symbol, on: on) { command(name, [:]) }
    }

    private func tool(_ title: LocalizedStringKey, _ symbol: String, on: Bool = false, enabled: Bool = true, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 17, weight: on ? .bold : .medium))
                .foregroundStyle(on ? Brand.tint : Brand.text)
                .frame(width: 40, height: 42)
                .background(on ? Brand.tint.opacity(0.16) : .clear, in: Capsule())
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
        .opacity(enabled ? 1 : 0.4)
        .accessibilityLabel(title)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func styleMenu(wide: Bool) -> some View {
        Menu {
            Picker("Paragraph Style", selection: Binding(get: { state.heading }, set: { level in
                if level == 0 { command("paragraph", [:]) } else { command("heading", ["level": level]) }
            })) {
                ForEach(0..<4, id: \.self) { Text(verbatim: DocumentWords.heading($0)).tag($0) }
            }
        } label: {
            HStack(spacing: wide ? 6 : 3) {
                Text(verbatim: DocumentWords.heading(state.heading))
                    .font(wide ? .system(size: 17, weight: .semibold, design: .serif) : .system(size: 16))
                    .lineLimit(1)
                Image(systemName: "chevron.down").font(.system(size: 11, weight: .bold))
            }
            .foregroundStyle(Brand.text)
            .padding(.horizontal, wide ? 16 : 6)
            .frame(minWidth: wide ? 96 : 60, minHeight: wide ? 42 : 36)
            .contentShape(Capsule())
        }
        .accessibilityLabel("Paragraph Style, \(DocumentWords.heading(state.heading))")
    }

    @ViewBuilder private var pictureSources: some View {
        Button("Photos", systemImage: "photo.on.rectangle") { photos = true }
        Button("Camera", systemImage: "camera") { camera = true }
        Button("Files", systemImage: "folder") { files = true }
    }

    private func startLink() {
        address = state.link ?? ""
        linking = true
    }

    // MARK: The iPhone's

    private var keyboardBar: some View {
        HStack(spacing: 2) {
            tool("Undo", "arrow.uturn.backward", enabled: state.canUndo) { command("undo", [:]) }
            tool("Redo", "arrow.uturn.forward", enabled: state.canRedo) { command("redo", [:]) }
            if !suggesting {
                styleMenu(wide: false)
                mark("Bold", "bold", state.bold, "bold")
                mark("Italic", "italic", state.italic, "italic")
                mark("Underline", "underline", state.underline, "underline")
                moreFormatting
            }
            Spacer(minLength: 4)
            if let comment {
                Button(action: comment) {
                    Image(systemName: "plus.bubble")
                        .font(.system(size: 17, weight: .semibold))
                        .foregroundStyle(state.selected ? Brand.tint : Brand.text.opacity(0.4))
                        .frame(width: 44, height: 42)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .disabled(!state.selected)
                .accessibilityLabel("Comment")
                .accessibilityIdentifier("doc-comment-begin")
            }
        }
        .padding(.horizontal, 8)
        .glassEffect(.regular, in: .capsule)
        .padding(.horizontal, 8)
        .padding(.bottom, 6)
    }
}

private extension LabelStyle where Self == AdaptiveLabelStyle {
    /// The title and the symbol where there is room, the symbol alone where there is not.
    static func adaptive(_ roomy: Bool) -> AdaptiveLabelStyle { AdaptiveLabelStyle(roomy: roomy) }
}

private struct AdaptiveLabelStyle: LabelStyle {
    let roomy: Bool

    func makeBody(configuration: Configuration) -> some View {
        if roomy {
            HStack(spacing: 6) {
                configuration.icon
                configuration.title
            }
        } else {
            configuration.icon
        }
    }
}
#endif
