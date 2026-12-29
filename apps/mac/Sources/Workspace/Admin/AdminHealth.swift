#if os(macOS)
import SwiftUI

/// Health (spec 10.1): what the server says of itself, a card each, those that need someone
/// first: its version and the release that waits, its jobs, its backups, the audit chain,
/// the search index and what it stores.
struct AdminHealthPage: View {
    @Environment(AdminModel.self) private var model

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

    private func standing(_ card: AdminHealthCard) -> AdminStanding {
        model.standing(of: card)
    }

    // MARK: The cards

    @ViewBuilder private var version: some View {
        if let version = model.version {
            card("Server Version", "shippingbox", standing(.version)) {
                if let waiting = version.waiting {
                    lead(String(localized: "Version \(waiting.version) is ready to install."))
                    AdminCaption("This server runs \(version.version).")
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
                    if let apps = waiting.apps {
                        AdminCaption("Works with the apps from version \(apps). On the server’s machine, in its folder:")
                    } else {
                        AdminCaption("On the server’s machine, in its folder:")
                    }
                    Text(verbatim: "./upgrade")
                        .font(.system(size: 12.5, design: .monospaced))
                        .textSelection(.enabled)
                        .padding(.horizontal, 9)
                        .padding(.vertical, 5)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(Brand.paper, in: RoundedRectangle(cornerRadius: 6, style: .continuous))
                        .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous).strokeBorder(Brand.line))
                    if let notes = waiting.notes.flatMap(URL.init(string:)) {
                        Button("Read the Release Notes", systemImage: "arrow.up.right") { Outside.open(notes) }
                            .controlSize(.small)
                    }
                } else {
                    lead(String(localized: "This server runs \(version.version)."))
                    if let read = version.readAt {
                        AdminCaption("No newer release, when it last looked: \(AdminWords.moment(read)).")
                    } else {
                        AdminCaption("It has not read its releases feed yet.")
                    }
                }
            }
        }
    }

    @ViewBuilder private var jobs: some View {
        if let stopped = model.jobs {
            card("Jobs", "tray.full", standing(.jobs)) {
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
            card("Backups", "archivebox", standing(.backups)) {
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
            card("Audit Log", "list.bullet.rectangle", standing(.chain)) {
                lead(AdminWords.chain(chain, checked: checked))
                Button("Check Now") { Task { await model.checkChain() } }
                    .controlSize(.small)
                    .disabled(model.busy)
            }
        }
    }

    @ViewBuilder private var index: some View {
        if let health = model.health {
            card("Search Index", "magnifyingglass", standing(.index)) {
                lead(health.indexBehind == 0 ? String(localized: "Up to date.") : String(localized: "\(health.indexBehind) changes behind."))
            }
        }
    }

    @ViewBuilder private var storage: some View {
        if let health = model.health {
            card("Storage", "internaldrive", standing(.storage)) {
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

    private func card<Content: View>(_ title: LocalizedStringKey, _ symbol: String, _ standing: AdminStanding, @ViewBuilder content: () -> Content) -> some View {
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
                if let status = standing.status {
                    Pill(text: status.text, tone: status.tone, symbol: status.symbol)
                }
            }
            content()
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Brand.paperShade, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(standing.border))
    }
}
#endif
