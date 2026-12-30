#if os(macOS)
import SwiftUI

/// Home's window: a greeting, at most three things that need the person, each saying why,
/// and then the lists, each whole (spec 8.6, decision 0078). With more than one org on this
/// Mac, it can show every org's together, each item with its org (spec 9.4).
struct HomeWindow: View {
    @Environment(Session.self) private var session
    @Environment(Org.self) private var org
    @Environment(\.openWindow) private var openWindow
    /// Every org together, remembered for the next time.
    @AppStorage("home.everyOrg") private var everyOrg = false

    /// The orgs whose items are shown: this window's, or every org's.
    private var shown: [Org] {
        together ? session.entered : [org]
    }

    private var together: Bool {
        everyOrg && session.entered.count > 1
    }

    private var needs: [HomeTogether.Shown] {
        together ? HomeTogether.needs(sources) : org.home.needs.map { HomeTogether.Shown(org: org.id, item: $0) }
    }

    private var lists: [(list: HomeList, items: [HomeTogether.Shown])] {
        together
            ? HomeTogether.lists(sources)
            : org.home.lists.map { ($0.list, $0.items.map { HomeTogether.Shown(org: org.id, item: $0) }) }
    }

    private var sources: [HomeTogether.Source] {
        shown.map { HomeTogether.Source(org: $0.id, overview: $0.home.overview, names: $0.home.names, me: $0.home.account) }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                header
                ForEach(shown) { shown in
                    if let failure = shown.home.failure, !shown.home.loaded {
                        ContentUnavailableView(
                            together ? "Home Could Not Be Shown for \(shown.name)" : "Home Could Not Be Shown",
                            systemImage: "exclamationmark.triangle", description: Text(verbatim: failure)
                        )
                    }
                }
                let needs = needs
                if !needs.isEmpty {
                    // Side by side where there is room for them.
                    ViewThatFits(in: .horizontal) {
                        // Its width is asked for outright: a long title must not decide it.
                        HStack(alignment: .top, spacing: 12) {
                            ForEach(needs) { card($0) }
                        }
                        .frame(minWidth: 660, idealWidth: 660, maxWidth: .infinity)
                        VStack(spacing: 12) {
                            ForEach(needs) { card($0) }
                        }
                    }
                    .accessibilityElement(children: .contain)
                    .accessibilityLabel("Needs you")
                }
                let lists = lists
                ViewThatFits(in: .horizontal) {
                    HStack(alignment: .top, spacing: 16) {
                        column(lists, from: 0)
                        column(lists, from: 1)
                    }
                    .frame(minWidth: 660, idealWidth: 660, maxWidth: .infinity)
                    VStack(spacing: 16) {
                        ForEach(lists, id: \.list) { listCard($0) }
                    }
                }
            }
            .foregroundStyle(Brand.text)
            .frame(maxWidth: 880, alignment: .leading)
            .padding(.horizontal, 32)
            .padding(.vertical, 26)
            .frame(maxWidth: .infinity)
        }
        .background(Brand.paper.ignoresSafeArea())
        .tint(Brand.tint)
        .navigationTitle("Home")
        .navigationSubtitle(together ? String(localized: "Every org") : "")
        .toolbar {
            if session.entered.count > 1 {
                ToolbarItem(placement: .primaryAction) {
                    Toggle(isOn: $everyOrg) {
                        Label("Every Org", systemImage: "square.stack.3d.up")
                            .labelStyle(.titleAndIcon)
                    }
                    .help("Show every org on this Mac together")
                }
            }
        }
        // Every org's Home is read while they are shown together.
        .task(id: together ? session.entered.map(\.id) : []) {
            guard together else { return }
            for org in session.entered { await org.start(.home) }
        }
    }

    private func card(_ shown: HomeTogether.Shown) -> some View {
        HomeCard(item: shown.item, org: together ? session.org(shown.org) : nil) { open(shown) }
    }

    private func listCard(_ entry: (list: HomeList, items: [HomeTogether.Shown])) -> some View {
        HomeListCard(list: entry.list, items: entry.items, orgs: together ? session.entered : [], open: open)
    }

    /// Every other list, so that two columns hold them in their order.
    private func column(_ lists: [(list: HomeList, items: [HomeTogether.Shown])], from first: Int) -> some View {
        VStack(spacing: 16) {
            ForEach(Array(lists.enumerated()).filter { $0.offset % 2 == first }.map(\.element), id: \.list) { entry in
                listCard(entry)
            }
        }
        .frame(maxWidth: .infinity, alignment: .top)
    }

    /// The org, or every org shown, as the header names them.
    private var orgNames: String {
        shown.map(\.name).formatted(.list(type: .and))
    }

    private var loaded: Bool {
        shown.allSatisfy(\.home.loaded)
    }

    private var header: some View {
        // The greeting follows the time of day while the window stays open.
        TimelineView(.everyMinute) { time in
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 8) {
                    AppGlyph(app: .home, size: 24)
                    Text("Home").font(.system(size: 15, weight: .bold, design: .serif))
                    Text(verbatim: "\(orgNames) · \(time.date.formatted(.dateTime.weekday(.wide).month(.wide).day()))")
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(.secondary)
                }
                .accessibilityElement(children: .combine)
                DemoLine(account: org.account, size: 12.5)
                Text(verbatim: HomeWords.greeting(at: time.date, name: org.home.account?.userName ?? ""))
                    .font(.system(size: 32, weight: .bold, design: .serif))
                    .accessibilityAddTraits(.isHeader)
                Text(verbatim: HomeWords.summary(needs: needs.count, loaded: loaded))
                    .font(.system(size: 15))
                    .foregroundStyle(.secondary)
                GoldRule()
            }
        }
    }

    /// Opens an item in its org's window of the app that shows it.
    private func open(_ shown: HomeTogether.Shown) {
        guard let org = session.org(shown.org) else { return }
        let item = shown.item
        Task {
            switch item.target {
            case .conversation(let id):
                await org.start(.chat)
                org.chat.selection = id
                openWindow(.chat, of: org.id)
            case .mail(let conversation, let mailbox):
                openWindow(id: "mail-message", value: MailMessageRef(account: org.id, conversation: conversation, mailbox: mailbox))
            case .issue(let issue):
                await org.start(.issues)
                openWindow(.issues, of: org.id)
                org.issues.reveal(issue)
            case .document(let item):
                // A document opens in a window of its own; a file is shown where it is, in Docs.
                if item.kind == "doc" {
                    DocumentOpener(openWindow: openWindow, org: org.id).open(item.id)
                } else {
                    await org.start(.docs)
                    org.docs.reveal(item.id, in: item.parent)
                    openWindow(.docs, of: org.id)
                }
            }
        }
    }
}

