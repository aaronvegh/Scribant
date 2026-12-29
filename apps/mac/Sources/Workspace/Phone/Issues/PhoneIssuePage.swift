#if os(iOS)
import PhotosUI
import QuickLook
import SwiftUI

/// The issue that is open: its fields, each a menu for whoever may change it, what it says,
/// the customers who reported it, its comments and its history, with a comment on glass under it.
struct PhoneIssuePage: View {
    @Environment(IssuesModel.self) private var model
    @Environment(\.issueWriter) private var writer
    @Environment(\.discussIssue) private var discuss
    @Environment(\.phoneLayout) private var layout
    let thread: IssueThread

    /// The type of the words, as the system's body on the iPhone and iPad.
    private let textSize = 17.0

    var body: some View {
        @Bindable var thread = thread
        ScrollView {
            if let detail = thread.detail {
                VStack(alignment: .leading, spacing: 18) {
                    heading(detail.issue)
                    if let refused = detail.issue.refused {
                        IssueRefused(refusal: refused)
                    } else if detail.issue.status == "triage" {
                        IssueTriageNote()
                    }
                    PhoneIssueFields(issue: detail.issue)
                    if let description = detail.description {
                        RichTextView(blocks: Block.blocks(of: description.node), spacing: 12)
                            .font(.system(size: textSize))
                            .lineSpacing(3)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    } else {
                        Text("No description.")
                            .font(.system(size: 16))
                            .foregroundStyle(.secondary)
                    }
                    PhoneIssueFiles(files: detail.attachments)
                    if !detail.reports.isEmpty {
                        PhoneIssueReports(detail: detail)
                    }
                    if !detail.comments.isEmpty {
                        IssueHeading(text: String(localized: "\(detail.comments.count) comments"))
                        ForEach(detail.comments) { comment in
                            PhoneIssueComment(comment: comment, textSize: textSize)
                        }
                    }
                    IssueHistory()
                }
                .foregroundStyle(Brand.text)
                .frame(maxWidth: 680, alignment: .leading)
                .padding(.horizontal, layout.pushes ? 18 : 24)
                .padding(.vertical, 18)
                .frame(maxWidth: .infinity)
            } else if thread.loaded {
                ContentUnavailableView("This Issue Is Gone", systemImage: "ladybug", description: Text("It was deleted, or you can no longer see it."))
                    .padding(.top, 60)
            } else {
                ProgressView()
                    .frame(maxWidth: .infinity)
                    .padding(.top, 80)
            }
        }
        .modifier(PutsKeyboardAway())
        .background(Brand.paper)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if thread.canComment, thread.detail != nil {
                PhoneIssueCommentBar()
                    .frame(maxWidth: 680 + 40)
                    .frame(maxWidth: .infinity)
            }
        }
        .environment(thread)
        .quickLookPreview($thread.looking)
        .navigationTitle(thread.issue?.key ?? "")
        .toolbarTitleDisplayMode(.inline)
        .toolbarVisibility(.hidden, for: .tabBar)
        .toolbar {
            // The title heads the page; the bar holds only the buttons, as in Mail.
            ToolbarItem(placement: .principal) { Color.clear.frame(width: 1, height: 1) }
            ToolbarItemGroup(placement: .topBarTrailing) { tools }
        }
    }

    private func heading(_ issue: IssueSummary) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            FlowLayout(spacing: 8) {
                Text(verbatim: issue.key)
                    .font(.system(size: 15, weight: .semibold, design: .monospaced))
                    .textSelection(.enabled)
                Pill(text: IssueWords.status(issue.status), tone: IssueTones.status(issue.status))
                if let severity = issue.severity {
                    Pill(text: IssueWords.severity(severity), tone: IssueTones.severity(severity))
                }
                if issue.pending, issue.refused == nil {
                    Text("Not sent yet")
                        .font(.system(size: 14))
                        .foregroundStyle(.secondary)
                }
            }
            Text(verbatim: issue.title)
                .font(.heading(layout.pushes ? 25 : 28))
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
        }
    }

    // MARK: The bar

    @ViewBuilder private var tools: some View {
        if thread.canReopen {
            Button("Reopen", systemImage: "arrow.uturn.backward.circle") { thread.reopen() }
        } else {
            Button("Mark Fixed", systemImage: "checkmark.circle") { thread.markFixed() }
                .disabled(!thread.canMarkFixed)
        }
        Menu("More", systemImage: "ellipsis") {
            Button("Assign to Me", systemImage: "person.crop.circle.badge.checkmark") { thread.assignToMe() }
                .disabled(!thread.canTake)
            Button("Discuss in Chat", systemImage: "bubble.left.and.bubble.right") {
                if let discussion = thread.discussion { discuss(discussion) }
            }
            .disabled(!thread.canDiscuss)
            Button("Edit Issue…", systemImage: "pencil") {
                if let issue = thread.issue { writer.edit(issue) }
            }
            .disabled(!thread.canEdit)
            Divider()
            Button("Copy Link", systemImage: "link") { Clipboard.copy(ChatRules.link(to: thread.id)) }
        }
        .disabled(thread.issue == nil)
    }
}

