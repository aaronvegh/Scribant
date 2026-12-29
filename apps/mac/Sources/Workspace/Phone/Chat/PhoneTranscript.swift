#if os(iOS)
import SwiftUI

/// A conversation: its messages on the page's paper, and the composer floating on glass over
/// them, as Messages' does.
struct PhoneTranscript: View {
    @Environment(ChatModel.self) private var model
    @Environment(\.pushChat) private var push
    @Environment(\.phoneLayout) private var layout
    let entry: Entry
    /// Whether a thread, the details or what is pinned go beside it, in the iPad's inspector;
    /// otherwise they are pushed.
    let beside: Bool
    @State private var position = ScrollPosition(edge: .bottom)

    private var title: String {
        entry.isDirect ? model.title(of: entry) : "#" + model.title(of: entry)
    }

    var body: some View {
        ScrollView {
            // Not lazy: a conversation shows its newest fifty, and more only when asked. With
            // every row's real height, it settles exactly at its end, and stays there as the
            // keyboard comes up; a lazy stack guesses the heights of rows not yet made, and
            // settled short of the end or past it (Aaron, 2026-12-22).
            VStack(alignment: .leading, spacing: 0) {
                if model.hasEarlier {
                    Button("Show Earlier Messages") { model.showEarlier() }
                        .font(.subheadline.weight(.medium))
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 12)
                } else if model.conversation != nil {
                    PhoneBeginning(entry: entry, title: title)
                }
                ForEach(model.shown) { item in
                    PhoneMessageRow(item: item, inThread: false)
                }
            }
            .scrollTargetLayout()
            .frame(maxWidth: 720, alignment: .leading)
            .padding(.bottom, 8)
            .frame(maxWidth: .infinity)
        }
        .defaultScrollAnchor(.bottom)
        .scrollPosition($position)
        .modifier(PutsKeyboardAway())
        .onChange(of: entry.id) {
            if model.landed == nil { position.scrollTo(edge: .bottom) } else { showLanded() }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            VStack(spacing: 0) {
                PhoneTypingLine()
                Group {
                    if entry.archived {
                        PhoneArchivedBar(entry: entry)
                    } else if !entry.joined, !entry.isDirect {
                        PhoneJoinBar(entry: entry, title: title)
                    } else {
                        PhoneComposer(prompt: String(localized: "Message \(title)"), target: entry.id, edits: Set(model.shown.map(\.id)))
                    }
                }
                .frame(maxWidth: 720 + 24)
            }
            .frame(maxWidth: .infinity)
        }
        .onAppear { showLanded() }
        .onChange(of: model.landed) { showLanded() }
        .onChange(of: model.shown.count) { showLanded() }
        .holding(
            model.holding,
            what: title,
            why: entry.isDirect
                ? ThisDevice.says(
                    mac: String(localized: "This Mac keeps your direct conversations. You can read this one when the Mac is online."),
                    pad: String(localized: "This iPad keeps your direct conversations. You can read this one when the iPad is online."),
                    phone: String(localized: "This iPhone keeps your direct conversations. You can read this one when the iPhone is online.")
                )
                : ThisDevice.says(
                    mac: String(localized: "This Mac keeps the channels you’ve joined. You can read this one when the Mac is online."),
                    pad: String(localized: "This iPad keeps the channels you’ve joined. You can read this one when the iPad is online."),
                    phone: String(localized: "This iPhone keeps the channels you’ve joined. You can read this one when the iPhone is online.")
                )
        )
        .background(Brand.paper.ignoresSafeArea())
        .onChange(of: model.shown.last?.id) {
            if model.shown.last?.mine == true, model.landed == nil {
                position.scrollTo(edge: .bottom)
            }
            model.markRead()
        }
        .navigationTitle(title)
        .toolbarTitleDisplayMode(.inline)
        .toolbarVisibility(.hidden, for: .tabBar)
        .toolbar {
            ToolbarItem(placement: .principal) {
                PhoneHeading(title: title, subtitle: entry.topic ?? entry.spaceName)
            }
            ToolbarItemGroup(placement: .topBarTrailing) {
                // Starred, the conversation is kept at the top of the list; the screen stays
                // as it is (Aaron, 2026-12-22).
                if entry.joined || entry.isDirect {
                    Button(entry.starred ? "Remove Star" : "Star", systemImage: entry.starred ? "star.fill" : "star") { model.toggleStar(entry) }
                        .tint(entry.starred ? Brand.gold : nil)
                }
                Menu("Conversation", systemImage: "ellipsis") { menu }
                    // In the wide layout the details, or what is pinned, float over the
                    // conversation from here: the list and the conversation keep their places
                    // (Aaron, 2026-12-22).
                    .popover(isPresented: aside, arrowEdge: .top) {
                        NavigationStack {
                            if model.showingPins {
                                PhonePinned(entry: entry)
                            } else {
                                PhoneDetails(entry: entry)
                            }
                        }
                        .frame(idealWidth: 380, idealHeight: 640)
                        .presentationCompactAdaptation(.popover)
                        .environment(\.phoneLayout, layout)
                    }
            }
        }
    }

    /// Whether the details or what is pinned float over the conversation, as in the wide layout.
    private var aside: Binding<Bool> {
        Binding(get: { layout == .wide && (model.detailsOpen || model.showingPins) }, set: { open in
            if !open {
                model.closeDetails()
                model.closePins()
            }
        })
    }

    @ViewBuilder private var menu: some View {
        Button(entry.isDirect ? "Details" : "Channel Details", systemImage: "info.circle") { model.showDetails() }
        Button("Pinned Messages", systemImage: "pin") { model.openPins() }
        Button("Search in Conversation", systemImage: "magnifyingglass") {
            model.scope = .conversation
            push(.search)
        }
        if let level = model.openLevel {
            Picker(selection: Binding(get: { level.chosen ?? "" }, set: { model.setLevel($0.isEmpty ? nil : $0, for: entry) })) {
                Text("As in Settings: \(Text(PhoneLevels.title(of: NotificationPreferences.Level(rawValue: level.inherited) ?? .mentions)))").tag("")
                ForEach(NotificationPreferences.Level.allCases) { choice in
                    Text(PhoneLevels.title(of: choice)).tag(choice.rawValue)
                }
            } label: {
                Label("Notify Me About", systemImage: level.chosen == NotificationPreferences.Level.nothing.rawValue ? "bell.slash" : "bell")
            }
            .pickerStyle(.menu)
        }
        if !entry.isDirect, !entry.archived, entry.joined, !model.isHome(entry) {
            Divider()
            Button(entry.kind == "private" ? "Leave Channel…" : "Leave Channel", systemImage: "rectangle.portrait.and.arrow.right", role: .destructive) { model.leave(entry) }
        }
    }

    private func showLanded() {
        guard let landed = model.landed, model.shown.contains(where: { $0.id == landed }) else { return }
        // Once the rows are laid out: a conversation just opened is still settling at its end.
        Task {
            try? await Task.sleep(for: .milliseconds(120))
            guard model.landed == landed else { return }
            withAnimation { position.scrollTo(id: landed, anchor: .center) }
        }
    }
}

