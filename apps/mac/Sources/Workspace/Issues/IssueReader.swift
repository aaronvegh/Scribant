#if os(macOS)
import QuickLook
import SwiftUI
import UniformTypeIdentifiers

/// The issue that is open: its fields, changed in place by whoever may edit it, then what it
/// says, who reported it, what was said about it, and what happened to it.
struct IssueReader: View {
    @Environment(IssuesModel.self) private var model
    let thread: IssueThread
    @AppStorage("textSize") private var textSize = 15.0

    var body: some View {
        @Bindable var thread = thread
        ScrollView {
            if let detail = thread.detail {
                VStack(alignment: .leading, spacing: 14) {
                    heading(detail.issue)
                    if let refused = detail.issue.refused {
                        IssueRefused(refusal: refused)
                    } else if detail.issue.status == "triage" {
                        IssueTriageNote()
                    }
                    IssueFields(issue: detail.issue)
                    if let description = detail.description {
                        RichTextView(blocks: Block.blocks(of: description.node), spacing: 10)
                            .font(.system(size: textSize - 0.5))
                            .lineSpacing(3.5)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    } else {
                        Text("No description.")
                            .font(.system(size: 13.5))
                            .foregroundStyle(.secondary)
                    }
                    IssueFiles(files: detail.attachments)
                    if !detail.reports.isEmpty {
                        IssueReports(detail: detail)
                    }
                    if !detail.comments.isEmpty {
                        IssueHeading(text: String(localized: "\(detail.comments.count) comments"))
                        ForEach(detail.comments) { comment in
                            IssueCommentView(comment: comment, textSize: textSize)
                        }
                    }
                    IssueHistory()
                }
                .foregroundStyle(Brand.text)
                .padding(20)
                .frame(maxWidth: .infinity, alignment: .leading)
            } else if thread.loaded {
                ContentUnavailableView("This Issue Is Gone", systemImage: "ladybug", description: Text("It was deleted, or you can no longer see it."))
                    .padding(.top, 60)
            }
        }
        .background(Brand.paperShade.opacity(0.6))
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if thread.canComment, thread.detail != nil {
                IssueCommentBox()
            }
        }
        .environment(thread)
        .quickLookPreview($thread.looking)
        // Files dropped on the issue go on the comment being written.
        .dropDestination(for: URL.self) { urls, _ in
            let files = urls.filter(\.isFileURL)
            guard thread.canComment, !files.isEmpty else { return false }
            Task { await thread.attach(files) }
            return true
        }
    }

    private func heading(_ issue: IssueSummary) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Text(verbatim: issue.key)
                    .font(.system(size: 13, weight: .semibold, design: .monospaced))
                    .textSelection(.enabled)
                Pill(text: IssueWords.status(issue.status), tone: IssueTones.status(issue.status))
                if let severity = issue.severity {
                    Pill(text: IssueWords.severity(severity), tone: IssueTones.severity(severity))
                }
                if issue.pending, issue.refused == nil {
                    Text("Not sent yet")
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                }
                Spacer(minLength: 0)
            }
            Text(verbatim: issue.title)
                .font(.system(size: 22, weight: .bold, design: .serif))
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
        }
    }
}

/// An issue's fields: each a menu for whoever may edit the issue, and words for anyone else.
private struct IssueFields: View {
    @Environment(IssuesModel.self) private var model
    @Environment(IssueThread.self) private var thread
    let issue: IssueSummary

    private var me: String { model.account?.user ?? "" }

