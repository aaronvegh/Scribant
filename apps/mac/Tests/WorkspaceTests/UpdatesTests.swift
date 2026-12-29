import Foundation
import Testing
@testable import Workspace

/// The updater as Settings shows it (spec 9.5), with an engine that only keeps what it is asked.
@Suite struct UpdatesTests {
    final class Engine: UpdateEngine {
        var updates: UpdatesModel?
        var starts = 0
        var checks = 0
        var channelChanges = 0
        var lastChecked: Date?

        func start(telling updates: UpdatesModel) -> Bool {
            self.updates = updates
            starts += 1
            return true
        }

        func check() { checks += 1 }
        func channelChanged() { channelChanges += 1 }
    }

    /// A model whose updater has started, on a core with a folder of its own.
    private func started() async throws -> (UpdatesModel, Engine, Core, URL) {
        let folder = FileManager.default.temporaryDirectory.appending(path: "updates-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let core = try Core(dataDirectory: folder, keys: .files)
        let engine = Engine()
        let updates = UpdatesModel(engine: engine)
        await updates.use(core)
        return (updates, engine, core, folder)
    }

    @Test func theChannelIsKeptByTheCoreAndGivenToTheUpdater() async throws {
        let (updates, engine, core, folder) = try await started()
        defer { try? FileManager.default.removeItem(at: folder) }
        #expect(updates.available)
        #expect(updates.channel == .stable)
        #expect(updates.appcastChannels.isEmpty)

        await updates.choose(.nightly)
        #expect(updates.channel == .nightly)
        #expect(updates.appcastChannels == ["beta", "nightly"])
        #expect(engine.channelChanges == 1)
        // The channel already taken asks nothing of the updater.
        await updates.choose(.nightly)
        #expect(engine.channelChanges == 1)

        // The core is asked again for each window's model; the updater starts once.
        await updates.use(core)
        #expect(engine.starts == 1)
        // The app started again reads the channel that was chosen.
        let again = UpdatesModel(engine: Engine())
        await again.use(core)
        #expect(again.channel == .nightly)
        #expect(again.appcastChannels == ["beta", "nightly"])
        core.stop()
    }

    @Test func aBuildThatDoesNotUpdateItselfAsksNothing() async throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "updates-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let core = try Core(dataDirectory: folder, keys: .files)
        let updates = UpdatesModel()
        await updates.use(core)
        #expect(!updates.available)
        await updates.choose(.beta)
        #expect(updates.channel == .stable)
        updates.check()
        updates.restart()
        #expect(updates.status == .idle)
        core.stop()
    }

    @Test func aReleaseFoundIsDownloadedPreparedAndWaitsForARestart() async throws {
        let (updates, engine, core, folder) = try await started()
        defer { try? FileManager.default.removeItem(at: folder) }
        updates.check()
        #expect(engine.checks == 1)
        updates.checking()
        #expect(updates.status == .checking)
        // Busy, a second check is not asked for.
        updates.check()
        #expect(engine.checks == 1)

        // Found: the updater's question is answered at once, as spec 9.5 asks.
        var answers = 0
        updates.found(version: "0.2.0-nightly.431", stage: .notDownloaded) { answers += 1 }
        #expect(answers == 1)
        #expect(updates.status == .downloading(received: 0, total: nil))
        updates.received(40)
        updates.expected(100)
        updates.received(70)
        #expect(updates.status == .downloading(received: 110, total: 100))
        updates.received(.max)
        #expect(updates.status == .downloading(received: .max, total: 100))
        updates.preparing()
        #expect(updates.status == .preparing)

        // Ready: nothing installs until the person restarts, or quits.
        var installs = 0
        updates.ready { installs += 1 }
        #expect(updates.status == .ready(version: "0.2.0-nightly.431"))
        #expect(installs == 0)
        updates.restart()
        #expect(installs == 1)
        // Asked twice, it installs once.
        updates.restart()
        #expect(installs == 1)
        updates.installing()
        #expect(updates.status == .installing)
        core.stop()
    }

    @Test func aQuestionWithdrawnGoesBackToWaitingAndAReleaseForQuitStays() async throws {
        let (updates, engine, core, folder) = try await started()
        defer { try? FileManager.default.removeItem(at: folder) }
        // A release already prepared: the question is kept, and withdrawn when the session ends.
        var answers = 0
        updates.found(version: "0.3.0", stage: .installing) { answers += 1 }
        #expect(updates.status == .ready(version: "0.3.0"))
        #expect(answers == 0)
        engine.lastChecked = Date(timeIntervalSince1970: 1_797_000_000)
        updates.dismissed()
        #expect(updates.status == .idle)
        #expect(updates.lastChecked == engine.lastChecked)
        updates.restart()
        #expect(answers == 0)

        // One downloaded in the background installs when the app quits: it stays shown when
        // the session ends, and a restart installs it now.
        var installs = 0
        updates.readyOnQuit(version: "0.3.1") { installs += 1 }
        updates.dismissed()
        #expect(updates.status == .ready(version: "0.3.1"))
        updates.finishedInBackground(.nothingNewer)
        #expect(updates.status == .ready(version: "0.3.1"))
        updates.restart()
        #expect(installs == 1)

        // A step left half-way goes back to waiting.
        updates.downloading()
        updates.dismissed()
        #expect(updates.status == .idle)
        core.stop()
    }

    @Test func aCheckNobodyAskedForSaysHowItEnded() async throws {
        let (updates, _, core, folder) = try await started()
        defer { try? FileManager.default.removeItem(at: folder) }
        updates.finishedInBackground(.nothingNewer)
        #expect(updates.status == .upToDate)
        updates.finishedInBackground(.failed("no network"))
        #expect(updates.status == .failed)
        updates.finishedInBackground(.found)
        #expect(updates.status == .failed)
        updates.finishedInBackground(.nothingNewer)
        #expect(updates.status == .upToDate)
        // What the person asked for says so itself.
        updates.failed("the appcast is not signed")
        #expect(updates.status == .failed)
        updates.nothingNewer()
        #expect(updates.status == .upToDate)
        updates.installed()
        #expect(updates.status == .idle)
        core.stop()
    }

    @Test func whenItLastCheckedIsSaidAsADay() throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try #require(TimeZone(identifier: "America/Toronto"))
        let locale = Locale(identifier: "en_CA")
        let now = try #require(calendar.date(from: DateComponents(year: 2026, month: 12, day: 14, hour: 15, minute: 30)))
        func said(_ day: Int, _ hour: Int, _ minute: Int) throws -> String? {
            let when = try #require(calendar.date(from: DateComponents(year: 2026, month: 12, day: day, hour: hour, minute: minute)))
            // The system's times hold a narrow no-break space before "AM"; a plain one reads the same.
            return UpdateWords.lastChecked(when, now: now, calendar: calendar, locale: locale)?
                .replacing("\u{202F}", with: " ")
        }
        let (today, yesterday, earlier) = (try said(14, 9, 12), try said(13, 23, 5), try said(2, 16, 30))
        #expect(today == "Last checked today at 9:12 AM.")
        #expect(yesterday == "Last checked yesterday at 11:05 PM.")
        #expect(earlier == "Last checked Dec 2, 2026 at 4:30 PM.")
        #expect(UpdateWords.lastChecked(nil) == nil)
        #expect(UpdateWords.automatic(nil) == "It checks for updates every few hours and installs them when you quit.")
    }
}
