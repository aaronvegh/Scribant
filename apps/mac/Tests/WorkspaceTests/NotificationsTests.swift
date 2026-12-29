import Foundation
import Testing
@testable import Workspace

/// Alerts, the Dock's count and a click on an alert (spec 8.6, decision 0048), with a
/// notification centre that only keeps what it is asked.
@Suite struct NotificationsTests {
    final class Centre: Alerting {
        var authorized = 0
        var posted: [(alert: AlertText, id: String, group: String, notification: String, object: String)] = []
        var badges: [Int] = []
        var onOpen: ((String, String, String) -> Void)?

        func authorize() { authorized += 1 }
        func post(_ alert: AlertText, id: String, group: String, notification: String, object: String) {
            posted.append((alert, id, group, notification, object))
        }
        func badge(_ count: Int) { badges.append(count) }
        func turnedOff() async -> Bool { false }
    }

    private func notification(_ trigger: String, id: String = "n1", object: String = "o1", actor: String? = nil, read: Bool = false, title: String? = nil, text: String? = nil) -> OrgNotification {
        OrgNotification(id: id, object: object, trigger: trigger, actor: actor, title: title, text: text, alert: true, read: read, pending: false)
    }

    private func words(_ trigger: String, actor: String? = nil, about: NotificationAbout = NotificationAbout(name: nil, place: .named("general"))) -> [String] {
        let said = AlertWords.words(for: notification(trigger), actor: actor, about: about)
        return [said.title, said.body]
    }

    @Test func eachKindIsWordedAsThePhoneWordsIt() {
        // As crates/scribant-push-extension's words.rs words each.
        #expect(words("mention", actor: "Ada") == ["Ada mentioned you", "in general"])
        #expect(words("mention") == ["You were mentioned", "in general"])
        #expect(words("share", actor: "Ada", about: NotificationAbout(name: "Plan", place: .named("Plan"))) == ["Ada shared something with you", "Plan"])
        #expect(words("message", actor: "Ada", about: NotificationAbout(name: nil, place: .nameless)) == ["Ada sent you a message", "in Untitled"])
        #expect(words("reply") == ["New reply in a thread", "in general"])
        #expect(words("activity", actor: "Ada") == ["Ada posted", "in general"])
        #expect(words("mail", about: NotificationAbout(name: "Invoice", place: .named("Invoice"))) == ["You have new mail", "Invoice"])
        #expect(words("reminder", about: NotificationAbout(name: "Call Ben", place: .named("Call Ben"))) == ["Reminder", "Call Ben"])
        #expect(words("not_sent") == ["Your scheduled message wasn’t sent", "It’s still a draft in general"])
        // For those who run the org (spec 4.11, 10.1).
        #expect(words("device_waiting", actor: "Ben") == ["Ben’s new device is waiting for approval", "Approve it or turn it down in Admin, under Devices."])
        #expect(words("device_waiting") == ["A new device is waiting for approval", "Approve it or turn it down in Admin, under Devices."])
        #expect(words("emergency_access", actor: "Dee", about: NotificationAbout(name: "Board", place: .named("Board"))) == ["Dee took emergency access", "Board"])
        #expect(words("emergency_request", actor: "Dee") == ["Dee asks for emergency access", "Approve or refuse it in Admin, under Emergency Access."])
        #expect(words("something new", actor: "Ada", about: NotificationAbout(name: "general", place: .named("general"))) == ["New notification", "general"])
    }

    @Test func aDirectConversationIsNotNamedAndAnAppSpeaksForItself() {
        // A direct conversation has no name: the title says enough (decision 0154).
        #expect(words("message", actor: "Ada", about: NotificationAbout(name: nil, place: .direct)) == ["Ada sent you a message", ""])
        #expect(words("not_sent", about: NotificationAbout(name: nil, place: .direct)) == ["Your scheduled message wasn’t sent", "It’s still a draft"])
        let app = AlertWords.words(for: notification("app", title: "Build failed", text: "main"), actor: nil, about: .unknown)
        #expect(app == ("Build failed", "main"))
        let bare = AlertWords.words(for: notification("app"), actor: nil, about: .unknown)
        #expect(bare == ("An app notified you", "Untitled"))
    }

    @Test func aBurstIsOneAlertSayingHowMany() {
        let about = NotificationAbout(name: nil, place: .named("general"))
        let one = AlertWords.alert(for: notification("mention"), count: 1, actor: "Ada", about: about, org: "Acme")
        #expect(one == AlertText(title: "Ada mentioned you", subtitle: "Acme", body: "in general"))
        let three = AlertWords.alert(for: notification("mention"), count: 3, actor: "Ada", about: about, org: "Acme")
        #expect(three == AlertText(title: "3 new notifications", subtitle: "Acme", body: "Ada mentioned you"))
    }

    @Test func whatArrivesIsAlertedCountedAndOpened() async throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "notifications-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let core = try Core(dataDirectory: folder, keys: .files)
        defer { core.stop() }
        let centre = Centre()
        let away = Away(after: .seconds(3600))
        let model = NotificationsModel(alerts: centre, away: away)
        let account = Account(id: "a1", connection: .init(kind: "online"), orgName: "Acme", user: "u1", userName: "Ben")

        // A click before any window can open anything waits for one.
        await model.use(core.about("a1"), account, names: Names())
        #expect(centre.authorized == 1)
        // The account is not on this Mac, so the core lists nothing: what it would say is
        // given here as it would come.
        model.apply([notification("mention", id: "n1"), notification("share", id: "n2", read: true), notification("mail", id: "n3")])
        #expect(model.unread == 2)
        #expect(centre.badges.last == 2)