/// An issue's fields, as the rows of a card: each a menu of its values for whoever may edit
/// the issue, and words for anyone else.
private struct PhoneIssueFields: View {
    @Environment(IssuesModel.self) private var model
    @Environment(IssueThread.self) private var thread
    let issue: IssueSummary

    private var me: String { model.account?.user ?? "" }

    var body: some View {
        let list = thread.list
        VStack(spacing: 0) {
            row("Assignee", issue.assignee.map(model.names.name(of:)) ?? String(localized: "Nobody yet"), person: issue.assignee) {
                Picker("Assignee", selection: Binding(get: { issue.assignee }, set: { thread.setAssignee($0) })) {
                    Text("Nobody yet").tag(nil as String?)
                    ForEach(people, id: \.id) { person in
                        Text(verbatim: person.id == me ? String(localized: "\(person.name) (you)") : person.name).tag(person.id as String?)
                    }
                }
            }
            rule
            row("Status", IssueWords.status(issue.status)) {
                Picker("Status", selection: Binding(get: { issue.status }, set: { thread.setStatus($0) })) {
                    ForEach(IssueSummary.statuses, id: \.self) { Text(verbatim: IssueWords.status($0)).tag($0) }
                }
            }
            rule
            row("Severity", IssueWords.severity(issue.severity)) {
                Picker("Severity", selection: Binding(get: { issue.severity }, set: { thread.setSeverity($0) })) {
                    Text(verbatim: IssueWords.severity(nil)).tag(nil as String?)
                    ForEach(IssueSummary.severities, id: \.self) { Text(verbatim: IssueWords.severity($0)).tag($0 as String?) }
                }
            }
            if issue.component != nil || !(list?.components.isEmpty ?? true) {
                rule
                row("Component", issue.component ?? String(localized: "None")) {
                    Picker("Component", selection: Binding(get: { issue.component }, set: { thread.setComponent($0) })) {
                        Text("None").tag(nil as String?)
                        ForEach(components(of: list), id: \.self) { Text(verbatim: $0).tag($0 as String?) }
                    }
                }
            }
            if issue.milestone != nil || !(list?.milestones.isEmpty ?? true) {
                rule
                row("Milestone", list?.milestones.first { $0.id == issue.milestone }?.name ?? String(localized: "None")) {
                    Picker("Milestone", selection: Binding(get: { issue.milestone }, set: { thread.setMilestone($0) })) {
                        Text("None").tag(nil as String?)
                        // Those that are open, and its own if that is closed.
                        ForEach((list?.milestones ?? []).filter { !$0.closed || $0.id == issue.milestone }) { milestone in
                            Text(verbatim: milestone.name).tag(milestone.id as String?)
                        }
                    }
                }
            }
        }
        .opacity(issue.pending ? 0.75 : 1)
        .card()
    }

    private var rule: some View { Brand.line.frame(height: 1).padding(.leading, 14) }

    /// The people an issue can be given to: those who are active, and whoever has it now.
    private var people: [Person] {
        model.names.people.values
            .filter { $0.active || $0.id == issue.assignee }
            .sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
    }

    /// The list's components, and the issue's own if the list no longer has it.
    private func components(of list: IssueList?) -> [String] {
        var all = list?.components ?? []
        if let own = issue.component, !all.contains(own) { all.append(own) }
        return all
    }

    /// A field: a menu for whoever may edit the issue; its value in words for anyone else.
    @ViewBuilder private func row<Choices: View>(_ name: LocalizedStringKey, _ value: String, person: String? = nil, @ViewBuilder choices: () -> Choices) -> some View {
        let shown = HStack(spacing: 8) {
            Text(name).foregroundStyle(.secondary)
            Spacer(minLength: 8)
            if let person { Avatar(id: person, name: model.names.name(of: person), size: 22) }
            Text(verbatim: value)
                .foregroundStyle(Brand.text)
                .lineLimit(1)
            if thread.canEdit {
                Image(systemName: "chevron.up.chevron.down")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)
            }
        }
        .font(.system(size: 16))
        .padding(.horizontal, 14)
        .padding(.vertical, 11)
        .contentShape(Rectangle())
        if thread.canEdit {
            Menu {
                choices().pickerStyle(.inline)
            } label: {
                shown
            }
            .accessibilityLabel(Text("\(Text(name)), \(value)"))
        } else {
            shown
                .accessibilityElement(children: .combine)
        }
    }
}

