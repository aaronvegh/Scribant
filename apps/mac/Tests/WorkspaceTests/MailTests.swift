import Foundation
import Testing
@testable import Workspace

private func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
    try Core.decoder.decode(type, from: Data(json.utf8))
}

private func row(_ id: String, from: String = "ada-box", subject: String = "Hello", unread: Bool = false, waitingOnMe: String? = nil, waitingOnOthers: String? = nil, ticket: String = "null", claim: String = "null") -> String {
    """
    {"conversation": "\(id)", "item": "\(id)-2", "items": ["\(id)", "\(id)-2"], "received": "\(id)", "from": "\(from)", "author": "ada",
     "to": ["bob"], "subject": "\(subject)", "snippet": "The start of it", "at": "2026-06-18T15:58:29.5Z", "count": 2, "unread": \(unread),
     "starred": false, "importance": null, "respondBy": null,
     "waitingOnMe": \(waitingOnMe.map { "\"\($0)\"" } ?? "null"), "waitingOnOthers": \(waitingOnOthers.map { "\"\($0)\"" } ?? "null"),
     "awaitingDecision": false, "claim": \(claim), "ticket": \(ticket), "labels": [], "attached": false, "pending": false, "refused": null,
     "held": null, "undelivered": false, "outside": false}
    """
}

private func item(_ id: String, read: Bool, more: String = "") -> String {
    """
    {"id": "\(id)", "conversation": "c", "author": "ada", "from": "ada-box", "to": ["bob"], "cc": [], "bcc": ["zed"], "subject": "Hello",
     "body": {"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Hi"}]}]},
     "attachments": [{"id": "f1", "name": "plan.pdf", "mediaType": "application/pdf", "size": 2048, "thumbnail": false, "width": null,
                      "height": null, "restricted": false, "upload": null}],
     "at": "2026-06-18T15:58:29Z", "replyTo": null, "forwarded": null, "auto": null, "importance": "high",
     "respondBy": "2026-06-20T12:00:00Z", "approval": true, "decisions": [{"by": "bob", "decision": "approved", "pending": false}],
     "claims": [], "tickets": [], "note": false, "read": \(read), "starred": false, "labels": [], "filed": [], "receipts": [],
     "pending": false, "refused": null, "outside": null, "delivery": []\(more)}
    """
}

private func names() throws -> Names {
    let names = Names()
    names.apply(try decode(Directory.self, """
    {"orgId": "o", "orgName": "Northwind", "people": [{"id": "ada", "name": "Ada Lovelace", "active": true}, {"id": "bob", "name": "Bob", "active": true}],
     "groups": [{"id": "g", "name": "Engineering", "everyone": false}],
     "mailboxes": [{"audience": "ada-box", "id": "m1", "user": "ada", "address": null, "name": null},
                   {"audience": "support-box", "id": "m2", "user": null, "address": "support", "name": null},
                   {"audience": "sales-box", "id": "m3", "user": null, "address": "sales", "name": "Sales"}],
     "myGroups": [], "myOrgRoles": [], "navigation": []}
    """))
    names.apply([Contact(id: "dana", address: "dana@plumbing.example", name: "Dana Whitfield"), Contact(id: "anon", address: "x@y.example", name: nil)])
    return names
}

@Suite struct MailTests {
    @Test func principalsAreNamedWhateverTheyAre() throws {
        let names = try names()
        #expect(names.orgName == "Northwind")
        #expect(names.name(of: "ada") == "Ada Lovelace")
        // A personal mailbox is its person; a role mailbox its name, or its address.
        #expect(names.name(of: "ada-box") == "Ada Lovelace")
        #expect(names.name(of: "support-box") == "support@")
        #expect(names.name(of: "sales-box") == "Sales")
        #expect(names.name(of: "g") == "Engineering")
        #expect(names.name(of: "dana") == "Dana Whitfield")
        #expect(names.name(of: "anon") == "x@y.example")
        #expect(names.name(of: "nobody") == "Someone")
        #expect(names.isOutside("dana") && !names.isOutside("ada"))
        #expect(names.outsideAddress(of: "dana") == "dana@plumbing.example")
    }

