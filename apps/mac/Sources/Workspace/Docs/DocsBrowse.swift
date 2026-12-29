import SwiftUI
import UniformTypeIdentifiers

/// How Docs colours what an item is.
enum DocsTones {
    static func tone(of item: DocsItem) -> Color {
        if item.isFolder { return Brand.gold }
        if item.isDocument { return Color(hex: 0x5B4A8A) }
        return tone(kind: DocsWords.kind(of: item))
    }

    static func tone(kind: String) -> Color {
        switch kind {
        case "PDF": Brand.red
        case "CSV", "XLSX", "Spreadsheet": Brand.green
        case "Word": Brand.blue
        default: Color(hex: 0x6B6460)
        }
    }

    static func symbol(of item: DocsItem) -> String {
        item.isFolder ? "folder.fill" : item.isDocument ? "doc.text.fill" : "doc.fill"
    }
}

#if os(macOS)
/// What can be done to an item, from its menu.
struct DocsItemMenu: View {
    @Environment(DocsModel.self) private var model
    let item: DocsItem
    let open: (DocsItem) -> Void

    var body: some View {
        Button("Open") { open(item) }
        if item.isFile {
            if let app = model.appName(for: item.name) {
                Button("Open in \(app)") { model.openInApp(item) }
            }
            Button("Quick Look") { model.look(item) }
            Button("Download…") { model.download(item) }
        }
        if item.isDocument {
            Menu("Export As") {
                Button("Markdown…") { model.export(item, as: "markdown") }
                Button("Word…") { model.export(item, as: "docx") }
                Button("PDF…") { model.export(item, as: "pdf") }
            }
        }
        if model.isAway(item) {
            Button("Show in Enclosing Folder") { model.reveal(item.id, in: item.parent) }
        }
        Divider()
        Button("Rename…") { model.sheet = .rename(item) }
        Button("Move…") { model.sheet = .move(item) }
        Button(item.starred ? "Remove Star" : "Star") { model.star(item) }
        Button("Share…") { model.sheet = .share(item) }
        Button("Copy Link") { model.copyLink(to: item) }
        Divider()
        Button("Move to Trash", role: .destructive) { model.trash(item) }
    }
}

/// What can be done to a file on its way up.
private struct DocsUploadMenu: View {
    @Environment(DocsModel.self) private var model
    let upload: DocsUpload

    var body: some View {
        if upload.failed { Button("Try Uploading Again") { model.retry(upload) } }
        Button("Stop Uploading", role: .destructive) { model.cancel(upload) }
    }
}

/// What a place says when it holds nothing to show.
private struct DocsEmpty: View {
    @Environment(DocsModel.self) private var model

    var body: some View {
        if !model.listingLoaded {
            ProgressView()
        } else if !model.search.trimmed.isEmpty {
            ContentUnavailableView.search(text: model.search)
        } else if model.filter != .all {
            ContentUnavailableView("Nothing Here Matches", systemImage: "line.3.horizontal.decrease.circle")
        } else {
            switch model.place {
            case .recent: ContentUnavailableView("Nothing Recent", systemImage: "clock", description: Text("Documents you open, make or change show here."))
            case .starred: ContentUnavailableView("Nothing Starred", systemImage: "star")
            case .shared: ContentUnavailableView("Nothing Shared with You", systemImage: "person.2")
            default: ContentUnavailableView("This Folder Is Empty", systemImage: "folder", description: Text(model.canCreate ? "Drop files here, or choose New." : ""))
            }
        }
    }
}

// MARK: Icons

/// A place's items as icons: its folders, then its documents and files as small pages.
struct DocsIcons: View {
    @Environment(DocsModel.self) private var model
    let open: (DocsItem) -> Void

