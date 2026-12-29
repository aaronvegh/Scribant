import AppKit
import Foundation
import SwiftUI
import Testing
import WebKit
@testable import Workspace

private func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
    try Core.decoder.decode(type, from: Data(json.utf8))
}

private func item(_ id: String, _ name: String, kind: String = "doc", owner: String = "ada", modified: String = "2026-06-18T09:00:00Z", size: Int? = nil, type: String? = nil, more: String = "") -> String {
    """
    {"id": "\(id)", "parent": "f1", "name": "\(name)", "kind": "\(kind)", "mediaType": \(type.map { "\"\($0)\"" } ?? "null"), "size": \(size.map(String.init) ?? "null"),
     "items": \(kind == "folder" ? "4" : "null"), "fileVersion": \(kind == "file" ? "2" : "null"), "thumbnail": false, "owner": "\(owner)",
     "created": "2026-06-01T09:00:00Z", "modified": "\(modified)", "modifiedBy": "\(owner)", "access": {"kind": "space", "name": "Harbor"},
     "checkOut": null, "starred": false, "pending": false\(more)}
    """
}

@Suite struct DocsTests {
    private func listing() throws -> DocsListing {
        try decode(DocsListing.self, """
        {"place": {"kind": "folder", "id": "f1"},
         "path": [{"id": "s1", "name": "Harbor", "kind": "space"}, {"id": "f1", "name": "Plans", "kind": "folder"}],
         "items": [\(item("a", "Zebra notes", owner: "bob", modified: "2026-06-17T09:00:00Z")),
                   \(item("b", "report 10.pdf", kind: "file", modified: "2026-05-01T09:00:00Z", size: 2_400_000, type: "application/pdf")),
                   \(item("c", "report 9.pdf", kind: "file", modified: "2026-06-18T10:00:00Z", size: 48_000, type: "application/pdf")),
                   \(item("d", "Archive", kind: "folder")),
                   \(item("e", "alpha", modified: "2026-06-18T08:00:00Z"))]}
        """)
    }

    @Test func aPlaceIsFilteredAndSortedWithFoldersFirst() throws {
        let listing = try listing()
        let now = try #require(Core.date("2026-06-18T12:00:00Z"))
        func shown(_ filter: DocsRules.Filter, _ search: String = "") -> [String] {
            DocsRules.filtered(listing.items, by: filter, search: search, me: "bob", now: now).map(\.id)
        }
        #expect(shown(.all) == ["a", "b", "c", "d", "e"])
        #expect(shown(.mine) == ["a"])
        // This week: what changed in the last seven days.
        #expect(shown(.week) == ["a", "c", "d", "e"])
        #expect(shown(.all, " REPORT ") == ["b", "c"])
        func sorted(_ order: DocsRules.Order, _ ascending: Bool = true) -> [String] {
            DocsRules.sorted(listing.items, by: order, ascending: ascending).map(\.id)
        }
        // By name as Finder does: 9 before 10, without regard to case; the folder first.
        #expect(sorted(.name) == ["d", "e", "c", "b", "a"])
        #expect(sorted(.name, false) == ["d", "a", "b", "c", "e"])
        #expect(sorted(.modified, false) == ["d", "c", "e", "a", "b"])
        #expect(sorted(.size, false) == ["d", "b", "c", "a", "e"])
        #expect(sorted(.kind) == ["d", "e", "a", "c", "b"])
        #expect(DocsWords.title(of: .folder("f1"), listing: listing) == "Plans" && DocsWords.title(of: .shared, listing: listing) == "Shared with me")
    }

