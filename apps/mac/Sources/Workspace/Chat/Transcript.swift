#if os(macOS)
import SwiftUI

struct TranscriptPane: View {
    @Environment(ChatModel.self) private var model
    let entry: Entry
    @State private var position = ScrollPosition(edge: .bottom)

    private var title: String {
        entry.isDirect ? model.title(of: entry) : "#" + model.title(of: entry)
    }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                if model.hasEarlier {
                    Button("Show Earlier Messages") { model.showEarlier() }
                        .buttonStyle(.link)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 10)
                } else if model.conversation != nil {
                    Beginning(entry: entry, title: title)
                }
                ForEach(model.shown) { item in
                    MessageRow(item: item, inThread: false)
                }
            }
            .scrollTargetLayout()
            .frame(maxWidth: 720, alignment: .leading)
            .padding(.horizontal, 22)
            .padding(.vertical, 16)
            .frame(maxWidth: .infinity)
        }
        .defaultScrollAnchor(.bottom)
        .scrollPosition($position)
        // One scroll view for every conversation: making it again for each cost most of a switch.
        .onChange(of: entry.id) {
            // A conversation opens at its newest, unless a message in it was asked for.
            if model.landed == nil { position.scrollTo(edge: .bottom) } else { showLanded() }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            VStack(spacing: 0) {
                TypingLine()
                Group {
                    if entry.archived {
                        ArchivedBar(entry: entry)
                    } else if !entry.joined, !entry.isDirect {
                        JoinBar(entry: entry, title: title)
                    } else {
                        Composer(prompt: "Message \(title)", target: entry.id)
                    }
                }
                .frame(maxWidth: 720 + 44)
            }
            .frame(maxWidth: .infinity)
        }
        // A message a search led to is brought into view, once the conversation holds it.
        // The pane may be made after the message was asked for, as when it comes back from
        // a search: so when it appears, too.
        .onAppear { showLanded() }
        .onChange(of: model.landed) { showLanded() }
        .onChange(of: model.shown.count) { showLanded() }
        .holding(
            model.holding,
            what: title,
            why: entry.isDirect
                ? String(localized: "This Mac keeps your direct conversations. You can read this one when the Mac is online.")
                : String(localized: "This Mac keeps the channels you’ve joined. You can read this one when the Mac is online.")
        )
        .background(Brand.paper.ignoresSafeArea())
        .onChange(of: model.shown.last?.id) {
            if model.shown.last?.mine == true, model.landed == nil {
                position.scrollTo(edge: .bottom)
            }
            model.markRead()
        }
        .navigationTitle(title)
        .navigationSubtitle(entry.topic ?? entry.spaceName ?? "")
        .toolbar {
            ToolbarItemGroup {
                Button {
                    model.toggleStar(entry)
                } label: {
                    Label(entry.starred ? "Remove Star" : "Star", systemImage: entry.starred ? "star.fill" : "star")
                }
                .help(entry.starred ? "Remove Star" : "Star")
                Button {
                    if model.showingPins { model.closePins() } else { model.openPins() }
                } label: {
                    Label("Pinned", systemImage: model.showingPins ? "pin.fill" : "pin")
                }
                .help(model.showingPins ? "Hide Pinned Messages" : "Show Pinned Messages")
                Button {
                    if model.detailsOpen { model.closeDetails() } else { model.showDetails() }
                } label: {
                    Label("Details", systemImage: model.detailsOpen ? "info.circle.fill" : "info.circle")
                }
                .help(model.detailsOpen ? "Hide Details" : "Show Details")
            }
        }
    }
}

extension TranscriptPane {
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

/// Where a conversation begins.
private struct Beginning: View {
    let entry: Entry
    let title: String

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            GoldRule()
            Text(title)
                .font(.system(size: 30, weight: .bold, design: .serif))
            if let topic = entry.topic, !topic.isEmpty {
                Text(topic)
                    .font(.system(size: 15))
                    .foregroundStyle(.secondary)
            }
            Text(entry.isDirect ? "This is where your conversation begins." : "This is where \(title) begins.")
                .font(.system(size: 13))
                .foregroundStyle(.tertiary)
        }
        .foregroundStyle(Brand.text)
        .padding(.horizontal, 10)
        .padding(.top, 28)
        .padding(.bottom, 10)
    }
}