    var body: some View {
        let items = model.items
        let folders = items.filter(\.isFolder)
        let others = items.filter { !$0.isFolder }
        let uploading = model.uploading
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                if !folders.isEmpty {
                    Text("Folders").font(.system(size: 15, weight: .semibold, design: .serif))
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 170), spacing: 10)], alignment: .leading, spacing: 10) {
                        ForEach(folders) { folder in
                            DocsFolderCard(item: folder, selected: model.selection == folder.id)
                                .modifier(DocsChoosing(item: folder, open: open))
                        }
                    }
                }
                if !others.isEmpty || !uploading.isEmpty {
                    Text("Documents and files")
                        .font(.system(size: 15, weight: .semibold, design: .serif))
                        .padding(.top, folders.isEmpty ? 0 : 8)
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 170), spacing: 14)], alignment: .leading, spacing: 18) {
                        ForEach(others) { item in
                            DocsTile(item: item, selected: model.selection == item.id)
                                .modifier(DocsChoosing(item: item, open: open))
                        }
                        ForEach(uploading) { upload in
                            DocsUploadTile(upload: upload)
                                .contextMenu { DocsUploadMenu(upload: upload) }
                        }
                    }
                }
            }
            .foregroundStyle(Brand.text)
            .padding(20)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .accessibilityLabel("Items")
        .overlay {
            if items.isEmpty, uploading.isEmpty { DocsEmpty() }
        }
        // A click on nothing lets the chosen item go.
        .background { Color.clear.contentShape(Rectangle()).onTapGesture { model.selection = nil } }
    }
}

/// Choosing an item with a click, opening it with two, and its menu.
private struct DocsChoosing: ViewModifier {
    @Environment(DocsModel.self) private var model
    let item: DocsItem
    let open: (DocsItem) -> Void

    func body(content: Content) -> some View {
        content
            .contentShape(Rectangle())
            // Dragged to a folder, it moves there; a folder takes what is dragged to it.
            .modifier(DocsDragging(item: item))
            .onTapGesture { model.selection = item.id }
            .simultaneousGesture(TapGesture(count: 2).onEnded { open(item) })
            .contextMenu { DocsItemMenu(item: item, open: open) }
            .accessibilityElement(children: .combine)
            .accessibilityLabel(DocsWords.spoken(item))
            .accessibilityAddTraits(model.selection == item.id ? [.isButton, .isSelected] : .isButton)
            .accessibilityAction { model.selection = item.id }
            .accessibilityAction(named: "Open") { open(item) }
    }
}

private struct DocsFolderCard: View {
    let item: DocsItem
    let selected: Bool

    var body: some View {
        HStack(spacing: 9) {
            Image(systemName: "folder.fill").foregroundStyle(Brand.gold).accessibilityHidden(true)
            Text(verbatim: item.name).font(.system(size: 13.5, weight: .medium)).lineLimit(1)
            Spacer(minLength: 0)
            if item.starred { Image(systemName: "star.fill").font(.system(size: 10)).foregroundStyle(Brand.gold).accessibilityLabel("Starred") }
        }
        .padding(.horizontal, 11)
        .padding(.vertical, 10)
        .card()
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Brand.tint, lineWidth: selected ? 2 : 0))
        .opacity(item.pending ? 0.6 : 1)
    }
}

/// A document or a file as a small page, with its name under it.
private struct DocsTile: View {
    @Environment(DocsModel.self) private var model
    let item: DocsItem
    let selected: Bool
    @State private var hovered = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            DocsPreview(item: item)
                .frame(height: 120)
                .framed(8)
                .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(Brand.tint, lineWidth: selected ? 2 : 0))
                .overlay(alignment: .topTrailing) {
                    if item.checkOut != nil {
                        Image(systemName: "lock.fill").font(.system(size: 11)).foregroundStyle(Brand.green).padding(7).accessibilityHidden(true)
                    }
                }
                .shadow(color: .black.opacity(hovered ? 0.14 : 0), radius: 8, y: 3)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 4) {
                    Text(verbatim: item.name)
                        .font(.system(size: 13.5, weight: .semibold))
                        .lineLimit(1)
                        .truncationMode(.middle)
                    if item.starred { Image(systemName: "star.fill").font(.system(size: 9.5)).foregroundStyle(Brand.gold).accessibilityHidden(true) }
                }
                Text(verbatim: detail)
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
        }
        .opacity(item.pending ? 0.6 : 1)
        .onHover { hovered = $0 }
    }

    /// Under the name: who has it checked out, or who owns it and when it changed.
    private var detail: String {
        let note = DocsWords.note(of: item, names: model.names.name(of:), me: model.account?.user ?? "")
        if !note.isEmpty { return note }
        let when = MailWords.short(item.modified)
        return item.isFile ? "\(DocsWords.size(item.size)) · \(when)" : "\(model.names.name(of: item.owner)) · \(when)"
    }
}

/// What a document or a file looks like, small: its thumbnail where the server made one, a
/// page for a document, or its kind in large letters.
struct DocsPreview: View {
    @Environment(DocsModel.self) private var model
    let item: DocsItem