/// The files an issue or a comment attaches: pictures, then the rest.
private struct PhoneIssueFiles: View {
    @Environment(IssuesModel.self) private var model
    @Environment(IssueThread.self) private var thread
    let files: [Attachment]

    var body: some View {
        let pictures = files.filter(\.isPicture)
        let others = files.filter { !$0.isPicture }
        if !pictures.isEmpty {
            PictureGroup(files: pictures, pictures: model.pictures) { thread.look($0) }
        }
        if !others.isEmpty {
            VStack(alignment: .leading, spacing: 8) {
                ForEach(others) { file in
                    FileRow(file: file, look: { thread.look(file) })
                }
            }
        }
    }
}

/// The customers whose tickets report the issue (decision 0106): how many wait on it, and
/// each ticket, which opens in Mail where the user may read it.
private struct PhoneIssueReports: View {
    @Environment(IssuesModel.self) private var model
    @Environment(\.phoneShow) private var show
    let detail: IssueDetail

    var body: some View {
        IssueHeading(text: String(localized: "Reported by customers"))
        Text(verbatim: IssueWords.reports(detail.reports.count, waiting: detail.waiting, done: detail.issue.done))
            .font(.system(size: 15, weight: .medium))
        VStack(spacing: 0) {
            ForEach(Array(detail.reports.enumerated()), id: \.offset) { index, report in
                if index > 0 { Brand.line.frame(height: 1).padding(.leading, 14) }
                let name = report.customer.map(model.names.name(of:)) ?? String(localized: "A customer")
                let row = HStack(spacing: 10) {
                    Avatar(id: report.customer ?? report.ticket, name: name, size: 28)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(verbatim: name)
                            .font(.system(size: 16, weight: .medium))
                            .foregroundStyle(report.conversation == nil ? Brand.text : Brand.tint)
                        Text(verbatim: report.ticket)
                            .font(.system(size: 13, weight: .medium, design: .monospaced))
                            .foregroundStyle(.secondary)
                    }
                    Spacer(minLength: 6)
                    Pill(text: MailWords.ticketStatus(report.status), tone: MailWords.ticketTone(report.status), symbol: "lifepreserver")
                    if report.conversation != nil {
                        Image(systemName: "chevron.right")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(.tertiary)
                            .accessibilityHidden(true)
                    }
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 10)
                .contentShape(Rectangle())
                if let conversation = report.conversation {
                    Button {
                        show.mail(conversation, report.mailbox)
                    } label: {
                        row
                    }
                    .buttonStyle(.plain)
                    .accessibilityHint("Opens in Mail")
                } else {
                    row.accessibilityElement(children: .combine)
                }
            }
        }
        .card()
    }
}

/// One comment. The user's own has Edit and Delete in its menu, and is changed in place.
private struct PhoneIssueComment: View {
    @Environment(IssuesModel.self) private var model
    @Environment(IssueThread.self) private var thread
    let comment: IssueComment
    let textSize: Double
    @State private var text = ""
    @State private var confirmingDelete = false

    var body: some View {
        let name = model.names.name(of: comment.author)
        HStack(alignment: .top, spacing: 10) {
            Avatar(id: comment.author, name: name, size: 36)
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text(verbatim: name).font(.system(size: 16, weight: .semibold))
                    Text(verbatim: MailWords.stamp(comment.createdAt))
                        .font(.system(size: 14))
                        .foregroundStyle(.secondary)
                    if comment.edited {
                        Text("(edited)").font(.system(size: 14)).foregroundStyle(.secondary)
                    }
                }
                if thread.editing == comment.id {
                    TextField("Comment", text: $text, axis: .vertical)
                        .font(.system(size: textSize))
                        .lineLimit(2...12)
                        .padding(10)
                        .background(Brand.paperShade, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Brand.line))
                    HStack {
                        Button("Cancel") { thread.editing = nil }
                            .buttonStyle(.bordered)
                        Button("Save") { thread.saveComment(comment.id, text: text) }
                            .buttonStyle(.borderedProminent)
                            .tint(Brand.plum)
                            .disabled(text.trimmed.isEmpty)
                    }
                } else {
                    RichTextView(blocks: Block.blocks(of: comment.body.node), spacing: 8)
                        .font(.system(size: textSize))
                        .lineSpacing(2)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                PhoneIssueFiles(files: comment.attachments)
            }
        }
        .opacity(comment.pending ? 0.6 : 1)
        .contentShape(Rectangle())
        .contextMenu {
            if thread.isMine(comment), thread.editing != comment.id {
                Button("Edit", systemImage: "pencil", action: edit)
                Button("Delete", systemImage: "trash", role: .destructive) { confirmingDelete = true }
            }
        }
        .confirmationDialog("Delete this comment?", isPresented: $confirmingDelete, titleVisibility: .visible) {
            Button("Delete", role: .destructive) { thread.deleteComment(comment.id) }
        }
        .accessibilityElement(children: .contain)
        .accessibilityAction(named: "Edit") { if thread.isMine(comment) { edit() } }
    }

    /// Changes the comment where it stands: its words are read as they were typed.
    private func edit() {
        Task {
            text = await thread.typed(comment)
            thread.editing = comment.id
        }
    }
}

