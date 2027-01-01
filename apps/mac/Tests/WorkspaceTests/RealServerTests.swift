import Foundation
import AppKit
import Testing
import WebKit
@testable import Workspace

/// Joining a real server, with the real core: `apps/mac/join-test.sh` starts the server and
/// names it here. Without it these are skipped.
@Suite(.enabled(if: RealServer.named != nil, "apps/mac/join-test.sh gives the server"))
struct RealServerTests {
    @Test func aMacJoinsAnOrgUsesChatAndMailAndLeaves() async throws {
        let server = try #require(RealServer.named)
        let folder = FileManager.default.temporaryDirectory.appending(path: "join-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }

        let session = Session(settings: Settings(dataDirectory: folder, keys: .files))
        await session.start()
        #expect(session.state == .joining)
        // Joining asks the core about no account.
        let bare = try #require(session.core)
        let model = JoinModel(core: bare, deviceName: "The join test’s Mac") { account, name in session.joined(account, as: name) }

        // The invitation's link, opened from outside the app. The server has a certificate
        // authority of its own, so it is not trusted until its certificate is given.
        await session.open(try #require(URL(string: "scribant://enrol?address=\(server.address)&fingerprint=\(server.fingerprint)&code=\(server.code)")))
        await model.follow(try #require(session.link))
        #expect(model.step == .details)
        #expect(model.failure?.contains("certificate is not trusted") == true)
        model.ownAuthority = true
        model.certificate = server.certificate
        await model.find()
        guard case .org(let org, _, _, let expected) = model.step else {
            Issue.record("the org was not found: \(model.failure ?? "")")
            return
        }
        #expect(org.fingerprint == server.fingerprint)
        #expect(expected == server.fingerprint)

        // Typed by hand, a code the server never made is refused, and nothing is joined.
        let wrong = JoinModel(core: bare, deviceName: "A Mac") { _, _ in Issue.record("joined with a code the server never made") }
        wrong.address = server.address
        wrong.code = "7K3QD-M0XWE-4RT9B-HZ2NV"
        wrong.ownAuthority = true
        wrong.certificate = server.certificate
        await wrong.find()
        wrong.matches = true
        await wrong.join()
        #expect(wrong.failure?.contains("didn’t accept this code") == true)
        #expect(session.state == .joining)

        await model.join()
        #expect(model.failure == nil)
        #expect(session.state == .ready)
        // The org joined, and the core as it sees it.
        let joined = try #require(session.orgs.first)
        #expect(session.orgs.count == 1 && session.front === joined)
        let account = joined.account
        #expect(account.orgName == org.name && account.orgFingerprint == server.fingerprint)
        let core = joined.core

        // Chat shows the org: every org has a home channel, which every member is in.
        let chat = ChatModel()
        await chat.use(core, account)
        #expect(chat.failure == nil)
        #expect(chat.loaded)
        try await eventually("the org's home channel") {
            chat.list.spaces.contains { space in space.channels.contains { $0.name == "home" && $0.joined } }
        }

        // Notifications (spec 8.6): an alert about a channel names it, as this Mac holds it;
        // the server hears when the person has stopped using the Mac, and again when they are
        // back; nothing has been seen that is still unread.
        let homeChannel = try #require(chat.list.spaces.flatMap(\.channels).first { $0.name == "home" })
        let about: NotificationAbout = try await core.request("notificationAbout", ["object": homeChannel.id])
        #expect(about == NotificationAbout(name: "home", place: .named("home")))
        try await core.perform("setActive", ["active": false])
        try await core.perform("setActive", ["active": true])
        #expect(try await core.request("readSeenNotifications", as: Int.self) == 0)
        #expect(joined.notifications.unread == 0)

        // Settings (spec 8.6, 5.3): the person's level, quiet hours and this Mac's mute are
        // kept by the core, and another window reads them as they change.
        let preferences = NotificationPreferences()
        await preferences.use(core, account)
        try await eventually("the notification settings") { preferences.ready }
        #expect(preferences.level == .mentions && preferences.kept?.quietFrom == nil && preferences.kept?.thisDeviceMuted == false)
        let elsewhere = NotificationPreferences()
        await elsewhere.use(core, account)
        preferences.choose(.everything)
        preferences.setQuiet(true)
        try await eventually("the level and quiet hours, kept") {
            elsewhere.level == .everything && elsewhere.kept?.quietFrom == "22:00" && elsewhere.kept?.quietTo == "07:00"
                && elsewhere.kept?.timeZone == TimeZone.current.identifier
        }
        preferences.setFrom("21:30")
        preferences.setMuted(true)
        try await eventually("a later start, and this Mac muted") { elsewhere.kept?.quietFrom == "21:30" && elsewhere.kept?.thisDeviceMuted == true }
        preferences.setMuted(false)
        preferences.setQuiet(false)
        preferences.choose(.mentions)
        try await eventually("the settings as they were") {
            elsewhere.level == .mentions && elsewhere.kept?.quietFrom == nil && elsewhere.kept?.quietTo == nil && elsewhere.kept?.thisDeviceMuted == false
        }
        #expect(preferences.failure == nil)

        // Devices (decisions 0136, 0137): this Mac alone, and a code offered for the next.
        let devices = DevicesModel()
        await devices.use(core, account)
        #expect(devices.devices?.map(\.current) == [true])
        #expect(devices.devices?.first?.name == "The join test’s Mac")
        await devices.add()
        let offer = try #require(devices.offer)
        #expect(!offer.modules.isEmpty && offer.modules.allSatisfy { $0.count == offer.modules.count })
        #expect(!offer.code.isEmpty && offer.address == server.address && offer.expiresAt > .now)
        devices.done()
        #expect(devices.offer == nil && devices.failure == nil)

        // The rest is a function for each app. As one function, all of it took the compiler
        // a quarter of an hour on the CI runner, and then failed there.
        let walk = Walk(session: session, server: server, folder: folder, joined: joined, core: core, account: account, chat: chat)
        let (item, discussed) = try await usesMail(walk)
        let (filed, bugList) = try await usesIssues(walk)
        try await usesDocs(walk, filed: filed, bugList: bugList, homeChannel: homeChannel)
        try await usesChat(walk, item: item, discussed: discussed)
        let plansChannel = try await usesChannels(walk)
        try await runsAdmin(walk)

        // A second org, from a server of its own (spec 9.4), is added beside the first. The
        // first is on this Mac already, so it is not joined again.
        let secondServer = try #require(RealServer.second)
        let adding = JoinModel(
            core: bare, deviceName: "The join test’s Mac", others: session.orgs.map(\.name), known: Set(session.orgs.map(\.account.orgFingerprint))
        ) { account, name in session.joined(account, as: name) }
        #expect(adding.adding)
        adding.address = server.address
        adding.code = server.code
        adding.ownAuthority = true
        adding.certificate = server.certificate
        await adding.find()
        #expect(adding.failure == "\(org.name) is on this Mac already. Choose it in the Go menu.")
        adding.address = secondServer.address
        adding.code = secondServer.code
        adding.certificate = secondServer.certificate
        await adding.find()
        guard case .org(let secondOrg, _, _, _) = adding.step else {
            Issue.record("the second org was not found: \(adding.failure ?? "")")
            return
        }
        #expect(secondOrg.fingerprint == secondServer.fingerprint && secondOrg.name == "Harbour Studio")
        adding.matches = true
        await adding.join()
        #expect(adding.failure == nil)
        #expect(session.orgs.count == 2 && session.state == .ready)
        let harbour = try #require(session.orgs.last)
        #expect(harbour.id != joined.id && harbour.account.orgFingerprint == secondServer.fingerprint)
        // The org just joined is the one the app opens next.
        #expect(session.front === harbour)
        try await eventually("each org's name, from its directory") { harbour.name == "Harbour Studio" && joined.name == org.name }
        #expect(harbour.colour == OrgRules.colour(fingerprint: secondServer.fingerprint))

        // Each org's content is its own: the second's Chat has its own home channel, and none
        // of the first's channels.
        await harbour.start(.chat)
        try await eventually("the second org's home channel") {
            harbour.chat.list.spaces.flatMap(\.channels).contains { $0.name == "home" && $0.joined }
        }
        let harbourHome = try #require(harbour.chat.list.spaces.flatMap(\.channels).first { $0.name == "home" })
        #expect(harbourHome.id != homeChannel.id)
        #expect(harbour.chat.entries[plansChannel] == nil)
        await joined.start(.chat)
        try await eventually("the first org's channels, still its own") { joined.chat.entries[plansChannel] != nil }
        #expect(joined.chat.entries[harbourHome.id] == nil)
        // Each counts its own notifications; the Dock shows them together.
        #expect(session.alerts.total == joined.notifications.unread + harbour.notifications.unread)

        // Removing the first org takes it, and only it, off this Mac.
        try await session.remove(joined)
        #expect(session.orgs.map(\.id) == [harbour.id] && session.state == .ready && session.front === harbour)
        #expect(!joined.chat.loaded && joined.chat.list.spaces.isEmpty)
        let left: [Account] = try await bare.request("accounts")
        #expect(left.map(\.id) == [harbour.id])
        let still: Account = try await harbour.core.request("account")
        #expect(still.orgFingerprint == secondServer.fingerprint)
        #expect(harbour.chat.loaded && harbour.chat.entries[harbourHome.id] != nil)

        // The last org leaving, however it leaves, shows joining again.
        try await bare.perform("remove", ["account": harbour.id])
        try await eventually("joining, shown again") { session.state == .joining }
        #expect(session.orgs.isEmpty && session.front == nil)
        #expect(!harbour.chat.loaded)
        let none: [Account] = try await bare.request("accounts")
        #expect(none.isEmpty)
        session.stop()
    }

    private struct Upload: Decodable { let attachment: String? }

    /// A part of the walk that cannot go on, having said why.
    private struct Stopped: Error {}

    /// What every part of the walk uses.
    private struct Walk {
        let session: Session
        let server: RealServer
        let folder: URL
        let joined: Org
        let core: Core
        let account: Account
        let chat: ChatModel
    }

    private func usesMail(_ walk: Walk) async throws -> (item: String, discussed: (linked: ChatRules.Linked, people: [String])) {
        let folder = walk.folder
        let joined = walk.joined
        let core = walk.core
        let account = walk.account
        // Mail: opening it makes the user's own mailbox, and shows its Inbox.
        await joined.names.use(core)
        let mail = MailModel()
        await mail.use(core, account, names: joined.names)
        try await eventually("the user's own mailbox, at its Inbox") { mail.folder == .inbox && mail.listLoaded }
        let own = try #require(mail.mailbox)
        #expect(own.own)

        // The user writes to themselves, with a file. It comes to the Inbox.
        let plan = folder.appending(path: "plan.txt")
        try Data("The plan, in full.".utf8).write(to: plan)
        let upload: Upload = try await core.request("attachFile", ["path": plan.path])
        let file = try #require(upload.attachment)
        let body: [String: Any] = ["type": "doc", "content": [["type": "paragraph", "content": [["type": "text", "text": "Read the plan."]]]]]
        let item: String = try await core.request("sendMail", ["mail": ["subject": "The plan", "to": [account.user], "body": body, "attachments": [file]] as [String: Any]])
        try await eventually("the mail, in the Inbox") { mail.rows.contains { $0.item == item && !$0.pending } }
        let row = try #require(mail.rows.first { $0.item == item })
        #expect(row.subject == "The plan" && row.attached && row.snippet.contains("Read the plan"))
        #expect(joined.names.name(of: row.from) == joined.names.name(of: account.user))

        // Discuss in Chat, from the list: the mail is read for its row, and links to itself by
        // its subject. With only the user on it, there is nobody to discuss it with.
        let discussed = try #require(await mail.discussion(of: row))
        #expect(discussed.linked == ChatRules.Linked(id: item, kind: .mail, title: "The plan", place: "Mail · from \(joined.names.name(of: row.from))"))
        #expect(discussed.people.isEmpty && mail.failure == nil)

        // Chosen, it is shown, with its file, which is copied out as it was.
        mail.click(row.id, command: false, shift: false)
        mail.selectionChanged()
        try await eventually("the conversation") { mail.thread?.conversation?.items.first?.id == item }
        let shown = try #require(mail.thread?.conversation?.items.first)
        #expect(shown.attachments.map(\.name) == ["plan.txt"])
        #expect(Block.blocks(of: shown.body?.node).count == 1)
        let copy = try await Files(core: core).copy(file, into: folder.appending(path: "opened"))
        #expect(copy.lastPathComponent == "plan.txt")
        #expect(try Data(contentsOf: copy) == Data("The plan, in full.".utf8))

        // A reply is kept as a draft as it is written, taken up again when the conversation
        // is opened again, and sent: the conversation then has two items and no draft.
        #expect(mail.thread?.answered?.id == item)
        mail.thread?.replyText = "Read, **thanks**."
        mail.thread?.replyChanged()
        try await eventually("the reply, kept as a draft") { mail.thread?.conversation?.drafts.first?.mail.replyTo == item }
        #expect(mail.thread?.conversation?.drafts.count == 1)
        mail.selection = []
        mail.selectionChanged()
        #expect((mail.thread?.replyText.isEmpty ?? true))
        mail.click(row.id, command: false, shift: false)
        mail.selectionChanged()
        try await eventually("the reply, taken up again") { mail.thread?.replyText == "Read, **thanks**." }
        mail.thread?.replyText += " See you Tuesday."
        mail.thread?.sendReply()
        #expect((mail.thread?.replyText.isEmpty ?? true))
        try await eventually("the reply, sent") { mail.thread?.conversation?.items.count == 2 && mail.thread?.conversation?.items.last?.pending == false }
        let answer = try #require(mail.thread?.conversation?.items.last)
        #expect(answer.subject == "Re: The plan")
        // It goes where the mail it answers went: to the user, however that was addressed.
        #expect(answer.to == shown.to)
        #expect(Block.blocks(of: answer.body?.node).count == 1)
        try await eventually("no draft left") { mail.thread?.conversation?.drafts.isEmpty == true }

        try await aReplysWindowLeavesTheBoxEmpty(mail)

        // A reply to everyone is written in a window of its own. The reply box under the
        // conversation leaves that draft to its window.
        let thread = try #require(mail.thread)
        let toAll = try #require(await mail.begin(.reply, all: true, in: thread))
        let window = try #require(mail.compose(toAll))
        await window.load()
        #expect(window.fresh && window.mail.replyTo == answer.id && window.mail.subject == "Re: The plan")
        #expect(mail.composing == [toAll])
        window.text = "For everyone."
        window.edited()
        #expect(window.closing == .ask)
        try await eventually("the reply to everyone, kept") { thread.conversation?.drafts.contains { $0.id == toAll && $0.mail.body != nil } == true }
        #expect(thread.replyText.isEmpty)
        await window.discard()
        window.close()
        #expect(mail.composing.isEmpty)
        try await eventually("no draft left") { thread.conversation?.drafts.isEmpty == true }
        // And a reply begun in the box and gone on with in a window is the window's from then.
        thread.replyText = "Half a thought"
        thread.replyChanged()
        try await eventually("the half thought, kept") { thread.conversation?.drafts.count == 1 }
        let half = try #require(thread.conversation?.drafts.first?.id)
        let taken = try #require(mail.compose(half))
        #expect(thread.replyText.isEmpty && !taken.fresh)
        await taken.load()
        #expect(taken.text == "Half a thought")
        await taken.discard()
        taken.close()
        try await eventually("no draft left") { thread.conversation?.drafts.isEmpty == true }

        // New mail, in a window of its own: begun as a draft, written, given a file, kept as
        // it is written, and sent.
        let began = await mail.beginNew()
        #expect(mail.failure == nil)
        let begun = try #require(began)
        let compose = try #require(mail.compose(begun))
        await compose.load()
        #expect(compose.loaded && compose.failure == nil && compose.fresh)
        // Untouched, closing its window deletes it; it cannot be sent to nobody.
        #expect(compose.closing == .delete && !compose.canSend)
        compose.set { mail in
            mail.to = [account.user]
            mail.subject = "Minutes"
        }
        compose.text = "- One\n- Two"
        compose.edited()
        #expect(compose.closing == .ask && compose.canSend)
        let notes = folder.appending(path: "notes.txt")
        try Data("Notes.".utf8).write(to: notes)
        await compose.attach([notes])
        #expect(compose.files.map(\.name) == ["notes.txt"])
        try await eventually("the draft, kept") { mail.navigation.drafts == 1 }
        // It is in Drafts, worded for the list; Mail goes back to the Inbox. It may be kept once
        // before the file is attached, and again with it, so the file is waited for too.
        mail.choose(.drafts)
        try await eventually("the draft, in Drafts, with its file") {
            mail.draftsShown.first?.id == begun && mail.draftsShown.first?.mail.subject == "Minutes" && mail.draftsShown.first?.files.isEmpty == false
        }
        let listed = try #require(mail.draftsShown.first)
        #expect(listed.words == "One Two" && listed.files.map(\.name) == ["notes.txt"] && listed.sendAt == nil)
        #expect(MailDraftWords.to(listed, names: joined.names) == "To \(joined.names.name(of: account.user))")
        mail.search = "nothing like it"
        #expect(mail.draftsShown.isEmpty)
        mail.search = ""
        mail.choose(.list(mailbox: own.id, folder: .inbox))
        try await eventually("the Inbox again") { mail.listLoaded && mail.rows.contains { $0.id == row.id } }
        mail.click(row.id, command: false, shift: false)
        mail.selectionChanged()
        // Opened again, as on another device, the draft holds what was written. It was
        // written in, so it is no longer one to delete when its window closes.
        let again = try #require(mail.compose(begun))
        #expect(!again.fresh)
        try await eventually("the draft, as it was kept") {
            again.close()
            await again.load()
            return again.mail.subject == "Minutes" && again.text.contains("One") && again.files.map(\.name) == ["notes.txt"]
        }
        #expect(again.closing == .keep)
        again.close()
        await compose.send()
        #expect(compose.finished && compose.failure == nil)
        compose.close()
        try await eventually("the new mail, in the Inbox") { mail.rows.contains { $0.subject == "Minutes" && $0.attached && !$0.pending } }
        try await eventually("no draft left") { mail.navigation.drafts == 0 }
        // Mail begun for someone, as from their card, is addressed to them; untouched, it is
        // deleted when its window closes.
        let forThem = try #require(await mail.beginNew(to: [account.user]))
        let addressed = try #require(mail.compose(forThem))
        await addressed.load()
        #expect(addressed.mail.to == [account.user] && addressed.fresh && addressed.closing == .delete)
        await addressed.discard()
        addressed.close()
        try await eventually("no draft left") { mail.navigation.drafts == 0 }

        // A forward carries the words and the file; one that is not wanted is discarded.
        let passed = mail.writing(.forward, of: shown)
        #expect(passed.subject == "Fwd: The plan" && passed.attachments == [file] && passed.forwarded == item)
        let passedOn = try #require(await mail.begin(passed))
        let forward = try #require(mail.compose(passedOn, fresh: true))
        await forward.load()
        #expect(forward.text.contains("Read the plan") && forward.files.map(\.name) == ["plan.txt"])
        await forward.discard()
        #expect(forward.finished)
        forward.close()
        try await eventually("no draft left") { mail.navigation.drafts == 0 }

        // Starred, then archived: it leaves the Inbox for the Archive, and the next
        // conversation in the list is chosen in its place.
        mail.star([row], on: true)
        try await eventually("its star") { mail.rows.first { $0.id == row.id }?.starred == true }
        mail.archive(mail.chosen)
        try await eventually("an Inbox without it") { !mail.rows.contains { $0.id == row.id } }
        let next = try #require(mail.rows.first { $0.subject == "Minutes" })
        #expect(mail.selection == [next.id] && mail.opened == next.id)
        mail.choose(.list(mailbox: own.id, folder: .archive))
        try await eventually("the mail, in the Archive") { mail.rows.contains { $0.id == row.id && $0.starred } }

        // In a window of its own, the conversation is read, marked unread and moved back to
        // the Inbox, as from the list.
        let own2 = try #require(mail.thread(for: row.id, in: own.id))
        own2.start()
        try await eventually("the conversation, in its own window") { own2.conversation?.items.count == 2 }
        #expect(own2.filed == "archive" && own2.starred && own2.mailbox?.id == own.id)
        own2.star(false)
        own2.file(in: "inbox")
        try await eventually("an Archive without it") { !mail.rows.contains { $0.id == row.id } }
        own2.stop()
        mail.choose(.list(mailbox: own.id, folder: .inbox))
        try await eventually("the mail, back in the Inbox, with no star") { mail.rows.contains { $0.id == row.id && !$0.starred } }

        // Dragged to the Trash in the sidebar, it is filed there; nothing drops where it is,
        // or on a list mail is not filed in.
        #expect(mail.accepts(dropOn: .trash) && mail.accepts(dropOn: .archive))
        #expect(!mail.accepts(dropOn: .inbox) && !mail.accepts(dropOn: .starred) && !mail.accepts(dropOn: .sent))
        #expect(!mail.drop([row.id], on: .sent))
        #expect(mail.dragged(from: row).conversations == [row.id])
        #expect(mail.drop([row.id], on: .trash))
        try await eventually("an Inbox without it") { !mail.rows.contains { $0.id == row.id } }
        mail.choose(.list(mailbox: own.id, folder: .trash))
        try await eventually("the mail, in the Trash") { mail.rows.contains { $0.id == row.id } }
        // Its list come back, the conversation that was open is chosen again.
        mail.restore(row.id)
        #expect(mail.selection == [row.id])
        mail.selectionChanged()
        #expect(mail.opened == row.id)
        #expect(mail.failure == nil)

        // What the person sets up for their mail: a signature, kept as typed with its lines,
        // which new mail then ends with; a folder, a label and a rule that uses them; a
        // template, which fills new mail; and an out-of-office reply. Each is taken away.
        mail.choose(.list(mailbox: own.id, folder: .inbox))
        mail.setSignature("Ada\nAcme", in: own.id)
        try await eventually("the signature") { mail.settings.signatures.first?.mailbox == own.id && !mail.settings.pending }
        #expect(await mail.typed(mail.settings.signatures.first?.body) == "Ada\nAcme")
        #expect(await mail.newMail().text == "\n\nAda\nAcme")
        mail.saveTag(.folder, name: "Receipts")
        mail.saveTag(.label, name: "Team")
        try await eventually("a folder and a label") { mail.navigation.folders.first?.name == "Receipts" && mail.navigation.labels.first?.name == "Team" }
        let receipts = try #require(mail.navigation.folders.first)
        let team = try #require(mail.navigation.labels.first)
        var rule = MailRule()
        rule.subject = "invoice"
        rule.folder = receipts.id
        rule.label = team.id
        rule.read = true
        mail.save(rule)
        mail.saveTemplate(nil, name: "Thanks", subject: "Thank you", text: "Thanks,\nAda")
        let leaving = Date.now.addingTimeInterval(86400)
        mail.setAway(AwayWritten(starts: leaving, ends: leaving.addingTimeInterval(7 * 86400), subject: "Away", text: "Back soon."))
        try await eventually("what was set up") {
            mail.settings.rules.count == 1 && mail.settings.templates.first?.name == "Thanks" && mail.settings.away?.subject == "Away" && !mail.settings.pending
        }
        let made = try #require(mail.settings.rules.first)
        #expect(String(MailWords.when(made, names: joined.names, navigation: mail.navigation).characters) == "Subject contains “invoice”")
        #expect(String(MailWords.then(made, navigation: mail.navigation).characters) == "File in Receipts, Label Team, mark as read")
        #expect(await mail.typed(mail.settings.away?.body) == "Back soon.")
        let thanks = try #require(mail.settings.templates.first)
        let blank = try #require(await mail.beginNew())
        let templated = try #require(mail.compose(blank))
        await templated.load()
        await templated.use(thanks)
        #expect(templated.mail.subject == "Thank you" && templated.text == "Thanks,\nAda")
        await templated.discard()
        templated.close()
        mail.saveTag(.folder, receipts.id, name: "Bills")
        try await eventually("the folder, renamed") { mail.navigation.folders.first?.name == "Bills" }
        mail.setAway(nil)
        mail.deleteRule(made.id)
        mail.deleteTemplate(thanks.id)
        mail.setSignature("", in: own.id)
        mail.deleteTag(.folder, receipts.id)
        mail.deleteTag(.label, team.id)
        try await eventually("nothing set up") {
            mail.settings.rules.isEmpty && mail.settings.templates.isEmpty && mail.settings.signatures.isEmpty && mail.settings.away == nil
                && mail.navigation.folders.isEmpty && mail.navigation.labels.isEmpty && mail.navigation.drafts == 0
        }
        #expect(mail.failure == nil)
        return (item, discussed)
    }

    private func usesIssues(_ walk: Walk) async throws -> (filed: String, bugList: IssueList) {
        let joined = walk.joined
        let core = walk.core
        let account = walk.account
        // Issues: a list is made with a component and a milestone; an issue is filed in typed
        // words, waits for triage, joins the open issues once it has a severity and an
        // assignee, is commented on, retitled and fixed; and the list is changed.
        let issues = IssuesModel()
        await issues.use(core, account, names: joined.names, pictures: joined.pictures)
        #expect(issues.loaded && issues.list == nil && issues.canMakeList)
        var bugs = IssueListWritten()
        bugs.name = "Bugs"
        bugs.named()
        #expect(bugs.key == "BUGS")
        bugs.key = "BUG"
        bugs.keyTyped = true
        bugs.components = ["Sync", " Sync ", ""]
        bugs.milestones = [IssueListWritten.Milestone(name: "Release 1", due: IssueListWritten.date("2030-01-31"))]
        let room = try #require(issues.navigation.spaces.first)
        await issues.makeList(bugs, in: room.id)
        try await eventually("the list, shown") {
            issues.list?.key == "BUG" && issues.list?.components == ["Sync"] && issues.list?.milestones.first?.due == "2030-01-31" && issues.list?.pending == false
        }
        try await eventually("leave to edit the list") { issues.canEditList }
        let bugList = try #require(issues.list)
        #expect(issues.place == .view(.open) && issues.shown.issues.isEmpty)
        let filed = try #require(await issues.file(IssueWritten(title: "Sync asks for everything", text: "After waking.\nEvery time.", component: "Sync"), in: bugList.id))
        #expect(issues.selection == filed)
        let fresh = try #require(issues.thread)
        try await eventually("the issue, numbered") { fresh.issue?.key == "BUG-1" && fresh.issue?.pending == false }
        try await eventually("leave to edit and comment") { fresh.canEdit && fresh.canComment }
        #expect(fresh.issue?.status == "triage" && fresh.canTake && !fresh.canMarkFixed && !fresh.canReopen)
        #expect(await fresh.written()?.text == "After waking.\nEvery time.")
        fresh.setSeverity("high")
        fresh.assignToMe()
        try await eventually("the issue, open by itself") { fresh.issue?.status == "open" && fresh.issue?.assignee == account.user }
        #expect(!fresh.canTake && fresh.canMarkFixed)
        // Home lists it among the user's issues, saying where it is, and nothing needs them.
        let front = HomeModel()
        await front.use(core, account, names: joined.names)
        #expect(front.loaded && front.failure == nil)
        try await eventually("the issue, on Home") { front.lists.first { $0.list == .issues }?.items.first?.detail == "BUG-1 · Open · High · Bugs" }
        let onHome = try #require(front.lists.first { $0.list == .issues }?.items.first)
        #expect(onHome.title == "Sync asks for everything" && onHome.app == .issues && !onHome.bold)
        if case .issue(let summary) = onHome.target { #expect(summary.id == filed) } else { Issue.record("an issue opens in Issues") }
        #expect(front.needs.isEmpty)
        // It is among the user's own, in the list and on the board.
        issues.choose(.view(.mine))
        try await eventually("the issue, among mine") { issues.shownLoaded && issues.shown.issues.map(\.key) == ["BUG-1"] }
        #expect(issues.thread == nil && IssueRules.groups(of: issues.shown.issues) == ["open"])
        #expect(IssueRules.columns(of: issues.shown.issues) == ["open", "progress", "fixed"])
        issues.narrowing.severity = "low"
        try await eventually("nothing of low severity") { issues.shownLoaded && issues.shown.issues.isEmpty }
        issues.narrowing = IssueNarrowing(text: "bug-1")
        try await eventually("the issue, found by its key") { issues.shown.issues.count == 1 }
        issues.selection = filed
        let open = try #require(issues.thread)
        try await eventually("the issue, read again") { open.issue?.status == "open" && open.canComment }
        // A comment, changed where it stands.
        open.commentText = "Looking **today**."
        #expect(open.canSendComment)
        open.sendComment()
        #expect(open.commentText.isEmpty)
        try await eventually("the comment") { open.detail?.comments.count == 1 && open.detail?.comments.first?.pending == false }
        let comment = try #require(open.detail?.comments.first)
        #expect(open.isMine(comment))
        #expect(await open.typed(comment) == "Looking **today**.")
        open.saveComment(comment.id, text: "Fixed in the branch.")
        try await eventually("the comment, edited") { open.detail?.comments.first?.edited == true && open.detail?.comments.first?.body.node.plain == "Fixed in the branch." }
        // Retitled in its own window's way, then fixed: its history says what happened.
        let before = try #require(await open.written())
        var after = before
        after.title = "Sync asks for everything, twice"
        open.save(after, before: before)
        try await eventually("the new title") { open.issue?.title == "Sync asks for everything, twice" }
        open.setMilestone(bugList.milestones.first?.id)
        open.markFixed()
        try await eventually("the issue, fixed") { open.issue?.status == "fixed" && open.issue?.milestone != nil && open.issue?.pending == false }
        #expect(open.canReopen && !open.canMarkFixed)
        // Fixed, it is no longer among the user's issues on Home.
        try await eventually("a Home without it") { !front.lists.contains { $0.list == .issues } }
        try await eventually("its history") {
            let events = (open.history ?? []).map(\.event)
            return events.first == .filed && events.contains(.status("fixed")) && events.contains(.severity("high")) && events.contains(.assigned(account.user))
        }
        try await eventually("a list with nothing open") { issues.list?.counts.fixed == 1 && issues.list?.assignedToMe == 0 }
        // The list gains a component, and its milestone is closed.
        let current = try #require(issues.list)
        var changed = IssueListWritten(current)
        changed.components.append("Mail")
        changed.milestones[0].closed = true
        issues.save(changed, of: current)
        try await eventually("the list, changed") { issues.list?.components == ["Sync", "Mail"] && issues.list?.milestones.first?.closed == true }
        #expect(issues.failure == nil && open.failure == nil)
        await issues.use(nil, nil, names: joined.names, pictures: joined.pictures)
        #expect(issues.list == nil && issues.thread == nil)
        return (filed, bugList)
    }

    private func usesDocs(_ walk: Walk, filed: String, bugList: IssueList, homeChannel: Entry) async throws {
        let folder = walk.folder
        let joined = walk.joined
        let core = walk.core
        let account = walk.account
        // Docs: a folder and documents are made in the space; a file is uploaded, checked out
        // and in, given a second version and its first restored; a document is renamed,
        // starred, shared, moved into the folder and trashed.
        let docs = DocsModel()
        await docs.use(core, account, names: joined.names, pictures: joined.pictures)
        #expect(docs.loaded && docs.failure == nil)
        try await eventually("the space's folder, where things can be made") { docs.place?.folder != nil && docs.listingLoaded && docs.canCreate }
        let shelf = try #require(docs.place?.folder)
        #expect(docs.items.isEmpty && docs.navigation.spaces.first?.id == shelf && docs.space == shelf)
        #expect(docs.freeFolderName == "Untitled folder")
        docs.newFolder(" Plans ")
        try await eventually("the folder") { docs.items.contains { $0.name == "Plans" && $0.isFolder && !$0.pending } }
        let plans = try #require(docs.items.first { $0.name == "Plans" })
        try await eventually("the folder, in the sidebar") { docs.navigation.spaces.first?.children.contains { $0.id == plans.id } == true }
        // A folder dragged onto another moves into it, and out again dragged onto the space.
        docs.newFolder("Old plans")
        try await eventually("a second folder") { docs.items.contains { $0.name == "Old plans" && !$0.pending } }
        let old = try #require(docs.items.first { $0.name == "Old plans" })
        #expect(docs.takesDragged(into: plans.id))
        let lifted = docs.dragged(old)
        #expect(docs.takesDragged(into: plans.id) && !docs.takesDragged(into: old.id) && !docs.takesDragged(into: shelf))
        docs.drop([lifted], into: plans.id)
        try await eventually("the folder, in the other") { docs.failure == nil && !docs.items.contains { $0.id == old.id } && docs.items.first { $0.id == plans.id }?.items == 1 }
        try await eventually("the folder, under the other in the sidebar") { docs.navigation.spaces.first?.children.first { $0.id == plans.id }?.children.map(\.id) == [old.id] }
        docs.drop([docs.dragged(old.id, in: plans.id)], into: shelf)
        try await eventually("the folder, in the space again") { docs.items.contains { $0.id == old.id && !$0.pending } }
        docs.trash(try #require(docs.items.first { $0.id == old.id }))
        try await eventually("the space without it") { !docs.items.contains { $0.id == old.id } }
        let untitled = try #require(await docs.newDocument())
        try await eventually("the document") { docs.items.contains { $0.id == untitled && $0.name == "Untitled" && $0.isDocument && !$0.pending } }
        // The next one takes a name that is free; the folder stays first.
        let second = try #require(await docs.newDocument())
        try await eventually("a second document") { docs.items.map(\.name) == ["Plans", "Untitled", "Untitled 2"] }
        let brief = try #require(docs.items.first { $0.id == untitled })
        docs.rename(brief, to: "Brief")
        docs.star(brief)
        try await eventually("the document, renamed and starred") { docs.items.first { $0.id == untitled }.map { $0.name == "Brief" && $0.starred } == true }
        docs.choose(.starred)
        try await eventually("the starred") { docs.listingLoaded && docs.items.map(\.id) == [untitled] }
        #expect(docs.listing.path.isEmpty && !docs.canCreate)
        // The space keeps what it held while another place is shown: its screen under
        // another's shows that, and shown again it has it at once, before it is read anew.
        #expect(docs.items(of: .folder(shelf)).map(\.name).sorted() == ["Brief", "Plans", "Untitled 2"])
        #expect(docs.listing(of: .folder(shelf))?.path.last?.id == shelf && docs.listing(of: .folder(plans.id)) == nil)
        docs.choose(.folder(shelf))
        #expect(!docs.listingLoaded && docs.items.count == 3 && docs.items(of: .starred).map(\.id) == [untitled])
        try await eventually("the space again") { docs.listingLoaded && docs.items.count == 3 && docs.canCreate }
        // A starter every org has, and a Markdown file made a document.
        let starters = await docs.templates()
        #expect(starters.compactMap(\.starter).sorted() == ["meeting-notes", "project-brief", "spec"])
        let starter = try #require(starters.first { $0.starter == "meeting-notes" })
        let minutes = try #require(await docs.newDocument(from: starter))
        try await eventually("a document from a starter") { docs.items.contains { $0.id == minutes && $0.name == "Meeting notes" } }
        let markdown = folder.appending(path: "Road map.md")
        try Data("# Road map\n\nShip it.\n".utf8).write(to: markdown)
        let imported = try #require(await docs.importDocument(markdown))
        try await eventually("a document made of a file") { docs.items.contains { $0.id == imported && $0.name == "Road map" && $0.isDocument } }
        // A file goes up and is listed with its size and what it is.
        let sheet = folder.appending(path: "figures.csv")
        try Data("a,b\n1,2\n".utf8).write(to: sheet)
        docs.upload([sheet])
        try await eventually("the file") { docs.items.contains { $0.name == "figures.csv" && $0.isFile && !$0.pending } && docs.uploading.isEmpty }
        let figures = try #require(docs.items.first { $0.name == "figures.csv" })
        #expect(figures.size == 8 && figures.fileVersion == 1 && DocsWords.kind(of: figures) == "CSV" && docs.whereIs(figures) == docs.listing.path.map(DocsWords.name(of:)).joined(separator: " › "))
        docs.selection = figures.id
        try await eventually("what the server says of it") { docs.versions?.map(\.version) == [1] && docs.itemVerbs.isSuperset(of: ["edit", "share", "manage"]) && docs.access != nil }
        docs.checkOut(figures, true)
        try await eventually("the file, checked out") { docs.item?.checkOut?.by == account.user }
        #expect(DocsWords.note(of: try #require(docs.item), names: joined.names.name(of:), me: account.user) == "Checked out by you")
        docs.checkOut(figures, false)
        try await eventually("the file, checked in") { docs.item?.checkOut == nil }
        // Saved in its app, the copy is offered as the next version; the first is restored.
        let savedCopy = folder.appending(path: "figures-saved.csv")
        try Data("a,b\n1,2\n3,4\n".utf8).write(to: savedCopy)
        docs.saved = DocsModel.SavedCopy(file: figures.id, name: figures.name, app: "Numbers", url: savedCopy, version: 2)
        docs.uploadSaved()
        #expect(docs.saved == nil)
        try await eventually("a second version") { docs.item?.fileVersion == 2 && docs.item?.size == 12 && docs.versions?.map(\.version) == [2, 1] }
        docs.restore(try #require(docs.versions?.last), of: figures)
        try await eventually("the first, restored as a third") { docs.item?.fileVersion == 3 && docs.item?.size == 8 && docs.versions?.count == 3 }
        // Shared with a group as a viewer, then as an editor, then not at all.
        let everyone = try #require(joined.names.groups.values.first)
        let candidates = DocsRules.candidates(people: Array(joined.names.people.values), groups: Array(joined.names.groups.values), taken: [])
        #expect(DocsRules.chosen(everyone.name, among: candidates)?.id == everyone.id)
        docs.readAccess(of: brief)
        try await eventually("who has access") { docs.sharing != nil && docs.sharingVerbs.contains("share") && docs.sharingInherits == true }
        func direct() -> [DocsRules.AccessEntry] {
            DocsRules.access(docs.sharing ?? [], on: brief.id, groups: joined.names.groups).filter(\.direct)
        }
        #expect(direct().isEmpty)
        docs.share(brief, with: everyone.id, as: .viewer)
        try await eventually("the group, a viewer") { direct().map(\.role) == ["viewer"] && direct().first?.group == true }
        docs.change(DocsGrant(grant: try #require(direct().first?.grant)), on: brief, to: .editor)
        try await eventually("the group, an editor") { direct().map(\.role) == ["editor"] }
        docs.unshare(brief, DocsGrant(grant: try #require(direct().first?.grant)))
        try await eventually("shared with nobody") { direct().isEmpty }
        docs.closeSharing()
        // A folder can be kept to the people named on it.
        docs.readAccess(of: plans)
        try await eventually("the folder's access") { docs.sharingInherits == true && docs.sharingVerbs.contains("manage") }
        docs.setInherits(plans, false)
        try await eventually("a folder of its own") { docs.sharingInherits == false }
        docs.setInherits(plans, true)
        try await eventually("a folder like the rest") { docs.sharingInherits == true }
        docs.closeSharing()
        // Moved into the folder, where columns show the way to it; then trashed.
        let roots = (docs.navigation.myFiles.map { [$0] } ?? []) + docs.navigation.spaces
        #expect(DocsRules.destinations(in: roots, moving: brief.id).map(\.id).contains(plans.id))
        #expect(!DocsRules.destinations(in: roots, moving: plans.id).map(\.id).contains(plans.id))
        docs.move(brief, to: plans.id)
        try await eventually("a space without it") { docs.listingLoaded && !docs.items.contains { $0.id == untitled } }
        docs.layout = .columns
        docs.layoutChanged()
        docs.choose(.folder(plans.id))
        try await eventually("the folder with it, beside the space") {
            docs.listingLoaded && docs.items.map(\.id) == [untitled] && docs.columns.map(\.id) == [shelf] && docs.columns.first?.listing.items.contains { $0.id == plans.id } == true
        }
        #expect(docs.listing.path.map(\.id) == [shelf, plans.id] && DocsWords.title(of: .folder(plans.id), listing: docs.listing) == "Plans")
        docs.layout = .icons
        docs.layoutChanged()
        #expect(docs.columns.isEmpty)
        docs.trash(try #require(docs.items.first))
        try await eventually("an empty folder") { docs.items.isEmpty }
        // What was made or opened is in Recent, newest first; the user's own files are made
        // when first asked for.
        docs.choose(.recent)
        try await eventually("the recent") { docs.listingLoaded && docs.items.contains { $0.id == imported } && !docs.items.contains { $0.id == untitled } }
        #expect(docs.navigation.myFiles == nil)
        docs.chooseMyFiles()
        try await eventually("the user's own files") { docs.navigation.myFiles != nil && docs.place == docs.navigation.myFiles.map { .folder($0.id) } && docs.listingLoaded && docs.canCreate }
        #expect(docs.items.isEmpty && docs.listing.path.map(DocsWords.name(of:)) == ["My files"])
        #expect(docs.failure == nil)

        // A link to any of these leads to where it is shown: found through the core, as a
        // link in a message or a document is followed.
        #expect(await OrgOpener.seek(second, core: core) == .leads(.document(second)))
        #expect(await OrgOpener.seek(plans.id, core: core) == .leads(.folder(plans.id)))
        #expect(await OrgOpener.seek(figures.id, core: core) == .leads(.fileInDocs(figures.id, folder: shelf)))
        #expect(await OrgOpener.seek(filed, core: core) == .leads(.issue(filed)))
        #expect(await OrgOpener.seek(bugList.id, core: core) == .leads(.issueList(bugList.id)))
        #expect(await OrgOpener.seek(UUID().uuidString.lowercased(), core: core) == .missing)

        // Search across every app (spec 8.6): Go To finds a channel and a folder by their
        // names, and Search finds a document by a word and files by their kind. A search is
        // kept among the recent ones, saved, and let go of.
        let goTo = GoToModel()
        goTo.use(core)
        goTo.text = "home"
        try await eventually("the home channel, in Go To") { goTo.items.contains { $0.id == homeChannel.id } }
        goTo.text = "Plans"
        try await eventually("the folder, in Go To") { goTo.items.contains { $0.id == plans.id } && goTo.failure == nil }
        let finder = SearchModel()
        await finder.use(core, account)
        finder.show(SearchRules.Query(text: "road"))
        try await eventually("the document, found") { finder.found?.hits.contains { $0.id == imported } == true }
        #expect(finder.failure == nil)
        finder.show(SearchRules.Query(text: "figures"))
        finder.choose(.files)
        try await eventually("the file, found by its kind") {
            finder.foundFor?.types == [SearchRules.Types.file] && finder.found?.hits.map(\.id) == [figures.id]
        }
        finder.remember()
        try await eventually("the search, among the recent") { finder.recent.first == finder.query }
        finder.save(as: "Figures")
        try await eventually("the search, saved and shown") { finder.saved.map(\.name) == ["Figures"] && finder.shownSaved?.name == "Figures" }
        finder.delete(try #require(finder.saved.first))
        finder.clearRecent()
        try await eventually("nothing saved or recent") { finder.saved.isEmpty && finder.recent.isEmpty }

        // A document in a window of its own (decision 0178). Its page, loaded in a web view
        // as the window loads it, mirrors the document the core holds: what is typed in the
        // page reaches the core, and the window's bar and panel work on the words.
        let paper = DocumentModel(document: second)
        let host = DocumentPageHost(model: paper)
        let glass = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 900, height: 700), styleMask: [.titled], backing: .buffered, defer: true)
        glass.isReleasedWhenClosed = false
        glass.contentView = host.view
        host.load()
        await paper.use(core, account, names: joined.names)
        try await eventually("the document, open in its page") { paper.ready || paper.failure != nil }
        #expect(paper.failure == nil && paper.title == "Untitled 2" && paper.access == .edit && paper.shownMode == .editing)
        func page(_ view: WKWebView, _ script: String) async throws -> String {
            (try await view.evaluateJavaScript(script) as? String) ?? ""
        }
        func kept() async -> String {
            let written = folder.appending(path: "untitled-2.md")
            try? await core.perform("exportDocument", ["document": second, "format": "markdown", "dest": written.path])
            return (try? String(contentsOf: written, encoding: .utf8)) ?? ""
        }
        // The page draws the document once the window has told it, a moment after the model
        // has it: the title, and the editor the words are typed into.
        let editor = "document.querySelector('.cl-doc-text').editor"
        try await eventually("the document, drawn in its page") {
            (try? await page(host.view, "String(document.querySelector('.cl-native-doc-title') !== null && \(editor) !== undefined)")) == "true"
        }
        #expect(try await page(host.view, "document.querySelector('.cl-native-doc-title').innerText") == "Untitled 2")
        // The test's window is never in front, so its page takes no keys. What a key does is
        // done here instead: the words are handed to the editor where it takes typed text.
        func type(_ text: String) async throws {
            _ = try await page(host.view, """
            (() => { const view = \(editor).view; const { from, to } = view.state.selection; const plain = () => view.state.tr.insertText('\(text)', from, to);
              if (!view.someProp('handleTextInput', (handle) => handle(view, from, to, '\(text)', plain))) view.dispatch(plain()); return ''; })()
            """)
        }
        try await type("Ship on Monday.")
        try await eventually("the words, in the core") { await kept().contains("Ship on Monday.") }
        // The bar puts bold on the selected words and makes them a heading, and the page
        // says what is in force.
        // The words selected as a person selects them: from the first to the last.
        _ = try await page(host.view, "\(editor).commands.setTextSelection({ from: 1, to: \(editor).state.doc.content.size - 1 }); ''")
        try await eventually("the words, selected") { paper.state.selected }
        #expect(!paper.state.bold && paper.state.heading == 0)
        paper.command("bold")
        try await eventually("bold, in force") { paper.state.bold }
        paper.command("heading", ["level": 2])
        try await eventually("a heading") { paper.state.heading == 2 }
        // As Markdown the core writes bold inside a heading with a tag.
        try await eventually("a bold heading, in the core") { await kept().hasPrefix("## <b>Ship on Monday.</b>") }
        // A second window on the document is told what the first wrote.
        let other = DocumentModel(document: second)
        let otherHost = DocumentPageHost(model: other)
        let otherGlass = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 900, height: 700), styleMask: [.titled], backing: .buffered, defer: true)
        otherGlass.isReleasedWhenClosed = false
        otherGlass.contentView = otherHost.view
        otherHost.load()
        await other.use(core, account, names: joined.names)
        try await eventually("the document, in a second window") { other.ready }
        try await eventually("the words, in the second window's page") {
            (try? await page(otherHost.view, "document.querySelector('.cl-doc-text')?.innerText ?? ''"))?.contains("Ship on Monday.") == true
        }
        // A comment on the selected words: the page marks them, and the panel lists the
        // thread where its words are.
        paper.beginComment()
        try await eventually("the comment's words, marked") { paper.draft != nil }
        #expect(paper.draft?.quote == "Ship on Monday." && paper.panel == .comments)
        #expect(paper.active == paper.draft?.id && paper.items.isEmpty)
        paper.post("Is Monday firm?")
        #expect(paper.draft == nil)
        func firstThread(_ model: DocumentModel) -> (thread: DocumentThread, orphaned: Bool)? {
            if case .thread(let thread, let orphaned)? = model.items.first { return (thread, orphaned) }
            return nil
        }
        try await eventually("the comment, by its words") { firstThread(paper)?.thread.comments.map(\.text) == ["Is Monday firm?"] && firstThread(paper)?.orphaned == false }
        try await eventually("the comment, in the second window") { firstThread(other)?.thread.words == "Ship on Monday." && firstThread(other)?.orphaned == false }
        let asked = try #require(firstThread(paper)?.thread)
        #expect(paper.canDelete(try #require(asked.comments.first)))
        other.reply(to: asked.id, "Yes.")
        try await eventually("the reply") { firstThread(paper)?.thread.comments.map(\.text) == ["Is Monday firm?", "Yes."] }
        paper.resolve(asked, true)
        try await eventually("the thread, resolved and put away") { paper.items.isEmpty && paper.resolvedCount == 1 }
        paper.showResolved = true
        #expect(firstThread(paper)?.thread.resolved == true)
        // Suggesting: what is typed is marked for an editor to accept, and is the document's
        // once accepted.
        paper.mode = .suggesting
        #expect(paper.shownMode == .suggesting)
        _ = try await page(host.view, "\(editor).commands.setTextSelection(\(editor).state.selection.to); ''")
        try await type(" Or Tuesday.")
        func suggested(_ model: DocumentModel) -> DocumentSuggestion? {
            model.items.compactMap { if case .suggestion(let suggestion) = $0 { suggestion } else { nil } }.first
        }
        try await eventually("a suggestion, in the panel") { suggested(paper)?.inserted?.contains("Or Tuesday.") == true && suggested(paper)?.by == account.user }
        #expect(DocumentWords.suggestion(try #require(suggested(paper))).hasPrefix("Add “"))
        try await eventually("the suggestion, in the second window") { suggested(other) != nil }
        paper.settle(try #require(suggested(paper)), accept: true)
        try await eventually("the suggestion, accepted") { suggested(paper) == nil && suggested(other) == nil }
        try await eventually("the accepted words, in the core") { await kept().contains("Or Tuesday.") }
        paper.mode = .editing
        // A picture dropped on the page is uploaded beside the document under an id the
        // words name at once, and the page shows it from the core.
        let chart = folder.appending(path: "chart.png")
        try #require(Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==")).write(to: chart)
        #expect(paper.takesPictures)
        paper.dropPictures([chart, markdown], at: CGPoint(x: 200, y: 200))
        try await eventually("the picture, shown in the page") {
            (try? await host.view.evaluateJavaScript("document.querySelector('.cl-doc-text img')?.naturalWidth ?? 0") as? Int) == 1
        }
        docs.choose(.folder(shelf))
        try await eventually("the picture, a file beside the document") { docs.items.contains { $0.name == "chart.png" && $0.isFile && !$0.pending } }
        #expect(!docs.items.contains { $0.name == "Road map.md" })
        // A Markdown file is changed in a window of its own: opened as what it says, and
        // saved as its next version a moment after the typing stops.
        let releaseNotes = folder.appending(path: "release-notes.md")
        try Data("# Release 2.19\n\nQuicker.\n".utf8).write(to: releaseNotes)
        docs.upload([releaseNotes])
        try await eventually("the Markdown file, in the folder") { docs.items.contains { $0.name == "release-notes.md" && !$0.pending } }
        let textItem = try #require(docs.items.first { $0.name == "release-notes.md" })
        #expect(DocsRules.textFormat(name: textItem.name, mediaType: textItem.mediaType) == "markdown" && textItem.fileVersion == 1)
        let textFile = TextFileModel(file: textItem.id)
        let textHost = DocumentPageHost(model: textFile)
        let textGlass = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 900, height: 700), styleMask: [.titled], backing: .buffered, defer: true)
        textGlass.isReleasedWhenClosed = false
        textGlass.contentView = textHost.view
        textHost.load()
        await textFile.use(core, account, names: joined.names)
        try await eventually("the file, open in its page") { textFile.ready || textFile.failure != nil }
        #expect(textFile.failure == nil && textFile.title == "release-notes.md" && !textFile.plain && textFile.editable && textFile.saving == .saved)
        try await eventually("the file's words, drawn in its page") {
            (try? await page(textHost.view, "document.querySelector('.cl-doc-text h1')?.innerText ?? ''")) == "Release 2.19"
        }
        _ = try await page(textHost.view, """
        (() => { const e = \(editor); e.commands.focus('end'); const view = e.view; const { from, to } = view.state.selection; const plain = () => view.state.tr.insertText(' Much quicker.', from, to);
          if (!view.someProp('handleTextInput', (handle) => handle(view, from, to, ' Much quicker.', plain))) view.dispatch(plain()); return ''; })()
        """)
        try await eventually("the file's next version") { docs.items.first { $0.id == textItem.id }?.fileVersion == 2 }
        try await eventually("the file, saved") { textFile.saving == .saved }
        let savedCopyOfNotes = folder.appending(path: "release-notes-out.md")
        try await core.perform("exportFile", ["file": textItem.id, "dest": savedCopyOfNotes.path])
        let savedNotes = try String(contentsOf: savedCopyOfNotes, encoding: .utf8)
        #expect(savedNotes.contains("# Release 2.19") && savedNotes.contains("Quicker. Much quicker."), "\(savedNotes)")
        textFile.close()
        textHost.end()
        // Its versions are asked of the server while their panel shows.
        paper.panel = .versions
        try await eventually("its versions, read") { paper.versions != nil }
        paper.panel = nil
        #expect(paper.trouble == nil && other.trouble == nil && paper.failure == nil)
        for (model, page) in [(paper, host), (other, otherHost)] {
            model.close()
            page.end()
        }
        #expect(!paper.ready)
        await docs.use(nil, nil, names: joined.names, pictures: joined.pictures)
        #expect(docs.place == nil && docs.items.isEmpty && !docs.loaded)
    }

    private func usesChat(_ walk: Walk, item: String, discussed: (linked: ChatRules.Linked, people: [String])) async throws {
        let folder = walk.folder
        let joined = walk.joined
        let core = walk.core
        let account = walk.account
        let chat = walk.chat
        // Chat: a message with a picture and a link to the channel itself. Its picture is
        // read for showing, a plain copy is made to look at, and the link is previewed as
        // what it is.
        let home = try #require(chat.list.spaces.flatMap(\.channels).first { $0.name == "home" })
        let picture = folder.appending(path: "dot.png")
        try #require(Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==")).write(to: picture)
        let dot: Upload = try await core.request("attachFile", ["path": picture.path])
        let dotFile = try #require(dot.attachment)
        joined.pictures.use(core)
        await chat.use(core, account, pictures: joined.pictures)
        chat.selection = home.id
        chat.open(home.id)
        let said: String = try await core.request("post", ["conversation": home.id, "text": "The board: [#home](coldline:\(home.id))", "attachments": [dotFile]])
        try await eventually("the message, with its picture") { chat.shown.contains { $0.message.id == said && !$0.message.pending } }
        #expect(chat.opened == home.id)
        let message = try #require(chat.shown.first { $0.message.id == said }?.message)
        let attached = try #require(message.attachments.first)
        #expect(attached.isPicture && attached.name == "dot.png")
        try await eventually("the picture, read for showing") { joined.pictures.picture(of: attached) != nil }
        chat.look(attached)
        try await eventually("a copy to look at") { chat.looking?.lastPathComponent == "dot.png" }
        #expect(ChatModel.links(in: message.body) == ["coldline:\(home.id)"])
        try await eventually("the link's preview") { chat.preview(of: "coldline:\(home.id)")?.object?.name == "home" }
        #expect(chat.failure == nil)

        // What a conversation was opened to discuss is sent as a link after the words, and the
        // link leads to the mail.
        chat.linked[home.id] = discussed.linked
        chat.send("Have a look", to: home.id)
        #expect(chat.linked[home.id] == nil)
        try await eventually("the message, with its link") {
            chat.shown.contains { ChatModel.links(in: $0.message.body) == ["coldline:\(item)"] && !$0.message.pending }
        }
        guard case .leads(.mail(let conversation, _)) = await OrgOpener.seek(item, core: core) else {
            Issue.record("the link does not lead to the mail")
            throw Stopped()
        }
        #expect(conversation == item && chat.failure == nil)

        // Writing in Chat: a file attached while writing goes with the message; the user's
        // own message is changed where it stands, found by a search and gone to, and deleted.
        let numbers = folder.appending(path: "numbers.csv")
        try Data("a,b\n1,2\n".utf8).write(to: numbers)
        chat.attach([numbers], to: home.id)
        try await eventually("the file, attached to what is written") { chat.attached[home.id]?.map(\.name) == ["numbers.csv"] }
        chat.send("Numbers for the review.", to: home.id)
        #expect(chat.attached[home.id] == nil)
        func numbered() -> Message? {
            chat.shown.map(\.message).first { $0.attachments.contains { $0.name == "numbers.csv" } && !$0.pending }
        }
        try await eventually("the message, with its file") { numbered() != nil }
        let written = try #require(numbered())
        #expect(chat.canEdit(written) && chat.canDelete(written))
        // In a channel an "@" can mean everyone in it, or everyone here now; never oneself.
        let offered = chat.mentions(for: "ask @", in: home.id)
        #expect(offered.suffix(2).map(\.id) == ["channel", "here"] && !offered.contains { $0.id == account.user })
        #expect(chat.mentions(for: "ask @ch", in: home.id).first?.completion == "ask @channel ")
        chat.beginEdit(written)
        try await eventually("its words, as they were typed") { chat.editing == written.id && chat.editText == "Numbers for the review." }
        chat.editText = "Numbers for the **review**, twice checked."
        chat.saveEdit()
        #expect(chat.editing == nil)
        try await eventually("the message, changed") { numbered()?.edited == true }
        chat.search = "twice"
        #expect(chat.isSearching)
        // The server finds it once it has read the change into its index: asked again, with
        // time for each answer.
        for _ in 0..<30 where chat.found?.hits.first?.id != written.id {
            chat.searchChanged()
            try await Task.sleep(for: .seconds(1))
        }
        let hit = try #require(chat.found?.hits.first)
        #expect(hit.snippet.contains { $0.highlighted }, "\(hit.snippet)")
        #expect(ChatRules.groups(of: chat.found?.hits ?? []) { chat.entries[$0] != nil }.first?.conversation == home.id)
        chat.scope = .conversation
        try await eventually("the message, found in this conversation") { chat.found?.hits.first?.id == written.id }
        chat.go(to: hit)
        try await eventually("the message, gone to") { !chat.isSearching && chat.landed == written.id && chat.selection == home.id }
        chat.deleting = written
        chat.deleteAsked()
        try await eventually("a conversation without the message") { !chat.shown.contains { $0.message.id == written.id } }
        #expect(chat.failure == nil && chat.searchFailure == nil)

        // Kept for later: a message pinned, saved and to be reminded of is marked, is listed
        // in Saved and among the pins, and is gone back to from there. Who is writing in the
        // open conversation is followed.
        #expect(chat.presenceOf == home.id)
        // A person's card follows who is online in the org, through #home: the open
        // conversation here, which goes on being followed when the card has gone.
        #expect(chat.home == home.id)
        chat.watchPeople()
        try await eventually("who is online") { chat.online?[account.user] != nil }
        #expect(chat.card(of: account.user)?.standing == .me)
        chat.stopPeople()
        #expect(chat.online == nil && chat.presenceOf == home.id)
        let kept: String = try await core.request("post", ["conversation": home.id, "text": "Release notes are in"])
        try await eventually("the message to keep") { chat.shown.contains { $0.message.id == kept && !$0.message.pending } }
        let keptMessage = try #require(chat.shown.first { $0.message.id == kept }?.message)
        chat.pin(keptMessage)
        chat.toggleSaved(keptMessage)
        let tomorrow = try #require(ChatRules.reminderTimes().first { $0.title.hasPrefix("Tomorrow") }?.time)
        chat.remind(kept, at: tomorrow)
        try await eventually("its marks") {
            chat.shown.first { $0.message.id == kept }.map { $0.message.pinned && $0.message.saved && $0.message.reminder == tomorrow && !$0.message.pending } ?? false
        }
        chat.openPins()
        try await eventually("what is pinned") { chat.pins.map(\.id) == [kept] }
        chat.closePins()
        chat.openSaved()
        try await eventually("Saved") { chat.saved.reminders.map(\.id) == [kept] && chat.saved.saved.map(\.id) == [kept] }
        #expect(chat.place(of: chat.saved.saved[0]) == "#home")
        chat.go(to: chat.saved.saved[0])
        try await eventually("the kept message, gone to") { !chat.showingSaved && chat.landed == kept }
        chat.remind(kept, at: nil)
        try await eventually("no reminder") { chat.shown.first { $0.message.id == kept }?.message.reminder == nil }
        // Marked unread from it, the conversation is read through the message before it.
        let readBefore = try #require(chat.conversation?.messages.last { $0.id < kept }?.id)
        chat.markUnread(from: keptMessage)
        try await eventually("read through the one before") { chat.entries[home.id]?.readThrough == readBefore }
        // A reply also sent to the conversation shows there.
        chat.send("Also here", to: kept, also: true)
        try await eventually("the reply, in the conversation too") { chat.shown.contains { $0.message.alsoInChannel && $0.message.parent == kept && !$0.message.pending } }

        // A draft is kept on every device, put back in the composer, scheduled, left unsent,
        // and sent; then it is gone.
        chat.write("A draft, kept", for: home.id)
        try await eventually("the draft, kept") { chat.conversation?.draft.map { !$0.pending } ?? false }
        let otherChat = ChatModel()
        await otherChat.use(core, account)
        otherChat.selection = home.id
        otherChat.open(home.id)
        try await eventually("the draft, put back") { otherChat.text(for: home.id) == "A draft, kept" }
        let later = Date.now.addingTimeInterval(3600)
        chat.schedule(home.id, at: later)
        try await eventually("the message, scheduled") { chat.conversation?.draft.map { $0.sendAt != nil && !$0.pending } ?? false }
        #expect(chat.scheduled[home.id] != nil)
        try await eventually("scheduled, seen elsewhere") { otherChat.scheduled[home.id] != nil }
        chat.cancelSchedule(home.id)
        try await eventually("a draft again") { chat.conversation?.draft.map { $0.sendAt == nil && !$0.pending } ?? false }
        chat.send(chat.text(for: home.id), to: home.id)
        try await eventually("sent, and the draft gone") {
            chat.conversation?.draft == nil && chat.shown.contains { Block.plain(of: $0.message.body) == "A draft, kept" && !$0.message.pending }
        }
        #expect(chat.text(for: home.id).isEmpty)
    }

    private func usesChannels(_ walk: Walk) async throws -> String {
        let chat = walk.chat
        // Channels: made in a space the user may make them in, its details changed, archived
        // and brought back, left and joined; a private one is left only when asked twice.
        let spaces = await chat.creatableSpaces()
        let space = try #require(spaces.first)
        chat.makeChannel(in: space.id, name: "#plans", kind: "open", topic: "What comes next", description: "")
        try await eventually("the channel made, and chosen") { chat.selection.flatMap { chat.entries[$0] }?.name == "plans" }
        let plansChannel = try #require(chat.selection)
        // The window opens what is chosen.
        chat.open(plansChannel)
        try await eventually("its messages") { chat.opened == plansChannel }
        chat.showDetails()
        try await eventually("its details") { chat.details?.joined.contains(chat.me) == true && chat.details?.grants != nil && chat.verbs.contains("edit") }
        let entry = try #require(chat.entries[plansChannel])
        chat.saveDetails(of: entry, name: "plans", topic: "Next quarter", description: "Where the plans are", mentionAll: true)
        try await eventually("its details, changed") { chat.entries[plansChannel]?.topic == "Next quarter" && chat.details?.description == "Where the plans are" && chat.details?.mentionAll == true }
        chat.setLevel("nothing", for: entry)
        try await eventually("its level") { chat.details?.level == "nothing" }
        chat.setArchived(entry, true)
        try await eventually("archived") { chat.entries[plansChannel]?.archived == true }
        chat.setArchived(try #require(chat.entries[plansChannel]), false)
        try await eventually("unarchived") { chat.entries[plansChannel]?.archived == false }
        chat.leave(try #require(chat.entries[plansChannel]))
        try await eventually("left, and among those to join") { chat.sections.first { $0.id == "others" }?.rows.contains { $0.id == plansChannel } == true }
        // Not joined, it is still read: opened, the Mac gets it and keeps it among what was
        // opened lately, and the window's Getting line goes once it is here (decision 0184).
        chat.selection = plansChannel
        chat.open(plansChannel)
        try await eventually("the channel not joined, on this Mac") { chat.holding?.state.kind == "held" && chat.opened == plansChannel }
        #expect(chat.holding?.getting == nil && chat.holding?.missing == false)
        chat.join(try #require(chat.entries[plansChannel]))
        try await eventually("joined again") { chat.entries[plansChannel]?.joined == true }
        chat.closeDetails()
        chat.makeChannel(in: space.id, name: "hiring", kind: "private", topic: "", description: "")
        try await eventually("the private channel made") { chat.selection.flatMap { chat.entries[$0] }?.name == "hiring" }
        let hiringID = try #require(chat.selection)
        let hiring = try #require(chat.entries[hiringID])
        chat.leave(hiring)
        #expect(chat.leaving == hiring)
        chat.leave(hiring, asked: true)
        try await eventually("the private channel, left") { chat.entries[hiring.id]?.joined != true }
        let madeSpace = await chat.makeSpace(name: "Releases", description: "", open: true)
        let releases = try #require(madeSpace)
        try await eventually("the space, listed") { chat.spaces.contains { $0.id == releases.id } }
        #expect(chat.failure == nil && chat.trouble == nil)
        return plansChannel
    }

    private func runsAdmin(_ walk: Walk) async throws {
        let folder = walk.folder
        let joined = walk.joined
        let account = walk.account
        // Admin (spec 10.1): the org's first person is its Owner, and runs it from here. Each
        // area is read from the server, and what is done in it is asked of the server.
        try await eventually("the Owner's org role") { joined.names.orgRoles == ["owner"] }
        #expect(joined.hasAdmin)
        await joined.start(.admin)
        let admin = joined.admin
        #expect(admin.failure == nil && admin.loaded && admin.areas == AdminArea.allCases)
        // A new org's Owner sees Getting Started first: the server runs, and they are in.
        #expect(admin.showsStarted && admin.area == .gettingStarted)
        #expect(admin.steps.filter(\.done).map(\.kind).starts(with: [.server, .joined]))
        for area in AdminArea.allCases where area != .gettingStarted {
            await admin.show(area)
            #expect(admin.failure == nil && admin.area == area, "\(area.rawValue): \(admin.failure ?? "")")
        }
        let owner = try #require(admin.people?.first { $0.id == account.user })
        #expect(owner.roles == ["owner"] && owner.enrolled && owner.active && owner.devices == 1 && owner.lastSeenAt != nil)
        #expect(admin.devices?.contains { $0.user == account.user && $0.state == "active" && $0.platform == "macos" } == true)
        #expect(admin.spaces?.contains { $0.home && $0.open } == true && admin.spaces?.contains { $0.name == "Releases" } == true)
        #expect(admin.policies?.trashDays == 30 && admin.policies?.wipeDays == 30 && admin.policies?.startedHidden == false)
        #expect(admin.health != nil && admin.version?.version.isEmpty == false && admin.backups != nil && admin.jobs != nil)
        #expect(admin.chain?.brokenAt == nil && (admin.chain?.rows ?? 0) > 0 && admin.domains?.isEmpty == true && admin.requests?.isEmpty == true)

        // People: someone is invited as an Auditor, put in a new group and taken out of it;
        // their code is withdrawn and another made; they are disabled and enabled again.
        func personRead(_ id: String) throws -> AdminPerson { try #require(admin.people?.first { $0.id == id }) }
        let invitation = await admin.invite("Cy Young", role: "auditor")
        #expect(invitation?.link.hasPrefix("scribant://enrol?") == true && (invitation?.modules.count ?? 0) > 20 && admin.failure == nil)
        let invited = try #require(admin.person)
        var cy = try personRead(invited)
        #expect(cy.name == "Cy Young" && cy.roles == ["auditor"] && !cy.enrolled && cy.code != nil && AdminRules.scope(of: cy) == .invited)
        await admin.makeGroup("Finance", holding: cy)
        cy = try personRead(cy.id)
        #expect(cy.groups.count == 1 && admin.failure == nil)
        let finance = try #require(cy.groups.first)
        try await eventually("the new group, in the directory") { admin.groups.contains { $0.id == finance && $0.name == "Finance" } }
        await admin.setMember(cy, of: finance, false)
        await admin.withdrawCode(of: cy)
        cy = try personRead(cy.id)
        #expect(cy.groups.isEmpty && cy.code == nil && admin.failure == nil)
        await admin.issueCode(for: cy)
        if case .code(let whose, let again)? = admin.sheet {
            #expect(whose.id == cy.id && again.link.hasPrefix("scribant://enrol?") && again.code != invitation?.code && again.expiresAt > .now)
        } else {
            Issue.record("no code was made: \(admin.failure ?? "")")
        }
        admin.sheet = nil
        await admin.setRole(nil, of: cy)
        cy = try personRead(cy.id)
        #expect(cy.roles.isEmpty && admin.failure == nil)
        await admin.setRole("auditor", held: true, of: cy)
        await admin.setActive(false, cy)
        cy = try personRead(cy.id)
        #expect(cy.roles == ["auditor"] && !cy.active && admin.failure == nil)
        await admin.setActive(true, cy)
        cy = try personRead(cy.id)
        #expect(cy.active && admin.failure == nil)

        // The org's name: changed, it comes back with the directory, and its home's space has it.
        let before = admin.orgName
        let renamed = await admin.renameOrg(to: "\(before) Labs")
        #expect(renamed && admin.failure == nil)
        try await eventually("the org's new name") { joined.name == "\(before) Labs" && joined.account.orgName == "\(before) Labs" }
        await admin.show(.spaces)
        #expect(admin.spaces?.first(where: \.home)?.name == "\(before) Labs")
        let renamedBack = await admin.renameOrg(to: before)
        #expect(renamedBack)
        try await eventually("the org's name as it was") { joined.name == before }

        // Policies: set by name, each with who changed it.
        await admin.set(.trashDays, to: .number(90))
        await admin.set(.maxDevices, to: .number(5))
        await admin.set(.externalMail, to: .word("admins"))
        await admin.set(.mailReceipts, to: .on(false))
        await admin.set(.wipeDays, to: .number(nil))
        let set = try #require(admin.policies)
        #expect(set.trashDays == 90 && set.maxDevices == 5 && set.externalMail == "admins" && !set.mailReceipts && set.wipeDays == nil && admin.failure == nil)
        #expect(set.change(of: .wipeDays)?.by == account.user && set.change(of: .deviceApproval) == nil)
        #expect(admin.steps.first { $0.kind == .policies }?.done == true)

        // Spaces: one is made with its Manager, who is changed; it is archived and brought back.
        func spaceRead(_ id: String) throws -> AdminSpace { try #require(admin.spaces?.first { $0.id == id }) }
        let madeBoard = await admin.makeSpace(AdminSpaceWritten(name: "Board", description: "For the board.", restricted: true, managers: [cy.id]))
        let madeID = try #require(admin.space)
        var board = try spaceRead(madeID)
        #expect(madeBoard && board.name == "Board" && !board.open && !board.archived && board.managers == [cy.id] && board.description == "For the board.")

        // Emergency access to it: asked for, opened at once in an org that asks for no
        // second approver, and ended.
        let askedAccess = await admin.requestAccess(AdminRequestWritten(object: board.id, hours: 1, reason: "A dispute"))
        var emergency = try #require(admin.requests?.first { $0.id == admin.request })
        #expect(askedAccess && AdminRules.state(of: emergency) == .open && emergency.spaceName == "Board" && emergency.hours == 1 && emergency.requester == account.user)
        #expect(admin.count(of: .emergency) == AdminCount())
        await admin.end(emergency)
        emergency = try #require(admin.requests?.first { $0.id == emergency.id })
        #expect(AdminRules.state(of: emergency) == .ended && admin.failure == nil)

        await admin.setManager(account.user, of: board, true)
        await admin.setManager(cy.id, of: board, false)
        board = try spaceRead(board.id)
        #expect(board.managers == [account.user] && admin.failure == nil)
        await admin.archive(board, true)
        board = try spaceRead(board.id)
        #expect(board.archived && admin.failure == nil)
        await admin.archive(board, false)
        board = try spaceRead(board.id)
        #expect(!board.archived && admin.failure == nil)

        // Audit: the log is searched by action and by words, shows what was done under the
        // request, is exported as it was written, and its chain holds.
        await admin.show(.audit)
        admin.auditAction = "policy_changed"
        await admin.searchAudit()
        let changes = try #require(admin.entries)
        #expect(changes.count >= 5 && changes.allSatisfy { $0.action == "policy_changed" && $0.actor == account.user })
        #expect(AdminWords.subject(of: try #require(changes.first), known: admin.known) == "Wipe a device not seen for")
        await admin.showAudit(of: emergency)
        let under = try #require(admin.entries)
        #expect(admin.auditAction == nil && !under.isEmpty && under.allSatisfy { AdminRules.underEmergency($0) })
        #expect(under.contains { $0.action == "emergency_access" && $0.object == board.id && $0.actor == account.user })
        admin.filter = ""
        let exportFile = folder.appending(path: "audit.jsonl")
        let exported = await admin.exportAudit(to: exportFile)
        let exportedLines = try String(contentsOf: exportFile, encoding: .utf8).split(separator: "\n")
        #expect(exported == exportedLines.count && exportedLines.count >= (admin.chain?.rows ?? .max) && admin.failure == nil)
        let firstLine = try #require(exportedLines.first)
        let firstRow = try #require(try JSONSerialization.jsonObject(with: Data(firstLine.utf8)) as? [String: Any])
        #expect(firstRow["seq"] as? Int == 1 && firstRow["hash"] is String && firstRow["details"] is [String: Any])
        admin.notice = nil
        // The export is itself in the log, which is read again after it.
        #expect(admin.entries?.contains { $0.action == "audit_exported" && $0.actor == account.user } == true)
        await admin.checkChain()
        #expect(admin.chain?.brokenAt == nil && (admin.chain?.rows ?? 0) >= (admin.entries?.first?.seq ?? .max))

        // Mail domains: one is added, with the records it needs, and removed.
        await admin.show(.mailDomains)
        let addedDomain = await admin.addDomain("Mail.Example.test")
        let domain = try #require(admin.domains?.first)
        #expect(addedDomain && domain.name == "mail.example.test" && domain.records.map(\.kind).sorted() == ["dkim", "dmarc", "mx", "spf"])
        #expect(!AdminRules.verified(domain) && admin.domain == domain.id && admin.addresses.isEmpty)

        // A shared mailbox (spec 8.3): made for the Finance group, with an address on the
        // domain and its tickets on; then renamed, and its tickets turned off. The directory
        // is sent again each time, and Admin's list is the directory's.
        await admin.show(.people)
        let madeMailbox = await admin.makeMailbox(AdminMailboxWritten(name: "Billing", address: "Billing@", group: finance, local: "billing", domain: domain.name, tickets: true, key: "bill"))
        #expect(madeMailbox && admin.failure == nil && admin.peopleScope == .mailboxes)
        try await eventually("the new mailbox, with its tickets") { admin.mailboxes.contains { $0.address == "billing" && $0.ticketKey == "BILL" } }
        let billing = try #require(admin.mailboxes.first { $0.address == "billing" })
        #expect(billing.id == admin.mailbox && billing.name == "Billing" && billing.group == finance)
        #expect(admin.addresses(of: billing).map(\.address) == ["billing@mail.example.test"])
        await admin.rename(billing, to: "Accounts")
        await admin.setTickets(false, of: billing)
        #expect(admin.failure == nil)
        try await eventually("the mailbox renamed, and its tickets off") { admin.mailboxes.contains { $0.id == billing.id && $0.name == "Accounts" && !$0.tickets } }
        // A second at its name in Mail is refused, with the server's reason.
        let again = await admin.makeMailbox(AdminMailboxWritten(name: "Again", address: "billing", group: finance))
        #expect(!again && admin.failure?.contains("billing@") == true)
        admin.failure = nil
        // An address for the person's own mailbox; then both are taken away again.
        let me = try #require(admin.people?.first { $0.id == account.user })
        #expect(await admin.addAddress(" Sam ", at: domain.name, to: .person(me)))
        #expect(admin.addresses(of: me).map(\.address) == ["sam@mail.example.test"] && admin.addresses.count == 2)
        // With one address, or none on a verified domain, there is nothing to choose to send from.
        #expect(AdminRules.sending(admin.addresses(of: me)).isEmpty)
        for address in admin.addresses { await admin.remove(address) }
        #expect(admin.addresses.isEmpty && admin.failure == nil)

        await admin.show(.mailDomains)
        await admin.remove(domain)
        #expect(admin.domains?.isEmpty == true && admin.failure == nil)

        // Health: the backups' settings are changed, and read back.
        await admin.show(.health)
        var backupsWritten = AdminBackupsWritten(try #require(admin.backups?.settings))
        backupsWritten.everyHours = 24
        backupsWritten.atHour = 4
        backupsWritten.timeZone = "America/Toronto"
        backupsWritten.keepDays = 30
        let savedBackups = await admin.setBackups(backupsWritten)
        let backupSettings = try #require(admin.backups?.settings)
        #expect(savedBackups && backupSettings.everyHours == 24 && backupSettings.atHour == 4 && backupSettings.timeZone == "America/Toronto")
        #expect(backupSettings.keepDays == 30 && backupSettings.place.kind == "folder" && admin.failure == nil)

        // Someone leaves: they are offboarded, and what they owned handed to the Owner.
        let offboarded = await admin.offboard(cy, successor: owner, handOver: false)
        cy = try personRead(cy.id)
        #expect(offboarded && !cy.active && admin.notice?.title == "Cy Young Was Offboarded" && admin.failure == nil)
        admin.notice = nil

        // Getting Started is hidden, for everyone who runs the org.
        await admin.show(.gettingStarted)
        await admin.hideStarted()
        #expect(admin.policies?.startedHidden == true && !admin.showsStarted && admin.area == .people && admin.failure == nil)
    }

    /// Reply opens a window on a draft that holds the mail it answers, quoted. The box under
    /// the conversation can take that draft up before the window opens: it lets go of it, and
    /// the words it was reading do not come back to it (Aaron, 2026-12-29).
    private func aReplysWindowLeavesTheBoxEmpty(_ mail: MailModel) async throws {
        let thread = try #require(mail.thread)
        var taken = 0
        for _ in 0..<5 {
            let quoted = try #require(await mail.begin(.reply, in: thread))
            let end = ContinuousClock.now + .seconds(5)
            while thread.replyDraft != quoted, ContinuousClock.now < end { await Task.yield() }
            if thread.replyDraft == quoted, thread.replyText.isEmpty { taken += 1 }
            let window = try #require(mail.compose(quoted))
            await window.load()
            #expect(window.fresh && window.text.contains("> "))
            try await Task.sleep(for: .milliseconds(300))
            #expect(thread.replyText.isEmpty && thread.replyDraft == nil)
            await window.discard()
            window.close()
            try await eventually("no draft left") { thread.conversation?.drafts.isEmpty == true }
        }
        // It was between the two at least once, or this has shown nothing.
        #expect(taken > 0)
    }

    private func eventually(_ what: String, _ check: () async -> Bool) async throws {
        for _ in 0..<300 {
            if await check() { return }
            try await Task.sleep(for: .milliseconds(100))
        }
        Issue.record("never came: \(what)")
    }
}

/// The server `apps/mac/join-test.sh` started.
nonisolated struct RealServer: Sendable {
    let address: String
    let fingerprint: String
    let code: String
    /// Its certificate authority's certificate, as PEM.
    let certificate: String

    static let named = from("JOIN_TEST")
    /// A second server, with an org of its own (spec 9.4).
    static let second = from("JOIN_TEST_SECOND")

    private static func from(_ prefix: String) -> RealServer? {
        let environment = ProcessInfo.processInfo.environment
        guard let address = environment["\(prefix)_ADDRESS"], let fingerprint = environment["\(prefix)_FINGERPRINT"],
              let code = environment["\(prefix)_CODE"], let authority = environment["\(prefix)_CA"],
              let certificate = try? String(contentsOfFile: authority, encoding: .utf8)
        else { return nil }
        return RealServer(address: address, fingerprint: fingerprint.replacing(" ", with: ""), code: code, certificate: certificate)
    }
}
