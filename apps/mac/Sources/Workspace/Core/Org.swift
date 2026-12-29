#if os(macOS)
import AppKit
#else
import UIKit
#endif
import SwiftUI
import Observation

/// One org on this Mac: its account, the core as it sees it, and each app's model of it. Each
/// of the app's windows shows one org's, which it is opened for (spec 9.4): the Go menu holds
/// a submenu for each org, with its apps.
@Observable
final class Org: Identifiable {
    /// The account's id, which windows are opened with.
    let id: String
    /// The account, as the core last said: its connection, and what waits to be sent.
    private(set) var account: Account
    /// The core, its requests about this org's account.
    let core: Core
    /// Who the org's people, groups, mailboxes and outside contacts are.
    let names = Names()
    /// The pictures shown in this org's windows, read once each.
    let pictures = Pictures()
    /// The org's alerts and its part of the Dock's count.
    let notifications: NotificationsModel
    let chat = ChatModel()
    let mail = MailModel()
    let issues = IssuesModel()
    let home = HomeModel()
    let docs = DocsModel()
    let search = SearchModel()
    let admin = AdminModel()

    init(account: Account, core: Core, notifications: NotificationsModel) {
        id = account.id
        self.account = account
        self.core = core
        self.notifications = notifications
    }

    /// The org's name: the directory's, once it has come, which follows a rename.
    var name: String {
        names.orgName.isEmpty ? account.orgName : names.orgName
    }

    /// The org's colour, the same on every member's devices (decision 0044).
    var colour: Color {
        OrgRules.colour(fingerprint: account.orgFingerprint)
    }

    /// Whether this Mac waits to be approved for the org, of which it holds nothing yet.
    var waiting: Bool { account.waiting }

    /// Whether the person has Admin in this org: they hold an org role (spec 10.1). Nobody
    /// else has a way into it.
    var hasAdmin: Bool { !AdminRules.areas(for: names.orgRoles).isEmpty }

    /// Starts what every window of the org needs: its directory, its pictures and its alerts.
    /// Not while this Mac waits to be approved: there is nothing of the org to read.
    func start() async {
        guard !waiting else { return }
        pictures.use(core)
        await names.use(core)
        await notifications.use(core, account, names: names)
    }

    /// The account changed: its connection, or what waits to be sent.
    func took(_ account: Account) {
        guard account.id == id else { return }
        let waited = waiting
        self.account = account
        // Approved: what was not started while it waited starts now.
        if waited, !waiting { Task { await start() } }
    }

    /// The org has left this Mac: everything stops, and its windows show nothing.
    func stop() async {
        pictures.use(nil)
        await notifications.use(nil, nil, names: names)
        await chat.use(nil, nil)
        await mail.use(nil, nil, names: names)
        await issues.use(nil, nil, names: names, pictures: pictures)
        await home.use(nil, nil, names: names)
        await docs.use(nil, nil, names: names, pictures: pictures)
        await search.use(nil, nil)
        await admin.use(nil, nil, names: names)
        await names.use(nil)
    }
}

/// What is said of an org, and how its look is chosen, without the core: tested on their own.
enum OrgRules {
    /// The glyph colours, in the order the other apps pick from (`GLYPH_COLORS` in
    /// `@scribant/tokens`): slate, teal, blue, violet, orange, pink, green and amber.
    static let colours: [UInt32] = [0x3F4A56, 0x0F7F74, 0x2F67D8, 0x6B4FD8, 0xC2491B, 0xC42466, 0x1E7A3C, 0x8A5A00]

    /// Which of the colours is an org's: picked by the first 32 bits of its key's fingerprint,
    /// as the other apps pick it, so that every member sees the same (decision 0044).
    static func colourIndex(fingerprint: String) -> Int {
        guard let lead = UInt32(fingerprint.prefix(8), radix: 16) else { return 0 }
        return Int(lead % UInt32(colours.count))
    }

    static func colour(fingerprint: String) -> Color {
        Color(hex: colours[colourIndex(fingerprint: fingerprint)])
    }

    /// The org's initials, for its mark: the first letters of its first two words.
    static func initials(of name: String) -> String {
        name.split(whereSeparator: \.isWhitespace).prefix(2).compactMap { $0.first.map(String.init) }.joined().uppercased()
    }

