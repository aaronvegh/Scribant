#if os(iOS)
import SwiftUI

/// Home on the iPhone and iPad (mocked in spikes/6-native-mac/iOS, approved by Aaron on
/// 2026-12-22), as the Mac's Home window: the day's greeting, what needs the person, then
/// their lists (spec 8.6, decision 0078). On the iPhone, its tab: one column of paper, the
/// person's mark in the bar, which opens Settings, the shield that opens Admin for who holds
/// an org role, and the field that searches everything over it, since the tab bar has no
/// room for Search beside the five apps. While the field is in use it shows the filters and
/// the saved and recent searches, and Return pushes the results (0152). With a sidebar, it lists Home's parts, with the apps' switcher at its foot: one
/// chosen is the only part the page shows, and Everything shows them all (Aaron, 2026-12-22).
/// The page beside it has the cards in a row and the lists in two columns where it has the
/// room, and one column where it has not. Anything chosen opens in its app (0152).
struct PhoneHome: View {
    @Environment(SearchModel.self) private var search
    @Environment(PhoneApps.self) private var apps
    @Environment(Org.self) private var org
    @Environment(\.phoneLayout) private var layout
    /// The part of Home the page shows alone; none shows everything.
    @State private var part: String?

    var body: some View {
        @Bindable var search = search
        @Bindable var apps = apps
        if layout == .stack {
            NavigationStack(path: $apps.searchPath) {
                HomeOrSearch()
                    .modifier(PhoneLentScreens(path: $apps.searchPath))
                    .toolbar {
                        // Only for who holds an org role: Admin, which has no tab, with what
                        // waits in it (spec 10.1).
                        if org.hasAdmin {
                            ToolbarItem(placement: .topBarLeading) { PhoneAdminShield() }
                        }
                        ToolbarItem(placement: .topBarTrailing) { PhoneYou() }
                    }
            }
            .searchable(text: $search.query.text, isPresented: $apps.searching, placement: .navigationBarDrawer(displayMode: .always), prompt: Text("Search Chat, Mail, Docs and Issues"))
            .onSubmit(of: .search) {
                search.remember()
                apps.showResults()
            }
        } else {
            NavigationSplitView {
                PhoneHomeParts(selection: $part)
                    .toolbar { ToolbarItem(placement: .topBarTrailing) { PhoneYou() } }
                    .navigationSplitViewColumnWidth(min: 260, ideal: layout == .wide ? 290 : 300, max: layout == .wide ? 320 : 340)
            } detail: {
                NavigationStack {
                    PhoneHomePage(beside: true, part: part)
                }
            }
            .navigationSplitViewStyle(.balanced)
        }
    }
}

/// The person's mark, as Apple's own apps put the account in the bar: it opens Settings.
struct PhoneYou: View {
    @Environment(Org.self) private var org
    @Environment(PhoneApps.self) private var apps

    var body: some View {
        Button { apps.settings = true } label: {
            Avatar(id: org.account.user, name: org.account.userName, size: 30)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Settings")
    }
}

/// Home, or the search's first screen while its field is in use.
private struct HomeOrSearch: View {
    @Environment(\.isSearching) private var searching

    var body: some View {
        if searching {
            PhoneSearchStart()
        } else {
            PhoneHomePage(beside: false, part: nil)
        }
    }
}

/// What Home shows: this window's org, or every org together (spec 9.4), as on the Mac.
@MainActor
struct HomeShown {
    let session: Session
    let org: Org
    let everyOrg: Bool

    var together: Bool { everyOrg && session.entered.count > 1 }

    var orgs: [Org] { together ? session.entered : [org] }

    var needs: [HomeTogether.Shown] {
        together ? HomeTogether.needs(sources) : org.home.needs.map { HomeTogether.Shown(org: org.id, item: $0) }
    }

    var lists: [(list: HomeList, items: [HomeTogether.Shown])] {
        together
            ? HomeTogether.lists(sources)
            : org.home.lists.map { ($0.list, $0.items.map { HomeTogether.Shown(org: org.id, item: $0) }) }
    }

    var loaded: Bool { orgs.allSatisfy(\.home.loaded) }

    private var sources: [HomeTogether.Source] {
        orgs.map { HomeTogether.Source(org: $0.id, overview: $0.home.overview, names: $0.home.names, me: $0.home.account) }
    }

    static let needsID = "needs"