    var body: some View {
        Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 7) {
            row("Assignee") {
                HStack(spacing: 6) {
                    if let assignee = issue.assignee {
                        Avatar(id: assignee, name: model.names.name(of: assignee), size: 18)
                    }
                    field(issue.assignee.map(model.names.name(of:)) ?? String(localized: "Nobody yet")) {
                        Picker("Assignee", selection: Binding(get: { issue.assignee }, set: { thread.setAssignee($0) })) {
                            Text("Nobody yet").tag(nil as String?)
                            ForEach(people, id: \.id) { person in
                                Text(verbatim: person.id == me ? String(localized: "\(person.name) (you)") : person.name).tag(person.id as String?)
                            }
                        }
                    }
                }
            }
            row("Status") {
                field(IssueWords.status(issue.status)) {
                    Picker("Status", selection: Binding(get: { issue.status }, set: { thread.setStatus($0) })) {
                        ForEach(IssueSummary.statuses, id: \.self) { Text(verbatim: IssueWords.status($0)).tag($0) }
                    }
                }
            }
            row("Severity") {
                field(IssueWords.severity(issue.severity)) {
                    Picker("Severity", selection: Binding(get: { issue.severity }, set: { thread.setSeverity($0) })) {
                        Text(verbatim: IssueWords.severity(nil)).tag(nil as String?)
                        ForEach(IssueSummary.severities, id: \.self) { Text(verbatim: IssueWords.severity($0)).tag($0 as String?) }
                    }
                }
            }
            let list = thread.list
            if issue.component != nil || !(list?.components.isEmpty ?? true) {
                row("Component") {
                    field(issue.component ?? String(localized: "None")) {
                        Picker("Component", selection: Binding(get: { issue.component }, set: { thread.setComponent($0) })) {
                            Text("None").tag(nil as String?)
                            ForEach(components(of: list), id: \.self) { Text(verbatim: $0).tag($0 as String?) }
                        }
                    }
                }
            }
            if issue.milestone != nil || !(list?.milestones.isEmpty ?? true) {
                row("Milestone") {
                    field(list?.milestones.first { $0.id == issue.milestone }?.name ?? String(localized: "None")) {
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
        }
        .opacity(issue.pending ? 0.75 : 1)
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
    }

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

    private func row<Content: View>(_ name: LocalizedStringKey, @ViewBuilder content: () -> Content) -> some View {
        GridRow {
            Text(name)
                .font(.system(size: 12.5))
                .foregroundStyle(.secondary)
            content()
        }
    }

    /// A menu for whoever may edit the issue; the value in words for anyone else.
    @ViewBuilder private func field<Menu: View>(_ value: String, @ViewBuilder menu: () -> Menu) -> some View {
        if thread.canEdit {
            menu()
                .labelsHidden()
                .controlSize(.small)
                .fixedSize()
        } else {
            Text(verbatim: value)
                .font(.system(size: 13))
        }
    }
}

/// The files an issue or a comment attaches: pictures, then the rest.
private struct IssueFiles: View {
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
            VStack(alignment: .leading, spacing: 6) {
                ForEach(others) { file in
                    FileRow(file: file, look: { thread.look(file) }, open: { thread.open(file) }, save: { thread.save(file) })
                }
            }
        }
    }
}

/// The customers whose tickets report the issue (decision 0106): how many wait on it, and
/// each ticket, which opens in Mail where the user may read it.
private struct IssueReports: View {
    @Environment(IssuesModel.self) private var model
    @Environment(\.openWindow) private var openWindow
    @Environment(\.org) private var org
    let detail: IssueDetail

    var body: some View {
        IssueHeading(text: String(localized: "Reported by customers"))
        Text(verbatim: IssueWords.reports(detail.reports.count, waiting: detail.waiting, done: detail.issue.done))
            .font(.system(size: 13, weight: .medium))
        VStack(spacing: 0) {
            ForEach(Array(detail.reports.enumerated()), id: \.offset) { index, report in
                if index > 0 { Brand.line.frame(height: 1) }
                let name = report.customer.map(model.names.name(of:)) ?? String(localized: "A customer")
                HStack(spacing: 8) {
                    Avatar(id: report.customer ?? report.ticket, name: name, size: 22)
                    if let conversation = report.conversation {
                        Button(name) {
                            if let org { openWindow(id: "mail-message", value: MailMessageRef(account: org.id, conversation: conversation, mailbox: report.mailbox)) }
                        }
                        .buttonStyle(.plain)
                        .font(.system(size: 13.5, weight: .medium))
                        .foregroundStyle(Brand.tint)
                        .help("Open in Mail")
                    } else {
                        Text(verbatim: name).font(.system(size: 13.5, weight: .medium))
                    }
                    Spacer(minLength: 6)
                    Text(verbatim: report.ticket)
                        .font(.system(size: 12, weight: .medium, design: .monospaced))
                        .foregroundStyle(.secondary)
                    Pill(text: MailWords.ticketStatus(report.status), tone: MailWords.ticketTone(report.status), symbol: "lifepreserver")
                }
                .padding(.horizontal, 11)
                .padding(.vertical, 8)
            }
        }
        .card()
    }
}

/// One comment. The user's own can be changed in place, or deleted.
private struct IssueCommentView: View {
    @Environment(IssuesModel.self) private var model
    @Environment(IssueThread.self) private var thread
    let comment: IssueComment
    let textSize: Double
    @State private var text = ""
    @State private var hovered = false

