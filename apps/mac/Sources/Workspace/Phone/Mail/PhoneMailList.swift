#if os(iOS)
import SwiftUI

/// The list that is chosen: its conversations, newest first, or the user's drafts.
struct PhoneMailList: View {
    @Environment(MailModel.self) private var model
    @Environment(\.mailWriter) private var writer
    @Environment(\.emptyTrash) private var emptyTrash
    /// A conversation was chosen: on the iPhone, it is pushed.
    let open: () -> Void

    var body: some View {
        let rows = model.rows
        let drafts = model.place == .drafts
        List {
            header
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
                .listRowInsets(EdgeInsets(top: 6, leading: 16, bottom: 6, trailing: 16))
            if drafts {
                ForEach(model.draftsShown) { draft in
                    PhoneDraftRow(draft: draft)
                        .contentShape(Rectangle())
                        .onTapGesture { writer.edit(draft.id) }
                        .accessibilityAddTraits(.isButton)
                        .accessibilityAction { writer.edit(draft.id) }
                        .swipeActions(edge: .trailing) {
                            Button("Delete Draft", systemImage: "trash", role: .destructive) { model.delete(draft: draft.id) }
                        }
                        .contextMenu {
                            Button("Edit", systemImage: "square.and.pencil") { writer.edit(draft.id) }
                            Divider()
                            Button("Delete Draft", systemImage: "trash", role: .destructive) { model.delete(draft: draft.id) }
                        }
                        .listRowBackground(Color.clear)
                        .listRowSeparatorTint(Brand.line)
                        .listRowInsets(EdgeInsets(top: 10, leading: 28, bottom: 10, trailing: 16))
                }
            } else {
                ForEach(rows) { row in
                    PhoneMailItem(row: row, selected: model.selection.contains(row.id), open: open)
                }
                if !model.list.atStart, model.navigation.container != nil, model.listLoaded {
                    Button(model.loadingOlder ? "Loading…" : "Show Older Mail") { model.loadOlder() }
                        .disabled(model.loadingOlder)
                        .frame(maxWidth: .infinity)
                        .listRowBackground(Color.clear)
                        .listRowSeparator(.hidden)
                }
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(Brand.paper)
        // The last list, kept for a moment while the chosen one is read, is still.
        .allowsHitTesting(model.listLoaded)
        .overlay {
            if drafts ? model.draftsShown.isEmpty : rows.isEmpty { empty }
        }
        .navigationTitle(title)
        .toolbarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .principal) {
                VStack(spacing: 0) {
                    Text(verbatim: title).font(.heading(18)).lineLimit(1)
                    if let subtitle {
                        Text(verbatim: subtitle).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                }
                .accessibilityElement(children: .combine)
                .accessibilityAddTraits(.isHeader)
            }
            ToolbarItemGroup(placement: .topBarTrailing) {
                if model.folder == .trash {
                    Button("Empty Trash", systemImage: "trash.slash") { emptyTrash() }
                        .disabled(model.list.rows.isEmpty || !model.listLoaded)
                }
                Button("New Message", systemImage: "square.and.pencil") { writer.new() }
                    .disabled(model.navigation.own == nil)
            }
        }
    }

    private var title: String {
        if model.place == .drafts { return String(localized: "Drafts") }
        if model.place == .quarantine { return String(localized: "Quarantine") }
        guard let folder = model.folder else { return String(localized: "Mail") }
        if let mailbox = model.mailbox, !mailbox.own { return model.names.name(of: mailbox.audience) }
        return MailWords.title(of: folder, in: model.navigation)
    }

    private var subtitle: String? {
        guard model.folder == .inbox, let unread = model.mailbox?.unread, unread > 0 else { return nil }
        return String(localized: "\(unread) unread")
    }

    // MARK: Above the list

    /// A shared mailbox's other lists, and its tickets by their state, as on the Mac; anywhere
    /// else, All, Unread and Needs reply.
    @ViewBuilder private var header: some View {
        @Bindable var model = model
        if model.place == .quarantine {
            Text("Held by the mail gateway. Release what is real; delete what is not.")
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
        } else if model.place == .drafts {
            EmptyView()
        } else {
            VStack(alignment: .leading, spacing: 10) {
                if model.mailbox?.own == false || model.showsTickets {
                    HStack(spacing: 10) {
                        sharedLists
                        if model.showsTickets {
                            Picker("Tickets", selection: $model.ticketView) {
                                ForEach(TicketView.allCases) { view in
                                    let count = model.count(in: view)
                                    Text(verbatim: count > 0 && view != .solved ? "\(MailWords.ticketView(view)) \(count)" : MailWords.ticketView(view)).tag(view)
                                }
                            }
                        }
                        Spacer(minLength: 0)
                    }
                    .pickerStyle(.menu)
                    .labelsHidden()
                    .buttonStyle(.bordered)
                }
                if !model.showsTickets {
                    Picker("Show", selection: $model.filter) {
                        Text("All").tag(MailModel.Filter.all)
                        Text("Unread").tag(MailModel.Filter.unread)
                        Text(model.folder == .sent ? "Waiting on others" : "Needs reply").tag(MailModel.Filter.needsReply)
                    }
                    .pickerStyle(.segmented)
                }
            }
        }
    }

    @ViewBuilder private var sharedLists: some View {
        if let mailbox = model.mailbox, !mailbox.own, let folder = model.folder {
            Picker("List", selection: Binding(get: { folder }, set: { model.choose(.list(mailbox: mailbox.id, folder: $0)) })) {
                ForEach([MailFolder.inbox, .starred, .sent, .archive], id: \.self) { folder in
                    Text(verbatim: MailWords.title(of: folder, in: model.navigation)).tag(folder)
                }
            }
        }
    }

    @ViewBuilder private var empty: some View {
        if !model.listLoaded {
            // The wait is shown only once it is long enough to notice.
            if model.listSlow { ProgressView() }
        } else if !model.search.trimmed.isEmpty {
            ContentUnavailableView.search(text: model.search)
        } else if model.place == .drafts {
            ContentUnavailableView("No Drafts", systemImage: "doc", description: Text("Mail you begin and don’t send is kept here."))
        } else if model.filter != .all, !model.showsTickets {
            ContentUnavailableView("You’re All Caught Up", systemImage: "checkmark.circle", description: Text("Nothing here matches."))
        } else {
            ContentUnavailableView("Nothing Here", systemImage: "tray")
        }
    }
}

/// A conversation in the list, with its swipes and its menu, as Apple's Mail.
private struct PhoneMailItem: View {
    @Environment(MailModel.self) private var model
    @Environment(\.mailDelete) private var delete
    let row: MailRow
    let selected: Bool
    let open: () -> Void