    @Test func aListIsReadAndFiltered() throws {
        let list = try decode(MailList.self, """
        {"atStart": false, "rows": [
          \(row("a", unread: true)),
          \(row("b", subject: "Invoices", waitingOnMe: "2026-06-20T12:00:00Z")),
          \(row("c", from: "support-box", waitingOnOthers: "2026-06-21T12:00:00Z")),
          \(row("d", ticket: "{\"mailbox\": \"m2\", \"key\": \"SUPPORT\", \"number\": 318, \"status\": \"waiting\", \"priority\": \"urgent\", \"at\": \"2026-06-18T15:58:29Z\", \"issues\": [], \"pending\": false}"))
        ]}
        """)
        #expect(!list.atStart)
        #expect(list.rows.map(\.id) == ["a", "b", "c", "d"])
        #expect(list.rows[0].items == ["a", "a-2"])
        #expect(list.rows[3].ticket?.number == 318)
        let names = try names()
        func shown(_ filter: MailModel.Filter, search: String = "", sent: Bool = false) -> [String] {
            MailModel.filtered(list.rows, by: filter, search: search, sent: sent, names: names).map(\.id)
        }
        #expect(shown(.all) == ["a", "b", "c", "d"])
        #expect(shown(.unread) == ["a"])
        // What needs a reply from this mailbox; in Sent, what waits on others.
        #expect(shown(.needsReply) == ["b"])
        #expect(shown(.needsReply, sent: true) == ["c"])
        // The search matches the subject, the start of the text, or who it is from.
        #expect(shown(.all, search: " invoic ") == ["b"])
        #expect(shown(.all, search: "support@") == ["c"])
        #expect(shown(.all, search: "start of") == ["a", "b", "c", "d"])
        #expect(shown(.unread, search: "invoices").isEmpty)
    }

    @Test func rowsAreChosenAsAMacListChoosesThem() {
        let order = ["a", "b", "c", "d", "e"]
        var anchor: String?
        var selection = MailModel.clicked("b", command: false, shift: false, selection: [], anchor: &anchor, order: order)
        #expect(selection == ["b"] && anchor == "b")
        // ⇧ reaches from the last one chosen, either way; ⌘ adds and takes out.
        selection = MailModel.clicked("d", command: false, shift: true, selection: selection, anchor: &anchor, order: order)
        #expect(selection == ["b", "c", "d"] && anchor == "b")
        selection = MailModel.clicked("a", command: false, shift: true, selection: selection, anchor: &anchor, order: order)
        #expect(selection == ["a", "b"])
        selection = MailModel.clicked("e", command: true, shift: false, selection: selection, anchor: &anchor, order: order)
        #expect(selection == ["a", "b", "e"] && anchor == "e")
        selection = MailModel.clicked("a", command: true, shift: false, selection: selection, anchor: &anchor, order: order)
        #expect(selection == ["b", "e"])
        // With nothing chosen before, ⇧ chooses the row alone.
        anchor = nil
        #expect(MailModel.clicked("c", command: false, shift: true, selection: [], anchor: &anchor, order: order) == ["c"])
    }

    @Test func theNextRowIsChosenWhenRowsLeave() throws {
        let rows = try decode(MailList.self, "{\"atStart\": true, \"rows\": [\(row("a")), \(row("b")), \(row("c")), \(row("d"))]}").rows
        #expect(MailModel.next(after: ["b"], in: rows) == "c")
        #expect(MailModel.next(after: ["b", "c"], in: rows) == "d")
        // The last rows leaving, the one before them is chosen; all leaving, none.
        #expect(MailModel.next(after: ["c", "d"], in: rows) == "b")
        #expect(MailModel.next(after: ["a", "b", "c", "d"], in: rows) == nil)
        #expect(MailModel.next(after: ["z"], in: rows) == nil)
    }

    @Test func earlierReadItemsFoldAway() throws {
        let conversation = try decode(MailConversation.self, """
        {"drafts": [], "items": [\(item("1", read: true)), \(item("2", read: false)), \(item("3", read: true)), \(item("4", read: true))]}
        """)
        // The newest always shows, and so does anything unread.
        #expect(MailThread.folded(conversation.items) == ["1", "3"])
        #expect(MailThread.folded([]) == [])
        let first = conversation.items[0]
        #expect(first.attachments.first?.name == "plan.pdf" && first.attachments.first?.size == 2048)
        #expect(first.decisions == [MailDecision(by: "bob", decision: "approved", pending: false)])
        #expect(first.respondBy != nil && first.importance == "high")
    }

