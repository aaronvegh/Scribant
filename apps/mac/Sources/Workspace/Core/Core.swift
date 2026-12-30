import CBridge
import Foundation

/// The client core, linked into the app (crates/scribant-bridge), as one org sees it: requests
/// name the org's account, and what changes is heard for that account alone. Requests go to
/// the core as lines of JSON, and its answers and changes come back the same way, on any
/// thread; they are handled here on the main actor. Every org's `Core` shares one link to the
/// core, made by `init(dataDirectory:keys:)`, which is about no account itself.
final class Core {
    /// Why the core did not do what was asked.
    struct Failure: LocalizedError, Decodable, Equatable {
        /// What kind of failure, as the bridge names them; one it does not name is `failed`.
        enum Kind: String, Decodable {
            case unreachable, untrusted, orgKeyMismatch, refused, notAllowed, noAccount, failed

            init(from decoder: Decoder) throws {
                self = Kind(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .failed
            }
        }

        let kind: Kind
        /// A detail, in the core's words, to show inside a sentence of the app's.
        let message: String

        init(kind: Kind = .failed, message: String) {
            self.kind = kind
            self.message = message
        }

        var errorDescription: String? { said }
    }

    /// Where the core keeps its keys.
    enum Keys {
        /// In files beside the accounts, as the `scribant` CLI keeps them: for development.
        case files
        /// In the keychain and the Secure Enclave, as a signed app keeps them.
        case apple(service: String, accessGroup: String?)

        var json: [String: Any] {
            switch self {
            case .files: ["kind": "files"]
            case .apple(let service, let accessGroup):
                ["kind": "apple", "service": service, "accessGroup": accessGroup ?? NSNull()]
            }
        }
    }

    private struct Head: Decodable {
        struct Change: Decodable {
            let kind: String
            let watch: String?
            let account: String?
            let container: String?
            /// Why an account was removed.
            let reason: String?
        }
        let id: Int?
        let event: String?
        let error: Failure?
        let change: Change?
        /// The open document an event is for, by the name its window chose.
        let stream: String?
    }

    /// What the core tells the window of a document that is open: an update to it, what the
    /// user may now do to it, or that they can no longer see it.
    struct DocumentEvent: Decodable {
        /// An update, in base64.
        let update: String?
        /// `edit`, `comment` or `view`.
        let access: String?
        let ended: Bool?
    }

    /// A kind of change the core tells of that is no watch's: something that must be read
    /// again when it happens.
    enum Changed: String {
        /// Objects the device holds changed: a document's comments, say.
        case objects
        /// Who is in a watched container, or where their cursors are.
        case presence
    }

    /// The link to the core, which every org's `Core` shares.
    private let link: Link
    /// The account requests are about, when they do not say: the org's. None for the `Core`
    /// that started the link, which asks what is about no account, as `accounts` is.
    let account: String?

    /// Called when an account's connection or counts change, with its id.
    var onAccountChange: ((String) -> Void)? {
        get { link.onAccountChange }
        set { link.onAccountChange = newValue }
    }
    /// Called when an account has left this device, with its id and why: `removed` here,
    /// `revoked` by the server, `turnedDown` by an org that approves each new device, its
    /// request to join `withdrawn` here, or `demoEnded` once a demo's time came (0198).
    var onAccountRemoved: ((String, String?) -> Void)? {
        get { link.onAccountRemoved }
        set { link.onAccountRemoved = newValue }
    }
    /// Called when notifications arrived for this org that should alert (decision 0033): one
    /// call for whatever arrived together.
    var onNotified: ((Notified) -> Void)? {
        get { link.notified[account ?? ""] }
        set { link.notified[account ?? ""] = newValue }
    }

    /// Notifications that arrived together and should alert: how many, and the newest.
    struct Notified: Decodable {
        let account: String
        let count: Int
        let latest: OrgNotification
    }

    private struct NotifiedLine: Decodable {
        let change: Notified
    }

    static let decoder: JSONDecoder = {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .custom { decoder in
            let text = try decoder.singleValueContainer().decode(String.self)
            guard let date = Core.date(text) else {
                throw DecodingError.dataCorrupted(.init(codingPath: decoder.codingPath, debugDescription: "not a date: \(text)"))
            }
            return date
        }
        return decoder
    }()

    /// A time as the core writes it: RFC 3339, with any number of fractional digits.
    nonisolated static func date(_ text: String) -> Date? {
        var whole = text
        var fraction = 0.0
        if let dot = text.firstIndex(of: "."), let zone = text[dot...].firstIndex(where: { $0 == "Z" || $0 == "+" || $0 == "-" }) {
            fraction = Double("0" + text[dot..<zone]) ?? 0
            whole = String(text[..<dot]) + text[zone...]
        }
        guard let date = try? Date.ISO8601FormatStyle().parse(whole) else { return nil }
        return date.addingTimeInterval(fraction)
    }

