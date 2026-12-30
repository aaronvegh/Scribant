#if os(macOS)
import SwiftUI

/// Health (spec 10.1): what the server says of itself, a card each, those that need someone
/// first: its version and the release that waits, its jobs, its backups, the audit chain,
/// the search index and what it stores.
struct AdminHealthPage: View {
    @Environment(AdminModel.self) private var model
    /// Whether the person is asked if they want the server upgraded.
    @State private var asking = false

    var body: some View {
        if !model.healthRead {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Brand.paper.ignoresSafeArea())
        } else {
            ScrollView {
                // Those that need someone first, each kind in its own order: in columns, so a
                // tall card moves nothing beside it.
                ColumnsLayout(least: 300, spacing: 14) {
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
                .padding(20)
            }
            .foregroundStyle(Brand.text)
            .background(Brand.paper.ignoresSafeArea())
        }
    }

    // MARK: The cards

    @ViewBuilder private var version: some View {
        if let version = model.version {
            let stage = AdminRules.upgradeStage(version)
            card("Server Version", "shippingbox", .version) {
                lead(AdminWords.upgrade(stage, version))
                switch stage {
                case .current:
                    if let read = version.readAt {
                        AdminCaption("No newer release, when it last looked: \(AdminWords.moment(read)).")
                    } else {
                        AdminCaption("It has not read its releases feed yet.")
                    }
                case .command:
                    waiting(version)
                    AdminCaption("To upgrade, run this on the server’s machine, in its folder:")
                    Text(verbatim: "./upgrade")
                        .font(.system(size: 12.5, design: .monospaced))
                        .textSelection(.enabled)
                        .padding(.horizontal, 9)
                        .padding(.vertical, 5)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(Brand.paper, in: RoundedRectangle(cornerRadius: 6, style: .continuous))
                        .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous).strokeBorder(Brand.line))
                    AdminCaption("The server can also be upgraded from here, once that is turned on at its machine.")
                    HStack(spacing: 8) {
                        releaseNotes(version.waiting?.notes.flatMap(URL.init(string:)))
                        if let how = URL(string: Product.upgradePage) {
                            Button("How to Turn It On", systemImage: "arrow.up.right") { Outside.open(how) }
                        }
                    }
                case .ready:
                    waiting(version)
                    if !model.givesRoles { AdminCaption("An Owner can install it from here.") }
                    HStack(spacing: 8) {
                        if model.givesRoles {
                            Button("Upgrade…") { asking = true }
                                .buttonStyle(.borderedProminent)
                                .tint(Brand.plum)
                                .disabled(model.busy)
                        }
                        releaseNotes(version.waiting?.notes.flatMap(URL.init(string:)))
                    }
                case .running(let upgrade):
                    VStack(alignment: .leading, spacing: 7) {
                        ForEach(AdminRules.steps(of: upgrade, away: model.serverAway)) { step($0) }
                    }
                    AdminCaption("\(AdminWords.began(upgrade, who: upgrade.askedBy.map(model.name(of:)))) You can close this window. While the new version starts, the apps show that they are offline, and then connect again.")
                case .done(let upgrade):
                    AdminFacts(facts: AdminWords.facts(of: upgrade, who: upgrade.askedBy.map(model.name(of:))))
                    releaseNotes(URL(string: Product.releasePage(upgrade.version)))
                case .failed(let upgrade):
                    if let error = upgrade.error {
                        Text(verbatim: error)
                            .font(.system(size: 12.5))
                            .foregroundStyle(AdminTone.wrong)
                            .fixedSize(horizontal: false, vertical: true)
                            .textSelection(.enabled)
                    }
                    AdminCaption(verbatim: AdminWords.after(upgrade, who: upgrade.askedBy.map(model.name(of:))))
                    HStack(spacing: 8) {
                        if model.givesRoles, version.canUpgrade == true {
                            Button("Try Again…") { asking = true }.disabled(model.busy)
                        }
                        releaseNotes(URL(string: Product.releasePage(upgrade.version)))
                    }
                }
            }
            .task(id: model.upgrading != nil) { await model.followUpgrade() }
            .sheet(isPresented: $asking) {
                AdminUpgradeSheet(to: version.waiting?.version ?? version.upgrade?.version ?? "", from: version.version)
            }
        }
    }

    /// The release that waits, and what is new in it.
    @ViewBuilder private func waiting(_ version: AdminServerVersion) -> some View {
        if let waiting = version.waiting {
            if let apps = waiting.apps {
                AdminCaption("This server runs \(version.version). The new version works with the apps from \(apps).")
            } else {
                AdminCaption("This server runs \(version.version).")
            }
            if !waiting.summary.isEmpty {
                Text(verbatim: waiting.summary).font(.system(size: 12.5)).fixedSize(horizontal: false, vertical: true)
            }
            VStack(alignment: .leading, spacing: 3) {
                ForEach(Array(waiting.changes.enumerated()), id: \.offset) { _, change in
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Text(verbatim: "•").foregroundStyle(.secondary).accessibilityHidden(true)
                        Text(verbatim: change).fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
            .font(.system(size: 12.5))
        }
    }

    @ViewBuilder private func releaseNotes(_ page: URL?) -> some View {
        if let page {
            Button("Release Notes", systemImage: "arrow.up.right") { Outside.open(page) }
        }
    }

    private func step(_ step: AdminUpgradeStep) -> some View {
        HStack(spacing: 8) {
            Group {
                switch step.state {
                case .done: Image(systemName: "checkmark.circle.fill").foregroundStyle(AdminTone.good).accessibilityLabel("Done")
                case .now: ProgressView().controlSize(.small)
                case .next: Image(systemName: "circle").foregroundStyle(.tertiary).accessibilityHidden(true)
                }
            }
            .font(.system(size: 14))
            .frame(width: 18)
            Text(verbatim: step.name)
                .font(.system(size: 13, weight: step.state == .now ? .semibold : .regular))
                .foregroundStyle(step.state == .next ? AnyShapeStyle(.secondary) : AnyShapeStyle(Brand.text))
        }
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder private var jobs: some View {
        if let stopped = model.jobs {
            card("Jobs", "tray.full", .jobs) {
                lead(String(localized: "\(model.jobsWaiting) waiting, \(stopped.count) stopped after failing."))
                ForEach(stopped) { job in
                    HStack(alignment: .top) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: job.kind).font(.system(size: 12.5, design: .monospaced))
                            Text(verbatim: AdminWords.tried(job))
                                .font(.system(size: 12))
                                .foregroundStyle(.secondary)
                            if let error = job.lastError {
                                Text(verbatim: error)
                                    .font(.system(size: 12, design: .monospaced))
                                    .foregroundStyle(AdminTone.wrong)
                                    .lineLimit(3)
                                    .textSelection(.enabled)
                            }
                        }
                        Spacer(minLength: 8)
                        Button("Run Again", systemImage: "arrow.clockwise") { Task { await model.retry(job) } }
                            .controlSize(.small)
                            .disabled(model.busy)
                    }
                }
                if let backlog = model.health?.jobs, !backlog.isEmpty {
                    AdminFacts(facts: backlog.map { AdminFact(name: $0.kind, value: $0.waiting.formatted()) })
                }
            }
        }
    }

    @ViewBuilder private var backups: some View {
        if let backups = model.backups {
            card("Backups", "archivebox", .backups) {
                lead(AdminWords.backups(backups))
                // Without what the line over them has said: that no good backup was made.
                ForEach(Array(AdminWords.warnings(of: backups).enumerated()), id: \.offset) { _, warning in
                    Text(verbatim: warning)
                        .font(.system(size: 12.5))
                        .foregroundStyle(AdminTone.wrong)
                        .fixedSize(horizontal: false, vertical: true)
                        .textSelection(.enabled)
                }
                AdminFacts(facts: [
                    AdminFacts.Fact(name: String(localized: "When"), value: AdminWords.schedule(backups.settings)),
                    AdminFacts.Fact(name: String(localized: "Where"), value: AdminWords.place(backups.settings.place)),
                    AdminFacts.Fact(name: String(localized: "Kept"), value: AdminWords.kept(backups)),
                ])
                HStack(spacing: 8) {
                    Button("Back Up Now") { Task { await model.backUpNow() } }
                        .disabled(model.busy || backups.askedAt != nil || backups.runningSince != nil)
                    Button("Backup Settings…") { model.sheet = .backups }
                }
            }
        }
    }

    @ViewBuilder private var chain: some View {
        if let chain = model.chain, let checked = model.chainChecked {
            card("Audit Log", "list.bullet.rectangle", .chain) {
                lead(AdminWords.chain(chain, checked: checked))
                Button("Check Now") { Task { await model.checkChain() } }
                    .controlSize(.small)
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
                AdminFacts(facts: [
                    AdminFacts.Fact(name: String(localized: "Files, each kept once"), value: health.contents.formatted()),
                    AdminFacts.Fact(name: String(localized: "The whole database"), value: AdminWords.size(health.databaseBytes)),
                ])
                AdminCaption("The database is every org’s on this server together.")
            }
        }
    }

    // MARK: A card

    private func lead(_ text: String) -> some View {
        Text(verbatim: text)
            .font(.system(size: 13.5, weight: .medium))
            .fixedSize(horizontal: false, vertical: true)
    }

    private func card<Content: View>(_ title: LocalizedStringKey, _ symbol: String, _ card: AdminHealthCard, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: symbol)
                    .font(.system(size: 14, weight: .medium))
                    .foregroundStyle(.secondary)
                    .frame(width: 20)
                    .accessibilityHidden(true)
                Text(title)
                    .font(.system(size: 15, weight: .semibold, design: .serif))
                    .accessibilityAddTraits(.isHeader)
                Spacer(minLength: 6)
                if let status = model.status(of: card) {
                    Pill(text: status.text, tone: status.tone, symbol: status.symbol)
                }
            }
            content()
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Brand.paperShade, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(model.standing(of: card).border))
    }
}

