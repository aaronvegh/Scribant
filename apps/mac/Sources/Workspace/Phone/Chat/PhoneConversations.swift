#if os(iOS)
import SwiftUI

/// The conversations, as the Mac's sidebar: the org's colour, its top, and sections in small
/// capitals. On the iPhone each row also shows the newest message and its time, as Messages
/// does.
struct PhoneConversations: View {
    @Environment(ChatModel.self) private var model
    /// Whether rows show the newest message: on the iPhone, where the list fills the screen.
    let detailed: Bool

    var body: some View {
        @Bindable var model = model
        // Rows are chosen by a tap, not by the list's selection: on the iPad that also gives the
        // row the keyboard's focus, drawn as a square ring around the lighter fill.
        List {
            ListTop(app: .chat, filter: $model.filter, filtering: "Filter Channels")
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
                .listRowInsets(EdgeInsets(top: 4, leading: 20, bottom: 8, trailing: 20))
            if !model.loaded {
                ProgressView()
                    .frame(maxWidth: .infinity)
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
            }
            ForEach(model.sections) { section in
                Section {
                    ForEach(section.rows) { entry in
                        PhoneConversationItem(entry: entry, detailed: detailed, showsSpace: section.id == "starred")
                            .id(section.id == "starred" ? "starred-" + entry.id : entry.id)
                    }
                    if section.more > 0 {
                        Button("Show \(section.more) More") { model.everyDirect = true }
                            .font(.subheadline)
                            .foregroundStyle(Brand.cream.opacity(0.7))
                            .listRowBackground(Color.clear)
                            .listRowSeparator(.hidden)
                            .listRowInsets(EdgeInsets(top: 4, leading: 20, bottom: 4, trailing: 20))
                    }
                } header: {
                    Text(section.title.uppercased())
                        .font(.caption.weight(.semibold))
                        .tracking(0.8)
                        .foregroundStyle(Brand.cream.opacity(0.6))
                        .padding(.top, 10)
                        .accessibilityLabel(section.title)
                        .accessibilityAddTraits(.isHeader)
                }
            }
        }
        .listStyle(.plain)
        .listSectionSpacing(4)
        .modifier(SidebarLook())
        .navigationTitle("Chat")
        .toolbarTitleDisplayMode(.inline)
        .toolbar {
            // The list's own top names the app; the bar holds only its buttons.
            ToolbarItem(placement: .principal) { Color.clear.frame(width: 1, height: 1) }
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button("Saved", systemImage: model.showingSaved ? "bookmark.fill" : "bookmark") {
                    model.search = ""
                    model.openSaved()
                }
                .disabled(!model.loaded)
                Menu("New", systemImage: "square.and.pencil") {
                    Button("New Conversation", systemImage: "square.and.pencil") { model.startingConversation = true }
                    Button("New Channel", systemImage: "plus.bubble") { model.makingChannel = true }
                }
                .disabled(!model.loaded)
            }
        }
    }
}

/// A conversation in the list, with its swipes and its menu.
private struct PhoneConversationItem: View {
    @Environment(ChatModel.self) private var model
    let entry: Entry
    let detailed: Bool
    let showsSpace: Bool

    private var selected: Bool { !detailed && model.selection == entry.id && !model.showingSaved }

    var body: some View {
        PhoneConversationRow(entry: entry, detailed: detailed, showsSpace: showsSpace)
            .contentShape(Rectangle())
            .onTapGesture {
                model.closeSaved()
                model.selection = entry.id
            }
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("conversation " + model.title(of: entry))
            .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
            .accessibilityAction(named: "Open") {
                model.closeSaved()
                model.selection = entry.id
            }
            .listRowBackground(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .fill(.white.opacity(selected ? 0.2 : 0))
                    .padding(.horizontal, 10)
            )
            .listRowSeparator(.hidden)
            .listRowInsets(EdgeInsets(top: detailed ? 7 : 2, leading: 20, bottom: detailed ? 7 : 2, trailing: 20))
            .swipeActions(edge: .trailing) {
                if entry.unread > 0, entry.last != nil {
                    Button("Mark Read", systemImage: "checkmark.message") { model.markRead(entry) }
                        .tint(Brand.green)
                }
            }
            .swipeActions(edge: .leading) {
                if entry.joined || entry.isDirect {
                    Button(entry.starred ? "Remove Star" : "Star", systemImage: entry.starred ? "star.slash" : "star") { model.toggleStar(entry) }
                        .tint(Brand.gold)
                }
            }
            // The lifted row is a card of its own in the sidebar's colour: lifted in place, the
            // row is transparent and wider than the column, so what is behind showed through it.
            .contextMenu { menu } preview: {
                // Drawn apart from the row, without what the list gives it: the model is handed in.
                PhoneConversationRow(entry: entry, detailed: true, showsSpace: showsSpace)
                    .padding(14)
                    .frame(width: 340)
                    .modifier(PreviewCard())
                    .environment(model)
            }
    }

