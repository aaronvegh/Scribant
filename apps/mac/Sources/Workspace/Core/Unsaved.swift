#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// What is being written and is kept only once the person pauses: a draft, a reply. Each
/// says how to keep itself, and the app keeps them all before it quits.
final class Unsaved {
    static let shared = Unsaved()

    private var keepers: [UUID: () async -> Void] = [:]

    /// Adds something to keep before quitting. The token takes it out again.
    func add(_ keep: @escaping () async -> Void) -> UUID {
        let token = UUID()
        keepers[token] = keep
        return token
    }

    func remove(_ token: UUID?) {
        if let token { keepers[token] = nil }
    }

    var isEmpty: Bool { keepers.isEmpty }

    func keepAll() async {
        for keep in keepers.values { await keep() }
    }
}

#if os(macOS)
/// The app's delegate: quitting waits, briefly, for what is being written to be kept.
public final class WorkspaceDelegate: NSObject, NSApplicationDelegate {
    /// The notification centre is told who its delegate is before the app has launched, so
    /// that a click on an alert that launched it is heard (decision 0048).
    public func applicationWillFinishLaunching(_ notification: Notification) {
        SystemAlerts.shared?.attach()
    }

    /// The app looks as the person chose in Settings, Light, Dark or as the Mac does.
    public func applicationDidFinishLaunching(_ notification: Notification) {
        Measure.watchScrolling()
        AppearanceMode.chosen.apply()
    }

    /// The longest quitting waits. A core that cannot reach the server keeps changes on
    /// this Mac and answers at once, so this is only for a core that has stopped answering.
    static let patience = Duration.seconds(3)

    public func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        guard !Unsaved.shared.isEmpty else { return .terminateNow }
        Task {
            await withTaskGroup(of: Void.self) { group in
                group.addTask { await Unsaved.shared.keepAll() }
                group.addTask { try? await Task.sleep(for: Self.patience) }
                await group.next()
                group.cancelAll()
            }
            sender.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }
}
#endif
