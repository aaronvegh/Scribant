#if os(macOS)
import SwiftUI

extension FocusedValues {
    /// The window in front is one of Mail's.
    @Entry var inMail: Bool?
    /// The conversation open in the window in front.
    @Entry var mailThread: MailThread?
    /// The mail being written in the window in front.
    @Entry var mailCompose: ComposeModel?
}

/// How Mail opens a window to write in.
struct MailWriter {
    let model: MailModel
    let openWindow: OpenWindowAction

    static let window = "mail-compose"

    /// New mail, to these people when it is begun for them.
    func new(to people: [String] = []) {
        Task {
            if let draft = await model.beginNew(to: people) { edit(draft) }
        }
    }

    /// A reply to the conversation's newest mail, to its sender or to everyone on it, or a
    /// forward of it.
    func begin(_ kind: MailWriting.Kind, all: Bool = false, in thread: MailThread) {
        Task {
            if let draft = await model.begin(kind, all: all, in: thread) { edit(draft) }
        }
    }

    /// Goes on with a draft: in its window, which comes forward if it is open.
    func edit(_ draft: String) {
        guard let account = model.account?.id else { return }
        openWindow(id: Self.window, value: OrgItem(org: account, id: draft))
    }
}

/// Mail's commands in the menu bar: writing mail, and answering the conversation in front.
struct MailCommands: Commands {
    /// The org of the window in front.
    @FocusedValue(\.org) private var org
    @FocusedValue(\.inMail) private var inMail
    @FocusedValue(\.mailThread) private var thread
    @FocusedValue(\.mailCompose) private var compose
    @Environment(\.openWindow) private var openWindow

    var body: some Commands {
        // Only while one of Mail's windows is in front: Issues' menu has the same shortcuts.
        if inMail == true, let org {
            menu(org.mail, chat: org.chat)
        }
    }

    private func menu(_ model: MailModel, chat: ChatModel) -> some Commands {
        let writer = MailWriter(model: model, openWindow: openWindow)
        return CommandMenu("Message") {
            let answered = thread?.answered != nil
            Button("Reply") {
                if let thread { writer.begin(.reply, in: thread) }
            }
            .keyboardShortcut("r", modifiers: .command)
            .disabled(!answered)
            Button("Reply All") {
                if let thread { writer.begin(.reply, all: true, in: thread) }
            }
            .keyboardShortcut("r", modifiers: [.shift, .command])
            .disabled(!answered)
            Button("Forward") {
                if let thread { writer.begin(.forward, in: thread) }
            }
            .keyboardShortcut("f", modifiers: [.shift, .command])
            .disabled(!answered)
            // No shortcut: ⇧⌘D is Send.
            Button("Discuss in Chat") {
                Task {
                    let discuss = DiscussInChat(chat: chat, openWindow: openWindow)
                    await model.discuss(in: thread) { discuss($0, with: $1) }
                }
            }
            .disabled(model.nobodyToDiscuss(in: thread))
            Divider()
            Button("Send") {
                if let compose {
                    Task { await compose.send() }
                }
            }
            .keyboardShortcut("d", modifiers: [.shift, .command])
            .disabled(compose?.canSend != true)
            Button("Attach Files…") { compose?.choosingFiles = true }
                .keyboardShortcut("a", modifiers: [.shift, .command])
                .disabled(compose?.loaded != true)
        }
    }
}

/// Reply, with Reply All and Forward beside it: in the toolbar of a window that shows a
/// conversation.
struct MailReplyMenu: View {
    @Environment(MailModel.self) private var model
    @Environment(\.openWindow) private var openWindow
    let thread: MailThread?

    var body: some View {
        let writer = MailWriter(model: model, openWindow: openWindow)
        Menu {
            Button("Reply All", systemImage: "arrowshape.turn.up.left.2") {
                if let thread { writer.begin(.reply, all: true, in: thread) }
            }
            Button("Forward", systemImage: "arrowshape.turn.up.right") {
                if let thread { writer.begin(.forward, in: thread) }
            }
        } label: {
            Label("Reply", systemImage: "arrowshape.turn.up.left")
        } primaryAction: {
            if let thread { writer.begin(.reply, in: thread) }
        }
        .disabled(thread?.answered == nil)
        .help("Reply (⌘R)")
    }
}
#endif