    @Test func anItemIsWordedByWhatItIs() throws {
        let listing = try listing()
        #expect(listing.items.map(DocsWords.kind(of:)) == ["Document", "PDF", "PDF", "Folder", "Document"])
        #expect(DocsWords.kind(mediaType: "image/jpeg", name: "a.jpg") == "Image")
        #expect(DocsWords.kind(mediaType: "application/vnd.openxmlformats-officedocument.wordprocessingml.document", name: "a.docx") == "Word")
        #expect(DocsWords.kind(mediaType: "application/octet-stream", name: "plan.afpub") == "Affinity")
        #expect(DocsWords.kind(mediaType: nil, name: "data.csv") == "CSV" && DocsWords.kind(mediaType: nil, name: "README") == "File")
        #expect(DocsWords.note(of: listing.items[3], names: { $0 }, me: "bob") == "4 items")
        let out = try decode(DocsItem.self, item("x", "plan.key", kind: "file", more: "").replacingOccurrences(of: "\"checkOut\": null", with: "\"checkOut\": {\"by\": \"ada\", \"at\": \"2026-06-18T09:12:00Z\"}"))
        #expect(DocsWords.note(of: out, names: { _ in "Ada" }, me: "bob") == "Checked out by Ada")
        #expect(DocsWords.note(of: out, names: { _ in "Ada" }, me: "ada") == "Checked out by you")
        #expect(DocsWords.access(listing.items[0].access) == "Harbor" && DocsWords.size(2_400_000).contains("MB") && DocsWords.size(nil) == "—")
        // Text and Markdown files are edited in Docs itself.
        #expect(DocsRules.textFormat(name: "notes.md", mediaType: nil) == "markdown")
        #expect(DocsRules.textFormat(name: "notes", mediaType: "text/plain; charset=utf-8") == "plain")
        #expect(DocsRules.textFormat(name: "plan.pdf", mediaType: "application/pdf") == nil)
    }

    @Test func aNewItemTakesANameThatIsFree() {
        #expect(DocsRules.freeName("Untitled", among: []) == "Untitled")
        #expect(DocsRules.freeName("Untitled", among: ["untitled", "Untitled 2"]) == "Untitled 3")
        #expect(DocsRules.freeName("Untitled folder", among: ["Untitled"]) == "Untitled folder")
    }

    @Test func uploadsShowInTheFolderTheyGoTo() throws {
        let uploads = try decode([DocsUpload].self, """
        [{"id": "u1", "name": "photos.zip", "mediaType": "application/zip", "size": 1000, "sent": 400, "parent": "f1", "file": null, "attachment": null, "status": "sending", "error": null},
         {"id": "u2", "name": "movie.mov", "mediaType": "video/quicktime", "size": 0, "sent": 0, "parent": "f1", "file": null, "attachment": null, "status": "failed", "error": "offline"},
         {"id": "u3", "name": "report.pdf", "mediaType": "application/pdf", "size": 10, "sent": 0, "parent": null, "file": "b", "attachment": null, "status": "waiting", "error": null},
         {"id": "u4", "name": "pic.png", "mediaType": "image/png", "size": 10, "sent": 0, "parent": "f1", "file": null, "attachment": "x", "status": "waiting", "error": null},
         {"id": "u5", "name": "other.txt", "mediaType": "text/plain", "size": 10, "sent": 0, "parent": "f2", "file": null, "attachment": null, "status": "waiting", "error": null}]
        """)
        // New files for this folder only: a new version and an attachment are not items of it.
        let here = DocsRules.uploading(into: "f1", uploads)
        #expect(here.map(\.id) == ["u1", "u2"])
        #expect(here[0].progress == 0.4 && !here[0].failed && here[1].failed && here[1].progress == 0)
    }