/// Asks whether to upgrade the server, and says what happens before it does (decision 0200).
struct AdminUpgradeSheet: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let to: String
    let from: String

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: 12) {
                Text("Upgrade This Server to \(to)?")
                    .font(.system(size: 18, weight: .bold, design: .serif))
                    .accessibilityAddTraits(.isHeader)
                Text("The server takes a backup and checks it. Then it fetches the new version and starts it.")
                    .font(.system(size: 13))
                    .fixedSize(horizontal: false, vertical: true)
                AdminNotice(
                    symbol: "clock",
                    tone: AdminTone.look,
                    lead: String(localized: "\(Product.name) is away for a minute or so."),
                    rest: String(localized: "Everyone’s apps show that they are offline while the new version starts, and then connect again. What people write meanwhile is kept, and sent then.")
                )
                AdminCaption("If the new version does not start, the server goes back to \(from). The upgrade is recorded in the audit log.")
            }
            .padding(22)
            Brand.line.frame(height: 1)
            HStack(spacing: 8) {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Upgrade") {
                    dismiss()
                    Task { await model.upgrade(to: to) }
                }
                .keyboardShortcut(.defaultAction)
            }
            .padding(14)
        }
        .foregroundStyle(Brand.text)
        .frame(width: 460)
        .background(Brand.paper)
    }
}
#endif
