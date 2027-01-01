#if os(iOS)
import SwiftUI

/// What is pushed over Admin's areas: an area's list or page, and what is chosen in it.
enum AdminRoute: Hashable {
    case area(AdminArea)
    case item(AdminArea)

    var isItem: Bool {
        if case .item = self { true } else { false }
    }
}

extension AdminArea {
    /// A page, with nothing to choose in it.
    var isPage: Bool { self == .gettingStarted || self == .policies || self == .health }
}

/// Chooses something in an area's list: it is what is shown beside the list, or pushed over it.
struct AdminChoose {
    var choose: (AdminArea, String) -> Void = { _, _ in }

    func callAsFunction(_ area: AdminArea, _ id: String) {
        choose(area, id)
    }
}

extension EnvironmentValues {
    @Entry var adminChoose = AdminChoose()
}

extension AdminModel {
    /// What is chosen in an area's list, by its id; nothing in a page.
    func chosen(in area: AdminArea) -> String? {
        switch area {
        case .people: peopleScope == .mailboxes ? mailbox : person
        case .devices: device
        case .spaces: space
        case .mailDomains: domain
        case .audit: entry.map { String($0) }
        case .emergency: request
        case .gettingStarted, .policies, .health: nil
        }
    }

    func choose(_ id: String?, in area: AdminArea) {
        switch area {
        case .people: if peopleScope == .mailboxes { mailbox = id } else { person = id }
        case .devices: device = id
        case .spaces: space = id
        case .mailDomains: domain = id
        case .audit: entry = id.flatMap { Int($0) }
        case .emergency: request = id
        case .gettingStarted, .policies, .health: break
        }
    }

    /// What an area's list shows, by id, in its order.
    func listed(in area: AdminArea) -> [String] {
        switch area {
        case .people: peopleScope == .mailboxes ? shownMailboxes.map(\.id) : shownPeople.map(\.id)
        case .devices: shownDevices.flatMap(\.devices).map(\.id)
        case .spaces: shownSpaces.map(\.id)
        case .mailDomains: shownDomains.map(\.id)
        case .audit: (entries ?? []).map { String($0.seq) }
        case .emergency: (shownRequests.now + shownRequests.history).map(\.id)
        case .gettingStarted, .policies, .health: []
        }
    }

    /// What is shown chosen beside a list, as on the Mac: what was chosen, while the list
    /// shows it, or the list's first.
    func shownChoice(in area: AdminArea) -> String? {
        let listed = listed(in: area)
        return chosen(in: area).flatMap { listed.contains($0) ? $0 : nil } ?? listed.first
    }

    /// Whether what is chosen in an area has gone from what the server says of it: someone's
    /// device once it is turned down, a domain once it is removed. Not while the area is
    /// unread.
    func chosenIsGone(from area: AdminArea) -> Bool {
        guard let id = chosen(in: area) else { return false }
        let held: Bool? = switch area {
        case .people: people.map { $0.contains { $0.id == id } }
        case .devices: devices.map { $0.contains { $0.id == id } }
        case .spaces: spaces.map { $0.contains { $0.id == id } }
        case .mailDomains: domains.map { $0.contains { $0.id == id } }
        case .audit: entries.map { $0.contains { String($0.seq) == id } }
        case .emergency: requests.map { $0.contains { $0.id == id } }
        case .gettingStarted, .policies, .health: nil
        }
        return held == false
    }
}

/// Admin on the iPhone and iPad (spec 10.1; mocked in spikes/6-native-mac/iOS, approved by
/// Aaron on 2026-12-24), as the Mac's window. On the iPad, an app among the others for who
/// holds an org role: its areas in the sidebar, each with what waits in it, an area's list,
/// and what is chosen; Policies, Health and Getting Started are pages. With less room, the
/// list fills the column beside the sidebar and what is chosen is pushed over it. On the
/// iPhone, whose tab bar holds five apps, it opens over them from the shield in Home's bar:
/// its areas, then an area's list, then what is chosen, each pushed over the one before.
/// Someone with no org role is shown nothing of it, however it came to be open.
struct PhoneAdmin: View {
    @Environment(AdminModel.self) private var model
    @Environment(Org.self) private var org
    @Environment(PhoneApps.self) private var apps
    @Environment(\.phoneLayout) private var layout
    /// Over the tabs, what closes Admin and goes back to them.
    var close: (() -> Void)?
    /// What a stack has pushed over the areas.
    @State private var stackPath: [AdminRoute] = []
    /// What the wide layout has pushed over an area's list.
    @State private var widePath: [AdminRoute] = []
    /// The layout the paths were last made right for.
    @State private var settled: PhoneLayout?
    /// What a screen showed is closed once it has gone.
    @State private var leaving = Leaving()

