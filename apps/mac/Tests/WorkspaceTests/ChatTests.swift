import AppKit
import SwiftUI
import Testing
@testable import Workspace

private func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
    try Core.decoder.decode(type, from: Data(json.utf8))
}

private func entry(_ id: String, _ name: String?, kind: String = "open", space: String? = "Beacon", joined: Bool = true, unread: Int = 0, at: String? = nil, people: [String] = []) -> String {
    """
    {"id": "\(id)", "kind": "\(kind)", "name": \(name.map { "\"\($0)\"" } ?? "null"), "topic": null, "space": null,
     "spaceName": \(space.map { "\"\($0)\"" } ?? "null"), "participants": \(people), "joined": \(joined), "starred": false,
     "archived": false, "unread": \(unread), "mentions": 0, "readThrough": null,
     "lastMessageAt": \(at.map { "\"\($0)\"" } ?? "null"), "pending": false}
    """
}

private func message(_ id: String, _ author: String, _ at: String, _ text: String = "Hello", notice: String? = nil) -> String {
    """
    {"id": "\(id)", "author": "\(author)", "createdAt": "\(at)", "edited": false, "pending": false, "pinned": false, "parent": "c1", "saved": false, "alsoInChannel": false,
     "body": {"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "\(text)"}]}]},
     "reactions": [{"emoji": "🎉", "mine": true, "people": ["a", "b"]}], "replies": 2, "repliers": ["b"],
     "lastReplyAt": "2026-06-18T16:00:00.25Z", "notice": \(notice.map { "\"\($0)\"" } ?? "null"), "noticeSubject": null,
     "noticeText": null, "refused": null, "attachments": [], "version": 1}
    """
}

@Suite struct ChatTests {
    @Test func aMessagesPicturesFilesAndLinksAreFound() throws {
        let message = try decode(Message.self, """
        {"id": "m1", "author": "ada", "createdAt": "2026-06-18T15:58:29Z", "edited": false, "pending": false, "pinned": false, "parent": "c1", "saved": false, "alsoInChannel": false,
         "body": {"type": "doc", "content": [{"type": "paragraph", "content": [
            {"type": "text", "text": "See "},
            {"type": "text", "text": "the page", "marks": [{"type": "link", "attrs": {"href": "https://example.com/a"}}]},
            {"type": "text", "text": " and "},
            {"type": "text", "text": "the plan", "marks": [{"type": "bold"}, {"type": "link", "attrs": {"href": "coldline:0190aaaa"}}]},
            {"type": "text", "text": " again ", "marks": [{"type": "link", "attrs": {"href": "https://example.com/a"}}]},
            {"type": "text", "text": "mail", "marks": [{"type": "link", "attrs": {"href": "mailto:ada@example.com"}}]}]}]},
         "reactions": [], "replies": 0, "repliers": [], "lastReplyAt": null, "notice": null, "noticeSubject": null, "noticeText": null,
         "refused": null, "attachments": [
            {"id": "f1", "name": "board.png", "mediaType": "image/png", "size": 4096, "thumbnail": true, "width": 1200, "height": 800, "restricted": false, "upload": null},
            {"id": "f2", "name": "plan.pdf", "mediaType": "application/pdf", "size": 2048, "thumbnail": false, "width": null, "height": null, "restricted": false, "upload": null},
            {"id": "f3", "name": null, "mediaType": "image/png", "size": null, "thumbnail": false, "width": null, "height": null, "restricted": true, "upload": null}]}
        """)
        // Pages and things in the org, once each, in order; nothing else is previewed.
        #expect(ChatModel.links(in: message.body) == ["https://example.com/a", "coldline:0190aaaa"])
        #expect(ChatModel.links(in: nil).isEmpty)
        // A picture the user may see is shown as one; the rest are files.
        #expect(message.attachments.map(\.isPicture) == [true, false, false])
        #expect(message.attachments[0].ratio == 1.5 && message.attachments[1].ratio == nil)

        let page = try decode(LinkPreview.self, """
        {"kind": "external", "url": "https://example.com/a", "siteName": "Example", "title": "A page", "description": null,
         "image": {"key": "abc", "width": 600, "height": 400}}
        """)
        #expect(page.title == "A page" && page.image?.key == "abc" && page.object == nil)
        let thing = try decode(LinkPreview.self, """
        {"kind": "object", "object": {"id": "0190aaaa", "typeName": "coldline.docs.document", "parent": null, "version": 3, "state": "live",
          "body": {"title": "The plan"}, "createdAt": "2026-06-18T15:58:29Z", "modifiedAt": "2026-06-18T15:58:29Z", "inherits": true,
          "inheritsCapped": false, "pending": false}, "place": {"id": "s1", "name": "Beacon", "kind": "space"}}
        """)
        #expect(thing.object?.name == "The plan" && thing.place?.name == "Beacon")
        #expect(try decode(LinkPreview.self, "{\"kind\": \"nothing\"}").title == nil)
    }

