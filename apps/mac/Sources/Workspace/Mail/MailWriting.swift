import Foundation

/// Mail the person is writing, as the core takes it.
struct MailComposed: Codable, Equatable {
    /// The mailbox it is sent from: by default, the user's own.
    var from: String?
    var subject = ""
    /// Its body, as rich text.
    var body: JSON?
    var to: [String] = []
    var cc: [String] = []
    var bcc: [String] = []
    /// The item it answers.
    var replyTo: String?
    /// The item it forwards.
    var forwarded: String?
    var importance: String?
    /// When a response is asked for by, an RFC 3339 time.
    var respondBy: String?
    var approval = false
    /// An internal note in a ticket.
    var note = false
    /// The files it attaches, by id.
    var attachments: [String] = []

    /// As a request's parameter.
    var parameters: [String: Any] {
        var all: [String: Any] = ["subject": subject, "to": to, "cc": cc, "bcc": bcc, "approval": approval, "note": note, "attachments": attachments]
        all["from"] = from
        all["body"] = body?.any
        all["replyTo"] = replyTo
        all["forwarded"] = forwarded
        all["importance"] = importance
        all["respondBy"] = respondBy
        return all
    }
}

/// One of the user's drafts.
struct MailDraft: Decodable, Equatable, Identifiable {
    let id: String
    let mail: MailComposed
    /// The files it attaches, with what this device knows of each.
    let files: [Attachment]
    /// When it is to be sent, if it is scheduled.
    let sendAt: Date?
    let savedAt: Date

    /// Its body, to draw.
    var node: RichNode? { mail.body.flatMap(RichNode.init(json:)) }

    /// Its words alone.
    var words: String { node?.plain ?? "" }

    /// It answers mail, or passes mail on.
    var answers: Bool { mail.replyTo != nil || mail.forwarded != nil }
}

/// How replies and forwards are worked out from the mail they answer.
enum MailWriting {
    enum Kind {
        case reply, forward
    }

    /// The principals that are the user, through which mail reaches them: themselves, and
    /// the audience of each mailbox they read.
    static func mine(me: String, navigation: MailNavigation) -> Set<String> {
        Set([me] + navigation.mailboxes.map(\.audience))
    }

    /// "Re: Q4 roadmap", not "Re: Re: Q4 roadmap".
    static func subject(_ kind: Kind, _ subject: String) -> String {
        let prefix = kind == .reply ? String(localized: "Re:") : String(localized: "Fwd:")
        return subject.lowercased().hasPrefix(prefix.lowercased()) ? subject : "\(prefix) \(subject)"
    }

    /// A reply to an item, from the mailbox it was read in: to its sender, or to everyone on
    /// it. What the user sent themselves is answered to those it went to. Mail from outside
    /// that asks for its answers elsewhere (its Reply-To) is answered there, as mail is.
    static func reply(to item: MailItem, all: Bool, from mailbox: String?, mine: Set<String>) -> MailComposed {
        func others(_ principals: [String]) -> [String] {
            var seen = Set<String>()
            return principals.filter { !mine.contains($0) && seen.insert($0).inserted }
        }
        var mail = MailComposed(from: mailbox, subject: subject(.reply, item.subject), replyTo: item.id)
        if mine.contains(item.from) {
            mail.to = item.to
        } else {
            let asked = item.outside?.answerTo.map(\.address) ?? []
            let to = others((asked.isEmpty ? [item.from] : asked) + (all ? item.to : []))
            mail.to = to.isEmpty ? [item.from] : to
        }
        mail.cc = all ? others(item.cc) : []
        return mail
    }

    /// An internal note in a ticket, under an item: it goes to the support mailbox alone, for
    /// its people to read, and is never sent outside (decision 0103).
    static func note(on item: MailItem, in mailbox: Mailbox) -> MailComposed {
        MailComposed(from: mailbox.id, subject: subject(.reply, item.subject), to: [mailbox.audience], replyTo: item.id, note: true)
    }

    /// A forward of an item: it carries the original's words and its files, as mail does,
    /// those the reader may see (decision 0077).
    static func forward(_ item: MailItem, body: JSON?, from mailbox: String?) -> MailComposed {
        MailComposed(
            from: mailbox,
            subject: subject(.forward, item.subject),
            body: body,
            forwarded: item.id,
            attachments: item.attachments.filter { !$0.restricted }.map(\.id)
        )
    }
}

/// Someone mail can be to.
struct MailRecipient: Equatable, Identifiable {
    enum Kind: Equatable {
        case person, group, mailbox
        /// Someone outside the org, by their email address (decision 0100).
        case outside
    }
    /// The principal; for someone outside, their address.
    let id: String
    let name: String
    let kind: Kind
}

extension MailWriting {
    /// The most recipients in one field, and the most suggestions offered at once.
    static let mostRecipients = 500
    static let mostSuggestions = 8