    private var held: Bool { model.place == .quarantine }
    private var toInbox: Bool { model.folder == .archive || model.folder == .trash }

    var body: some View {
        MailRowContent(row: row, sent: model.listIsSent)
            .contentShape(Rectangle())
            .onTapGesture(perform: choose)
            .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
            .accessibilityAction { choose() }
            .swipeActions(edge: .leading) {
                if !held {
                    Button(row.unread ? "Read" : "Unread", systemImage: row.unread ? "envelope.open" : "envelope.badge") {
                        model.mark([row], read: row.unread)
                    }
                    .tint(Brand.plum)
                }
            }
            .swipeActions(edge: .trailing) {
                if held {
                    Button("Delete…", systemImage: "trash") { delete([row]) }
                        .tint(Brand.red)
                    Button("Release", systemImage: "tray.and.arrow.down") { model.settle(held: [row], release: true) }
                        .tint(Brand.green)
                } else if model.mailbox != nil {
                    Button(model.folder == .trash ? "Delete Forever" : "Delete", systemImage: "trash") { delete([row]) }
                        .tint(Brand.red)
                    if toInbox {
                        Button("Move to Inbox", systemImage: "tray.and.arrow.down") { model.file([row], in: "inbox") }
                            .tint(Brand.plum)
                    } else {
                        Button("Archive", systemImage: "archivebox") { model.archive([row]) }
                            .tint(Brand.green)
                    }
                }
            }
            .contextMenu {
                if held {
                    Button("Release to Inbox", systemImage: "tray.and.arrow.down") { model.settle(held: [row], release: true) }
                    Button("Delete…", systemImage: "trash", role: .destructive) { delete([row]) }
                } else {
                    PhoneMailActions(rows: [row], thread: nil)
                    Divider()
                    if model.mailbox != nil {
                        if toInbox {
                            Button("Move to Inbox", systemImage: "tray.and.arrow.down") { model.file([row], in: "inbox") }
                        } else {
                            Button("Archive", systemImage: "archivebox") { model.archive([row]) }
                        }
                        Button(model.folder == .trash ? "Delete Forever" : "Delete", systemImage: "trash", role: .destructive) { delete([row]) }
                    }
                }
            } preview: {
                MailRowContent(row: row, sent: model.listIsSent)
                    .padding(16)
                    .frame(width: 360)
                    .background(Brand.paper)
                    .environment(model)
            }
            .listRowBackground(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .fill(Brand.tint.opacity(selected ? 0.13 : 0))
                    .padding(.horizontal, 8)
            )
            .listRowSeparatorTint(Brand.line)
            .listRowInsets(EdgeInsets(top: 10, leading: 12, bottom: 10, trailing: 16))
    }

