import Foundation

/// What Search asks of the core and how it words what comes back, apart from the core
/// (spec 8.6; decisions 0035, 0078, 0113).
enum SearchRules {
    /// The types Search knows by name, as the model stores them: a stored name keeps the
    /// code's first name.
    enum Types {
        static let space = "coldline.space"
        static let channel = "coldline.chat.channel"
        static let direct = "coldline.chat.direct"
        static let message = "coldline.chat.message"
        static let mailbox = "coldline.mail.mailbox"
        static let mail = "coldline.mail.item"
        static let file = "coldline.files.file"
        static let folder = "coldline.files.folder"
        static let myFiles = "coldline.files.my_files"
        static let templates = "coldline.docs.templates"
        static let document = "coldline.docs.document"
        static let issueList = "coldline.issues.list"
        static let issue = "coldline.issues.issue"
        static let issueComment = "coldline.issues.comment"
    }

    /// A search: its words and filters, as the core takes them. Dates are RFC 3339, as kept
    /// in a saved search.
    struct Query: Codable, Equatable, Hashable {
        var text = ""
        var types: [String] = []
        var within: String?
        var author: String?
        var modifiedFrom: String?
        var modifiedTo: String?
        var hasAttachment = false
        var states: [String] = []
        var includeTrashed = false
        var order = Order.relevance

        enum Order: String, Codable, Hashable {
            case relevance, newest
        }

        init() {}

        init(text: String) {
            self.text = text
        }

        init(from decoder: Decoder) throws {
            let found = try decoder.container(keyedBy: CodingKeys.self)
            text = try found.decodeIfPresent(String.self, forKey: .text) ?? ""
            types = try found.decodeIfPresent([String].self, forKey: .types) ?? []
            within = try found.decodeIfPresent(String.self, forKey: .within)
            author = try found.decodeIfPresent(String.self, forKey: .author)
            modifiedFrom = try found.decodeIfPresent(String.self, forKey: .modifiedFrom)
            modifiedTo = try found.decodeIfPresent(String.self, forKey: .modifiedTo)
            hasAttachment = try found.decodeIfPresent(Bool.self, forKey: .hasAttachment) ?? false
            states = try found.decodeIfPresent([String].self, forKey: .states) ?? []
            includeTrashed = try found.decodeIfPresent(Bool.self, forKey: .includeTrashed) ?? false
            order = try found.decodeIfPresent(Order.self, forKey: .order) ?? .relevance
        }

        /// No words and no filter: nothing to ask. The order is not a filter.
        var isEmpty: Bool {
            text.trimmed.isEmpty && !filtered
        }

        /// Whether any filter narrows it.
        var filtered: Bool {
            !types.isEmpty || within != nil || author != nil || modifiedFrom != nil || modifiedTo != nil || hasAttachment || !states.isEmpty || includeTrashed
        }

        /// The same words, with no filter.
        var unfiltered: Query {
            var query = Query(text: text)
            query.order = order
            return query
        }

        /// As the core takes it.
        var asked: [String: Any] {
            var asked: [String: Any] = [
                "text": text.trimmed, "types": types, "hasAttachment": hasAttachment,
                "states": states, "includeTrashed": includeTrashed, "order": order.rawValue,
            ]
            asked["within"] = within
            asked["author"] = author
            asked["modifiedFrom"] = modifiedFrom
            asked["modifiedTo"] = modifiedTo
            return asked
        }
    }

    /// A page of what was found.
    struct Page: Decodable, Equatable {
        var hits: [Hit] = []
        var next: Int?
    }

    /// One thing found: an object the person can view, as it is now on the server.
    struct Hit: Decodable, Equatable, Identifiable {
        struct Part: Decodable, Equatable {
            let text: String
            let highlighted: Bool
        }

        let id: String
        let typeName: String
        let parent: String?
        /// What it is in, from the org down.
        let path: [String]
        let title: String?
        /// Where its words matched; none if only its title did.
        let snippet: [Part]
        /// `live` or `trashed`.
        let state: String
        let createdBy: String
        let modifiedAt: Date
    }

    /// A saved search (decision 0035).
    struct Saved: Decodable, Equatable, Identifiable {
        let id: String
        let name: String
        let query: Query
        /// A change to it is still on its way to the server.
        let pending: Bool
    }

    /// One of the containers the person can see, from the directory.
    struct Place: Decodable, Equatable, Identifiable {
        let id: String
        let parent: String?
        let typeName: String
        let name: String
    }

    /// What the app knows of the places a result is in: the directory's containers, and Chat's
    /// conversations, which name direct ones by who is in them.
    struct Places {
        var containers: [String: Place] = [:]
        /// A conversation's title, and whether it is a direct one.
        var conversation: (String) -> (title: String, direct: Bool)? = { _ in nil }