    var body: some View {
        let name = model.names.name(of: comment.author)
        HStack(alignment: .top, spacing: 10) {
            Avatar(id: comment.author, name: name, size: 28)
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text(verbatim: name).font(.system(size: 13.5, weight: .semibold))
                    Text(verbatim: MailWords.stamp(comment.createdAt))
                        .font(.system(size: 11.5))
                        .foregroundStyle(.secondary)
                    if comment.edited {
                        Text("(edited)").font(.system(size: 11.5)).foregroundStyle(.secondary)
                    }
                    Spacer(minLength: 4)
                    if thread.isMine(comment), thread.editing != comment.id {
                        Menu("Comment Actions", systemImage: "ellipsis") {
                            Button("Edit", systemImage: "pencil", action: edit)
                            Button("Delete", systemImage: "trash", role: .destructive) { thread.deleteComment(comment.id) }
                        }
                        .menuStyle(.borderlessButton)
                        .menuIndicator(.hidden)
                        .labelStyle(.iconOnly)
                        .fixedSize()
                        .opacity(hovered ? 1 : 0.35)
                    }
                }
                if thread.editing == comment.id {
                    TextEditor(text: $text)
                        .font(.system(size: textSize - 1.5))
                        .scrollContentBackground(.hidden)
                        .padding(6)
                        .frame(minHeight: 60, maxHeight: 200)
                        .fixedSize(horizontal: false, vertical: true)
                        .background(Brand.paper, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                        .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(Brand.line))
                        .accessibilityLabel("Comment")
                    HStack {
                        Button("Save") { thread.saveComment(comment.id, text: text) }
                            .keyboardShortcut(.return, modifiers: .command)
                            .disabled(text.trimmed.isEmpty)
                        Button("Cancel") { thread.editing = nil }
                            .keyboardShortcut(.cancelAction)
                    }
                    .controlSize(.small)
                } else {
                    RichTextView(blocks: Block.blocks(of: comment.body.node), spacing: 8)
                        .font(.system(size: textSize - 1.5))
                        .lineSpacing(3)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                IssueFiles(files: comment.attachments)
            }
        }
        .opacity(comment.pending ? 0.6 : 1)
        .onHover { hovered = $0 }
        .accessibilityElement(children: .contain)
    }

    /// Changes the comment where it stands: its words are read as they were typed.
    private func edit() {
        Task {
            text = await thread.typed(comment)
            thread.editing = comment.id
        }
    }
}

/// The comment being written under the issue: typed as in Mail's reply, with files, and
/// sent with ⌘Return.
private struct IssueCommentBox: View {
    @Environment(IssueThread.self) private var thread
    @Environment(IssuesModel.self) private var model
    @State private var choices = MentionChoices()
    @AppStorage("textSize") private var size = 15.0
    @State private var choosingFiles = false

    var body: some View {
        @Bindable var thread = thread
        VStack(alignment: .leading, spacing: 6) {
            if !thread.commentFiles.isEmpty {
                ScrollView(.horizontal) {
                    HStack(spacing: 8) {
                        ForEach(thread.commentFiles) { file in
                            FileRow(file: file, look: { thread.look(file) }, open: { thread.open(file) }, save: {}, remove: { thread.removeFile(file.id) })
                                .frame(width: 240)
                        }
                    }
                }
                .scrollIndicators(.never)
            }
            HStack(alignment: .bottom, spacing: 6) {
                Button {
                    choosingFiles = true
                } label: {
                    Image(systemName: "paperclip")
                        .font(.system(size: 15))
                        .frame(width: 24, height: 24)
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .help("Attach Files")
                .accessibilityLabel("Attach Files")
                // An "@" offers the org's people, and those named are told of the comment.
                WritingField(
                    text: $thread.commentText,
                    label: String(localized: "Comment"),
                    size: size - 1,
                    names: model.mentionNames,
                    mentions: model.mentions(for:),
                    choices: choices,
                    submit: {},
                    attach: { urls in Task { await thread.attach(urls) } },
                    returnBeginsLine: true
                )
                .overlay(alignment: .topLeading) {
                    if thread.commentText.isEmpty {
                        Text("Comment, or @mention someone…")
                            .font(.system(size: size - 1))
                            .foregroundStyle(.tertiary)
                            .lineLimit(1)
                            .allowsHitTesting(false)
                            .accessibilityHidden(true)
                    }
                }
                .padding(.vertical, 3)
                Button {
                    thread.sendComment()
                } label: {
                    Image(systemName: "arrow.up.circle.fill")
                        .font(.system(size: 24))
                        .symbolRenderingMode(.hierarchical)
                }
                .buttonStyle(.plain)
                .foregroundStyle(thread.canSendComment ? AnyShapeStyle(Brand.tint) : AnyShapeStyle(.tertiary))
                .disabled(!thread.canSendComment)
                .keyboardShortcut(.return, modifiers: .command)
                .help("Comment (⌘Return)")
                .accessibilityLabel("Send Comment")
            }
        }
        .padding(.leading, 8)
        .padding(.trailing, 8)
        .padding(.vertical, 8)
        .glassEffect(.regular, in: .rect(cornerRadius: 20))
        .padding(.horizontal, 12)
        .padding(.top, 6)
        .padding(.bottom, 12)
        // Whom an "@" could mean, above the comment being written.
        .overlay(alignment: .topLeading) {
            if !choices.offered.isEmpty {
                Above { MentionList(choices: choices) }
                    .padding(.leading, 44)
                    .padding(.top, 4)
            }
        }
        .fileImporter(isPresented: $choosingFiles, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            guard case .success(let urls) = result else { return }
            Task {
                let scoped = urls.filter { $0.startAccessingSecurityScopedResource() }
                await thread.attach(urls)
                scoped.forEach { $0.stopAccessingSecurityScopedResource() }
            }
        }
    }
}
#endif