    private func choose() {
        model.click(row.id, command: false, shift: false)
        open()
    }
}

/// What can be done to conversations, beyond archiving and deleting them: in the list's menu
/// and the conversation's, as on the Mac.
struct PhoneMailActions: View {
    @Environment(MailModel.self) private var model
    @Environment(\.discussMail) private var discussMail
    let rows: [MailRow]
    /// The conversation open, when the menu is its own.
    let thread: MailThread?

    var body: some View {
        let unread = thread == nil ? rows.contains(where: \.unread) : false
        Button(unread ? "Mark as Read" : "Mark as Unread", systemImage: unread ? "envelope.open" : "envelope.badge") {
            if let thread { thread.markUnread() } else { model.mark(rows, read: unread) }
        }
        let starred = thread?.starred ?? rows.allSatisfy(\.starred)
        Button(starred ? "Remove Star" : "Star", systemImage: starred ? "star.slash" : "star") {
            if let thread { thread.star(!starred) } else { model.star(rows, on: !starred) }
        }
        if model.mailbox?.own == true {
            Divider()
            Menu("Move to", systemImage: "folder") {
                if model.folder != .inbox {
                    Button("Inbox", systemImage: "tray") { file(in: "inbox") }
                }
                if model.folder != .archive {
                    Button("Archive", systemImage: "archivebox") { file(in: "archive") }
                }
                if !model.navigation.folders.isEmpty { Divider() }
                ForEach(model.navigation.folders) { folder in
                    Button(folder.name, systemImage: "folder") { file(in: folder.id) }
                        .disabled(model.folder == .folder(folder.id))
                }
            }
            if !model.navigation.labels.isEmpty {
                Menu("Labels", systemImage: "tag") {
                    ForEach(model.navigation.labels) { label in
                        // A label every chosen conversation has is taken off; any other is put on.
                        let on = thread.map { $0.labels.contains(label.id) } ?? rows.allSatisfy { $0.labels.contains(label.id) }
                        Toggle(label.name, isOn: Binding(get: { on }, set: { value in
                            if let thread { thread.label(label.id, on: value) } else { model.label(rows, with: label.id, on: value) }
                        }))
                    }
                }
            }
        }
        if rows.count == 1 || thread != nil {
            Divider()
            Button("Discuss in Chat", systemImage: "bubble.left.and.bubble.right") {
                Task { await model.discuss(thread == nil ? rows.first : nil, in: thread) { discussMail($0, $1) } }
            }
            .disabled(thread != nil && model.nobodyToDiscuss(in: thread))
        }
    }

    private func file(in folder: String) {
        if let thread { thread.file(in: folder) } else { model.file(rows, in: folder) }
    }
}

/// A draft in Drafts: who it is to, its subject, and a little of it.
private struct PhoneDraftRow: View {
    @Environment(MailModel.self) private var model
    let draft: MailDraft

    var body: some View {
        let to = (draft.mail.to + draft.mail.cc).map { model.names.name(of: $0) }.joined(separator: ", ")
        VStack(alignment: .leading, spacing: 3) {
            HStack(alignment: .firstTextBaseline) {
                Text(verbatim: to.isEmpty ? String(localized: "No recipients") : to)
                    .font(.system(size: 17, weight: .semibold))
                    .lineLimit(1)
                Spacer(minLength: 6)
                if let sendAt = draft.sendAt {
                    Label(MailWords.short(sendAt), systemImage: "clock")
                        .font(.system(size: 14))
                        .foregroundStyle(Brand.tint)
                } else {
                    Text(verbatim: MailWords.short(draft.savedAt))
                        .font(.system(size: 14))
                        .foregroundStyle(.secondary)
                }
            }
            Text(verbatim: draft.mail.subject.isEmpty ? String(localized: "No subject") : draft.mail.subject)
                .font(.system(size: 15))
                .lineLimit(1)
            if !draft.words.isEmpty {
                Text(verbatim: draft.words)
                    .font(.system(size: 15))
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            }
        }
        .foregroundStyle(Brand.text)
        .accessibilityElement(children: .combine)
    }
}
#endif