    /// Whether text reads as an email address.
    static func looksLikeAddress(_ text: String) -> Bool {
        text.wholeMatch(of: /[^\s@<>(),;:"]+@[^\s@<>(),;:"]+\.[^\s@<>(),;:".]{2,}/) != nil
    }

    /// Who mail can be to, from the directory: the people who are active, but not the user;
    /// the groups; and the role mailboxes that have an address. By name.
    static func candidates(names: Names, me: String) -> [MailRecipient] {
        let people = names.people.values.filter { $0.active && $0.id != me }.map { MailRecipient(id: $0.id, name: $0.name, kind: .person) }
        let groups = names.groups.values.map { MailRecipient(id: $0.id, name: $0.name, kind: .group) }
        let mailboxes = names.mailboxes.values.filter { $0.user == nil && $0.address != nil }.map {
            MailRecipient(id: $0.audience, name: names.name(of: $0.audience), kind: .mailbox)
        }
        return (people + groups + mailboxes).sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
    }

    /// Who to offer for what is typed in a field: an address typed whole, as someone outside,
    /// then those whose names hold the words, without those already chosen.
    static func suggestions(for typed: String, among candidates: [MailRecipient], chosen: [String], outside: Bool = true) -> [MailRecipient] {
        let words = typed.trimmed.lowercased()
        guard !words.isEmpty, chosen.count < mostRecipients else { return [] }
        let holding = candidates.filter { !chosen.contains($0.id) && $0.name.lowercased().contains(words) }
        // Names with a word that begins as typed come before those that only hold it.
        let begins: (MailRecipient) -> Bool = { $0.name.lowercased().split(separator: " ").contains { $0.hasPrefix(words) } || $0.name.lowercased().hasPrefix(words) }
        let matching = holding.filter(begins) + holding.filter { !begins($0) }
        var offered: [MailRecipient] = []
        if outside, looksLikeAddress(words), !chosen.contains(words), !matching.contains(where: { $0.name.lowercased() == words }) {
            offered.append(MailRecipient(id: words, name: words, kind: .outside))
        }
        return Array((offered + matching).prefix(mostSuggestions))
    }

    /// Who a chosen recipient is, to show as a chip.
    static func recipient(_ id: String, names: Names) -> MailRecipient {
        if looksLikeAddress(id) || names.isOutside(id) {
            return MailRecipient(id: id, name: names.isOutside(id) ? names.name(of: id) : id, kind: .outside)
        }
        let kind: MailRecipient.Kind = names.people[id] != nil ? .person : names.groups[id] != nil ? .group : .mailbox
        return MailRecipient(id: id, name: names.name(of: id), kind: kind)
    }

    /// Whether mail can be sent: it is to someone, and has a subject, words or a file.
    static func canSend(_ mail: MailComposed, text: String) -> Bool {
        let addressed = !(mail.to + mail.cc + mail.bcc).isEmpty
        return addressed && (!mail.subject.trimmed.isEmpty || !text.trimmed.isEmpty || !mail.attachments.isEmpty)
    }

    /// The recipients outside the org, when some are inside too: the person is warned that
    /// those will get it as email.
    static func outsideAmongOthers(_ mail: MailComposed, names: Names) -> [MailRecipient] {
        let all = (mail.to + mail.cc + mail.bcc).map { recipient($0, names: names) }
        let outside = all.filter { $0.kind == .outside }
        return outside.isEmpty || outside.count == all.count ? [] : outside
    }

    /// What closing a compose window does with its draft.
    enum Closing: Equatable {
        /// The draft stays as it is.
        case keep
        /// The draft is deleted: nothing in it is worth keeping.
        case delete
        /// The person is asked: Save Draft, Delete, or Cancel.
        case ask
    }

    /// `changed`: written in since the window opened. `fresh`: made for this window, not a
    /// draft that was there before. `empty`: no recipients, subject, words or files.
    static func closing(changed: Bool, fresh: Bool, empty: Bool) -> Closing {
        if changed { return empty ? .delete : .ask }
        return fresh ? .delete : .keep
    }

    /// Whether a draft holds nothing.
    static func isEmpty(_ mail: MailComposed, text: String) -> Bool {
        (mail.to + mail.cc + mail.bcc).isEmpty && mail.subject.trimmed.isEmpty && text.trimmed.isEmpty && mail.attachments.isEmpty
    }

    /// The times offered for sending later: tomorrow morning, and Monday morning when that
    /// is another day.
    static func laterTimes(now: Date = .now, calendar: Calendar = .current) -> [Date] {
        let today = calendar.startOfDay(for: now)
        guard let tomorrow = calendar.date(byAdding: .day, value: 1, to: today).flatMap({ calendar.date(bySettingHour: 9, minute: 0, second: 0, of: $0) }) else { return [] }
        let monday = calendar.nextDate(after: tomorrow, matching: DateComponents(hour: 9, minute: 0, weekday: 2), matchingPolicy: .nextTime)
        return [tomorrow] + (monday.map { [$0] } ?? [])
    }

    /// New mail's words: room to write, then the mailbox's signature.
    static func opening(signature: String?) -> String {
        guard let signature = signature?.trimmed, !signature.isEmpty else { return "" }
        return "\n\n\(signature)"
    }

    /// A reply's words to begin with in a window, below room to write: who wrote the mail it
    /// answers and when, and that mail's words quoted, as mail does. In Markdown, from the
    /// answered mail's words in Markdown; nothing when it has none.
    static func quoting(_ words: String, by name: String, at date: Date) -> String {
        let words = words.trimmed
        guard !words.isEmpty else { return "" }
        let day = date.formatted(date: .abbreviated, time: .omitted)
        let time = date.formatted(date: .omitted, time: .shortened)
        let said = String(localized: "On \(day) at \(time), \(markdownEscaped(name)) wrote:")
        let quoted = words.split(separator: "\n", omittingEmptySubsequences: false)
            .map { $0.allSatisfy(\.isWhitespace) ? ">" : "> \($0)" }
            .joined(separator: "\n")
        return "\(said)\n\n\(quoted)"
    }

    /// Text that reads as itself in Markdown, whatever marks it holds.
    static func markdownEscaped(_ text: String) -> String {
        var escaped = ""
        for character in text {
            if "\\`*_[]<>#|~".contains(character) { escaped.append("\\") }
            escaped.append(character)
        }
        return escaped
    }
}

// MARK: Typing recipients

extension MailWriting {
    /// What is typed or pasted in a recipients field, taken as far as it can be: each piece
    /// that ends with a comma, a semicolon or a new line is a recipient when it is an email
    /// address, or the one name it can mean. The rest stays in the field to go on with,
    /// and holds none of those separators.
    static func taken(from typed: String, among candidates: [MailRecipient], chosen: [String], outside: Bool = true) -> (recipients: [MailRecipient], rest: String) {
        guard typed.contains(where: { ",;\n".contains($0) }) else { return ([], typed) }
        var pieces = typed.split(omittingEmptySubsequences: false) { ",;\n".contains($0) }.map(String.init)
        // What follows the last separator is still being typed.
        let last = pieces.removeLast()
        var recipients: [MailRecipient] = []
        var left: [String] = []
        for piece in pieces where !piece.trimmed.isEmpty {
            let taken = chosen + recipients.map(\.id)
            if let recipient = whole(piece, among: candidates, chosen: taken, outside: outside) {
                recipients.append(recipient)
            } else if !names(piece, oneOf: taken, among: candidates) {
                // Someone named twice is taken once; what names nobody stays.
                left.append(piece.trimmed)
            }
        }
        // What could not be taken stays without its separator, so that it is not read again.
        left.append(last)
        let rest = left.joined(separator: " ")
        return (recipients, rest.trimmed.isEmpty ? "" : String(rest.drop(while: \.isWhitespace)))
    }

    /// What a piece of text names: a pasted "Dana Whitfield <dana@example.com>" is its address.
    private static func named(_ text: String) -> String {
        let words = text.trimmed.lowercased()
        if let inside = words.firstMatch(of: /<([^<>]+)>/) { return String(inside.1).trimmed }
        return words
    }

    /// Whether text names, in full, someone already chosen.
    private static func names(_ text: String, oneOf chosen: [String], among candidates: [MailRecipient]) -> Bool {
        let words = named(text)
        return chosen.contains(words) || candidates.contains { chosen.contains($0.id) && $0.name.lowercased() == words }
    }

    /// The recipient that text names in full: an address, or the only name it matches.
    static func whole(_ text: String, among candidates: [MailRecipient], chosen: [String], outside: Bool = true) -> MailRecipient? {
        let words = named(text)
        guard !words.isEmpty, !chosen.contains(words), chosen.count < mostRecipients else { return nil }
        let named = candidates.filter { !chosen.contains($0.id) && $0.name.lowercased() == words }
        if named.count == 1 { return named[0] }
        if looksLikeAddress(words) { return outside ? MailRecipient(id: words, name: words, kind: .outside) : nil }
        let offered = suggestions(for: words, among: candidates, chosen: chosen, outside: outside)
        return offered.count == 1 ? offered[0] : nil
    }

    /// A suggestion's completion: its name, and a mark nobody sees that says which of the
    /// suggestions it is, since two people can share a name.
    static func completion(of recipient: MailRecipient, at index: Int) -> String {
        recipient.name + String(repeating: completionMark, count: index + 1)
    }

    /// Which suggestion a field's text is the completion of, if it is one.
    static func completed(_ text: String) -> Int? {
        let marks = text.reversed().prefix { $0 == Character(completionMark) }.count
        return marks > 0 ? marks - 1 : nil
    }

    /// A zero-width space.
    static let completionMark = "\u{200B}"
}

/// What mail's options ask of it, to show while it is written and in Drafts.
enum MailComposeMarks {
    static func marks(of mail: MailComposed) -> [String] {
        var marks: [String] = []
        if mail.importance == "high" { marks.append(String(localized: "Important")) }
        if mail.importance == "low" { marks.append(String(localized: "Low importance")) }
        if let by = mail.respondBy.flatMap(Core.date) { marks.append(String(localized: "Respond by \(MailWords.day(by))")) }
        if mail.approval { marks.append(String(localized: "Asks for approval")) }
        return marks
    }
}