    @Test func aConversationIsReadAsTheCoreWritesIt() throws {
        let conversation = try decode(Conversation.self, """
        {"atStart": true, "olderHeld": false, "draft": null, "messages": [
          \(message("m1", "ada", "2026-06-18T15:58:29Z")),
          {"id": "m2", "author": "ada", "createdAt": "2026-06-18T15:59:00.5Z", "edited": true, "pending": true, "pinned": false, "parent": "c1", "saved": false, "alsoInChannel": false,
           "body": null, "reactions": [], "replies": 0, "repliers": [], "lastReplyAt": null, "notice": "joined",
           "noticeSubject": "sam", "noticeText": null, "refused": {"code": "denied", "message": "no"},
           "attachments": [{"id": "f1", "name": "board.png", "mediaType": "image/png", "size": 4096, "thumbnail": true, "width": 1200,
                            "height": 800, "restricted": false, "upload": null}]}
        ]}
        """)
        #expect(conversation.atStart && !conversation.olderHeld)
        let first = conversation.messages[0]
        #expect(first.reactions == [Reaction(emoji: "🎉", mine: true, people: ["a", "b"])])
        #expect(first.replies == 2 && first.refused == nil)
        let second = conversation.messages[1]
        #expect(second.body == nil && second.notice == "joined" && second.refused != nil && second.pending)
    }

    @Test func aBodyBecomesBlocks() throws {
        let body = try decode(RichNode.self, """
        {"type": "doc", "content": [
          {"type": "paragraph", "content": [
            {"type": "text", "text": "See "},
            {"type": "text", "text": "this", "marks": [{"type": "bold"}, {"type": "link", "attrs": {"href": "https://example.com/a"}}]},
            {"type": "hardBreak"},
            {"type": "mention", "attrs": {"kind": "user", "id": "u1", "label": "Sam"}}]},
          {"type": "paragraph"},
          {"type": "codeBlock", "content": [{"type": "text", "text": "let x = 1"}]},
          {"type": "bulletList", "content": [
            {"type": "listItem", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "one"}]}]},
            {"type": "listItem", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "two"}]}]}]},
          {"type": "blockquote", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "said"}]}]}
        ]}
        """)
        let blocks = Block.blocks(of: body)
        #expect(blocks.count == 4, "an empty paragraph is left out")
        guard case .paragraph(let text) = blocks[0] else {
            Issue.record("the first block is a paragraph")
            return
        }
        #expect(String(text.characters) == "See this\n@Sam")
        #expect(text.runs.contains { $0.link == URL(string: "https://example.com/a") && $0.inlinePresentationIntent == .stronglyEmphasized })
        #expect(blocks[1] == .code("let x = 1"))
        guard case .list(let items, let ordered) = blocks[2], case .quote(let quoted) = blocks[3] else {
            Issue.record("a list, then a quote")
            return
        }
        #expect(items.count == 2 && !ordered && quoted.count == 1)
        #expect(Block.blocks(of: nil).isEmpty)
    }

