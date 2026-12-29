import Foundation

/// The rules of Docs' browser that do not depend on how it looks (decisions 0094, 0112,
/// 0115): what a place shows of its items, in what order, and how each is worded.
enum DocsRules {
    /// How a place's items are laid out.
    enum Layout: String, CaseIterable {
        case icons, list, columns
    }

    /// Which of a place's items are shown.
    enum Filter: String, CaseIterable {
        case all, mine, week
    }

    /// What a list is ordered by.
    enum Order: String {
        case name, modified, size, kind
    }

    /// The items a filter and the words typed let through.
    static func filtered(_ items: [DocsItem], by filter: Filter, search: String, me: String, now: Date = .now) -> [DocsItem] {
        let words = search.trimmed.lowercased()
        return items.filter { item in
            switch filter {
            case .all: break
            case .mine: guard item.owner == me else { return false }
            case .week: guard item.modified > now.addingTimeInterval(-7 * 86400) else { return false }
            }
            return words.isEmpty || item.name.lowercased().contains(words)
        }
    }

    /// Items in an order, folders always first.
    static func sorted(_ items: [DocsItem], by order: Order, ascending: Bool) -> [DocsItem] {
        func before(_ a: DocsItem, _ b: DocsItem) -> Bool {
            if a.isFolder != b.isFolder { return a.isFolder }
            let byName = a.name.localizedStandardCompare(b.name)
            let result: ComparisonResult
            switch order {
            case .name: result = byName
            case .modified: result = a.modified == b.modified ? byName : (a.modified < b.modified ? .orderedAscending : .orderedDescending)
            case .size: result = (a.size ?? 0) == (b.size ?? 0) ? byName : ((a.size ?? 0) < (b.size ?? 0) ? .orderedAscending : .orderedDescending)
            case .kind:
                let kinds = DocsWords.kind(of: a).localizedStandardCompare(DocsWords.kind(of: b))
                result = kinds == .orderedSame ? byName : kinds
            }
            return ascending ? result == .orderedAscending : result == .orderedDescending
        }
        return items.sorted(by: before)
    }

    /// The new files this device is uploading into a folder, to show there at once until
    /// they arrive. New versions and attachments are left out: their file is shown already.
    static func uploading(into folder: String, _ uploads: [DocsUpload]) -> [DocsUpload] {
        uploads.filter { $0.parent == folder && $0.file == nil && $0.attachment == nil }
    }

    /// A name not yet taken in a folder: "Untitled", then "Untitled 2", and so on.
    static func freeName(_ wanted: String, among taken: [String]) -> String {
        let names = Set(taken.map { $0.lowercased() })
        guard names.contains(wanted.lowercased()) else { return wanted }
        var number = 2
        while names.contains("\(wanted) \(number)".lowercased()) { number += 1 }
        return "\(wanted) \(number)"
    }

    /// How a file is edited in Docs itself, if it is (decision 0115): `markdown` or `plain`.
    static func textFormat(name: String, mediaType: String?) -> String? {
        let type = (mediaType ?? "").split(separator: ";").first.map { String($0).trimmed.lowercased() } ?? ""
        let ending = name.split(separator: ".").count > 1 ? (name.split(separator: ".").last.map { $0.lowercased() } ?? "") : ""
        if type == "text/markdown" || type == "text/x-markdown" || ending == "md" || ending == "markdown" { return "markdown" }
        if type == "text/plain" || ending == "txt" { return "plain" }
        return nil
    }

    /// Someone who can reach an item, by a grant the app shows.
    struct AccessEntry: Identifiable, Equatable {
        let grant: DocsGrant.Grant
        /// The role, without the model's prefix: `viewer`.
        let role: String
        /// Whether the grant is on the item itself, where it can be changed and taken back.
        let direct: Bool
        let group: Bool

        var id: String { grant.id }
    }

    /// Who has access to an object, from its grants: one whose role the app does not show is
    /// left out. A grant on a container above it is told from one on the object itself.
    static func access(_ grants: [DocsGrant], on object: String, groups: [String: DirectoryGroup]) -> [AccessEntry] {
        grants.compactMap { grant in
            guard let role = DocsRole.shown(grant.grant.role) else { return nil }
            return AccessEntry(grant: grant.grant, role: role, direct: grant.grant.object == object, group: groups[grant.grant.principal] != nil)
        }
    }