    @Test func theTreeAndWhoHasAccessAreNamed() throws {
        let navigation = try decode(DocsNavigation.self, """
        {"myFiles": {"id": "mine", "name": "", "kind": "myFiles", "children": [], "pending": false},
         "spaces": [{"id": "s1", "name": "Harbor", "kind": "space", "pending": false, "children": [
            {"id": "f1", "name": "Plans", "kind": "folder", "pending": false, "children": [{"id": "f2", "name": "Old", "kind": "folder", "children": [], "pending": false}]},
            {"id": "t1", "name": "", "kind": "templates", "children": [], "pending": false}]}]}
        """)
        #expect(navigation.myFiles.map(DocsWords.name(of:)) == "My files")
        #expect(DocsRules.path(to: "f2", in: navigation.spaces)?.map(\.id) == ["s1", "f1", "f2"])
        #expect(DocsRules.path(to: "gone", in: navigation.spaces) == nil)
        #expect(DocsWords.name(of: navigation.spaces[0].children[1]) == "Templates")

        let access = try decode([DocsGrant].self, """
        [{"capped": false, "grant": {"id": "g1", "object": "d1", "principal": "bob", "role": "coldline.viewer", "grantedBy": "ada", "grantedAt": "2026-06-01T09:00:00Z",
                                    "expiresAt": "2026-12-31T00:00:00Z", "reason": null, "field": null, "via": null}},
         {"capped": false, "grant": {"id": "g2", "object": "s1", "principal": "eng", "role": "coldline.editor", "grantedBy": "ada", "grantedAt": "2026-06-01T09:00:00Z",
                                    "expiresAt": null, "reason": null, "field": null, "via": null}},
         {"capped": false, "grant": {"id": "g3", "object": "f1", "principal": "cy", "role": "coldline.auditor", "grantedBy": "ada", "grantedAt": "2026-06-01T09:00:00Z",
                                    "expiresAt": null, "reason": null, "field": null, "via": null}}]
        """)
        func source(_ index: Int) -> String {
            DocsWords.source(of: access[index].grant, on: "d1", names: { $0 == "ada" ? "Ada" : $0 }) { id in
                id == "s1" ? ("Harbor", true) : id == "f1" ? ("Plans", false) : nil
            }
        }
        #expect(source(0).hasPrefix("Shared by Ada until ") && source(1) == "From the space Harbor" && source(2) == "From the folder Plans")
        // A role the app does not show is left out of the list.
        #expect(access.map { DocsRole.shown($0.grant.role) } == ["viewer", "editor", nil])
        #expect(DocsRole.editor.name == "coldline.editor" && DocsWords.role("commenter") == "Commenter")
        #expect(DocsPlace.folder("f1").query["id"] as? String == "f1" && DocsPlace.recent.folder == nil)

        // Who has access: a grant on the item itself is told from one above it, and a group
        // from a person.
        let entries = DocsRules.access(access, on: "d1", groups: ["eng": DirectoryGroup(id: "eng", name: "Engineering")])
        #expect(entries.map(\.id) == ["g1", "g2"])
        #expect(entries.map(\.direct) == [true, false] && entries.map(\.group) == [false, true] && entries.map(\.role) == ["viewer", "editor"])

        // Something is moved into the user's own files, a space or a folder; never into
        // itself or what it holds, nor into a space's templates.
        let roots = (navigation.myFiles.map { [$0] } ?? []) + navigation.spaces
        #expect(DocsRules.destinations(in: roots, moving: "d1").map(\.id) == ["mine", "s1", "f1", "f2"])
        #expect(DocsRules.destinations(in: roots, moving: "d1").map(\.depth) == [0, 0, 1, 2])
        #expect(DocsRules.destinations(in: roots, moving: "f1").map(\.id) == ["mine", "s1"])

        // Dragged, the same holds: not where it is, nor into itself or what it holds, nor a
        // space's templates. A folder the tree does not hold is the server's to judge.
        #expect(DocsRules.canDrop("d1", from: "f1", into: "f2", roots: roots))
        #expect(DocsRules.canDrop("d1", from: "f1", into: "mine", roots: roots))
        #expect(!DocsRules.canDrop("d1", from: "f1", into: "f1", roots: roots))
        #expect(!DocsRules.canDrop("f1", from: "s1", into: "f1", roots: roots))
        #expect(!DocsRules.canDrop("f1", from: "s1", into: "f2", roots: roots))
        #expect(!DocsRules.canDrop("d1", from: "f1", into: "t1", roots: roots))
        #expect(DocsRules.canDrop("d1", from: "f1", into: "elsewhere", roots: roots))
        // What may not be moved is said: the folder, if it takes nothing new from the user,
        // else the item.
        #expect(DocsWords.cannotMove("Plan", into: "Old", adds: false) == "You can’t add to “Old”.")
        #expect(DocsWords.cannotMove("Plan", into: "Old", adds: true).hasPrefix("You can’t move “Plan”."))
    }

