#if os(iOS)
import SwiftUI

/// An area of Admin's: its list, or its page, under its name and how much it holds, with the
/// area's main action named in the bar (spec 10.1).
struct PhoneAdminArea: View {
    @Environment(AdminModel.self) private var model
    let area: AdminArea
    @State private var exporting = false
    /// The audit log's rows, written to a file to hand to another app.
    @State private var exported: URL?

    var body: some View {
        Group {
            switch area {
            case .gettingStarted: PhoneAdminStart()
            case .people: PhoneAdminPeople()
            case .devices: PhoneAdminDevices()
            case .spaces: PhoneAdminSpaces()
            case .policies: PhoneAdminPolicies()
            case .mailDomains: PhoneAdminDomains()
            case .audit: PhoneAdminAudit()
            case .emergency: PhoneAdminEmergency()
            case .health: PhoneAdminHealth()
            }
        }
        .navigationTitle(AdminWords.title(of: area))
        .toolbarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .principal) {
                VStack(spacing: 0) {
                    Text(verbatim: AdminWords.title(of: area)).font(.heading(18)).lineLimit(1)
                    // What it holds, once the area is the one that was read.
                    if model.area == area, model.loaded, !model.subtitle.isEmpty {
                        Text(verbatim: model.subtitle)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }
                .accessibilityElement(children: .combine)
                .accessibilityAddTraits(.isHeader)
            }
            ToolbarItem(placement: .topBarTrailing) { action }
        }
        .modifier(PhoneAdminNarrowing(area: area))
        // Read again from the server when the person asks, as the Mac's Refresh.
        .refreshable { await model.refresh() }
        .confirmationDialog("Export the Audit Log?", isPresented: $exporting, titleVisibility: .visible) {
            Button("Export") { export() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("The rows that match what is shown are written oldest first, a line of JSON each. The export is itself recorded in the log.")
        }
        .sheet(isPresented: Binding(get: { exported != nil }, set: { if !$0 { exported = nil } })) {
            if let exported {
                PhoneShareFile(url: exported)
                    .presentationDetents([.medium, .large])
                    .ignoresSafeArea()
            }
        }
    }

    /// The area's main action, by name: what makes something new, in a sheet that asks for
    /// it. Export hands the log's rows to another app.
    @ViewBuilder private var action: some View {
        switch area {
        // What People's list shows is what its button makes: someone, or a shared mailbox.
        case .people where model.peopleScope == .mailboxes: named("New Mailbox") { model.sheet = .newMailbox }
        case .people: named("Invite") { model.sheet = .invite }
        case .spaces: named("New Space") { model.sheet = .newSpace }
        case .mailDomains: named("Add Domain") { model.sheet = .addDomain }
        case .audit: named("Export") { exporting = true }
        case .emergency: named("Request Access") { model.sheet = .requestAccess }
        case .gettingStarted, .devices, .policies, .health: EmptyView()
        }
    }

    private func named(_ title: LocalizedStringKey, _ does: @escaping () -> Void) -> some View {
        Button(action: does) {
            Text(title)
        }
        .disabled(model.busy)
    }

    /// Writes the rows that match to a file of the app's own, which is emptied when the app
    /// next starts, and offers it to the system's sheet.
    private func export() {
        Task {
            let folder = Files.opened.appending(path: UUID().uuidString)
            do {
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            } catch {
                model.failure = error.said
                return
            }
            let file = folder.appending(path: String(localized: "Audit Log") + ".jsonl")
            guard await model.exportAudit(to: file) != nil else { return }
            // What the Mac says once the file is where the person chose: here the system's
            // sheet takes it from them.
            model.notice = nil
            exported = file
        }
    }
}

/// The field that narrows an area's list where the list is pushed over the areas. Beside
/// them, the sidebar's field does, as on the Mac.
private struct PhoneAdminNarrowing: ViewModifier {
    @Environment(AdminModel.self) private var model
    @Environment(\.phoneLayout) private var layout
    let area: AdminArea

    func body(content: Content) -> some View {
        @Bindable var model = model
        // Health and Getting Started have nothing to narrow. The audit log's field stays in
        // sight, since the log is searched more than it is read through.
        if layout == .stack, area != .health, area != .gettingStarted {
            content.searchable(text: $model.filter, placement: .navigationBarDrawer(displayMode: area == .audit ? .always : .automatic))
        } else {
            content
        }
    }
}

// MARK: People

