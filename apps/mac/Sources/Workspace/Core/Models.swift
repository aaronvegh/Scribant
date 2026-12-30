import Foundation

struct ConversationList: Decodable, Equatable {
    struct Space: Decodable, Equatable, Identifiable {
        let id: String
        let name: String
        let channels: [Entry]
    }
    var starred: [Entry] = []
    var spaces: [Space] = []
    var direct: [Entry] = []
    var others: [Entry] = []
    /// Direct conversations started here that the people already had (spec 8.2): the id
    /// chosen, with the conversation it became.
    var moved: [String: String] = [:]
}

struct Entry: Decodable, Equatable, Identifiable {
    let id: String
    let kind: String
    let name: String?
    let topic: String?
    let space: String?
    let spaceName: String?
    let participants: [String]
    let joined: Bool
    let starred: Bool
    let archived: Bool
    let unread: Int
    let mentions: Int
    let readThrough: String?
    let lastMessageAt: Date?
    /// Its newest message, in brief.
    let last: LastMessage?

    var isDirect: Bool { kind == "direct" }
}

/// A conversation's newest message, as a list of conversations shows it under the name.
struct LastMessage: Decodable, Equatable {
    let id: String
    let author: String
    /// The start of its words, on one line.
    let words: String
    let files: Int
    let notice: String?
    let noticeSubject: String?
    let noticeText: String?
}

struct Conversation: Decodable, Equatable {
    let atStart: Bool
    let olderHeld: Bool
    let messages: [Message]
    /// What the user is writing here, kept on every device (decision 0056).
    let draft: Draft?
}

struct ThreadView: Decodable, Equatable {
    let root: Message?
    let replies: [Message]
    let draft: Draft?
}

/// What the user is writing in a conversation or thread, kept on every device, and when it is
/// to be sent if they scheduled it (decision 0056).
struct Draft: Decodable, Equatable {
    let body: RichNode
    let attachments: [Attachment]
    let sendAt: Date?
    let pending: Bool
}

/// A message kept for later, with where it was said: what is saved, reminded of or pinned.
struct KeptMessage: Decodable, Equatable, Identifiable {
    let message: Message
    let conversation: String
    /// For a reply, the message it replies to.
    let thread: String?

    var id: String { message.id }
}

/// What the user keeps for later across Chat: reminders, soonest first, and what they saved,
/// newest first.
struct SavedMessages: Decodable, Equatable {
    var reminders: [KeptMessage] = []
    var saved: [KeptMessage] = []
}

/// Who is in a conversation now, and who is writing in it.
struct Presence: Decodable, Equatable {
    /// Someone online who can see the conversation.
    struct Online: Decodable, Equatable {
        let user: String
        /// Using a device now, and not idle on all of theirs.
        let active: Bool
    }
    let online: [Online]
    let typing: [String]
}

/// A grant on an object, as the server has it: who was added to a private channel, and who
/// posts in an announcement one.
struct Grant: Decodable, Equatable {
    let principal: String
    let role: String
    /// For a grant that comes from a field, which; such a grant is not someone added.
    let field: String?
}

/// A value that is only there or not: what it holds is not read.
struct Present: Decodable, Equatable {
    init(from decoder: Decoder) throws {}
}

struct Reaction: Decodable, Equatable {
    let emoji: String
    let mine: Bool
    let people: [String]
}

struct Message: Decodable, Equatable, Identifiable {
    let id: String
    /// The conversation it is in, or for a reply, the message it answers.
    let parent: String
    let author: String
    let body: RichNode?
    let createdAt: Date
    let edited: Bool
    let pending: Bool
    let pinned: Bool
    /// When the user asked to be reminded of it, and whether they saved it.
    let reminder: Date?
    let saved: Bool
    /// A reply that was also sent to its conversation.
    let alsoInChannel: Bool
    let reactions: [Reaction]
    let replies: Int
    let repliers: [String]
    let lastReplyAt: Date?
    let notice: String?
    let noticeSubject: String?
    let noticeText: String?
    let refused: Present?
    let attachments: [Attachment]
}

enum JSONValue: Decodable, Equatable {
    case string(String)
    case number(Double)
    case bool(Bool)
    case other

    init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        if let text = try? container.decode(String.self) {
            self = .string(text)
        } else if let number = try? container.decode(Double.self) {
            self = .number(number)
        } else if let flag = try? container.decode(Bool.self) {
            self = .bool(flag)
        } else {
            self = .other
        }
    }

    var text: String? {
        if case .string(let text) = self { return text }
        return nil
    }

    /// As JSON again. What was not read, a list or nothing at all, goes back as nothing.
    var any: Any {
        switch self {
        case .string(let text): text
        case .number(let number): number
        case .bool(let flag): flag
        case .other: NSNull()
        }
    }
}

/// A node of a message's body, as the editor's document has it.
struct RichNode: Decodable, Equatable {
    struct Mark: Decodable, Equatable {
        let type: String
        let attrs: [String: JSONValue]?
    }
    let type: String
    let text: String?
    let marks: [Mark]?
    let content: [RichNode]?
    let attrs: [String: JSONValue]?

    /// The node as JSON again, to hand back to the core: to have a message's words as they
    /// were typed.
    var any: [String: Any] {
        var node: [String: Any] = ["type": type]
        if let text { node["text"] = text }
        if let marks {
            node["marks"] = marks.map { mark -> [String: Any] in
                var written: [String: Any] = ["type": mark.type]
                if let attrs = mark.attrs { written["attrs"] = attrs.mapValues(\.any) }
                return written
            }
        }
        if let content { node["content"] = content.map(\.any) }
        if let attrs { node["attrs"] = attrs.mapValues(\.any) }
        return node
    }
}

struct Person: Decodable, Equatable, Identifiable {
    let id: String
    let name: String
    let active: Bool
}

