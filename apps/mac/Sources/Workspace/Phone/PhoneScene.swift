#if os(iOS)
import SwiftUI
import UIKit

/// The app on an iPhone or iPad (decision 0186): a window of one org's apps. On the iPhone a
/// tab bar holds them; on the iPad each app fills the window, as a Mac window does, and they
/// are switched at the foot of its sidebar or from the Go menu. An iPad's windows share one
/// session: the core, and the orgs.
public struct PhoneScene: Scene {
    @State private var session = Session()

    public init() {}

    public var body: some Scene {
        WindowGroup {
            PhoneRoot()
                .environment(session)
                .tint(Brand.tint)
        }
        .commands { PhoneCommands() }
    }
}

/// The app's delegate. The notification centre is told who its delegate is before the app
/// has launched, so that a tap on an alert that launched it is heard (decision 0048). Apple's
/// push token comes to it (decision 0144).
public final class PhoneDelegate: NSObject, UIApplicationDelegate {
    public func application(_ application: UIApplication, willFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        SystemAlerts.shared?.attach()
        return true
    }

    public func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data) {
        PhonePush.shared.registered(deviceToken)
    }

    public func application(_ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: any Error) {
        PhonePush.shared.failed(error)
    }
}

/// The Go menu, in the iPad's menu bar, as on the Mac: ⌘1 to ⌘5 for the apps of the org in
/// the window in front, ⌘6 for Admin where the person holds an org role in it, and ⌥⌘F for
/// Search; and Settings, in the app's menu, with ⌘,.
struct PhoneCommands: Commands {
    @FocusedValue(\.phoneApps) private var apps
    /// The org roles the person holds in the org of the window in front.
    @FocusedValue(\.phoneOrgRoles) private var roles

    var body: some Commands {
        CommandGroup(replacing: .appSettings) {
            Button("Settings…") { apps?.settings = true }
                .keyboardShortcut(",", modifiers: .command)
                .disabled(apps == nil)
        }
        CommandMenu("Go") {
            ForEach(Array(AdminRules.apps(PhoneApps.order, for: roles ?? []).enumerated()), id: \.element) { index, app in
                Button(app.title) { apps?.show(app) }
                    .keyboardShortcut(KeyEquivalent(Character("\(index + 1)")), modifiers: .command)
                    .disabled(apps == nil)
            }
            Divider()
            Button("Search") { apps?.search() }
                .keyboardShortcut("f", modifiers: [.command, .option])
                .disabled(apps == nil)
        }
    }
}

/// Which app a window shows, what is over it, and what Search has pushed: what the tab bar,
/// the iPad's switcher, the Go menu and Search share.
@Observable
final class PhoneApps {
    /// The apps in the Mac's order: the iPhone's tabs. Search is not among them: on the iPhone
    /// it is Home's field, and on the iPad it stands beside them, at the switcher's end. Nor is
    /// Admin, which only who holds an org role has: the iPad's switcher and the Go menu add it
    /// for them (`AdminRules.apps`), and on the iPhone it opens over the tabs.
    static let order: [ScribantApp] = [.home, .chat, .mail, .docs, .issues]

    var app: ScribantApp {
        willSet { if newValue != app { leavingApp?() } }
    }
    /// Called as the app is about to change, while the one shown is still on the screen: beside
    /// a sidebar, the shell keeps a picture of it to fade from.
    @ObservationIgnored var leavingApp: (() -> Void)?
    /// Settings, in a sheet over the apps.
    var settings = false
    /// Admin, over the tabs: the tab bar holds five apps, so it opens from the shield in Home's
    /// bar (spec 10.1).
    var admin = false
    /// Admin was shown beside a sidebar when the window narrowed to the tab bar: over the tabs,
    /// it opens where it was.
    var adminCarried = false
    /// On the iPhone, Home's search field is in use: the Go menu's Search puts the person there.
    var searching = false
    /// What is pushed in Search: the results, and over them a result's screens.
    var searchPath: [SearchRoute] = []
    /// The app whose screens show a result over Search's results (decision 0153). Its own tab
    /// leaves them to Search meanwhile, and takes them back once it is shown.
    var lent: ScribantApp?

    init(app: ScribantApp) {
        self.app = app
    }

    /// Whether the window shows the tab bar, one screen at a time: the shell says.
    var stacked = true
    /// What Docs has open over its folder: an item's page, a document, a text file. Kept here,
    /// since the shell makes each app anew between the tab bar and a sidebar, as the iPhone Duo
    /// closes or opens, and what was open stays open.
    var docsOver: [DocsRoute] = []
    /// The places that lead to the one Docs shows, a folder opened from a folder over it: kept
    /// here as what is open over them is.
    var docsPlaces: [DocsPlace] = []

    /// Shows an app: Admin, which has no tab, over the tabs where the window has the tab bar.
    func show(_ shown: ScribantApp) {
        if shown == .admin, stacked {
            admin = true
        } else {
            app = shown
        }
    }

    /// The window's room changed, which the shell has said in `stacked`: Admin goes over the
    /// tabs as a sidebar gives way to them, and beside the sidebar as it comes back.
    func settleAdmin() {
        if stacked, app == .admin {
            app = .home
            adminCarried = true
            admin = true
        } else if !stacked, admin {
            admin = false
            app = .admin
        }
    }

    /// Goes to Search: beside the apps where they have a sidebar, and under the tab bar Home's
    /// field.
    func search() {
        if stacked {
            app = .home
            searching = true
        } else {
            app = .search
        }
    }

    /// The app is shown again in its tab: what Search was showing of it goes back to it, as
    /// it is.
    func takeBack(_ shown: ScribantApp) {
        guard lent == shown else { return }
        lent = nil
        searchPath.removeAll { $0.app != nil }
    }
}

extension FocusedValues {
    /// The apps of the window in front, for the Go menu.
    @Entry var phoneApps: PhoneApps?
    /// The org roles the person holds in the org of the window in front: whether the Go menu
    /// has Admin.
    @Entry var phoneOrgRoles: [String]?
}

/// Shows something of the org's in the app it belongs to, from another app: an object by its
/// id, as a link to it is opened, or a conversation in Mail.
struct PhoneShow {
    var object: (String) -> Void = { _ in }
    var mail: (_ conversation: String, _ mailbox: String?) -> Void = { _, _ in }
}

extension EnvironmentValues {
    /// Shows another of this device's orgs in the window.
    @Entry var chooseOrg = ChooseOrg()
    /// Shows something of the org's in its app.
    @Entry var phoneShow = PhoneShow()
    /// Joins one more org.
    @Entry var addOrg = AddOrg()
}

/// Shows another of this device's orgs in the window.
struct ChooseOrg {
    var choose: (Org) -> Void = { _ in }

    func callAsFunction(_ org: Org) {
        choose(org)
    }
}

/// Joins one more org.
struct AddOrg {
    var add: () -> Void = {}

    func callAsFunction() {
        add()
    }
}
#endif