    @Test func aPlaceIsKeptOnlyWhileItIsTheUsers() throws {
        let navigation = try decode(MailNavigation.self, """
        {"container": "mail", "atStart": false, "drafts": 2, "quarantined": 0,
         "folders": [{"id": "f1", "name": "Receipts", "pending": false}], "labels": [{"id": "l1", "name": "Press", "pending": false}],
         "mailboxes": [
           {"id": "m1", "audience": "ada-box", "kind": "personal", "user": "ada", "address": null, "name": null, "own": true, "unread": 3, "delegates": [], "ticketKey": null},
           {"id": "m2", "audience": "support-box", "kind": "role", "user": null, "address": "support", "name": null, "own": false, "unread": 12, "delegates": [], "ticketKey": "SUPPORT"}]}
        """)
        #expect(navigation.own?.id == "m1" && navigation.mailboxes[1].isRole)
        func holds(_ mailbox: String, _ folder: MailFolder) -> Bool {
            MailModel.holds(.list(mailbox: mailbox, folder: folder), in: navigation)
        }
        #expect(holds("m1", .inbox) && holds("m1", .trash) && holds("m1", .folder("f1")) && holds("m1", .label("l1")))
        // A folder or label since deleted, a mailbox no longer the user's.
        #expect(!holds("m1", .folder("gone")) && !holds("m1", .label("gone")) && !holds("m9", .inbox))
        // Folders, labels and the Trash are the user's own mailbox's alone.
        #expect(holds("m2", .inbox) && holds("m2", .archive))
        #expect(!holds("m2", .trash) && !holds("m2", .folder("f1")))
        // A place is kept as it is written, and read back the same.
        let place = MailModel.Place.list(mailbox: "m1", folder: .folder("f1"))
        #expect(try JSONDecoder().decode(MailModel.Place.self, from: JSONEncoder().encode(place)) == place)
        #expect(MailWords.title(of: .folder("f1"), in: navigation) == "Receipts")
        #expect(MailFolder.inbox.filedAs == "inbox" && MailFolder.folder("f1").filedAs == "f1" && MailFolder.starred.filedAs == nil)
    }