    @Test func aThreadsRepliesStandApartFromItsRoot() throws {
        let messages = try decode([Message].self, """
        [\(message("root", "ada", "2026-06-18T15:00:00Z")),
         \(message("r1", "ada", "2026-06-18T15:01:00Z")),
         \(message("r2", "ada", "2026-06-18T15:02:00Z"))]
        """)
        // The rule with the count stands between the root and its replies: the first reply
        // begins a run, though its author wrote the root a minute before.
        let shown = Shown.make(messages, me: "ada", unreadAfter: nil, apart: "root")
        #expect(shown.map(\.startsRun) == [true, true, false])
        #expect(shown.map(\.endsRun) == [true, false, true])
    }

    @Test func messagesAreGroupedByPersonAndDay() throws {
        let messages = try decode([Message].self, """
        [\(message("m1", "ada", "2026-06-18T15:00:00Z")),
         \(message("m2", "ada", "2026-06-18T15:03:00Z")),
         \(message("m3", "ada", "2026-06-18T15:20:00Z")),
         \(message("m4", "sam", "2026-06-18T15:21:00Z")),
         \(message("m5", "sam", "2026-06-18T15:22:00Z", notice: "joined")),
         \(message("m6", "sam", "2026-06-20T15:00:00Z"))]
        """)
        let shown = Shown.make(messages, me: "ada", unreadAfter: "m3")
        // A run is one person's messages within five minutes of each other; a notice is in none.
        #expect(shown.map(\.startsRun) == [true, false, true, true, true, true])
        #expect(shown.map(\.endsRun) == [false, true, true, true, true, true])
        #expect(shown.map { $0.day != nil } == [true, false, false, false, false, true])
        #expect(shown.map(\.mine) == [true, true, true, false, false, false])
        // The first message after the read mark that is not the person's own.
        #expect(shown.map(\.firstUnread) == [false, false, false, true, false, false])
        #expect(Shown.make(messages, me: "ada", unreadAfter: nil).allSatisfy { !$0.firstUnread })
        #expect(Shown.make(messages, me: "ada", unreadAfter: "m6").allSatisfy { !$0.firstUnread })
    }

    @Test func theSidebarListsWhatIsJoinedAndMovesThroughIt() throws {
        let list = try decode(ConversationList.self, """
        {"starred": [\(entry("c2", "design"))],
         "spaces": [{"id": "s1", "name": "Beacon", "channels": [\(entry("c1", "engineering", unread: 3)), \(entry("c2", "design")), \(entry("c3", "secret", joined: false))]},
                    {"id": "s2", "name": "Cobalt", "channels": [\(entry("c4", "releases", space: "Cobalt"))]}],
         "direct": [\(entry("d1", nil, kind: "direct", space: nil, at: "2026-06-01T10:00:00Z", people: ["me", "u1"])),
                    \(entry("d2", nil, kind: "direct", space: nil, at: "2026-06-02T10:00:00Z", people: ["me", "u2"]))],
         "others": [], "moved": {}}
        """)
        UserDefaults.standard.removeObject(forKey: "collapsedSections")
        let model = ChatModel()
        model.apply(list)
        #expect(model.sections.map(\.id) == ["starred", "s1", "s2", "direct"])
        #expect(model.sections[1].rows.map(\.id) == ["c1", "c2"], "a channel not joined is not listed")
        #expect(model.sections[3].rows.map(\.id) == ["d2", "d1"], "direct conversations, the latest first")

        // Down and up, as listed; a conversation listed twice is passed once.
        model.selection = "c2"
        model.move(by: 1)
        #expect(model.selection == "c1")
        model.move(by: 1)
        #expect(model.selection == "c4")
        model.move(by: -1)
        model.move(by: -1)
        model.move(by: -1)
        #expect(model.selection == "c2", "it stops at the first")

        // A closed section is passed over; searching opens every section and lists what is named.
        model.toggle("s1")
        model.selection = "c2"
        model.move(by: 1)
        #expect(model.selection == "c4")
        model.filter = "secret"
        #expect(model.sections.flatMap(\.rows).map(\.id) == ["c3"])
        #expect(model.isOpen("s1"))
        model.toggle("s1")
        // A direct conversation is called by its people; one whose name is not known is Someone.
        model.people = ["u1": Person(id: "u1", name: "Uma Joshi", active: true)]
        #expect(model.title(of: try #require(model.entries["d1"])) == "Someone, Uma Joshi")
        #expect(model.title(of: try #require(model.entries["c1"])) == "engineering")
    }