    @Test func someoneToShareWithIsFoundByName() throws {
        let people = try decode([Person].self, """
        [{"id": "bob", "name": "Bob Stone", "active": true}, {"id": "ada", "name": "Ada Park", "active": true},
         {"id": "bo2", "name": "Bob Stone", "active": true}, {"id": "old", "name": "Bobby Gone", "active": false},
         {"id": "cy", "name": "Cy Abbott", "active": true}]
        """)
        let groups = [DirectoryGroup(id: "eng", name: "Engineering"), DirectoryGroup(id: "abo", name: "Above board")]
        let candidates = DocsRules.candidates(people: people, groups: groups, taken: ["cy"])
        // By name; someone who left, and someone it is shared with already, are not offered.
        #expect(candidates.map(\.id) == ["abo", "ada", "bob", "bo2", "eng"])
        // Those that begin with what is typed come first.
        #expect(DocsRules.suggestions(for: "bo", among: candidates).map(\.id) == ["bob", "bo2", "abo"])
        #expect(DocsRules.suggestions(for: " ", among: candidates).isEmpty)
        // A name only one has names them, however it is typed; one two have does not, until
        // one of them is chosen from the suggestions.
        #expect(DocsRules.chosen("ada park ", among: candidates)?.id == "ada")
        #expect(DocsRules.chosen("Bob Stone", among: candidates)?.id == "bob")
        #expect(candidates[2].completion != candidates[3].completion)
        #expect(DocsRules.chosen(candidates[3].completion, among: candidates)?.id == "bo2")
        #expect(DocsRules.chosen("Bob", among: candidates) == nil)
        // Once someone is named there is nothing more to suggest.
        #expect(DocsRules.suggestions(for: "Ada Park", among: candidates).isEmpty)
        #expect(DocsRules.suggestions(for: "Bob Stone", among: candidates).map(\.id) == ["bob", "bo2"])
    }
}

@Suite struct DocumentTests {
    @Test func whatAPersonMayDoIsAsTheServerSaysOrTheirVerbsDo() {
        #expect(DocumentRules.access(server: "comment", verbs: ["edit"], ended: false) == .comment)
        #expect(DocumentRules.access(server: "edit", verbs: ["edit"], ended: true) == .view)
        // Offline, the verbs last known decide; with none known, the person may try.
        #expect(DocumentRules.access(server: nil, verbs: ["view", "comment"], ended: false) == .comment)
        #expect(DocumentRules.access(server: nil, verbs: ["view"], ended: false) == .view)
        #expect(DocumentRules.access(server: nil, verbs: nil, ended: false) == .edit)
        // Someone who may only comment always suggests.
        #expect(DocumentRules.mode(.editing, access: .comment) == .suggesting)
        #expect(DocumentRules.mode(.editing, access: .edit) == .editing && DocumentRules.mode(.suggesting, access: .edit) == .suggesting)
    }

    @Test func thePanelFollowsTheOrderOfTheWords() throws {
        func thread(_ id: String, resolved: Bool = false) -> DocumentThread {
            DocumentThread(id: id, quote: "q", words: "q", resolved: resolved, comments: [])
        }
        let threads = [thread("a"), thread("b", resolved: true), thread("gone"), thread("draft")]
        let suggestions = [DocumentSuggestion(id: "s1", by: "bob", at: nil, inserted: "five", deleted: "two")]
        let order = [DocumentNote(kind: "comment", id: "b"), DocumentNote(kind: "suggestion", id: "s1"), DocumentNote(kind: "comment", id: "a"),
                     DocumentNote(kind: "comment", id: "b"), DocumentNote(kind: "comment", id: "unknown"), DocumentNote(kind: "suggestion", id: "s2")]
        let items = DocumentRules.items(order: order, suggestions: suggestions, threads: threads, draft: "draft")
        // In the words' order, each once; then the thread whose words are gone; never the
        // one being written.
        #expect(items.map(\.id) == ["thread-b", "suggestion-s1", "thread-a", "thread-gone"])
        #expect(items.last == .thread(thread("gone"), orphaned: true))
        #expect(DocumentRules.resolvedCount(items) == 1)
        #expect(DocumentRules.shown(items, resolved: false, active: nil).map(\.id) == ["suggestion-s1", "thread-a", "thread-gone"])
        // A resolved thread shows while it is the one chosen.
        #expect(DocumentRules.shown(items, resolved: false, active: "b").count == 4)
        #expect(DocumentWords.suggestion(suggestions[0]) == "Replace “two” with “five”")
        #expect(DocumentWords.suggestion(DocumentSuggestion(id: "s", by: "b", at: nil, inserted: "x", deleted: nil)) == "Add “x”")
        #expect(DocumentWords.suggestion(DocumentSuggestion(id: "s", by: "b", at: nil, inserted: nil, deleted: "y")) == "Delete “y”")
    }