    static func symbol(of list: HomeList) -> String {
        switch list {
        case .unread: "circle.inset.filled"
        case .waitingOnMe: "hourglass"
        case .tickets: "ticket"
        case .issues: "ladybug"
        case .waitingOnOthers: "person.2.wave.2"
        case .documents: "doc.text"
        case .starred: "star"
        }
    }
}

/// Opens something on Home in its app's tab, in its org's window (0152).
struct HomeOpener {
    var open: (HomeTogether.Shown) -> Void = { _ in }

    func callAsFunction(_ shown: HomeTogether.Shown) {
        open(shown)
    }
}

/// Home's page: the greeting and the gold rule, Needs you, then the lists; or, with a part chosen
/// in the sidebar, that part alone.
private struct PhoneHomePage: View {
    /// Beside a sidebar, which names the app and the org; otherwise the page's top does.
    let beside: Bool
    /// The part shown alone: Needs you, or one of the lists.
    let part: String?
    /// The page's width: with room, the cards are in a row and the lists in two columns.
    @State private var width: CGFloat = 0

    private var columns: Int { beside && width >= Self.twoColumns ? 2 : 1 }

    /// The width from which two columns of lists are each as wide as an iPhone's one.
    private static let twoColumns: CGFloat = 760
    @Environment(Session.self) private var session
    @Environment(Org.self) private var org
    @Environment(PhoneApps.self) private var apps
    @Environment(\.chooseOrg) private var chooseOrg
    @SceneStorage("app") private var kept = ScribantApp.home
    @AppStorage("home.everyOrg") private var everyOrg = false

    private var shown: HomeShown {
        HomeShown(session: session, org: org, everyOrg: everyOrg)
    }

    var body: some View {
        let shown = shown
        ScrollView {
            // Lazy, each list's rows too: a busy person's lists are hundreds of rows, and built
            // all at once they made the page slow to scroll (Aaron, 2026-12-22).
            LazyVStack(alignment: .leading, spacing: 0) {
                PhoneHomeTop(shown: shown, beside: beside, roomy: columns == 2)
                ForEach(shown.orgs) { one in
                    if let failure = one.home.failure, !one.home.loaded {
                        ContentUnavailableView(
                            shown.together ? "Home Could Not Be Shown for \(one.name)" : "Home Could Not Be Shown",
                            systemImage: "exclamationmark.triangle", description: Text(verbatim: failure)
                        )
                        .padding(.top, Self.gap)
                    }
                }
                let needs = part == nil || part == HomeShown.needsID ? shown.needs : []
                if !needs.isEmpty {
                    Group {
                        if columns == 1 {
                            VStack(spacing: 12) {
                                ForEach(needs) { card($0, shown: shown, roomy: false) }
                            }
                        } else {
                            HStack(alignment: .top, spacing: 16) {
                                ForEach(needs) { card($0, shown: shown, roomy: true) }
                            }
                        }
                    }
                    .accessibilityElement(children: .contain)
                    .accessibilityLabel("Needs you")
                    .padding(.top, Self.gap)
                }
                let lists = shown.lists.filter { part == nil || part == $0.list.rawValue }
                if columns == 1 || lists.count == 1 {
                    ForEach(lists, id: \.list) { entry in
                        listCard(entry, shown: shown)
                    }
                } else {
                    HStack(alignment: .top, spacing: 20) {
                        column(lists, from: 0, shown: shown)
                        column(lists, from: 1, shown: shown)
                    }
                }
            }
            .foregroundStyle(Brand.text)
            .padding(.horizontal, columns == 1 ? 16 : 32)
            .padding(.top, beside ? 12 : 0)
            .padding(.bottom, 32)
            .frame(maxWidth: 1100, alignment: .leading)
            .frame(maxWidth: .infinity)
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .background(Brand.paper)
        .navigationTitle("Home")
        .toolbarTitleDisplayMode(.inline)
        .toolbar { ToolbarItem(placement: .principal) { Color.clear.frame(width: 1, height: 1) } }
        // Every org's Home is read while they are shown together.
        .task(id: shown.together ? session.entered.map(\.id) : []) {
            guard shown.together else { return }
            for one in session.entered { await one.start(.home) }
        }
        .environment(\.homeOpener, HomeOpener(open: open))
    }

    private func card(_ need: HomeTogether.Shown, shown: HomeShown, roomy: Bool) -> some View {
        PhoneNeedCard(item: need.item, org: shown.together ? session.org(need.org) : nil, roomy: roomy) { open(need) }
    }

    private func listCard(_ entry: (list: HomeList, items: [HomeTogether.Shown]), shown: HomeShown) -> some View {
        PhoneHomeListCard(list: entry.list, items: entry.items, orgs: shown.together ? session.entered : [])
    }

    /// Every other list, so that two columns hold them in their order.
    private func column(_ lists: [(list: HomeList, items: [HomeTogether.Shown])], from first: Int, shown: HomeShown) -> some View {
        LazyVStack(alignment: .leading, spacing: 0) {
            ForEach(Array(lists.enumerated()).filter { $0.offset % 2 == first }.map(\.element), id: \.list) { entry in
                listCard(entry, shown: shown)
            }
        }
        .frame(maxWidth: .infinity, alignment: .top)
    }

    /// The room between the page's parts.
    fileprivate static let gap: CGFloat = 28

    /// Opens an item in its app's tab, in its org's window: another org's is shown in the
    /// window, at that app.
    private func open(_ shown: HomeTogether.Shown) {
        guard let target = session.org(shown.org) else { return }
        Task {
            let app: ScribantApp
            switch shown.item.target {
            case .conversation(let id):
                await target.start(.chat)
                target.chat.closeSaved()
                target.chat.selection = id
                app = .chat
            case .mail(let conversation, let mailbox):
                await target.start(.mail)
                target.mail.show(conversation: conversation, in: mailbox)
                app = .mail
            case .issue(let issue):
                await target.start(.issues)
                target.issues.reveal(issue)
                app = .issues
            case .document(let item):
                await target.start(.docs)
                // A document opens to be written in; a file is shown where it is.
                if item.kind == "doc" {
                    target.docs.opening = item.id
                } else {
                    target.docs.reveal(item.id, in: item.parent)
                }
                app = .docs
            }
            if target.id == org.id {
                apps.app = app
            } else {
                kept = app
                chooseOrg(target)
            }
        }
    }
}

extension EnvironmentValues {
    @Entry var homeOpener = HomeOpener()
}

/// The page's top: on the iPhone, the app's mark and the org, a menu of the orgs with Every
/// Org; on the iPad, whose sidebar names them, the day. Then the greeting, how much needs the
/// person, and the gold rule.
private struct PhoneHomeTop: View {
    let shown: HomeShown
    /// Beside a sidebar, which names the app and the org.
    let beside: Bool
    /// With room for the greeting at its largest.
    let roomy: Bool
    @Environment(Org.self) private var org

