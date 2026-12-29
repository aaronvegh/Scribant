#if os(iOS)
import SwiftUI

/// Closes what a stack's screen showed once the screen has gone, not as the path loses it.
///
/// Going back, a stack's path loses its screen the moment the finger lets go, or the button is
/// tapped, while the screen is still on its way out: it is gone half a second later. What it
/// showed was closed as the path changed, so the screen slid away blank, and the one under it
/// seemed to jump into place (Aaron, 2026-12-23). A swipe back that is let go early changes
/// nothing: the path keeps the screen, and nothing is closed.
@MainActor
final class Leaving {
    /// The pushed screens in sight: one, or two while one slides over the other.
    private var inSight = 0
    private var waiting: (() -> Void)?

    /// The path changed: `close` closes what it no longer holds, reading the path as it is
    /// when it runs. It runs once a pushed screen has gone, or at once if none is in sight, as
    /// when the path is changed while another app is shown.
    func close(_ close: @escaping () -> Void) {
        if inSight > 0 {
            waiting = close
        } else {
            close()
        }
    }

    /// Closes now what waits to be closed: before a stack is made to follow what is open,
    /// which would push what is closing again.
    func settle() {
        let close = waiting
        waiting = nil
        close?()
    }

    fileprivate func appeared() {
        inSight += 1
    }

    fileprivate func gone() {
        inSight = max(0, inSight - 1)
        settle()
    }
}

extension View {
    /// A screen pushed on a stack: `leaving` is told as it comes into sight and goes.
    func leaves(_ leaving: Leaving) -> some View {
        onAppear { leaving.appeared() }
            .onDisappear { leaving.gone() }
    }
}
#endif
