#if os(iOS)
import PhotosUI
import QuickLook
import SwiftUI

/// Mail being written, in a sheet, as the Mac's writing window (decision 0075): new mail, a
/// reply, a forward, or a draft gone on with.
struct PhoneMailWriting: View {
    @Environment(MailModel.self) private var model
    let sheet: MailSheet
    @State private var compose: ComposeModel?

    var body: some View {
        NavigationStack {
            Group {
                if let compose, compose.loaded {
                    PhoneMailForm(compose: compose, attaching: sheet.attaching)
                } else if let failure = compose?.failure {
                    ContentUnavailableView("This Draft Could Not Be Opened", systemImage: "doc", description: Text(verbatim: failure))
                } else {
                    ProgressView()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .foregroundStyle(Brand.text)
            .background(Brand.paper)
        }
        .tint(Brand.tint)
        // Pulled down, the sheet keeps what is written as a draft; asked, it says what it does.
        .interactiveDismissDisabled(compose?.closing == .ask || compose?.closing == .delete)
        .task {
            guard compose == nil, let made = model.compose(sheet.draft) else { return }
            compose = made
            await made.load()
        }
        .onDisappear {
            guard let compose else { return }
            Task { await compose.keepUnkept() }
            compose.close()
            self.compose = nil
        }
    }
}

/// The sheet's content, once its draft is read.
private struct PhoneMailForm: View {
    @Environment(MailModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @Bindable var compose: ComposeModel
    let attaching: MailAttaching?
    @State private var showCopies = false
    @State private var askingToKeep = false
    @State private var choosing: Chosen?
    @State private var time = Date.now
    @State private var choosingPhotos = false
    @State private var photos: [PhotosPickerItem] = []
    @State private var takingPicture = false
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
    private var everyone: [String] { mail.to + mail.cc + mail.bcc }
    private var candidates: [MailRecipient] { MailWriting.candidates(names: model.names, me: model.account?.user ?? "") }

    var body: some View {
        VStack(spacing: 0) {
            fields
            notes
            TextEditor(text: $words, selection: $place)
                .attributedTextFormattingDefinition(MailWritingFormat())
                .font(.system(size: 17))
                .lineSpacing(3)
                .scrollContentBackground(.hidden)
                .padding(.horizontal, 13)
                .padding(.top, 8)
                .focused($focus, equals: .words)
                .accessibilityLabel("Message")
                .accessibilityIdentifier("mail-words")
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
        .navigationTitle(title)
        .toolbarTitleDisplayMode(.inline)
        .toolbar { toolbar }
        .onAppear {
            showCopies = !(mail.cc + mail.bcc).isEmpty
            // Mail that is addressed already opens ready to be written.
            if attaching == nil { focus = everyone.isEmpty ? nil : .words }
            switch attaching {
            case .photos: choosingPhotos = true
            case .camera: takingPicture = true
            case .files: compose.choosingFiles = true
            case nil: break
            }
        }
        .quickLookPreview($compose.looking)
        .fileImporter(isPresented: $compose.choosingFiles, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            if case .success(let urls) = result { attach(urls) }
        }
        .photosPicker(isPresented: $choosingPhotos, selection: $photos, maxSelectionCount: 10, matching: .any(of: [.images, .videos]))
        .onChange(of: photos) { _, chosen in
            guard !chosen.isEmpty else { return }
            photos = []
            Task { await attach(chosen) }
        }
        .fullScreenCover(isPresented: $takingPicture) {
            PhoneCamera { url in
                takingPicture = false
                if let url { attach([url]) }
            }
            .ignoresSafeArea()
        }
        // Sent, scheduled or deleted: the sheet has done its work.
        .onChange(of: compose.finished) {
            if compose.finished { dismiss() }
        }
        .confirmationDialog("Save this message as a draft?", isPresented: $askingToKeep, titleVisibility: .visible) {
            Button("Save Draft") {
                Task {
                    await compose.keepNow()
                    guard compose.failure == nil else { return }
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
            PhoneMailTimeSheet(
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

    private var title: String {
        let subject = mail.subject.trimmed
        return subject.isEmpty ? String(localized: "New Message") : subject
    }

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

    private func close() {
        switch compose.closing {
        case .keep:
            dismiss()
        case .delete:
            Task {
                await compose.discard()
                dismiss()
            }
        case .ask:
            askingToKeep = true
        }
    }

    private func attach(_ urls: [URL]) {
        guard !urls.isEmpty else { return }
        Task {
            let scoped = urls.filter { $0.startAccessingSecurityScopedResource() }
            await compose.attach(urls)
            scoped.forEach { $0.stopAccessingSecurityScopedResource() }
        }
    }

    /// Each photo or video chosen, as a file of its own.
    private func attach(_ chosen: [PhotosPickerItem]) async {
        var urls: [URL] = []
        for item in chosen {
            do {
                if let picked = try await item.loadTransferable(type: PickedFile.self) { urls.append(picked.url) }
            } catch {
                compose.failure = error.localizedDescription
            }
        }
        attach(urls)
    }

    // MARK: The bar

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        ToolbarItem(placement: .cancellationAction) {
            Button("Close", systemImage: "xmark", action: close)
        }
        ToolbarItem(placement: .principal) {
            Text(verbatim: title).font(.heading(18)).lineLimit(1)
        }
        ToolbarItem(placement: .confirmationAction) {
            Button(compose.sendAt == nil ? "Send" : "Send Now", systemImage: "arrow.up") {
                Task { await compose.send() }
            }
            .buttonStyle(.glassProminent)
            .tint(Brand.plum)
            .disabled(!compose.canSend)
            .accessibilityIdentifier("mail-send")
        }
        ToolbarItemGroup(placement: .bottomBar) {
            Menu("Attach", systemImage: "paperclip") {
                Button("Photos", systemImage: "photo.on.rectangle") { choosingPhotos = true }
                if UIImagePickerController.isSourceTypeAvailable(.camera) {
                    Button("Camera", systemImage: "camera") { takingPicture = true }
                }
                Button("File", systemImage: "doc") { compose.choosingFiles = true }
            }
            if !model.settings.templates.isEmpty {
                Menu("Templates", systemImage: "doc.on.doc") {
                    ForEach(model.settings.templates) { template in
                        Button(template.name) {
                            Task { await compose.use(template) }
                        }
                    }
                }
            }
            Menu("Options", systemImage: "slider.horizontal.3") {
                Picker("Importance", selection: Binding(get: { mail.importance }, set: { value in compose.set { $0.importance = value } })) {
                    Text("High").tag("high" as String?)
                    Text("Normal").tag(nil as String?)
                    Text("Low").tag("low" as String?)
                }
                if mail.respondBy == nil {
                    Button("Ask for a Response By…", systemImage: "calendar") {
                        time = Calendar.current.date(byAdding: .day, value: 2, to: .now) ?? .now
                        choosing = .respondBy
                    }
                } else {
                    Button("Don’t Ask for a Response", systemImage: "calendar.badge.minus") { compose.set { $0.respondBy = nil } }
                }
                Toggle("Ask for Approval", systemImage: "checkmark.seal", isOn: Binding(get: { mail.approval }, set: { value in compose.set { $0.approval = value } }))
            }
            Spacer()
            Menu("Send Later", systemImage: "clock") {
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
            }
            .disabled(!compose.canSend)
        }
    }

    // MARK: Who it is to

    private var fields: some View {
        VStack(spacing: 0) {
            field("To") {
                recipients("To", \.to)
                if !showCopies {
                    Button("Cc/Bcc, From") { showCopies = true }
                        .font(.system(size: 15))
                        .foregroundStyle(Brand.tint)
                }
            }
            if showCopies {
                rule
                field("Cc") { recipients("Cc", \.cc) }
                rule
                field("Bcc") { recipients("Bcc", \.bcc) }
                let mailboxes = model.navigation.mailboxes
                if mailboxes.count > 1 {
                    rule
                    field("From") {
                        Picker("From", selection: Binding(get: { mail.from ?? model.navigation.own?.id ?? "" }, set: { value in compose.set { $0.from = value } })) {
                            ForEach(mailboxes) { mailbox in
                                Text(verbatim: model.names.name(of: mailbox.audience)).tag(mailbox.id)
                            }
                        }
                        .labelsHidden()
                        .pickerStyle(.menu)
                        Spacer(minLength: 0)
                    }
                }
            }
            rule
            TextField("Subject", text: Binding(get: { mail.subject }, set: { value in compose.set { $0.subject = value } }))
                .font(.system(size: 17, weight: .semibold))
                .focused($focus, equals: .subject)
                .submitLabel(.next)
                .onSubmit { focus = .words }
                .accessibilityLabel("Subject")
                .padding(.horizontal, 18)
                .padding(.vertical, 12)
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

    private var rule: some View { Brand.line.frame(height: 1).padding(.leading, 18) }

    private func field<Content: View>(_ name: LocalizedStringKey, @ViewBuilder content: () -> Content) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(name)
                .font(.system(size: 17))
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .fixedSize()
            content()
        }
        .padding(.horizontal, 18)
        .padding(.vertical, 10)
    }

    // MARK: What the person should know

    @ViewBuilder private var notes: some View {
        let outside = MailWriting.outsideAmongOthers(mail, names: model.names)
        if !outside.isEmpty {
            let who = ListFormatter.localizedString(byJoining: outside.map(\.name))
            Label {
                Text("Some of these people are outside your team. \(who) will get this as email, outside \(Product.name). Check that nothing below is only for the team.")
                    .fixedSize(horizontal: false, vertical: true)
            } icon: {
                Image(systemName: "globe")
            }
            .font(.system(size: 14))
            .foregroundStyle(Color.orange)
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color.orange.opacity(0.12), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
            .padding(.horizontal, 14)
            .padding(.top, 10)
        }
        if let sendAt = compose.sendAt {
            HStack(spacing: 8) {
                Image(systemName: "clock")
                    .foregroundStyle(Brand.tint)
                    .accessibilityHidden(true)
                Text("Sends \(MailWords.when(sendAt))")
                    .font(.system(size: 15, weight: .medium))
                Spacer()
                Menu("Change", systemImage: "ellipsis.circle") {
                    Button("Change Time…") {
                        time = sendAt
                        choosing = .sendAt
                    }
                    Button("Take Off the Schedule") {
                        Task { await compose.schedule(at: nil) }
                    }
                }
                .labelStyle(.iconOnly)
            }
            .padding(.horizontal, 18)
            .padding(.vertical, 10)
            .background(Brand.tint.opacity(0.08))
        }
        let marks = MailComposeMarks.marks(of: mail)
        if !marks.isEmpty {
            FlowLayout(spacing: 6) {
                ForEach(marks, id: \.self) { Pill(text: $0, tone: .secondary) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 18)
            .padding(.top, 10)
        }
    }

    // MARK: Its files

    @ViewBuilder private var files: some View {
        if !compose.files.isEmpty {
            ScrollView(.horizontal) {
                HStack(spacing: 8) {
                    ForEach(compose.files) { file in
                        FileRow(file: file, look: { compose.look(file) }, remove: { compose.remove(file.id) })
                            .frame(width: 260)
                    }
                }
                .padding(.horizontal, 18)
                .padding(.vertical, 10)
            }
            .scrollIndicators(.never)
        }
    }
}

/// Choosing a time: when mail is sent, or when an answer is asked for by.
private struct PhoneMailTimeSheet: View {
    @Environment(\.dismiss) private var dismiss
    let title: String
    let confirm: String
    let components: DatePickerComponents
    @Binding var time: Date
    let done: () -> Void

    var body: some View {
        NavigationStack {
            DatePicker(title, selection: $time, in: Date.now..., displayedComponents: components)
                .datePickerStyle(.graphical)
                .labelsHidden()
                .padding(.horizontal, 16)
                .frame(maxHeight: .infinity, alignment: .top)
                .navigationTitle(title)
                .toolbarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Cancel", systemImage: "xmark") { dismiss() }
                    }
                    ToolbarItem(placement: .confirmationAction) {
                        Button(confirm) {
                            done()
                            dismiss()
                        }
                        .buttonStyle(.glassProminent)
                    }
                }
        }
        .presentationDetents([.medium, .large])
        .tint(Brand.tint)
    }
}
#endif