        // The core says a notification arrived that alerts: it is posted, grouped by org, with
        // what a click on it opens. The Mac holds nothing of it, so it says less.
        let line = #"{"event":"change","change":{"kind":"notified","account":"a1","count":1,"latest":{"id":"n4","object":"o4","trigger":"mention","app":null,"actor":null,"title":null,"text":null,"alert":true,"read":false,"at":"2026-12-14T10:00:00Z","pending":false}}}"#
        core.receive(Data(line.utf8))
        try await eventually { centre.posted.count == 1 }
        let posted = try #require(centre.posted.first)
        #expect(posted.alert == AlertText(title: "You were mentioned", subtitle: "Acme", body: "in Untitled"))
        #expect(posted.id == "a1/n4" && posted.group == "a1" && posted.notification == "n4" && posted.object == "o4")
        // Another account's is not this org's to show.
        core.receive(Data(line.replacingOccurrences(of: #""account":"a1""#, with: #""account":"a2""#).utf8))
        try await Task.sleep(for: .milliseconds(200))
        #expect(centre.posted.count == 1)

        // A click: what it is about opens once a window says how.
        var opened: [String] = []
        centre.onOpen?("n4", "o4", "a1")
        #expect(opened.isEmpty)
        model.opensWith { opened.append($0) }
        try await eventually { opened == ["o4"] }
        centre.onOpen?("n1", "o1", "a1")
        try await eventually { opened == ["o4", "o1"] }

        // The org leaves this Mac: no count is left on the Dock, and nothing more is shown.
        await model.use(nil, nil, names: Names())
        #expect(model.unread == 0)
        #expect(centre.badges.last == 0)
        core.receive(Data(line.utf8))
        try await Task.sleep(for: .milliseconds(200))
        #expect(centre.posted.count == 1)
    }

    @Test func thePersonIsAwayAfterAWhileOrOnceHiddenAndBackAtTheirNextUse() async throws {
        let away = Away(after: .milliseconds(200))
        var said: [Bool] = []
        away.start { said.append($0) }
        defer { away.stop() }
        // Used, then left.
        away.used()
        #expect(said.isEmpty)
        try await eventually { said == [false] }
        // Back.
        away.used()
        #expect(said == [false, true])
        // Hidden: away at once, and said once.
        away.hidden()
        #expect(said == [false, true, false])
        try await Task.sleep(for: .milliseconds(400))
        #expect(said == [false, true, false])
        away.used()
        #expect(said == [false, true, false, true])
        // Stopped, it says nothing.
        away.stop()
        away.hidden()
        #expect(said == [false, true, false, true])
    }

    @Test func aTapOpensWhatItsAlertIsForPostedHereOrPushed() throws {
        // Posted here: at the top, grouped under its org.
        let posted = try #require(SystemAlerts.tapped(["notification": "n1", "object": "o1"], group: "north"))
        #expect([posted.notification, posted.object, posted.group] == ["n1", "o1", "north"])
        // Pushed: as the Notification Service Extension wrote it, with its account.
        let pushed = try #require(SystemAlerts.tapped(["a": "d1", "n": "n2", "scribant": ["account": "harbour", "notification": "n2", "object": "o2"]], group: "anything"))
        #expect([pushed.notification, pushed.object, pushed.group] == ["n2", "o2", "harbour"])
        // Pushed but not fetched, as when the extension ran out of time: nothing to open.
        #expect(SystemAlerts.tapped(["a": "d1", "n": "n2"], group: "") == nil)
    }

    /// A build from TestFlight or the App Store has no embedded profile and is `production`; one
    /// from Xcode says in its profile; the simulator is `development` (decision 0144).
    @Test func aPushTokensEnvironmentIsTheBuildsOwn() {
        let production = Data(
            ("signature bytes <?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>"
                + "<key>Entitlements</key><dict><key>aps-environment</key><string>production</string></dict>"
                + "</dict></plist> more signature").utf8)
        let development = Data(String(decoding: production, as: UTF8.self).replacingOccurrences(of: "production", with: "development").utf8)
        #expect(PushAnswer.environment(profile: nil, simulator: false) == "production")
        #expect(PushAnswer.environment(profile: nil, simulator: true) == "development")
        #expect(PushAnswer.environment(profile: production, simulator: false) == "production")
        #expect(PushAnswer.environment(profile: development, simulator: false) == "development")
        #expect(PushAnswer.environment(profile: Data("no plist here".utf8), simulator: false) == "development")
    }

    /// Each org's server is given the token in lower-case hex, an empty one once the person
    /// said no, and nothing after a failure (decision 0144).
    @Test func eachOrgIsGivenTheTokenOrAnEmptyOne() {
        let answer = PushAnswer.of(token: Data([0xa1, 0x0b, 0xff, 0x00]), profile: nil, simulator: true)
        #expect(answer == .token("a10bff00", environment: "development"))
        #expect(answer.given?.token == "a10bff00")
        #expect(answer.given?.environment == "development")
        #expect(PushAnswer.denied.given?.token == "")
        #expect(PushAnswer.failed.given == nil)
    }

    private func eventually(_ check: () -> Bool) async throws {
        for _ in 0..<50 {
            if check() { return }
            try await Task.sleep(for: .milliseconds(50))
        }
        Issue.record("never came")
    }
}