    @ViewBuilder private var menu: some View {
        if entry.unread > 0, entry.last != nil {
            Button("Mark Read", systemImage: "checkmark.message") { model.markRead(entry) }
        }
        if entry.joined || entry.isDirect {
            Button(entry.starred ? "Remove Star" : "Star", systemImage: entry.starred ? "star.slash" : "star") { model.toggleStar(entry) }
        }
        if !entry.isDirect, !entry.archived {
            if !entry.joined {
                Button("Join Channel", systemImage: "plus.circle") { model.join(entry) }
            } else if !model.isHome(entry) {
                Divider()
                Button(entry.kind == "private" ? "Leave Channel…" : "Leave Channel", systemImage: "rectangle.portrait.and.arrow.right", role: .destructive) { model.leave(entry) }
            }
        }
    }
}

/// The lifted row's card: the sidebar's colour, cream type.
private struct PreviewCard: ViewModifier {
    @OrgSidebarColour private var colour

    func body(content: Content) -> some View {
        content
            .foregroundStyle(Brand.cream)
            .background(colour.fill)
            .environment(\.colorScheme, .dark)
    }
}

struct PhoneConversationRow: View {
    @Environment(ChatModel.self) private var model
    let entry: Entry
    /// The iPhone's list shows the newest message and its time under each name.
    let detailed: Bool
    let showsSpace: Bool

    var body: some View {
        let loud = entry.unread > 0
        HStack(spacing: detailed ? 12 : 10) {
            mark
            if detailed {
                VStack(alignment: .leading, spacing: 3) {
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        name(loud: loud)
                        Spacer(minLength: 4)
                        if let when = entry.lastMessageAt {
                            Text(verbatim: MailWords.short(when))
                                .font(.footnote)
                                .opacity(0.6)
                        }
                    }
                    HStack(alignment: .firstTextBaseline) {
                        Text(verbatim: preview)
                            .font(.subheadline)
                            .opacity(0.7)
                            .lineLimit(2)
                        Spacer(minLength: 4)
                        count
                    }
                }
            } else {
                name(loud: loud)
                Spacer(minLength: 4)
                count
            }
        }
        .foregroundStyle(Brand.cream)
        .opacity(loud ? 1 : 0.85)
    }

    /// The newest message, as Messages shows it: who said it in a channel, and its words.
    private var preview: String {
        guard let last = entry.last else {
            if !entry.joined, !entry.isDirect { return String(localized: "Not joined") }
            return entry.topic ?? ""
        }
        if last.notice != nil {
            return model.noticeText(last.notice, subject: last.noticeSubject, text: last.noticeText, by: last.author)
        }
        let words = last.words.isEmpty
            ? (last.files == 1 ? String(localized: "A file") : String(localized: "\(last.files) files"))
            : last.words
        if last.author == model.me { return String(localized: "You: \(words)") }
        // In a conversation with one other, who said it goes without saying.
        if entry.isDirect, entry.participants.count <= 1 { return words }
        let first = model.name(of: last.author).split(separator: " ").first.map(String.init) ?? model.name(of: last.author)
        return "\(first): \(words)"
    }

    private func name(loud: Bool) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Text(verbatim: model.title(of: entry))
                .font(.body.weight(loud ? .semibold : .regular))
                .lineLimit(1)
            if showsSpace, let space = entry.spaceName {
                Text(verbatim: space)
                    .font(.footnote)
                    .opacity(0.55)
                    .lineLimit(1)
            }
        }
    }

    @ViewBuilder private var mark: some View {
        let side: CGFloat = detailed ? 44 : 26
        let others = entry.participants.filter { $0 != model.me }
        if entry.isDirect, others.count >= 2 {
            ZStack(alignment: .bottomTrailing) {
                Avatar(id: others[0], name: model.name(of: others[0]), size: side * 0.7)
                    .frame(width: side, height: side, alignment: .topLeading)
                Avatar(id: others[1], name: model.name(of: others[1]), size: side * 0.7)
                    .overlay(RoundedRectangle(cornerRadius: side * 0.21, style: .continuous).strokeBorder(Brand.cream.opacity(0.5), lineWidth: 1.5))
            }
            .accessibilityHidden(true)
        } else if entry.isDirect {
            Avatar(id: others.first ?? model.me, name: model.title(of: entry), size: side)
        } else {
            Group {
                switch entry.kind {
                case "private": Image(systemName: "lock.fill").font(.system(size: side * 0.38))
                case "announcement": Image(systemName: "megaphone.fill").font(.system(size: side * 0.38))
                default: Text(verbatim: "#").font(.system(size: side * 0.55, weight: .medium, design: .rounded))
                }
            }
            .opacity(0.75)
            .frame(width: side, height: side)
            .background(.white.opacity(detailed ? 0.1 : 0), in: RoundedRectangle(cornerRadius: side * 0.3, style: .continuous))
            .accessibilityHidden(true)
        }
    }

    /// The Mac's counts: mentions as @n in red, the rest in gold.
    @ViewBuilder private var count: some View {
        if entry.unread > 0 {
            Text(verbatim: entry.mentions > 0 ? "@\(entry.mentions)" : "\(entry.unread)")
                .font(.footnote.weight(.bold))
                .monospacedDigit()
                .foregroundStyle(entry.mentions > 0 ? Brand.cream : Brand.ink)
                .padding(.horizontal, 8)
                .padding(.vertical, 2)
                .background(entry.mentions > 0 ? Brand.red : Brand.gold, in: Capsule())
                .accessibilityLabel(entry.mentions > 0 ? "\(entry.mentions) mentions" : "\(entry.unread) unread")
        }
    }
}
#endif
