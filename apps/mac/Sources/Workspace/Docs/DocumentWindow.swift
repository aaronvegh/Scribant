#if os(macOS)
import SwiftUI
import UniformTypeIdentifiers

/// A document in a window of its own (decisions 0174, 0178). Its page is the web editor; the
/// window round it, the bar of what can be done to the words, and the panel of comments and
/// versions are the Mac's own.
struct DocumentWindow: View {
    @Environment(Org.self) private var org
    @Environment(DocsModel.self) private var docs
    @Environment(\.openWindow) private var openWindow
    @Environment(\.dismiss) private var dismiss
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.openOrgLink) private var openOrgLink
    @State private var model: DocumentModel
    @State private var sheet: Sheet?
    @State private var choosingPictures = false

    enum Sheet: Identifiable {
        case rename(DocsItem)
        case move(DocsItem)
        case share(DocsItem)
        case nameVersion(DocumentVersion)

        var id: String {
            switch self {
            case .rename: "rename"
            case .move: "move"
            case .share: "share"
            case .nameVersion(let version): "version-\(version.version)"
            }
        }
    }

    init(document: String) {
        _model = State(initialValue: DocumentModel(document: document))
    }

    var body: some View {
        @Bindable var model = model
        VStack(spacing: 0) {
            if let failure = model.failure {
                ContentUnavailableView("This Document Could Not Be Opened", systemImage: "doc.badge.ellipsis", description: Text(verbatim: failure))
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                bar
                HStack(spacing: 0) {
                    DocumentPageView(model: model)
                        .overlay {
                            if !model.ready {
                                ZStack {
                                    Brand.paper
                                    ProgressView()
                                }
                            }
                        }
                        .frame(minWidth: 420)
                    if model.panel != nil {
                        Rectangle().fill(Brand.line).frame(width: 1)
                        DocumentPanel(model: model) {
                            if let version = model.nameable { sheet = .nameVersion(version) }
                        }
                        .frame(width: 290)
                    }
                }
            }
        }
        .foregroundStyle(Brand.text)
        .background(Brand.paper.ignoresSafeArea())
        .tint(Brand.tint)
        .navigationTitle(model.title.isEmpty ? String(localized: "Document") : model.title)
        .navigationSubtitle(Text(verbatim: model.path.map(DocsWords.name(of:)).joined(separator: " › ")))
        .toolbar { toolbar }
        .task(id: org.account) {
            model.openInOrg = openOrgLink
            await model.use(org.core, org.account, names: org.names)
        }
        .onChange(of: org.names.people) { model.tellPeople() }
        .onChange(of: colorScheme) {
            // Once the window has taken the new look on.
            Task { model.lookChanged() }
        }
        .onDisappear { model.close() }
        .sheet(item: $sheet) { sheet in
            switch sheet {
            case .rename(let item): DocsNameSheet(title: "Rename Document", label: "Title", confirm: "Rename", name: item.name) { docs.rename(item, to: $0) }
            case .move(let item): DocsMoveSheet(item: item)
            case .share(let item): DocsShareSheet(item: item)
            case .nameVersion(let version):
                DocsNameSheet(title: "Name This Version", label: "Name", confirm: "Save", name: version.name ?? "", allowsEmpty: true) { model.name(version, $0) }
            }
        }
        .fileImporter(isPresented: $choosingPictures, allowedContentTypes: [.png, .jpeg, .gif, .webP], allowsMultipleSelection: true) { result in
            if case .success(let urls) = result { model.insertPictures(urls) }
        }
        .alert("That Could Not Be Done", isPresented: Binding(get: { model.trouble != nil }, set: { if !$0 { model.trouble = nil } })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(verbatim: model.trouble ?? "")
        }
    }

    // MARK: The toolbar

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        @Bindable var model = model
        if !model.others.isEmpty {
            ToolbarItem {
                HStack(spacing: -6) {
                    ForEach(model.others.prefix(5), id: \.self) { person in
                        Avatar(id: person, name: model.names.name(of: person), size: 24)
                            .help(model.names.name(of: person))
                    }
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("Also here: \(model.others.map(model.names.name(of:)).formatted(.list(type: .and)))")
            }
            ToolbarSpacer(.fixed)
        }
        ToolbarItem {
            switch model.access {
            case .view:
                Text("View only").font(.system(size: 12.5)).foregroundStyle(.secondary).padding(.horizontal, 6)
            case .comment:
                Text("Suggesting").font(.system(size: 12.5)).foregroundStyle(.secondary).padding(.horizontal, 6)
                    .help("You can comment and suggest changes; an editor accepts them")
            case .edit:
                Picker("Mode", selection: $model.mode) {
                    Text("Editing").tag(DocumentRules.Mode.editing)
                    Text("Suggesting").tag(DocumentRules.Mode.suggesting)
                }
                .pickerStyle(.segmented)
                .help("Change the words, or suggest changes for someone to accept")
            }
        }
        ToolbarSpacer(.fixed)
        ToolbarItemGroup {
            Toggle("Comments", systemImage: "text.bubble", isOn: Binding(get: { model.panel == .comments }, set: { model.panel = $0 ? .comments : nil }))
                .help("Comments and suggestions")
            Toggle("Versions", systemImage: "clock.arrow.circlepath", isOn: Binding(get: { model.panel == .versions }, set: { model.panel = $0 ? .versions : nil }))
                .help("Versions")
            Button("Share", systemImage: "person.crop.circle.badge.plus") {
                if let item = model.item { sheet = .share(item) }
            }
            .disabled(model.item == nil)
            Menu("More", systemImage: "ellipsis.circle") { more }
                .disabled(model.item == nil)
                .help("More")
                .accessibilityLabel("More")
        }
    }

    /// What can be done to the document as a file.
    @ViewBuilder private var more: some View {
        if let item = model.item {
            let manages = model.verbs?.contains("edit") ?? true
            Button("Rename…") { sheet = .rename(item) }.disabled(!manages)
            Button("Move…") { sheet = .move(item) }.disabled(!manages)
            Button("Duplicate", action: duplicate)
            Button(item.starred ? "Remove Star" : "Star") { docs.star(item) }
            Menu("Download") {
                Button("PDF…") { docs.export(item, as: "pdf") }
                Button("Word…") { docs.export(item, as: "docx") }
                Button("Markdown…") { docs.export(item, as: "markdown") }
            }
            if let folder = model.path.last {
                Button("Show in \(DocsWords.name(of: folder))") {
                    docs.reveal(item.id, in: folder.id)
                    openWindow(.docs, of: org.id)
                }
            }
            Button("Copy Link") { docs.copyLink(to: item) }
            Divider()
            Button("Move to Trash", role: .destructive) {
                docs.trash(item)
                dismiss()
            }
            .disabled(!manages)
        }
    }

    /// A copy beside it, opened in a window of its own.
    private func duplicate() {
        let core = org.core
        guard let item = model.item, let parent = item.parent else { return }
        Task {
            do {
                let copy: String = try await core.request("createFromTemplate", [
                    "parent": parent, "title": String(localized: "Copy of \(item.name)"), "template": item.id, "locale": Locale.current.identifier(.bcp47),
                ])
                DocumentOpener(openWindow: openWindow, org: org.id).open(copy)
            } catch {
                model.trouble = error.said
            }
        }
    }

    // MARK: Under the title bar

    @ViewBuilder private var bar: some View {
        if let version = model.comparing {
            compareBar(version)
        } else {
            if model.ended {
                Label("You can no longer see this document. What is here is as it was.", systemImage: "eye.slash")
                    .font(.system(size: 12.5, weight: .medium))
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 16)
                    .padding(.vertical, 8)
                    .background(Brand.red.opacity(0.12))
            }
            if model.access != .view {
                DocumentFormatBar(
                    state: model.state, suggesting: model.shownMode == .suggesting,
                    command: { model.command($0, $1) }, pictures: { choosingPictures = true }, comment: { model.beginComment() }
                )
            }
        }
    }

    private func compareBar(_ version: DocumentVersion) -> some View {
        HStack(spacing: 10) {
            Image(systemName: "clock.arrow.circlepath").foregroundStyle(Brand.tint).accessibilityHidden(true)
            Text("Comparing with \(DocumentWords.version(version, newest: false))")
                .font(.system(size: 12.5, weight: .medium))
                .lineLimit(1)
            Text("added").font(.system(size: 12)).padding(.horizontal, 5).background(Brand.green.opacity(0.2), in: RoundedRectangle(cornerRadius: 4))
            Text("removed").font(.system(size: 12)).strikethrough().padding(.horizontal, 5).background(Brand.red.opacity(0.15), in: RoundedRectangle(cornerRadius: 4))
            Spacer()
            if model.access == .edit {
                Button("Restore This Version") { model.restore() }
            }
            Button("Stop Comparing") { model.compare(nil) }
        }
        .controlSize(.small)
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .background(Brand.tint.opacity(0.08))
        .overlay(alignment: .bottom) { Brand.line.frame(height: 1) }
    }
}