    var body: some View {
        // The greeting follows the time of day while the page stays open.
        TimelineView(.everyMinute) { time in
            VStack(alignment: .leading, spacing: 10) {
                if !beside {
                    HStack(spacing: 10) {
                        AppGlyph(app: .home, size: 30)
                        Text("Home")
                            .font(.heading(20))
                            .accessibilityAddTraits(.isHeader)
                        PhoneOrgMenu(home: true) {
                            HStack(spacing: 4) {
                                Text(verbatim: shown.together ? String(localized: "Every Org") : org.name)
                                    .lineLimit(1)
                                Image(systemName: "chevron.down")
                                    .font(.system(size: 10, weight: .bold))
                                    .accessibilityHidden(true)
                            }
                            .font(.system(size: 15))
                            .foregroundStyle(.secondary)
                        }
                    }
                } else {
                    Text(verbatim: shown.together
                        ? "\(String(localized: "Every Org")) · \(time.date.formatted(.dateTime.weekday(.wide).month(.wide).day()))"
                        : time.date.formatted(.dateTime.weekday(.wide).month(.wide).day()))
                        .font(.system(size: 15, weight: .medium))
                        .foregroundStyle(.secondary)
                }
                DemoLine(account: org.account)
                Text(verbatim: HomeWords.greeting(at: time.date, name: org.home.account?.userName ?? org.account.userName))
                    .font(.heading(roomy ? 44 : 34))
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.top, 6)
                    .accessibilityAddTraits(.isHeader)
                Text(verbatim: HomeWords.summary(needs: shown.needs.count, loaded: shown.loaded))
                    .font(.system(size: 17))
                    .foregroundStyle(.secondary)
                GoldRule().padding(.top, 4)
            }
        }
    }
}

/// The org's menu: this device's orgs, Every Org on Home once there are two, joining one more,
/// and Settings. Atop Home on the iPhone, and under every app's name in its list.
struct PhoneOrgMenu<Label: View>: View {
    /// Home's, with Every Org.
    var home = false
    @ViewBuilder let label: Label
    @Environment(Session.self) private var session
    @Environment(Org.self) private var org
    @Environment(PhoneApps.self) private var apps
    @Environment(\.chooseOrg) private var chooseOrg
    @Environment(\.addOrg) private var addOrg
    @AppStorage("home.everyOrg") private var everyOrg = false