/// Something that needs the person: what it is, why it is here, and the way to it.
private struct HomeCard: View {
    let item: HomeItem
    /// Its org, where every org's are shown together.
    let org: Org?
    let open: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 9) {
                AppGlyph(app: item.app, size: 28)
                Text(verbatim: item.title)
                    .font(.system(size: 15, weight: .semibold, design: .serif))
                    .lineLimit(2)
            }
            if !item.detail.isEmpty {
                Text(verbatim: item.detail)
                    .font(.system(size: 13))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
            HStack {
                Button("Open \(item.app.title)", action: open)
                    .accessibilityLabel("Open \(item.app.title): \(item.title)")
                if let org {
                    Spacer()
                    OrgBadge(org: org)
                }
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, minHeight: 132, alignment: .topLeading)
        .card()
    }
}

/// One of Home's lists: its name, and its items, each opening where it is.
private struct HomeListCard: View {
    let list: HomeList
    let items: [HomeTogether.Shown]
    /// The orgs, where every org's items are shown together; each row names its own.
    let orgs: [Org]
    let open: (HomeTogether.Shown) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(verbatim: HomeWords.title(of: list))
                .font(.system(size: 17, weight: .semibold, design: .serif))
                .padding(.horizontal, 6)
                .padding(.bottom, 6)
                .accessibilityAddTraits(.isHeader)
            ForEach(items) { shown in
                HomeRow(item: shown.item, org: orgs.first { $0.id == shown.org }) { open(shown) }
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 16)
        .frame(maxWidth: .infinity, alignment: .topLeading)
        .card()
    }
}

private struct HomeRow: View {
    let item: HomeItem
    let org: Org?
    let open: () -> Void
    @State private var hovered = false

    var body: some View {
        Button(action: open) {
            HStack(alignment: .top, spacing: 10) {
                AppGlyph(app: item.app, size: 22)
                VStack(alignment: .leading, spacing: 1) {
                    Text(verbatim: item.title)
                        .font(.system(size: 14, weight: item.bold ? .bold : .regular))
                        .lineLimit(1)
                    HStack(spacing: 6) {
                        if let org { OrgBadge(org: org) }
                        if !item.detail.isEmpty {
                            Text(verbatim: item.detail)
                                .font(.system(size: 12.5))
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                    }
                }
                Spacer(minLength: 6)
                if let at = item.at {
                    Text(verbatim: MailWords.short(at))
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                }
            }
            .padding(.horizontal, 6)
            .padding(.vertical, 5)
            .rowHighlight(selected: false, hovered: hovered)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovered = $0 }
        .accessibilityElement(children: .combine)
    }
}
#endif
