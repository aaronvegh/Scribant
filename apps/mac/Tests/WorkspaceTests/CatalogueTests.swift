import Foundation
import Testing
@testable import Workspace

/// The app's string catalogue, `apps/mac/Localizable.xcstrings`: every string a person reads,
/// in English first, with the forms English needs for counts. The app finds it in its bundle;
/// the tests run outside one, so they read it here.
@Suite struct CatalogueTests {
    /// The catalogue as it is written.
    private static let source = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().appending(path: "../../Localizable.xcstrings").standardizedFileURL

    private struct Catalogue: Decodable {
        struct Entry: Decodable {
            struct Localization: Decodable {
                struct Variations: Decodable {
                    let plural: [String: AnyCodableUnit]?
                }
                struct Substitution: Decodable {
                    let variations: Variations?
                }
                let variations: Variations?
                let substitutions: [String: Substitution]?
            }
            let localizations: [String: Localization]?
        }
        let sourceLanguage: String
        let strings: [String: Entry]
    }

    /// A plural form's text, which this test does not need to read.
    private struct AnyCodableUnit: Decodable {}

    /// Counts that read the same whatever the number: a version, a label's figure, a limit.
    private static let samePlural: Set<String> = [
        "%lld", "%lld.", "@%lld", "%lld saved", "%@, %lld saved", "%lld of %lld done", "%lld of %lld",
        "Delete these %lld for everyone they were sent to?",
        "Download Version %lld", "Restore Version %lld", "Saved as version %lld", "Upload as Version %lld",
        "Version %lld", "Version %lld (current)",
        "Show %lld More", "Show %lld Resolved", "%lld open",
        "Mail to your own mailbox is sent on to these people and groups as well, up to %lld. You still get it.",
        "Mail to your own mailbox is sent on to these people and groups as well, up to %lld. You still get it. Your mail is not forwarded now.",
        "The first %lld messages that match “%@”",
        // Admin: counts beside a word that does not change with them.
        "%lld invited", "%lld waiting for approval", "%lld archived", "%lld of %lld verified", "%lld waiting", "%lld open now",
        "%lld waiting, %lld stopped after failing.",
    ]

    @Test func everyCountIsSaidRightForOne() throws {
        let catalogue = try JSONDecoder().decode(Catalogue.self, from: Data(contentsOf: Self.source))
        #expect(catalogue.sourceLanguage == "en")
        let counts = catalogue.strings.filter { $0.key.contains("%lld") }
        #expect(!counts.isEmpty)
        for (key, entry) in counts where !Self.samePlural.contains(key) {
            let english = entry.localizations?["en"]
            let plural = english?.variations?.plural ?? english?.substitutions?.values.first?.variations?.plural
            #expect(plural?["one"] != nil && plural?["other"] != nil, "“\(key)” needs English forms for one and for more, or a place in samePlural")
        }
        // What is in samePlural is still in the code.
        for key in Self.samePlural {
            #expect(catalogue.strings[key] != nil, "“\(key)” is no longer in the catalogue")
        }
    }

    /// The catalogue as the app holds it, which `apps/mac/build.sh --test` compiles.
    private nonisolated static let compiled = ProcessInfo.processInfo.environment["SCRIBANT_STRINGS"]

    @Test(.enabled(if: compiled != nil, "apps/mac/build.sh --test compiles the catalogue"))
    func oneIsSingularAndMoreArePlural() throws {
        let bundle = try #require(Self.compiled.flatMap { Bundle(path: $0) })
        let english = Locale(identifier: "en")
        func said(_ value: String.LocalizationValue) -> String {
            String(localized: value, bundle: bundle, locale: english)
        }
        #expect(said("\(1) comments") == "1 comment")
        #expect(said("\(2) comments") == "2 comments")
        #expect(said("\(1) changes waiting to send") == "1 change waiting to send")
        #expect(said("\(1) customers are waiting on this") == "1 customer is waiting on this")
        #expect(said("\(1) replies") == "1 reply")
        #expect(said("\(1) People") == "1 Person")
        #expect(said("\(1) reminders") == "1 reminder")
        #expect(said("\(0) results") == "0 results")
        // Admin's counts.
        #expect(said("\(1) people") == "1 person")
        #expect(said("\(6) people") == "6 people")
        #expect(said("\(1) devices") == "1 device")
        #expect(said("\(1) things need looking at") == "1 thing needs looking at")
        #expect(said("\(2) things need looking at") == "2 things need looking at")
        #expect(said("\(1) records wrong") == "1 record wrong")
        #expect(said("Viewer for \(1) hours") == "Viewer for 1 hour")
        #expect(said("Viewer for \(24) hours") == "Viewer for 24 hours")
        #expect(said("Their account is disabled and their \(1) devices are revoked, at once. Everything they made stays where it is.").contains("their 1 device is revoked"))
        #expect(said("\(1) invited") == "1 invited")
        // A count beside a name: only the count's words change.
        #expect(said("\(1) messages match “\("plan")”") == "1 message matches “plan”")
        #expect(said("\(3) messages match “\("plan")”") == "3 messages match “plan”")
        // One without a plural form is as the code writes it.
        #expect(said("Version \(1)") == "Version 1")
    }
}
