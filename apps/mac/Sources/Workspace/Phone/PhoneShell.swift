#if os(iOS)
import QuickLook
import SwiftUI
import UIKit

/// What a window shows: the core starting, joining an org until this device is in one, then
/// one org's apps. The org is the one last shown in this window, or the one last in front.
struct PhoneRoot: View {
    @Environment(Session.self) private var session
    @SceneStorage("org") private var chosen = ""
    /// One more org is being joined, in a sheet over the apps.
    @State private var adding = false
    /// Light or Dark, chosen in Settings, or following the device.
    @AppStorage(AppearanceMode.key) private var mode = AppearanceMode.automatic

    /// The orgs that have caught up.
    private var live: [String] {
        session.orgs.filter { $0.account.connection.kind == "live" }.map(\.id)
    }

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
                    // The org this device asked to join turned it down: said before joining again.
                    PhoneNotApproved(turnedDown: turnedDown) { session.told(turnedDown) }
                } else if let core = session.core {
                    PhoneJoin(session: session, core: core, joined: { joined in chosen = joined.id })
                }
            case .ready:
                if let org = session.org(chosen) ?? session.front {
                    Group {
                        if org.waiting {
                            // Nothing of the org is on this device until it is approved.
                            PhoneWaiting(session: session, org: org)
                        } else {
                            PhoneShell()
                                .modifier(PhoneInOrg(org: org))
                        }
                    }
                    .id(org.id)
                    .environment(\.chooseOrg, ChooseOrg { other in chosen = other.id })
                    .environment(\.addOrg, AddOrg { adding = true })
                }
            }
        }
        .preferredColorScheme(mode.scheme)
        .task { await session.start() }
        // Each org that has caught up gives its server this device's push token (decision 0144).
        .task(id: live) { await PhonePush.shared.give(to: session.orgs) }
        .onOpenURL { url in
            Task { await session.open(url) }
        }
        // An invitation's link opened while this device is in an org adds one.
        .onChange(of: session.addingFromLink, initial: true) { _, linked in
            guard linked else { return }
            session.addingFromLink = false
            adding = true
        }
        // One of this device's orgs turned it down while it waited: said over the others, until
        // Start Again says it has been read.
        .sheet(item: Binding(get: { session.state == .ready ? session.notApproved.first : nil }, set: { _ in })) { turnedDown in
            PhoneNotApproved(turnedDown: turnedDown) { session.told(turnedDown) }
                .interactiveDismissDisabled()
        }
        .sheet(isPresented: $adding) {
            if let core = session.core {
                PhoneJoin(session: session, core: core, adding: true, cancel: { adding = false }, joined: { joined in
                    chosen = joined.id
                    adding = false
                })
            }
        }
    }
}

/// What every window of an org's has: the org and its apps' models to read, and the org
/// remembered as the one in front while the window is.
struct PhoneInOrg: ViewModifier {
    let org: Org
    @Environment(Session.self) private var session
    @Environment(\.scenePhase) private var phase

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
            .onChange(of: phase, initial: true) { _, phase in
                if phase == .active { session.cameForward(org) }
            }
    }
}

/// The org's apps, by the room the window has (`PhoneLayout`): in a compact width a tab bar
/// of them; with more, each filling the window with the switcher at its sidebar's foot. Each
/// app's sheets and alerts are the shell's, so that its screens can be shown over Search's
/// results as well as in its own (decision 0153).
struct PhoneShell: View {
    @Environment(Org.self) private var org
    @Environment(\.horizontalSizeClass) private var size
    @SceneStorage("app") private var kept = ScribantApp.home
    @State private var apps = PhoneApps(app: .home)
    /// The window's width. Until it is measured, an iPad is taken to have room for its columns,
    /// as it has with the screen to itself.
    @State private var width = CGFloat.greatestFiniteMagnitude
    @State private var fade = AppFade()

    private var layout: PhoneLayout { .of(size: size, width: width) }

    /// What the window may show: the apps, and with a sidebar Search beside them, and Admin
    /// for who holds an org role. Until the org's directory has said what the person holds,
    /// Admin may be what the window showed last: it shows nothing of the org to anyone else.
    private var shown: [ScribantApp] {
        guard layout.sidebar else { return PhoneApps.order }
        let known = !org.names.orgName.isEmpty
        return (known ? AdminRules.apps(PhoneApps.order, for: org.names.orgRoles) : PhoneApps.order + [.admin]) + [.search]
    }

    var body: some View {
        @Bindable var apps = apps
        Group {
            if layout.sidebar {
                AppScreen(app: apps.app)
            } else {
                TabView(selection: $apps.app) {
                    ForEach(PhoneApps.order) { app in
                        Tab(app.title, systemImage: app.symbol, value: app) {
                            AppScreen(app: app)
                        }
                        .badge(badge(of: app))
                    }
                }
            }
        }
        .environment(\.phoneLayout, layout)
        .background(FindsWindow(fade: fade))
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .modifier(PhoneChatHost())
        .modifier(PhoneMailHost())
        .modifier(PhoneIssuesHost())
        .modifier(PhoneDocsHost())
        .modifier(PhoneSearchHost())
        .modifier(PhoneAdminHost())
        .modifier(PhoneOpensOrgLinks(org: org, apps: apps))
        .sheet(isPresented: $apps.settings) {
            PhoneSettings()
        }
        .environment(apps)
        .focusedSceneValue(\.phoneApps, apps)
        .focusedSceneValue(\.phoneOrgRoles, org.names.orgRoles)
        .onAppear {
            apps.stacked = !layout.sidebar
            apps.app = shown.contains(kept) ? kept : .home
            fadeBetweenApps()
        }
        // The window narrowed to the tab bar, as the iPhone Duo closing: Search, which has no
        // tab, is Home's field there.
        .onChange(of: layout) { _, layout in
            apps.stacked = !layout.sidebar
            if !layout.sidebar, apps.app == .search { apps.search() }
            // Admin has no tab either: it goes over the tabs, and back beside the sidebar.
            apps.settleAdmin()
        }
        // Chat and Mail are read from the start, whichever app is shown: their tabs count what
        // waits there.
        .task {
            await org.start(.chat)
            await org.start(.mail)
        }
        .onChange(of: apps.app) { _, app in
            kept = app
            // An app shown in its own tab takes back what Search was showing of it.
            apps.takeBack(app)
        }
    }