    @Test func aConversationStartedHereThatThePeopleHadIsTheirs() throws {
        let model = ChatModel()
        model.apply(try decode(ConversationList.self, """
        {"starred": [], "spaces": [], "others": [], "moved": {},
         "direct": [\(entry("mine", nil, kind: "direct", space: nil, people: ["me", "u1"]))]}
        """))
        model.selection = "mine"
        model.wanted = "other"
        model.writing = ["mine": "Are you there?"]
        model.linked = ["theirs": ChatRules.Linked(id: "i1", kind: .issue, title: "BUG-1", place: "Bugs")]

        // The server answers with the one they had: what was chosen, waited for and written
        // goes there, unless it has something of its own.
        model.apply(try decode(ConversationList.self, """
        {"starred": [], "spaces": [], "others": [], "moved": {"mine": "theirs", "other": "theirs"},
         "direct": [\(entry("theirs", nil, kind: "direct", space: nil, people: ["me", "u1"]))]}
        """))
        #expect(model.selection == "theirs")
        #expect(model.wanted == nil, "chosen, once the list has it")
        #expect(model.writing == ["theirs": "Are you there?"])
        #expect(model.linked["theirs"]?.id == "i1")
    }

    @Test func anAtBeingTypedOffersWhomItCouldMean() throws {
        let people = try decode([Person].self, """
        [{"id": "pri", "name": "Priya Raman", "active": true}, {"id": "pa", "name": "Priscilla Adeyemi", "active": true},
         {"id": "me", "name": "Prince Me", "active": true}, {"id": "old", "name": "Priam Gone", "active": false},
         {"id": "jo", "name": "Jonas Lindqvist", "active": true}, {"id": "ra", "name": "Rami Said", "active": true}]
        """)
        let groups = [DirectoryGroup(id: "prod", name: "Product")]
        func offered(_ text: String, channel: Bool = true) -> [String] {
            ChatRules.mentions(for: text, people: people, groups: groups, me: "me", channel: channel).map(\.id)
        }
        // Names that begin with what is typed, then those with a word that does; never
        // oneself, nor someone who left.
        #expect(offered("Here they are, @pri") == ["pa", "pri"])
        #expect(offered("@ra") == ["ra", "pri"])
        #expect(offered("@pr") == ["pa", "pri", "prod"])
        // In a channel, everyone in it or here now; not in a direct conversation.
        #expect(offered("@ch") == ["channel"] && offered("@ch", channel: false).isEmpty)
        #expect(offered("ask @").count == 6)
        // An "@" inside a word, as in an address, is not one; nor one a line back, nor a name
        // typed whole.
        #expect(offered("mail ada@pri").isEmpty && offered("@pri\nand then").isEmpty && offered("no at here").isEmpty)
        #expect(offered("@Priya Raman").isEmpty && offered("@priya r") == ["pri"])
        // Choosing one puts the name where the "@" and what followed it were.
        let chosen = try #require(ChatRules.mentions(for: "Here they are, @pri", people: people, groups: groups, me: "me", channel: true).last)
        #expect(chosen.completion == "Here they are, @Priya Raman " && chosen.kind == .person)
        #expect(ChatRules.mentionBegun(in: "x @jo")?.fragment == "jo" && ChatRules.mentionBegun(in: "x@jo") == nil)
    }