struct ThreadPane: View {
    @Environment(ChatModel.self) private var model

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                ForEach(model.thread) { item in
                    MessageRow(item: item, inThread: true)
                    if item.id == model.threadRoot, model.thread.count > 1 {
                        Ruled {
                            Text(model.thread.count == 2 ? "1 reply" : "\(model.thread.count - 1) replies")
                                .font(.system(size: 11.5, weight: .semibold))
                                .foregroundStyle(.secondary)
                        }
                        .padding(.top, 14)
                    }
                }
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 12)
        }
        .defaultScrollAnchor(.bottom)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if let root = model.threadRoot {
                let entry = model.openedEntry
                Composer(prompt: "Reply…", target: root, inset: 12, channel: entry.flatMap { $0.isDirect ? nil : model.title(of: $0) })
            }
        }
        .background(Brand.paperShade.ignoresSafeArea())
        .toolbar {
            ToolbarItem {
                Button {
                    model.closeThread()
                } label: {
                    Label("Close Thread", systemImage: "sidebar.trailing")
                }
            }
        }
    }
}

/// Where a message is written: its words, the files attached to it, and whom an "@" being
/// typed could mean.
struct Composer: View {
    @Environment(ChatModel.self) private var model
    let prompt: String
    /// Where it will be said: a conversation, or the message a thread replies to.
    let target: String
    var inset: CGFloat = 22
    /// In a thread, the channel a reply may also be sent to.
    var channel: String?
    @AppStorage("textSize") private var size = 15.0
    @State private var choosingFiles = false
    @State private var alsoSend = false
    @State private var choices = MentionChoices()

    private var text: String { model.text(for: target) }
    private var files: [Attachment] { model.attached[target] ?? [] }
    private var linked: ChatRules.Linked? { model.linked[target] }
    private var scheduled: Date? { model.scheduled[target] }

    /// Words, files or a link, and no file that failed to upload.
    private var ready: Bool {
        (!text.trimmed.isEmpty || !files.isEmpty || linked != nil) && !files.contains { model.upload(of: $0)?.failed == true }
    }

    private func submit() {
        guard ready else { return }
        // A scheduled message keeps its time: Return keeps what it now says.
        if scheduled != nil {
            model.keepDraft(target, after: .zero)
            return
        }
        model.send(text.trimmed, to: target, also: channel != nil && alsoSend)
        alsoSend = false
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let scheduled {
                ScheduledStrip(target: target, time: scheduled)
            }
            if let linked {
                ComposerLink(linked: linked) { model.unlink(target) }
            }
            if !files.isEmpty {
                ScrollView(.horizontal) {
                    HStack(spacing: 8) {
                        ForEach(files) { file in
                            ComposerFile(file: file, upload: model.upload(of: file)) { model.detach(file, from: target) }
                        }
                    }
                }
                .scrollIndicators(.never)
            }
            HStack(alignment: .bottom, spacing: 8) {
                Button {
                    choosingFiles = true
                } label: {
                    Image(systemName: "paperclip")
                        .font(.system(size: 15))
                        .frame(width: 22, height: 24)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .help("Attach Files")
                .accessibilityLabel("Attach Files")
                WritingField(
                    text: Binding(get: { text }, set: { model.write($0, for: target) }),
                    label: prompt,
                    size: size,
                    names: model.mentionNames(in: target),
                    mentions: { model.mentions(for: $0, in: target) },
                    choices: choices,
                    focus: target,
                    submit: submit,
                    attach: { model.attach($0, to: target) }
                )
                .overlay(alignment: .topLeading) {
                    if text.isEmpty {
                        Text(prompt)
                            .font(.system(size: size))
                            .foregroundStyle(.tertiary)
                            .lineLimit(1)
                            .allowsHitTesting(false)
                            .accessibilityHidden(true)
                    }
                }
                .padding(.vertical, 3)
                sendButton
            }
            if let channel {
                Toggle("Also send to #\(channel)", isOn: $alsoSend)
                    .toggleStyle(.checkbox)
                    .font(.system(size: 12))
                    .disabled(scheduled != nil)
            }
        }
        .padding(.leading, 12)
        .padding(.trailing, 8)
        .padding(.vertical, 8)
        .glassEffect(.regular, in: .rect(cornerRadius: 20))
        .padding(.horizontal, inset)
        .padding(.top, 6)
        .padding(.bottom, 14)
        // Whom an "@" could mean, above what is being written.
        .overlay(alignment: .topLeading) {
            if !choices.offered.isEmpty {
                Above { MentionList(choices: choices) }
                    .padding(.leading, inset + 30)
                    .padding(.top, 4)
            }
        }
        .onChange(of: target) { alsoSend = false }
        .fileImporter(isPresented: $choosingFiles, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            if case .success(let urls) = result { model.attach(urls, to: target) }
        }
        // Files dropped on what is being written are attached to it.
        .dropDestination(for: URL.self) { urls, _ in
            let dropped = urls.filter(\.isFileURL)
            guard !dropped.isEmpty else { return false }
            model.attach(dropped, to: target)
            return true
        }
    }