/// What can be done to the words, in a bar of its own under the title bar. It shows what is
/// in force where the selection is, as the page tells it. A document's bar puts pictures in
/// and begins comments; a Markdown file's does neither.
struct DocumentFormatBar: View {
    let state: DocumentPageState
    var suggesting = false
    /// Does something to the selection, in the page.
    let command: (String, [String: Any]) -> Void
    var pictures: (() -> Void)?
    var comment: (() -> Void)?
    @State private var linking = false
    @State private var address = ""

    var body: some View {
        HStack(spacing: 12) {
            if suggesting {
                Label("Suggesting: only words change. What you type and delete is marked for an editor to accept.", systemImage: "pencil.line")
                    .font(.system(size: 12.5))
                    .lineLimit(2)
                Spacer(minLength: 8)
            } else {
                Picker("Paragraph Style", selection: Binding(get: { state.heading }, set: { level in
                    if level == 0 { command("paragraph", [:]) } else { command("heading", ["level": level]) }
                })) {
                    ForEach(0..<4, id: \.self) { Text(verbatim: DocumentWords.heading($0)).tag($0) }
                }
                .labelsHidden()
                .fixedSize()
                .accessibilityLabel("Paragraph Style")
                HStack(spacing: 2) {
                    mark("Bold", "bold", state.bold, "bold")
                    mark("Italic", "italic", state.italic, "italic")
                    mark("Underline", "underline", state.underline, "underline")
                    mark("Strikethrough", "strikethrough", state.strike, "strike")
                }
                mark("Link", "link", state.link != nil) {
                    address = state.link ?? ""
                    linking = true
                }
                .popover(isPresented: $linking, arrowEdge: .bottom) { linkBox(state.link) }
                HStack(spacing: 2) {
                    mark("Bulleted List", "list.bullet", state.bulletList, "bulletList")
                    mark("Numbered List", "list.number", state.orderedList, "orderedList")
                }
                mark("Insert Table", "tablecells", false, "table").disabled(state.table)
                if let pictures {
                    mark("Insert Picture", "photo", false, action: pictures)
                }
                Spacer(minLength: 8)
            }
            if let comment {
                Button(action: comment) {
                    Label("Comment", systemImage: "plus.bubble")
                }
                .labelStyle(.titleAndIcon)
                .buttonStyle(.borderless)
                .disabled(!state.selected)
                .help(state.selected ? "Comment on the selected words" : "Select some words to comment on them")
            }
        }
        .tint(Brand.text)
        .font(.system(size: 13))
        .padding(.horizontal, 16)
        .padding(.vertical, 7)
        .background(Brand.paperShade)
        .overlay(alignment: .bottom) { Brand.line.frame(height: 1) }
    }

