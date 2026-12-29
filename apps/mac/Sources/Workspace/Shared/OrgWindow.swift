#if os(macOS)
import AppKit
import SwiftUI

/// Something in an org that a window of its own shows: a draft, a document, a text file.
struct OrgItem: Hashable, Codable {
    /// The org's account; empty in a window kept from before this Mac could hold more than one
    /// org, which kept the item's id alone, and opens in the org in front.
    let org: String
    let id: String
}

extension OrgItem {
    private enum Keys: String, CodingKey {
        case org, id
    }

    init(from decoder: Decoder) throws {
        if let container = try? decoder.container(keyedBy: Keys.self) {
            org = try container.decode(String.self, forKey: .org)
            id = try container.decode(String.self, forKey: .id)
        } else {
            org = ""
            id = try decoder.singleValueContainer().decode(String.self)
        }
    }
}

extension OpenWindowAction {
    /// Opens an app's window for an org, or brings it forward if it is open: each org has a
    /// window of each app (spec 9.4).
    func callAsFunction(_ app: ScribantApp, of org: String) {
        self(id: app.rawValue, value: org)
    }
}

/// An app's window for an org, which `org` names. One opened for no org, as the first window
/// is when the app starts, takes the org last in front. Until this Mac is in an org it shows
/// joining, and the org joined is the window's. A window whose org has left this Mac closes.
struct AppWindow<Content: View>: View {
    @Binding var org: String?
    /// The apps whose models the window shows.
    let uses: [ScribantApp]
    @ViewBuilder let content: Content
    @Environment(Session.self) private var session
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        Group {
            switch session.state {
            case .starting:
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(Brand.paper)
            case .failed(let why):
                ContentUnavailableView("\(Product.name) Could Not Start", systemImage: "exclamationmark.triangle", description: Text(why))
                    .background(Brand.paper)
            case .joining:
                if let turnedDown = session.notApproved.first {
                    // The org this Mac asked to join turned it down: said before joining again.
                    NotApprovedScreen(turnedDown: turnedDown) { session.told(turnedDown) }
                } else if let core = session.core {
                    JoinScreen(session: session, core: core, joined: { joined in org = joined.id })
                }
            case .ready:
                if let shown = session.org(org) {
                    if shown.waiting {
                        // Nothing of the org is on this Mac until it is approved.
                        WaitingScreen(session: session, org: shown)
                            .id(shown.id)
                            .modifier(AddsFromLink())
                    } else {
                        content.modifier(InOrg(org: shown, uses: uses))
                    }
                } else if let turnedDown = session.notApproved.first(where: { $0.id == org }) {
                    // The window's org turned this Mac down: the window says so, and closes
                    // once that is read. Closing it is reading it.
                    NotApprovedScreen(turnedDown: turnedDown) { session.told(turnedDown) }
                        .onWindowClosing {
                            session.told(turnedDown)
                            return true
                        }
                } else {
                    Color.clear
                }
            }
        }
        .task { await session.start() }
        .task(id: Placing(state: session.state, org: org, orgs: session.orgs.map(\.id), turnedDown: session.notApproved.map(\.id))) { place() }
        .onOpenURL { url in
            Task { await session.open(url) }
        }
    }

    private struct Placing: Equatable {
        let state: Session.State
        let org: String?
        let orgs: [String]
        let turnedDown: [String]
    }

    /// A window for no org takes the one last in front; one for an org that has gone closes,
    /// once it has said so if the org turned this Mac down.
    private func place() {
        guard session.state == .ready else { return }
        if org == nil {
            org = session.front?.id
        } else if session.org(org) == nil, !session.notApproved.contains(where: { $0.id == org }) {
            dismiss()
        }
    }
}

/// A window of something in an org: what it shows while its org is on this Mac. Once the org
/// has gone, it closes. An org this Mac waits to be approved for has nothing to show.
struct ItemWindow<Content: View>: View {
    let org: String
    let uses: [ScribantApp]
    @ViewBuilder let content: Content
    @Environment(Session.self) private var session
    @Environment(\.dismiss) private var dismiss