    /// Send, with a menu of later times beside it. A scheduled message's button changes when
    /// it goes.
    private var sendButton: some View {
        HStack(spacing: 1) {
            Button {
                if scheduled != nil { model.choosingTime = .sendLater(target: target) } else { submit() }
            } label: {
                Image(systemName: scheduled == nil ? "arrow.up.circle.fill" : "clock.arrow.circlepath")
                    .font(.system(size: scheduled == nil ? 24 : 19))
                    .symbolRenderingMode(.hierarchical)
                    .frame(width: 26, height: 26)
            }
            .foregroundStyle(ready ? AnyShapeStyle(Brand.tint) : AnyShapeStyle(.tertiary))
            .disabled(!ready)
            .help(scheduled == nil ? "Send" : "Change When It Sends")
            .accessibilityLabel(scheduled == nil ? "Send" : "Change When It Sends")
            Menu {
                ForEach(ChatRules.laterTimes(), id: \.self) { time in
                    Button("Send \(MailWords.whenTitle(time))") { model.schedule(target, at: time) }
                }
                Divider()
                Button("Send Later…") { model.choosingTime = .sendLater(target: target) }
            } label: {
                Image(systemName: "chevron.down")
                    .font(.system(size: 9, weight: .bold))
                    .foregroundStyle(.secondary)
                    .frame(width: 14, height: 22)
                    .contentShape(Rectangle())
            }
            .menuStyle(.button)
            .menuIndicator(.hidden)
            .fixedSize()
            .disabled(!ready)
            .help("Send Later")
            .accessibilityLabel("Send Later")
        }
        .buttonStyle(.plain)
    }
}

/// What the conversation was opened to discuss, from Discuss in Chat: what it is, where it
/// is, and the way to take it off. It is sent as a link after the words.
private struct ComposerLink: View {
    let linked: ChatRules.Linked
    let remove: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: linked.kind == .issue ? "ladybug" : "envelope")
                .font(.system(size: 14))
                .foregroundStyle(Brand.tint)
                .frame(width: 18)
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: linked.title)
                    .font(.system(size: 12.5, weight: .medium))
                    .lineLimit(1)
                Text(verbatim: linked.place)
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            Button(action: remove) {
                Image(systemName: "xmark.circle.fill")
            }
            .buttonStyle(.plain)
            .foregroundStyle(.tertiary)
            .help("Remove Link")
            .accessibilityLabel("Remove Link")
        }
        .padding(.horizontal, 9)
        .padding(.vertical, 6)
        .card()
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(verbatim: "\(linked.title), \(linked.place)"))
    }
}

