#if os(iOS)
import SwiftUI
import UniformTypeIdentifiers

extension EnvironmentValues {
    /// The item shown beside its folder, where there are columns for both.
    @Entry var docsChosen: String?
}

/// A place's documents and files, folders first unless another order is chosen, under All,
/// Mine and This week. A file on its way up shows how far it has got. An item is dragged to a
/// folder to move there. Under another's screen, as a folder under the one opened from it, it
/// shows what it last held.
struct PhoneDocsFolder: View {
    @Environment(DocsModel.self) private var model
    @Environment(\.docsChosen) private var chosen
    let place: DocsPlace

    var body: some View {
        @Bindable var model = model
        let items = model.items(of: place)
        let uploading = model.place == place ? model.uploading : []
        List {
            Picker("Show", selection: $model.filter) {
                Text("All").tag(DocsRules.Filter.all)
                Text("Mine").tag(DocsRules.Filter.mine)
                Text("This week").tag(DocsRules.Filter.week)
            }
            .pickerStyle(.segmented)
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
            .listRowInsets(EdgeInsets(top: 6, leading: 16, bottom: 6, trailing: 16))
            ForEach(items) { item in
                PhoneDocsItemRow(item: item, chosen: chosen == item.id)
            }
            ForEach(uploading) { upload in
                PhoneDocsUploadRow(upload: upload)
                    .listRowBackground(Color.clear)
                    .listRowSeparatorTint(Brand.line)
                    .listRowInsets(EdgeInsets(top: 9, leading: 16, bottom: 9, trailing: 16))
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(Brand.paper)
        .overlay {
            if items.isEmpty, uploading.isEmpty { PhoneDocsEmpty(place: place) }
        }
        .holding(
            model.place == place ? model.holding : nil,
            what: model.holding?.name ?? title,
            why: ThisDevice.says(
                mac: String(localized: "This Mac keeps the folders you’ve starred or opened lately. You can open this one when the Mac is online."),
                pad: String(localized: "This iPad keeps the folders you’ve starred or opened lately. You can open this one when the iPad is online."),
                phone: String(localized: "This iPhone keeps the folders you’ve starred or opened lately. You can open this one when the iPhone is online.")
            )
        )
        .navigationTitle(title)
        .toolbarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .principal) {
                VStack(spacing: 0) {
                    Text(verbatim: title)
                        .font(.heading(18))
                        .lineLimit(1)
                    if let subtitle {
                        Text(verbatim: subtitle)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }
                .accessibilityElement(children: .combine)
            }
            ToolbarItemGroup(placement: .topBarTrailing) {
                Menu("More", systemImage: "ellipsis") {
                    Picker("Sort By", selection: Binding(get: { model.order }, set: { order in
                        if model.order == order {
                            model.ascending.toggle()
                        } else {
                            model.order = order
                            model.ascending = order == .name || order == .kind
                        }
                    })) {
                        Text("Name").tag(DocsRules.Order.name)
                        Text("Modified").tag(DocsRules.Order.modified)
                        Text("Size").tag(DocsRules.Order.size)
                        Text("Kind").tag(DocsRules.Order.kind)
                    }
                    .pickerStyle(.menu)
                    Toggle("Ascending", systemImage: "arrow.up", isOn: $model.ascending)
                }
                .disabled(place == .recent)
                if place.folder != nil { PhoneDocsNewMenu() }
            }
        }
    }

    private var title: String {
        model.listing(of: place).map { DocsWords.title(of: place, listing: $0) } ?? ""
    }

    /// Where the folder is, and how much it holds.
    private var subtitle: String? {
        guard let listing = model.listing(of: place), model.place != place || model.listingLoaded else { return nil }
        let count = String(localized: "\(model.items(of: place).count) items")
        guard let within = listing.path.dropLast().last else { return count }
        return "\(DocsWords.name(of: within)) · \(count)"
    }
}

/// What a place says when it holds nothing to show.
private struct PhoneDocsEmpty: View {
    @Environment(DocsModel.self) private var model
    let place: DocsPlace

    /// Whether the place is the one shown, whose items are read.
    private var shown: Bool { model.place == place }