    @Test func aNameWrittenWholeShowsAsAMentionWhileItIsWritten() {
        let names = ["Ada", "Ada Varga", "Jonas", "channel", "here"]
        func shown(_ text: String) -> [String] {
            ChatRules.mentionRanges(in: text, names: names).map { String(text[$0]) }
        }
        // The longest name that follows the "@" whole, in any case.
        #expect(shown("Mentioning @Ada Varga and @ada, @jonas.") == ["@Ada Varga", "@ada", "@jonas"])
        #expect(shown("@channel please") == ["@channel"])
        // Not part of a word, nor of an address, nor a name begun or run on.
        #expect(shown("ada@Ada.example https://x.example/@Ada @Adam @Jon").isEmpty)
        #expect(shown("@Ada") == ["@Ada"] && shown("no one").isEmpty && shown("@").isEmpty)
    }

    @Test func aMentionOfAPersonIsALinkToThemWhereItIsAskedFor() throws {
        let body = try decode(RichNode.self, """
        {"type": "doc", "content": [
          {"type": "blockquote", "content": [{"type": "paragraph", "content": [
            {"type": "text", "text": "Ask "},
            {"type": "mention", "attrs": {"kind": "user", "id": "0b6f3a52-1c7e-4d0a-9a51-2f6c8d3e4b10", "label": "Sam"}},
            {"type": "text", "text": " or "},
            {"type": "mention", "attrs": {"kind": "group", "id": "7d1e9c44-5a2b-4f3c-8e6d-1a2b3c4d5e6f", "label": "Design"}}]}]}
        ]}
        """)
        func links(people: Bool) -> [URL] {
            guard case .quote(let inner) = Block.blocks(of: body, people: people).first, case .paragraph(let text) = inner.first else { return [] }
            return text.runs.compactMap(\.link)
        }
        // In a message, a person's mention leads to their card; a group's leads nowhere.
        let found = links(people: true)
        #expect(found.count == 1)
        #expect(found.first.flatMap(PersonLink.person) == "0b6f3a52-1c7e-4d0a-9a51-2f6c8d3e4b10")
        // Anywhere else it is words alone, as before.
        #expect(links(people: false).isEmpty)
        // No other link is taken for one.
        #expect(PersonLink.person(of: try #require(URL(string: "https://example.com/person:x"))) == nil)
        #expect(PersonLink.person(of: try #require(URL(string: "coldline:0b6f3a52-1c7e-4d0a-9a51-2f6c8d3e4b10"))) == nil)
        #expect(PersonLink.person(of: try #require(URL(string: "person:"))) == nil)
    }

    @Test func aPersonsCardSaysWhoTheyAreAndWhetherTheyAreHere() throws {
        let people = Dictionary(uniqueKeysWithValues: try decode([Person].self, """
        [{"id": "me", "name": "Ada Varga", "active": true}, {"id": "jo", "name": "Jonas Lindqvist", "active": true},
         {"id": "pri", "name": "Priya Raman", "active": true}, {"id": "old", "name": "Priam Gone", "active": false}]
        """).map { ($0.id, $0) })
        // As the core says who is online in #home: Jonas at a device, Priya idle on hers.
        let presence = try decode(Presence.self, """
        {"container": "home", "online": [{"user": "jo", "active": true}, {"user": "pri", "active": false}, {"user": "old", "active": true}], "typing": ["jo"], "cursors": []}
        """)
        let online = Dictionary(presence.online.map { ($0.user, $0.active) }, uniquingKeysWith: { $0 || $1 })
        func card(_ id: String, online: [String: Bool]? = online) -> ChatRules.PersonCard? {
            ChatRules.card(of: id, people: people, me: "me", online: online)
        }
        #expect(card("jo") == ChatRules.PersonCard(id: "jo", name: "Jonas Lindqvist", standing: .here))
        // Idle on every device, or offline: away.
        #expect(card("pri")?.standing == .away && card("jo", online: [:])?.standing == .away)
        // Before the server has said, or offline, nothing is said of it.
        #expect(card("jo", online: nil)?.standing == nil && card("jo", online: nil)?.reachable == true)
        // Oneself, and someone who left, whatever presence says: neither is written to from here.
        #expect(card("me")?.standing == .me && card("me")?.reachable == false)
        #expect(card("old")?.standing == .left && card("old")?.reachable == false)
        #expect(card("jo")?.reachable == true && card("pri")?.reachable == true)
        // Someone the directory does not name has no card.
        #expect(card("nobody") == nil)
    }