/// How each level of notifications is named.
enum PhoneLevels {
    static func title(of level: NotificationPreferences.Level) -> LocalizedStringKey {
        switch level {
        case .everything: "Everything"
        case .mentions: "Mentions and direct messages"
        case .nothing: "Nothing"
        }
    }
}

/// A screen's title in the bar, in the Mac's serif, with a line under it.
struct PhoneHeading: View {
    let title: String
    let subtitle: String?

    var body: some View {
        VStack(spacing: 0) {
            Text(verbatim: title).font(.heading(18)).lineLimit(1)
            if let subtitle, !subtitle.isEmpty {
                Text(verbatim: subtitle).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }
}

/// Where a conversation begins, as on the Mac: the gold rule, the name in the serif, the topic.
private struct PhoneBeginning: View {
    let entry: Entry
    let title: String

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            GoldRule()
            Text(verbatim: title)
                .font(.heading(32))
            if let topic = entry.topic, !topic.isEmpty {
                Text(verbatim: topic)
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            Text(entry.isDirect ? "This is where your conversation begins." : "This is where \(title) begins.")
                .font(.footnote)
                .foregroundStyle(.tertiary)
        }
        .foregroundStyle(Brand.text)
        .padding(.horizontal, 16)
        .padding(.top, 24)
        .padding(.bottom, 6)
    }
}

// MARK: A message

struct PhoneMessageRow: View {
    @Environment(ChatModel.self) private var model
    @Environment(\.horizontalSizeClass) private var size
    let item: Shown
    let inThread: Bool
    @State private var choosingEmoji = false
    /// The person whose card is open: the author, from their picture, or someone mentioned.
    @State private var pictured: PersonRef?
    @State private var mentioned: PersonRef?
    @Environment(\.openURL) private var openURL

