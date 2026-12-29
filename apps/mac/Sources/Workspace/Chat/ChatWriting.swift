import SwiftUI

/// What the person does to what is said in Chat: sends it with its files, changes or deletes
/// their own, and starts a conversation with someone.
extension ChatModel {
    var me: String { account?.user ?? "" }

    // MARK: Sending

    /// Sends what was written in a conversation, or under a message as a reply, with the
    /// files attached to it, and the link it was opened to discuss. A reply `also` sent to the
    /// conversation shows there too. The draft of it goes.
    func send(_ text: String, to target: String, also: Bool = false) {
        if Measure.on, target == opened {
            measuringSend[target] = (.now, Set(conversation?.messages.map(\.id) ?? []))
        }
        let files = attached[target] ?? []
        let link = linked[target]
        attached[target] = nil
        linked[target] = nil
        writing[target] = nil
        draftSaves[target]?.cancel()
        draftSaves[target] = nil
        let hadDraft = drafted.remove(target) != nil || scheduled.removeValue(forKey: target) != nil
        typed(in: target, on: false)
        let words = link.map { ChatRules.withLink(text, $0) } ?? text
        Task {
            do {
                try await core?.perform("post", ["conversation": target, "text": words, "attachments": files.map(\.id), "alsoInChannel": also])
                if hadDraft { try await core?.perform("clearDraft", ["on": target]) }
            } catch {
                // Not sent: the words, the files and the link are the person's to send again.
                if self.text(for: target).isEmpty { writing[target] = text }
                attached[target] = files + (attached[target] ?? [])
                if linked[target] == nil { linked[target] = link }
                trouble = error.said
            }
        }
    }

    /// Attaches files to what is being written: each has its id at once, and uploads behind.
    func attach(_ urls: [URL], to target: String) {
        guard let core else { return }
        Task {
            for url in urls where url.isFileURL {
                let scoped = url.startAccessingSecurityScopedResource()
                defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                do {
                    let file = try await Files(core: core).attach(url)
                    attached[target, default: []].append(file)
                    keepDraft(target)
                } catch {
                    trouble = error.said
                }
            }
        }
    }

    /// Takes a file off what is being written.
    func detach(_ file: Attachment, from target: String) {
        attached[target]?.removeAll { $0.id == file.id }
        if attached[target]?.isEmpty == true { attached[target] = nil }
        keepDraft(target)
        Task { try? await core?.perform("cancelAttachment", ["file": file.id]) }
    }

    /// How far a file being attached has gone to the server: nil once it is there.
    func upload(of file: Attachment) -> DocsUpload? {
        uploads.first { $0.attachment == file.id }
    }

    /// Whom the "@" being typed could mean.
    func mentions(for text: String, in target: String) -> [ChatRules.Mention] {
        // A reply is said in its message's conversation.
        let conversation = entries[target] ?? openedEntry
        return ChatRules.mentions(for: text, people: Array(people.values), groups: groups, me: me, channel: conversation?.isDirect == false)
    }

    /// The names a mention in `target` can be of, to show those written there as mentions.
    func mentionNames(in target: String) -> [String] {
        let conversation = entries[target] ?? openedEntry
        let named = people.values.filter(\.active).map(\.name) + groups.map(\.name)
        return conversation?.isDirect == false ? named + ["channel", "here"] : named
    }

    // MARK: Changing and deleting a message

    func readVerbs(of conversation: String) {
        struct Verbs: Decodable {
            let verbs: [String]
        }
        guard let core else { return }
        Task {
            let found: Verbs? = try? await core.request("verbs", ["object": conversation])
            if opened == conversation || selection == conversation { verbs = Set(found?.verbs ?? []) }
        }
    }

    func canEdit(_ message: Message) -> Bool {
        ChatRules.canEdit(message, me: me)
    }

    func canDelete(_ message: Message) -> Bool {
        ChatRules.canDelete(message, me: me, verbs: verbs)
    }

    /// Makes a message's words a field where it stands, holding them as they were typed.
    func beginEdit(_ message: Message) {
        guard canEdit(message), let core, let body = message.body else { return }
        Task {
            do {
                editText = (try await core.request("toMarkdown", ["body": body.any], as: String.self)).trimmingCharacters(in: .newlines)
                editing = message.id
            } catch {
                trouble = error.said
            }
        }
    }

    func cancelEdit() {
        editing = nil
        editText = ""
    }

    /// Keeps the changed words. With no words left there is nothing to keep: a message is
    /// taken back by deleting it.
    func saveEdit() {
        guard let message = editing, let core else { return }
        let text = editText.trimmed
        guard !text.isEmpty else { return }
        cancelEdit()
        Task {
            do {
                try await core.perform("editMessage", ["message": message, "text": text])
            } catch {
                trouble = error.said
            }
        }
    }

    /// Deletes the message the user said yes to.
    func deleteAsked() {
        guard let message = deleting, let core else { return }
        deleting = nil
        if editing == message.id { cancelEdit() }
        Task {
            do {
                try await core.perform("deleteMessage", ["message": message.id])
            } catch {
                trouble = error.said
            }
        }
    }

    // MARK: Starting a conversation

    /// The people a conversation can be started with: everyone else still in the org.
    func candidates(besides chosen: [String]) -> [DocsRules.Candidate] {
        DocsRules.candidates(people: people.values.filter { $0.id != me }, groups: [], taken: Set(chosen))
    }

    /// The conversation the user already has with exactly these people.
    func direct(with people: [String]) -> Entry? {
        ChatRules.direct(with: people, among: entries.values)
    }

    /// Opens the conversation with these people: the one there is, or a new one, which is
    /// chosen as soon as the list has it. `then` is told which it is.
    func converse(with people: [String], then: @escaping (String) -> Void = { _ in }) {
        guard !people.isEmpty, let core else { return }
        if let existing = direct(with: people) {
            then(existing.id)
            selection = existing.id
            return
        }
        Task {
            do {
                var made: String = try await core.request("openDirect", ["participants": people])
                made = list.moved[made] ?? made
                then(made)
                if entries[made] != nil { selection = made } else { wanted = made }
            } catch {
                trouble = error.said
            }
        }
    }

    // MARK: Discussing something from another app

    /// Opens the direct conversation with `people`, its composer holding a link to `linked`
    /// for the person to add to and send (spec 8.3; decision 0069). Asked before Chat has its
    /// conversations, it waits for them.
    func discuss(_ linked: ChatRules.Linked, with people: [String]) {
        discussing = (linked, people)
        if loaded { startDiscussion() }
    }

    func startDiscussion() {
        guard let (linked, people) = discussing else { return }
        discussing = nil
        converse(with: people) { [weak self] conversation in self?.linked[conversation] = linked }
    }

    /// Takes the link off what is being written.
    func unlink(_ target: String) {
        linked[target] = nil
    }
}

#if os(macOS)
/// Discuss in Chat, from another app's window: Chat's window comes forward on the direct
/// conversation with the people on the item, its composer holding a link to it.
struct DiscussInChat {
    let chat: ChatModel
    let openWindow: OpenWindowAction

    func callAsFunction(_ linked: ChatRules.Linked, with people: [String]) {
        guard !people.isEmpty else { return }
        chat.discuss(linked, with: people)
        if let account = chat.account?.id { openWindow(.chat, of: account) }
    }
}
#endif