    @Test func othersCursorsAndLinksAreRead() throws {
        let presence = try Core.decoder.decode(DocumentPresence.self, from: Data("""
        {"container": "d", "online": [], "typing": [],
         "cursors": [{"user": "bob", "anchor": "AQ==", "head": "AQ=="}, {"user": "me", "anchor": "AQ==", "head": "AQ=="},
                     {"user": "cy", "anchor": "", "head": ""}, {"user": "bob", "anchor": "Ag==", "head": "Ag=="}]}
        """.utf8))
        #expect(DocumentRules.others(presence, me: "me") == ["bob", "cy"])
        #expect(DocumentRules.cursors(presence, me: "me").map(\.user) == ["bob", "bob"])
        #expect(DocumentRules.others(nil, me: "me").isEmpty)
        // A link opens outside only on the web or in mail; what is typed for one is read kindly.
        #expect(DocumentRules.opensOutside("https://example.com/a") != nil && DocumentRules.opensOutside("javascript:alert(1)") == nil)
        #expect(DocumentRules.opensOutside("file:///etc/passwd") == nil && DocumentRules.opensOutside("coldline:01a2") == nil)
        // Of what is dropped on a page, the pictures are taken.
        let dropped = ["/a/chart.PNG", "/a/notes.txt", "/a/photo.jpeg", "/a/film.mov"].map { URL(fileURLWithPath: $0) } + [URL(string: "https://x.example/a.png")].compactMap { $0 }
        #expect(DocumentRules.pictures(among: dropped).map(\.lastPathComponent) == ["chart.PNG", "photo.jpeg"])
        #expect(DocumentRules.address(" example.com/a ") == "https://example.com/a" && DocumentRules.address("ada@example.com") == "mailto:ada@example.com")
        #expect(DocumentRules.address("http://x.example") == "http://x.example" && DocumentRules.address("javascript:x") == nil && DocumentRules.address("two words") == nil)
    }

    @Test func versionsAndTheBylineAreWorded() throws {
        let now = try #require(Core.date("2026-06-18T12:00:00Z"))
        let earlier = try #require(Core.date("2026-06-18T10:00:00Z"))
        #expect(DocumentWords.byline(owner: "Priya Raman", modified: earlier, now: now) == "Priya Raman · edited 2 hours ago")
        #expect(DocumentWords.byline(owner: "Priya Raman", modified: now, now: now) == "Priya Raman · edited just now")
        let named = DocumentVersion(version: 3, at: earlier, editors: ["p", "m"], snapshot: "", name: "Before the review")
        let plain = DocumentVersion(version: 2, at: earlier, editors: ["p"], snapshot: "", name: nil)
        let names: (String) -> String = { $0 == "p" ? "Priya" : "Maya" }
        #expect(DocumentWords.version(named, newest: true) == "Current version" && DocumentWords.detail(of: named, newest: true, names: names) == "Priya, Maya")
        #expect(DocumentWords.version(named, newest: false) == "Before the review")
        #expect(DocumentWords.detail(of: named, newest: false, names: names).hasSuffix(" · Priya, Maya"))
        // One with no name is named by when it was kept, and says only who.
        #expect(DocumentWords.version(plain, newest: false) == DocumentWords.when(earlier) && DocumentWords.detail(of: plain, newest: false, names: names) == "Priya")
        #expect(DocumentWords.heading(0) == "Body" && DocumentWords.heading(2) == "Heading")
        #expect(DocumentWords.fileByline(owner: "Jonas", plain: false, modified: earlier, now: now) == "Jonas · Markdown file · saved 2 hours ago")
        #expect(DocumentWords.fileByline(owner: "Jonas", plain: true, modified: now, now: now) == "Jonas · Text file · saved just now")
    }