    /// Starts the core in `dataDirectory`.
    init(dataDirectory: URL, keys: Keys) throws {
        link = try Link(dataDirectory: dataDirectory, keys: keys)
        account = nil
    }

    private init(link: Link, account: String) {
        self.link = link
        self.account = account
    }

    /// The core as an org sees it: its requests are about `account`.
    func about(_ account: String) -> Core {
        Core(link: link, account: account)
    }

    /// Stops the core, which closes each account's store. Nothing is answered after this.
    func stop() {
        link.stop()
    }

    /// Takes a line from the core: an answer, a change or a document's event. The tests hand
    /// it lines too, as the core would send them.
    func receive(_ line: Data) {
        link.receive(line)
    }

    /// A name for an open document's events, which `heard` is given as they come. The name
    /// goes in the request that opens the document.
    func stream(_ heard: @escaping (DocumentEvent) -> Void) -> String {
        link.stream(heard)
    }

    func endStream(_ name: String) {
        link.streams[name] = nil
    }

    /// Calls `heard` at each change of a kind in this org, with the container it is about
    /// when the core names one. What it returns stops it, with `stopListening`.
    func listen(for kind: Changed, _ heard: @escaping (String?) -> Void) -> Int {
        link.listen(for: kind, in: account, heard)
    }

    func stopListening(_ token: Int) {
        link.listeners[token] = nil
    }

    /// Sends a request now, before anything else the caller does, and says which it was. The
    /// core works on it while the app draws.
    func begin(_ op: String, _ parameters: [String: Any] = [:]) -> Int {
        var body = parameters
        if body["account"] == nil, let account { body["account"] = account }
        return link.begin(op, body)
    }

    /// The answer to a request that was sent.
    func answer(_ id: Int) async throws -> Data {
        try await link.answer(id)
    }

    /// Asks for something and reads the answer as `T`.
    func request<T: Decodable>(_ op: String, _ parameters: [String: Any] = [:], as type: T.Type = T.self) async throws -> T {
        try Self.decoder.decode(Answer<T>.self, from: try await answer(begin(op, parameters))).ok
    }

    /// Asks for something whose answer says nothing.
    func perform(_ op: String, _ parameters: [String: Any] = [:]) async throws {
        _ = try await answer(begin(op, parameters))
    }

    /// Starts a live query: its result now, and `onChange` each time it differs.
    func watch<T: Decodable>(_ query: [String: Any], as type: T.Type = T.self, onChange: @escaping (T) -> Void) async throws -> (id: String, first: T) {
        try await watch(begun: begin("watch", ["query": query]), as: type, onChange: onChange)
    }

    /// The same, for a watch whose request `begin` has sent.
    func watch<T: Decodable>(begun request: Int, as type: T.Type = T.self, onChange: @escaping (T) -> Void) async throws -> (id: String, first: T) {
        let watched = try Self.decoder.decode(Answer<Watched<T>>.self, from: try await answer(request)).ok
        link.watches[watched.id] = { line in
            if let change = try? Self.decoder.decode(LiveChange<T>.self, from: line) {
                onChange(change.change.result.value)
            }
        }
        var first = watched.result.value
        if let line = link.early.removeValue(forKey: watched.id), let newer = try? Self.decoder.decode(LiveChange<T>.self, from: line) {
            first = newer.change.result.value
        }
        return (watched.id, first)
    }

    func unwatch(_ id: String) {
        link.watches[id] = nil
        link.early[id] = nil
        Task { try? await perform("unwatch", ["watch": id]) }
    }

    /// The link to the core: what is sent, what is waited for, and who hears what changes.
    private final class Link {
        private enum Slot {
            case sent
            case waiting(CheckedContinuation<Data, Error>)
            case arrived(Result<Data, Error>)
        }

        private var bridge: OpaquePointer?
        private var context: Unmanaged<Receiver>?
        private var next = 1
        private var slots: [Int: Slot] = [:]
        var watches: [String: (Data) -> Void] = [:]
        /// A change that came for a watch before its handler was set.
        var early: [String: Data] = [:]
        var streams: [String: (DocumentEvent) -> Void] = [:]
        var listeners: [Int: (kind: Changed, account: String?, heard: (String?) -> Void)] = [:]
        var onAccountChange: ((String) -> Void)?
        var onAccountRemoved: ((String, String?) -> Void)?
        /// What hears each account's alerts, by its id.
        var notified: [String: (Notified) -> Void] = [:]

        init(dataDirectory: URL, keys: Keys) throws {
            let receiver = Receiver { [weak self] line in
                DispatchQueue.main.async {
                    MainActor.assumeIsolated { self?.receive(line) }
                }
            }
            let config = try JSONSerialization.data(withJSONObject: ["dataDir": dataDirectory.path, "keys": keys.json])
            let context = Unmanaged.passRetained(receiver)
            let bridge = config.withUnsafeBytes { bytes in
                scribant_bridge_start(bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count, receiveLine, context.toOpaque())
            }
            guard let bridge else {
                let said = receiver.started(false)
                context.release()
                let why = said.compactMap { try? JSONDecoder().decode(Head.self, from: $0) }.compactMap(\.error).first
                throw why ?? Failure(message: "The core could not start.")
            }
            self.bridge = bridge
            self.context = context
            _ = receiver.started(true)
        }

