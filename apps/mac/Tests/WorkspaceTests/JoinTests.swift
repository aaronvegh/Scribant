import Foundation
import Testing
@testable import Workspace

/// A core that knows one org, and says what it was asked.
private final class FakeCore: Joining {
    static let key = String(repeating: "ab", count: 32)
    static let code = "7K3QD-M0XWE-4RT9B-HZ2NV"

    var org = OrgPreview(host: "scribant.northwind.example", name: "Northwind", fingerprint: FakeCore.key)
    /// What looking the org up fails with, until a certificate is given.
    var untrustedWithoutCertificate = false
    var enrolFailure: Core.Failure?
    private(set) var previews: [(address: String, certificates: [String])] = []
    private(set) var enrolled: [(address: String, fingerprint: String, code: String, deviceName: String)] = []

    func readLink(_ text: String) async throws -> Invitation {
        guard text == "scribant://enrol?good" else { throw Core.Failure(kind: .notAllowed, message: "not an enrolment link") }
        return Invitation(address: "scribant.northwind.example", fingerprint: FakeCore.key, code: FakeCore.code)
    }

    func preview(address: String, certificates: [String]) async throws -> OrgPreview {
        previews.append((address, certificates))
        if untrustedWithoutCertificate, certificates.isEmpty { throw Core.Failure(kind: .untrusted, message: "TLS: unknown issuer") }
        guard address == org.host else { throw Core.Failure(kind: .unreachable, message: "no such host") }
        return org
    }

    func enrol(address: String, fingerprint: String, code: String, deviceName: String, certificates: [String]) async throws -> Account {
        enrolled.append((address, fingerprint, code, deviceName))
        if let enrolFailure { throw enrolFailure }
        return try Core.decoder.decode(Account.self, from: Data("""
        {"id": "a1", "connection": {"kind": "connecting"}, "orgName": "\(org.name)", "orgFingerprint": "\(fingerprint)", "user": "u1", "userName": "", "device": "d1", "pending": 0}
        """.utf8))
    }
}

@Suite struct JoinTests {
    @Test func detailsTypedByHandAreComparedByEye() async {
        let core = FakeCore()
        var joined: [Account] = []
        let model = JoinModel(core: core, deviceName: "A Mac") { account, _ in joined.append(account) }
        #expect(!model.canContinue)
        model.address = "  scribant.northwind.example "
        model.code = " \(FakeCore.code) "
        #expect(model.canContinue)
        await model.find()
        #expect(model.step == .org(core.org, address: "scribant.northwind.example", code: FakeCore.code, expected: nil))
        // Nothing came with the code to check the key against: the person says it matches.
        #expect(!model.canJoin)
        await model.join()
        #expect(core.enrolled.isEmpty)
        model.matches = true
        model.deviceName = "  "
        #expect(!model.canJoin)
        model.deviceName = " Ada’s Mac "
        #expect(model.canJoin)
        await model.join()
        #expect(core.enrolled.count == 1)
        #expect(core.enrolled.first?.fingerprint == FakeCore.key)
        #expect(core.enrolled.first?.deviceName == "Ada’s Mac")
        #expect(joined.map(\.id) == ["a1"])
        #expect(model.failure == nil)
    }

    @Test func aLinkIsFollowedToItsOrgAndItsKeyChecked() async {
        let core = FakeCore()
        let model = JoinModel(core: core, deviceName: "A Mac") { _, _ in }
        await model.paste("  scribant://enrol?good ")
        #expect(model.address == "scribant.northwind.example" && model.code == FakeCore.code)
        #expect(model.step == .org(core.org, address: "scribant.northwind.example", code: FakeCore.code, expected: FakeCore.key))
        // The key matched the link's, so there is nothing to compare by eye.
        #expect(model.canJoin)

        // Back at the details, they are typed details again: the link's key is let go.
        model.back()
        #expect(model.step == .details)
        await model.find()
        #expect(model.step == .org(core.org, address: "scribant.northwind.example", code: FakeCore.code, expected: nil))
        #expect(!model.canJoin)
    }

    @Test func aServerWithAnotherKeyIsNotTheOrgInTheLink() async {
        let core = FakeCore()
        core.org = OrgPreview(host: "scribant.northwind.example", name: "Northwind", fingerprint: String(repeating: "cd", count: 32))
        let model = JoinModel(core: core, deviceName: "A Mac") { _, _ in }
        await model.follow(Invitation(address: "scribant.northwind.example", fingerprint: FakeCore.key, code: FakeCore.code))
        #expect(model.step == .details)
        #expect(model.failure?.contains("isn’t the organisation you were sent to") == true)
        // Tried again from the same details, it is still the link's key that must be found.
        await model.find()
        #expect(model.step == .details)
        #expect(model.failure != nil)
    }

    @Test func anOrgOnThisMacAlreadyIsNotJoinedAgain() async {
        let core = FakeCore()
        let model = JoinModel(core: core, deviceName: "A Mac", others: ["Harbour Studio", "Northwind"], known: [FakeCore.key]) { _, _ in }
        #expect(model.adding)
        model.address = "scribant.northwind.example"
        model.code = FakeCore.code
        await model.find()
        #expect(model.step == .details)
        #expect(model.failure == "Northwind is on this Mac already. Choose it in the Go menu.")
        #expect(core.enrolled.isEmpty)
        // So is one whose invitation's link is followed.
        let linked = JoinModel(core: core, deviceName: "A Mac", others: ["Northwind"], known: [FakeCore.key]) { _, _ in }
        await linked.follow(Invitation(address: "scribant.northwind.example", fingerprint: FakeCore.key, code: FakeCore.code))
        #expect(linked.step == .details && linked.failure == model.failure)
        // Another org is found as any is.
        core.org = OrgPreview(host: "scribant.northwind.example", name: "Harbour", fingerprint: String(repeating: "cd", count: 32))
        await model.find()
        #expect(model.failure == nil)
        #expect(model.step == .org(core.org, address: "scribant.northwind.example", code: FakeCore.code, expected: nil))
    }