/// People (spec 10.1): everyone in the org, who was invited and who has left; and, as its
/// fourth list, the shared mailboxes that groups read and answer (spec 8.3).
private struct PhoneAdminPeople: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.phoneLayout) private var layout
    @Environment(\.adminChoose) private var choose

    var body: some View {
        if model.peopleScope == .mailboxes { mailboxes } else { people }
    }

    private var scopes: some View {
        @Bindable var model = model
        return PhoneAdminScopes(scopes: AdminPeopleScope.allCases, chosen: $model.peopleScope) { scope in
            AdminWords.scope(AdminWords.scope(scope), model.count(in: scope))
        }
    }

    private var mailboxes: some View {
        let shown = model.shownMailboxes
        let chosen = layout.pushes ? nil : model.shownChoice(in: .people)
        return PhoneAdminList(loaded: model.people != nil, isEmpty: shown.isEmpty, nothing: "No Shared Mailboxes", symbol: "tray.2") {
            scopes
            ForEach(shown) { mailbox in
                HStack(spacing: 12) {
                    Image(systemName: "tray.2")
                        .font(.system(size: 18, weight: .medium))
                        .foregroundStyle(.secondary)
                        .frame(width: 40, height: 40)
                        .background(Brand.paperShade, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                        .accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: mailbox.name).font(.system(size: 17, weight: .semibold))
                        Text(verbatim: AdminWords.line(["\(mailbox.address)@"] + (mailbox.group.map { [model.name(of: $0)] } ?? [])))
                            .font(.system(size: 15))
                            .foregroundStyle(.secondary)
                    }
                    .lineLimit(1)
                    Spacer(minLength: 8)
                    if mailbox.tickets { Pill(text: String(localized: "Tickets"), tone: Brand.tint, size: 13).fixedSize() }
                }
                .adminRow(selected: chosen == mailbox.id) { choose(.people, mailbox.id) }
            }
        }
    }

    private var people: some View {
        let shown = model.shownPeople
        let chosen = layout.pushes ? nil : model.shownChoice(in: .people)
        return PhoneAdminList(loaded: model.people != nil, isEmpty: shown.isEmpty, nothing: "No One Here", symbol: "person.2") {
            scopes
            ForEach(shown) { person in
                let groups = model.groupNames(of: person)
                HStack(spacing: 12) {
                    Avatar(id: person.id, name: person.name, size: 40)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: person.name).font(.system(size: 17, weight: .semibold))
                        Text(verbatim: groups.isEmpty ? model.under(person) : groups.joined(separator: ", "))
                            .font(.system(size: 15))
                            .foregroundStyle(.secondary)
                    }
                    .lineLimit(1)
                    Spacer(minLength: 8)
                    VStack(alignment: .trailing, spacing: 2) {
                        Text(verbatim: AdminWords.role(of: person.roles)).font(.system(size: 15))
                        Text(verbatim: AdminWords.seen(person.lastSeenAt)).font(.system(size: 13)).foregroundStyle(.secondary)
                    }
                }
                .adminRow(selected: chosen == person.id) { choose(.people, person.id) }
            }
        }
    }
}

// MARK: Devices

/// Devices (spec 10.1): every device of the org, by whose it is, those that wait for approval
/// first.
private struct PhoneAdminDevices: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.phoneLayout) private var layout
    @Environment(\.adminChoose) private var choose

    var body: some View {
        @Bindable var model = model
        let groups = model.shownDevices
        let chosen = layout.pushes ? nil : model.shownChoice(in: .devices)
        PhoneAdminList(loaded: model.devices != nil, isEmpty: groups.isEmpty, nothing: "No Devices Here", symbol: "laptopcomputer.and.iphone") {
            PhoneAdminScopes(scopes: AdminDevicesScope.allCases, chosen: $model.devicesScope) { scope in
                AdminWords.scope(AdminWords.scope(scope), model.count(in: scope))
            }
            ForEach(groups) { group in
                Section {
                    ForEach(group.devices) { device in
                        HStack(spacing: 8) {
                            PhoneAdminDeviceLabel(device: device)
                            Spacer(minLength: 8)
                            if let status = AdminWords.status(of: device, brief: true) {
                                PhoneAdminPill(status: status)
                            } else {
                                Text(verbatim: AdminWords.seen(device.lastSeenAt)).font(.system(size: 13)).foregroundStyle(.secondary)
                            }
                        }
                        .adminRow(selected: chosen == device.id) { choose(.devices, device.id) }
                    }
                } header: {
                    PhoneAdminHeading(title: group.name) {
                        Avatar(id: group.owner, name: group.name, size: 22)
                    }
                }
            }
        }
    }
}