    private var message: Message { item.message }
    private var name: String { model.name(of: message.author) }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let day = item.day, !inThread { PhoneDaySeparator(day: day) }
            if item.firstUnread { PhoneUnreadSeparator() }
            if message.notice != nil {
                PhoneNoticeLine(text: model.noticeText(message), time: message.createdAt)
            } else {
                said
                    // The picture's trailing edge, where the row begins a run: 16 of margin
                    // and 12 above it, and 36 across.
                    .modifier(PhoneShowsPersonCard(person: $pictured, picture: CGRect(x: 52, y: 30, width: 1, height: 1)))
                    .modifier(PhoneShowsPersonCard(person: $mentioned, picture: nil))
                    // The menu and its preview are drawn apart from the row, without what the
                    // row's surroundings give it: the model is handed to them.
                    .contextMenu {
                        PhoneMessageMenu(message: message, inThread: inThread, chooseEmoji: { choosingEmoji = true })
                            .environment(model)
                    } preview: {
                        said
                            .frame(width: 340)
                            .padding(.bottom, 12)
                            .background(Brand.paper)
                            .environment(model)
                    }
            }
        }
        .opacity(message.pending ? 0.55 : 1)
        .sheet(isPresented: $choosingEmoji) {
            PhoneEmojiPicker { emoji in
                choosingEmoji = false
                model.react(message, emoji)
            }
        }
    }

    private var said: some View {
        HStack(alignment: .top, spacing: 10) {
            if item.startsRun {
                Button {
                    if model.people[message.author] != nil { pictured = PersonRef(id: message.author) }
                } label: {
                    Avatar(id: message.author, name: name, size: 36)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text("About \(name)"))
            } else {
                Color.clear.frame(width: 36, height: 1)
            }
            VStack(alignment: .leading, spacing: 4) {
                MessageMarks(message: message)
                if item.startsRun {
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Text(verbatim: name).fontWeight(.semibold)
                        Text(message.createdAt, format: .dateTime.hour().minute())
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                        if message.edited {
                            Text("edited").font(.footnote).foregroundStyle(.tertiary)
                        }
                    }
                }
                RichTextView(blocks: item.blocks)
                    .font(.body)
                    .foregroundStyle(Brand.text)
                    .fixedSize(horizontal: false, vertical: true)
                    // A mention of a person opens their card; any other link goes on as the
                    // window opens it.
                    .environment(\.openURL, OpenURLAction { url in
                        guard let person = PersonLink.person(of: url) else {
                            openURL(url)
                            return .handled
                        }
                        if model.people[person] != nil { mentioned = PersonRef(id: person) }
                        return .handled
                    })
                PhoneMessageAttachments(message: message)
                PhoneMessageExtras(item: item, inThread: inThread)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 16)
        .padding(.top, item.startsRun ? 12 : 3)
        .padding(.bottom, 1)
        .background(marked ? Brand.tint.opacity(0.1) : .clear)
        .animation(.easeOut(duration: 0.4), value: marked)
        .contentShape(.rect)
    }

    /// Being changed, or the one a search led to.
    private var marked: Bool {
        model.editing == message.id || (model.landed == message.id && !inThread)
    }
}

/// What can be done with a message, held down: a row of reactions, then the rest.
struct PhoneMessageMenu: View {
    @Environment(ChatModel.self) private var model
    let message: Message
    let inThread: Bool
    let chooseEmoji: () -> Void

    var body: some View {
        ControlGroup {
            ForEach(["👍", "❤️", "😂", "🎉", "👀"], id: \.self) { emoji in
                Button(emoji) { model.react(message, emoji) }
            }
            Button("Add Reaction", systemImage: "face.smiling", action: chooseEmoji)
        }
        .controlGroupStyle(.compactMenu)
        if !inThread {
            Button("Reply in Thread", systemImage: "bubble.left.and.text.bubble.right") { model.openThread(message) }
        }
        Button("Copy Text", systemImage: "doc.on.doc") { Clipboard.copy(Block.plain(of: message.body)) }
        Button("Copy Link", systemImage: "link") { model.copyLink(message) }
        if !message.pending {
            Divider()
            Button(message.pinned ? "Unpin from Conversation" : "Pin to Conversation", systemImage: message.pinned ? "pin.slash" : "pin") { model.pin(message) }
            Button(message.saved ? "Remove from Saved" : "Save for Later", systemImage: message.saved ? "bookmark.slash" : "bookmark") { model.toggleSaved(message) }
            PhoneRemindMenu(message: message.id, reminded: message.reminder != nil)
            if !inThread, model.conversation?.messages.first?.id != message.id {
                Button("Mark Unread from Here", systemImage: "envelope.badge") { model.markUnread(from: message) }
            }
        }
        if model.canEdit(message) || model.canDelete(message) {
            Divider()
            if model.canEdit(message) {
                Button("Edit Message", systemImage: "pencil") { model.beginEdit(message) }
            }
            if model.canDelete(message) {
                Button("Delete Message…", systemImage: "trash", role: .destructive) { model.deleting = message }
            }
        }
    }
}

