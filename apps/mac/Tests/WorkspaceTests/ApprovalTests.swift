import Foundation
import Testing
@testable import Workspace

/// A core that takes a request to join back, or says why it could not.
private final class FakeCore: Withdrawing {
    var failure: Core.Failure?
    private(set) var asked = 0

    func withdrawRequest() async throws {
        asked += 1
        if let failure { throw failure }
    }
}

/// A device joining an org that approves each new device (spec 5.3, 10.2): it waits, holding
/// nothing of the org, until it is approved; turned down, the person is told; and the person
/// may take the request back.
@Suite struct ApprovalTests {
    private func account(_ id: String, _ kind: String, org: String = "Northwind") -> Account {
        Account(id: id, connection: .init(kind: kind), orgName: org, user: "u-\(id)", userName: "Ada Lovelace")
    }

    /// A session on the real core, in a folder and with settings of its own; `body` is given
    /// its settings too, to see what it keeps.
    private func withSession(_ body: @MainActor (Session, UserDefaults) async throws -> Void) async throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "approval-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let suite = "approval-\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let session = Session(
            settings: Settings(dataDirectory: folder, keys: .files),
            alerts: OrgAlerts(centre: OrgTests.Centre(), shared: nil), defaults: defaults
        )
        await session.start()
        #expect(session.state == .joining)
        defer { session.stop() }
        try await body(session, defaults)
    }

    private func eventually(_ what: String, _ check: () -> Bool) async throws {
        for _ in 0..<100 {
            if check() { return }
            try await Task.sleep(for: .milliseconds(50))
        }
        Issue.record("never came: \(what)")
    }

    @Test func theCoreSaysADeviceWaits() throws {
        let read = try Core.decoder.decode(Account.self, from: Data("""
        {"id": "a1", "connection": {"kind": "waitingForApproval"}, "orgName": "Northwind", "orgFingerprint": "ab", "host": "scribant.northwind.example", "user": "u1", "userName": "", "device": "d1", "cursor": 0, "pending": 0, "getting": null}
        """.utf8))
        #expect(read.waiting)
        for kind in ["connecting", "catchingUp", "live", "offline", "orgKeyMismatch", "signInRefused"] {
            #expect(!account("a1", kind).waiting)
        }
        #expect(OrgRules.status(of: read) == "Waiting for approval")
        // It is not that the org cannot be reached: nothing is wrong.
        #expect(!OrgRules.unreachable(read))
    }

    @Test func anOrgThatWaitsShowsItsPageUntilItIsApproved() async throws {
        try await withSession { session, _ in
            // Joined with a name of the person's choosing: the org waits, as the only org.
            let org = try #require(session.joined(account("a1", "waitingForApproval"), as: "Ada’s Mac"))
            #expect(session.state == .ready)
            #expect(org.waiting)
            #expect(session.entered.isEmpty)
            #expect(session.front === org)
            #expect(session.deviceName(in: org) == "Ada’s Mac")

            // Still waiting however often the core says so.
            org.took(account("a1", "waitingForApproval"))
            #expect(org.waiting)
            // Another account's news is not this org's.
            org.took(account("a2", "live"))
            #expect(org.waiting)

            // Approved, it signs in by itself: the page gives way to the org.
            for kind in ["connecting", "catchingUp", "live"] {
                org.took(account("a1", kind))
                #expect(!org.waiting)
            }
            #expect(session.entered.map(\.id) == ["a1"])
        }
    }

    @Test func anOrgThatWaitsIsNotTheOneInFrontWhileThereIsAnother() async throws {
        try await withSession { session, defaults in
            let north = try #require(session.joined(account("a1", "live")))
            #expect(session.front === north)
            let harbour = try #require(session.joined(account("a2", "waitingForApproval", org: "Harbour Studio"), as: "Ada’s Mac"))
            #expect(session.orgs.map(\.id) == ["a1", "a2"])
            // Go To, Settings and Every Org are about the orgs this Mac is in.
            #expect(session.entered.map(\.id) == ["a1"])
            #expect(session.front === north)
            session.cameForward(harbour)
            #expect(session.front === north)
            #expect(defaults.string(forKey: Session.frontKey) == "a1")
            // A device that joined without waiting keeps no name.
            #expect(defaults.dictionary(forKey: Session.joinedAsKey) as? [String: String] == ["a2": "Ada’s Mac"])
        }
    }

    @Test func aMacTurnedDownIsToldSoWithWhatItStillKnows() async throws {
        try await withSession { session, defaults in
            session.joined(account("a1", "waitingForApproval"), as: "Ada’s Mac")
            // The core says the org turned this Mac down, as it would.
            let core = try #require(session.core)
            core.receive(Data(#"{"event":"change","change":{"kind":"accountRemoved","account":"a1","reason":"turnedDown"}}"#.utf8))
            try await eventually("the account's removal") { session.orgs.isEmpty }
            // Back to joining, but first the page that says so, with the org and the name.
            #expect(session.state == .joining)
            let turnedDown = OrgGone(id: "a1", org: "Northwind", device: "Ada’s Mac")
            #expect(session.gone == [turnedDown])
            #expect(defaults.dictionary(forKey: Session.joinedAsKey) == nil)
            // Start Again: joining shows.
            session.told(turnedDown)
            #expect(session.gone.isEmpty)
            #expect(session.state == .joining)
        }
    }

    @Test func aMacTurnedDownByOneOrgKeepsItsOthers() async throws {
        try await withSession { session, _ in
            session.joined(account("a1", "live"))
            session.joined(account("a2", "waitingForApproval", org: "Harbour Studio"), as: "Ada’s Mac")
            await session.left("a2", because: "turnedDown")
            #expect(session.state == .ready)
            #expect(session.orgs.map(\.id) == ["a1"])
            let turnedDown = OrgGone(id: "a2", org: "Harbour Studio", device: "Ada’s Mac")
            #expect(session.gone == [turnedDown])
            // The window that says so is brought forward once, and not again.
            #expect(session.goneToShow() == turnedDown)
            #expect(session.goneToShow() == nil)
            #expect(session.gone == [turnedDown])
            session.told(turnedDown)
            #expect(session.gone.isEmpty && session.goneToShow() == nil)
            #expect(session.state == .ready)
        }
    }

    @Test func aDemoThatEndedSaysSoAndKeepsNothing() async throws {
        try await withSession { session, _ in
            var demo = account("a1", "live", org: "Foundation Inc.")
            demo.endsAt = .now
            session.joined(demo)
            let core = try #require(session.core)
            core.receive(Data(#"{"event":"change","change":{"kind":"accountRemoved","account":"a1","reason":"demoEnded"}}"#.utf8))
            try await eventually("the account's removal") { session.orgs.isEmpty }
            #expect(session.state == .joining)
            let gone = try #require(session.gone.first)
            #expect(gone.org == "Foundation Inc." && gone.why == .demoEnded && session.gone.count == 1)
            session.told(gone)
            #expect(session.gone.isEmpty)
        }
    }

    @Test func aDemoSaysWhenItEnds() throws {
        let read = try Core.decoder.decode(Account.self, from: Data("""
        {"id": "a1", "connection": {"kind": "live"}, "orgName": "Foundation Inc.", "user": "u1", "userName": "Ada", "device": "d1", "orgFingerprint": "ab", "pending": 0, "endsAt": "2027-01-05T14:10:00Z"}
        """.utf8))
        let at = try #require(read.endsAt)
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try #require(TimeZone(identifier: "UTC"))
        let hour = 3600.0
        #expect(DemoWords.ends(at, now: at.addingTimeInterval(-24 * hour), calendar: calendar).hasPrefix("Demo · ends tomorrow at 2:10"))
        #expect(DemoWords.ends(at, now: at.addingTimeInterval(-2 * hour), calendar: calendar).hasPrefix("Demo · ends today at 2:10"))
        #expect(account("a1", "live").endsAt == nil)
    }

    @Test func aRequestTakenBackOrADeviceRevokedNeedsNoPage() async throws {
        try await withSession { session, defaults in
            // Withdrawn: the person asked for it, and goes back to joining.
            session.joined(account("a1", "waitingForApproval"), as: "Ada’s Mac")
            let core = try #require(session.core)
            core.receive(Data(#"{"event":"change","change":{"kind":"accountRemoved","account":"a1","reason":"withdrawn"}}"#.utf8))
            try await eventually("the account's removal") { session.orgs.isEmpty }
            #expect(session.state == .joining)
            #expect(session.gone.isEmpty)
            #expect(defaults.dictionary(forKey: Session.joinedAsKey) == nil)

            // With another org, only the one withdrawn goes, as one removed does.
            session.joined(account("a1", "live"))
            session.joined(account("a2", "waitingForApproval", org: "Harbour Studio"), as: "Ada’s Mac")
            await session.left("a2", because: "withdrawn")
            #expect(session.state == .ready && session.orgs.map(\.id) == ["a1"])
            #expect(session.gone.isEmpty)

            // Revoked, or removed here, as before: gone, with no page.
            core.receive(Data(#"{"event":"change","change":{"kind":"accountRemoved","account":"a1","reason":"revoked"}}"#.utf8))
            try await eventually("the account's removal") { session.orgs.isEmpty }
            #expect(session.state == .joining && session.gone.isEmpty)
            // An account this Mac does not hold is nobody's to remove.
            await session.left("nobody", because: "turnedDown")
            #expect(session.gone.isEmpty)
        }
    }

    @Test func aNameThatWasNotKeptIsThisMacsOwn() async throws {
        try await withSession { session, defaults in
            // As when it joined before the name was kept, or with another tool.
            let org = try #require(session.joined(account("a1", "waitingForApproval")))
            #expect(defaults.dictionary(forKey: Session.joinedAsKey) == nil)
            #expect(session.deviceName(in: org) == JoinModel.thisDevice)
        }
    }

    @Test func cancellingTakesTheRequestBackAndStaysIfItCannot() async {
        let core = FakeCore()
        var withdrawn = 0
        let model = WaitingModel(core: core) { withdrawn += 1 }
        #expect(!model.busy && model.failure == nil)

        // Offline: the server was not told, so the device still waits, and the page says why.
        core.failure = Core.Failure(kind: .unreachable, message: "no route to host")
        await model.cancel()
        #expect(core.asked == 1)
        #expect(withdrawn == 0)
        #expect(model.failure == "The server could not be reached. no route to host")
        #expect(!model.busy)

        // Tried again with the server there: taken back, and the failure is gone.
        core.failure = nil
        await model.cancel()
        #expect(core.asked == 2)
        #expect(withdrawn == 1)
        #expect(model.failure == nil && !model.busy)
    }

    @Test func cancellingAsksTheCoreToWithdrawTheRequest() async throws {
        try await withSession { session, _ in
            let org = try #require(session.joined(account("a1", "waitingForApproval"), as: "Ada’s Mac"))
            let model = WaitingModel(core: org.core) { await session.left(org.id, because: "withdrawn") }
            // The real core knows the request, and that this folder holds no such account: one
            // it did not know would be refused as no request at all.
            await model.cancel()
            #expect(model.failure == Core.Failure(kind: .noAccount, message: "").said)
            // It failed, so the org stays, waiting.
            #expect(session.orgs.map(\.id) == ["a1"] && org.waiting)
            #expect(session.state == .ready)
        }
    }

    @Test func thePagesSayWhatWasApproved() {
        #expect(ApprovalWords.platform == "Mac" && ApprovalWords.symbol == "laptopcomputer")
        #expect(ApprovalWords.approves(org: "Northwind") == "Northwind approves each new device before it can connect. Its Owners and Admins have been told about this one.")
        #expect(ApprovalWords.opens(org: "Northwind") == "You can leave this window open. Northwind opens here as soon as this Mac is approved.")
        #expect(ApprovalWords.hurry == "To hurry it along, ask an Owner or Admin to open Admin › Devices, where this Mac waits at the top.")
        let cancelling = ApprovalWords.cancelling(org: "Northwind")
        #expect(cancelling.title == "Cancel the request to join Northwind?")
        #expect(cancelling.body == "This Mac is removed from the org’s devices. You can join again with a new code.")
        #expect(ApprovalWords.notApproved == "This Mac Wasn’t Approved")
        #expect(ApprovalWords.turnedDown(org: "Northwind") == "An Owner or Admin of Northwind turned this Mac down. Nothing of Northwind is kept on it.")
        #expect(ApprovalWords.mistake == "If this is a mistake, ask an Owner or Admin for a new invitation, then join again.")
    }
}