    /// What is pushed in the layout shown. Each layout's stack has a path of its own, as
    /// Issues' has.
    private var path: [AdminRoute] {
        get { layout == .stack ? stackPath : widePath }
        nonmutating set {
            if layout == .stack { stackPath = newValue } else { widePath = newValue }
        }
    }

    /// What is chosen in the area that is shown.
    private var selection: String? {
        model.area.flatMap { model.chosen(in: $0) }
    }

    /// What a stack holds under what is chosen: the area's list, which the wide layout has as
    /// the column's own.
    private func under(_ area: AdminArea) -> [AdminRoute] {
        layout == .stack ? [.area(area)] : []
    }

    var body: some View {
        Group {
            if model.areas.isEmpty {
                alone { none }
            } else if let failure = model.failure, !model.loaded {
                alone {
                    ContentUnavailableView {
                        Label("Admin Could Not Be Shown", systemImage: "exclamationmark.triangle")
                    } description: {
                        Text(verbatim: failure)
                    } actions: {
                        Button("Try Again") { Task { await model.refresh() } }
                    }
                }
            } else {
                switch layout {
                case .stack: stack
                case .wide: wide
                case .columns: columns
                }
            }
        }
        .tint(Brand.tint)
        .environment(\.adminChoose, AdminChoose { area, id in choose(id, in: area) })
        .modifier(PhoneAdminSheets())
        // Nothing of Admin is live: it is read again as it is shown.
        .task {
            if model.loaded || model.failure != nil { await model.refresh() }
        }
        // An area shown from elsewhere, as a step of Getting Started shows one, or a request
        // its rows in the log: its list, with nothing of it open.
        .onChange(of: model.area) { _, shown in
            guard layout.pushes, let shown else { return }
            model.choose(nil, in: shown)
            if layout == .stack {
                if !stackPath.isEmpty, stackPath.first != .area(shown) { stackPath = [.area(shown)] }
            } else if !widePath.isEmpty {
                widePath = []
            }
        }
        // What is chosen, or made, as someone just invited or a domain just added, is pushed
        // over the list.
        .onChange(of: selection) { _, chosen in
            guard layout.pushes, let area = model.area else { return }
            if chosen != nil {
                if path.last != .item(area) { path = under(area) + [.item(area)] }
            } else {
                path.removeAll(where: \.isItem)
            }
        }
        // Back from what was chosen, nothing is: once its screen has gone.
        .onChange(of: path) {
            let chosen = selection
            let area = model.area
            leaving.close {
                guard !path.contains(where: \.isItem), layout.pushes, settled == layout else { return }
                if let area, model.area == area, selection != nil, selection == chosen { model.choose(nil, in: area) }
            }
        }
        // What was open is gone from the org: its screen goes too.
        .onChange(of: model.area.map { model.chosenIsGone(from: $0) } ?? false) { _, gone in
            if gone, layout.pushes, let area = model.area { model.choose(nil, in: area) }
        }
        // The window's room changed: what is open stays open, shown as the new layout shows it.
        .onChange(of: layout) { settle() }
        .onAppear { settle() }
    }

    /// Something chosen in a list. Where it is pushed, it is pushed again if it was chosen
    /// already, as when a row is tapped the moment its screen has gone.
    private func choose(_ id: String, in area: AdminArea) {
        model.choose(id, in: area)
        guard layout.pushes, model.area == area || layout == .stack else { return }
        if path.last != .item(area) { path = under(area) + [.item(area)] }
    }

    /// An area chosen from the areas: its list, with nothing of it open.
    private func show(_ area: AdminArea) {
        if layout.pushes {
            model.choose(nil, in: area)
            path = under(area)
        }
        Task { await model.show(area) }
    }