    /// Someone an item can be shared with: a person or a group.
    struct Candidate: Identifiable, Equatable {
        let id: String
        let name: String
        let group: Bool
        /// What choosing them writes in the field: their name, marked with characters that
        /// do not show when another has the same name, so that each is told apart.
        let completion: String
    }

    /// The people still in the org and its groups, by name, without those who have a grant
    /// on the item already.
    static func candidates(people: [Person], groups: [DirectoryGroup], taken: Set<String>) -> [Candidate] {
        let all = people.filter(\.active).map { ($0.id, $0.name, false) } + groups.map { ($0.id, $0.name, true) }
        var seen: [String: Int] = [:]
        return all
            .filter { !taken.contains($0.0) }
            .sorted { $0.1.localizedStandardCompare($1.1) == .orderedAscending }
            .map { id, name, group in
                let count = seen[name.lowercased(), default: 0]
                seen[name.lowercased()] = count + 1
                return Candidate(id: id, name: name, group: group, completion: name + String(repeating: "\u{200B}", count: count))
            }
    }

    /// The candidates whose names hold what is typed: a few, the ones that begin with it first.
    static func suggestions(for typed: String, among candidates: [Candidate], most: Int = 6) -> [Candidate] {
        let words = typed.trimmed.lowercased()
        guard !words.isEmpty, chosen(typed, among: candidates) == nil || candidates.filter({ $0.name.lowercased() == words }).count > 1 else { return [] }
        let found = candidates.filter { $0.name.lowercased().contains(words) }
        return Array((found.filter { $0.name.lowercased().hasPrefix(words) } + found.filter { !$0.name.lowercased().hasPrefix(words) }).prefix(most))
    }

    /// The candidate that what is typed names: one chosen from the suggestions, or the only
    /// one with the name.
    static func chosen(_ typed: String, among candidates: [Candidate]) -> Candidate? {
        if let exact = candidates.first(where: { $0.completion == typed }) { return exact }
        let words = typed.replacingOccurrences(of: "\u{200B}", with: "").trimmed.lowercased()
        let named = candidates.filter { $0.name.lowercased() == words }
        return named.count == 1 ? named.first : nil
    }

    /// The folders something can be moved into, as rows of a tree: the user's own files and
    /// each space with its folders. A folder cannot go into itself or what it holds, so those
    /// are left out; templates are a space's own and are not offered.
    struct Destination: Identifiable, Equatable {
        let id: String
        let name: String
        let kind: String
        let depth: Int
    }

    static func destinations(in roots: [DocsFolderNode], moving item: String) -> [Destination] {
        func rows(_ nodes: [DocsFolderNode], depth: Int) -> [Destination] {
            nodes.flatMap { node -> [Destination] in
                guard node.id != item, node.kind != "templates" else { return [] }
                return [Destination(id: node.id, name: DocsWords.name(of: node), kind: node.kind, depth: depth)] + rows(node.children, depth: depth + 1)
            }
        }
        return rows(roots, depth: 0)
    }

    /// Whether an item dragged from its folder can be dropped in another: not on itself or
    /// where it is, and, as Move offers, not in what it holds or in a space's templates.
    static func canDrop(_ item: String, from parent: String?, into target: String, roots: [DocsFolderNode]) -> Bool {
        guard target != item, target != parent else { return false }
        // A folder the tree does not hold is the server's to judge.
        guard let way = path(to: target, in: roots) else { return true }
        return !way.contains { $0.id == item || $0.kind == "templates" }
    }

    /// The folder in a tree with an id, and the nodes above it, outermost first.
    static func path(to id: String, in nodes: [DocsFolderNode]) -> [DocsFolderNode]? {
        for node in nodes {
            if node.id == id { return [node] }
            if let below = path(to: id, in: node.children) { return [node] + below }
        }
        return nil
    }
}

/// How Docs words what the core tells it.
enum DocsWords {
    /// Why something was not moved: the folder takes nothing new from the user, or the
    /// item is not theirs to move.
    static func cannotMove(_ item: String?, into folder: String?, adds: Bool) -> String {
        if !adds {
            return folder.map { String(localized: "You can’t add to “\($0)”.") } ?? String(localized: "You can’t add to that folder.")
        }
        return item.map { String(localized: "You can’t move “\($0)”. Only whoever made it, or someone who manages it, can move it.") }
            ?? String(localized: "You can’t move that. Only whoever made it, or someone who manages it, can move it.")
    }