    var body: some View {
        Group {
            if shown ? !model.listingLoaded : model.listing(of: place) == nil {
                ProgressView()
            } else if !model.search.trimmed.isEmpty {
                ContentUnavailableView.search(text: model.search)
            } else if shown, model.filter != .all {
                ContentUnavailableView("Nothing Here Matches", systemImage: "line.3.horizontal.decrease.circle")
            } else {
                switch place {
                case .recent: ContentUnavailableView("Nothing Recent", systemImage: "clock", description: Text("Documents you open, make or change show here."))
                case .starred: ContentUnavailableView("Nothing Starred", systemImage: "star")
                case .shared: ContentUnavailableView("Nothing Shared with You", systemImage: "person.2")
                default: ContentUnavailableView("This Folder Is Empty", systemImage: "folder", description: Text(shown && model.canCreate ? "Choose New to make a document or upload files." : ""))
                }
            }
        }
        .foregroundStyle(Brand.text)
    }
}

/// A document, file or folder in a folder, with its swipes and its menu. It is dragged to a
/// folder to move there, and a folder takes what is dragged to it.
private struct PhoneDocsItemRow: View {
    @Environment(DocsModel.self) private var model
    @Environment(\.docsActions) private var actions
    let item: DocsItem
    /// It is the item shown beside the folder.
    let chosen: Bool
    @State private var more = false
    /// Something dragged is over it, and would move into it.
    @State private var targeted = false

    var body: some View {
        // The menu and the drag are on what is within the row, not on the row: on a list's row
        // itself the menu alone answers a touch that holds, and the row is never lifted.
        HStack(spacing: 0) {
            PhoneDocsItemLine(item: item)
                // The row's whole width and height take a tap, and what is dragged to a folder.
                .padding(EdgeInsets(top: 9, leading: 16, bottom: 9, trailing: 16))
                .contentShape(Rectangle())
                .onTapGesture { actions.open(item) }
                .accessibilityAddTraits(chosen ? [.isButton, .isSelected] : .isButton)
                .accessibilityAction { actions.open(item) }
                .contextMenu {
                    PhoneDocsItemMenu(item: item)
                } preview: {
                    PhoneDocsItemLine(item: item)
                        .padding(16)
                        .frame(width: 360)
                        .background(Brand.paper)
                        .environment(model)
                }
                .modifier(PhoneDocsDragged(item: item.id, parent: item.parent) {
                    PhoneDocsItemLine(item: item)
                        .environment(model)
                })
        }
        .modifier(PhoneDocsTaking(folder: item.isFolder ? item.id : nil, targeted: $targeted))
        .listRowBackground(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(Brand.tint.opacity(targeted ? 0.16 : chosen ? 0.13 : 0))
                .strokeBorder(Brand.tint, lineWidth: targeted ? 2 : 0)
                .padding(.horizontal, 8)
        )
        .listRowSeparatorTint(Brand.line)
        .listRowInsets(EdgeInsets())
        .swipeActions(edge: .leading) {
            Button(item.starred ? "Remove Star" : "Star", systemImage: item.starred ? "star.slash" : "star") { model.star(item) }
                .tint(Brand.gold)
        }
        .swipeActions(edge: .trailing) {
            Button("Move to Trash", systemImage: "trash", role: .destructive) { model.trash(item) }
            Button("More", systemImage: "ellipsis") { more = true }
                .tint(.gray)
        }
        .confirmationDialog(Text(verbatim: item.name), isPresented: $more, titleVisibility: .visible) {
            Button("Share…") { model.sheet = .share(item) }
            Button("Copy Link") { model.copyLink(to: item) }
            Button("Rename…") { model.sheet = .rename(item) }
            Button("Move…") { model.sheet = .move(item) }
        }
    }
}

/// An item's line: what it is at a glance, its name, and what is known of it.
struct PhoneDocsItemLine: View {
    @Environment(DocsModel.self) private var model
    let item: DocsItem

    private var me: String { model.account?.user ?? "" }

    var body: some View {
        HStack(spacing: 12) {
            PhoneDocsIcon(item: item, size: 40)
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 5) {
                    Text(verbatim: item.name)
                        .font(.system(size: 17))
                        .lineLimit(1)
                        .truncationMode(.middle)
                    if item.starred {
                        Image(systemName: "star.fill")
                            .font(.system(size: 11))
                            .foregroundStyle(Brand.gold)
                            .accessibilityLabel("Starred")
                    }
                }
                Text(verbatim: detail)
                    .font(.system(size: 14))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                if let out = item.checkOut {
                    Label(out.by == me ? String(localized: "Checked out by you") : String(localized: "Checked out by \(model.names.name(of: out.by))"), systemImage: "lock.fill")
                        .font(.system(size: 14, weight: .medium))
                        .foregroundStyle(out.by == me ? Brand.green : Brand.gold)
                }
            }
            Spacer(minLength: 6)
            if item.isFolder {
                Image(systemName: "chevron.right")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(.tertiary)
                    .accessibilityHidden(true)
            }
        }
        .foregroundStyle(Brand.text)
        .opacity(item.pending ? 0.65 : 1)
        .accessibilityElement(children: .combine)
    }

    /// A folder's count, a document's owner, a file's size and kind; and when each changed,
    /// and, away from its folder, where it is.
    private var detail: String {
        let when = MailWords.short(item.modified)
        var parts: [String]
        if item.isFolder {
            parts = [item.items.map { String(localized: "\($0) items") }, when].compactMap(\.self)
        } else if item.isDocument {
            parts = [model.names.name(of: item.owner), when]
        } else {
            parts = [when, DocsWords.size(item.size), DocsWords.kind(of: item)]
        }
        if model.isAway(item) {
            let place = model.whereIs(item)
            if !place.isEmpty { parts.append(place) }
        }
        return parts.joined(separator: " · ")
    }
}