    @Test func repliesAndForwardsAreWorkedOutFromWhatTheyAnswer() throws {
        let conversation = try decode(MailConversation.self, """
        {"drafts": [{"id": "d1", "mail": {"from": "m1", "subject": "Re: Hello", "body": {"type": "doc", "content": []}, "to": ["ada-box"], "cc": [], "bcc": [],
                     "replyTo": "1", "forwarded": null, "importance": null, "respondBy": null, "approval": false, "note": false, "attachments": []},
                     "files": [], "sendAt": null, "savedAt": "2026-06-18T16:00:00Z", "pending": false}],
         "items": [\(item("1", read: true))]}
        """)
        let received = conversation.items[0]
        #expect(conversation.drafts.first?.mail.replyTo == "1")
        #expect(conversation.drafts.first?.mail.body == .object(["type": .string("doc"), "content": .array([])]))
        let navigation = try decode(MailNavigation.self, """
        {"container": null, "atStart": true, "drafts": 0, "quarantined": 0, "folders": [], "labels": [],
         "mailboxes": [{"id": "mb", "audience": "bob-box", "kind": "personal", "user": "bob", "address": null, "name": null, "own": true, "unread": 0, "delegates": [], "ticketKey": null}]}
        """)
        let mine = MailWriting.mine(me: "bob", navigation: navigation)
        #expect(mine == ["bob", "bob-box"])

        // To its sender alone; or to everyone on it but the user, with those copied.
        let reply = MailWriting.reply(to: received, all: false, from: "mb", mine: mine)
        #expect(reply.to == ["ada-box"] && reply.cc.isEmpty && reply.replyTo == "1" && reply.from == "mb")
        #expect(reply.subject == "Re: Hello")
        let everyone = try decode(MailItem.self, item("2", read: true)
            .replacingOccurrences(of: "\"to\": [\"bob\"]", with: "\"to\": [\"bob\", \"g\", \"bob-box\", \"g\"]")
            .replacingOccurrences(of: "\"cc\": []", with: "\"cc\": [\"zed\", \"bob\"]"))
        let all = MailWriting.reply(to: everyone, all: true, from: "mb", mine: mine)
        #expect(all.to == ["ada-box", "g"] && all.cc == ["zed"])
        // What the user sent themselves is answered to those it went to.
        let own = try decode(MailItem.self, item("3", read: true).replacingOccurrences(of: "\"from\": \"ada-box\"", with: "\"from\": \"bob-box\""))
        #expect(MailWriting.reply(to: own, all: false, from: "mb", mine: mine).to == ["bob"])
        // Mail from outside that asks for its answers elsewhere is answered there, as mail is.
        let asking = try decode(MailItem.self, item("4", read: true).replacingOccurrences(of: #""outside": null"#, with: """
        "outside": {"checks": {"spf": "pass", "dkim": "pass", "dmarc": "pass", "score": 0, "failed": false, "relayed": false},
                    "html": null, "remoteImages": [], "quarantine": null,
                    "answerTo": [{"address": "kim@far.example", "name": "Kim Lee"}, {"address": "desk@far.example", "name": null}]}
        """))
        #expect(MailWriting.reply(to: asking, all: false, from: "mb", mine: mine).to == ["kim@far.example", "desk@far.example"])
        #expect(MailWriting.reply(to: asking, all: true, from: "mb", mine: mine).to == ["kim@far.example", "desk@far.example"])
        #expect(MailItemView.recipients(of: asking, names: try names()).hasSuffix("replies go to Kim Lee <kim@far.example>, desk@far.example"))
        #expect(!MailItemView.recipients(of: received, names: try names()).contains("replies go to"))

        #expect(MailWriting.subject(.reply, "re: Hello") == "re: Hello")
        #expect(MailWriting.subject(.forward, "Hello") == "Fwd: Hello")
        #expect(MailWriting.subject(.forward, "FWD: Hello") == "FWD: Hello")
        // A forward carries the words and the files the reader may see.
        #expect(received.body?.json == .object(["type": .string("doc"), "content": .array([.object(["type": .string("paragraph"), "content": .array([.object(["type": .string("text"), "text": .string("Hi")])])])])]))
        let forward = MailWriting.forward(received, body: .string("words"), from: "mb")
        #expect(forward.forwarded == "1" && forward.attachments == ["f1"] && forward.to.isEmpty && forward.subject == "Fwd: Hello")
        let sent = forward.parameters
        #expect(sent["forwarded"] as? String == "1" && sent["replyTo"] == nil && sent["body"] as? String == "words")
        #expect(JSON.object(["a": .array([.number(1), .bool(true), .null])]).any as? [String: [AnyHashable]] != nil)
    }

    @Test func recipientsAreOfferedFromTheDirectoryAndFromAddresses() throws {
        let names = try names()
        let candidates = MailWriting.candidates(names: names, me: "bob")
        // The people but the user, the groups, and the role mailboxes; by name.
        #expect(candidates.map(\.name) == ["Ada Lovelace", "Engineering", "Sales", "support@"])
        #expect(candidates.map(\.kind) == [.person, .group, .mailbox, .mailbox])
        func offered(_ typed: String, chosen: [String] = []) -> [String] {
            MailWriting.suggestions(for: typed, among: candidates, chosen: chosen).map(\.id)
        }
        #expect(offered("  ") == [])
        #expect(offered("a") == ["ada", "sales-box"])
        #expect(offered("ENG") == ["g"])
        #expect(offered("a", chosen: ["ada"]) == ["sales-box"])
        // An address typed whole is someone outside, offered first, once.
        #expect(offered("Dana@Plumbing.Example") == ["dana@plumbing.example"])
        #expect(offered("dana@plumbing.example", chosen: ["dana@plumbing.example"]) == [])
        #expect(MailWriting.suggestions(for: "x@y.example", among: candidates, chosen: []).first?.kind == .outside)
        for bad in ["dana@plumbing", "dana plumbing@x.example", "@x.example", "dana@x.e", "a@b@c.example", "<dana@x.example>"] {
            #expect(!MailWriting.looksLikeAddress(bad), "\(bad)")
        }
        #expect(MailWriting.looksLikeAddress("d.w+tag@mail.plumbing.example"))

        // A chosen recipient is shown as what it is.
        #expect(MailWriting.recipient("ada", names: names) == MailRecipient(id: "ada", name: "Ada Lovelace", kind: .person))
        #expect(MailWriting.recipient("g", names: names).kind == .group)
        #expect(MailWriting.recipient("support-box", names: names) == MailRecipient(id: "support-box", name: "support@", kind: .mailbox))
        #expect(MailWriting.recipient("new@far.example", names: names) == MailRecipient(id: "new@far.example", name: "new@far.example", kind: .outside))
        #expect(MailWriting.recipient("dana", names: names) == MailRecipient(id: "dana", name: "Dana Whitfield", kind: .outside))
    }

    @Test func mailIsSentWhenItSaysSomethingToSomeone() throws {
        let names = try names()
        var mail = MailComposed()
        #expect(MailWriting.isEmpty(mail, text: " \n"))
        #expect(!MailWriting.canSend(mail, text: "Words"))
        mail.cc = ["ada"]
        #expect(!MailWriting.canSend(mail, text: "  "))
        #expect(MailWriting.canSend(mail, text: "Words"))
        mail.subject = "Hello"
        #expect(MailWriting.canSend(mail, text: ""))
        mail.subject = ""
        mail.attachments = ["f1"]
        #expect(MailWriting.canSend(mail, text: ""))
        #expect(!MailWriting.isEmpty(mail, text: ""))

        // Some inside and some outside: the person is told who gets it as email.
        #expect(MailWriting.outsideAmongOthers(mail, names: names).isEmpty)
        mail.to = ["dana", "x@far.example"]
        #expect(MailWriting.outsideAmongOthers(mail, names: names).map(\.name) == ["Dana Whitfield", "x@far.example"])
        mail.cc = []
        #expect(MailWriting.outsideAmongOthers(mail, names: names).isEmpty)

        // Closing the window: what was written is asked about; what was never touched goes.
        #expect(MailWriting.closing(changed: true, fresh: true, empty: false) == .ask)
        #expect(MailWriting.closing(changed: true, fresh: false, empty: true) == .delete)
        #expect(MailWriting.closing(changed: false, fresh: true, empty: false) == .delete)
        #expect(MailWriting.closing(changed: false, fresh: false, empty: false) == .keep)

        #expect(MailWriting.opening(signature: nil) == "")
        #expect(MailWriting.opening(signature: " Jonas\nEngineering \n") == "\n\nJonas\nEngineering")
    }

    @Test func aReplyInAWindowQuotesTheMailItAnswers() throws {
        let at = try #require(Core.date("2026-12-18T14:05:00Z"))
        let text = MailWriting.quoting("Hi all,\n\nThe *office* is closed.\n- VPN up\n", by: "Ada_B", at: at)
        let lines = text.components(separatedBy: "\n")
        // Who wrote it and when, then their words, quoted.
        #expect(lines[0].hasPrefix("On ") && lines[0].hasSuffix(", Ada\\_B wrote:"))
        #expect(lines[1].isEmpty)
        #expect(Array(lines[2...]) == ["> Hi all,", ">", "> The *office* is closed.", "> - VPN up"])
        #expect(MailWriting.quoting(" \n", by: "Ada", at: at).isEmpty)
    }

    @Test func theLinesAReplyQuotesAreShownLighter() throws {
        var words = MailWritingFormat.marked("Thanks!\n\nOn Jun 25, Ada wrote:\n\n> Team,\n>\n  > Oliver")
        func marked() -> [String] {
            words.runs[MailWritingFormat.QuotedLine.self].filter { $0.0 == true }.map { String(words[$0.1].characters) }
        }
        // Each line that begins with ">" is marked, and nothing else.
        #expect(marked() == ["> Team,", ">", "  > Oliver"])
        #expect(!MailWritingFormat.mark(&words))
        // Its ">" taken away, a line is no longer marked; typed, it is.
        let mark = try #require(words.characters.firstIndex(of: ">"))
        words.removeSubrange(mark..<words.characters.index(after: mark))
        words.append(AttributedString("\n> More"))
        #expect(MailWritingFormat.mark(&words))
        #expect(marked() == [">", "  > Oliver", "> More"])
        // The quoted lines are lighter; the rest take the editor's colour.
        var quoted = AttributeContainer()
        quoted[MailWritingFormat.QuotedLine.self] = true
        MailWritingFormat().constrain(&quoted)
        #expect(quoted.foregroundColor == .secondary)
        var plain = AttributeContainer()
        plain.foregroundColor = .red
        MailWritingFormat().constrain(&plain)
        #expect(plain.foregroundColor == nil)
    }

    @Test func mailFiledElsewhereLeavesOnlyAPlaceToFile() {
        #expect(MailFolder.inbox.loses(filedIn: "archive"))
        #expect(MailFolder.folder("vendors").loses(filedIn: "inbox"))
        #expect(MailFolder.trash.loses(filedIn: "deleted"))
        // Filed where it is, it stays.
        #expect(!MailFolder.inbox.loses(filedIn: "inbox"))
        // Sent, Starred and a label's list keep mail wherever it is filed.
        #expect(!MailFolder.sent.loses(filedIn: "archive"))
        #expect(!MailFolder.starred.loses(filedIn: "archive"))
        #expect(!MailFolder.label("follow-up").loses(filedIn: "trash"))
    }

    @Test func mailIsSentLaterTomorrowOrOnMonday() throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try #require(TimeZone(identifier: "UTC"))
        func times(_ now: String) throws -> [String] {
            MailWriting.laterTimes(now: try #require(Core.date(now)), calendar: calendar).map { $0.formatted(.iso8601) }
        }
        // A Thursday: tomorrow, and the Monday after.
        #expect(try times("2026-06-18T15:00:00Z") == ["2026-06-19T09:00:00Z", "2026-06-22T09:00:00Z"])
        // A Sunday: tomorrow is Monday, so the Monday offered is the next one.
        #expect(try times("2026-06-21T23:30:00Z") == ["2026-06-22T09:00:00Z", "2026-06-29T09:00:00Z"])
    }

    @Test func aFileIsNamedAsAFileOnDiskMayBe() {
        #expect(Files.safeName("plan.pdf") == "plan.pdf")
        // No path, nothing hidden, nothing that is not a character, and not too long.
        #expect(Files.safeName("../../etc/passwd") == "-..-etc-passwd")
        #expect(Files.safeName("a:b\u{7}c") == "a-b-c")
        #expect(Files.safeName(" .hidden ") == "hidden")
        #expect(Files.safeName("...") == "Attachment")
        #expect(Files.safeName(String(repeating: "x", count: 300)).count == 200)
    }

    @Test func timesAreWordedByHowNearTheyAre() throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try #require(TimeZone(identifier: "UTC"))
        let now = try #require(Core.date("2026-06-18T15:00:00Z"))
        func short(_ text: String) throws -> String {
            MailWords.short(try #require(Core.date(text)), now: now, calendar: calendar)
        }
        #expect(try short("2026-06-17T09:00:00Z") == "Yesterday")
        #expect(try short("2026-06-14T09:00:00Z") == "Sunday")
        #expect(try short("2026-06-01T09:00:00Z").contains("Jun"))
        #expect(try short("2025-06-01T09:00:00Z").contains("2025"))
        #expect(MailWords.ticketStatus("waiting") == "Waiting")
    }

    @Test func whatIsTypedInARecipientsFieldIsTakenAsFarAsItCanBe() throws {
        let names = try names()
        let candidates = MailWriting.candidates(names: names, me: "bob")
        func taken(_ typed: String, chosen: [String] = []) -> ([String], String) {
            let (recipients, rest) = MailWriting.taken(from: typed, among: candidates, chosen: chosen)
            return (recipients.map(\.id), rest)
        }
        // Nothing is taken until a separator says a piece is whole.
        #expect(taken("ada") == ([], "ada"))
        #expect(taken("dana@plumbing.example") == ([], "dana@plumbing.example"))
        // An address, a name in full, or the one name the words can mean.
        #expect(taken("dana@plumbing.example,") == (["dana@plumbing.example"], ""))
        #expect(taken("Engineering; ") == (["g"], ""))
        #expect(taken("eng,") == (["g"], ""))
        // What can mean two stays, without its comma, and is not read again.
        #expect(taken("a,") == ([], "a "))
        #expect(taken("a ") == ([], "a "))
        // A pasted list: each that can be taken is, once; what follows the last comma stays.
        #expect(taken("Dana <dana@plumbing.example>, x@y.example\nx@y.example, sup") == (["dana@plumbing.example", "x@y.example"], "sup"))
        #expect(taken("ada lovelace,", chosen: ["ada"]) == ([], ""))

        // A suggestion's completion says which suggestion it was, where nobody sees it.
        let offered = MailWriting.suggestions(for: "a", among: candidates, chosen: [])
        let completion = MailWriting.completion(of: offered[1], at: 1)
        #expect(completion.hasPrefix("Sales") && completion.count == "Sales".count + 2)
        #expect(MailWriting.completed(completion) == 1)
        #expect(MailWriting.completed(MailWriting.completion(of: offered[0], at: 0)) == 0)
        #expect(MailWriting.completed("Sales") == nil)
    }

    @Test func aDraftIsWordedForItsListAndItsPage() throws {
        let names = try names()
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try #require(TimeZone(identifier: "UTC"))
        let now = try #require(Core.date("2026-06-18T15:00:00Z"))
        func when(_ text: String) throws -> String {
            MailWords.when(try #require(Core.date(text)), now: now, calendar: calendar)
        }
        #expect(try when("2026-06-18T17:30:00Z").hasPrefix("today at "))
        #expect(try when("2026-06-19T09:00:00Z").hasPrefix("tomorrow at "))
        #expect(try when("2026-06-22T09:00:00Z").hasPrefix("Monday at "))
        #expect(try when("2026-07-22T09:00:00Z").contains("Jul"))
        #expect(MailWords.whenTitle(try #require(Core.date("2026-06-19T09:00:00Z")), now: now, calendar: calendar).hasPrefix("Tomorrow at "))

        let draft = try decode(MailDraft.self, """
        {"id": "d1", "savedAt": "2026-06-18T14:15:00Z", "sendAt": "2026-06-19T09:00:00Z", "files": [],
         "mail": {"from": "m1", "subject": "The deck", "to": ["ada", "g"], "cc": ["new@far.example"], "bcc": [], "replyTo": null,
                  "forwarded": null, "importance": "high", "respondBy": "2026-06-20T12:00:00Z", "approval": true, "note": false, "attachments": [],
                  "body": {"type": "doc", "content": [
                      {"type": "paragraph", "content": [{"type": "text", "text": "Hi "}, {"type": "mention", "attrs": {"id": "ada", "label": "Ada"}}, {"type": "text", "text": ","}]},
                      {"type": "bulletList", "content": [{"type": "listItem", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "One"}]}]},
                                                          {"type": "listItem", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Two"}]}]}]}]}}}
        """)
        #expect(MailDraftWords.to(draft, names: names) == "To Ada Lovelace, Engineering, new@far.example")
        #expect(draft.words == "Hi @Ada, One Two")
        #expect(!draft.answers)
        #expect(MailComposeMarks.marks(of: draft.mail).count == 3)
        #expect(Block.blocks(of: draft.node).count == 2)
        let empty = try decode(MailDraft.self, """
        {"id": "d2", "savedAt": "2026-06-18T14:15:00Z", "sendAt": null, "files": [],
         "mail": {"from": "m1", "subject": "", "to": [], "cc": [], "bcc": [], "replyTo": "i1", "forwarded": null, "importance": null,
                  "respondBy": null, "approval": false, "note": false, "attachments": [], "body": null}}
        """)
        #expect(MailDraftWords.to(empty, names: names) == "No recipients")
        #expect(empty.words.isEmpty && empty.answers && empty.node == nil)
        #expect(MailComposeMarks.marks(of: empty.mail).isEmpty)
    }

    @Test func aSupportMailboxIsShownByItsTicketsStates() throws {
        func ticket(_ status: String, issues: String = "[]") -> String {
            "{\"mailbox\": \"m2\", \"key\": \"SUPPORT\", \"number\": 1, \"status\": \"\(status)\", \"priority\": \"normal\", \"at\": \"2026-06-18T15:58:29Z\", \"issues\": \(issues), \"pending\": false}"
        }
        func claimed(_ by: String) -> String { "{\"mailbox\": \"m2\", \"by\": \"\(by)\", \"done\": false, \"pending\": false}" }
        let issue = "{\"id\": \"i1\", \"key\": \"BUG-212\", \"title\": \"Five steps\", \"status\": \"progress\", \"waiting\": 2, \"pending\": false}"
        let list = try decode(MailList.self, """
        {"atStart": true, "rows": [
          \(row("a", ticket: ticket("new"))),
          \(row("b", ticket: ticket("open", issues: "[\(issue)]"), claim: claimed("bob"))),
          \(row("c", ticket: ticket("solved"), claim: claimed("bob"))),
          \(row("d", ticket: ticket("waiting"), claim: claimed("ada"))),
          \(row("e"))]}
        """)
        func held(_ view: TicketView) -> [String] { list.rows.filter { view.holds($0, me: "bob") }.map(\.id) }
        #expect(held(.all) == ["a", "b", "c", "d", "e"])
        // Mine are those the user took that are not solved.
        #expect(held(.mine) == ["b"])
        #expect(held(.new) == ["a"] && held(.open) == ["b"] && held(.waiting) == ["d"] && held(.solved) == ["c"])
        let linked = try #require(list.rows[1].ticket?.issues.first)
        #expect(linked.key == "BUG-212" && linked.waiting == 2 && !linked.done)
        #expect(MailWords.ticketPriority("urgent") == "Urgent" && MailWords.ticketView(.mine) == "Mine")

        // An internal note goes to the support mailbox alone, under the mail it is about.
        let names = try names()
        let navigation = try decode(MailNavigation.self, """
        {"container": "mail", "atStart": false, "drafts": 0, "quarantined": 2, "folders": [{"id": "f1", "name": "Receipts", "pending": false}],
         "labels": [{"id": "l1", "name": "Team", "pending": false}],
         "mailboxes": [
           {"id": "m1", "audience": "bob-box", "kind": "personal", "user": "bob", "address": null, "name": null, "own": true, "unread": 0, "delegates": ["ada"], "ticketKey": null},
           {"id": "m2", "audience": "support-box", "kind": "role", "user": null, "address": "support", "name": null, "own": false, "unread": 1, "delegates": [], "ticketKey": "SUPPORT"}]}
        """)
        let about = try decode(MailItem.self, item("i9", read: true))
        let note = MailWriting.note(on: about, in: navigation.mailboxes[1])
        #expect(note.note && note.to == ["support-box"] && note.from == "m2" && note.replyTo == "i9" && note.subject == "Re: Hello")
        // The Quarantine is a place while something is held.
        #expect(MailModel.holds(.quarantine, in: navigation))
        #expect(navigation.own?.delegates == ["ada"])
        #expect(MailWords.held("spam") == "Likely spam" && MailWords.check("pass").words == "passed" && MailWords.check("none").words == "none")
        #expect(MailWords.heldBecause("forged", domain: "billing.example").contains("billing.example"))

        // A rule says what it asks and what it does; it is complete when it does both.
        var rule = MailRule()
        #expect(!rule.complete)
        rule.from = ["ada"]
        rule.subject = "standup"
        rule.mailbox = "m2"
        #expect(!rule.complete)
        rule.folder = "f1"
        rule.label = "l1"
        rule.read = true
        #expect(rule.complete)
        #expect(String(MailWords.when(rule, names: names, navigation: navigation).characters) == "From Ada Lovelace, Subject contains “standup”, To support@")
        #expect(String(MailWords.then(rule, navigation: navigation).characters) == "File in Receipts, Label Team, mark as read")
        #expect(rule.parameters["folder"] as? String == "f1" && rule.parameters["star"] as? Bool == false)
        let kept = try decode(MailRule.self, "{\"id\": \"r1\", \"from\": [], \"subject\": null, \"mailbox\": null, \"folder\": \"archive\", \"label\": null, \"star\": true, \"read\": false}")
        #expect(String(MailWords.then(kept, navigation: navigation).characters) == "File in Archive, star")

        // What is set up names people of the org, never an address outside it.
        let senders = MailSetupRules.senders(names: names, me: "bob")
        #expect(senders.map(\.kind) == [.person, .mailbox, .mailbox])
        #expect(MailSetupRules.forwardees(names: names, me: "bob").map(\.kind) == [.person, .group])
        #expect(MailSetupRules.delegates(names: names, me: "bob").map(\.id) == ["ada"])
        #expect(MailWriting.suggestions(for: "x@y.example", among: senders, chosen: [], outside: false).isEmpty)
        #expect(MailWriting.whole("x@y.example", among: senders, chosen: [], outside: false) == nil)

        // An out-of-office reply has a subject, and ends after it starts.
        var away = AwayWritten.new(now: try #require(Core.date("2026-06-18T15:00:30Z")))
        #expect(away.valid && away.ends.timeIntervalSince(away.starts) == 7 * 86400)
        away.ends = away.starts
        #expect(!away.valid)
        let settings = try decode(MailSettings.self, """
        {"signatures": [], "templates": [], "rules": [{"id": "r1", "from": ["ada"], "subject": null, "mailbox": null, "folder": null, "label": "l1", "star": false, "read": false}],
         "away": {"starts": "2026-06-18T15:00:00Z", "ends": "2026-06-25T15:00:00Z", "subject": "Away", "body": null},
         "forwarding": ["ada"], "images": ["news.example"], "pending": true}
        """)
        #expect(settings.rules.first?.complete == true && settings.away?.subject == "Away" && settings.forwarding == ["ada"] && settings.pending)
    }

    @Test func mailIsDiscussedWithThePeopleOnIt() throws {
        let names = try names()
        // From Ada's mailbox, to Bob, the user, a group and a role mailbox, copied to someone outside.
        let mail = try decode(MailItem.self, item("m1", read: true).replacingOccurrences(of: #""to": ["bob"], "cc": []"#, with: #""to": ["bob", "me", "g", "support-box"], "cc": ["dana"]"#))
        #expect(MailWriting.discussWith(mail, people: names.people, mailboxes: names.mailboxes, me: "me") == ["ada", "bob"])
        // The user is left out, and so is anyone who has left the org.
        #expect(MailWriting.discussWith(mail, people: names.people, mailboxes: names.mailboxes, me: "ada") == ["bob"])
        let gone = names.people.mapValues { $0.id == "bob" ? Person(id: "bob", name: "Bob", active: false) : $0 }
        #expect(MailWriting.discussWith(mail, people: gone, mailboxes: names.mailboxes, me: "ada").isEmpty)
    }
}