// MARK: Spaces

/// Spaces (spec 10.1): every space of the org by what is known about it, also those the
/// person could not open. Nothing in a space is shown (spec 4.11).
private struct PhoneAdminSpaces: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.phoneLayout) private var layout
    @Environment(\.adminChoose) private var choose

    var body: some View {
        @Bindable var model = model
        let shown = model.shownSpaces
        let chosen = layout.pushes ? nil : model.shownChoice(in: .spaces)
        PhoneAdminList(loaded: model.spaces != nil, isEmpty: shown.isEmpty, nothing: "No Spaces Here", symbol: "square.stack.3d.up") {
            PhoneAdminScopes(scopes: AdminSpacesScope.allCases, chosen: $model.spacesScope) { scope in
                AdminWords.scope(AdminWords.scope(scope), model.count(in: scope))
            }
            ForEach(shown) { space in
                HStack(spacing: 12) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: space.name).font(.system(size: 17, weight: .semibold))
                        Text(verbatim: AdminWords.line([AdminWords.people(space.people), AdminWords.items(space.items)]))
                            .font(.system(size: 15))
                            .foregroundStyle(.secondary)
                    }
                    .lineLimit(1)
                    Spacer(minLength: 8)
                    Text(verbatim: AdminWords.size(space.bytes))
                        .font(.system(size: 15))
                        .monospacedDigit()
                        .foregroundStyle(.secondary)
                }
                .adminRow(selected: chosen == space.id) { choose(.spaces, space.id) }
            }
        }
    }
}

// MARK: Mail domains

/// Mail Domains (spec 6.8, 10.1): the domains the org sends and receives mail on, and how the
/// last check found each.
private struct PhoneAdminDomains: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.phoneLayout) private var layout
    @Environment(\.adminChoose) private var choose

    var body: some View {
        let shown = model.shownDomains
        let chosen = layout.pushes ? nil : model.shownChoice(in: .mailDomains)
        PhoneAdminList(loaded: model.domains != nil, isEmpty: shown.isEmpty, nothing: "No Mail Domains", symbol: "at") {
            ForEach(shown) { domain in
                HStack(spacing: 12) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: domain.name).font(.system(size: 17, weight: .semibold))
                        Text(verbatim: AdminWords.checked(domain)).font(.system(size: 15)).foregroundStyle(.secondary)
                    }
                    .lineLimit(1)
                    Spacer(minLength: 8)
                    PhoneAdminPill(status: AdminWords.status(of: domain))
                }
                .adminRow(selected: chosen == domain.id) { choose(.mailDomains, domain.id) }
            }
        }
    }
}

// MARK: Audit