    var body: some View {
        ZStack(alignment: .topLeading) {
            RoundedRectangle(cornerRadius: 8, style: .continuous).fill(Brand.paperShade)
            if item.isFile, item.thumbnail, let image = model.pictures.thumbnail(of: item.id, version: item.fileVersion) {
                Image(nsImage: image)
                    .resizable()
                    .scaledToFill()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .clipped()
            } else if item.isDocument {
                VStack(alignment: .leading, spacing: 6) {
                    Text(verbatim: item.name)
                        .font(.system(size: 9.5, weight: .bold, design: .serif))
                        .lineLimit(2)
                    ForEach(0..<6, id: \.self) { line in
                        RoundedRectangle(cornerRadius: 1.5)
                            .fill(Brand.text.opacity(0.16))
                            .frame(width: line == 5 ? 70 : line == 2 ? 110 : 128, height: 3)
                    }
                }
                .padding(14)
            } else {
                Text(verbatim: DocsWords.kind(of: item))
                    .font(.system(size: 20, weight: .heavy, design: .rounded))
                    .foregroundStyle(DocsTones.tone(of: item))
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .accessibilityHidden(true)
    }
}

/// A file on its way up: how far it has got, or that it stopped.
private struct DocsUploadTile: View {
    @Environment(DocsModel.self) private var model
    let upload: DocsUpload

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(Brand.paperShade)
                .frame(height: 120)
                .overlay {
                    if upload.failed {
                        VStack(spacing: 6) {
                            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(Brand.red).accessibilityHidden(true)
                            Button("Try Again") { model.retry(upload) }.controlSize(.small)
                        }
                    } else {
                        ProgressView(value: upload.progress).frame(width: 90).accessibilityLabel("Uploading")
                    }
                }
                .framed(8)
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: upload.name).font(.system(size: 13.5, weight: .semibold)).lineLimit(1).truncationMode(.middle)
                Text(upload.failed ? "Couldn’t upload" : "Uploading…")
                    .font(.system(size: 12))
                    .foregroundStyle(upload.failed ? Brand.red : .secondary)
            }
        }
        .opacity(upload.failed ? 1 : 0.75)
        .accessibilityElement(children: .combine)
    }
}

// MARK: A list

/// A place's items as a list, ordered by a column: folders first.
struct DocsList: View {
    @Environment(DocsModel.self) private var model
    let open: (DocsItem) -> Void
    @FocusState private var focused: Bool