    /// Beside a sidebar, changing apps is a cross-fade; the tab bar changes them as the system
    /// does.
    private func fadeBetweenApps() {
        apps.leavingApp = { [weak apps, fade] in
            if apps?.stacked == false { fade.begin() }
        }
    }

    /// What a tab counts: in Chat, what waits there; in Mail, the Inbox's unread mail.
    private func badge(of app: ScribantApp) -> Int {
        switch app {
        case .chat: org.chat.waiting
        case .mail: org.mail.navigation.own?.unread ?? 0
        default: 0
        }
    }
}

/// Makes the links in the org's apps lead into it, as on the Mac: one that names a
/// conversation or a message shows it in Chat, and one that names a file shows the file. A
/// notification tapped opens what it is about the same way. Any other link goes to the system.
private struct PhoneOpensOrgLinks: ViewModifier {
    let org: Org
    let apps: PhoneApps
    @State private var looking: URL?
    /// What could not be opened.
    @State private var trouble: String?

    func body(content: Content) -> some View {
        content
            .environment(\.openURL, OpenURLAction { url in
                guard let object = OrgLinks.object(url.absoluteString) else { return .systemAction }
                Task { await open(object) }
                return .handled
            })
            .environment(\.phoneShow, PhoneShow(
                object: { object in Task { await open(object) } },
                mail: { conversation, mailbox in
                    Task {
                        await org.start(.mail)
                        org.mail.show(conversation: conversation, in: mailbox)
                        apps.app = .mail
                    }
                }
            ))
            .task {
                org.notifications.opensWith { object in await open(object) }
            }
            .quickLookPreview($looking)
            .alert("That Could Not Be Opened", isPresented: Binding(get: { trouble != nil }, set: { if !$0 { trouble = nil } })) {
                Button("OK", role: .cancel) {}
            } message: {
                Text(verbatim: trouble ?? "")
            }
    }

    private func open(_ object: String) async {
        switch await OrgOpener(org: org).show(object) {
        case .app(let app):
            apps.app = app
        case .file(let url): looking = url
        case .not(let why): trouble = why
        }
    }
}

/// Changing apps beside a sidebar is a cross-fade: the app chosen is shown at once, under a
/// picture of the window as it was, which fades away.
///
/// The app is not faded itself. Changed in an animation, each part of the new app faded in by
/// itself, its sidebar's colour over the white under it, while the app before it faded out,
/// and the window flashed white (Aaron, 2026-12-23); and an app's columns, with their glass,
/// show pale at any opacity but all. A picture is flat, and fades as it should.
@MainActor
final class AppFade {
    /// The window the apps are in, once it is found.
    fileprivate weak var window: UIWindow?
    private weak var fading: UIView?

    /// Called while the app that is being left is still on the screen.
    func begin() {
        guard let window, let picture = window.snapshotView(afterScreenUpdates: false) else { return }
        // An app chosen while another fades: the picture of the one before goes.
        fading?.removeFromSuperview()
        picture.isUserInteractionEnabled = false
        picture.frame = window.bounds
        window.addSubview(picture)
        fading = picture
        // Once the app chosen is under it: begun now, in the change itself, the fade would be
        // over before it is seen.
        DispatchQueue.main.async {
            UIView.animate(withDuration: 0.22, delay: 0, options: .curveEaseInOut) {
                picture.alpha = 0
            } completion: { _ in
                picture.removeFromSuperview()
            }
        }
    }
}

/// Tells the fade which window the apps are in. Its view may be made again; the window stays.
private struct FindsWindow: UIViewRepresentable {
    let fade: AppFade

    func makeUIView(context: Context) -> Finder {
        let view = Finder()
        view.isUserInteractionEnabled = false
        view.fade = fade
        return view
    }

    func updateUIView(_ view: Finder, context: Context) {
        view.fade = fade
    }

    final class Finder: UIView {
        var fade: AppFade?

        override func didMoveToWindow() {
            super.didMoveToWindow()
            if let window { fade?.window = window }
        }
    }
}

/// One app of the org's.
private struct AppScreen: View {
    let app: ScribantApp
    @Environment(Org.self) private var org

    var body: some View {
        switch app {
        case .home:
            PhoneHome()
                .task {
                    await org.start(.home)
                    await org.start(.search)
                }
        case .chat:
            PhoneChat()
                .task { await org.start(.chat) }
        case .mail:
            PhoneMail()
                .task { await org.start(.mail) }
        case .issues:
            PhoneIssues()
                .task { await org.start(.issues) }
        case .docs:
            PhoneDocs()
                .task { await org.start(.docs) }
        case .search:
            PhoneSearch()
                .task { await org.start(.search) }
        case .admin:
            // Beside a sidebar. Under the tab bar it has no tab, and opens over the tabs
            // (`PhoneAdminHost`).
            PhoneAdmin()
                .task { await org.start(.admin) }
        }
    }
}
#endif