    /// What is written, as the field gives it back.
    private final class Written {
        var text = ""
        var sent = 0
    }

    @MainActor @Test func returnChoosesANameOfferedAndOtherwiseSends() throws {
        let people = try decode([Person].self, #"[{"id": "ada", "name": "Ada Varga", "active": true}]"#)
        let written = Written()
        let choices = MentionChoices()
        let field = WritingField(
            text: Binding(get: { written.text }, set: { written.text = $0 }),
            label: "Message", size: 15, names: ["Ada Varga"],
            mentions: { ChatRules.mentions(for: $0, people: people, groups: [], me: "me", channel: true) },
            choices: choices,
            submit: { written.sent += 1 }
        )
        let coordinator = field.makeCoordinator()
        let view = WritingField.TypingView(usingTextLayoutManager: false)
        view.delegate = coordinator
        coordinator.view = view
        choices.pick = { coordinator.pick($0) }
        func type(_ text: String) {
            view.insertText(text, replacementRange: view.selectedRange())
        }
        func press(_ command: Selector) -> Bool {
            coordinator.textView(view, doCommandBy: command)
        }

        type("Hi @ad")
        #expect(choices.offered.map(\.name) == ["Ada Varga"])
        // Return chooses the name, and sends nothing.
        #expect(press(#selector(NSResponder.insertNewline(_:))))
        #expect(written.text == "Hi @Ada Varga " && written.sent == 0 && choices.offered.isEmpty)
        // The name shows as the mention it will be; what follows it does not.
        let colour = { view.textStorage?.attribute(.foregroundColor, at: $0, effectiveRange: nil) as? NSColor }
        #expect(colour(4) == .controlAccentColor && colour(13) != .controlAccentColor)
        // Escape puts the names away until another "@" is typed.
        type("and @a")
        #expect(!choices.offered.isEmpty)
        #expect(press(#selector(NSResponder.cancelOperation(_:))))
        #expect(choices.offered.isEmpty)
        type("d")
        #expect(choices.offered.isEmpty)
        // With nothing offered, Return sends.
        #expect(press(#selector(NSResponder.insertNewline(_:))))
        #expect(written.sent == 1)
    }

    @Test func aConversationWithTheSamePeopleIsFoundAndOnesOwnMessageMayBeChanged() throws {
        let entries = try decode([Entry].self, """
        [\(entry("c1", "engineering")), \(entry("d1", nil, kind: "direct", space: nil, people: ["maya"])),
         \(entry("d2", nil, kind: "direct", space: nil, people: ["maya", "theo"]))]
        """)
        #expect(ChatRules.direct(with: ["theo", "maya"], among: entries)?.id == "d2")
        #expect(ChatRules.direct(with: ["maya"], among: entries)?.id == "d1")
        #expect(ChatRules.direct(with: ["theo"], among: entries) == nil && ChatRules.direct(with: [], among: entries) == nil)

        let mine = try decode(Message.self, message("m1", "me", "2026-06-18T15:00:00Z"))
        let theirs = try decode(Message.self, message("m2", "bob", "2026-06-18T15:00:00Z"))
        let notice = try decode(Message.self, message("m3", "me", "2026-06-18T15:00:00Z", notice: "joined"))
        #expect(ChatRules.canEdit(mine, me: "me") && !ChatRules.canEdit(theirs, me: "me") && !ChatRules.canEdit(notice, me: "me"))
        #expect(ChatRules.canDelete(mine, me: "me", verbs: []) && !ChatRules.canDelete(theirs, me: "me", verbs: ["view", "comment"]))
        // Someone who manages the conversation may delete anyone's.
        #expect(ChatRules.canDelete(theirs, me: "me", verbs: ["manage"]) && !ChatRules.canDelete(notice, me: "me", verbs: ["manage"]))
    }

    @Test func whatASearchFindsIsPutTogetherByWhereItIs() throws {
        let page = try decode(ChatRules.Page.self, """
        {"next": 50, "hits": [
          {"id": "m1", "typeName": "coldline.chat.message", "parent": "c1", "path": ["org", "s1", "c1"], "title": null,
           "snippet": [{"text": "The new ", "highlighted": false}, {"text": "index", "highlighted": true}], "state": "live",
           "lifecycleState": null, "createdBy": "maya", "modifiedAt": "2026-06-18T15:00:00Z", "modifiedBy": "maya"},
          {"id": "m2", "typeName": "coldline.chat.message", "parent": "d1", "path": ["org", "d1"], "title": null, "snippet": [],
           "state": "live", "lifecycleState": null, "createdBy": "maya", "modifiedAt": "2026-06-17T15:00:00Z", "modifiedBy": "maya"},
          {"id": "m3", "typeName": "coldline.chat.message", "parent": "c1", "path": ["org", "s1", "c1"], "title": null, "snippet": [],
           "state": "live", "lifecycleState": null, "createdBy": "jo", "modifiedAt": "2026-06-16T15:00:00Z", "modifiedBy": "jo"}]}
        """)
        #expect(page.next == 50 && page.hits[0].snippet.map(\.highlighted) == [false, true])
        // By the conversation each is in, of those the user has; a reply is under its
        // message's conversation, and one in nothing the user has comes last.
        let reply = ChatRules.Hit(id: "m4", parent: "m1", path: ["org", "s1", "c1", "m1"], snippet: [], createdBy: "jo", modifiedAt: .now)
        let lost = ChatRules.Hit(id: "m5", parent: "c9", path: ["org", "c9"], snippet: [], createdBy: "jo", modifiedAt: .now)
        let groups = ChatRules.groups(of: page.hits + [reply, lost]) { ["c1", "d1"].contains($0) }
        #expect(groups.map(\.conversation) == ["c1", "d1", nil] && groups.map { $0.hits.map(\.id) } == [["m1", "m3", "m4"], ["m2"], ["m5"]])
        #expect(ChatRules.conversation(of: reply) { $0 == "c1" } == "c1" && ChatRules.conversation(of: lost) { $0 == "c1" } == nil)
        let everywhere = ChatRules.query(" index ", within: nil)
        #expect(everywhere["text"] as? String == "index" && everywhere["within"] == nil)
        #expect(ChatRules.query("index", within: "c1")["within"] as? String == "c1")
    }

    @Test func whatIsDiscussedIsSentAsALinkAfterTheWords() {
        let mail = ChatRules.Linked(id: "m1", kind: .mail, title: "Invoicing, the next version", place: "Mail · from Maya")
        #expect(ChatRules.withLink("Can we take this one?", mail) == #"Can we take this one?\#n[Invoicing\, the next version](coldline:m1)"#)
        #expect(ChatRules.withLink("", mail) == #"[Invoicing\, the next version](coldline:m1)"#)
        // Whatever marks a title holds are read back as they are, and it stays on one line.
        let marked = ChatRules.Linked(id: "i1", kind: .issue, title: "BUG-7: *Sync* [stalls]\nafter `sleep` @Ada", place: "Issues · Bugs")
        #expect(ChatRules.withLink("", marked) == #"[BUG\-7\: \*Sync\* \[stalls\] after \`sleep\` \@Ada](coldline:i1)"#)
        #expect(ChatRules.escaped("Café & co. <3") == #"Café \& co\. \<3"#)
    }
}