        /// What to call a place, as the person knows it: a channel with its #.
        func name(of id: String) -> String? {
            if let place = containers[id] {
                // The org's root is where everything is: it goes without saying.
                guard place.parent != nil else { return nil }
                return place.typeName == Types.channel ? "#\(place.name)" : place.name
            }
            if let conversation = conversation(id) {
                return conversation.direct ? String(localized: "Direct message with \(conversation.title)") : "#\(conversation.title)"
            }
            return nil
        }
    }

    // MARK: Kinds of thing

    /// The kinds of thing Search finds, each the types it means.
    enum Kind: String, CaseIterable, Identifiable {
        case any, messages, mail, channels, documents, files, issues, spaces

        var id: String { rawValue }

        var types: [String] {
            switch self {
            case .any: []
            case .messages: [Types.message]
            case .mail: [Types.mail]
            case .channels: [Types.channel]
            case .documents: [Types.document]
            case .files: [Types.file]
            case .issues: [Types.issue, Types.issueComment]
            case .spaces: [Types.space]
            }
        }

        var title: String {
            switch self {
            case .any: String(localized: "Any")
            case .messages: String(localized: "Messages")
            case .mail: String(localized: "Mail")
            case .channels: String(localized: "Channels")
            case .documents: String(localized: "Documents")
            case .files: String(localized: "Files")
            case .issues: String(localized: "Issues")
            case .spaces: String(localized: "Spaces")
            }
        }

        /// The kind whose types these are, whatever their order; none for a set no kind has.
        static func of(_ types: [String]) -> Kind? {
            allCases.first { Set($0.types) == Set(types) && $0.types.count == types.count }
        }
    }

    /// A channel's states, which only channels are searched by.
    static let channelStates = ["active", "archived"]

    static func stateTitle(_ state: String) -> String {
        switch state {
        case "active": String(localized: "Active")
        case "archived": String(localized: "Archived")
        default: state
        }
    }

    // MARK: When

    /// How long ago a change may have been: back from now, or dates chosen by hand.
    enum Period: String, CaseIterable, Identifiable {
        case any, today, week, month, year, chosen

        var id: String { rawValue }

        var title: String {
            switch self {
            case .any: String(localized: "Any Time")
            case .today: String(localized: "Today")
            case .week: String(localized: "Past Week")
            case .month: String(localized: "Past Month")
            case .year: String(localized: "Past Year")
            case .chosen: String(localized: "Chosen Dates")
            }
        }

        /// When it begins, for one that runs to now.
        func start(now: Date, calendar: Calendar = .current) -> Date? {
            switch self {
            case .any, .chosen: nil
            case .today: calendar.startOfDay(for: now)
            case .week: calendar.date(byAdding: .day, value: -7, to: now)
            case .month: calendar.date(byAdding: .month, value: -1, to: now)
            case .year: calendar.date(byAdding: .year, value: -1, to: now)
            }
        }
    }

    /// A moment as the core takes it.
    static func stamp(_ date: Date) -> String {
        date.formatted(.iso8601)
    }

    static func date(_ stamp: String?) -> Date? {
        stamp.flatMap { try? Date($0, strategy: .iso8601) }
    }

    // MARK: Results

    /// The app that shows a type.
    static func app(of type: String) -> ScribantApp {
        switch type {
        case Types.channel, Types.direct, Types.message: .chat
        case Types.mailbox, Types.mail: .mail
        case Types.space, Types.folder, Types.myFiles, Types.templates, Types.document, Types.file: .docs
        case Types.issueList, Types.issue, Types.issueComment: .issues
        default: .search
        }
    }

    /// What a type is called, alone: "Channel", "Document".
    static func word(for type: String?) -> String {
        switch type {
        case Types.space: String(localized: "Space")
        case Types.channel: String(localized: "Channel")
        case Types.direct: String(localized: "Conversation")
        case Types.message: String(localized: "Message")
        case Types.mailbox: String(localized: "Mailbox")
        case Types.mail: String(localized: "Mail")
        case Types.file: String(localized: "File")
        case Types.folder: String(localized: "Folder")
        case Types.myFiles: String(localized: "My Files")
        case Types.templates: String(localized: "Templates")
        case Types.document: String(localized: "Document")
        case Types.issueList: String(localized: "Issue List")
        case Types.issue: String(localized: "Issue")
        case Types.issueComment: String(localized: "Comment")
        default: String(localized: "Item")
        }
    }

    /// A picture for a type, beside its name.
    static func symbol(for type: String?) -> String {
        switch type {
        case Types.space: "square.grid.2x2.fill"
        case Types.channel: "number"
        case Types.direct: "person.2.fill"
        case Types.message, Types.issueComment: "text.bubble.fill"
        case Types.mailbox: "tray.fill"
        case Types.mail: "envelope.fill"
        case Types.folder, Types.myFiles, Types.templates: "folder.fill"
        case Types.document: "doc.text.fill"
        case Types.issueList: "list.bullet"
        case Types.issue: "ladybug.fill"
        default: "doc.fill"
        }
    }

    /// What it is in, outermost first, by id: its ancestors, then its container.
    static func above(_ hit: Hit) -> [String] {
        guard let parent = hit.parent, hit.path.last != parent else { return hit.path }
        return hit.path + [parent]
    }

