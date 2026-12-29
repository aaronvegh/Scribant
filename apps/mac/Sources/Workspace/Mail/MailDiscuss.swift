import SwiftUI

/// Discuss in Chat from Mail (spec 8.3; decision 0069): the direct conversation with the people
/// on a conversation's newest mail, its composer holding a link to that mail.
extension MailWriting {
    /// Whom to discuss mail with: the people on it, but the user. A personal mailbox stands
    /// for its person; groups, role mailboxes, people outside and people who have left are
    /// left out.
    static func discussWith(_ item: MailItem, people: [String: Person], mailboxes: [String: DirectoryMailbox], me: String) -> [String] {
        var found: [String] = []
        for principal in [item.from, item.author] + item.to + item.cc {
            let person = people[principal] != nil ? principal : mailboxes[principal]?.user
            guard let person, person != me, people[person]?.active == true, !found.contains(person) else { continue }
            found.append(person)
        }
        return found
    }
}

extension MailModel {
    /// What Discuss in Chat opens for a mail: the link its composer holds, and whom with.
    func discussion(of item: MailItem) -> (linked: ChatRules.Linked, people: [String]) {
        let subject = item.subject.trimmed.isEmpty ? String(localized: "No subject") : item.subject
        let sender = names.outsideAddress(of: item.from) ?? names.name(of: item.from)
        let linked = ChatRules.Linked(id: item.id, kind: .mail, title: subject, place: String(localized: "Mail · from \(sender)"))
        return (linked, MailWriting.discussWith(item, people: names.people, mailboxes: names.mailboxes, me: account?.user ?? ""))
    }

    /// The same for a conversation in the list: the open one's, or read for it.
    func discussion(of row: MailRow) async -> (linked: ChatRules.Linked, people: [String])? {
        if let thread, thread.id == row.conversation, let item = thread.discussed { return discussion(of: item) }
        struct Read: Decodable {
            let value: MailConversation?
        }
        guard let core else { return nil }
        do {
            let read: Read = try await core.request("read", ["query": ["kind": "mailConversation", "conversation": row.conversation]])
            return read.value?.items.last { !$0.note }.map(discussion(of:))
        } catch {
            failure = error.said
            return nil
        }
    }
}

extension MailThread {
    /// What Discuss in Chat links to: the conversation's newest mail that is not an internal
    /// note.
    var discussed: MailItem? { conversation?.items.last { !$0.note } }
}

extension MailModel {
    /// Whether the open conversation has nobody else on it to discuss it with.
    func nobodyToDiscuss(in thread: MailThread?) -> Bool {
        thread?.discussed.map { discussion(of: $0).people.isEmpty } ?? true
    }

    /// Discusses a conversation in the list, or the open one, in Chat: `discussInChat` takes
    /// what is linked and who to, and shows Chat.
    func discuss(_ row: MailRow? = nil, in thread: MailThread?, with discussInChat: (ChatRules.Linked, [String]) -> Void) async {
        let found: (linked: ChatRules.Linked, people: [String])?
        if let row {
            found = await discussion(of: row)
        } else {
            found = thread?.discussed.map(discussion(of:))
        }
        guard let found else { return }
        guard !found.people.isEmpty else {
            failure = String(localized: "Nobody else is on this mail to discuss it with.")
            return
        }
        discussInChat(found.linked, found.people)
    }
}

#if os(macOS)
/// Discuss in Chat, in a menu: for the open conversation, or for one in the list, whose
/// people are not known until it is read.
struct MailDiscussButton: View {
    @Environment(MailModel.self) private var model
    @Environment(ChatModel.self) private var chat
    @Environment(\.openWindow) private var openWindow
    let thread: MailThread?
    var row: MailRow?

    var body: some View {
        Button("Discuss in Chat", systemImage: "bubble.left.and.bubble.right") {
            Task {
                let discuss = DiscussInChat(chat: chat, openWindow: openWindow)
                await model.discuss(row, in: thread) { discuss($0, with: $1) }
            }
        }
        .disabled(row == nil && model.nobodyToDiscuss(in: thread))
    }
}
#endif
