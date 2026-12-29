#if os(macOS)
import QuickLook
import SwiftUI
import UniformTypeIdentifiers

/// Mail being written, in a window of its own (decision 0075): new mail, a reply to everyone,
/// a forward, or a draft gone on with.
struct MailComposeWindow: View {
    @Environment(MailModel.self) private var model
    let draft: String
    @State private var compose: ComposeModel?

    var body: some View {
        Group {
            if let compose, compose.loaded {
                MailComposeForm(compose: compose)
            } else if let failure = compose?.failure {
                ContentUnavailableView("This Draft Could Not Be Opened", systemImage: "doc", description: Text(verbatim: failure))
            } else {
                ProgressView()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .foregroundStyle(Brand.text)
        .background(Brand.paper.ignoresSafeArea())
        .tint(Brand.tint)
        .frame(minWidth: 620, minHeight: 520)
        .navigationTitle(title)
        .focusedSceneValue(\.mailCompose, compose)
        // The draft is read once Mail knows the user's mailboxes.
        .task(id: model.loaded) {
            guard model.loaded, compose == nil, let made = model.compose(draft) else { return }
            compose = made
            await made.load()
        }
        .onDisappear {
            compose?.close()
            compose = nil
        }
    }

    private var title: String {
        let subject = compose?.mail.subject.trimmed ?? ""
        return subject.isEmpty ? String(localized: "New Message") : subject
    }
}

/// The window's content, once its draft is read.
private struct MailComposeForm: View {
    @Environment(MailModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @Bindable var compose: ComposeModel
    @AppStorage("textSize") private var textSize = 15.0
    @State private var showCopies = false
    @State private var askingToKeep = false
    /// The person said what to do with the draft: the window closes without asking again.
    @State private var answered = false
    @State private var choosing: Chosen?
    @State private var time = Date.now
    @FocusState private var focus: Field?
    /// Where the person is in the words.
    @State private var place = AttributedTextSelection()
    /// The words as the editor shows them: the draft's, with the lines it quotes marked.
    @State private var words = AttributedString()

    private enum Field {
        case subject, words
    }

    /// A time the person is choosing in a sheet.
    private enum Chosen: String, Identifiable {
        case sendAt, respondBy
        var id: String { rawValue }
    }

    private var mail: MailComposed { compose.mail }

    /// Shows the draft's words, unless they are what is shown already.
    private func show(_ text: String) {
        guard String(words.characters) != text else { return }
        words = MailWritingFormat.marked(text)
    }

    /// Something was written: the draft takes the words, and the lines that quote are marked
    /// again, keeping the person's place.
    private func written() {
        words.transform(updating: &place) { MailWritingFormat.mark(&$0) }
        let text = String(words.characters)
        guard text != compose.text else { return }
        compose.text = text
        compose.edited()
    }
    private var everyone: [String] { mail.to + mail.cc + mail.bcc }
    private var candidates: [MailRecipient] { MailWriting.candidates(names: model.names, me: model.account?.user ?? "") }

    var body: some View {
        VStack(spacing: 0) {
            actions
            fields
            notes
            TextEditor(text: $words, selection: $place)
            .attributedTextFormattingDefinition(MailWritingFormat())
            .font(.system(size: textSize))
            .lineSpacing(4)
            .scrollContentBackground(.hidden)
            .padding(.horizontal, 15)
            .padding(.top, 12)
            .focused($focus, equals: .words)
            .accessibilityLabel("Message")
            // Mail just begun is written at its top, above its signature or the mail it
            // answers.
            .onChange(of: compose.loaded, initial: true) { _, loaded in
                show(compose.text)
                if loaded, compose.fresh { place = AttributedTextSelection(insertionPoint: words.startIndex) }
            }
            // A template's words replace what is written.
            .onChange(of: compose.text) { _, text in show(text) }
            .onChange(of: words) { written() }
            files
        }
        // Mail that is addressed already opens ready to be written.
        .defaultFocus($focus, everyone.isEmpty ? nil : .words)
        .quickLookPreview($compose.looking)
        .fileImporter(isPresented: $compose.choosingFiles, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            if case .success(let urls) = result { attach(urls) }
        }
        .dropDestination(for: URL.self) { urls, _ in
            let files = urls.filter(\.isFileURL)
            attach(files)
            return !files.isEmpty
        }
        .onAppear { showCopies = !(mail.cc + mail.bcc).isEmpty }
        // Sent, scheduled or deleted: the window has done its work.
        .onChange(of: compose.finished) {
            if compose.finished { dismiss() }
        }
        .onWindowClosing {
            if answered { return true }
            switch compose.closing {
            case .keep:
                return true
            case .delete:
                Task { await compose.discard() }
                return true
            case .ask:
                askingToKeep = true
                return false
            }
        }
        .confirmationDialog("Save this message as a draft?", isPresented: $askingToKeep) {
            Button("Save Draft") {
                Task {
                    await compose.keepNow()
                    guard compose.failure == nil else { return }
                    answered = true
                    dismiss()
                }
            }
            Button("Delete Draft", role: .destructive) {
                Task { await compose.discard() }
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("A draft is kept in Drafts, on all your devices, to go on with later.")
        }
        .sheet(item: $choosing) { which in
            MailTimeSheet(
                title: which == .sendAt ? String(localized: "Send Later") : String(localized: "Ask for a Response By"),
                confirm: which == .sendAt ? String(localized: "Schedule") : String(localized: "Ask"),
                components: which == .sendAt ? [.date, .hourAndMinute] : [.date],
                time: $time
            ) {
                if which == .sendAt {
                    Task { await compose.schedule(at: time) }
                } else {
                    compose.set { $0.respondBy = time.formatted(.iso8601) }
                }
            }
        }
        .alert("Mail Could Not Do That", isPresented: Binding(get: { compose.failure != nil }, set: { if !$0 { compose.failure = nil } })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(verbatim: compose.failure ?? "")
        }
    }

    /// Attaches files the person chose or dropped. A file chosen in the panel is the app's
    /// to read only while it says so.
    private func attach(_ urls: [URL]) {
        guard !urls.isEmpty else { return }
        Task {
            let scoped = urls.filter { $0.startAccessingSecurityScopedResource() }
            await compose.attach(urls)
            scoped.forEach { $0.stopAccessingSecurityScopedResource() }
        }
    }

    // MARK: What is done with the message

    /// In a bar of its own above who the mail is to: the window's title bar is left to the
    /// title.
    private var actions: some View {
        HStack(spacing: 16) {
            sendButton
            Button {
                compose.choosingFiles = true
            } label: {
                Label("Attach", systemImage: "paperclip")
            }
            if !model.settings.templates.isEmpty {
                Menu {
                    ForEach(model.settings.templates) { template in
                        Button(template.name) {
                            Task { await compose.use(template) }
                        }
                    }
                } label: {
                    Label("Templates", systemImage: "doc.on.doc")
                }
                .fixedSize()
            }
            Menu {
                Picker("Importance", selection: Binding(get: { mail.importance }, set: { value in compose.set { $0.importance = value } })) {
                    Text("High").tag("high" as String?)
                    Text("Normal").tag(nil as String?)
                    Text("Low").tag("low" as String?)
                }
                if mail.respondBy == nil {
                    Button("Ask for a Response By…") {
                        time = Calendar.current.date(byAdding: .day, value: 2, to: .now) ?? .now
                        choosing = .respondBy
                    }
                } else {
                    Button("Don’t Ask for a Response") { compose.set { $0.respondBy = nil } }
                }
                Toggle("Ask for Approval", isOn: Binding(get: { mail.approval }, set: { value in compose.set { $0.approval = value } }))
            } label: {
                Label("Options", systemImage: "slider.horizontal.3")
            }
            .fixedSize()
            Spacer()
        }
        .labelStyle(.titleAndIcon)
        .buttonStyle(.borderless)
        .menuStyle(.borderlessButton)
        .tint(Brand.text)
        .foregroundStyle(Brand.text)
        .font(.system(size: 13))
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .background(Brand.paperShade)
        .overlay(alignment: .bottom) { Brand.line.frame(height: 1) }
    }

    /// Send, and beside it when to send: the one thing in the bar that is the point, in its
    /// own colour whether or not the window is in front.
    private var sendButton: some View {
        HStack(spacing: 0) {
            Button {
                Task { await compose.send() }
            } label: {
                Label(compose.sendAt == nil ? "Send" : "Send Now", systemImage: "paperplane.fill")
                    .font(.system(size: 13, weight: .semibold))
                    .padding(.leading, 11)
                    .padding(.trailing, 9)
                    .padding(.vertical, 5)
                    .contentShape(Rectangle())
            }
            .keyboardShortcut(.return, modifiers: .command)
            .help("Send (⌘Return)")
            Brand.cream.opacity(0.3).frame(width: 1, height: 16)
            Menu {
                ForEach(MailWriting.laterTimes(), id: \.self) { time in
                    Button(MailWords.whenTitle(time)) {
                        Task { await compose.schedule(at: time) }
                    }
                }
                Divider()
                Button("Choose a Time…") {
                    time = MailWriting.laterTimes().first ?? .now
                    choosing = .sendAt
                }
            } label: {
                Image(systemName: "chevron.down")
                    .font(.system(size: 10, weight: .bold))
                    .padding(.horizontal, 8)
                    .padding(.vertical, 8)
                    .contentShape(Rectangle())
            }
            .menuIndicator(.hidden)
            .fixedSize()
            .help("Send Later")
            .accessibilityLabel("Send Later")
        }
        .buttonStyle(.plain)
        .menuStyle(.button)
        .tint(Brand.cream)
        .foregroundStyle(Brand.cream)
        .background(Brand.plum, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
        .opacity(compose.canSend ? 1 : 0.45)
        .disabled(!compose.canSend)
    }

    // MARK: Who it is to

    private var fields: some View {
        VStack(spacing: 0) {
            let mailboxes = model.navigation.mailboxes
            if mailboxes.count > 1 {
                field("From") {
                    Picker("From", selection: Binding(get: { mail.from ?? model.navigation.own?.id ?? "" }, set: { value in compose.set { $0.from = value } })) {
                        ForEach(mailboxes) { mailbox in
                            Text(verbatim: model.names.name(of: mailbox.audience)).tag(mailbox.id)
                        }
                    }
                    .labelsHidden()
                    .pickerStyle(.menu)
                    .buttonStyle(.borderless)
                    .fixedSize()
                    Spacer()
                }
                rule
            }
            field("To") {
                recipients("To", \.to)
                if !showCopies {
                    Button("Cc/Bcc") { showCopies = true }
                        .buttonStyle(.plain)
                        .font(.system(size: 12.5))
                        .foregroundStyle(Brand.tint)
                }
            }
            if showCopies {
                rule
                field("Cc") { recipients("Cc", \.cc) }
                rule
                field("Bcc") { recipients("Bcc", \.bcc) }
            }
            rule
            TextField("Subject", text: Binding(get: { mail.subject }, set: { value in compose.set { $0.subject = value } }))
                .textFieldStyle(.plain)
                .font(.system(size: 20, weight: .bold, design: .serif))
                .focused($focus, equals: .subject)
                .accessibilityLabel("Subject")
                .padding(.horizontal, 20)
                .padding(.vertical, 10)
            rule
        }
    }

    private func recipients(_ title: LocalizedStringKey, _ which: WritableKeyPath<MailComposed, [String]>) -> some View {
        RecipientField(
            title: title,
            chosen: Binding(get: { mail[keyPath: which] }, set: { value in compose.set { $0[keyPath: which] = value } }),
            taken: everyone,
            candidates: candidates,
            names: model.names
        )
    }

    private var rule: some View { Brand.line.frame(height: 1).padding(.leading, 20) }

    /// A row of who it is to: its name ends where the others' do, close to what follows, as in
    /// Mail.
    private func field<Content: View>(_ name: LocalizedStringKey, @ViewBuilder content: () -> Content) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Text(name)
                .font(.system(size: 13))
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .frame(minWidth: 36, alignment: .trailing)
                .fixedSize()
            content()
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 8)
    }

    // MARK: What the person should know

    @ViewBuilder private var notes: some View {
        let outside = MailWriting.outsideAmongOthers(mail, names: model.names)
        if !outside.isEmpty {
            let orange = Color(nsColor: .systemOrange)
            let who = ListFormatter.localizedString(byJoining: outside.map(\.name))
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Image(systemName: "globe")
                    .foregroundStyle(orange)
                    .accessibilityHidden(true)
                Text("Some of these people are outside your team. \(who) will get this as email, outside \(Product.name). Check that nothing below is only for the team.")
                    .font(.system(size: 12.5))
                    .fixedSize(horizontal: false, vertical: true)
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 9)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(orange.opacity(0.1))
        }
        if let sendAt = compose.sendAt {
            HStack(spacing: 8) {
                Image(systemName: "clock")
                    .foregroundStyle(Brand.tint)
                    .accessibilityHidden(true)
                Text("Sends \(MailWords.when(sendAt))")
                    .font(.system(size: 12.5, weight: .medium))
                Spacer()
                Button("Change…") {
                    time = sendAt
                    choosing = .sendAt
                }
                Button("Cancel") {
                    Task { await compose.schedule(at: nil) }
                }
                .help("Take it off the schedule")
            }
            .controlSize(.small)
            .padding(.horizontal, 20)
            .padding(.vertical, 8)
            .background(Brand.tint.opacity(0.08))
        }
        let marks = MailComposeMarks.marks(of: mail)
        if !marks.isEmpty {
            HStack(spacing: 6) {
                ForEach(marks, id: \.self) { Pill(text: $0, tone: .secondary) }
                Spacer()
            }
            .padding(.horizontal, 20)
            .padding(.top, 10)
        }
    }

    // MARK: Its files

    @ViewBuilder private var files: some View {
        if !compose.files.isEmpty {
            ScrollView(.horizontal) {
                HStack(spacing: 8) {
                    ForEach(compose.files) { file in
                        FileRow(file: file, look: { compose.look(file) }, open: { compose.open(file) }, save: {}, remove: { compose.remove(file.id) })
                            .frame(width: 280)
                    }
                }
                .padding(.horizontal, 20)
                .padding(.bottom, 16)
                .padding(.top, 6)
            }
            .scrollIndicators(.never)
        }
    }
}

/// Choosing a time: when mail is sent, or when an answer is asked for by.
private struct MailTimeSheet: View {
    @Environment(\.dismiss) private var dismiss
    let title: String
    let confirm: String
    let components: DatePickerComponents
    @Binding var time: Date
    let done: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(verbatim: title)
                .font(.system(size: 17, weight: .bold, design: .serif))
            DatePicker(title, selection: $time, in: Date.now..., displayedComponents: components)
                .datePickerStyle(.graphical)
                .labelsHidden()
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button(confirm) {
                    done()
                    dismiss()
                }
                .keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(minWidth: 300)
    }
}
#endif