    var body: some View {
        Menu {
            ForEach(session.orgs) { other in
                Button {
                    chooseOrg(other)
                } label: {
                    if other.id == org.id {
                        SwiftUI.Label(other.name, systemImage: "checkmark")
                    } else {
                        Text(other.name)
                    }
                }
            }
            if home, session.entered.count > 1 {
                Divider()
                Toggle(isOn: $everyOrg) {
                    SwiftUI.Label("Every Org", systemImage: "square.stack.3d.up")
                }
            }
            Divider()
            Button("Add Organisation…", systemImage: "plus") { addOrg() }
            Button("Settings…", systemImage: "gearshape") { apps.settings = true }
        } label: {
            label
        }
        .accessibilityLabel("Organisation, \(org.name)")
    }
}

/// Something that needs the person, as the Mac's card: what it is, and why it is here. On the
/// iPhone the whole card opens it; on the iPad, as on the Mac, its button names the app it
/// opens in.
private struct PhoneNeedCard: View {
    let item: HomeItem
    /// Its org, where every org's are shown together.
    let org: Org?
    let roomy: Bool
    let open: () -> Void

    var body: some View {
        if roomy {
            card
        } else {
            Button(action: open) { card.contentShape(Rectangle()) }
                .buttonStyle(.plain)
                .accessibilityElement(children: .combine)
                .accessibilityHint("Opens in \(item.app.title)")
        }
    }

    private var card: some View {
        VStack(alignment: .leading, spacing: roomy ? 10 : 6) {
            HStack(spacing: 12) {
                AppGlyph(app: item.app, size: roomy ? 34 : 30)
                Text(verbatim: item.title)
                    .font(.heading(roomy ? 21 : 19))
                    .lineLimit(2)
                Spacer(minLength: 0)
                if !roomy {
                    Image(systemName: "chevron.right")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundStyle(.tertiary)
                        .accessibilityHidden(true)
                }
            }
            if !item.detail.isEmpty {
                Text(verbatim: item.detail)
                    .font(.system(size: roomy ? 16 : 15))
                    .foregroundStyle(.secondary)
                    .lineLimit(2, reservesSpace: roomy)
                    .padding(.leading, roomy ? 0 : 42)
            }
            if let org {
                OrgBadge(org: org)
                    .padding(.leading, roomy ? 0 : 42)
            }
            if roomy {
                Spacer(minLength: 0)
                Button("Open \(item.app.title)", action: open)
                    .buttonStyle(.bordered)
                    .tint(Brand.tint)
                    .padding(.top, 4)
                    .accessibilityLabel("Open \(item.app.title): \(item.title)")
            }
        }
        .padding(roomy ? 18 : 14)
        .frame(maxWidth: .infinity, maxHeight: roomy ? .infinity : nil, alignment: .topLeading)
        .background(Brand.paperShade, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(Brand.line))
    }
}

/// One of the person's lists, as the Mac's: its rows on a card under a serif heading. The
/// heading and each row are views of their own for the page's lazy stack, so a row is made
/// only as it comes into sight; each draws its part of the card.
private struct PhoneHomeListCard: View {
    let list: HomeList
    let items: [HomeTogether.Shown]
    /// The orgs, where every org's items are shown together; each row names its own.
    let orgs: [Org]

    var body: some View {
        Text(verbatim: HomeWords.title(of: list))
            .font(.heading(22))
            .accessibilityAddTraits(.isHeader)
            .padding(.top, PhoneHomePage.gap)
            .padding(.bottom, 8)
        ForEach(Array(items.enumerated()), id: \.element.id) { index, shown in
            let first = index == 0
            let last = index == items.count - 1
            let card = UnevenRoundedRectangle(
                topLeadingRadius: first ? 16 : 0, bottomLeadingRadius: last ? 16 : 0,
                bottomTrailingRadius: last ? 16 : 0, topTrailingRadius: first ? 16 : 0, style: .continuous
            )
            PhoneHomeRow(shown: shown, org: orgs.first { $0.id == shown.org })
                .background(Brand.paperShade, in: card)
                // The card's edge: its sides beside every row, its top and foot at the ends.
                .overlay {
                    card.strokeBorder(Brand.line)
                        .padding(.top, first ? 0 : -2)
                        .padding(.bottom, last ? 0 : -2)
                }
                .overlay(alignment: .top) {
                    if !first { Divider().padding(.leading, 56).padding(.trailing, 1) }
                }
                .clipped()
        }
    }
}

private struct PhoneHomeRow: View {
    let shown: HomeTogether.Shown
    let org: Org?
    @Environment(\.homeOpener) private var open