    var body: some View {
        let items = model.items
        let uploading = model.uploading
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                heading("Name", .name).frame(maxWidth: .infinity, alignment: .leading)
                heading("Modified", .modified).frame(width: 110, alignment: .leading)
                heading("Size", .size).frame(width: 64, alignment: .trailing)
                heading("Kind", .kind).frame(width: 84, alignment: .leading)
                Text("Owner").frame(width: 44, alignment: .leading)
            }
            .font(.system(size: 11.5, weight: .semibold))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 14)
            .padding(.vertical, 6)
            Brand.line.frame(height: 1)
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(items) { item in
                            DocsListRow(item: item, selected: model.selection == item.id)
                                .modifier(DocsChoosing(item: item, open: open))
                                .id(item.id)
                        }
                        ForEach(uploading) { upload in
                            DocsUploadRow(upload: upload)
                                .contextMenu { DocsUploadMenu(upload: upload) }
                        }
                    }
                    .foregroundStyle(Brand.text)
                    .padding(.vertical, 4)
                }
                .accessibilityLabel("Items")
                .onChange(of: model.selection) { _, id in
                    if let id { proxy.scrollTo(id) }
                }
            }
            .overlay {
                if items.isEmpty, uploading.isEmpty { DocsEmpty() }
            }
        }
        .focusable(interactions: .edit)
        .focused($focused)
        .focusEffectDisabled()
        .onKeyPress(keys: [.upArrow, .downArrow]) { press in
            move(by: press.key == .downArrow ? 1 : -1, in: items)
            return .handled
        }
        .onKeyPress(.return) {
            guard let item = model.item else { return .ignored }
            open(item)
            return .handled
        }
        .onKeyPress(.space) {
            guard let item = model.item, item.isFile else { return .ignored }
            model.look(item)
            return .handled
        }
    }

    /// A column's name, pressed to order the list by it, and again to turn the order round.
    private func heading(_ title: LocalizedStringKey, _ order: DocsRules.Order) -> some View {
        Button {
            if model.order == order {
                model.ascending.toggle()
            } else {
                model.order = order
                model.ascending = order == .name || order == .kind
            }
        } label: {
            HStack(spacing: 4) {
                Text(title)
                if model.order == order, model.place != .recent {
                    Image(systemName: model.ascending ? "chevron.up" : "chevron.down")
                        .font(.system(size: 8, weight: .bold))
                        .accessibilityLabel(model.ascending ? "Ascending" : "Descending")
                }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(model.place == .recent)
    }

    private func move(by step: Int, in items: [DocsItem]) {
        guard !items.isEmpty else { return }
        guard let current = items.firstIndex(where: { $0.id == model.selection }) else {
            model.selection = step > 0 ? items.first?.id : items.last?.id
            return
        }
        model.selection = items[min(max(current + step, 0), items.count - 1)].id
    }
}

private struct DocsListRow: View {
    @Environment(DocsModel.self) private var model
    let item: DocsItem
    let selected: Bool
    @State private var hovered = false

    var body: some View {
        let note = DocsWords.note(of: item, names: model.names.name(of:), me: model.account?.user ?? "")
        HStack(spacing: 10) {
            Image(systemName: DocsTones.symbol(of: item))
                .foregroundStyle(DocsTones.tone(of: item))
                .frame(width: 20)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 4) {
                    Text(verbatim: item.name).font(.system(size: 13.5)).lineLimit(1).truncationMode(.middle)
                    if item.starred { Image(systemName: "star.fill").font(.system(size: 9.5)).foregroundStyle(Brand.gold).accessibilityHidden(true) }
                }
                if !note.isEmpty {
                    Text(verbatim: note).font(.system(size: 11.5)).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            Text(verbatim: MailWords.short(item.modified)).frame(width: 110, alignment: .leading)
            Text(verbatim: DocsWords.size(item.size)).frame(width: 64, alignment: .trailing)
            Text(verbatim: DocsWords.kind(of: item)).lineLimit(1).frame(width: 84, alignment: .leading)
            Avatar(id: item.owner, name: model.names.name(of: item.owner), size: 20)
                .frame(width: 44, alignment: .leading)
                .help(model.names.name(of: item.owner))
        }
        .font(.system(size: 12.5))
        .opacity(item.pending ? 0.6 : 1)
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
        .rowHighlight(selected: selected, hovered: hovered)
        .padding(.horizontal, 6)
        .onHover { hovered = $0 }
    }
}

private struct DocsUploadRow: View {
    @Environment(DocsModel.self) private var model
    let upload: DocsUpload

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: "arrow.up.doc").foregroundStyle(.secondary).frame(width: 20).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: upload.name).font(.system(size: 13.5)).lineLimit(1).truncationMode(.middle)
                if upload.failed {
                    Text("Couldn’t upload").font(.system(size: 11.5)).foregroundStyle(Brand.red)
                } else {
                    ProgressView(value: upload.progress).frame(maxWidth: 160).accessibilityLabel("Uploading")
                }
            }
            Spacer(minLength: 8)
            if upload.failed { Button("Try Again") { model.retry(upload) }.controlSize(.small) }
            Text(verbatim: DocsWords.size(upload.size)).font(.system(size: 12.5)).foregroundStyle(.secondary)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 6)
        .opacity(upload.failed ? 1 : 0.75)
        .accessibilityElement(children: .combine)
    }
}

// MARK: Columns

/// A place's items as columns: each container on the way to it beside the next, and what is
/// known of the chosen item at the end.
struct DocsColumns: View {
    @Environment(DocsModel.self) private var model
    let open: (DocsItem) -> Void

    var body: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 0) {
                ForEach(Array(model.columns.enumerated()), id: \.element.id) { index, column in
                    // The item of this column that leads on is the next container.
                    let next = index + 1 < model.columns.count ? model.columns[index + 1].id : model.place?.folder
                    DocsColumn(items: DocsRules.sorted(column.listing.items, by: .name, ascending: true), chosen: next, open: open)
                    Brand.line.frame(width: 1)
                }
                DocsColumn(items: model.items, chosen: model.selection, open: open)
                Brand.line.frame(width: 1)
                if let item = model.item {
                    DocsDetail(item: item, open: open).frame(width: 300)
                } else {
                    Color.clear.frame(width: 300)
                }
            }
        }
        .scrollIndicators(.visible)
    }
}

private struct DocsColumn: View {
    @Environment(DocsModel.self) private var model
    let items: [DocsItem]
    let chosen: String?
    let open: (DocsItem) -> Void

