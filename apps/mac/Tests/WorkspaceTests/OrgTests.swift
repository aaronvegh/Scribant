import Foundation
import Testing
@testable import Workspace

/// More than one org on this Mac (spec 9.4): how each is told apart, said and alerted.
@Suite struct OrgTests {
    private func account(_ kind: String, pending: Int = 0) -> Account {
        var account = Account(id: "a1", connection: .init(kind: kind), orgName: "Northwind", user: "u1", userName: "Ada Lovelace")
        account.pending = pending
        return account
    }

    @Test func anOrgsColourIsPickedAsTheOtherAppsPickIt() {
        // As packages/ui's orgColor.test.ts checks it.
        #expect(OrgRules.colourIndex(fingerprint: "00000000") == 0)
        #expect(OrgRules.colourIndex(fingerprint: "00000003") == 3)
        #expect(OrgRules.colourIndex(fingerprint: "0000000a") == 10 % OrgRules.colours.count)
        let key = "3fa85f6457174562b3fc2c963f66afa6a1b2c3d4e5f60718293a4b5c6d7e8f90"
        #expect(OrgRules.colourIndex(fingerprint: key) == Int(UInt32(0x3fa8_5f64) % 8))
        let seen = Set((0..<OrgRules.colours.count).map { OrgRules.colourIndex(fingerprint: String(format: "%08x", $0)) })
        #expect(seen.count == OrgRules.colours.count)
        #expect(OrgRules.colourIndex(fingerprint: "") == 0)
        #expect(OrgRules.colourIndex(fingerprint: "zz") == 0)
        // The largest lead is still a colour: the first 32 bits, not a signed number.
        #expect(OrgRules.colourIndex(fingerprint: "ffffffff") == Int(UInt32.max % 8))
    }

    @Test func anOrgSaysHowItIsOnlyWhenThereIsSomethingToSay() {
        #expect(OrgRules.status(of: account("live")) == nil)
        #expect(OrgRules.status(of: account("live", pending: 2)) == "2 changes waiting to send")
        #expect(OrgRules.status(of: account("offline")) == "Offline")
        #expect(OrgRules.status(of: account("offline", pending: 3)) == "Offline · 3 changes waiting to send")
        #expect(OrgRules.status(of: account("connecting")) == "Connecting…")
        #expect(OrgRules.status(of: account("catchingUp")) == "Catching up…")
        #expect(OrgRules.status(of: account("orgKeyMismatch")) == "Its key has changed: not connecting")
        #expect(OrgRules.status(of: account("signInRefused")) == "This Mac’s sign-in was refused")
        #expect(OrgRules.unreachable(account("offline")) && OrgRules.unreachable(account("signInRefused")))
        #expect(!OrgRules.unreachable(account("connecting")) && !OrgRules.unreachable(account("live")))
    }

    @Test func windowsAreNamedWithTheirOrgOnceThereAreTwo() {
        #expect(OrgRules.windowName("Chat", org: "Northwind", orgs: 1) == "Chat")
        #expect(OrgRules.windowName("Chat", org: "Northwind", orgs: 2) == "Chat — Northwind")
        #expect(OrgRules.windowName("", org: "Northwind", orgs: 2) == "Northwind")
        #expect(OrgRules.initials(of: "Harbour Studio") == "HS")
        #expect(OrgRules.initials(of: "northwind") == "N")
        #expect(OrgRules.initials(of: "The Big Green Co") == "TB")
    }

    @Test func removingSaysWhatGoesAndWhatStays() {
        let none = OrgRemoval.words(org: "Harbour Studio", pending: 0)
        #expect(none.title == "Remove “Harbour Studio” from This Mac?")
        #expect(!none.body.contains("haven’t been sent"))
        #expect(none.body.contains("stays on Harbour Studio’s list of devices"))
        let some = OrgRemoval.words(org: "Harbour Studio", pending: 4)
        #expect(some.body.contains("4 changes you made haven’t been sent and will be lost."))
    }

    @Test func mutingAnOrgSaysTheOthersAlertAsTheyDid() {
        #expect(NotificationWords.mute(org: "Harbour Studio", others: []) == "Mute notifications on this Mac")
        #expect(NotificationWords.mute(org: "Harbour Studio", others: ["Northwind"]) == "Mute Harbour Studio on this Mac")
        #expect(NotificationWords.muted(others: []).hasPrefix("Notifications still arrive and are listed. Your other devices"))
        #expect(NotificationWords.muted(others: ["Northwind"]).hasPrefix("Its notifications still arrive and are listed. Northwind’s alerts are as they were."))
        #expect(NotificationWords.muted(others: ["Northwind", "Acme"]).contains("Alerts from Northwind and Acme are as they were."))
    }

