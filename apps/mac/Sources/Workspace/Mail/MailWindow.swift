#if os(macOS)
import SwiftUI

/// Mail's window: the mailboxes, the list that is chosen, and the conversation that is open.
struct MailWindow: View {
    @Environment(MailModel.self) private var model
    @State private var confirmingDelete: [MailRow]?
    @State private var confirmingEmpty = false
    @SceneStorage("mail.conversation") private var remembered: String?
    @Environment(\.openWindow) private var openWindow

    private var writer: MailWriter { MailWriter(model: model, openWindow: openWindow) }

    var body: some View {
        @Bindable var model = model
        NavigationSplitView {
            MailSidebar()
                .navigationSplitViewColumnWidth(min: 200, ideal: 236, max: 300)
        } content: {
            Group {
                if model.place == .drafts {
                    MailDraftsPane(edit: writer.edit)
                } else {
                    MailListPane(delete: delete, emptyTrash: { confirmingEmpty = true })
                }
            }
            .navigationSplitViewColumnWidth(min: 290, ideal: 350, max: 440)
        } detail: {
            detail
        }
        .tint(Brand.tint)
        .navigationTitle(title)
        .toolbar { toolbar }
        .focusedSceneValue(\.mailThread, model.thread)
        .quickLookPreview($model.looking)
        .onChange(of: model.selection) {
            model.selectionChanged()
            if model.listLoaded { remembered = model.selection.count == 1 ? model.selection.first : nil }
        }
        // The conversation that was open when the window was last used is opened again.
        .onChange(of: model.listLoaded) {
            if model.listLoaded { model.restore(remembered) }
        }
        .alert("Mail Could Not Do That", isPresented: Binding(get: { (model.failure ?? model.thread?.failure) != nil && model.loaded }, set: { shown in
            if !shown {
                model.failure = nil
                model.thread?.failure = nil
            }
        })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(verbatim: model.failure ?? model.thread?.failure ?? "")
        }
        .confirmationDialog(deleteQuestion, isPresented: Binding(get: { confirmingDelete != nil }, set: { if !$0 { confirmingDelete = nil } })) {
            Button(model.place == .quarantine ? "Delete" : "Delete Forever", role: .destructive) {
                guard let rows = confirmingDelete else { return }
                if model.place == .quarantine {
                    model.settle(held: rows, release: false)
                } else {
                    model.delete(rows)
                }
            }
        } message: {
            Text(model.place == .quarantine ? "Held mail is deleted for all its recipients in your team. This can’t be undone." : "This can’t be undone.")
        }
        .confirmationDialog("Delete everything in the Trash for good?", isPresented: $confirmingEmpty) {
            Button("Empty Trash", role: .destructive) { model.emptyTrash() }
        } message: {
            Text("This can’t be undone.")
        }
    }

    private var title: String {
        if model.place == .drafts { return String(localized: "Drafts") }
        if model.place == .quarantine { return String(localized: "Quarantine") }
        guard let folder = model.folder else { return String(localized: "Mail") }
        let list = MailWords.title(of: folder, in: model.navigation)
        if let mailbox = model.mailbox, !mailbox.own {
            return "\(model.names.name(of: mailbox.audience)) · \(list)"
        }
        return list
    }

    private var deleteQuestion: String {
        let count = confirmingDelete?.count ?? 0
        if model.place == .quarantine {
            return count == 1 ? String(localized: "Delete this mail for everyone it was sent to?") : String(localized: "Delete these \(count) for everyone they were sent to?")
        }
        return count == 1 ? String(localized: "Delete this conversation for good?") : String(localized: "Delete \(count) conversations for good?")
    }

    /// Deletes conversations: at once to the Trash, or from it for good once the person agrees.
    private func delete(_ rows: [MailRow]) {
        guard !rows.isEmpty else { return }
        if model.folder == .trash || model.place == .quarantine {
            confirmingDelete = rows
        } else {
            model.delete(rows)
        }
    }

