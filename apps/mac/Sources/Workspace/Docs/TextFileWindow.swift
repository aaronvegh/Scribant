#if os(macOS)
import SwiftUI

/// A text or Markdown file in a window of its own (decisions 0115, 0179): the document's
/// window with less in it. Its page is the web editor; a Markdown file has the bar of what
/// can be done to its words, and a text file is shown as it is.
struct TextFileWindow: View {
    @Environment(Org.self) private var org
    @Environment(DocsModel.self) private var docs
    @Environment(\.openWindow) private var openWindow
    @Environment(\.dismiss) private var dismiss
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.openOrgLink) private var openOrgLink
    @State private var model: TextFileModel
    @State private var sheet: Sheet?

    enum Sheet: Identifiable {
        case rename(DocsItem)
        case move(DocsItem)
        case share(DocsItem)

        var id: String {
            switch self {
            case .rename: "rename"
            case .move: "move"
            case .share: "share"
            }
        }
    }

    init(file: String) {
        _model = State(initialValue: TextFileModel(file: file))
    }

    var body: some View {
        VStack(spacing: 0) {
            if let failure = model.failure {
                ContentUnavailableView {
                    Label("This File Could Not Be Opened Here", systemImage: "doc.badge.ellipsis")
                } description: {
                    Text(verbatim: failure)
                } actions: {
                    if let item = model.item {
                        Button("Quick Look") { docs.look(item) }
                        if let app = docs.appName(for: item.name) {
                            Button("Open in \(app)") { docs.openInApp(item) }
                        }
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                notice
                if !model.plain, model.editable {
                    DocumentFormatBar(state: model.state, command: { model.command($0, $1) })
                }
                DocumentPageView(model: model)
                    .overlay {
                        if !model.ready {
                            ZStack {
                                Brand.paper
                                ProgressView()
                            }
                        }
                    }
            }
        }
        .foregroundStyle(Brand.text)
        .background(Brand.paper.ignoresSafeArea())
        .tint(Brand.tint)
        .navigationTitle(model.title.isEmpty ? String(localized: "Text File") : model.title)
        .navigationSubtitle(Text(verbatim: model.path.map(DocsWords.name(of:)).joined(separator: " › ")))
        .toolbar { toolbar }
        .quickLookPreview(Binding(get: { docs.looking }, set: { docs.looking = $0 }))
        .task(id: org.account) {
            model.openInOrg = openOrgLink
            await model.use(org.core, org.account, names: org.names)
        }
        .onChange(of: org.names.people) { model.tellHead() }
        .onChange(of: colorScheme) {
            Task { model.lookChanged() }
        }
        .onDisappear { model.close() }
        .sheet(item: $sheet) { sheet in
            switch sheet {
            case .rename(let item): DocsNameSheet(title: "Rename", label: "Name", confirm: "Rename", name: item.name) { docs.rename(item, to: $0) }
            case .move(let item): DocsMoveSheet(item: item)
            case .share(let item): DocsShareSheet(item: item)
            }
        }
    }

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
        HStack(spacing: 10) {
            Image(systemName: symbol).foregroundStyle(tone).accessibilityHidden(true)
            Text(text)
                .font(.system(size: 12.5, weight: .medium))
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 8)
            actions()
        }
        .controlSize(.small)
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .background(tone.opacity(0.1))
        .overlay(alignment: .bottom) { Brand.line.frame(height: 1) }
    }

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        ToolbarItem {
            status
                .labelStyle(.titleAndIcon)
                .font(.system(size: 12.5))
                .foregroundStyle(.secondary)
                .padding(.horizontal, 8)
        }
        ToolbarSpacer(.fixed)
        ToolbarItemGroup {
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
        case .waiting: Label("Saved on this Mac", systemImage: "icloud.slash").help("It is sent when this Mac is online again")
        case .newer: Label("Not saved", systemImage: "exclamationmark.circle")
        case .failed: Label("Not saved", systemImage: "exclamationmark.triangle")
        }
    }

    @ViewBuilder private var more: some View {
        if let item = model.item {
            let changes = model.verbs?.contains("edit") ?? true
            Button("Rename…") { sheet = .rename(item) }.disabled(!changes)
            Button("Move…") { sheet = .move(item) }.disabled(!changes)
            Button(item.starred ? "Remove Star" : "Star") { docs.star(item) }
            Divider()
            if let app = docs.appName(for: item.name) {
                Button("Open in \(app)") { docs.openInApp(item) }
            }
            Button("Quick Look") { docs.look(item) }
            Button("Download…") { docs.download(item) }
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
            .disabled(!changes)
        }
    }
}
#endif