        func stop() {
            guard let bridge else { return }
            self.bridge = nil
            scribant_bridge_stop(bridge)
            context?.release()
            context = nil
            for slot in slots.values {
                if case .waiting(let continuation) = slot {
                    continuation.resume(throwing: Failure(message: "The core has stopped."))
                }
            }
            slots = [:]
        }

        func receive(_ line: Data) {
            guard let head = try? JSONDecoder().decode(Head.self, from: line) else { return }
            if let id = head.id, let slot = slots[id] {
                let result: Result<Data, Error> = head.error.map { .failure($0) } ?? .success(line)
                if case .waiting(let continuation) = slot {
                    slots[id] = nil
                    continuation.resume(with: result)
                } else {
                    slots[id] = .arrived(result)
                }
            } else if head.event == "change", let change = head.change {
                if change.kind == "live", let watch = change.watch {
                    if let handler = watches[watch] { handler(line) } else { early[watch] = line }
                } else if change.kind == "account", let account = change.account {
                    onAccountChange?(account)
                } else if change.kind == "accountRemoved", let account = change.account {
                    onAccountRemoved?(account, change.reason)
                } else if change.kind == "notified" {
                    if let notified = try? Core.decoder.decode(NotifiedLine.self, from: line).change { self.notified[notified.account]?(notified) }
                } else if let kind = Changed(rawValue: change.kind) {
                    for listener in listeners.values where listener.kind == kind && (listener.account == nil || listener.account == change.account) {
                        listener.heard(change.container)
                    }
                }
            } else if head.event == "document", let stream = head.stream, let heard = streams[stream] {
                if let event = try? Core.decoder.decode(DocumentEvent.self, from: line) { heard(event) }
            }
        }

        func stream(_ heard: @escaping (DocumentEvent) -> Void) -> String {
            let name = "d\(next)"
            next += 1
            streams[name] = heard
            return name
        }

        func listen(for kind: Changed, in account: String?, _ heard: @escaping (String?) -> Void) -> Int {
            let token = next
            next += 1
            listeners[token] = (kind, account, heard)
            return token
        }

        func begin(_ op: String, _ parameters: [String: Any]) -> Int {
            let id = next
            next += 1
            var body = parameters
            body["id"] = id
            body["op"] = op
            slots[id] = .sent
            do {
                guard let bridge else { throw Failure(message: "The core has stopped.") }
                let line = try JSONSerialization.data(withJSONObject: body)
                line.withUnsafeBytes { bytes in
                    scribant_bridge_send(bridge, bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count)
                }
            } catch {
                slots[id] = .arrived(.failure(error))
            }
            return id
        }

        func answer(_ id: Int) async throws -> Data {
            if case .arrived(let result) = slots[id] {
                slots[id] = nil
                return try result.get()
            }
            return try await withCheckedThrowingContinuation { slots[id] = .waiting($0) }
        }
    }
}

/// What the bridge's callback is given: where its lines go. Until the core has started, lines
/// are kept, because a start that fails says why before it returns.
private nonisolated final class Receiver: @unchecked Sendable {
    private let lock = NSLock()
    private var kept: [Data]? = []
    private let deliver: @Sendable (Data) -> Void

    init(deliver: @escaping @Sendable (Data) -> Void) {
        self.deliver = deliver
    }

    func receive(_ line: Data) {
        lock.lock()
        if kept != nil {
            kept?.append(line)
            lock.unlock()
            return
        }
        lock.unlock()
        deliver(line)
    }

    /// Ends the keeping, and gives what was kept: delivered when the core started, returned
    /// either way.
    func started(_ did: Bool) -> [Data] {
        lock.lock()
        let lines = kept ?? []
        kept = nil
        lock.unlock()
        if did { lines.forEach(deliver) }
        return lines
    }
}

/// The bridge's callback, called on any thread with a line that is the bridge's until this
/// returns, so it is copied.
private nonisolated func receiveLine(context: UnsafeMutableRawPointer?, line: UnsafePointer<UInt8>?, length: Int) {
    guard let context, let line else { return }
    Unmanaged<Receiver>.fromOpaque(context).takeUnretainedValue().receive(Data(bytes: line, count: length))
}

struct Answer<T: Decodable>: Decodable {
    let ok: T
}

struct LiveValue<T: Decodable>: Decodable {
    let value: T
}

struct Watched<T: Decodable>: Decodable {
    let id: String
    let result: LiveValue<T>
}

struct LiveChange<T: Decodable>: Decodable {
    struct Change: Decodable {
        let result: LiveValue<T>
    }
    let change: Change
}
