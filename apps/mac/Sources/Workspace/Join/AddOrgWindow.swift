#if os(macOS)
import SwiftUI

/// Adding one more org to this Mac (spec 9.4): joining's steps in a window of their own, from
/// the Go menu's Add Organisation…, or an invitation's link opened while this Mac is in an org.
/// The org joined opens in its Home window. macOS keeps what a window of this kind held after it
/// closes, so each time it does, joining begins again: with nothing of the last org in it.
struct AddOrgWindow: View {
    static let window = "add-org"

    @Environment(Session.self) private var session
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openWindow) private var openWindow
    /// Which opening of the window this is.
    @State private var opening = 0

    var body: some View {
        Group {
            if let core = session.core, session.state == .ready {
                JoinScreen(session: session, core: core, adding: true, cancel: close, joined: { org in
                    openWindow(.home, of: org.id)
                    close()
                })
                .id(opening)
            } else {
                // The first org is joined in an app's window.
                Color.clear.onAppear { dismiss() }
            }
        }
        .navigationTitle("Add Organisation")
        .onWindowClosing {
            opening += 1
            return true
        }
    }

    private func close() {
        dismiss()
        opening += 1
    }
}
#endif