    /// What is pushed, for what Admin has open. Over the tabs it opens at its areas, unless
    /// something was open beside the sidebar it came from.
    private func settle() {
        defer {
            settled = layout
            apps.adminCarried = false
        }
        guard layout.pushes, let area = model.area else { return }
        let open = selection != nil && !area.isPage
        var wanted: [AdminRoute] = []
        if layout == .stack, apps.adminCarried || open { wanted = [.area(area)] }
        if open { wanted.append(.item(area)) }
        if path != wanted { path = wanted }
    }

    /// What someone with no org role is shown: that Admin is not theirs. Until the org's
    /// directory has said what they hold, nothing.
    @ViewBuilder private var none: some View {
        if org.names.orgName.isEmpty {
            ProgressView()
        } else {
            ContentUnavailableView(
                "Admin Is for Those Who Run the Org",
                systemImage: "lock",
                description: Text("Only an Owner, an Admin or an Auditor of \(org.name) can open it.")
            )
        }
    }

    /// What Admin shows in place of its areas' lists: that it is not this person's, or that it
    /// could not be read. Over the tabs, with a way back to them; beside a sidebar, with the
    /// sidebar, whose foot has the other apps.
    @ViewBuilder private func alone<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        let page = content()
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Brand.paper)
        if layout == .stack {
            NavigationStack {
                page.toolbar {
                    if let close {
                        ToolbarItem(placement: .topBarLeading) {
                            Button("Close", systemImage: "xmark", action: close)
                        }
                    }
                }
            }
        } else {
            NavigationSplitView {
                PhoneAdminAreas(close: nil, choose: show)
                    .modifier(WideSidebar())
            } detail: {
                NavigationStack { page }
            }
            .navigationSplitViewStyle(.balanced)
        }
    }

    @ViewBuilder private func screen(_ route: AdminRoute) -> some View {
        switch route {
        case .area(let area): PhoneAdminArea(area: area)
        case .item(let area): PhoneAdminItem(area: area)
        }
    }

    // MARK: The iPhone

    private var stack: some View {
        NavigationStack(path: $stackPath) {
            PhoneAdminAreas(close: close, choose: show)
                .navigationDestination(for: AdminRoute.self) { route in
                    screen(route)
                        .leaves(leaving)
                }
        }
    }

    // MARK: The wide layout

    private var wide: some View {
        NavigationSplitView {
            PhoneAdminAreas(close: nil, choose: show)
                .modifier(WideSidebar())
        } detail: {
            NavigationStack(path: $widePath) {
                Group {
                    if let area = model.area {
                        PhoneAdminArea(area: area)
                    } else {
                        waiting
                    }
                }
                .navigationDestination(for: AdminRoute.self) { route in
                    screen(route)
                        .leaves(leaving)
                }
            }
        }
        .navigationSplitViewStyle(.balanced)
    }

    // MARK: The columns

    private var areas: some View {
        PhoneAdminAreas(close: nil, choose: show)
            .safeAreaInset(edge: .bottom, spacing: 0) { AppSwitcher() }
            .toolbar(removing: .sidebarToggle)
            .navigationSplitViewColumnWidth(min: 260, ideal: 300, max: 340)
    }

    @ViewBuilder private var columns: some View {
        if let area = model.area, !area.isPage {
            NavigationSplitView {
                areas
            } content: {
                PhoneAdminArea(area: area)
                    .navigationSplitViewColumnWidth(min: 340, ideal: 400, max: 460)
            } detail: {
                // Made anew for each thing chosen: what one had pushed, as someone's groups,
                // is not left over the next.
                NavigationStack {
                    PhoneAdminItem(area: area)
                }
                .id(model.shownChoice(in: area))
            }
            .navigationSplitViewStyle(.balanced)
        } else {
            NavigationSplitView {
                areas
            } detail: {
                NavigationStack {
                    if let area = model.area {
                        PhoneAdminArea(area: area)
                    } else {
                        waiting
                    }
                }
            }
            .navigationSplitViewStyle(.balanced)
        }
    }

    private var waiting: some View {
        ProgressView()
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Brand.paper)
    }
}

