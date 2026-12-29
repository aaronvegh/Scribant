#if os(macOS)
import AppKit
#else
import UIKit
#endif
import SwiftUI

/// What the person keeps of what is said: messages pinned to a conversation, saved, or to be
/// reminded of, and the place that lists them; a link to a message; reading back to a
/// message; and who is writing in the open conversation (spec 8.2).
extension ChatModel {
    // MARK: A message

    func pin(_ message: Message) {
        run("pin", ["message": message.id, "on": !message.pinned])
    }

    func toggleSaved(_ message: Message) {
        run("saveMessage", ["message": message.id, "on": !message.saved])
    }

    /// Reminds the user of a message at `time`, or with none, no longer.
    func remind(_ message: String, at time: Date?) {
        var asked: [String: Any] = ["message": message]
        if let time { asked["at"] = time.formatted(.iso8601) }
        run("remind", asked)
    }

    /// Puts a link to the message on the pasteboard: following it lands on the message.
    func copyLink(_ message: Message) {
        Clipboard.copy(ChatRules.link(to: message.id))
    }

    /// Marks the open conversation unread from a message on: it is read through the one
    /// before it.
    func markUnread(from message: Message) {
        // The read mark goes on the message before it, which must be one that is shown.
        guard let id = opened, let messages = conversation?.messages, let at = messages.firstIndex(where: { $0.id == message.id }), at > 0 else { return }
        let before = messages[at - 1].id
        unreadAfter = before
        shown = Shown.make(messages, me: account?.user, unreadAfter: before)
        run("markRead", ["conversation": id, "through": before])
    }

    /// Asks the core to do something; what goes wrong is said over the window.
    func run(_ op: String, _ parameters: [String: Any]) {
        guard let core else { return }
        Task {
            do {
                try await core.perform(op, parameters)
            } catch {
                trouble = error.said
            }
        }
    }

    // MARK: Saved

    /// Shows Saved in place of the conversation: what the user set reminders on, then what
    /// they saved, across Chat.
    func openSaved() {
        showingSaved = true
        closeThread()
        closeDetails()
        guard savedWatch == nil, let core else { return }
        Task {
            do {
                let watched = try await core.watch(["kind": "saved"], as: SavedMessages.self) { [weak self] in self?.saved = $0 }
                guard showingSaved, savedWatch == nil else {
                    core.unwatch(watched.id)
                    return
                }
                savedWatch = watched.id
                saved = watched.first
            } catch {
                trouble = error.said
            }
        }
    }

    func closeSaved() {
        showingSaved = false
        if let savedWatch { core?.unwatch(savedWatch) }
        savedWatch = nil
    }

    /// Goes to a kept message, where it was said.
    func go(to kept: KeptMessage) {
        closeSaved()
        closePins()
        land(on: kept.message.id, in: kept.conversation, thread: kept.thread)
    }

    /// Where a kept message was said: a channel's name, or the others in a direct conversation.
    func place(of kept: KeptMessage) -> String {
        guard let entry = entries[kept.conversation] else { return "" }
        return entry.isDirect ? title(of: entry) : "#" + title(of: entry)
    }

    // MARK: Pinned

    /// Goes to a pinned message where it was said, what is pinned staying beside it; a reply's
    /// thread takes its place.
    func show(pinned kept: KeptMessage) {
        land(on: kept.message.id, in: kept.conversation, thread: kept.thread)
    }

    /// Shows what is pinned in the open conversation, newest first, beside it.
    func openPins() {
        guard let id = opened, let core else { return }
        closeThread()
        closeDetails()
        stopPins()
        showingPins = true
        Task {
            do {
                let watched = try await core.watch(["kind": "pins", "conversation": id], as: [KeptMessage].self) { [weak self] in
                    if self?.opened == id { self?.pins = $0 }
                }
                guard showingPins, opened == id else {
                    core.unwatch(watched.id)
                    return
                }
                pinsWatch = watched.id
                pins = watched.first
            } catch {
                trouble = error.said
            }
        }
    }

    func closePins() {
        showingPins = false
        stopPins()
    }

    /// Lets go of what was pinned in the conversation that was open.
    func stopPins() {
        if let pinsWatch { core?.unwatch(pinsWatch) }
        pinsWatch = nil
        pins = []
    }

    // MARK: Who is writing

    /// Follows who is writing in a conversation; the one followed before is let go.
    func watchPresence(of conversation: String) {
        guard let core, presenceOf != conversation else { return }
        stopPresence()
        presenceOf = conversation
        Task {
            guard (try? await core.perform("watchPresence", ["container": conversation])) != nil, presenceOf == conversation else { return }
            readPresence()
        }
    }

    func stopPresence() {
        guard let watched = presenceOf else { return }
        presenceOf = nil
        typing = []
        let core = core
        // A card that is shown goes on watching #home.
        let kept = cards > 0 && watched == home
        Task {
            try? await core?.perform("typing", ["conversation": watched, "on": false])
            if !kept { try? await core?.perform("unwatchPresence", ["container": watched]) }
        }
    }

    func readPresence() {
        guard let core, let watched = presenceOf else { return }
        Task {
            guard let presence: Presence = try? await core.request("presence", ["container": watched]), presenceOf == watched else { return }
            typing = presence.typing.filter { $0 != me }
        }
    }

    // MARK: Who is here

    /// A person's card is shown: who is online in the org is followed while one is. Presence
    /// is a container's (spec 5.8), and everyone in the org can see #home (decision 0061), so
    /// its presence is the org's.
    func watchPeople() {
        cards += 1
        guard cards == 1, let core, let home else { return }
        Task {
            guard (try? await core.perform("watchPresence", ["container": home])) != nil else { return }
            readPeople()
        }
    }

    /// A card went. With the last one, #home is let go, unless it is the open conversation.
    func stopPeople() {
        guard cards > 0 else { return }
        cards -= 1
        guard cards == 0 else { return }
        online = nil
        guard let core, let home, presenceOf != home else { return }
        Task { try? await core.perform("unwatchPresence", ["container": home]) }
    }

    func readPeople() {
        guard let core, let home, cards > 0 else { return }
        Task {
            guard let presence: Presence = try? await core.request("presence", ["container": home]), cards > 0 else { return }
            online = Dictionary(presence.online.map { ($0.user, $0.active) }, uniquingKeysWith: { $0 || $1 })
        }
    }

    /// What a person's card says of them.
    func card(of person: String) -> ChatRules.PersonCard? {
        ChatRules.card(of: person, people: people, me: me, online: online)
    }

    /// Says the user is writing in the open conversation, or has stopped. The core sends it
    /// once every few seconds at most.
    func typed(in target: String, on: Bool = true) {
        guard let core, let watched = presenceOf, target == watched || target == threadRoot else { return }
        Task { try? await core.perform("typing", ["conversation": watched, "on": on]) }
    }

    /// Who is writing, said under the messages.
    var typingLine: String? {
        ChatRules.typing(typing.map(name(of:)))
    }
}