/// A file attached to what is being written: its name, how far it has gone up, and the way
/// to take it off.
private struct ComposerFile: View {
    let file: Attachment
    let upload: DocsUpload?
    let remove: () -> Void

    var body: some View {
        let name = file.name ?? String(localized: "A file")
        HStack(spacing: 7) {
            Image(systemName: file.isPicture ? "photo" : "doc.fill")
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: name).font(.system(size: 12.5, weight: .medium)).lineLimit(1).truncationMode(.middle)
                if let upload, upload.failed {
                    Text("Couldn’t upload").font(.system(size: 11)).foregroundStyle(Brand.red)
                } else if let upload {
                    ProgressView(value: upload.progress).frame(width: 110).accessibilityLabel("Uploading")
                } else {
                    Text(verbatim: DocsWords.size(file.size)).font(.system(size: 11)).foregroundStyle(.secondary)
                }
            }
            .frame(maxWidth: 180, alignment: .leading)
            Button(action: remove) {
                Image(systemName: "xmark.circle.fill").foregroundStyle(.tertiary)
            }
            .buttonStyle(.plain)
            .help("Remove \(name)")
            .accessibilityLabel("Remove \(name)")
        }
        .padding(.horizontal, 9)
        .padding(.vertical, 6)
        .card()
        .accessibilityElement(children: .contain)
    }
}

// MARK: A message

struct MessageRow: View {
    @Environment(ChatModel.self) private var model
    @AppStorage("textSize") private var size = 15.0
    let item: Shown
    let inThread: Bool
    @State private var hovered = false
    /// The toolbar stays while something it opened is open.
    @State private var held = false
    /// The person whose card is open: the author, from their picture, or someone mentioned.
    @State private var pictured: PersonRef?
    @State private var mentioned: PersonRef?
    @Environment(\.openURL) private var openURL

    private var message: Message { item.message }
    private var name: String { model.name(of: message.author) }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let day = item.day, !inThread { DaySeparator(day: day) }
            if item.firstUnread { UnreadSeparator() }
            if message.notice != nil {
                NoticeLine(text: noticeText, time: message.createdAt)
            } else {
                said
            }
        }
        .opacity(message.pending ? 0.55 : 1)
        .contextMenu {
            MessageMenu(message: message, inThread: inThread)
        }
    }

    private var noticeText: String { model.noticeText(message) }

    // Each person's run under their name, in a reading column. The time of a later message
    // in a run shows in the margin while the pointer is on it.
    private var said: some View {
        HStack(alignment: .top, spacing: 12) {
            if item.startsRun {
                Button {
                    if model.people[message.author] != nil { pictured = PersonRef(id: message.author) }
                } label: {
                    Avatar(id: message.author, name: name, size: 36)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text("About \(name)"))
                .modifier(ShowsPersonCard(person: $pictured, edge: .trailing))
                .padding(.top, 2)
            } else {
                Text(message.createdAt, format: .dateTime.hour().minute())
                    .font(.system(size: 10))
                    .monospacedDigit()
                    .foregroundStyle(.tertiary)
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
                    .frame(width: 36, alignment: .trailing)
                    .padding(.top, size * 0.3)
                    .opacity(hovered ? 1 : 0)
            }
            VStack(alignment: .leading, spacing: 5) {
                MessageMarks(message: message)
                if item.startsRun {
                    HStack(alignment: .firstTextBaseline, spacing: 7) {
                        Text(name)
                            .font(.system(size: size, weight: .semibold))
                        Text(message.createdAt, format: .dateTime.hour().minute())
                            .font(.system(size: size * 0.78))
                            .foregroundStyle(.secondary)
                    }
                }
                if model.editing == message.id {
                    MessageEditor(size: size, message: message)
                } else {
                    RichTextView(blocks: item.blocks)
                        .font(.system(size: size))
                        .lineSpacing(size * 0.24)
                        // A mention of a person opens their card; any other link goes on as
                        // the window opens it.
                        .environment(\.openURL, OpenURLAction { url in
                            guard let person = PersonLink.person(of: url) else {
                                openURL(url)
                                return .handled
                            }
                            if model.people[person] != nil { mentioned = PersonRef(id: person) }
                            return .handled
                        })
                        .modifier(ShowsPersonCard(person: $mentioned, edge: .top))
                }
                MessageAttachments(message: message)
                MessageExtras(item: item, inThread: inThread)
            }
            Spacer(minLength: 0)
        }
        .foregroundStyle(Brand.text)
        .padding(.horizontal, 10)
        .padding(.vertical, 3)
        .background(marked ? AnyShapeStyle(Brand.tint.opacity(0.1)) : AnyShapeStyle(Brand.text.opacity(hovered ? 0.045 : 0)), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
        .animation(.easeOut(duration: 0.4), value: marked)
        .overlay(alignment: .topTrailing) {
            if hovered || held, model.editing != message.id {
                MessageToolbar(message: message, inThread: inThread, held: $held)
                    .offset(x: -12, y: -16)
            }
        }
        .padding(.top, item.startsRun ? 14 : 0)
        .onHover { hovered = $0 }
        .zIndex(hovered || held ? 1 : 0)
    }

    /// Being changed, or the one a search led to.
    private var marked: Bool {
        model.editing == message.id || (model.landed == message.id && !inThread)
    }
}

