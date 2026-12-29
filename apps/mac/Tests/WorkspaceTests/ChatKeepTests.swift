import Foundation
import Testing
@testable import Workspace

private func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
    try Core.decoder.decode(type, from: Data(json.utf8))
}

private func message(_ id: String, reminder: String? = nil, saved: Bool = false, text: String = "Release 0.9 goes out tomorrow") -> String {
    """
    {"id": "\(id)", "parent": "c1", "author": "ada", "createdAt": "2026-12-15T09:10:00Z", "edited": false, "pending": false,
     "pinned": true, "reminder": \(reminder.map { "\"\($0)\"" } ?? "null"), "saved": \(saved), "alsoInChannel": false,
     "body": {"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "\(text)"}]},
                                         {"type": "bulletList", "content": [{"type": "listItem", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "notes"}]}]}]}]},
     "reactions": [], "replies": 0, "repliers": [], "lastReplyAt": null, "notice": null, "noticeSubject": null,
     "noticeText": null, "refused": null, "attachments": [], "version": 3}
    """
}

@Suite struct ChatKeepTests {
    private var calendar: Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "America/Toronto") ?? .current
        return calendar
    }

    private func date(_ text: String) throws -> Date {
        try Date(text, strategy: .iso8601)
    }

    @Test func whatIsKeptIsReadAsTheCoreWritesIt() throws {
        let saved = try decode(SavedMessages.self, """
        {"reminders": [{"message": \(message("m1", reminder: "2026-12-16T14:00:00Z", saved: true)), "conversation": "c1", "thread": null}],
         "saved": [{"message": \(message("m1", reminder: "2026-12-16T14:00:00Z", saved: true)), "conversation": "c1", "thread": null},
                   {"message": \(message("m2", saved: true)), "conversation": "c2", "thread": "m0"}]}
        """)
        #expect(saved.reminders.map(\.id) == ["m1"])
        #expect(saved.reminders.first?.message.reminder == (try date("2026-12-16T14:00:00Z")))
        #expect(saved.saved.map(\.conversation) == ["c1", "c2"])
        #expect(saved.saved.last?.thread == "m0")
        #expect(saved.saved.last?.message.saved == true)
        #expect(saved.saved.last?.message.pinned == true)
        // "1 reminder": the string catalogue says one in the singular (CatalogueTests).
        #expect(ChatRules.savedSummary(saved).hasSuffix(", 2 saved"))
        #expect(Block.plain(of: saved.saved.first?.message.body) == "Release 0.9 goes out tomorrow notes")
    }

    @Test func aDraftAndWhenItIsSentAreRead() throws {
        let conversation = try decode(Conversation.self, """
        {"messages": [], "atStart": true, "olderHeld": false,
         "draft": {"body": {"type": "doc", "content": []}, "attachments": [], "sendAt": "2026-12-16T14:00:00Z", "sendId": "m9", "pending": true}}
        """)
        #expect(conversation.draft?.sendAt == (try date("2026-12-16T14:00:00Z")))
        #expect(conversation.draft?.pending == true)
        let none = try decode(Conversation.self, #"{"messages": [], "atStart": true, "olderHeld": false, "draft": null}"#)
        #expect(none.draft == nil)
    }

    @Test func remindersAreOfferedFromNowToNextWeek() throws {
        // A Tuesday afternoon.
        let now = try date("2026-12-15T15:30:00-05:00")
        let offered = ChatRules.reminderTimes(now: now, calendar: calendar)
        #expect(offered.map(\.title).count == 4)
        #expect(offered[0].title == "In 20 Minutes" && offered[1].title == "In 1 Hour" && offered[3].title == "Next Week")
        // The time is said as this Mac says times.
        #expect(offered[2].title.hasPrefix("Tomorrow at "))
        #expect(offered[0].time == now.addingTimeInterval(20 * 60))
        #expect(offered[1].time == now.addingTimeInterval(60 * 60))
        #expect(offered[2].time == (try date("2026-12-16T09:00:00-05:00")))
        #expect(offered[3].time == (try date("2026-12-21T09:00:00-05:00")))
        #expect(ChatRules.reminder(offered[2].time, now: now, calendar: calendar).hasPrefix("Reminder tomorrow at "))
        #expect(ChatRules.sends(offered[2].time, now: now, calendar: calendar).hasPrefix("Sends tomorrow at "))
    }

    @Test func nothingIsSentOrRemindedOfMoreThanAYearAhead() throws {
        let now = try date("2026-12-15T15:30:00Z")
        let furthest = ChatRules.furthest(from: now)
        #expect(furthest.timeIntervalSince(now) == 365 * 24 * 60 * 60)
        // Every time offered is within it.
        #expect(ChatRules.laterTimes(now: now, calendar: calendar).allSatisfy { $0 > now && $0 < furthest })
        #expect(ChatRules.reminderTimes(now: now, calendar: calendar).allSatisfy { $0.time > now && $0.time < furthest })
    }

    @Test func whoIsTypingIsSaid() {
        #expect(ChatRules.typing([]) == nil)
        #expect(ChatRules.typing(["Jonas Lindqvist"]) == "Jonas Lindqvist is typing…")
        #expect(ChatRules.typing(["Jonas", "Priya"]) == "Jonas and Priya are typing…")
        #expect(ChatRules.typing(["Jonas", "Priya", "Théo"]) == "Several people are typing…")
    }

    @Test func aChannelsNameIsKeptWithoutItsHash() {
        #expect(ChatRules.channelName("  #release-notes ") == "release-notes")
        #expect(ChatRules.channelName("##plans") == "plans")
        #expect(ChatRules.channelName(" # ") == "")
        #expect(ChatRules.link(to: "0190aaaa") == "coldline:0190aaaa")
    }

    @Test func aSpaceNamesEachChannelOnce() {
        let channels = [
            DirectoryPlace(id: "plans", parent: "eng", typeName: ChatRules.channelType, name: "Plans"),
            DirectoryPlace(id: "old", parent: "eng", typeName: ChatRules.channelType, name: "old-plans "),
            DirectoryPlace(id: "folder", parent: "eng", typeName: "coldline.folder", name: "notes"),
            DirectoryPlace(id: "design", parent: "design", typeName: ChatRules.channelType, name: "product"),
        ]
        #expect(ChatRules.nameTaken(" #PLANS", in: "eng", among: channels))
        #expect(ChatRules.nameTaken("Old-Plans", in: "eng", among: channels))
        #expect(!ChatRules.nameTaken("notes", in: "eng", among: channels))
        #expect(!ChatRules.nameTaken("product", in: "eng", among: channels))
        #expect(!ChatRules.nameTaken("plans", in: "eng", among: channels, except: "plans"))
        #expect(!ChatRules.nameTaken("#", in: "eng", among: channels))
        #expect(ChannelWords.takenText(" #plans", in: "Engineering") == "Engineering already has a channel called #plans.")
    }

    @Test func aChannelsPeopleAreWhoJoinedOrWhoWasAdded() {
        let names = ["me": "Jonas", "maya": "Maya", "priya": "Priya", "theo": "Théo", "lead": "Leadership"]
        let grants = [
            Grant(principal: "maya", role: "coldline.manager", field: nil),
            Grant(principal: "me", role: "coldline.contributor", field: nil),
            Grant(principal: "priya", role: "coldline.contributor", field: nil),
            Grant(principal: "lead", role: "coldline.viewer", field: nil),
            Grant(principal: "owner", role: "coldline.owner", field: "owner"),
            Grant(principal: "theo", role: "coldline.chat.poster", field: nil),
        ]
        func members(_ kind: String, joined: [String], grants: [Grant]?) -> [ChatRules.Member] {
            ChatRules.members(kind: kind, joined: joined, grants: grants, me: "me", isGroup: { $0 == "lead" }, name: { names[$0] ?? $0 })
        }
        // A private channel lists those added, the user first, groups last; a field's grant
        // is not someone added.
        #expect(members("private", joined: ["theo"], grants: grants) == [
            .init(id: "me", note: .you), .init(id: "maya", note: .manager), .init(id: "priya", note: nil), .init(id: "lead", note: .group),
        ])
        // Offline, before the server has said, those who joined.
        #expect(members("private", joined: ["theo", "me"], grants: nil).map(\.id) == ["me", "theo"])
        // Any other channel lists who joined, once each.
        #expect(members("open", joined: ["priya", "maya", "priya"], grants: grants) == [.init(id: "maya", note: .manager), .init(id: "priya", note: nil)])
        #expect(ChatRules.posters(grants) == ["theo"])
        #expect(ChatRules.posters(nil).isEmpty)
    }

    @Test func emojiAreFoundByNameAndTheLastUsedComeFirst() {
        #expect(EmojiCatalogue.all.count > 900)
        // Faces first, as a keyboard has them.
        #expect(EmojiCatalogue.all.first?.character == "😀")
        #expect(EmojiCatalogue.all.contains { $0.character == "🎉" })
        // Flags' letters and skin tones are not emoji on their own.
        #expect(!EmojiCatalogue.all.contains { $0.character == "🇦" || $0.character == "🏻" })
        #expect(EmojiCatalogue.matching("party popper").map(\.character) == ["🎉"])
        #expect(EmojiCatalogue.matching("").count == EmojiCatalogue.all.count)
        #expect(EmojiCatalogue.used("🎉", recent: ["👍", "🎉", "❤️"]) == ["🎉", "👍", "❤️"])
        #expect(EmojiCatalogue.used("😀", recent: (0..<20).map(String.init)).count == 18)
    }
}
