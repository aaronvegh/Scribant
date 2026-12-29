import Foundation
import Testing
@testable import Workspace

/// The core, linked into the test as it is into the app.
@Suite struct CoreTests {
    @Test func timesAreReadWithAnyFraction() {
        let whole = Core.date("2026-06-18T15:58:29Z")
        #expect(whole == Date(timeIntervalSince1970: 1_781_798_309))
        #expect(Core.date("2026-06-18T15:58:29.1Z") == whole?.addingTimeInterval(0.1))
        #expect(Core.date("2026-06-18T15:58:29.166Z") == whole?.addingTimeInterval(0.166))
        #expect(Core.date("2026-06-18T11:58:29.5-04:00") == whole?.addingTimeInterval(0.5))
        #expect(Core.date("yesterday") == nil)
    }

    /// Whether a place is on this Mac, as the core's `holding` query says it (decision 0184);
    /// the same lines the core's own test writes.
    @Test func whetherAPlaceIsHereIsRead() throws {
        func read(_ json: String) throws -> Holding { try Core.decoder.decode(Holding.self, from: Data(json.utf8)) }
        let held = try read(#"{"name":"releases","state":{"kind":"held"}}"#)
        #expect(held.name == "releases" && held.getting == nil && !held.missing)
        let getting = try read(#"{"name":"releases","state":{"kind":"getting","received":120,"total":200}}"#)
        #expect(getting.getting?.received == 120 && getting.getting?.total == 200)
        let unsized = try read(#"{"name":null,"state":{"kind":"getting","received":0,"total":null}}"#)
        #expect(unsized.name == nil && unsized.getting?.received == 0 && unsized.getting?.total == nil)
        let missing = try read(#"{"name":"Research","state":{"kind":"missing"}}"#)
        #expect(missing.missing && missing.getting == nil)
        let unavailable = try read(#"{"name":null,"state":{"kind":"unavailable"}}"#)
        #expect(!unavailable.missing && unavailable.getting == nil)
        #expect(Holding.query("x")["kind"] as? String == "holding" && Holding.query("x")["id"] as? String == "x")
    }

    @Test func aNewFolderHoldsNoAccount() async throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "core-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let core = try Core(dataDirectory: folder, keys: .files)
        let accounts: [Account] = try await core.request("accounts")
        #expect(accounts.isEmpty)
        // What the core refuses comes back as an error, under the request it answers.
        await #expect(throws: Core.Failure.self) {
            try await core.perform("read", ["account": "nobody", "query": ["kind": "conversations"]])
        }
        await #expect(throws: Core.Failure.self) {
            try await core.perform("no-such-thing")
        }
        core.stop()
        // Stopped, it answers nothing more, and says so.
        await #expect(throws: Core.Failure.self) {
            try await core.perform("accounts")
        }
    }

    @Test func aStartThatFailsSaysWhy() {
        let nowhere = URL(fileURLWithPath: "/dev/null/no-folder-here")
        #expect {
            _ = try Core(dataDirectory: nowhere, keys: .files)
        } throws: { error in
            !((error as? Core.Failure)?.message.isEmpty ?? true)
        }
    }

    @Test func settingsFollowTheEnvironment() {
        let named = Settings.fromEnvironment(["SCRIBANT_DATA_DIR": "/tmp/there"])
        #expect(named.dataDirectory.path == "/tmp/there")
        if case .files = named.keys {} else { Issue.record("a named folder keeps its keys in files") }
        let own = Settings.fromEnvironment([:])
        if case .apple = own.keys {} else { Issue.record("the app's own folder keeps its keys in the keychain") }
    }

    @Test func aLinkIntoTheOrgLeadsToWhereTheThingIsShown() {
        // A link names an object by its id; a mention's link names a person, and leads nowhere.
        #expect(OrgLinks.object("coldline:01a272a2-007c-7345-aa18-49bf0fdee0c9") == "01a272a2-007c-7345-aa18-49bf0fdee0c9")
        #expect(OrgLinks.object("coldline:user/01a272a2-007c-7345-aa18-49bf0fdee0c9") == nil && OrgLinks.object("coldline:here") == nil)
        // The scheme must begin the link, and an id must follow it at once.
        let scheme = DocsModel.link
        #expect(OrgLinks.object("https://example.com/" + scheme + "01a2") == nil && OrgLinks.object(scheme) == nil && OrgLinks.object(scheme + "//01a2") == nil)
        func found(_ id: String, _ type: String, in parent: String? = nil, conversation: String? = nil) -> OrgLinks.Found {
            OrgLinks.Found(id: id, type: type, parent: parent, conversation: conversation)
        }
        let channel = found("c1", "coldline.chat.channel", in: "s1")
        let space = found("s1", "coldline.space")
        let folder = found("f1", "coldline.files.folder", in: "s1")
        #expect(OrgLinks.destination(of: channel) == .conversation("c1"))
        // A message is shown in its conversation; a reply, in its thread's.
        let message = found("m1", "coldline.chat.message", in: "c1")
        #expect(OrgLinks.destination(of: message, above: [channel, space]) == .message("m1", conversation: "c1", thread: nil))
        #expect(OrgLinks.destination(of: found("m2", "coldline.chat.message", in: "m1"), above: [message, channel]) == .message("m2", conversation: "c1", thread: "m1"))
        #expect(OrgLinks.destination(of: message) == nil)
        // Mail: an item in its conversation, in its mailbox.
        #expect(OrgLinks.destination(of: found("i2", "coldline.mail.item", in: "box", conversation: "i1")) == .mail(conversation: "i1", mailbox: "box"))
        #expect(OrgLinks.destination(of: found("i1", "coldline.mail.item", in: "box")) == .mail(conversation: "i1", mailbox: "box"))
        #expect(OrgLinks.destination(of: found("box", "coldline.mail.mailbox")) == .mailbox("box"))
        // Issues: a comment leads to its issue, a milestone to its list.
        #expect(OrgLinks.destination(of: found("b1", "coldline.issues.issue", in: "l1")) == .issue("b1"))
        #expect(OrgLinks.destination(of: found("k1", "coldline.issues.comment", in: "b1")) == .issue("b1"))
        #expect(OrgLinks.destination(of: found("l1", "coldline.issues.list")) == .issueList("l1"))
        #expect(OrgLinks.destination(of: found("ms", "coldline.issues.milestone", in: "l1")) == .issueList("l1"))
        // Docs: a document in its own window, a folder or a space in the browser, a file in
        // the folder it is in. A file anywhere else, as one a message attaches, opens in its app.
        #expect(OrgLinks.destination(of: found("d1", "coldline.docs.document", in: "f1")) == .document("d1"))
        #expect(OrgLinks.destination(of: folder) == .folder("f1") && OrgLinks.destination(of: space) == .folder("s1"))
        #expect(OrgLinks.destination(of: found("x1", "coldline.files.file", in: "f1"), above: [folder, space]) == .fileInDocs("x1", folder: "f1"))
        #expect(OrgLinks.destination(of: found("x2", "coldline.files.file", in: "att"), above: [found("att", "coldline.files.attachments")]) == .file("x2"))
        #expect(OrgLinks.destination(of: found("x3", "coldline.files.file")) == .file("x3"))
        #expect(OrgLinks.destination(of: found("u1", "coldline.unknown")) == nil)
    }
}