struct Directory: Decodable, Equatable {
    let orgName: String
    let people: [Person]
    let groups: [DirectoryGroup]
    /// Absent in a directory kept before Mail.
    let mailboxes: [DirectoryMailbox]?
    /// The containers the user can see: spaces among them.
    let navigation: [DirectoryPlace]?
    /// The org's home space and its #home channel (decision 0061).
    let home: DirectoryHome?
    /// The org roles the person holds: `owner`, `admin` or `auditor` (spec 4.11). Absent in a
    /// directory kept before Admin read them.
    var myOrgRoles: [String]?
}

/// A container the user can see, as the directory lists it.
struct DirectoryPlace: Decodable, Equatable, Identifiable {
    let id: String
    let parent: String?
    let typeName: String
    let name: String

    var isSpace: Bool { typeName == "coldline.space" }
}

struct DirectoryHome: Decodable, Equatable {
    let space: String
    let channel: String
}

struct Account: Decodable, Equatable, Identifiable {
    struct Connection: Decodable, Equatable {
        let kind: String
    }
    /// The org approves each new device, and this one waits for an Owner or Admin (spec 5.3,
    /// 10.2): it holds nothing of the org yet, and signs in by itself once approved.
    var waiting: Bool { connection.kind == "waitingForApproval" }
    let id: String
    let connection: Connection
    let orgName: String
    let user: String
    let userName: String
    /// This device's id in the org, which is how a push names the account (decision 0144).
    var device = ""
    /// The org signing key's fingerprint, which its colour comes from (decision 0044).
    var orgFingerprint = ""
    /// Changes made here that the server does not have yet.
    var pending = 0
    /// When the org goes, if it is a demo (decision 0198).
    var endsAt: Date?
}

/// Why the server would not make a change of the user's.
struct Refusal: Decodable, Equatable {
    let kind: String
    let verb: String?
    let errors: [String]?
    let reason: String?

    /// What to tell the person.
    var said: String {
        switch kind {
        case "conflict": String(localized: "Someone else changed this first.")
        case "denied": String(localized: "You no longer have permission (\(verb ?? "")).")
        case "invalid": String(localized: "Not valid: \((errors ?? []).joined(separator: "; "))")
        case "notFound": String(localized: "It no longer exists, or you can no longer see it.")
        case "blocked": String(localized: "An earlier change it depends on was refused.")
        default: String(localized: "Not done: \(reason ?? "")")
        }
    }
}

/// Any JSON, kept as it is: what the app hands back to the core without reading it, as a
/// draft's body is.
enum JSON: Codable, Equatable {
    case null
    case bool(Bool)
    case number(Double)
    case string(String)
    case array([JSON])
    case object([String: JSON])

    init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        if container.decodeNil() {
            self = .null
        } else if let value = try? container.decode(Bool.self) {
            self = .bool(value)
        } else if let value = try? container.decode(Double.self) {
            self = .number(value)
        } else if let value = try? container.decode(String.self) {
            self = .string(value)
        } else if let value = try? container.decode([JSON].self) {
            self = .array(value)
        } else {
            self = .object(try container.decode([String: JSON].self))
        }
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        switch self {
        case .null: try container.encodeNil()
        case .bool(let value): try container.encode(value)
        case .number(let value): try container.encode(value)
        case .string(let value): try container.encode(value)
        case .array(let value): try container.encode(value)
        case .object(let value): try container.encode(value)
        }
    }

    /// As a request's parameter.
    var any: Any {
        switch self {
        case .null: NSNull()
        case .bool(let value): value
        case .number(let value): value
        case .string(let value): value
        case .array(let value): value.map(\.any)
        case .object(let value): value.mapValues(\.any)
        }
    }
}

/// A file a message, an item of mail or a draft attaches.
struct Attachment: Decodable, Equatable, Identifiable {
    /// How far this device has got with uploading it, or why it stopped.
    struct Upload: Decodable, Equatable {
        let id: String
        /// `waiting`, `sending` or `failed`.
        let status: String
        let sent: Int
        let size: Int
        let error: String?
    }
    let id: String
    let name: String?
    let mediaType: String?
    let size: Int?
    /// The server made a small picture of it.
    let thumbnail: Bool
    /// A picture's or a film's size, in pixels.
    let width: Int?
    let height: Int?
    /// The user may not read it.
    let restricted: Bool
    let upload: Upload?

    /// A picture the app can show among a message's words.
    var isPicture: Bool { !restricted && (mediaType ?? "").hasPrefix("image/") }

    /// Width over height, when the picture's size is known.
    var ratio: CGFloat? {
        guard let width, let height, width > 0, height > 0 else { return nil }
        return CGFloat(width) / CGFloat(height)
    }
}

/// What to show of a link in a message (decision 0055).
struct LinkPreview: Decodable, Equatable {
    struct Thing: Decodable, Equatable {
        let id: String
        /// What kind of thing it is, as the core names types: `coldline.chat.channel`, say.
        let typeName: String
        let body: JSON

        /// Its name, title or subject, as people know it.
        var name: String? {
            guard case .object(let fields) = body else { return nil }
            for key in ["name", "title", "subject"] {
                if case .string(let text)? = fields[key], !text.isEmpty { return text }
            }
            return nil
        }
    }
    struct Place: Decodable, Equatable {
        let name: String
    }
    struct Picture: Decodable, Equatable {
        let key: String
        let width: Int
        let height: Int
    }
    /// `object`, `external`, or one of the kinds with nothing to show.
    let kind: String
    /// For something in the org: what it is, and where.
    let object: Thing?
    let place: Place?
    /// For a page outside.
    let url: String?
    let siteName: String?
    let title: String?
    let description: String?
    let image: Picture?
}