    @Test func windowsKeptFromBeforeOrgsOpenInTheOrgInFront() throws {
        let decoder = JSONDecoder()
        // A document's window kept its id alone; now it keeps its org too.
        #expect(try decoder.decode(OrgItem.self, from: Data(#""d1""#.utf8)) == OrgItem(org: "", id: "d1"))
        let item = OrgItem(org: "a1", id: "d1")
        #expect(try decoder.decode(OrgItem.self, from: JSONEncoder().encode(item)) == item)
        // A conversation's window kept no account.
        let old = try decoder.decode(MailMessageRef.self, from: Data(#"{"conversation": "c1", "mailbox": "m1"}"#.utf8))
        #expect(old == MailMessageRef(account: "", conversation: "c1", mailbox: "m1"))
        let ref = MailMessageRef(account: "a1", conversation: "c1", mailbox: nil)
        #expect(try decoder.decode(MailMessageRef.self, from: JSONEncoder().encode(ref)) == ref)
    }

    /// A notification centre that keeps what it is asked.
    final class Centre: Alerting {
        var posted: [(id: String, group: String, notification: String)] = []
        var badges: [Int] = []
        var authorized = 0
        var onOpen: ((String, String, String) -> Void)?

        func authorize() { authorized += 1 }
        func post(_ alert: AlertText, id: String, group: String, notification: String, object: String) {
            posted.append((id, group, notification))
        }
        func badge(_ count: Int) { badges.append(count) }
        func turnedOff() async -> Bool { false }
    }

    @Test func everyOrgAlertsThroughTheOneCentre() {
        let centre = Centre()
        let alerts = OrgAlerts(centre: centre)
        let north = alerts.of("north")
        let harbour = alerts.of("harbour")

        // The Dock's count is every org's unread together.
        north.badge(2)
        harbour.badge(3)
        #expect(centre.badges.last == 5)
        #expect(alerts.total == 5)

        // Each org's alerts are grouped under it, whatever group it asked for.
        harbour.post(AlertText(title: "t", subtitle: "Harbour", body: "b"), id: "harbour/n1", group: "anything", notification: "n1", object: "o1")
        #expect(centre.posted.last?.group == "harbour")

        // A click goes to the org whose alert it was, once it says how it opens one.
        var opened: [String] = []
        north.onOpen = { notification, _, org in opened.append("\(org):\(notification)") }
        centre.onOpen?("n1", "o1", "harbour")
        #expect(opened.isEmpty)
        harbour.onOpen = { notification, _, org in opened.append("\(org):\(notification)") }
        #expect(opened == ["harbour:n1"])
        centre.onOpen?("n2", "o2", "north")
        #expect(opened == ["harbour:n1", "north:n2"])

        // An org that leaves takes its count with it, and nothing of it opens.
        alerts.forget("harbour")
        #expect(centre.badges.last == 2)
        centre.onOpen?("n3", "o3", "harbour")
        #expect(opened == ["harbour:n1", "north:n2"])
    }

    @Test func eachOrgsCountIsKeptForThePushExtensionByItsDevice() throws {
        let suite = "org-alerts-\(UUID().uuidString)"
        let shared = try #require(UserDefaults(suiteName: suite))
        defer { shared.removePersistentDomain(forName: suite) }
        // One left by an account no longer on the phone.
        shared.set(7, forKey: "unread.gone")
        shared.set("kept", forKey: "other")

        let alerts = OrgAlerts(centre: Centre(), shared: shared)
        let north = alerts.of("north", device: "d-north")
        let harbour = alerts.of("harbour", device: "d-harbour")
        north.badge(2)
        harbour.badge(3)
        let counts = { shared.dictionaryRepresentation().filter { $0.key.hasPrefix("unread.") } as? [String: Int] }
        #expect(counts() == ["unread.d-north": 2, "unread.d-harbour": 3])
        #expect(shared.string(forKey: "other") == "kept")

        north.badge(0)
        alerts.forget("harbour")
        #expect(counts() == ["unread.d-north": 0])
    }
}
