#if os(macOS)
import AppKit
import SwiftUI

extension View {
    /// Asks before the window closes, by its close button or ⌘W: `mayClose` says whether it
    /// may close now, and when it may not, it is the view's to ask the person and close the
    /// window itself. SwiftUI has no way of its own to ask.
    func onWindowClosing(_ mayClose: @escaping @MainActor () -> Bool) -> some View {
        background(WindowClosing(mayClose: mayClose))
    }
}

private struct WindowClosing: NSViewRepresentable {
    let mayClose: @MainActor () -> Bool

    func makeNSView(context: Context) -> Probe {
        let probe = Probe()
        probe.keeper.mayClose = mayClose
        return probe
    }

    func updateNSView(_ probe: Probe, context: Context) {
        probe.keeper.mayClose = mayClose
    }

    /// Sits in the window to find it, and puts the keeper before the window's delegate.
    final class Probe: NSView {
        let keeper = CloseKeeper()

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard let window, window.delegate !== keeper else { return }
            keeper.behind = window.delegate
            window.delegate = keeper
        }
    }
}

/// Stands before a window's delegate: it answers whether the window should close, and hands
/// everything else to the delegate SwiftUI gave the window. It is the window's alone, and a
/// window is only ever used on the main thread.
private nonisolated final class CloseKeeper: NSObject, NSWindowDelegate {
    weak var behind: NSWindowDelegate?
    var mayClose: @MainActor () -> Bool = { true }

    @MainActor func windowShouldClose(_ sender: NSWindow) -> Bool {
        guard mayClose() else { return false }
        return behind?.windowShouldClose?(sender) ?? true
    }

    override func responds(to selector: Selector!) -> Bool {
        super.responds(to: selector) || (behind?.responds(to: selector) ?? false)
    }

    override func forwardingTarget(for selector: Selector!) -> Any? {
        behind
    }
}
#endif