/// Audit (spec 6.12, 10.1): the org's audit log, newest first, narrowed by who, what and the
/// words typed, and how its hash chain stands. An Auditor's Admin is this alone.
private struct PhoneAdminAudit: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.phoneLayout) private var layout
    @Environment(\.adminChoose) private var choose

    var body: some View {
        let shown = model.entries ?? []
        let chosen = layout.pushes ? nil : model.shownChoice(in: .audit)
        PhoneAdminList(loaded: model.entries != nil, isEmpty: shown.isEmpty, nothing: "No Rows Match", symbol: "list.bullet.rectangle") {
            chain
            narrowing
            ForEach(shown) { entry in
                VStack(alignment: .leading, spacing: 3) {
                    HStack(spacing: 6) {
                        Text(verbatim: AdminWords.action(entry.action)).font(.system(size: 17, weight: .medium)).lineLimit(1)
                        Spacer(minLength: 6)
                        Text(verbatim: AdminWords.seen(entry.at)).font(.system(size: 13)).foregroundStyle(.secondary)
                    }
                    HStack(spacing: 6) {
                        Text(verbatim: Self.about(entry, model))
                            .font(.system(size: 15))
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                        // What was done under emergency access stands out in the log.
                        if AdminRules.underEmergency(entry) {
                            Spacer(minLength: 4)
                            PhoneAdminPill(status: AdminStatus(text: String(localized: "Emergency access"), tone: AdminTone.wrong))
                        }
                    }
                }
                .adminRow(selected: chosen == String(entry.seq)) { choose(.audit, String(entry.seq)) }
            }
            if model.moreEntries {
                // Earlier rows are read as the end of those shown comes into view.
                ProgressView()
                    .frame(maxWidth: .infinity)
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                    .task { await model.readMoreAudit() }
                    .id(shown.count)
            }
        }
        .modifier(AdminAuditSearching())
    }

    /// Who did it, and to what.
    private static func about(_ entry: AdminAuditEntry, _ model: AdminModel) -> String {
        let actor = AdminWords.actor(entry, name: model.name(of:))
        guard let subject = AdminWords.subject(of: entry, known: model.known) else { return actor }
        return "\(actor) · \(subject)"
    }

    /// How the hash chain stands, as the server last walked it, and walking it again.
    private var chain: some View {
        let broken = AdminRules.chainBroken(model.chain)
        let tone = broken ? AdminTone.wrong : AdminTone.good
        return HStack(spacing: 8) {
            if let chain = model.chain, let checked = model.chainChecked {
                Image(systemName: broken ? "xmark.shield.fill" : "checkmark.shield.fill")
                    .foregroundStyle(tone)
                    .accessibilityHidden(true)
                Text(verbatim: AdminWords.chain(chain, checked: checked))
                    .font(.system(size: 15, weight: .medium))
                    .fixedSize(horizontal: false, vertical: true)
            } else {
                ProgressView()
                Text("Checking the chain…").font(.system(size: 15, weight: .medium))
            }
            Spacer(minLength: 4)
            Button("Check Now") { Task { await model.checkChain() } }
                .buttonStyle(.bordered)
                .controlSize(.small)
                .disabled(model.busy)
        }
        .foregroundStyle(Brand.text)
        .listRowBackground(tone.opacity(0.1))
        .listRowSeparator(.hidden)
    }

    /// Whose rows, and of which action.
    private var narrowing: some View {
        @Bindable var model = model
        return HStack(spacing: 8) {
            Picker("Who", selection: $model.auditActor) {
                Text("Who: anyone").tag(nil as String?)
                ForEach(model.auditActors) { person in
                    Text("Who: \(person.name)").tag(person.id as String?)
                }
            }
            Picker("What", selection: $model.auditAction) {
                Text("What: anything").tag(nil as String?)
                ForEach(AdminRules.auditActions, id: \.self) { action in
                    Text("What: \(AdminWords.action(action))").tag(action as String?)
                }
            }
            Spacer(minLength: 0)
        }
        .pickerStyle(.menu)
        .labelsHidden()
        .buttonStyle(.bordered)
        .controlSize(.small)
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        .listRowInsets(EdgeInsets(top: 6, leading: 16, bottom: 2, trailing: 16))
    }
}

// MARK: Emergency access

/// Emergency Access (spec 4.11, 10.1): the requests that wait or are open now, and those
/// that are over.
private struct PhoneAdminEmergency: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.phoneLayout) private var layout
    @Environment(\.adminChoose) private var choose

    var body: some View {
        let (now, history) = model.shownRequests
        let chosen = layout.pushes ? nil : model.shownChoice(in: .emergency)
        PhoneAdminList(loaded: model.requests != nil, isEmpty: now.isEmpty && history.isEmpty, nothing: "No Requests", symbol: "exclamationmark.shield") {
            if !now.isEmpty {
                Section {
                    ForEach(now) { row($0, chosen: chosen) }
                } header: {
                    PhoneAdminHeading(title: String(localized: "Now"))
                }
            }
            if !history.isEmpty {
                Section {
                    ForEach(history) { row($0, chosen: chosen) }
                } header: {
                    PhoneAdminHeading(title: String(localized: "History"))
                }
            }
        }
    }

    private func row(_ request: AdminEmergencyRequest, chosen: String?) -> some View {
        let state = AdminRules.state(of: request)
        return VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(verbatim: model.title(of: request)).font(.system(size: 17, weight: .semibold)).lineLimit(1)
                Spacer(minLength: 6)
                PhoneAdminPill(status: AdminStatus(text: AdminWords.state(state), tone: AdminTone.of(state)))
            }
            Text(verbatim: "\(AdminWords.seen(request.requestedAt)) · \(request.reason)")
                .font(.system(size: 15))
                .foregroundStyle(.secondary)
                .lineLimit(2)
        }
        .adminRow(selected: chosen == request.id) { choose(.emergency, request.id) }
    }
}
#endif