/// What an item is, at a glance: a file's own picture where it has one, or its kind in its
/// colour.
struct PhoneDocsIcon: View {
    @Environment(DocsModel.self) private var model
    let item: DocsItem
    let size: CGFloat

    var body: some View {
        let tone = DocsTones.tone(of: item)
        Group {
            if item.isFile, item.thumbnail, let image = model.pictures.thumbnail(of: item.id, version: item.fileVersion) {
                Image(platformImage: image)
                    .resizable()
                    .scaledToFill()
                    .frame(width: size, height: size)
                    .clipShape(RoundedRectangle(cornerRadius: size * 0.24, style: .continuous))
            } else {
                Image(systemName: symbol)
                    .font(.system(size: size * 0.5))
                    .foregroundStyle(tone)
                    .frame(width: size, height: size)
                    .background(tone.opacity(0.12), in: RoundedRectangle(cornerRadius: size * 0.24, style: .continuous))
            }
        }
        .accessibilityHidden(true)
    }

    private var symbol: String {
        guard item.isFile else { return DocsTones.symbol(of: item) }
        switch DocsWords.kind(of: item) {
        case "PDF": return "doc.richtext.fill"
        case "CSV", "XLSX", String(localized: "Spreadsheet"): return "tablecells.fill"
        case String(localized: "Image"), "PNG": return "photo.fill"
        case String(localized: "Video"): return "film.fill"
        case String(localized: "Audio"): return "waveform"
        default:
            return DocsRules.textFormat(name: item.name, mediaType: item.mediaType) != nil ? "doc.plaintext.fill" : "doc.fill"
        }
    }
}

/// An item's actions, in its menu.
struct PhoneDocsItemMenu: View {
    @Environment(DocsModel.self) private var model
    @Environment(\.docsActions) private var actions
    let item: DocsItem

    var body: some View {
        if item.isFolder {
            Button("Open", systemImage: "folder") { actions.open(item) }
        } else if item.isDocument {
            Button("Open", systemImage: "doc.text") { actions.open(item) }
            Menu("Download", systemImage: "arrow.down.circle") {
                Button("PDF") { model.export(item, as: "pdf") }
                Button("Word") { model.export(item, as: "docx") }
                Button("Markdown") { model.export(item, as: "markdown") }
            }
        } else {
            if DocsRules.textFormat(name: item.name, mediaType: item.mediaType) != nil {
                Button("Open", systemImage: "doc.plaintext") { actions.show(.textFile(item.id)) }
            }
            Button("Quick Look", systemImage: "eye") { model.look(item) }
            Button("Open In…", systemImage: "arrow.up.forward.app") { model.openIn(item) }
            Button("Save to Files", systemImage: "folder") { model.download(item) }
        }
        if model.isAway(item) {
            Button("Show in Enclosing Folder", systemImage: "folder") { if let parent = item.parent { actions.reveal(item.id, parent) } }
        }
        Divider()
        Button(item.starred ? "Remove Star" : "Star", systemImage: item.starred ? "star.slash" : "star") { model.star(item) }
        Button("Share…", systemImage: "person.crop.circle.badge.plus") { model.sheet = .share(item) }
        Button("Copy Link", systemImage: "link") { model.copyLink(to: item) }
        Divider()
        Button("Rename…", systemImage: "pencil") { model.sheet = .rename(item) }
        Button("Move…", systemImage: "folder") { model.sheet = .move(item) }
        if item.isDocument {
            Button("Duplicate", systemImage: "plus.square.on.square") {
                Task {
                    if let copy = await model.duplicate(item) { actions.show(.document(copy)) }
                }
            }
        }
        Button("Move to Trash", systemImage: "trash", role: .destructive) { model.trash(item) }
    }
}

