import CoreTransferable
import SwiftUI
import UniformTypeIdentifiers

#if os(macOS)
/// A conversation to show in a window of its own, and the mailbox it is read in.
struct MailMessageRef: Hashable, Codable {
    /// The org's account; empty in a window kept from before this Mac could hold more than one
    /// org, which opens in the org in front.
    let account: String
    let conversation: String
    let mailbox: String?
}

extension MailMessageRef {
    private enum Keys: String, CodingKey {
        case account, conversation, mailbox
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: Keys.self)
        account = try container.decodeIfPresent(String.self, forKey: .account) ?? ""
        conversation = try container.decode(String.self, forKey: .conversation)
        mailbox = try container.decodeIfPresent(String.self, forKey: .mailbox)
    }
}

#endif
/// Conversations being dragged from a list, to a folder or a label in the sidebar.
nonisolated struct MailDrag: Codable, Transferable {
    let conversations: [String]

    static var transferRepresentation: some TransferRepresentation {
        CodableRepresentation(contentType: .mailConversations)
    }
}

extension UTType {
    /// Declared in the app's Info.plist (apps/mac/build.sh).
    nonisolated static let mailConversations = UTType(exportedAs: "dev.scribant.mail-conversations")
}
#if os(macOS)

/// A conversation in a window of its own: the reader, and what can be done to it. Filing it,
/// deleting it or marking it unread closes the window, as it does in Mail.
struct MailMessageWindow: View {
    @Environment(MailModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let ref: MailMessageRef
    @State private var thread: MailThread?
    @State private var confirmingDelete = false

    var body: some View {
        Group {
            if let thread {
                MailReader(thread: thread)
            } else {
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(Brand.paper.ignoresSafeArea())
            }
        }
        .tint(Brand.tint)
        .frame(minWidth: 520, minHeight: 420)
        .navigationTitle(title)
        .toolbar { toolbar }
        .focusedSceneValue(\.mailThread, thread)
        // The conversation is read once Mail knows the user's mailboxes.
        .task(id: model.loaded) {
            guard model.loaded, thread == nil, let made = model.thread(for: ref.conversation, in: ref.mailbox) else { return }
            thread = made
            made.start()
        }
        .onDisappear {
            thread?.stop()
            thread = nil
        }
        .alert("Mail Could Not Do That", isPresented: Binding(get: { thread?.failure != nil }, set: { if !$0 { thread?.failure = nil } })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(verbatim: thread?.failure ?? "")
        }
        .confirmationDialog("Delete this conversation for good?", isPresented: $confirmingDelete) {
            Button("Delete Forever", role: .destructive) { file("deleted") }
        } message: {
            Text("This can’t be undone.")
        }
    }

    private var title: String {
        let subject = thread?.conversation?.items.first?.subject ?? ""
        return subject.isEmpty ? String(localized: "Conversation") : subject
    }

    private func file(_ folder: String) {
        thread?.file(in: folder)
        dismiss()
    }

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        let filed = thread?.filed
        let inTrash = filed == "trash"
        let able = thread?.mailbox != nil && thread?.conversation != nil
        ToolbarItemGroup {
            if filed != nil {
                Button("Move to Inbox", systemImage: "tray.and.arrow.down") { file("inbox") }
                    .disabled(!able)
            } else {
                Button("Archive", systemImage: "archivebox") { file("archive") }
                    .keyboardShortcut("a", modifiers: [.control, .command])
                    .disabled(!able)
            }
            Button(inTrash ? "Delete Forever" : "Delete", systemImage: "trash") {
                if inTrash { confirmingDelete = true } else { file("trash") }
            }
            .disabled(!able)
            MailReplyMenu(thread: thread)
            Menu("More", systemImage: "ellipsis.circle") {
                if let thread {
                    Button("Mark as Unread", systemImage: "envelope.badge") {
                        thread.markUnread()
                        dismiss()
                    }
                    .keyboardShortcut("u", modifiers: [.shift, .command])
                    Button(thread.starred ? "Remove Star" : "Star", systemImage: thread.starred ? "star.slash" : "star") {
                        thread.star(!thread.starred)
                    }
                    .keyboardShortcut("l", modifiers: [.shift, .command])
                    MailDiscussButton(thread: thread)
                    if thread.mailbox?.own == true {
                        Divider()
                        Menu("Move to", systemImage: "folder") {
                            if filed != "archive" {
                                Button("Archive") { file("archive") }
                            }
                            if !model.navigation.folders.isEmpty { Divider() }
                            ForEach(model.navigation.folders) { folder in
                                Button(folder.name) { file(folder.id) }
                                    .disabled(filed == folder.id)
                            }
                        }
                        if !model.navigation.labels.isEmpty {
                            Menu("Labels", systemImage: "tag") {
                                ForEach(model.navigation.labels) { label in
                                    Toggle(label.name, isOn: Binding(get: { thread.labels.contains(label.id) }, set: { thread.label(label.id, on: $0) }))
                                }
                            }
                        }
                    }
                }
            }
            .accessibilityLabel("More")
            .disabled(thread?.conversation == nil)
        }
    }
}
#endif
