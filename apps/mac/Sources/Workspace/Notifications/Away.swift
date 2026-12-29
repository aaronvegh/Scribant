#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// Whether the person is using the app (spec 8.6, 5.10; decision 0144). On the Mac, away after
/// two minutes with no key, click or scroll in its windows, or as soon as it is hidden; in use
/// again at the next. On an iPhone or iPad, in use while the app is on the screen and active,
/// away as soon as it is not: the system tells an app nothing of touches outside its own views.
/// The org's server pushes to their phone only while they use none of their devices. It starts
/// as in use, as the server does.
final class Away {
    /// How long without use before the person counts as away.
    static let after = Duration.seconds(120)

    private let after: Duration
    private var report: ((Bool) -> Void)?
    private var active = true
    private var timer: Task<Void, Never>?
    private var monitor: Any?
    private var observers: [NSObjectProtocol] = []

    init(after: Duration = Away.after) {
        self.after = after
    }

    /// Starts watching, telling `report` of each change: `false` when away, `true` in use.
    func start(_ report: @escaping (Bool) -> Void) {
        stop()
        self.report = report
        active = true
        let center = NotificationCenter.default
        #if os(macOS)
        arm()
        monitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .leftMouseDown, .rightMouseDown, .otherMouseDown, .scrollWheel, .mouseMoved]) { [weak self] event in
            self?.used()
            return event
        }
        observers = [
            center.addObserver(forName: NSApplication.didHideNotification, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.hidden() }
            },
            center.addObserver(forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.used() }
            },
        ]
        #else
        observers = [
            center.addObserver(forName: UIApplication.willResignActiveNotification, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.hidden() }
            },
            center.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.shown() }
            },
        ]
        #endif
    }

    func stop() {
        timer?.cancel()
        timer = nil
        #if os(macOS)
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        #endif
        for observer in observers { NotificationCenter.default.removeObserver(observer) }
        observers = []
        report = nil
    }

    /// The person did something in the app.
    func used() {
        guard report != nil else { return }
        arm()
        if !active {
            active = true
            report?(true)
        }
    }

    /// The app is on the screen and active again, on an iPhone or iPad: in use until it is not,
    /// with no time running out.
    func shown() {
        guard report != nil, !active else { return }
        active = true
        report?(true)
    }

    /// The app was hidden: the person is away now.
    func hidden() {
        timer?.cancel()
        timer = nil
        away()
    }

    private func arm() {
        timer?.cancel()
        timer = Task { [weak self, after] in
            try? await Task.sleep(for: after)
            guard !Task.isCancelled else { return }
            self?.away()
        }
    }

    private func away() {
        guard active, report != nil else { return }
        active = false
        report?(false)
    }
}