    /// The conversation a message is in: the innermost conversation above it.
    static func conversation(of hit: Hit, in places: Places) -> String? {
        above(hit).reversed().first { places.conversation($0) != nil || places.containers[$0]?.typeName == Types.channel }
    }

    /// What a result is called: its title; a message, by who said it and where.
    static func title(of hit: Hit, places: Places, name: (String) -> String) -> String {
        if hit.typeName == Types.message {
            let author = name(hit.createdBy)
            guard let conversation = conversation(of: hit, in: places), let found = places.conversation(conversation), !found.direct,
                  let channel = places.name(of: conversation) else { return author }
            return String(localized: "\(author) in \(channel)")
        }
        if let title = hit.title?.trimmed, !title.isEmpty {
            return hit.typeName == Types.channel ? "#\(title)" : title
        }
        return String(localized: "Untitled")
    }

    /// Where a result is, as the person knows the places above it: "Harbor › #engineering".
    /// Where none is known, the app it is in.
    static func place(of hit: Hit, places: Places) -> String {
        let names = above(hit).compactMap(places.name(of:))
        return names.isEmpty ? app(of: hit.typeName).title : names.joined(separator: " › ")
    }

    /// When a result last changed, as briefly as is clear: the time today, then the day.
    static func when(_ date: Date, now: Date = .now, calendar: Calendar = .current) -> String {
        if calendar.isDate(date, inSameDayAs: now) {
            return date.formatted(date: .omitted, time: .shortened)
        }
        if let yesterday = calendar.date(byAdding: .day, value: -1, to: now), calendar.isDate(date, inSameDayAs: yesterday) {
            return String(localized: "Yesterday")
        }
        if calendar.component(.year, from: date) == calendar.component(.year, from: now) {
            return date.formatted(.dateTime.month(.abbreviated).day())
        }
        return date.formatted(.dateTime.month(.abbreviated).day().year())
    }

    /// How many were found, saying when there are more than these.
    static func count(_ found: Int, more: Bool) -> String {
        if more { return String(localized: "More than \(found) results") }
        return String(localized: "\(found) results")
    }

    /// A search in a few words, for the recent and saved lists: its words, then its filters.
    static func describe(_ query: Query, places: Places, name: (String) -> String) -> String {
        var parts: [String] = []
        if !query.text.trimmed.isEmpty { parts.append(query.text.trimmed) }
        if let kind = Kind.of(query.types), kind != .any { parts.append(kind.title) }
        if let within = query.within { parts.append(String(localized: "in \(places.name(of: within) ?? String(localized: "a place"))")) }
        if let author = query.author { parts.append(String(localized: "from \(name(author))")) }
        if query.modifiedFrom != nil || query.modifiedTo != nil { parts.append(String(localized: "by date")) }
        if query.hasAttachment { parts.append(String(localized: "with attachments")) }
        if query.includeTrashed { parts.append(String(localized: "with the trash")) }
        return parts.isEmpty ? String(localized: "Everything") : parts.joined(separator: " · ")
    }
}

/// What Go To offers for some words: places, people, saved searches, then what the server
/// found by its title (spec 8.6; decision 0035).
enum GoToRules {
    /// One of the core's entries.
    struct Item: Decodable, Equatable, Identifiable {
        enum Kind: String, Decodable {
            case container, person, savedSearch, object
        }

        let kind: Kind
        let id: String
        let name: String
        let typeName: String?
        let parent: String?
    }

    /// A group of entries under a heading.
    struct Section: Equatable, Identifiable {
        let title: String
        let items: [Item]

        var id: String { title }
    }

    /// The entries, grouped as they come: each group in the core's order.
    static func sections(_ items: [Item]) -> [Section] {
        let groups: [(Item.Kind, String)] = [
            (.container, String(localized: "Places")),
            (.person, String(localized: "People")),
            (.savedSearch, String(localized: "Saved Searches")),
            (.object, String(localized: "Found on the Server")),
        ]
        return groups.compactMap { kind, title in
            let found = items.filter { $0.kind == kind }
            return found.isEmpty ? nil : Section(title: title, items: found)
        }
    }

    /// What an entry is called: a channel with its #.
    static func name(of item: Item) -> String {
        let name = item.name.trimmed.isEmpty ? String(localized: "Untitled") : item.name
        return item.typeName == SearchRules.Types.channel ? "#\(name)" : name
    }

    /// What is said beside an entry: what it is, and where.
    static func detail(of item: Item, places: SearchRules.Places, saved: [SearchRules.Saved], name: (String) -> String) -> String {
        switch item.kind {
        case .person:
            return ""
        case .savedSearch:
            return saved.first { $0.id == item.id }.map { SearchRules.describe($0.query, places: places, name: name) } ?? ""
        case .container, .object:
            let word = SearchRules.word(for: item.typeName)
            guard let parent = item.parent, let place = places.name(of: parent) else { return word }
            return String(localized: "\(word) in \(place)")
        }
    }
}