/// The shield in Home's bar on the iPhone, for who holds an org role (spec 10.1): it opens
/// Admin over the tabs, and counts what waits in it.
struct PhoneAdminShield: View {
    @Environment(AdminModel.self) private var model
    @Environment(PhoneApps.self) private var apps

    var body: some View {
        let waiting = model.waiting.count
        Button(ScribantApp.admin.title, systemImage: "checkmark.shield") { apps.show(.admin) }
            .badge(waiting)
            .accessibilityValue(waiting > 0 ? Text("\(waiting) waiting") : Text(verbatim: ""))
    }
}

/// What the shell has of Admin: the org's console read for who holds an org role, so that the
/// shield counts what waits; Admin over the tabs, where the window has them; and nobody left
/// in it who no longer holds a role.
struct PhoneAdminHost: ViewModifier {
    @Environment(Org.self) private var org
    @Environment(AdminModel.self) private var model
    @Environment(PhoneApps.self) private var apps
    @Environment(\.scenePhase) private var phase

    /// Whether Admin is what the window shows.
    private var shown: Bool { apps.admin || apps.app == .admin }

    /// Admin is shown to someone the org's directory says holds no org role.
    private var stray: Bool { shown && !org.hasAdmin && !org.names.orgName.isEmpty }

    func body(content: Content) -> some View {
        @Bindable var apps = apps
        content
            .fullScreenCover(isPresented: $apps.admin) {
                PhoneAdmin { apps.admin = false }
                    .task { await org.start(.admin) }
            }
            // Read once the person's roles are known, and again as they change: nothing is
            // asked of the server for someone who holds none.
            .task(id: org.names.orgRoles) {
                if org.hasAdmin { await org.start(.admin) }
                await model.follow()
            }
            // The app came forward: what waits is counted again. While Admin is shown it is
            // left as it is, for the person to read again when they choose.
            .onChange(of: phase) { _, phase in
                guard phase == .active, org.hasAdmin, model.loaded, !shown else { return }
                Task {
                    await model.refresh()
                    // Nobody asked: that it could not be read is not said over another app.
                    if !shown { model.failure = nil }
                }
            }
            .onChange(of: stray, initial: true) { _, stray in
                guard stray else { return }
                apps.admin = false
                if apps.app == .admin { apps.app = .home }
            }
            // Another app shown, as by a notification that was tapped: Admin is not left over it.
            .onChange(of: apps.app) { before, _ in
                if before != .admin { apps.admin = false }
            }
    }
}

/// Admin's sheets and alerts, over its screens wherever they are: beside a sidebar, or over
/// the tabs.
private struct PhoneAdminSheets: ViewModifier {
    @Environment(AdminModel.self) private var model

    func body(content: Content) -> some View {
        @Bindable var model = model
        content
            .sheet(item: $model.sheet) { sheet in
                switch sheet {
                case .invite: PhoneAdminInvite()
                case .code(let person, let invitation): PhoneAdminCode(person: person, invitation: invitation)
                case .offboard(let person): PhoneAdminOffboard(person: person)
                case .addAddress(let target): PhoneAdminAddAddress(target: target)
                case .newMailbox: PhoneAdminNewMailbox()
                case .newSpace: PhoneAdminNewSpace()
                // Policies asks for the name itself.
                case .renameOrg: EmptyView()
                case .addDomain: PhoneAdminAddDomain()
                case .requestAccess: PhoneAdminRequest()
                case .backups: PhoneAdminBackups()
                }
            }
            .alert("Admin Could Not Do That", isPresented: Binding(get: { model.failure != nil && model.loaded && model.sheet == nil }, set: { shown in
                if !shown { model.failure = nil }
            })) {
                Button("OK", role: .cancel) {}
            } message: {
                Text(verbatim: model.failure ?? "")
            }
            .alert(Text(verbatim: model.notice?.title ?? ""), isPresented: Binding(get: { model.notice != nil && model.failure == nil && model.sheet == nil }, set: { shown in
                if !shown { model.notice = nil }
            })) {
                Button("OK", role: .cancel) {}
            } message: {
                Text(verbatim: model.notice?.message ?? "")
            }
    }
}
#endif