    @Test func aLinkToAnOrgWithItsOwnAuthorityIsFoundOnceItsCertificateIsGiven() async {
        let core = FakeCore()
        core.untrustedWithoutCertificate = true
        let model = JoinModel(core: core, deviceName: "A Mac") { _, _ in }
        await model.follow(Invitation(address: "scribant.northwind.example", fingerprint: FakeCore.key, code: FakeCore.code))
        #expect(model.step == .details)
        #expect(model.failure?.contains("certificate is not trusted") == true)
        model.ownAuthority = true
        model.certificate = "-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----"
        await model.find()
        #expect(core.previews.last?.certificates == [model.certificate])
        // The key is still checked against the link's.
        #expect(model.step == .org(core.org, address: "scribant.northwind.example", code: FakeCore.code, expected: FakeCore.key))
        #expect(model.failure == nil)
    }

    @Test func aRefusedCodeSaysWhatThatCanMean() async {
        let core = FakeCore()
        core.enrolFailure = Core.Failure(kind: .refused, message: "enrolment refused")
        var joined = 0
        let model = JoinModel(core: core, deviceName: "A Mac") { _, _ in joined += 1 }
        await model.follow(Invitation(address: "scribant.northwind.example", fingerprint: FakeCore.key, code: FakeCore.code))
        await model.join()
        #expect(joined == 0)
        #expect(model.failure?.contains("didn’t accept this code") == true)
        #expect(model.failure?.contains("enrolment refused") == false)
        if case .org = model.step {} else { Issue.record("a refused code leaves the person at the org, to go back or try again") }
        #expect(!model.busy)

        // Anything else is said as it is.
        core.enrolFailure = Core.Failure(kind: .unreachable, message: "the connection was lost")
        await model.join()
        #expect(model.failure == "The server could not be reached. the connection was lost")
    }

    @Test func whatIsNotAnInvitationIsNotFollowed() async {
        let core = FakeCore()
        let model = JoinModel(core: core, deviceName: "A Mac") { _, _ in }
        #expect(JoinModel.looksLikeLink(" Scribant://enrol?x"))
        #expect(JoinModel.looksLikeLink("coldline://enrol?x"))
        #expect(!JoinModel.looksLikeLink("scribant.northwind.example"))
        await model.paste("scribant.northwind.example")
        #expect(model.failure == nil && core.previews.isEmpty)
        await model.paste("scribant://open?document=1")
        #expect(model.failure?.contains("isn’t an invitation") == true)
        #expect(model.step == .details && core.previews.isEmpty)
        // An address nothing answers at.
        model.address = "nowhere.example"
        model.code = FakeCore.code
        await model.find()
        #expect(model.failure == "The server could not be reached. no such host")
    }
}

/// The session against the real core, in a folder of its own.
@Suite struct SessionTests {
    private func folder() throws -> URL {
        let folder = FileManager.default.temporaryDirectory.appending(path: "session-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder
    }

    @Test func aMacInNoOrgIsShownJoining() async throws {
        let folder = try folder()
        defer { try? FileManager.default.removeItem(at: folder) }
        let session = Session(settings: Settings(dataDirectory: folder, keys: .files))
        #expect(session.state == .starting)
        await session.start()
        #expect(session.state == .joining)
        #expect(session.orgs.isEmpty && session.front == nil)

        // A link opened from outside is kept for joining only when it is an invitation.
        await session.open(try #require(URL(string: "https://example.org/enrol")))
        await session.open(try #require(URL(string: "scribant://enrol?address=scribant.example.org")))
        #expect(session.link == nil)
        let key = String(repeating: "ab", count: 32)
        await session.open(try #require(URL(string: "scribant://enrol?address=scribant.example.org&fingerprint=\(key)&code=7K3QD-M0XWE-4RT9B-HZ2NV")))
        #expect(session.link == Invitation(address: "scribant.example.org", fingerprint: key, code: "7K3QD-M0XWE-4RT9B-HZ2NV"))

        // The real core says why an org cannot be found, by kind.
        let core = try #require(session.core)
        await #expect {
            _ = try await core.preview(address: "not an address", certificates: [])
        } throws: { error in
            (error as? Core.Failure)?.kind == .notAllowed
        }
        session.stop()
    }

    @Test func aCoreThatCannotStartSaysWhy() async {
        let session = Session(settings: Settings(dataDirectory: URL(fileURLWithPath: "/dev/null/no-folder-here"), keys: .files))
        await session.start()
        if case .failed(let why) = session.state {
            #expect(!why.isEmpty)
        } else {
            Issue.record("it started in a folder that cannot be")
        }
    }
}

@Suite struct FingerprintTests {
    @Test func aFingerprintIsShownInGroupsAndSpokenByCharacter() {
        let key = "9f3a62c104bed7e55a10c8f23b97e46d71a80c5fb2d94e638f17a05cd3b46e29"
        #expect(Fingerprint.grouped(key) == "9f3a 62c1 04be d7e5 5a10 c8f2 3b97 e46d\n71a8 0c5f b2d9 4e63 8f17 a05c d3b4 6e29")
        #expect(Fingerprint.grouped("abcdef") == "abcd ef")
        #expect(Fingerprint.grouped("") == "")
        #expect(Fingerprint.spoken("9f3a62c1") == "9 f 3 a, 6 2 c 1")
    }
}
