#if os(macOS)
import SwiftUI

extension FocusedValues {
    /// The window in front is one of Issues'.
    @Entry var inIssues: Bool?
    /// The issue open in the window in front.
    @Entry var issueThread: IssueThread?
}

/// What ⌘N makes: mail in Mail's windows, an issue in Issues', a document in Docs', a
/// conversation in Chat's.
struct NewItemCommands: Commands {
    /// The org of the window in front.
    @FocusedValue(\.org) private var org
    @FocusedValue(\.inChat) private var inChat
    @FocusedValue(\.inMail) private var inMail
    @FocusedValue(\.inIssues) private var inIssues
    @FocusedValue(\.inDocs) private var inDocs
    @Environment(\.openWindow) private var openWindow

    var body: some Commands {
        CommandGroup(replacing: .newItem) {
            if let org {
                items(org)
            } else {
                Button("New Message") {}
                    .keyboardShortcut("n", modifiers: .command)
                    .disabled(true)
            }
        }
    }

    @ViewBuilder
    private func items(_ org: Org) -> some View {
        let issues = org.issues, docs = org.docs, chat = org.chat, mail = org.mail
        if inIssues == true {
            Button("New Issue") { IssueWriter(model: issues, openWindow: openWindow).new() }
                .keyboardShortcut("n", modifiers: .command)
                .disabled(issues.list == nil)
            Button("New Issue List…") { issues.listSheet = .new }
                .disabled(!issues.canMakeList)
        } else if inDocs == true {
            DocsNewItems(model: docs, openDocument: DocumentOpener(openWindow: openWindow, org: org.id).open, shortcuts: true)
                .disabled(!docs.canCreate)
        } else if inChat == true {
            Button("New Conversation") { chat.startingConversation = true }
                .keyboardShortcut("n", modifiers: .command)
                .disabled(!chat.loaded)
        } else {
            Button("New Message") { MailWriter(model: mail, openWindow: openWindow).new() }
                .keyboardShortcut("n", modifiers: .command)
                .disabled(inMail != true || !mail.loaded)
        }
    }
}

/// Issues' commands in the menu bar: they act on the issue open in the window in front
/// (decision 0104).
struct IssueCommands: Commands {
    /// The org of the window in front.
    @FocusedValue(\.org) private var org
    @FocusedValue(\.inIssues) private var inIssues
    @FocusedValue(\.issueThread) private var thread
    @Environment(\.openWindow) private var openWindow

    var body: some Commands {
        // Only while one of Issues' windows is in front: Mail's menu has the same shortcuts.
        if inIssues == true, let org {
            menu(org.issues, chat: org.chat)
        }
    }

    private func menu(_ model: IssuesModel, chat: ChatModel) -> some Commands {
        CommandMenu("Issue") {
            Button("Assign to Me") { thread?.assignToMe() }
                .keyboardShortcut("a", modifiers: [.shift, .command])
                .disabled(thread?.canTake != true)
            if thread?.canReopen == true {
                Button("Reopen") { thread?.reopen() }
            } else {
                Button("Mark Fixed") { thread?.markFixed() }
                    .keyboardShortcut("f", modifiers: [.shift, .command])
                    .disabled(thread?.canMarkFixed != true)
            }
            Button("Discuss in Chat") { thread?.discuss(with: DiscussInChat(chat: chat, openWindow: openWindow)) }
                .keyboardShortcut("d", modifiers: [.shift, .command])
                .disabled(thread?.canDiscuss != true)
            Button("Edit Issue…") {
                if let thread { IssueWriter(model: model, openWindow: openWindow).edit(thread) }
            }
            .keyboardShortcut("e", modifiers: .command)
            .disabled(thread?.canEdit != true)
            Divider()
            Button(model.layout == .board ? "Show as List" : "Show as Board") {
                model.layout = model.layout == .board ? .list : .board
            }
            .keyboardShortcut("b", modifiers: [.shift, .command])
            .disabled(inIssues != true || model.list == nil)
            Button("Edit List…") {
                if let list = model.list { model.listSheet = .edit(list) }
            }
            .disabled(inIssues != true || !model.canEditList)
        }
    }
}
#endif
