#if os(macOS)
import AppKit
import SwiftUI

/// Admin's window (spec 10.1): its areas in the sidebar, and the one that is shown, an
/// area's list beside what is chosen in it. Only an Owner, an Admin or an Auditor has it: for
/// anyone else, however the window came to be open, it shows nothing of the org.
struct AdminWindow: View {
    @Environment(AdminModel.self) private var model
    @Environment(Org.self) private var org

    var body: some View {
        @Bindable var model = model
        Group {
            if model.areas.isEmpty {
                none
            } else {
                NavigationSplitView {
                    AdminSidebar()
                        .navigationSplitViewColumnWidth(min: 200, ideal: 248, max: 300)
                } detail: {
                    page
                }
                .navigationSubtitle(model.loaded ? model.subtitle : "")
                .toolbar { toolbar }
            }
        }
        .tint(Brand.tint)
        .navigationTitle(model.area.map(AdminWords.title(of:)) ?? ScribantApp.admin.title)
        // The person's roles decide what is here, and may come, or change, after the window.
        .task(id: model.roles) { await model.follow() }
        .sheet(item: $model.sheet) { sheet in
            switch sheet {
            case .invite: AdminInviteSheet()
            case .code(let person, let invitation): AdminCodeSheet(person: person, invitation: invitation)
            case .offboard(let person): AdminOffboardSheet(person: person)
            case .addAddress(let target): AdminAddAddressSheet(target: target)
            case .newMailbox: AdminNewMailboxSheet()
            case .newSpace: AdminNewSpaceSheet()
            case .renameOrg: AdminRenameOrgSheet()
            case .addDomain: AdminAddDomainSheet()
            case .requestAccess: AdminRequestSheet()
            case .backups: AdminBackupsSheet()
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

    /// What someone with no org role is shown: that Admin is not theirs. Until the org's
    /// directory has said what they hold, nothing.
    @ViewBuilder private var none: some View {
        if org.names.orgName.isEmpty {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Brand.paper.ignoresSafeArea())
        } else {
            ContentUnavailableView(
                "Admin Is for Those Who Run the Org",
                systemImage: "lock",
                description: Text("Only an Owner, an Admin or an Auditor of \(org.name) can open it.")
            )
            .background(Brand.paper.ignoresSafeArea())
        }
    }

    @ViewBuilder private var page: some View {
        if let failure = model.failure, !model.loaded {
            ContentUnavailableView {
                Label("Admin Could Not Be Shown", systemImage: "exclamationmark.triangle")
            } description: {
                Text(verbatim: failure)
            } actions: {
                Button("Try Again") { Task { await model.refresh() } }
            }
            .background(Brand.paper.ignoresSafeArea())
        } else {
            switch model.area {
            case .gettingStarted: AdminGettingStarted()
            case .people: AdminPeople()
            case .devices: AdminDevices()
            case .spaces: AdminSpaces()
            case .policies: AdminPoliciesPage()
            case .mailDomains: AdminMailDomains()
            case .audit: AdminAudit()
            case .emergency: AdminEmergency()
            case .health: AdminHealthPage()
            case nil:
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(Brand.paper.ignoresSafeArea())
            }
        }
    }

    /// Reading the area again, and what the area makes, named, at the trailing edge.
    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        ToolbarItem {
            Button("Refresh", systemImage: "arrow.clockwise") { Task { await model.refresh() } }
                .help("Read This Again from the Server")
        }
        if let action {
            ToolbarSpacer(.fixed)
            ToolbarItem(placement: .primaryAction) {
                Button(action: action.does) {
                    Label {
                        Text(verbatim: action.title)
                    } icon: {
                        Image(systemName: action.symbol)
                    }
                    .labelStyle(.titleAndIcon)
                }
                .disabled(model.busy)
            }
        }
    }

    /// The area's main action, by name: what makes something new, mostly, in a sheet that
    /// asks for it. Export asks where to save.
    private var action: (title: String, symbol: String, does: () -> Void)? {
        switch model.area {
        // What People's list shows is what its button makes: someone, or a shared mailbox.
        case .people where model.peopleScope == .mailboxes: (String(localized: "New Mailbox…"), "plus", { model.sheet = .newMailbox })
        case .people: (String(localized: "Invite…"), "person.badge.plus", { model.sheet = .invite })
        case .spaces: (String(localized: "New Space…"), "plus", { model.sheet = .newSpace })
        case .mailDomains: (String(localized: "Add Domain…"), "plus", { model.sheet = .addDomain })
        case .audit: (String(localized: "Export…"), "square.and.arrow.up", export)
        case .emergency: (String(localized: "Request Access…"), "plus", { model.sheet = .requestAccess })
        default: nil
        }
    }

    /// Asks where to save the audit log's rows that match, and writes them there.
    private func export() {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = String(localized: "Audit Log") + ".jsonl"
        panel.canCreateDirectories = true
        panel.message = String(localized: "The rows that match what is shown are written oldest first, a line of JSON each. The export is itself recorded in the log.")
        Task {
            guard await panel.begin() == .OK, let chosen = panel.url else { return }
            await model.exportAudit(to: chosen)
        }
    }
}

/// Admin's sidebar: Getting Started until it is hidden, then the org's areas and those that
/// watch over it, each with a count of what waits in it, and the person's role at its foot,
/// since that decides what is here.
struct AdminSidebar: View {
    @Environment(AdminModel.self) private var model
    @Environment(Org.self) private var org

    var body: some View {
        @Bindable var model = model
        let areas = model.areas
        SidebarShell(app: .admin, org: org.name, filter: $model.filter, filtering: "Search") {
            if model.showsStarted {
                item(.gettingStarted)
            }
            let organisation = AdminArea.organisation.filter { areas.contains($0) }
            if !organisation.isEmpty {
                SidebarHeading(title: "Organisation")
                ForEach(organisation) { item($0) }
            }
            let oversight = AdminArea.oversight.filter { areas.contains($0) }
            if !oversight.isEmpty {
                SidebarHeading(title: "Oversight")
                ForEach(oversight) { item($0) }
            }
        } actions: {
            EmptyView()
        } footer: {
            if let role = AdminWords.youAre(model.roles) {
                HStack(spacing: 7) {
                    Image(systemName: AdminRules.role(of: model.roles) == "auditor" ? "eye" : "key.horizontal")
                        .font(.system(size: 11, weight: .semibold))
                        .accessibilityHidden(true)
                    Text(verbatim: role).font(.system(size: 12, weight: .medium))
                    Spacer(minLength: 0)
                }
                .opacity(0.7)
                .padding(.horizontal, 8)
                .padding(.vertical, 2)
            }
        }
    }

    private func item(_ area: AdminArea) -> some View {
        let count = model.count(of: area)
        return SidebarItem(symbol: area.symbol, title: AdminWords.title(of: area), count: count.count, urgent: count.urgent, selected: model.area == area) {
            Task { await model.show(area) }
        }
    }
}
#endif
