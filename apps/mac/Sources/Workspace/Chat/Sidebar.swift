#if os(macOS)
import SwiftUI

struct Sidebar: View {
    @Environment(ChatModel.self) private var model
    @OrgSidebarColour private var colour
    @AppStorage("showTimings") private var showTimings = false

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 1) {
                    SidebarItem(symbol: "square.and.pencil", title: String(localized: "New Conversation"), selected: false) {
                        model.startingConversation = true
                    }
                    SidebarItem(symbol: "plus.bubble", title: String(localized: "New Channel"), selected: false) {
                        model.makingChannel = true
                    }
                    SidebarItem(symbol: "bookmark", title: String(localized: "Saved"), selected: model.showingSaved) {
                        model.search = ""
                        model.openSaved()
                    }
                    ForEach(model.sections) { section in
                        SectionHeader(section: section)
                        if model.isOpen(section.id) {
                            ForEach(section.rows) { entry in
                                SidebarRow(entry: entry, showsSpace: section.id == "starred")
                                    .id(section.id == "starred" ? "starred-" + entry.id : entry.id)
                            }
                            if section.more > 0 {
                                Button("Show \(section.more) More") { model.everyDirect = true }
                                    .buttonStyle(.plain)
                                    .font(.system(size: 12.5))
                                    .opacity(0.6)
                                    .padding(.horizontal, 8)
                                    .padding(.vertical, 5)
                            }
                        }
                    }
                }
                .padding(.horizontal, 10)
                .padding(.bottom, 12)
            }
            .onChange(of: model.revealed) { _, id in
                if let id { proxy.scrollTo(id) }
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) { header }
        .safeAreaInset(edge: .bottom, spacing: 0) { status }
        .foregroundStyle(Brand.cream)
        .background(colour.fill.ignoresSafeArea())
        .environment(\.colorScheme, .dark)
    }

    private var header: some View {
        @Bindable var model = model
        return SidebarHeader(app: .chat, org: model.orgName, filter: $model.filter, filtering: "Filter Channels")
    }

    private var status: some View {
        VStack(alignment: .leading, spacing: 2) {
            if showTimings, !model.timing.isEmpty {
                Text(model.timing).monospacedDigit()
            }
        }
        .font(.caption)
        .opacity(0.7)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
    }
}

private struct SectionHeader: View {
    @Environment(ChatModel.self) private var model
    let section: ChatModel.Section
    @State private var hovered = false

    var body: some View {
        Button {
            model.toggle(section.id)
        } label: {
            HStack(spacing: 4) {
                Text(section.title.uppercased())
                    .font(.system(size: 11, weight: .semibold))
                    .tracking(0.7)
                    .lineLimit(1)
                Image(systemName: "chevron.right")
                    .font(.system(size: 8, weight: .bold))
                    .rotationEffect(.degrees(model.isOpen(section.id) ? 90 : 0))
                    .opacity(hovered || !model.isOpen(section.id) ? 1 : 0)
                Spacer(minLength: 0)
            }
            .opacity(0.6)
            .padding(.horizontal, 8)
            .padding(.top, 16)
            .padding(.bottom, 5)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovered = $0 }
        .accessibilityLabel(section.title)
        .accessibilityAddTraits(.isHeader)
    }
}

private struct SidebarRow: View {
    @Environment(ChatModel.self) private var model
    let entry: Entry
    let showsSpace: Bool
    @State private var hovered = false

    var body: some View {
        let selected = model.selection == entry.id && !model.showingSaved
        let loud = selected || entry.unread > 0
        Button {
            model.closeSaved()
            model.selection = entry.id
        } label: {
            HStack(spacing: 8) {
                Group {
                    if entry.isDirect {
                        Avatar(id: entry.participants.first { $0 != model.account?.user } ?? entry.id, name: model.title(of: entry), size: 18)
                    } else if entry.kind == "private" {
                        Image(systemName: "lock.fill").font(.system(size: 10))
                    } else if entry.kind == "announcement" {
                        Image(systemName: "megaphone.fill").font(.system(size: 10))
                    } else {
                        Text("#").font(.system(size: 15, weight: .medium, design: .rounded))
                    }
                }
                .frame(width: 18)
                .opacity(entry.isDirect ? 1 : 0.65)
                Text(model.title(of: entry))
                    .fontWeight(entry.unread > 0 ? .semibold : .regular)
                    .lineLimit(1)
                if showsSpace, let space = entry.spaceName {
                    Text(space)
                        .font(.system(size: 12))
                        .opacity(0.55)
                        .lineLimit(1)
                }
                Spacer(minLength: 4)
                if entry.unread > 0 {
                    Text(entry.mentions > 0 ? "@\(entry.mentions)" : "\(entry.unread)")
                        .font(.system(size: 11, weight: .bold))
                        .monospacedDigit()
                        .foregroundStyle(entry.mentions > 0 ? Brand.cream : Brand.ink)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 1.5)
                        .background(entry.mentions > 0 ? Brand.red : Brand.gold, in: Capsule())
                }
            }
            .font(.system(size: 13.5))
            .opacity(loud ? 1 : 0.82)
            .padding(.horizontal, 8)
            .padding(.vertical, 5)
            .background(.white.opacity(selected ? 0.2 : hovered ? 0.08 : 0), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovered = $0 }
        .accessibilityAddTraits(selected ? .isSelected : [])
        .contextMenu {
            if entry.joined || entry.isDirect {
                Button(entry.starred ? "Remove Star" : "Star") { model.toggleStar(entry) }
            }
            if !entry.isDirect, !entry.archived {
                if !entry.joined {
                    Button("Join Channel") { model.join(entry) }
                } else if !model.isHome(entry) {
                    Button("Leave Channel\(entry.kind == "private" ? "…" : "")") { model.leave(entry) }
                }
            }
        }
    }
}
#endif
