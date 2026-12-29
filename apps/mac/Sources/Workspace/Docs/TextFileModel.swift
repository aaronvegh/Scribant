#if os(macOS)
import AppKit
#else
import UIKit
#endif
import Foundation
import Observation

/// A text or Markdown file open in a window of its own, changed as a document is (decisions
/// 0115, 0179). Its words are not shared as they are typed: a moment after the typing stops
/// they are saved as the file's next version.
@Observable
final class TextFileModel: DocumentPageOwner {
    let id: String

    /// Where saving the file is.
    enum Saving: Equatable {
        case saved
        case saving
        /// Kept on this Mac, to be sent when it is online.
        case waiting
        /// Not saved: someone else saved a newer version.
        case newer
        case failed(String)
    }

    /// What is known of it as a file.
    private let file: DocsItemWatch
    var item: DocsItem? { file.item }
    var path: [DocsPathEntry] { file.path }
    private(set) var name = ""
    /// Plain text, shown as it is; otherwise Markdown, shown as what it says.
    private(set) var plain = false
    private(set) var verbs: Set<String>?

    private(set) var ready = false
    var failure: String?
    /// It holds Markdown a document cannot keep, which saving loses: the person is told
    /// before they change it.
    private(set) var unkept = false
    var accepted = false {
        didSet { if accepted != oldValue { tellAccess() } }
    }
    private(set) var state = DocumentPageState()
    /// What the last save said, until the next; otherwise the uploads say.
    private var said: Saving?
    private var uploads: [DocsUpload] = []

    private(set) var account: Account?
    private(set) var names = Names()
    private(set) var core: Core?
    @ObservationIgnored var toPage: (([String: Any]) -> Void)?
    @ObservationIgnored weak var pageHost: AnyObject?
    /// Opens a link in the words to something in the org.
    @ObservationIgnored var openInOrg: ((String) -> Void)?
    private var pageReady = false
    private var uploadsWatch: String?
    /// The words as they are, not yet saved.
    @ObservationIgnored private var unsaved: Any?
    @ObservationIgnored private var pause: Task<Void, Never>?
    @ObservationIgnored private var keeper: UUID?

    /// How long the typing stops for before the words are saved.
    static let pause = Duration.seconds(1)

    init(file id: String) {
        self.id = id
        file = DocsItemWatch(id)
        file.changed = { [weak self] in self?.tellHead() }
    }

    // MARK: What the window shows

    var title: String { name.isEmpty ? file.name : name }
    var me: String { account?.user ?? "" }
    var takesPictures: Bool { false }
    func dropPictures(_ urls: [URL], at point: CGPoint) {}

    var saving: Saving {
        if let said { return said }
        guard let mine = uploads.first(where: { $0.file == id }) else { return .saved }
        if mine.failed { return .failed(mine.error ?? "") }
        return account?.connection.kind == "live" ? .saving : .waiting
    }

    /// Whether the person may change it: they may edit it, nobody else has it checked out,
    /// they have said to go on where saving loses something, and no newer version is waiting.
    var editable: Bool {
        let allowed = verbs?.contains("edit") ?? true
        let free = item?.checkOut.map { $0.by == me } ?? true
        return ready && allowed && free && (!unkept || accepted) && saving != .newer
    }

    /// Whether only the warning stands between the person and changing it.
    var asksFirst: Bool { ready && unkept && !accepted && (verbs?.contains("edit") ?? true) }

    // MARK: Starting and stopping

    func use(_ core: Core?, _ account: Account?, names: Names) async {
        guard let core, let account else {
            close()
            return
        }
        if self.account?.id == account.id, self.core === core {
            self.account = account
            return
        }
        close()
        self.core = core
        self.account = account
        self.names = names
        do {
            guard try await file.start(core, names: names) else {
                failure = ThisDevice.says(mac: String(localized: "This file is not on this Mac, or you can no longer see it."), pad: String(localized: "This file is not on this iPad, or you can no longer see it."), phone: String(localized: "This file is not on this iPhone, or you can no longer see it."))
                return
            }
        } catch {
            failure = error.said
            return
        }
        struct Verbs: Decodable {
            let verbs: [String]
        }
        if let found: Verbs = try? await core.request("verbs", ["object": id]) { verbs = Set(found.verbs) }
        if let watched = try? await core.watch(["kind": "uploads"], as: [DocsUpload].self, onChange: { [weak self] in self?.heard($0) }) {
            uploadsWatch = watched.id
            uploads = watched.first
        }
        if pageReady { open() }
    }

