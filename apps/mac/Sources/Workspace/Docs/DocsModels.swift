import Foundation

/// A space, a folder, the user's own files or a space's templates, in the sidebar's tree.
struct DocsFolderNode: Decodable, Equatable, Identifiable {
    let id: String
    /// Empty for My files and Templates, which the app names.
    let name: String
    /// `space`, `folder`, `myFiles` or `templates`.
    let kind: String
    /// Its folders, by name, and for a space its templates last.
    let children: [DocsFolderNode]
    let pending: Bool
}

struct DocsNavigation: Decodable, Equatable {
    /// The user's own files, once they are made.
    var myFiles: DocsFolderNode?
    var spaces: [DocsFolderNode] = []
}

/// What Docs' browser shows: one of its lists, or a folder.
enum DocsPlace: Hashable, Codable {
    case recent, starred, shared
    case folder(String)

    /// As the core's query names it.
    var query: [String: Any] {
        switch self {
        case .recent: ["kind": "recent"]
        case .starred: ["kind": "starred"]
        case .shared: ["kind": "shared"]
        case .folder(let id): ["kind": "folder", "id": id]
        }
    }

    var folder: String? {
        if case .folder(let id) = self { return id }
        return nil
    }
}

/// One container above a place.
struct DocsPathEntry: Decodable, Equatable, Identifiable {
    let id: String
    let name: String
    /// `space`, `folder`, `myFiles` or `templates`.
    let kind: String
}

/// A folder, a document or a file, as the browser lists it.
struct DocsItem: Decodable, Equatable, Identifiable {
    /// Who can reach it, in a word.
    enum Access: Decodable, Equatable {
        /// Everyone in the space, by its name.
        case space(String)
        case mine, restricted, shared

        private enum Keys: String, CodingKey {
            case kind, name
        }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: Keys.self)
            switch try container.decode(String.self, forKey: .kind) {
            case "space": self = .space(try container.decodeIfPresent(String.self, forKey: .name) ?? "")
            case "mine": self = .mine
            case "shared": self = .shared
            default: self = .restricted
            }
        }
    }

    /// Who has a file checked out, and since when.
    struct CheckOut: Decodable, Equatable {
        let by: String
        let at: Date
    }

    let id: String
    let parent: String?
    /// Its name: a document's title.
    let name: String
    /// `folder`, `doc` or `file`.
    let kind: String
    let mediaType: String?
    let size: Int?
    /// How many items a folder holds.
    let items: Int?
    let fileVersion: Int?
    let thumbnail: Bool
    let owner: String
    let created: Date
    let modified: Date
    let access: Access
    let checkOut: CheckOut?
    let starred: Bool
    let pending: Bool

    var isFolder: Bool { kind == "folder" }
    var isDocument: Bool { kind == "doc" }
    var isFile: Bool { kind == "file" }
}

struct DocsListing: Decodable, Equatable {
    /// The containers above a folder, outermost first; empty for a list.
    var path: [DocsPathEntry] = []
    var items: [DocsItem] = []
}

/// A file on its way to the server.
struct DocsUpload: Decodable, Equatable, Identifiable {
    let id: String
    let name: String
    let mediaType: String
    let size: Int
    let sent: Int
    /// The container a new file goes in.
    let parent: String?
    /// The file it is a new version of.
    let file: String?
    let attachment: String?
    /// `waiting`, `sending` or `failed`.
    let status: String
    let error: String?

    var failed: Bool { status == "failed" }
    var progress: Double { size == 0 ? 0 : Double(sent) / Double(size) }
}

/// One of a file's versions.
struct DocsFileVersion: Decodable, Equatable, Identifiable {
    let version: Int
    let size: Int
    let by: String
    let at: Date

    var id: Int { version }
}

/// A grant that gives someone access to an object: on it, or on a container above it.
struct DocsGrant: Decodable, Equatable, Identifiable {
    struct Grant: Decodable, Equatable {
        let id: String
        /// The object the grant is on.
        let object: String
        let principal: String
        /// Such as `coldline.editor`.
        let role: String
        let grantedBy: String
        let expiresAt: Date?
    }

    let grant: Grant

    var id: String { grant.id }
}

/// What a new document can start from: one of the space's templates, or a starter.
struct DocsTemplate: Decodable, Equatable, Identifiable {
    let id: String
    let title: String
    /// `meeting-notes`, `project-brief` or `spec`, for one every org has.
    let starter: String?
}

/// A role someone can be given on a folder, a document or a file.
enum DocsRole: String, CaseIterable, Identifiable {
    case viewer, commenter, editor, manager

    var id: String { rawValue }

    /// As the model names it: a name stored in grants, which keeps the code's first name.
    var name: String {
        switch self {
        case .viewer: "coldline.viewer"
        case .commenter: "coldline.commenter"
        case .editor: "coldline.editor"
        case .manager: "coldline.manager"
        }
    }

    /// The role a grant names, if it is one the app offers or shows.
    static func shown(_ name: String) -> String? {
        let short = name.hasPrefix("coldline.") ? String(name.dropFirst("coldline.".count)) : name
        return ["viewer", "commenter", "contributor", "editor", "manager", "owner"].contains(short) ? short : nil
    }
}
