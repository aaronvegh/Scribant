import Foundation
import Observation

/// Follows one of Docs' items for a window of its own, a document's or a text file's: where
/// it is, and what its folder's listing says of it (who owns it, when it changed, whether it
/// is starred or checked out).
@Observable
final class DocsItemWatch {
    let id: String
    private(set) var item: DocsItem?
    /// The containers above it, outermost first.
    private(set) var path: [DocsPathEntry] = []
    private(set) var parent: String?
    /// Its name before its folder's listing has it: as the object itself says.
    private var ownName = ""
    /// Called when what is known of it changes.
    @ObservationIgnored var changed: (() -> Void)?

    private var core: Core?
    private var names = Names()
    private var objectWatch: String?
    private var listingWatch: String?

    init(_ id: String) {
        self.id = id
    }

    var name: String { item?.name ?? ownName }

    /// Starts following it. Whether this Mac holds it.
    func start(_ core: Core, names: Names) async throws -> Bool {
        stop()
        self.core = core
        self.names = names
        struct Object: Decodable {
            struct Body: Decodable {
                let title: String?
                let name: String?
            }
            let parent: String?
            let body: Body
        }
        let object = try await core.watch(["kind": "object", "id": id], as: Object?.self) { [weak self] in
            self?.apply(parent: $0?.parent, name: $0?.body.title ?? $0?.body.name)
        }
        objectWatch = object.id
        guard let first = object.first else { return false }
        apply(parent: first.parent, name: first.body.title ?? first.body.name)
        return true
    }

    func stop() {
        if let core {
            if let objectWatch { core.unwatch(objectWatch) }
            if let listingWatch { core.unwatch(listingWatch) }
        }
        core = nil
        objectWatch = nil
        listingWatch = nil
        parent = nil
    }

    private func apply(parent: String?, name: String?) {
        if let name, name != ownName {
            ownName = name
            changed?()
        }
        // Its folder is followed once, and again only when it is moved to another.
        guard parent != self.parent, let core, let parent else { return }
        self.parent = parent
        if let listingWatch { core.unwatch(listingWatch) }
        listingWatch = nil
        Task {
            guard let watched = try? await core.watch(["kind": "docsListing", "place": ["kind": "folder", "id": parent]], as: DocsListing.self, onChange: { [weak self] in self?.apply($0) }) else { return }
            guard self.parent == parent, self.core === core else {
                core.unwatch(watched.id)
                return
            }
            listingWatch = watched.id
            apply(watched.first)
        }
    }

    private func apply(_ listing: DocsListing) {
        let before = item
        path = listing.path
        item = listing.items.first { $0.id == id }
        if let item { names.need([item.owner] + (item.checkOut.map { [$0.by] } ?? [])) }
        if item != before { changed?() }
    }
}

/// What a document's page is in the window of: the page's messages go to it, and it says
/// what the page may be given.
protocol DocumentPageOwner: AnyObject {
    var core: Core? { get }
    /// Says something to the window's page.
    var toPage: (([String: Any]) -> Void)? { get set }
    /// The page's host, while the window has one: the window may make its page anew, and the
    /// host that goes must not take the new one's place with it.
    var pageHost: AnyObject? { get set }
    var failure: String? { get set }
    /// Whether pictures can be dropped on the page now.
    var takesPictures: Bool { get }
    func received(_ message: [String: Any])
    func dropPictures(_ urls: [URL], at point: CGPoint)
}