    var body: some View {
        ScrollView {
            LazyVStack(spacing: 1) {
                ForEach(items) { item in
                    HStack(spacing: 8) {
                        Image(systemName: DocsTones.symbol(of: item))
                            .foregroundStyle(DocsTones.tone(of: item))
                            .frame(width: 18)
                            .accessibilityHidden(true)
                        Text(verbatim: item.name).font(.system(size: 13)).lineLimit(1).truncationMode(.middle)
                        Spacer(minLength: 4)
                        if item.isFolder {
                            Image(systemName: "chevron.right").font(.system(size: 9, weight: .semibold)).foregroundStyle(.tertiary).accessibilityHidden(true)
                        }
                    }
                    .padding(.horizontal, 8)
                    .padding(.vertical, 5)
                    .rowHighlight(selected: item.id == chosen, hovered: false)
                    .contentShape(Rectangle())
                    .modifier(DocsDragging(item: item))
                    // A folder is gone into. Anything else is chosen: in the folder it is in, or
                    // where it is listed, in Recent, Starred or Shared with me.
                    .onTapGesture { choose(item) }
                    .simultaneousGesture(TapGesture(count: 2).onEnded { if !item.isFolder { open(item) } })
                    .contextMenu { DocsItemMenu(item: item, open: open) }
                    .accessibilityElement(children: .combine)
                    .accessibilityAddTraits(item.id == chosen ? [.isButton, .isSelected] : .isButton)
                    .accessibilityAction { choose(item) }
                }
            }
            .foregroundStyle(Brand.text)
            .padding(6)
        }
        .frame(width: 220)
    }

    private func choose(_ item: DocsItem) {
        if item.isFolder {
            model.choose(.folder(item.id))
        } else if let parent = item.parent, model.place != .folder(parent), !model.isAway(item) {
            model.choose(.folder(parent))
            model.selection = item.id
        } else {
            model.selection = item.id
        }
    }
}

extension DocsWords {
    /// An item as VoiceOver reads it.
    static func spoken(_ item: DocsItem) -> String {
        var parts = [item.name, kind(of: item)]
        if item.starred { parts.append(String(localized: "starred")) }
        if item.checkOut != nil { parts.append(String(localized: "checked out")) }
        return parts.joined(separator: ", ")
    }
}

// MARK: Moving by dragging

#endif
/// An item dragged in Docs, to drop in a folder.
nonisolated struct DocsDrag: Codable, Transferable {
    let item: String
    /// The folder it is in.
    let parent: String?

    static var transferRepresentation: some TransferRepresentation {
        CodableRepresentation(contentType: .docsItem)
    }
}

extension UTType {
    /// Declared in each app's Info.plist (apps/mac/build.sh, apps/ios/project.yml).
    nonisolated static let docsItem = UTType(exportedAs: "dev.scribant.docs-item")
}
#if os(macOS)

/// An item that can be dragged to a folder, and, if it is a folder, dropped on.
struct DocsDragging: ViewModifier {
    @Environment(DocsModel.self) private var model
    let item: DocsItem

    func body(content: Content) -> some View {
        let dragged = content
            .draggable(model.dragged(item))
            .dragConfiguration(DragConfiguration(operationsWithinApp: .init(allowMove: true)))
        if item.isFolder {
            dragged.modifier(DocsDropping(folder: item.id))
        } else {
            dragged
        }
    }
}

/// A folder that what is dragged moves into: while it is over the folder, the folder shows
/// that is where it will go.
struct DocsDropping: ViewModifier {
    @Environment(DocsModel.self) private var model
    let folder: String
    /// In the sidebar, on its colour, the mark is cream; on the page, the tint.
    var inSidebar = false
    @State private var targeted = false

    func body(content: Content) -> some View {
        content
            .overlay {
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .fill((inSidebar ? Brand.cream : Brand.tint).opacity(targeted ? 0.16 : 0))
                    .strokeBorder(inSidebar ? Brand.cream : Brand.tint, lineWidth: targeted ? 2 : 0)
                    .allowsHitTesting(false)
            }
            .dropDestination(for: DocsDrag.self, isEnabled: model.takesDragged(into: folder)) { drags, _ in
                targeted = false
                model.drop(drags, into: folder)
            }
            .dropConfiguration { _ in DropConfiguration(operation: .move) }
            .onDropSessionUpdated { session in
                switch session.phase {
                case .entering, .active: targeted = true
                default: targeted = false
                }
            }
    }
}
#endif
