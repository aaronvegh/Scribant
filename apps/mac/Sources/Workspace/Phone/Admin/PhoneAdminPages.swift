#if os(iOS)
import SwiftUI

// Admin's pages on the iPhone and iPad (spec 10.1), with nothing to choose in them: the
// policies, the server's health, and what is worth doing in a new org.

// MARK: Policies

/// Policies (spec 10.2): those of features that exist, as a settings page. One set less
/// safely than it starts says so, and one that was changed says who changed it and when.
/// Every change is the server's to allow, and is recorded in the audit log.
struct PhoneAdminPolicies: View {
    @Environment(AdminModel.self) private var model

    var body: some View {
        if let policies = model.policies {
            if model.shown(AdminPolicy.allCases).isEmpty {
                ContentUnavailableView.search(text: model.filter)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(Brand.paper)
            } else {
                Form {
                    section("Devices", AdminPolicy.devices, policies)
                    section("Sharing and Mail", AdminPolicy.sharing, policies)
                    section("Keeping and Access", AdminPolicy.keeping, policies)
                }
                .scrollContentBackground(.hidden)
                .background(Brand.paper)
            }
        } else {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Brand.paper)
        }
    }

    /// One of the page's groups, while what was typed finds any of its policies.
    @ViewBuilder
    private func section(_ title: LocalizedStringKey, _ group: [AdminPolicy], _ policies: AdminPolicies) -> some View {
        let found = model.shown(group)
        if !found.isEmpty {
            Section(title) {
                ForEach(found) { policy in
                    row(policy, policies)
                }
            }
        }
    }

    @ViewBuilder
    private func row(_ policy: AdminPolicy, _ policies: AdminPolicies) -> some View {
        let value = policies[policy]
        if case .on(let on) = value {
            Toggle(isOn: Binding(get: { on }, set: { on in Task { await model.set(policy, to: .on(on)) } })) {
                words(policy, value, policies)
            }
            .tint(Brand.plum)
        } else {
            // What it is set to under what it does, where an iPhone has the room for it.
            VStack(alignment: .leading, spacing: 6) {
                words(policy, value, policies)
                Picker(selection: Binding(get: { value }, set: { chosen in Task { await model.set(policy, to: chosen) } })) {
                    ForEach(AdminRules.choices(for: policy, now: value), id: \.self) { choice in
                        Text(verbatim: AdminWords.value(choice, of: policy)).tag(choice)
                    }
                } label: {
                    Text(verbatim: AdminWords.title(of: policy))
                }
                .labelsHidden()
                .pickerStyle(.menu)
                .padding(.leading, -12)
            }
        }
    }

    /// A policy's name and what it does; that it is less safe than it starts, where it is;
    /// and who last changed it.
    private func words(_ policy: AdminPolicy, _ value: AdminPolicyValue, _ policies: AdminPolicies) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(verbatim: AdminWords.title(of: policy))
            Text(verbatim: AdminWords.about(policy))
                .font(.system(size: 14))
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            if AdminRules.lessSafe(policy, value) {
                Label("Less safe than the default.", systemImage: "exclamationmark.triangle.fill")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(AdminTone.look)
            }
            if let change = policies.change(of: policy) {
                Text(verbatim: AdminWords.changed(by: model.name(of: change.by), on: change.at))
                    .font(.system(size: 13))
                    .italic()
                    .foregroundStyle(.secondary)
            }
        }
    }
}

// MARK: Health

/// Health (spec 10.1): what the server says of itself, a card each, those that need someone
/// first: its version and the release that waits, its jobs, its backups, the audit chain,
/// the search index and what it stores.
struct PhoneAdminHealth: View {
    @Environment(AdminModel.self) private var model