/// Remind Me: a few times soon, or one chosen.
struct PhoneRemindMenu: View {
    @Environment(ChatModel.self) private var model
    let message: String
    let reminded: Bool

    var body: some View {
        Menu("Remind Me", systemImage: "alarm") {
            ForEach(ChatRules.reminderTimes(), id: \.self) { offered in
                Button(offered.title) { model.remind(message, at: offered.time) }
            }
            Divider()
            Button("Custom…") { model.choosingTime = .remind(message: message) }
            if reminded {
                Divider()
                Button("Remove Reminder", role: .destructive) { model.remind(message, at: nil) }
            }
        }
    }
}

/// What a message carries besides its words: its pictures together, its other files, and
/// what its links lead to.
struct PhoneMessageAttachments: View {
    @Environment(ChatModel.self) private var model
    let message: Message

    var body: some View {
        let pictures = message.attachments.filter(\.isPicture)
        let files = message.attachments.filter { !$0.isPicture }
        let links = ChatModel.links(in: message.body)
        if !pictures.isEmpty {
            PictureGroup(files: pictures, pictures: model.pictures, open: { model.look($0) }, width: 280)
                .padding(.top, 2)
        }
        if !files.isEmpty {
            VStack(alignment: .leading, spacing: 6) {
                ForEach(files) { file in
                    FileRow(file: file, look: { model.look(file) })
                }
            }
            .padding(.top, 2)
        }
        ForEach(links, id: \.self) { link in
            if let preview = model.preview(of: link) {
                LinkCard(link: link, preview: preview, pictures: model.pictures)
                    .padding(.top, 2)
            }
        }
    }
}

/// What hangs below a message: its reactions, its thread, and whether it was sent.
struct PhoneMessageExtras: View {
    @Environment(ChatModel.self) private var model
    let item: Shown
    let inThread: Bool

    private var message: Message { item.message }