    private var item: HomeItem { shown.item }

    var body: some View {
        Button { open(shown) } label: {
            HStack(alignment: .top, spacing: 12) {
                AppGlyph(app: item.app, size: 30)
                VStack(alignment: .leading, spacing: 2) {
                    HStack(alignment: .firstTextBaseline) {
                        Text(verbatim: item.title)
                            .font(.system(size: 17, weight: item.bold ? .semibold : .regular))
                            .lineLimit(1)
                        Spacer(minLength: 8)
                        if let at = item.at {
                            Text(verbatim: MailWords.short(at))
                                .font(.system(size: 14))
                                .foregroundStyle(.secondary)
                        }
                    }
                    HStack(spacing: 6) {
                        if let org { OrgBadge(org: org) }
                        if !item.detail.isEmpty {
                            Text(verbatim: item.detail)
                                .font(.system(size: 15))
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                    }
                }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 11)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .accessibilityHint("Opens in \(item.app.title)")
    }
}

/// Home's parts in the sidebar, in the org's colour: Everything, or one part for the page to
/// show alone.
private struct PhoneHomeParts: View {
    @Binding var selection: String?
    @Environment(Session.self) private var session
    @Environment(Org.self) private var org
    @AppStorage("home.everyOrg") private var everyOrg = false

    var body: some View {
        let shown = HomeShown(session: session, org: org, everyOrg: everyOrg)
        List {
            ListTop(app: .home)
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
                .listRowInsets(EdgeInsets(top: 4, leading: 20, bottom: 12, trailing: 20))
            entry(nil, String(localized: "Everything"), "square.grid.2x2", count: nil)
            let needs = shown.needs.count
            if needs > 0 {
                entry(HomeShown.needsID, String(localized: "Needs you"), "exclamationmark.bubble", count: needs)
            }
            ForEach(shown.lists, id: \.list) { entry in
                self.entry(entry.list.rawValue, HomeWords.title(of: entry.list), HomeShown.symbol(of: entry.list), count: entry.items.count)
            }
        }
        .listStyle(.plain)
        .modifier(SidebarLook())
        .safeAreaInset(edge: .bottom, spacing: 0) { AppSwitcher() }
        .toolbar(removing: .sidebarToggle)
        // A part that is no longer there, as the last of what needed the person, is not left
        // chosen with nothing to show.
        .onChange(of: shown.lists.map(\.list.rawValue) + (shown.needs.isEmpty ? [] : [HomeShown.needsID])) { _, parts in
            if let selection, !parts.contains(selection) { self.selection = nil }
        }
        .navigationTitle("Home")
        .toolbarTitleDisplayMode(.inline)
        .toolbar { ToolbarItem(placement: .principal) { Color.clear.frame(width: 1, height: 1) } }
    }

    private func entry(_ id: String?, _ title: String, _ symbol: String, count: Int?) -> some View {
        Button {
            selection = id
        } label: {
            HStack(spacing: 12) {
                Image(systemName: symbol)
                    .font(.system(size: 16))
                    .frame(width: 26)
                    .opacity(0.8)
                    .accessibilityHidden(true)
                Text(verbatim: title).font(.system(size: 17))
                Spacer(minLength: 4)
                if let count {
                    Text(verbatim: "\(count)")
                        .font(.system(size: 15))
                        .opacity(0.6)
                }
            }
            .foregroundStyle(Brand.cream)
            .padding(.vertical, 2)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selection == id ? .isSelected : [])
        .listRowBackground(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(.white.opacity(selection == id ? 0.2 : 0))
                .padding(.horizontal, 10)
        )
        .listRowSeparator(.hidden)
        .listRowInsets(EdgeInsets(top: 2, leading: 20, bottom: 2, trailing: 20))
    }
}
#endif