    /// One of the bar's buttons: lit while what it does is in force at the selection.
    private func mark(_ title: LocalizedStringKey, _ symbol: String, _ on: Bool, _ name: String) -> some View {
        mark(title, symbol, on) { command(name, [:]) }
    }

    private func mark(_ title: LocalizedStringKey, _ symbol: String, _ on: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 13, weight: on ? .bold : .regular))
                .frame(width: 26, height: 22)
                .background(on ? Brand.tint.opacity(0.18) : .clear, in: RoundedRectangle(cornerRadius: 6, style: .continuous))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(title)
        .accessibilityLabel(title)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    /// Where a link goes: typed, changed or taken away.
    private func linkBox(_ current: String?) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            TextField("Address", text: $address, prompt: Text(verbatim: "https://"))
                .textFieldStyle(.roundedBorder)
                .frame(width: 280)
                .accessibilityLabel("Address")
                .onSubmit(setLink)
            HStack {
                if current != nil {
                    Button("Remove Link") {
                        command("link", ["href": NSNull()])
                        linking = false
                    }
                }
                Spacer()
                Button("Cancel", role: .cancel) { linking = false }
                Button(current == nil ? "Add Link" : "Change", action: setLink)
                    .keyboardShortcut(.defaultAction)
                    .disabled(DocumentRules.address(address) == nil)
            }
            .controlSize(.small)
        }
        .padding(14)
    }

    private func setLink() {
        guard let href = DocumentRules.address(address) else { return }
        command("link", ["href": href])
        linking = false
    }
}
#endif