/// One's own message, being changed where it stands: Return keeps it, Escape leaves it as
/// it was.
private struct MessageEditor: View {
    @Environment(ChatModel.self) private var model
    let size: Double
    let message: Message
    @State private var choices = MentionChoices()

    var body: some View {
        @Bindable var model = model
        VStack(alignment: .leading, spacing: 6) {
            WritingField(
                text: $model.editText,
                label: String(localized: "Edit Message"),
                size: size,
                lines: 12,
                names: model.mentionNames(in: message.parent),
                mentions: { model.mentions(for: $0, in: message.parent) },
                choices: choices,
                focus: message.id,
                submit: { model.saveEdit() },
                escape: { model.cancelEdit() }
            )
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .background(Brand.paperShade, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(Brand.tint.opacity(0.6)))
            .overlay(alignment: .topLeading) {
                if !choices.offered.isEmpty {
                    Above { MentionList(choices: choices) }
                        .padding(.leading, 10)
                }
            }
            .zIndex(1)
            HStack(spacing: 8) {
                Text("Return to save, Escape to cancel").font(.system(size: 11.5)).foregroundStyle(.secondary)
                Spacer()
                Button("Cancel") { model.cancelEdit() }
                Button("Save") { model.saveEdit() }
                    .buttonStyle(.borderedProminent)
                    .tint(Brand.plum)
                    .disabled(model.editText.trimmed.isEmpty)
            }
            .controlSize(.small)
        }
    }
}

/// What a message carries besides its words: its pictures together, its other files, and
/// what its links lead to.
struct MessageAttachments: View {
    @Environment(ChatModel.self) private var model
    let message: Message