    /// How the org is doing, when there is something to say: its connection if it is not
    /// live, then the changes waiting to be sent (decision 0044). Nil while all is well.
    static func status(of account: Account) -> String? {
        switch account.connection.kind {
        case "offline":
            let waiting = account.pending > 0 ? " · " + waitingToSend(account.pending) : ""
            return String(localized: "Offline") + waiting
        case "connecting":
            return String(localized: "Connecting…")
        case "catchingUp":
            return String(localized: "Catching up…")
        case "waitingForApproval":
            return String(localized: "Waiting for approval")
        case "orgKeyMismatch":
            return String(localized: "Its key has changed: not connecting")
        case "signInRefused":
            return ThisDevice.says(mac: String(localized: "This Mac’s sign-in was refused"), pad: String(localized: "This iPad’s sign-in was refused"), phone: String(localized: "This iPhone’s sign-in was refused"))
        default:
            return account.pending > 0 ? waitingToSend(account.pending) : nil
        }
    }

    static func waitingToSend(_ count: Int) -> String {
        String(localized: "\(count) changes waiting to send")
    }

    /// Whether the org cannot be reached now: offline, or refused.
    static func unreachable(_ account: Account) -> Bool {
        ["offline", "orgKeyMismatch", "signInRefused"].contains(account.connection.kind)
    }

    /// A window's name in the Window menu: its title, then its org, once there is more than
    /// one org to tell apart.
    static func windowName(_ title: String, org: String, orgs: Int) -> String {
        guard orgs > 1, !org.isEmpty else { return title }
        return title.isEmpty ? org : "\(title) — \(org)"
    }
}

#if os(macOS)
extension OrgRules {
    /// An org's mark as a picture, for menus and alerts, which draw pictures and not views.
    static func markImage(name: String, fingerprint: String, size: CGFloat = 16) -> NSImage {
        let colour = NSColor(Color(hex: colours[colourIndex(fingerprint: fingerprint)]))
        let initials = initials(of: name) as NSString
        let image = NSImage(size: NSSize(width: size, height: size), flipped: false) { rect in
            colour.setFill()
            NSBezierPath(roundedRect: rect, xRadius: size * 0.28, yRadius: size * 0.28).fill()
            let attributes: [NSAttributedString.Key: Any] = [
                .font: NSFont.systemFont(ofSize: size * 0.42, weight: .bold),
                .foregroundColor: NSColor.white,
            ]
            let drawn = initials.size(withAttributes: attributes)
            initials.draw(at: NSPoint(x: rect.midX - drawn.width / 2, y: rect.midY - drawn.height / 2), withAttributes: attributes)
            return true
        }
        image.isTemplate = false
        image.accessibilityDescription = name
        return image
    }
}
#endif

/// An org's mark: its initials on its colour.
struct OrgMark: View {
    let org: Org
    var size: CGFloat = 16

    var body: some View {
        RoundedRectangle(cornerRadius: size * 0.28, style: .continuous)
            .fill(org.colour.gradient)
            .frame(width: size, height: size)
            .overlay {
                Text(OrgRules.initials(of: org.name))
                    .font(.system(size: size * 0.42, weight: .bold, design: .rounded))
                    .foregroundStyle(.white)
            }
            .accessibilityHidden(true)
    }
}

/// Which org an item is in, where several orgs' items are shown together.
struct OrgBadge: View {
    let org: Org

    var body: some View {
        HStack(spacing: 4) {
            Circle().fill(org.colour).frame(width: 7, height: 7)
            Text(org.name).font(.system(size: 11.5, weight: .medium))
        }
        .foregroundStyle(.secondary)
        .fixedSize()
        .accessibilityElement(children: .combine)
    }
}

extension EnvironmentValues {
    /// The org the window shows.
    @Entry var org: Org?
}

extension FocusedValues {
    /// The org of the window in front, which the Go menu's ⌘1 to ⌘5 open the apps of.
    @Entry var org: Org?
}

extension Org {
    /// Starts an app's model of the org, or tells it the account has changed: what the app's
    /// windows show. Not while this Mac waits to be approved.
    func start(_ app: ScribantApp) async {
        guard !waiting else { return }
        switch app {
        case .home: await home.use(core, account, names: names)
        case .chat: await chat.use(core, account, pictures: pictures)
        case .mail: await mail.use(core, account, names: names)
        case .issues: await issues.use(core, account, names: names, pictures: pictures)
        case .docs: await docs.use(core, account, names: names, pictures: pictures)
        case .search: await search.use(core, account)
        case .admin: await admin.use(core, account, names: names)
        }
    }
}