/// The comment being written, on glass under the issue, as Chat's composer: files from the +
/// menu, and an "@" that offers the org's people.
private struct PhoneIssueCommentBar: View {
    @Environment(IssuesModel.self) private var model
    @Environment(IssueThread.self) private var thread
    @State private var selection: TextSelection?
    @State private var choosingPhotos = false
    @State private var takingPicture = false
    @State private var choosingFiles = false
    @FocusState private var focused: Bool

    var body: some View {
        @Bindable var thread = thread
        VStack(alignment: .leading, spacing: 8) {
            if !mentions.isEmpty {
                PhoneMentionList(mentions: mentions, pick: pick)
                    .padding(.leading, 52)
            }
            if !thread.commentFiles.isEmpty {
                ScrollView(.horizontal) {
                    HStack(spacing: 8) {
                        ForEach(thread.commentFiles) { file in
                            PhoneAttachedFile(file: file) { thread.removeFile(file.id) }
                        }
                    }
                    .padding(.horizontal, 2)
                }
                .scrollIndicators(.never)
                .padding(.leading, 48)
            }
            HStack(alignment: .bottom, spacing: 8) {
                Menu {
                    Button("Photos", systemImage: "photo.on.rectangle") { choosingPhotos = true }
                    if UIImagePickerController.isSourceTypeAvailable(.camera) {
                        Button("Camera", systemImage: "camera") { takingPicture = true }
                    }
                    Button("File", systemImage: "doc") { choosingFiles = true }
                } label: {
                    Image(systemName: "plus")
                        .font(.system(size: 18, weight: .semibold))
                        .frame(width: 40, height: 40)
                }
                .glassEffect(.regular.interactive(), in: .circle)
                .disabled(thread.commentFiles.count >= IssueWritten.mostFiles)
                .accessibilityLabel("Attach")

                HStack(alignment: .bottom, spacing: 4) {
                    TextField("Comment, or @mention someone…", text: $thread.commentText, selection: $selection, axis: .vertical)
                        .lineLimit(1...8)
                        .focused($focused)
                        .padding(.vertical, 10)
                        .padding(.leading, 14)
                        .accessibilityLabel("Comment")
                        .accessibilityIdentifier("issue-comment")
                    Button {
                        thread.sendComment()
                        selection = nil
                    } label: {
                        Image(systemName: "arrow.up")
                            .font(.system(size: 15, weight: .bold))
                            .foregroundStyle(.white)
                            .frame(width: 30, height: 30)
                            .background(thread.canSendComment ? Brand.plum : Color.secondary.opacity(0.4), in: Circle())
                    }
                    .disabled(!thread.canSendComment)
                    .padding(.trailing, 5)
                    .padding(.bottom, 5)
                    .accessibilityLabel("Send Comment")
                    .accessibilityIdentifier("issue-comment-send")
                }
                .glassEffect(.regular, in: .rect(cornerRadius: 20))
            }
        }
        .padding(.horizontal, 12)
        .padding(.bottom, 6)
        .modifier(PhoneFilePickers(photos: $choosingPhotos, camera: $takingPicture, files: $choosingFiles) { urls in
            await thread.attach(urls)
        } failed: { why in
            thread.failure = why
        })
    }

    /// Whom an "@" being typed could mean.
    private var mentions: [ChatRules.Mention] {
        guard focused, let before = PhoneMentionList.before(thread.commentText, selection), ChatRules.mentionBegun(in: before) != nil else { return [] }
        return model.mentions(for: before)
    }