    var body: some View {
        let pictures = message.attachments.filter(\.isPicture)
        let files = message.attachments.filter { !$0.isPicture }
        let links = ChatModel.links(in: message.body)
        if !pictures.isEmpty {
            PictureGroup(files: pictures, pictures: model.pictures) { model.look($0) }
                .padding(.top, 2)
        }
        if !files.isEmpty {
            VStack(alignment: .leading, spacing: 6) {
                ForEach(files) { file in
                    FileRow(file: file, look: { model.look(file) }, open: { model.open(file) }, save: { model.save(file) })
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
struct MessageExtras: View {
    @Environment(ChatModel.self) private var model
    let item: Shown
    let inThread: Bool

    private var message: Message { item.message }

    var body: some View {
        if !message.reactions.isEmpty {
            HStack(spacing: 6) {
                ForEach(message.reactions, id: \.emoji) { reaction in
                    Button {
                        model.react(message, reaction.emoji)
                    } label: {
                        HStack(spacing: 5) {
                            Text(reaction.emoji).font(.system(size: 14))
                            Text("\(reaction.people.count)")
                                .font(.system(size: 12, weight: .semibold))
                                .monospacedDigit()
                                .foregroundStyle(reaction.mine ? AnyShapeStyle(Brand.tint) : AnyShapeStyle(.secondary))
                        }
                        .padding(.horizontal, 9)
                        .padding(.vertical, 3)
                        .background(reaction.mine ? AnyShapeStyle(Brand.tint.opacity(0.12)) : AnyShapeStyle(Brand.paperShade), in: Capsule())
                        .overlay(Capsule().strokeBorder(reaction.mine ? AnyShapeStyle(Brand.tint.opacity(0.5)) : AnyShapeStyle(Brand.line)))
                    }
                    .buttonStyle(.plain)
                    .help(reaction.people.map(model.name(of:)).joined(separator: ", "))
                }
            }
            .padding(.top, 2)
        }
        if message.replies > 0, !inThread {
            Button {
                model.openThread(message)
            } label: {
                HStack(spacing: 7) {
                    HStack(spacing: -5) {
                        ForEach(message.repliers.prefix(3), id: \.self) { person in
                            Avatar(id: person, name: model.name(of: person), size: 18)
                                .overlay(RoundedRectangle(cornerRadius: 5.4, style: .continuous).strokeBorder(Brand.paper, lineWidth: 1))
                        }
                    }
                    Text("\(message.replies) replies")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(Brand.tint)
                    if let last = message.lastReplyAt {
                        Text(last, format: .relative(presentation: .named))
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                    }
                    Image(systemName: "chevron.right")
                        .font(.system(size: 9, weight: .bold))
                        .foregroundStyle(.tertiary)
                }
                .padding(.leading, 5)
                .padding(.trailing, 9)
                .padding(.vertical, 4)
                .background(Brand.paperShade, in: RoundedRectangle(cornerRadius: 9, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(Brand.line))
            }
            .buttonStyle(.plain)
            .padding(.top, 2)
        }
        if message.alsoInChannel, !inThread {
            Button {
                model.openThread(root: message.parent)
            } label: {
                Label("Replied in a thread", systemImage: "arrowshape.turn.up.left")
                    .font(.system(size: 12))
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

/// Something small between two rules across the page.
struct Ruled<Label: View>: View {
    var colour: Color = Brand.line
    @ViewBuilder let label: Label

    var body: some View {
        HStack(spacing: 10) {
            Rectangle().fill(colour).frame(height: 1)
            label.fixedSize()
            Rectangle().fill(colour).frame(height: 1)
        }
        .padding(.horizontal, 10)
    }
}

struct DaySeparator: View {
    let day: Date

    private var text: String { ChatWords.day(day) }

    var body: some View {
        Ruled {
            Text(text)
                .font(.system(size: 12.5, weight: .semibold, design: .serif))
                .foregroundStyle(Brand.text.opacity(0.7))
                .padding(.horizontal, 10)
                .padding(.vertical, 3)
                .background(Brand.paperShade, in: Capsule())
                .overlay(Capsule().strokeBorder(Brand.line))
        }
        .padding(.top, 22)
        .padding(.bottom, 2)
    }
}

struct UnreadSeparator: View {
    var body: some View {
        Ruled(colour: Brand.gold) {
            Text("NEW")
                .font(.system(size: 10.5, weight: .bold))
                .tracking(0.8)
                .foregroundStyle(Brand.ink)
                .padding(.horizontal, 8)
                .padding(.vertical, 2)
                .background(Brand.gold, in: Capsule())
        }
        .padding(.top, 12)
    }
}

struct NoticeLine: View {
    let text: String
    let time: Date

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Text(text)
            Text(time, format: .dateTime.hour().minute())
                .foregroundStyle(.tertiary)
        }
        .font(.system(size: 13))
        .foregroundStyle(Brand.text.opacity(0.6))
        .padding(.leading, 58)
        .padding(.top, 8)
    }
}
#endif
