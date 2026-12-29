import Foundation

/// What opening a document gives its window: its number among the document's viewers, what
/// the user may do if the server has said, and the document as one update, in base64.
struct DocumentOpened: Decodable {
    let viewer: Int
    let access: String?
    let state: String
}

/// A comment on a document.
struct DocumentComment: Decodable, Equatable, Identifiable {
    let id: String
    let author: String
    let text: String
    let at: Date
}

/// A thread of comments on some of a document's words.
struct DocumentThread: Decodable, Equatable, Identifiable {
    let id: String
    /// The words as they were when the thread began.
    let quote: String?
    /// The words as they are now; none once they are gone from the document.
    let words: String?
    let resolved: Bool
    let comments: [DocumentComment]
}

/// One of a document's versions.
struct DocumentVersion: Decodable, Equatable, Identifiable {
    let version: Int
    let at: Date
    let editors: [String]
    /// What shows the document as it was, in base64.
    let snapshot: String
    let name: String?

    var id: Int { version }
}

/// Who is reading a document, and where their cursors are.
struct DocumentPresence: Decodable, Equatable {
    struct Cursor: Decodable, Equatable {
        let user: String
        /// Positions relative to the document's content, in base64; empty for none.
        let anchor: String
        let head: String
    }

    let cursors: [Cursor]
}

/// What is in force where the selection is, as the page tells it.
struct DocumentPageState: Decodable, Equatable {
    var bold = false
    var italic = false
    var underline = false
    var strike = false
    var link: String?
    var bulletList = false
    var orderedList = false
    /// 0 for body text, or a heading's level.
    var heading = 0
    var table = false
    var canUndo = false
    var canRedo = false
    /// Whether words are selected: what a comment can be about.
    var selected = false
}

/// A suggestion as the document's words show it.
struct DocumentSuggestion: Decodable, Equatable, Identifiable {
    let id: String
    let by: String
    /// When it was made, in milliseconds since 1970.
    let at: Double?
    let inserted: String?
    let deleted: String?
}

/// A comment or a suggestion, where the words carry it.
struct DocumentNote: Decodable, Equatable {
    /// `comment` or `suggestion`.
    let kind: String
    let id: String
}

/// The rules of a document's window that do not depend on how it looks (decisions 0108, 0114).
enum DocumentRules {
    enum Access: String {
        case edit, comment, view
    }

    enum Mode: String, CaseIterable {
        case editing, suggesting
    }

    /// What the person may do: nothing once they can no longer see it; else as the server
    /// said; else, offline, as their verbs say.
    static func access(server: String?, verbs: Set<String>?, ended: Bool) -> Access {
        if ended { return .view }
        if let server, let said = Access(rawValue: server) { return said }
        guard let verbs else { return .edit }
        if verbs.contains("edit") { return .edit }
        return verbs.contains("comment") ? .comment : .view
    }

    /// How the words are changed: someone who may only comment always suggests.
    static func mode(_ chosen: Mode, access: Access) -> Mode {
        access == .comment ? .suggesting : chosen
    }

    /// One thing in the panel of comments.
    enum Item: Equatable, Identifiable {
        case thread(DocumentThread, orphaned: Bool)
        case suggestion(DocumentSuggestion)

        var id: String {
            switch self {
            case .thread(let thread, _): "thread-\(thread.id)"
            case .suggestion(let suggestion): "suggestion-\(suggestion.id)"
            }
        }
    }

