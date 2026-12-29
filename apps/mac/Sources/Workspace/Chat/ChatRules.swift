import Foundation

/// The rules of Chat that do not depend on how it looks: whom an "@" being typed could mean,
/// which conversation a set of people already have, who may change a message, and how what a
/// search finds is put together.
enum ChatRules {
    /// Someone or something an "@" could mean.
    struct Mention: Identifiable, Equatable {
        enum Kind: Equatable {
            case person, group, everyone
        }

        let id: String
        let name: String
        let kind: Kind
        /// What is typed, with the name put where the "@" and what followed it were.
        let completion: String
    }

    /// The "@" being typed, and what follows it: at the end of the words, after a space or at
    /// their start, on one line, and not yet too long to be a name.
    static func mentionBegun(in text: String) -> (at: String.Index, fragment: String)? {
        guard let at = text.lastIndex(of: "@") else { return nil }
        if at != text.startIndex, let before = text[..<at].last, !before.isWhitespace { return nil }
        let fragment = String(text[text.index(after: at)...])
        guard fragment.count <= 40, !fragment.contains(where: \.isNewline), !fragment.hasSuffix("  ") else { return nil }
        return (at, fragment)
    }

    /// Whom the "@" being typed could mean: those whose name, or a word of it, begins with
    /// what follows it. People still in the org, groups, and in a channel everyone in it or
    /// everyone here now. Nobody once a name is typed whole.
    static func mentions(for text: String, people: [Person], groups: [DirectoryGroup], me: String, channel: Bool, most: Int = 6) -> [Mention] {
        guard let begun = mentionBegun(in: text) else { return [] }
        let typed = begun.fragment.lowercased()
        var all: [(id: String, name: String, kind: Mention.Kind)] = people.filter { $0.active && $0.id != me }.map { ($0.id, $0.name, .person) }
        all += groups.map { ($0.id, $0.name, .group) }
        all.sort { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
        if channel { all += [("channel", "channel", .everyone), ("here", "here", .everyone)] }
        guard !all.contains(where: { $0.name.lowercased() == typed.trimmingCharacters(in: .whitespaces) }) else { return [] }
        func matches(_ name: String) -> Bool {
            let name = name.lowercased()
            return typed.isEmpty || name.hasPrefix(typed) || (!typed.contains(" ") && name.split(separator: " ").contains { $0.hasPrefix(typed) })
        }
        let found = all.filter { matches($0.name) }
        let first = found.filter { $0.name.lowercased().hasPrefix(typed) } + found.filter { !$0.name.lowercased().hasPrefix(typed) }
        return first.prefix(most).map { Mention(id: $0.id, name: $0.name, kind: $0.kind, completion: String(text[..<begun.at]) + "@" + $0.name + " ") }
    }

    /// What a person's card shows (Aaron, 2026-12-22): who they are, whether they are here,
    /// and whether they can be written to.
    struct PersonCard: Equatable {
        enum Standing: Equatable {
            case me
            /// Online, and using a device now.
            case here
            /// Offline, or idle on every device.
            case away
            /// No longer in the org.
            case left
        }
        let id: String
        let name: String
        /// Nil while it is not known: the device is offline, or the server has not said.
        let standing: Standing?
        /// Whether a conversation or mail can be begun with them: anyone else still in the org.
        var reachable: Bool { standing != .me && standing != .left }
    }

    /// The card of a person the directory names; nil for anyone else. `online` is who is
    /// online in the org, and whether each is using a device now.
    static func card(of person: String, people: [String: Person], me: String, online: [String: Bool]?) -> PersonCard? {
        guard let found = people[person] else { return nil }
        let standing: PersonCard.Standing?
        if person == me {
            standing = .me
        } else if !found.active {
            standing = .left
        } else if let online {
            standing = online[person] == true ? .here : .away
        } else {
            standing = nil
        }
        return PersonCard(id: person, name: found.name, standing: standing)
    }

    /// Where the mentions are in what is being written: an "@" at a word's start, then the
    /// longest of `names` that follows it whole, as the core reads them when it is sent
    /// (decision 0063). Not after a slash, as in an address.
    static func mentionRanges(in text: String, names: [String]) -> [Range<String.Index>] {
        let names = Set(names.map(\.trimmed).filter { !$0.isEmpty }).sorted { $0.count > $1.count }
        func inWord(_ c: Character) -> Bool { c.isLetter || c.isNumber || c == "_" }
        var found: [Range<String.Index>] = []
        var from = text.startIndex
        while let sign = text[from...].firstIndex(of: "@") {
            let after = text.index(after: sign)
            from = after
            if sign > text.startIndex {
                let before = text[text.index(before: sign)]
                guard !inWord(before), !"./".contains(before) else { continue }
            }
            let named = names.lazy.compactMap { name -> String.Index? in
                guard let end = text.index(after, offsetBy: name.count, limitedBy: text.endIndex),
                      text[after..<end].compare(name, options: .caseInsensitive) == .orderedSame,
                      end == text.endIndex || !inWord(text[end]) else { return nil }
                return end
            }.first
            if let end = named {
                found.append(sign..<end)
                from = end
            }
        }
        return found
    }

    /// The direct conversation the user already has with exactly these people, if any.
    static func direct(with people: [String], among entries: some Sequence<Entry>) -> Entry? {
        let wanted = Set(people)
        guard !wanted.isEmpty else { return nil }
        return entries.first { $0.isDirect && Set($0.participants) == wanted && $0.participants.count == wanted.count }
    }

    /// Moves what is kept for conversation `from` to `to`, the one it became, unless `to` has
    /// something of its own.
    static func move<Value>(_ kept: inout [String: Value], from: String, to: String) {
        guard kept[to] == nil, let value = kept.removeValue(forKey: from) else { return }
        kept[to] = value
    }

    /// Something from another app that a conversation is opened to discuss: Discuss in Chat
    /// (spec 8.3; decision 0069). The composer holds it as a card until it is sent or taken off.
    struct Linked: Equatable {
        enum Kind: Equatable {
            case mail, issue
        }

        /// The object the link names.
        let id: String
        let kind: Kind
        /// What the link says: a mail's subject, an issue's key and title.
        let title: String
        /// Where it is, under its title: "Mail · from Maya Okafor".
        let place: String
    }

    /// What is sent: the words, then the link on a line of its own; or only the link.
    static func withLink(_ text: String, _ linked: Linked) -> String {
        let title = linked.title.split(whereSeparator: \.isNewline).joined(separator: " ")
        let link = "[\(escaped(title))](coldline:\(linked.id))"
        return text.isEmpty ? link : text + "\n" + link
    }

    /// Words as Markdown reads them back, whatever marks they hold: every ASCII punctuation
    /// mark is escaped, as Markdown allows.
    static func escaped(_ words: String) -> String {
        var out = ""
        for character in words {
            if character.isASCII, character.isPunctuation || character.isSymbol { out.append("\\") }
            out.append(character)
        }
        return out
    }

    /// Whether the user may change a message's words: their own, once the server has it.
    static func canEdit(_ message: Message, me: String) -> Bool {
        message.author == me && message.notice == nil && !message.pending
    }

    /// Whether the user may delete a message: their own, or any in a conversation they manage.
    static func canDelete(_ message: Message, me: String, verbs: Set<String>) -> Bool {
        message.notice == nil && !message.pending && (message.author == me || verbs.contains("manage"))
    }

    /// Where a search looks.
    enum Scope: Hashable {
        case everywhere, conversation
    }

    /// One message a search found.
    struct Hit: Decodable, Equatable, Identifiable {
        struct Part: Decodable, Equatable {
            let text: String
            let highlighted: Bool
        }

        let id: String
        /// The conversation it is in; for a reply, the message it replies to.
        let parent: String?
        /// What it is in, by id, outermost first: its space, its conversation, and for a
        /// reply the message it replies to.
        let path: [String]
        let snippet: [Part]
        let createdBy: String
        let modifiedAt: Date
    }

    struct Page: Decodable, Equatable {
        var hits: [Hit] = []
        var next: Int?
    }

    /// What a search asks of the core: messages alone, with these words, in one conversation
    /// or in all of Chat.
    static func query(_ text: String, within conversation: String?) -> [String: Any] {
        var query: [String: Any] = ["text": text.trimmed, "types": ["coldline.chat.message"]]
        if let conversation { query["within"] = conversation }
        return query
    }

    /// The conversation a hit is in: the innermost thing above it that is one the user has.
    static func conversation(of hit: Hit, known: (String) -> Bool) -> String? {
        hit.path.last(where: known) ?? hit.parent.flatMap { known($0) ? $0 : nil }
    }

    /// Hits put together by the conversation they are in, in the order the first of each was
    /// found; those in none the user has, last, under no conversation.
    static func groups(of hits: [Hit], known: (String) -> Bool) -> [(conversation: String?, hits: [Hit])] {
        var order: [String] = []
        var byPlace: [String: [Hit]] = [:]
        var elsewhere: [Hit] = []
        for hit in hits {
            guard let place = conversation(of: hit, known: known) else {
                elsewhere.append(hit)
                continue
            }
            if byPlace[place] == nil { order.append(place) }
            byPlace[place, default: []].append(hit)
        }
        return order.map { ($0, byPlace[$0] ?? []) } + (elsewhere.isEmpty ? [] : [(nil, elsewhere)])
    }
}