    /// The org; for a window kept from before there could be more than one, the org in front.
    private var shown: Org? {
        let shown = org.isEmpty ? session.front : session.org(org)
        return shown?.waiting == true ? nil : shown
    }

    var body: some View {
        Group {
            if let shown {
                content.modifier(InOrg(org: shown, uses: uses))
            } else if session.state == .starting {
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(Brand.paper)
            } else {
                Color.clear
            }
        }
        .task { await session.start() }
        .task(id: session.state == .starting || shown != nil) {
            if session.state != .starting, shown == nil { dismiss() }
        }
    }
}

/// A window kept for something it can no longer read: it closes as it opens, rather than
/// stay empty.
struct ClosesItself: View {
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        Color.clear.task { dismiss() }
    }
}

/// What every window of an org's has: the org and its apps' models to read, those it shows
/// started, links leading into the org, the org named in the Window menu, and the org
/// remembered as the one in front while the window is.
struct InOrg: ViewModifier {
    let org: Org
    let uses: [ScribantApp]
    @Environment(Session.self) private var session
    @Environment(\.appearsActive) private var active
    @Environment(\.openWindow) private var openWindow

    func body(content: Content) -> some View {
        content
            .environment(org)
            .environment(\.org, org)
            .environment(org.names)
            .environment(org.chat)
            .environment(org.mail)
            .environment(org.issues)
            .environment(org.home)
            .environment(org.docs)
            .environment(org.search)
            .environment(org.admin)
            .modifier(OpensOrgLinks(opener: OrgOpener(org: org)))
            .focusedSceneValue(\.org, org)
            .background(WindowMenuName(org: org.name, orgs: session.orgs.count))
            .task(id: org.account) {
                for app in uses { await org.start(app) }
            }
            .onChange(of: active, initial: true) { _, active in
                if active { session.cameForward(org) }
            }
            // Another org turned this Mac down while it waited: the window that says so comes
            // forward, once, or opens if that org's had been closed.
            .task(id: Telling(turnedDown: session.notApproved.map(\.id), active: active)) {
                guard active, let turnedDown = session.turnedDownToShow() else { return }
                openWindow(.home, of: turnedDown.id)
            }
            .modifier(AddsFromLink())
    }
}

/// An invitation's link opened while this Mac is in an org, or waits to be approved for one,
/// adds one more, in a window of its own.
private struct AddsFromLink: ViewModifier {
    @Environment(Session.self) private var session
    @Environment(\.appearsActive) private var active
    @Environment(\.openWindow) private var openWindow

    func body(content: Content) -> some View {
        content
            .onChange(of: session.addingFromLink, initial: true) { _, adding in
                guard adding, active else { return }
                session.addingFromLink = false
                openWindow(id: AddOrgWindow.window)
            }
    }
}


/// What the window that tells of an org turning this Mac down is brought forward for.
private struct Telling: Equatable {
    let turnedDown: [String]
    let active: Bool
}

/// Names the window in the Window menu with its org, once there is more than one, so that
/// two orgs' windows of the same app are told apart. The title bar keeps its own title.
private struct WindowMenuName: NSViewRepresentable {
    let org: String
    let orgs: Int

    func makeNSView(context: Context) -> Watcher {
        Watcher()
    }

    func updateNSView(_ view: Watcher, context: Context) {
        view.org = org
        view.orgs = orgs
        view.rename()
    }

    final class Watcher: NSView {
        var org = ""
        var orgs = 0
        private var titles: NSKeyValueObservation?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            titles = window?.observe(\.title) { [weak self] _, _ in
                DispatchQueue.main.async { self?.rename() }
            }
            rename()
        }

        func rename() {
            guard let window, !window.isExcludedFromWindowsMenu else { return }
            NSApp.changeWindowsItem(window, title: OrgRules.windowName(window.title, org: org, orgs: orgs), filename: false)
        }
    }
}
#endif
