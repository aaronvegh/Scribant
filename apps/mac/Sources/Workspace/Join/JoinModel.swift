import Foundation
import Observation
#if os(iOS)
import UIKit
#endif

/// What an invitation's link holds (decision 0136).
struct Invitation: Decodable, Equatable {
    /// The org's address, with `:port` if not 443.
    let address: String
    /// The org key's fingerprint, in lower-case hex.
    let fingerprint: String
    /// The enrolment code.
    let code: String
}

/// An org found at an address, before joining it (spec 5.2).
struct OrgPreview: Decodable, Equatable {
    let host: String
    let name: String
    let fingerprint: String
}

/// What joining asks of the core.
protocol Joining {
    func readLink(_ text: String) async throws -> Invitation
    func preview(address: String, certificates: [String]) async throws -> OrgPreview
    func enrol(address: String, fingerprint: String, code: String, deviceName: String, certificates: [String]) async throws -> Account
}

extension Core: Joining {
    func readLink(_ text: String) async throws -> Invitation {
        try await request("readLink", ["link": text])
    }

    func preview(address: String, certificates: [String]) async throws -> OrgPreview {
        try await request("preview", ["address": address, "certificates": certificates])
    }

    func enrol(address: String, fingerprint: String, code: String, deviceName: String, certificates: [String]) async throws -> Account {
        try await request("enrol", ["address": address, "fingerprint": fingerprint, "code": code, "deviceName": deviceName, "certificates": certificates])
    }
}

/// Joining an org from a code (spec 5.2, 5.3; decision 0136): the address and the code, typed
/// or from an invitation's link; then the org found there, whose key is checked against the
/// one that came with the code, or by eye when the code was typed; then this Mac joins.
@Observable
final class JoinModel {
    enum Step: Equatable {
        /// The address and the code.
        case details
        /// The org found. `expected` is the key's fingerprint that came with the code, which
        /// the org's has been checked against; nil when the person compares it by eye.
        case org(OrgPreview, address: String, code: String, expected: String?)
    }

    private(set) var step = Step.details
    var address = ""
    var code = ""
    /// The org runs its own certificate authority, and `certificate` is its certificate.
    var ownAuthority = false
    var certificate = ""
    /// The person says the fingerprint is the one they were given.
    var matches = false
    var deviceName: String
    private(set) var busy = false
    private(set) var failure: String?

    /// The names of the orgs this Mac is in already, when one more is being added.
    let others: [String]
    private let core: any Joining
    /// Told the account joined, and the name this Mac joined with.
    private let onJoined: (Account, String) -> Void
    /// The fingerprints of the orgs' keys this Mac is in already: one of them is not joined
    /// twice.
    private let known: Set<String>
    /// The link the details came from, kept while they are tried again by hand: an org with
    /// its own certificate authority is found only once its certificate is given.
    private var linked: Invitation?

    /// This device's name, as the person named it, offered as the name it joins with.
    static var thisDevice: String {
        #if os(macOS)
        Host.current().localizedName ?? "Mac"
        #else
        UIDevice.current.name
        #endif
    }

    init(core: any Joining, deviceName: String = JoinModel.thisDevice, others: [String] = [], known: Set<String> = [], onJoined: @escaping (Account, String) -> Void) {
        self.core = core
        self.deviceName = deviceName
        self.others = others
        self.known = known
        self.onJoined = onJoined
    }

    /// One more org is being added to those this Mac is in.
    var adding: Bool { !others.isEmpty }

    private var certificates: [String] {
        ownAuthority && !certificate.trimmed.isEmpty ? [certificate] : []
    }

    var canContinue: Bool {
        !busy && !address.trimmed.isEmpty && !code.trimmed.isEmpty
    }

    var canJoin: Bool {
        guard !busy, !deviceName.trimmed.isEmpty, case .org(_, _, _, let expected) = step else { return false }
        return expected != nil || matches
    }

    /// Whether `text` could be an invitation's link, as typed or pasted into a field.
    static func looksLikeLink(_ text: String) -> Bool {
        let text = text.trimmed.lowercased()
        return text.hasPrefix("scribant://") || text.hasPrefix("coldline://")
    }

    /// Finds the org the details are for. From a link, the key that came with it is the one
    /// to find, as long as the details are still the link's.
    func find() async {
        let expected = linked.flatMap { $0.address == address.trimmed && $0.code == code.trimmed ? $0.fingerprint : nil }
        await find(address: address.trimmed, code: code.trimmed, expected: expected)
    }

    /// Follows an invitation's link: straight to its org.
    func follow(_ link: Invitation) async {
        linked = link
        address = link.address
        code = link.code
        await find(address: link.address, code: link.code, expected: link.fingerprint)
    }

    /// Reads a link pasted where the address or the code goes, and follows it.
    func paste(_ text: String) async {
        guard Self.looksLikeLink(text) else { return }
        do {
            await follow(try await core.readLink(text.trimmed))
        } catch {
            failure = String(localized: "That link isn’t an invitation to join. Ask for a new one, or type the address and the code.")
        }
    }

    private func find(address: String, code: String, expected: String?) async {
        busy = true
        failure = nil
        defer { busy = false }
        do {
            let org = try await core.preview(address: address, certificates: certificates)
            // The key the server holds must be the one the code came with. If not, this is
            // not the org the person was sent to, and it goes no further (spec 5.2).
            if let expected, org.fingerprint != expected {
                failure = String(localized: "The server at this address doesn’t hold the key in the code, so it isn’t the organisation you were sent to. Nothing was joined. Check the address with whoever gave you the code.")
                return
            }
            if known.contains(org.fingerprint) {
                failure = ThisDevice.says(mac: String(localized: "\(org.name) is on this Mac already. Choose it in the Go menu."), pad: String(localized: "\(org.name) is on this iPad already. Choose it under the app’s name."), phone: String(localized: "\(org.name) is on this iPhone already. Choose it under the app’s name."))
                return
            }
            matches = false
            step = .org(org, address: address, code: code, expected: expected)
        } catch {
            failure = error.said
        }
    }

    /// Joins the org found.
    func join() async {
        guard canJoin, case .org(let org, let address, let code, _) = step else { return }
        busy = true
        failure = nil
        defer { busy = false }
        do {
            let name = deviceName.trimmed
            let account = try await core.enrol(address: address, fingerprint: org.fingerprint, code: code, deviceName: name, certificates: certificates)
            onJoined(account, name)
        } catch let error as Core.Failure where error.kind == .refused {
            // The server says no more than that the code was refused, so as not to tell a
            // guesser which codes exist; the person is told what that can mean.
            failure = String(localized: "The server didn’t accept this code. It may be mistyped or already used, or it may have run out: a code from another of your devices lasts ten minutes, and an invitation’s 72 hours. Ask for a new one.")
        } catch {
            failure = error.said
        }
    }

    /// Back to the details.
    func back() {
        failure = nil
        linked = nil
        step = .details
    }
}

extension String {
    var trimmed: String { trimmingCharacters(in: .whitespacesAndNewlines) }
}