    var body: some View {
        if !model.healthRead {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Brand.paper)
        } else {
            ScrollView {
                ColumnsLayout(least: 320, spacing: 14) {
                    ForEach(model.healthCards) { card in
                        switch card {
                        case .version: version
                        case .jobs: jobs
                        case .backups: backups
                        case .chain: chain
                        case .index: index
                        case .storage: storage
                        }
                    }
                }
                .padding(16)
            }
            .background(Brand.paper)
        }
    }

    // MARK: The cards

    @ViewBuilder private var version: some View {
        if let version = model.version {
            card("Server Version", "shippingbox", .version) {
                if let waiting = version.waiting {
                    lead(String(localized: "Version \(waiting.version) is ready to install."))
                    caption(Text("This server runs \(version.version)."))
                    if !waiting.summary.isEmpty {
                        Text(verbatim: waiting.summary).font(.system(size: 15)).fixedSize(horizontal: false, vertical: true)
                    }
                    VStack(alignment: .leading, spacing: 3) {
                        ForEach(Array(waiting.changes.enumerated()), id: \.offset) { _, change in
                            HStack(alignment: .firstTextBaseline, spacing: 6) {
                                Text(verbatim: "•").foregroundStyle(.secondary).accessibilityHidden(true)
                                Text(verbatim: change).fixedSize(horizontal: false, vertical: true)
                            }
                        }
                    }
                    .font(.system(size: 15))
                    if let apps = waiting.apps {
                        caption(Text("Works with the apps from version \(apps). On the server’s machine, in its folder:"))
                    } else {
                        caption(Text("On the server’s machine, in its folder:"))
                    }
                    Text(verbatim: "./upgrade")
                        .font(.system(size: 15, design: .monospaced))
                        .textSelection(.enabled)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(Brand.paper, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                        .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(Brand.line))
                    if let notes = waiting.notes.flatMap(URL.init(string:)) {
                        Button("Read the Release Notes", systemImage: "arrow.up.right") { Outside.open(notes) }
                            .buttonStyle(.bordered)
                    }
                } else {
                    lead(String(localized: "This server runs \(version.version)."))
                    if let read = version.readAt {
                        caption(Text("No newer release, when it last looked: \(AdminWords.moment(read))."))
                    } else {
                        caption(Text("It has not read its releases feed yet."))
                    }
                }
            }
        }
    }

    @ViewBuilder private var jobs: some View {
        if let stopped = model.jobs {
            card("Jobs", "tray.full", .jobs) {
                lead(String(localized: "\(model.jobsWaiting) waiting, \(stopped.count) stopped after failing."))
                ForEach(stopped) { job in
                    VStack(alignment: .leading, spacing: 4) {
                        Text(verbatim: job.kind).font(.system(size: 15, design: .monospaced))
                        Text(verbatim: AdminWords.tried(job)).font(.system(size: 15)).foregroundStyle(.secondary)
                        if let error = job.lastError {
                            Text(verbatim: error)
                                .font(.system(size: 14, design: .monospaced))
                                .foregroundStyle(AdminTone.wrong)
                                .lineLimit(3)
                                .textSelection(.enabled)
                        }
                        Button("Run Again", systemImage: "arrow.clockwise") { Task { await model.retry(job) } }
                            .buttonStyle(.bordered)
                            .disabled(model.busy)
                    }
                }
                if let backlog = model.health?.jobs, !backlog.isEmpty {
                    facts(backlog.map { AdminFact(name: $0.kind, value: $0.waiting.formatted()) })
                }
            }
        }
    }

    @ViewBuilder private var backups: some View {
        if let backups = model.backups {
            card("Backups", "archivebox", .backups) {
                lead(AdminWords.backups(backups))
                ForEach(Array(AdminWords.warnings(of: backups).enumerated()), id: \.offset) { _, warning in
                    Text(verbatim: warning)
                        .font(.system(size: 15))
                        .foregroundStyle(AdminTone.wrong)
                        .fixedSize(horizontal: false, vertical: true)
                        .textSelection(.enabled)
                }
                facts([
                    AdminFact(name: String(localized: "When"), value: AdminWords.schedule(backups.settings)),
                    AdminFact(name: String(localized: "Where"), value: AdminWords.place(backups.settings.place)),
                    AdminFact(name: String(localized: "Kept"), value: AdminWords.kept(backups)),
                ])
                HStack {
                    Button("Back Up Now") { Task { await model.backUpNow() } }
                        .disabled(model.busy || backups.askedAt != nil || backups.runningSince != nil)
                    Button("Backup Settings…") { model.sheet = .backups }
                }
                .buttonStyle(.bordered)
            }
        }
    }

    @ViewBuilder private var chain: some View {
        if let chain = model.chain, let checked = model.chainChecked {
            card("Audit Log", "list.bullet.rectangle", .chain) {
                lead(AdminWords.chain(chain, checked: checked))
                Button("Check Now") { Task { await model.checkChain() } }
                    .buttonStyle(.bordered)
                    .disabled(model.busy)
            }
        }
    }

    @ViewBuilder private var index: some View {
        if let health = model.health {
            card("Search Index", "magnifyingglass", .index) {
                lead(health.indexBehind == 0 ? String(localized: "Up to date.") : String(localized: "\(health.indexBehind) changes behind."))
            }
        }
    }

    @ViewBuilder private var storage: some View {
        if let health = model.health {
            card("Storage", "internaldrive", .storage) {
                lead(String(localized: "\(AdminWords.size(health.contentBytes)) of files."))
                facts([
                    AdminFact(name: String(localized: "Files, each kept once"), value: health.contents.formatted()),
                    AdminFact(name: String(localized: "The whole database"), value: AdminWords.size(health.databaseBytes)),
                ])
                caption(Text("The database is every org’s on this server together."))
            }
        }
    }

    // MARK: A card

    private func lead(_ text: String) -> some View {
        Text(verbatim: text)
            .font(.system(size: 17, weight: .medium))
            .fixedSize(horizontal: false, vertical: true)
    }

    private func caption(_ text: Text) -> some View {
        text
            .font(.system(size: 15))
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
    }

    private func facts(_ facts: [AdminFact]) -> some View {
        FactsLayout(across: 16, down: 6) {
            ForEach(facts) { fact in
                Text(verbatim: fact.name).foregroundStyle(.secondary)
                Text(verbatim: fact.value).textSelection(.enabled)
            }
        }
        .font(.system(size: 15))
    }

    private func card<Content: View>(_ title: LocalizedStringKey, _ symbol: String, _ card: AdminHealthCard, @ViewBuilder content: () -> Content) -> some View {
        let standing = model.standing(of: card)
        return VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: symbol)
                    .font(.system(size: 17, weight: .medium))
                    .foregroundStyle(.secondary)
                    .frame(width: 24)
                    .accessibilityHidden(true)
                Text(title)
                    .font(.heading(19))
                    .accessibilityAddTraits(.isHeader)
                Spacer(minLength: 6)
                if let status = standing.status { PhoneAdminPill(status: status) }
            }
            content()
        }
        .foregroundStyle(Brand.text)
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Brand.paperShade, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(standing.border))
    }
}