    /// The panel's items: the comments and suggestions in the order of the words, then the
    /// threads whose words are gone. The thread being written is left out: it has a card of
    /// its own.
    static func items(order: [DocumentNote], suggestions: [DocumentSuggestion], threads: [DocumentThread], draft: String?) -> [Item] {
        let byID = Dictionary(threads.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        let suggested = Dictionary(suggestions.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        var shown: Set<String> = []
        var items: [Item] = []
        for note in order {
            if note.kind == "comment" {
                guard let thread = byID[note.id], shown.insert(thread.id).inserted else { continue }
                items.append(.thread(thread, orphaned: false))
            } else if let suggestion = suggested[note.id] {
                items.append(.suggestion(suggestion))
            }
        }
        for thread in threads where !shown.contains(thread.id) && thread.id != draft {
            items.append(.thread(thread, orphaned: true))
        }
        return items
    }

    /// The items that show: resolved threads only when asked for, or when chosen.
    static func shown(_ items: [Item], resolved: Bool, active: String?) -> [Item] {
        items.filter { item in
            guard case .thread(let thread, _) = item, thread.resolved else { return true }
            return resolved || thread.id == active
        }
    }

    static func resolvedCount(_ items: [Item]) -> Int {
        items.count { if case .thread(let thread, _) = $0 { thread.resolved } else { false } }
    }

    /// Everyone else whose cursor is in the document, each once, in the order they came.
    static func others(_ presence: DocumentPresence?, me: String) -> [String] {
        var seen: Set<String> = [me]
        return (presence?.cursors ?? []).map(\.user).filter { seen.insert($0).inserted }
    }

    /// The cursors to draw: other people's, where they have one.
    static func cursors(_ presence: DocumentPresence?, me: String) -> [DocumentPresence.Cursor] {
        (presence?.cursors ?? []).filter { $0.user != me && !$0.anchor.isEmpty }
    }

    /// The files among those dropped that a document shows as pictures (decision 0111).
    static func pictures(among urls: [URL]) -> [URL] {
        urls.filter { $0.isFileURL && ["png", "jpg", "jpeg", "gif", "webp"].contains($0.pathExtension.lowercased()) }
    }

    /// Whether a link the words hold may be opened outside the app.
    static func opensOutside(_ link: String) -> URL? {
        guard let url = URL(string: link), let scheme = url.scheme?.lowercased(), ["http", "https", "mailto"].contains(scheme) else { return nil }
        return url
    }

    /// What is typed for a link, as an address: a bare `example.com` is the web's.
    static func address(_ typed: String) -> String? {
        let text = typed.trimmed
        guard !text.isEmpty, !text.contains(" ") else { return nil }
        if let scheme = URL(string: text)?.scheme?.lowercased() {
            return ["http", "https", "mailto"].contains(scheme) ? text : nil
        }
        return text.contains("@") && !text.contains("/") ? "mailto:\(text)" : "https://\(text)"
    }
}

/// How a document's window words what it shows.
enum DocumentWords {
    /// Under the title: who it is by, and when it last changed.
    static func byline(owner: String, modified: Date, now: Date = .now) -> String {
        let formatter = RelativeDateTimeFormatter()
        formatter.unitsStyle = .full
        // A change in this minute reads as "now", never as a time to come.
        let when = now.timeIntervalSince(modified) < 60 ? String(localized: "just now") : formatter.localizedString(for: modified, relativeTo: now)
        return String(localized: "\(owner) · edited \(when)")
    }

    /// Under a file's name: who it is by, what it is, and when it last changed.
    static func fileByline(owner: String, plain: Bool, modified: Date, now: Date = .now) -> String {
        let formatter = RelativeDateTimeFormatter()
        formatter.unitsStyle = .full
        let when = now.timeIntervalSince(modified) < 60 ? String(localized: "just now") : formatter.localizedString(for: modified, relativeTo: now)
        return plain ? String(localized: "\(owner) · Text file · saved \(when)") : String(localized: "\(owner) · Markdown file · saved \(when)")
    }

    static func suggestion(_ suggestion: DocumentSuggestion) -> String {
        switch (suggestion.deleted, suggestion.inserted) {
        case (let deleted?, let inserted?): String(localized: "Replace “\(deleted)” with “\(inserted)”")
        case (nil, let inserted?): String(localized: "Add “\(inserted)”")
        case (let deleted?, nil): String(localized: "Delete “\(deleted)”")
        case (nil, nil): ""
        }
    }

    /// A version's name: the newest is the document as it is; another has the name it was
    /// given, or when it was kept.
    static func version(_ version: DocumentVersion, newest: Bool) -> String {
        if newest { return String(localized: "Current version") }
        return version.name ?? when(version.at)
    }

    /// Under a version's name: when it was kept, where its name does not say, and by whom.
    static func detail(of version: DocumentVersion, newest: Bool, names: (String) -> String) -> String {
        let editors = version.editors.map(names).joined(separator: ", ")
        if newest || version.name == nil { return editors }
        return editors.isEmpty ? when(version.at) : "\(when(version.at)) · \(editors)"
    }

    static func when(_ date: Date) -> String {
        date.formatted(.dateTime.month(.abbreviated).day().hour().minute())
    }

    static func heading(_ level: Int) -> String {
        switch level {
        case 1: String(localized: "Title")
        case 2: String(localized: "Heading")
        case 3: String(localized: "Subheading")
        default: String(localized: "Body")
        }
    }
}