    /// What a tree's node is called: My files and Templates are the app's to name.
    static func name(of node: DocsFolderNode) -> String {
        name(node.name, kind: node.kind)
    }

    static func name(of entry: DocsPathEntry) -> String {
        name(entry.name, kind: entry.kind)
    }

    private static func name(_ name: String, kind: String) -> String {
        switch kind {
        case "myFiles": String(localized: "My files")
        case "templates": String(localized: "Templates")
        default: name
        }
    }

    static func title(of place: DocsPlace, listing: DocsListing) -> String {
        switch place {
        case .recent: String(localized: "Recent")
        case .starred: String(localized: "Starred")
        case .shared: String(localized: "Shared with me")
        case .folder: listing.path.last.map(name(of:)) ?? ""
        }
    }

    /// What an item is, in a word or two.
    static func kind(of item: DocsItem) -> String {
        if item.isFolder { return String(localized: "Folder") }
        if item.isDocument { return String(localized: "Document") }
        return kind(mediaType: item.mediaType, name: item.name)
    }

    static func kind(mediaType: String?, name: String) -> String {
        let type = mediaType ?? ""
        let ending = name.split(separator: ".").count > 1 ? (name.split(separator: ".").last.map { $0.uppercased() } ?? "") : ""
        if type == "application/pdf" { return "PDF" }
        if type == "image/png" { return "PNG" }
        if type.hasPrefix("image/") { return String(localized: "Image") }
        if type.hasPrefix("video/") { return String(localized: "Video") }
        if type.hasPrefix("audio/") { return String(localized: "Audio") }
        if type.contains("wordprocessingml") || type == "application/msword" { return "Word" }
        if type.contains("spreadsheetml") || type == "application/vnd.ms-excel" { return String(localized: "Spreadsheet") }
        if type.contains("presentationml") || type == "application/vnd.ms-powerpoint" { return String(localized: "Presentation") }
        if ["AFPUB", "AFDESIGN", "AFPHOTO"].contains(ending) { return "Affinity" }
        return ending.isEmpty || ending.count > 5 ? String(localized: "File") : ending
    }

    /// Under an item's name: how much a folder holds, or who has a file checked out.
    static func note(of item: DocsItem, names: (String) -> String, me: String) -> String {
        if let checkOut = item.checkOut {
            return checkOut.by == me ? String(localized: "Checked out by you") : String(localized: "Checked out by \(names(checkOut.by))")
        }
        if let items = item.items, item.isFolder {
            return String(localized: "\(items) items")
        }
        return ""
    }

    static func access(_ access: DocsItem.Access) -> String {
        switch access {
        case .space(let name): name
        case .mine: String(localized: "Only you")
        case .shared: String(localized: "Shared")
        case .restricted: String(localized: "Restricted")
        }
    }

    static func size(_ bytes: Int?) -> String {
        bytes.map { ByteCountFormatter.string(fromByteCount: Int64($0), countStyle: .file) } ?? "—"
    }

    static func role(_ role: String) -> String {
        switch role {
        case "viewer": String(localized: "Viewer")
        case "commenter": String(localized: "Commenter")
        case "contributor": String(localized: "Contributor")
        case "editor": String(localized: "Editor")
        case "manager": String(localized: "Manager")
        case "owner": String(localized: "Owner")
        default: role
        }
    }

    /// Where a grant comes from: on the object itself, by whom and until when, or from a
    /// container above it.
    static func source(of grant: DocsGrant.Grant, on object: String, names: (String) -> String, container: (String) -> (name: String, space: Bool)?) -> String {
        if grant.object == object {
            let by = names(grant.grantedBy)
            if let until = grant.expiresAt {
                return String(localized: "Shared by \(by) until \(until.formatted(.dateTime.month(.abbreviated).day()))")
            }
            return String(localized: "Shared by \(by)")
        }
        guard let from = container(grant.object) else { return String(localized: "From a folder above") }
        return from.space ? String(localized: "From the space \(from.name)") : String(localized: "From the folder \(from.name)")
    }

    static func layout(_ layout: DocsRules.Layout) -> String {
        switch layout {
        case .icons: String(localized: "Icons")
        case .list: String(localized: "List")
        case .columns: String(localized: "Columns")
        }
    }

    static func starter(_ starter: String) -> String {
        switch starter {
        case "meeting-notes": String(localized: "Meeting notes")
        case "project-brief": String(localized: "Project brief")
        case "spec": String(localized: "Specification")
        default: starter
        }
    }
}