// MARK: Getting Started

/// Getting Started (spec 10.1): what is worth doing in a new org, each step marked done by
/// what the server says, until an Owner or Admin hides the list.
struct PhoneAdminStart: View {
    @Environment(AdminModel.self) private var model
    @Environment(Org.self) private var org
    /// The person's own devices, for the code another device of theirs scans.
    @State private var devices = DevicesModel()

    var body: some View {
        let steps = model.steps
        let done = steps.count(where: \.done)
        let next = steps.first { !$0.done }?.kind
        List {
            Section {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Welcome to \(org.name)")
                        .font(.heading(26))
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityAddTraits(.isHeader)
                    Text("Your server is running. A few things are worth doing now; each takes a few minutes.")
                        .font(.system(size: 15))
                        .foregroundStyle(.secondary)
                    ProgressView(value: Double(done), total: Double(max(steps.count, 1))) {
                        Text("\(done) of \(steps.count) done").font(.system(size: 13)).foregroundStyle(.secondary)
                    }
                    .tint(Brand.plum)
                }
                .foregroundStyle(Brand.text)
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets(top: 4, leading: 4, bottom: 8, trailing: 4))
            }
            Section {
                ForEach(steps) { step in
                    row(step, next: step.kind == next)
                }
            }
            Section {
                Button("Hide This List") { Task { await model.hideStarted() } }
                    .disabled(model.busy)
            } footer: {
                Text("Takes Getting Started out of Admin, for everyone who runs the org.")
            }
        }
        .adminPage()
        .sheet(isPresented: Binding(get: { devices.offer != nil }, set: { if !$0 { put() } })) {
            if let offer = devices.offer { PhoneAddDevice(offer: offer, done: put) }
        }
    }

    private func row(_ step: AdminStep, next: Bool) -> some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: step.done ? "checkmark.circle.fill" : "circle")
                .font(.system(size: 22))
                .foregroundStyle(step.done ? AnyShapeStyle(AdminTone.good) : AnyShapeStyle(.tertiary))
                .accessibilityLabel(step.done ? Text("Done") : Text("Not done"))
            VStack(alignment: .leading, spacing: 4) {
                Label {
                    Text(verbatim: AdminWords.title(of: step.kind, roles: model.roles))
                        .font(.system(size: 17, weight: .semibold))
                } icon: {
                    Image(systemName: step.kind.symbol).foregroundStyle(.secondary)
                }
                .labelStyle(.titleAndIcon)
                Text(verbatim: AdminWords.about(step.kind, version: model.version?.version))
                    .font(.system(size: 15))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                if let title = AdminWords.button(of: step.kind) {
                    // The step that comes next stands out, as on the Mac.
                    if next {
                        Button(title) { act(on: step.kind) }
                            .buttonStyle(.borderedProminent)
                            .tint(Brand.plum)
                            .padding(.top, 4)
                    } else {
                        Button(title) { act(on: step.kind) }
                            .buttonStyle(.bordered)
                            .padding(.top, 4)
                    }
                }
            }
        }
        .padding(.vertical, 4)
    }

    /// What a step's button does: opens the sheet that does it, or the area where it is done.
    private func act(on step: AdminStep.Kind) {
        guard step == .phone else { return model.begin(step) }
        Task {
            await devices.use(org.core, org.account)
            await devices.add()
            if let failure = devices.failure {
                devices.failure = nil
                model.failure = failure
            }
        }
    }

    /// The code is put away, and the steps read again: the device may have joined.
    private func put() {
        devices.done()
        Task { await model.refresh() }
    }
}
#endif
