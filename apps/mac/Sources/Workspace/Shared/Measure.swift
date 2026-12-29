#if os(macOS)
import AppKit
#else
import UIKit
#endif
import QuartzCore

/// The app's own timings, for the performance budgets of spec 9.4, taken only when it is started
/// with `SCRIBANT_MEASURE=1` (decision 0089). Each is written to standard error as one line,
/// `measured kind=… millis=… detail="…"`, which `scripts/measure-mac.sh` keeps and
/// `scripts/measure-results.py` judges. Nothing is kept or sent anywhere.
///
/// A timing that ends with something shown ends at the next frame after it is in the window's
/// views: when the person can see it.
@MainActor
enum Measure {
    static let on = ProcessInfo.processInfo.environment["SCRIBANT_MEASURE"] == "1"

    /// When the first usable view was painted: until then, what is shown is the start itself.
    private static var started: ContinuousClock.Instant?
    /// The beginnings already recorded, by kind, so a timing is not taken twice.
    private static var recorded: [String: ContinuousClock.Instant] = [:]

    /// Writes a timing.
    static func record(_ kind: String, millis: Double, detail: String = "") {
        guard on else { return }
        let line = String(format: "measured kind=%@ millis=%.1f detail=\"%@\"\n", kind, millis, detail)
        FileHandle.standardError.write(Data(line.utf8))
    }

    /// Writes a timing from `began` to now.
    static func record(_ kind: String, since began: ContinuousClock.Instant, detail: String = "") {
        record(kind, millis: millis(began.duration(to: .now)), detail: detail)
    }

    /// A first view the person can use is in the window: the cold start ends when it is
    /// painted, if it has not already.
    static func ready(_ view: String) {
        guard on, started == nil else { return }
        nextFrame {
            guard started == nil else { return }
            started = .now
            record("cold-start", millis: sinceLaunch(), detail: "view=\(view)")
        }
    }

    /// What was asked for at `began` is in the window: the timing of `kind` ends when it is
    /// painted. `arrived` is when the core's answer came, if it did not come at once. Something
    /// asked for while the app was starting counts as its start.
    static func shown(_ kind: String, since began: ContinuousClock.Instant, arrived: ContinuousClock.Instant? = nil) {
        guard on, recorded[kind] != began else { return }
        recorded[kind] = began
        let drawn = ContinuousClock.now
        nextFrame {
            guard let started else {
                ready(kind)
                return
            }
            guard began >= started else { return }
            let parts = arrived.map { "arrived=\(String(format: "%.1f", millis(began.duration(to: $0)))) drawn=\(String(format: "%.1f", millis(began.duration(to: drawn))))" } ?? ""
            record(kind, since: began, detail: parts)
        }
    }

    static func millis(_ duration: Duration) -> Double {
        Double(duration.components.seconds) * 1000 + Double(duration.components.attoseconds) / 1e15
    }

    // MARK: Frames

    /// Runs `then` at the next frame the main screen shows.
    private static func nextFrame(_ then: @escaping @MainActor () -> Void) {
        #if os(macOS)
        guard let screen = NSScreen.main else {
            Task { @MainActor in then() }
            return
        }
        Frames.once(on: screen, then)
        #else
        Frames.once(then)
        #endif
    }

    // MARK: The launch

    /// How long since the process began, in milliseconds.
    private static func sinceLaunch() -> Double {
        var info = kinfo_proc()
        var size = MemoryLayout<kinfo_proc>.stride
        var name: [Int32] = [CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()]
        guard sysctl(&name, 4, &info, &size, nil, 0) == 0 else { return 0 }
        let began = info.kp_proc.p_starttime
        let launched = Double(began.tv_sec) + Double(began.tv_usec) / 1e6
        return (Date().timeIntervalSince1970 - launched) * 1000
    }

    // MARK: Scrolling

    /// Times scrolling anywhere in the app: from the first scroll event to 200 ms after the
    /// last, it counts the frames the main thread saw, and those that took over 25 ms.
    static func watchScrolling() {
        #if os(macOS)
        guard on else { return }
        NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { event in
            Scrolling.shared.scrolled()
            return event
        }
        #endif
    }
}

/// A display link that runs what is waiting at the next frame.
@MainActor
private final class Frames: NSObject {
    private static var waiting: [@MainActor () -> Void] = []
    private static var link: CADisplayLink?
    private static let shared = Frames()

    #if os(macOS)
    static func once(on screen: NSScreen, _ then: @escaping @MainActor () -> Void) {
        waiting.append(then)
        guard link == nil else { return }
        let link = screen.displayLink(target: shared, selector: #selector(frame))
        link.add(to: .main, forMode: .common)
        self.link = link
    }
    #else
    static func once(_ then: @escaping @MainActor () -> Void) {
        waiting.append(then)
        guard link == nil else { return }
        let link = CADisplayLink(target: shared, selector: #selector(frame))
        link.add(to: .main, forMode: .common)
        self.link = link
    }
    #endif

    @objc private func frame(_ link: CADisplayLink) {
        link.invalidate()
        Self.link = nil
        let ready = Self.waiting
        Self.waiting = []
        for then in ready { then() }
    }
}

#if os(macOS)
/// One stretch of scrolling, timed frame by frame.
@MainActor
private final class Scrolling: NSObject {
    static let shared = Scrolling()
    private var link: CADisplayLink?
    private var last: CFTimeInterval?
    private var first: CFTimeInterval?
    private var frames = 0
    private var slow = 0
    private var lastScroll = ContinuousClock.now
    private var ending: Task<Void, Never>?

    func scrolled() {
        lastScroll = .now
        if link == nil, let screen = NSScreen.main {
            let link = screen.displayLink(target: self, selector: #selector(frame))
            link.add(to: .main, forMode: .common)
            self.link = link
        }
        guard ending == nil else { return }
        ending = Task { [weak self] in
            while let self, self.lastScroll.duration(to: .now) < .milliseconds(200) {
                try? await Task.sleep(for: .milliseconds(50))
            }
            self?.end()
        }
    }

    @objc private func frame(_ link: CADisplayLink) {
        let now = link.timestamp
        if let last {
            frames += 1
            if now - last > 0.025 { slow += 1 }
        } else {
            first = now
        }
        last = now
    }

    private func end() {
        link?.invalidate()
        link = nil
        ending = nil
        defer { (last, first, frames, slow) = (nil, nil, 0, 0) }
        guard let first, let last, frames > 0, last > first else { return }
        let seconds = last - first
        Measure.record("scroll", millis: seconds * 1000, detail: String(format: "fps=%.1f slow=%d frames=%d", Double(frames) / seconds, slow, frames))
    }
}
#endif