/// A file on its way up: how far it has got, or that it stopped, with a way to try again.
private struct PhoneDocsUploadRow: View {
    @Environment(DocsModel.self) private var model
    let upload: DocsUpload

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: upload.failed ? "exclamationmark.triangle.fill" : "arrow.up.doc")
                .font(.system(size: 20))
                .foregroundStyle(upload.failed ? Brand.red : Brand.tint)
                .frame(width: 40, height: 40)
                .background((upload.failed ? Brand.red : Brand.tint).opacity(0.12), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 5) {
                Text(verbatim: upload.name)
                    .font(.system(size: 17))
                    .lineLimit(1)
                    .truncationMode(.middle)
                if upload.failed {
                    Text("Couldn’t upload. Hold it down to try again.")
                        .font(.system(size: 14))
                        .foregroundStyle(Brand.red)
                } else {
                    ProgressView(value: upload.progress)
                        .tint(Brand.tint)
                        .frame(maxWidth: 200)
                        .accessibilityLabel("Uploading")
                }
            }
            Spacer(minLength: 6)
        }
        .foregroundStyle(Brand.text)
        .opacity(upload.failed ? 1 : 0.75)
        .accessibilityElement(children: .combine)
        .contextMenu {
            if upload.failed { Button("Try Uploading Again", systemImage: "arrow.clockwise") { model.retry(upload) } }
            Button("Stop Uploading", systemImage: "xmark", role: .destructive) { model.cancel(upload) }
        }
        .swipeActions(edge: .trailing) {
            Button("Stop Uploading", systemImage: "xmark", role: .destructive) { model.cancel(upload) }
            if upload.failed {
                Button("Try Again", systemImage: "arrow.clockwise") { model.retry(upload) }
                    .tint(Brand.tint)
            }
        }
    }
}

// MARK: Moving by dragging

/// A row that is dragged to a folder, in the list or in the sidebar, to move what it shows
/// there. What is carried under the finger is a card of `lifted`, not the row as it lies.
struct PhoneDocsDragged<Lifted: View>: ViewModifier {
    let item: String
    /// The folder it is in.
    let parent: String?
    @ViewBuilder let lifted: Lifted

    func body(content: Content) -> some View {
        // Only what it would carry: SwiftUI asks this of every row a drag passes over, not of
        // the one dragged alone, so nothing is kept here of what is being dragged.
        content.draggable(DocsDrag(item: item, parent: parent)) {
            lifted
                .padding(.horizontal, 14)
                .padding(.vertical, 10)
                .frame(width: 300, alignment: .leading)
                .background(Brand.paper, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        }
    }
}

/// A folder's row that what is dragged moves into. While it is over the row and the folder
/// would take it, `targeted` says so, and the row shows that is where it will go. A folder it
/// cannot go into, as itself or the one it is in, does not take it.
struct PhoneDocsTaking: ViewModifier {
    @Environment(DocsModel.self) private var model
    /// Nothing, for a row that is no folder.
    let folder: String?
    @Binding var targeted: Bool
    /// A drag is over the row, whatever it carries.
    @State private var over = false

    func body(content: Content) -> some View {
        if let folder {
            content
                .background(RowTakesDrops(type: .docsItem, seen: { carried, drag in
                    model.sees(carried, of: drag)
                }, ended: {
                    model.dragEnded()
                }, takes: {
                    model.takesDragged(into: folder)
                }, over: {
                    over = $0
                }, dropped: { dragged in
                    for provider in dragged {
                        _ = provider.loadTransferable(type: DocsDrag.self) { [model] result in
                            guard case .success(let drag) = result else { return }
                            Task { @MainActor in model.drop([drag], into: folder) }
                        }
                    }
                }))
                // What is dragged is known a moment after it comes over the row.
                .onChange(of: over && model.takesDragged(into: folder)) { _, taking in
                    targeted = taking
                }
        } else {
            content
        }
    }
}

extension DocsModel {
    /// A drag is over a folder's row: what it carries is read from it, once for the drag, and
    /// until it is read any folder may take it.
    func sees(_ carried: [NSItemProvider], of drag: ObjectIdentifier) {
        guard seenDrag != drag else { return }
        seenDrag = drag
        dragBegan(nil)
        guard let provider = carried.first else { return }
        _ = provider.loadTransferable(type: DocsDrag.self) { [weak self] result in
            guard case .success(let carried) = result else { return }
            Task { @MainActor in
                guard let self, self.seenDrag == drag else { return }
                self.dragBegan(carried)
            }
        }
    }

    /// The drag is over, dropped or not.
    func dragEnded() {
        seenDrag = nil
        dragBegan(nil)
    }
}
#endif