    private func pick(_ mention: ChatRules.Mention) {
        guard let before = PhoneMentionList.before(thread.commentText, selection) else { return }
        let (text, caret) = PhoneMentionList.complete(thread.commentText, before: before, with: mention)
        thread.commentText = text
        selection = TextSelection(insertionPoint: caret)
    }
}

// MARK: - Writing, shared by the comment and the issue's sheet

/// Whom an "@" could mean, on glass above what is being written.
struct PhoneMentionList: View {
    let mentions: [ChatRules.Mention]
    let pick: (ChatRules.Mention) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(mentions) { mention in
                Button {
                    pick(mention)
                } label: {
                    HStack(spacing: 10) {
                        Image(systemName: PhoneMentions.symbol(of: mention.kind))
                            .frame(width: 22)
                            .foregroundStyle(.secondary)
                        Text(verbatim: mention.name).lineLimit(1)
                        Spacer(minLength: 0)
                    }
                    .padding(.horizontal, 14)
                    .frame(minHeight: 40)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
        }
        .padding(.vertical, 4)
        .frame(maxWidth: 320)
        .glassEffect(.regular, in: .rect(cornerRadius: 16))
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Mention")
    }

    /// What is written before the caret, while nothing is chosen.
    static func before(_ text: String, _ selection: TextSelection?) -> String? {
        guard let selection else { return text }
        guard case .selection(let range) = selection.indices, range.isEmpty else { return nil }
        guard range.lowerBound >= text.startIndex, range.lowerBound <= text.endIndex else { return text }
        return String(text[..<range.lowerBound])
    }

    /// The words with the name where the "@" and what follows it were, and where the caret goes.
    static func complete(_ text: String, before: String, with mention: ChatRules.Mention) -> (String, String.Index) {
        let after = String(text.dropFirst(before.count))
        let completed = mention.completion.hasSuffix(" ") ? mention.completion : mention.completion + " "
        let new = completed + after
        return (new, new.index(new.startIndex, offsetBy: completed.count))
    }
}

/// A file attached to what is being written, to take off again.
struct PhoneAttachedFile: View {
    let file: Attachment
    let remove: () -> Void

    var body: some View {
        let name = file.name ?? String(localized: "A file")
        HStack(spacing: 8) {
            Image(systemName: file.isPicture ? "photo" : "doc.fill")
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                Text(verbatim: name).font(.footnote.weight(.medium)).lineLimit(1).truncationMode(.middle)
                Text(verbatim: DocsWords.size(file.size)).font(.caption).foregroundStyle(.secondary)
            }
            .frame(maxWidth: 170, alignment: .leading)
            Button("Remove \(name)", systemImage: "xmark.circle.fill", action: remove)
                .labelStyle(.iconOnly)
                .foregroundStyle(.secondary)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .glassEffect(.regular, in: .rect(cornerRadius: 14))
        .accessibilityElement(children: .contain)
    }
}

/// Photos, the camera and Files, for what is being written: each file chosen is handed on.
struct PhoneFilePickers: ViewModifier {
    @Binding var photos: Bool
    @Binding var camera: Bool
    @Binding var files: Bool
    let picked: ([URL]) async -> Void
    let failed: (String) -> Void
    @State private var chosen: [PhotosPickerItem] = []

    func body(content: Content) -> some View {
        content
            .photosPicker(isPresented: $photos, selection: $chosen, maxSelectionCount: 10, matching: .any(of: [.images, .videos]))
            .onChange(of: chosen) { _, items in
                guard !items.isEmpty else { return }
                chosen = []
                Task { await load(items) }
            }
            .fullScreenCover(isPresented: $camera) {
                PhoneCamera { url in
                    camera = false
                    if let url { Task { await picked([url]) } }
                }
                .ignoresSafeArea()
            }
            .fileImporter(isPresented: $files, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
                guard case .success(let urls) = result else { return }
                // Files from Files may be read while they are attached.
                Task {
                    let scoped = urls.filter { $0.startAccessingSecurityScopedResource() }
                    await picked(urls)
                    scoped.forEach { $0.stopAccessingSecurityScopedResource() }
                }
            }
    }

    /// Each photo or video chosen, as a file of its own.
    private func load(_ items: [PhotosPickerItem]) async {
        var urls: [URL] = []
        for item in items {
            do {
                if let file = try await item.loadTransferable(type: PickedFile.self) { urls.append(file.url) }
            } catch {
                failed(error.localizedDescription)
            }
        }
        if !urls.isEmpty { await picked(urls) }
    }
}
#endif