    @ViewBuilder private var detail: some View {
        if let failure = model.failure, !model.loaded {
            ContentUnavailableView("Mail Could Not Be Shown", systemImage: "exclamationmark.triangle", description: Text(verbatim: failure))
        } else if model.place == .drafts {
            if let draft = model.drafts.first(where: { $0.id == model.draft }) {
                MailDraftReader(draft: draft) { writer.edit(draft.id) }
                    .id(draft.id)
            } else {
                ContentUnavailableView("No Draft Selected", systemImage: "doc")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(Brand.paper.ignoresSafeArea())
            }
        } else if model.selection.count > 1 {
            ContentUnavailableView("\(model.selection.count) Conversations Selected", systemImage: "envelope.open")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Brand.paper.ignoresSafeArea())
        } else if let thread = model.thread {
            MailReader(thread: thread)
                .id(thread.id)
        } else {
            ContentUnavailableView("No Conversation Selected", systemImage: "envelope")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Brand.paper.ignoresSafeArea())
        }
    }

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        let rows = model.chosen
        let inTrash = model.folder == .trash
        if model.place == .drafts {
            ToolbarItemGroup {
                Button("Edit", systemImage: "pencil") {
                    if let draft = model.draft { writer.edit(draft) }
                }
                .disabled(model.draft == nil)
                Button("Delete Draft", systemImage: "trash") {
                    if let draft = model.draft { model.delete(draft: draft) }
                }
                .disabled(model.draft == nil)
            }
        } else if model.place == .quarantine {
            ToolbarItemGroup {
                Button("Release to Inbox", systemImage: "tray.and.arrow.down") { model.settle(held: rows, release: true) }
                    .disabled(rows.isEmpty)
                Button("Delete…", systemImage: "trash") { delete(rows) }
                    .disabled(rows.isEmpty)
            }
        } else {
            conversationTools(rows, inTrash: inTrash)
        }
        ToolbarSpacer(.fixed)
        ToolbarItem {
            Button("New Message", systemImage: "square.and.pencil") { writer.new() }
                .disabled(!model.loaded)
                .help("New Message (⌘N)")
        }
    }

    @ToolbarContentBuilder private func conversationTools(_ rows: [MailRow], inTrash: Bool) -> some ToolbarContent {
        // One button, whose words follow the list: an item swapped for another makes AppKit lay
        // the whole toolbar out again, a tenth of a second on each switch (spec 9.4).
        let toInbox = model.folder == .archive || inTrash
        ToolbarItemGroup {
            Button(toInbox ? "Move to Inbox" : "Archive", systemImage: toInbox ? "tray.and.arrow.down" : "archivebox") {
                if toInbox { model.file(rows, in: "inbox") } else { model.archive(rows) }
            }
            .keyboardShortcut(toInbox ? nil : KeyboardShortcut("a", modifiers: [.control, .command]))
            .disabled(rows.isEmpty || (!toInbox && model.mailbox == nil))
            Button(inTrash ? "Delete Forever" : "Delete", systemImage: "trash") { delete(rows) }
                .disabled(rows.isEmpty || model.mailbox == nil)
            MailReplyMenu(thread: model.thread)
            MailActionsMenu(rows: rows, delete: delete)
                .disabled(rows.isEmpty)
        }
    }
}

/// What can be done to conversations, beyond archiving and deleting them: in the toolbar's
/// menu, and in the list's.
struct MailActions: View {
    @Environment(MailModel.self) private var model
    let rows: [MailRow]

    var body: some View {
        let unread = rows.contains(where: \.unread)
        Button(unread ? "Mark as Read" : "Mark as Unread", systemImage: unread ? "envelope.open" : "envelope.badge") {
            model.mark(rows, read: unread)
        }
        .keyboardShortcut("u", modifiers: [.shift, .command])
        let starred = rows.allSatisfy(\.starred)
        Button(starred ? "Remove Star" : "Star", systemImage: starred ? "star.slash" : "star") {
            model.star(rows, on: !starred)
        }
        .keyboardShortcut("l", modifiers: [.shift, .command])
        if model.mailbox?.own == true {
            Divider()
            Menu("Move to", systemImage: "folder") {
                if model.folder != .inbox {
                    Button("Inbox") { model.file(rows, in: "inbox") }
                }
                if model.folder != .archive {
                    Button("Archive") { model.archive(rows) }
                }
                if !model.navigation.folders.isEmpty { Divider() }
                ForEach(model.navigation.folders) { folder in
                    Button(folder.name) { model.file(rows, in: folder.id) }
                        .disabled(model.folder == .folder(folder.id))
                }
            }
            if !model.navigation.labels.isEmpty {
                Menu("Labels", systemImage: "tag") {
                    ForEach(model.navigation.labels) { label in
                        // A label every chosen conversation has is taken off; any other is put on.
                        let on = rows.allSatisfy { $0.labels.contains(label.id) }
                        Toggle(label.name, isOn: Binding(get: { on }, set: { model.label(rows, with: label.id, on: $0) }))
                    }
                }
            }
        }
        if rows.count == 1 {
            Divider()
            MailDiscussButton(thread: nil, row: rows[0])
        }
    }
}

private struct MailActionsMenu: View {
    let rows: [MailRow]
    let delete: ([MailRow]) -> Void

    var body: some View {
        Menu("More", systemImage: "ellipsis.circle") {
            MailActions(rows: rows)
        }
        .accessibilityLabel("More")
    }
}
#endif
