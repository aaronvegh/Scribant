#if os(macOS)
import SwiftUI

/// The list that is chosen: its conversations, newest first.
struct MailListPane: View {
    @Environment(MailModel.self) private var model
    let delete: ([MailRow]) -> Void
    let emptyTrash: () -> Void
    @FocusState private var focused: Bool
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        let rows = model.rows
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(spacing: 2) {
                    ForEach(rows) { row in
                        MailRowView(row: row, sent: model.listIsSent, selected: model.selection.contains(row.id))
                            .onTapGesture {
                                focused = true
                                let modifiers = NSEvent.modifierFlags
                                model.click(row.id, command: modifiers.contains(.command), shift: modifiers.contains(.shift))
                            }
                            .simultaneousGesture(TapGesture(count: 2).onEnded { open([row]) })
                            .modifier(DragsMail(drag: model.dragged(from: row), enabled: model.place != .quarantine))
                            .contextMenu { menu(for: row) }
                            // VoiceOver and the keyboard's way to choose a row.
                            .accessibilityAction {
                                focused = true
                                model.click(row.id, command: false, shift: false)
                            }
                            .id(row.id)
                    }
                    if !model.list.atStart, model.navigation.container != nil, model.listLoaded {
                        Button(model.loadingOlder ? "Loading…" : "Show Older Mail") { model.loadOlder() }
                            .buttonStyle(.link)
                            .disabled(model.loadingOlder)
                            .padding(.vertical, 8)
                    }
                }
                .padding(8)
                // The last list, kept for a moment while the chosen one is read, is still.
                .allowsHitTesting(model.listLoaded)
            }
            .onChange(of: model.leading) { _, id in
                if let id { proxy.scrollTo(id) }
            }
        }
        .background(Brand.paperShade.ignoresSafeArea())
        .overlay {
            if rows.isEmpty { empty }
        }
        .safeAreaInset(edge: .top, spacing: 0) { header }
        .focusable(interactions: .edit)
        .focused($focused)
        .focusEffectDisabled()
        .onKeyPress(keys: [.upArrow, .downArrow]) { press in
            model.move(by: press.key == .downArrow ? 1 : -1, extending: press.modifiers.contains(.shift))
            return .handled
        }
        .onKeyPress(.return) {
            guard model.place != .quarantine, !model.chosen.isEmpty else { return .ignored }
            open(model.chosen)
            return .handled
        }
        .onDeleteCommand { delete(model.chosen) }
        .onCommand(#selector(NSText.selectAll(_:))) { model.selectAll() }
        .accessibilityLabel("Conversations")
    }

    /// Opens each conversation in a window of its own.
    private func open(_ rows: [MailRow]) {
        // Held mail is read where it is held.
        guard model.place != .quarantine, let account = model.account?.id else { return }
        for row in rows {
            openWindow(id: "mail-message", value: MailMessageRef(account: account, conversation: row.id, mailbox: model.mailbox?.id))
        }
    }

    /// The menu on a row: about every chosen row when it is one of them, or about it alone.
    @ViewBuilder private func menu(for row: MailRow) -> some View {
        let chosen = model.selection.contains(row.id) ? model.chosen : [row]
        if model.place == .quarantine {
            Button("Release to Inbox", systemImage: "tray.and.arrow.down") { model.settle(held: chosen, release: true) }
            Button("Delete…", systemImage: "trash", role: .destructive) { delete(chosen) }
        } else {
            conversationMenu(chosen)
        }
    }

    @ViewBuilder private func conversationMenu(_ chosen: [MailRow]) -> some View {
        Button(chosen.count == 1 ? "Open in New Window" : "Open in New Windows", systemImage: "macwindow") { open(chosen) }
        Divider()
        MailActions(rows: chosen)
        Divider()
        if model.folder != .archive, model.folder != .trash, model.mailbox != nil {
            Button("Archive", systemImage: "archivebox") { model.archive(chosen) }
        }
        Button(model.folder == .trash ? "Delete Forever" : "Delete", systemImage: "trash", role: .destructive) { delete(chosen) }
    }

    private var header: some View {
        @Bindable var model = model
        return VStack(spacing: 8) {
            if !model.showsTickets { sharedLists }
            HStack(spacing: 8) {
                // A support mailbox's lists sit beside its tickets' states.
                if model.showsTickets { sharedLists }
                if model.place == .quarantine {
                    Text("Held by the mail gateway. Release what is real; delete what is not.")
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                } else if model.showsTickets {
                    // A support mailbox's Inbox, by its tickets' states.
                    Picker("Tickets", selection: $model.ticketView) {
                        ForEach(TicketView.allCases) { view in
                            let count = model.count(in: view)
                            Text(verbatim: count > 0 && view != .solved ? "\(MailWords.ticketView(view)) \(count)" : MailWords.ticketView(view)).tag(view)
                        }
                    }
                    .labelsHidden()
                    .fixedSize()
                    Spacer(minLength: 0)
                } else {
                    // The column's width is the person's; the segments fill it, and fit the
                    // narrowest.
                    FittingSegments(label: String(localized: "Show"), selection: $model.filter, segments: [
                        (.all, String(localized: "All")),
                        (.unread, String(localized: "Unread")),
                        (.needsReply, model.folder == .sent ? String(localized: "Waiting on others") : String(localized: "Needs reply")),
                    ])
                    .frame(minWidth: 0, maxWidth: .infinity)
                }
                if model.folder == .trash {
                    Button("Empty", action: emptyTrash)
                        .disabled(model.list.rows.isEmpty)
                        .help("Empty Trash")
                }
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity)
        .background(Brand.paperShade)
        .overlay(alignment: .bottom) { Brand.line.frame(height: 1) }
    }

    /// A shared mailbox's other lists.
    @ViewBuilder private var sharedLists: some View {
        if let mailbox = model.mailbox, !mailbox.own, let folder = model.folder {
            Picker("List", selection: Binding(get: { folder }, set: { model.choose(.list(mailbox: mailbox.id, folder: $0)) })) {
                ForEach([MailFolder.inbox, .starred, .sent, .archive], id: \.self) { folder in
                    Text(verbatim: MailWords.title(of: folder, in: model.navigation)).tag(folder)
                }
            }
            .labelsHidden()
            .fixedSize()
        }
    }

    @ViewBuilder private var empty: some View {
        if !model.listLoaded {
            // The wait is shown only once it is long enough to notice.
            if model.listSlow { ProgressView() }
        } else if !model.search.trimmed.isEmpty {
            ContentUnavailableView.search(text: model.search)
        } else if model.filter != .all {
            ContentUnavailableView("You’re All Caught Up", systemImage: "checkmark.circle", description: Text("Nothing here matches."))
        } else {
            ContentUnavailableView("Nothing Here", systemImage: "tray")
        }
    }
}

/// A row drags to the sidebar's folders and labels, unless it is mail that is held.
private struct DragsMail: ViewModifier {
    let drag: MailDrag
    let enabled: Bool

    func body(content: Content) -> some View {
        if enabled {
            // Dropped on a list in the sidebar, mail moves there.
            content
                .draggable(drag)
                .dragConfiguration(DragConfiguration(operationsWithinApp: .init(allowMove: true)))
        } else {
            content
        }
    }
}

/// One conversation in the list.
private struct MailRowView: View {
    let row: MailRow
    let sent: Bool
    let selected: Bool
    @State private var hovered = false

    var body: some View {
        MailRowContent(row: row, sent: sent)
            .padding(.horizontal, 8)
            .padding(.vertical, 9)
            .rowHighlight(selected: selected, hovered: hovered)
            .contentShape(Rectangle())
            .onHover { hovered = $0 }
            .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
    }
}

#endif
