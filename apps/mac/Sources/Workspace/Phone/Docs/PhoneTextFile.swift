#if os(iOS)
import SwiftUI

/// A text or Markdown file, changed in Docs (decisions 0115, 0179): the document's page with
/// less round it. A Markdown file has the bar of what can be done to its words, a text file is
/// shown as it is, and each is saved as its next version a moment after the typing stops.
struct PhoneTextFile: View {
    @Environment(Org.self) private var org
    @Environment(DocsModel.self) private var docs
    @Environment(\.docsActions) private var actions
    @Environment(\.phoneShow) private var phoneShow
    @Environment(\.phoneLayout) private var layout
    @Environment(\.colorScheme) private var colorScheme
    @State private var model: TextFileModel
    @State private var keyboard = false

    init(file: String) {
        _model = State(initialValue: TextFileModel(file: file))
    }

    private var pad: Bool { UIDevice.current.userInterfaceIdiom == .pad }

    var body: some View {
        Group {
            if let failure = model.failure {
                ContentUnavailableView {
                    Label("This File Could Not Be Opened Here", systemImage: "doc.badge.ellipsis")
                } description: {
                    Text(verbatim: failure)
                } actions: {
                    if let item = model.item {
                        Button("Quick Look") { docs.look(item) }
                        Button("Open In…") { docs.openIn(item) }
                    }
                }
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
                    .safeAreaInset(edge: .top, spacing: 0) {
                        VStack(spacing: 0) {
                            notice
                            if !layout.pushes, formats {
                                PhoneDocumentFormatBar(state: model.state, wide: true, command: { model.command($0, $1) })
                            }
                        }
                    }
                    .safeAreaInset(edge: .bottom, spacing: 0) {
                        if layout.pushes, keyboard, formats {
                            PhoneDocumentFormatBar(state: model.state, wide: false, command: { model.command($0, $1) })
                        }
                    }
            }
        }
        .foregroundStyle(Brand.text)
        .background(Brand.paper.ignoresSafeArea())
        .tint(Brand.tint)
        .navigationTitle(model.title.isEmpty ? String(localized: "Text File") : model.title)
        .toolbarTitleDisplayMode(.inline)
        .toolbarVisibility(.hidden, for: .tabBar)
        .toolbar { toolbar }
        .task(id: org.account) {
            model.openInOrg = { link in
                if let object = OrgLinks.object(link) { phoneShow.object(object) }
            }
            await model.use(org.core, org.account, names: org.names)
        }
        .onChange(of: org.names.people) { model.tellHead() }
        .onChange(of: colorScheme) {
            Task { model.lookChanged() }
        }
        .onDisappear { model.close() }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillShowNotification)) { _ in keyboard = true }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in keyboard = false }
    }

    /// Whether the words have a bar of what can be done to them: a Markdown file's that can be
    /// changed.
    private var formats: Bool { !model.plain && model.editable }

    /// What stands in the way of changing the file, said above its words.
    @ViewBuilder private var notice: some View {
        switch model.saving {
        case .newer:
            banner("Someone saved a newer version of this file. Your last changes here were not saved.", symbol: "arrow.triangle.2.circlepath", tone: Brand.tint) {
                Button("Show the Newer Version") { model.reload() }
            }
        case .failed(let why):
            banner(why.isEmpty ? "The file could not be saved." : "The file could not be saved: \(why)", symbol: "exclamationmark.triangle.fill", tone: Brand.red) { EmptyView() }
        default:
            if model.asksFirst {
                banner("This file has Markdown that can’t be kept here. Saving a change writes it again without that.", symbol: "info.circle", tone: Brand.gold) {
                    Button("Edit Anyway") { model.accepted = true }
                }
            } else if model.ready, !model.editable {
                banner(model.item?.checkOut.map { "Checked out by \(model.names.name(of: $0.by)). You can read it." } ?? "You can read this file, not change it.", symbol: "lock.fill", tone: Brand.gold) { EmptyView() }
            }
        }
    }

    private func banner<Actions: View>(_ text: LocalizedStringKey, symbol: String, tone: Color, @ViewBuilder actions: () -> Actions) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                Image(systemName: symbol).foregroundStyle(tone).accessibilityHidden(true)
                Text(text)
                    .font(.system(size: 15, weight: .medium))
                    .fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 0)
            }
            actions()
                .buttonStyle(.glass)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(tone.opacity(0.1))
        .overlay(alignment: .bottom) { Brand.line.frame(height: 1) }
    }

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        ToolbarItem(placement: .principal) {
            VStack(spacing: 0) {
                Text(verbatim: model.title.isEmpty ? String(localized: "Text File") : model.title)
                    .font(.heading(17))
                    .lineLimit(1)
                status
                    .labelStyle(.titleOnly)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            .frame(maxWidth: pad ? 360 : 200)
            .accessibilityElement(children: .combine)
        }
        ToolbarItemGroup(placement: .topBarTrailing) {
            Button("Share", systemImage: "person.crop.circle.badge.plus") {
                if let item = model.item { docs.sheet = .share(item) }
            }
            .disabled(model.item == nil)
            Menu("More", systemImage: "ellipsis") { more }
                .disabled(model.item == nil)
        }
    }

    /// Where saving is: the file is saved as its next version a moment after the typing stops.
    @ViewBuilder private var status: some View {
        switch model.saving {
        case .saved:
            if let version = model.item?.fileVersion {
                Label("Saved as version \(version)", systemImage: "checkmark.circle")
            } else {
                Label("Saved", systemImage: "checkmark.circle")
            }
        case .saving: Label("Saving…", systemImage: "arrow.triangle.2.circlepath")
        case .waiting:
            Label(pad ? "Saved on this iPad" : "Saved on this iPhone", systemImage: "icloud.slash")
        case .newer: Label("Not saved", systemImage: "exclamationmark.circle")
        case .failed: Label("Not saved", systemImage: "exclamationmark.triangle")
        }
    }

    @ViewBuilder private var more: some View {
        if let item = model.item {
            let changes = model.verbs?.contains("edit") ?? true
            Button("Rename…", systemImage: "pencil") { docs.sheet = .rename(item) }.disabled(!changes)
            Button("Move…", systemImage: "folder") { docs.sheet = .move(item) }.disabled(!changes)
            Button(item.starred ? "Remove Star" : "Star", systemImage: item.starred ? "star.slash" : "star") { docs.star(item) }
            Divider()
            Button("Quick Look", systemImage: "eye") { docs.look(item) }
            Button("Open In…", systemImage: "arrow.up.forward.app") { docs.openIn(item) }
            Button("Save to Files", systemImage: "folder") { docs.download(item) }
            if let folder = model.path.last {
                Button("Show in \(DocsWords.name(of: folder))", systemImage: "folder") { actions.reveal(item.id, folder.id) }
            }
            Button("Copy Link", systemImage: "link") { docs.copyLink(to: item) }
            Divider()
            Button("Move to Trash", systemImage: "trash", role: .destructive) {
                docs.trash(item)
                actions.close()
            }
            .disabled(!changes)
        }
    }
}
#endif