    private func heard(_ uploads: [DocsUpload]) {
        self.uploads = uploads
        // Once its upload is on its way, the uploads say where saving is.
        if said == .saving, uploads.contains(where: { $0.file == id }) { said = nil }
        tellAccess()
    }

    /// The window closed, or the account left: what is not yet saved is saved first.
    func close() {
        keep()
        Unsaved.shared.remove(keeper)
        keeper = nil
        if let core, let uploadsWatch { core.unwatch(uploadsWatch) }
        file.stop()
        core = nil
        account = nil
        uploadsWatch = nil
        uploads = []
        ready = false
    }

    // MARK: Opening and saving

    private struct Opened: Decodable {
        let name: String
        /// `markdown` or `plain`.
        let format: String
        let unkept: Bool
    }

    /// Opens the file's newest content, or this Mac's change to it not yet sent.
    func open() {
        guard let core else { return }
        Task {
            do {
                let answer = try await core.answer(core.begin("openTextFile", ["file": id]))
                let opened = try Core.decoder.decode(Answer<Opened>.self, from: answer).ok
                let content = ((try JSONSerialization.jsonObject(with: answer) as? [String: Any])?["ok"] as? [String: Any])?["content"] ?? [String: Any]()
                name = opened.name
                plain = opened.format == "plain"
                unkept = opened.unkept
                accepted = false
                said = nil
                unsaved = nil
                ready = true
                toPage?([
                    "kind": "openFile", "content": content, "plain": plain, "editable": editable,
                    "head": head, "people": people, "look": DocumentLook.properties(),
                ])
            } catch {
                failure = error.said
            }
        }
    }

    /// Opens the newest version, leaving this change.
    func reload() {
        pause?.cancel()
        unsaved = nil
        open()
    }

    /// Saves the words as they are, if they changed since they were last saved.
    private func keep() {
        pause?.cancel()
        guard let content = unsaved, let core else { return }
        unsaved = nil
        said = .saving
        Task {
            struct Saved: Decodable {
                let newer: Int?
            }
            do {
                let saved: Saved = try await core.request("saveTextFile", ["file": id, "content": content])
                if saved.newer != nil {
                    said = .newer
                } else if said == .saving, !uploads.contains(where: { $0.file == id }) {
                    // Sent already, or nothing changed.
                    said = nil
                }
            } catch {
                said = .failed(error.said)
            }
            tellAccess()
        }
    }

    // MARK: The page

    private var head: [String: Any] {
        let byline = item.map { DocumentWords.fileByline(owner: names.name(of: $0.owner), plain: plain, modified: $0.modified) } ?? ""
        return ["title": title, "byline": byline, "owner": item?.owner ?? NSNull()]
    }

    private var people: [[String: Any]] {
        item.map { [["id": $0.owner, "name": names.name(of: $0.owner), "color": DocumentLook.person($0.owner)]] } ?? []
    }

    func tellHead() {
        guard ready else { return }
        toPage?(["kind": "head", "head": head])
    }

    private func tellAccess() {
        guard ready else { return }
        toPage?(["kind": "access", "editable": editable, "suggesting": false])
    }

    func lookChanged() {
        guard ready else { return }
        toPage?(["kind": "look", "look": DocumentLook.properties()])
    }

    func command(_ name: String, _ more: [String: Any] = [:]) {
        var message = more
        message["kind"] = "command"
        message["name"] = name
        toPage?(message)
    }

    func received(_ message: [String: Any]) {
        guard let kind = message["kind"] as? String else { return }
        switch kind {
        case "ready":
            // A page that says so again is a new one: what was typed is kept first, and the
            // file is opened for it as for the first.
            pageReady = true
            if ready { keep() }
            if core != nil, failure == nil { open() }
        case "content":
            guard let content = message["content"], editable else { return }
            unsaved = content
            if said != .newer { said = nil }
            if keeper == nil { keeper = Unsaved.shared.add { [weak self] in self?.keep() } }
            pause?.cancel()
            pause = Task { [weak self] in
                try? await Task.sleep(for: Self.pause)
                guard !Task.isCancelled else { return }
                self?.keep()
            }
        case "state":
            if let value = message["state"], JSONSerialization.isValidJSONObject(value), let data = try? JSONSerialization.data(withJSONObject: value),
               let state = try? JSONDecoder().decode(DocumentPageState.self, from: data) {
                self.state = state
            }
        case "openLink":
            guard let link = message["href"] as? String else { return }
            if OrgLinks.object(link) != nil {
                openInOrg?(link)
            } else if let url = DocumentRules.opensOutside(link) {
                Outside.open(url)
            }
        default:
            break
        }
    }
}