    var body: some View {
        if !message.reactions.isEmpty {
            FlowLayout(spacing: 6) {
                ForEach(message.reactions, id: \.emoji) { reaction in
                    Button {
                        model.react(message, reaction.emoji)
                    } label: {
                        HStack(spacing: 4) {
                            Text(verbatim: reaction.emoji)
                            Text(verbatim: "\(reaction.people.count)").font(.footnote.weight(.semibold)).monospacedDigit()
                        }
                        .padding(.horizontal, 9)
                        .padding(.vertical, 4)
                        .background(reaction.mine ? AnyShapeStyle(Brand.tint.opacity(0.14)) : AnyShapeStyle(Brand.paperShade), in: Capsule())
                        .overlay(Capsule().strokeBorder(reaction.mine ? AnyShapeStyle(Brand.tint.opacity(0.6)) : AnyShapeStyle(Brand.line)))
                        .foregroundStyle(reaction.mine ? Brand.tint : Brand.text)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("\(reaction.emoji), \(reaction.people.map(model.name(of:)).formatted(.list(type: .and)))")
                    .accessibilityHint(reaction.mine ? "Removes your reaction" : "Adds your reaction")
                }
            }
            .padding(.top, 2)
        }
        if message.replies > 0, !inThread {
            Button {
                model.openThread(message)
            } label: {
                HStack(spacing: 6) {
                    HStack(spacing: -5) {
                        ForEach(message.repliers.prefix(3), id: \.self) { person in
                            Avatar(id: person, name: model.name(of: person), size: 20)
                                .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous).strokeBorder(Brand.paper, lineWidth: 1))
                        }
                    }
                    Text(message.replies == 1 ? "1 reply" : "\(message.replies) replies")
                        .fontWeight(.semibold)
                        .foregroundStyle(Brand.tint)
                    if let last = message.lastReplyAt {
                        Text(last, format: .relative(presentation: .named))
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                    Image(systemName: "chevron.right")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(.tertiary)
                }
                .font(.footnote)
                .padding(.vertical, 4)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
        }
        if message.alsoInChannel, !inThread {
            Button {
                model.openThread(root: message.parent)
            } label: {
                Label("Replied in a thread", systemImage: "arrowshape.turn.up.left")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
            .buttonStyle(.plain)
        }
        if message.refused != nil {
            Label("Not sent", systemImage: "exclamationmark.circle")
                .font(.caption)
                .foregroundStyle(Brand.red)
        }
    }
}

// MARK: Between messages

/// Something small between two rules across the page.
struct PhoneRuled<Label: View>: View {
    var colour: Color = Brand.line
    @ViewBuilder let label: Label

    var body: some View {
        HStack(spacing: 10) {
            Rectangle().fill(colour).frame(height: 1)
            label.fixedSize()
            Rectangle().fill(colour).frame(height: 1)
        }
        .padding(.horizontal, 16)
    }
}

private struct PhoneDaySeparator: View {
    let day: Date

    var body: some View {
        PhoneRuled {
            Text(verbatim: ChatWords.day(day))
                .font(.system(.footnote, design: .serif).weight(.semibold))
                .foregroundStyle(Brand.text.opacity(0.7))
                .padding(.horizontal, 10)
                .padding(.vertical, 3)
                .background(Brand.paperShade, in: Capsule())
                .overlay(Capsule().strokeBorder(Brand.line))
        }
        .padding(.top, 16)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }
}

private struct PhoneUnreadSeparator: View {
    var body: some View {
        PhoneRuled(colour: Brand.gold) {
            Text("NEW")
                .font(.caption2.weight(.bold))
                .tracking(0.8)
                .foregroundStyle(Brand.ink)
                .padding(.horizontal, 8)
                .padding(.vertical, 2)
                .background(Brand.gold, in: Capsule())
        }
        .padding(.top, 14)
        .accessibilityLabel("New messages")
    }
}

private struct PhoneNoticeLine: View {
    let text: String
    let time: Date

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Text(verbatim: text)
            Text(time, format: .dateTime.hour().minute())
                .foregroundStyle(.tertiary)
        }
        .font(.footnote)
        .foregroundStyle(Brand.text.opacity(0.6))
        .padding(.leading, 62)
        .padding(.trailing, 16)
        .padding(.top, 8)
        .accessibilityElement(children: .combine)
    }
}

// MARK: Under the messages

/// Who is writing here, under the messages.
struct PhoneTypingLine: View {
    @Environment(ChatModel.self) private var model

    var body: some View {
        if let line = model.typingLine {
            HStack(spacing: 6) {
                Image(systemName: "ellipsis.bubble")
                Text(verbatim: line)
            }
            .font(.caption)
            .foregroundStyle(.secondary)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 28)
            .padding(.bottom, 2)
            .accessibilityElement(children: .combine)
        }
    }
}

/// Where the composer would be, in a channel one is reading without having joined.
private struct PhoneJoinBar: View {
    @Environment(ChatModel.self) private var model
    let entry: Entry
    let title: String

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                Text("You’re reading \(title)").font(.subheadline.weight(.semibold))
                Text("Join it to post, and to have it in your list and hear of what’s new.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
            Button("Join Channel") { model.join(entry) }
                .buttonStyle(.borderedProminent)
                .tint(Brand.plum)
                .frame(maxWidth: .infinity)
        }
        .padding(14)
        .glassEffect(.regular, in: .rect(cornerRadius: 20))
        .padding(.horizontal, 12)
        .padding(.bottom, 6)
    }
}

/// Where the composer would be, in an archived channel: nothing more is said in it.
private struct PhoneArchivedBar: View {
    @Environment(ChatModel.self) private var model
    let entry: Entry

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: "archivebox").foregroundStyle(.secondary)
            Text("This channel is archived. It can be read, but nothing more is said in it.")
                .font(.footnote)
                .foregroundStyle(.secondary)
            Spacer(minLength: 0)
            if model.verbs.contains("edit") {
                Button("Unarchive") { model.showDetails() }
                    .font(.footnote.weight(.semibold))
            }
        }
        .padding(14)
        .glassEffect(.regular, in: .rect(cornerRadius: 20))
        .padding(.horizontal, 12)
        .padding(.bottom, 6)
    }
}
#endif