    @Test func thePageIsServedItsOwnFilesAndNothingElse() async throws {
        let folder = URL(fileURLWithPath: "/tmp/page", isDirectory: true)
        func file(_ address: String) -> String? {
            URL(string: address).flatMap { DocumentPageFiles.file(for: $0, in: folder) }?.path
        }
        #expect(file("docs-page://app/document.html") == "/tmp/page/document.html")
        #expect(file("docs-page://app/assets/a.js") == "/tmp/page/assets/a.js")
        // Nothing above the folder, by any spelling, and nothing for another host or scheme.
        #expect(file("docs-page://app/../secret") == nil && file("docs-page://app/assets/%2E%2E/%2E%2E/secret") == nil)
        #expect(file("docs-page://elsewhere/document.html") == nil && file("https://app/document.html") == nil)
        #expect(DocumentPageFiles.mediaType(of: URL(fileURLWithPath: "/a/b.js")) == "text/javascript")
        #expect(DocumentPageFiles.mediaType(of: URL(fileURLWithPath: "/a/b.woff2")) == "font/woff2")
        // A picture is named by its file's id alone.
        #expect(URL(string: "docs-file://file/01a2-b3").flatMap(DocumentPageFiles.picture) == "01a2-b3")
        #expect(URL(string: "docs-file://file/a/b").flatMap(DocumentPageFiles.picture) == nil)
        #expect(URL(string: "docs-file://other/a").flatMap(DocumentPageFiles.picture) == nil)
        #expect(DocumentPageFiles.folder(["SCRIBANT_DOCUMENT_PAGE": "/nowhere/at/all"]) == nil)
        // The rules that keep the page off the network are ones WebKit takes: a list it
        // refuses blocks nothing.
        let store = try #require(WKContentRuleListStore.default())
        let rules = try await store.compileContentRuleList(forIdentifier: "test-a-document-loads-nothing", encodedContentRuleList: DocumentPageFiles.rules)
        #expect(rules != nil)
        // The page is given the window's colours as the properties its styles read.
        let look = DocumentLook.properties(NSAppearance(named: .aqua))
        #expect(look["--cl-ink"] == "rgb(31 21 36 / 1.0)" && look["--cl-workspace"] == "rgb(255 252 245 / 1.0)")
        #expect(DocumentLook.properties(NSAppearance(named: .darkAqua))["--cl-ink"] == "rgb(245 236 221 / 1.0)")
        // Each person is drawn on the page in the colour the window gives them: their slot
        // holds their fill, with the text written on it.
        for id in ["7c9e6679-7425-40de-944b-e07fc1f90ae7", "f47ac10b-58cc-4372-a567-0e02b2c3d479", "a", ""] {
            let slot = DocumentLook.person(id)
            let (fill, text) = Brand.colour(for: id)
            #expect(look["--cl-glyph-\(slot)"] == Self.written(fill) && look["--cl-glyph-\(slot)-text"] == Self.written(text))
        }
        // Every colour people are given has a slot of its own.
        #expect(Set(Brand.people.indices.map { look["--cl-glyph-\(["slate", "teal", "blue", "violet", "orange", "pink", "green"][$0])"] }).count == Brand.people.count)
    }

    private static func written(_ colour: Color) -> String {
        let resolved = NSColor(colour).usingColorSpace(.sRGB) ?? .black
        let parts = [resolved.redComponent, resolved.greenComponent, resolved.blueComponent].map { String(Int(($0 * 255).rounded())) }
        return "rgb(\(parts.joined(separator: " ")) / 1.0)"
    }
}
