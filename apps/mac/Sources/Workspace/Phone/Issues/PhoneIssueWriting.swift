#if os(iOS)
import QuickLook
import SwiftUI

/// An issue being written, in a sheet, as the Mac's window (decision 0176): a new one to file,
/// with its list and component, or one there to change; its title, what happened, and its files.
struct PhoneIssueWriting: View {
    @Environment(IssuesModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let sheet: IssueSheet
    @State private var list = ""
    @State private var written = IssueWritten()
    /// What it was when the sheet opened, to know what was changed.
    @State private var before = IssueWritten()
    /// The issue being edited.
    @State private var thread: IssueThread?
    @State private var ready = false
    @State private var working = false
    @State private var confirmingClose = false
    @State private var looking: URL?
    /// The files attached in this sheet, which are let go if it is closed without saving.
    @State private var added: Set<String> = []
    @State private var selection: TextSelection?
    @State private var choosingPhotos = false
    @State private var takingPicture = false
    @State private var choosingFiles = false
    @FocusState private var focus: Field?

    private enum Field {
        case title, words
    }

    private var editing: Bool { sheet.issue != nil }
    private var chosenList: IssueList? { model.navigation.lists.first { $0.id == list } }

    var body: some View {
        NavigationStack {
            Group {
                if ready {
                    form
                } else {
                    ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
            .background(Brand.paper)
            .foregroundStyle(Brand.text)
            .navigationTitle(editing ? "Edit Issue" : "New Issue")
            .toolbarTitleDisplayMode(.inline)
            .toolbar { toolbar }
        }
        .tint(Brand.tint)
        // Swiped down with something written, the person is asked first.
        .interactiveDismissDisabled(written != before)
        .task(id: model.loaded) { await begin() }
        .onDisappear {
            thread?.stop()
            thread = nil
        }
        .confirmationDialog(editing ? "Discard your changes to this issue?" : "Discard this issue?", isPresented: $confirmingClose, titleVisibility: .visible) {
            Button(editing ? "Discard Changes" : "Discard Issue", role: .destructive) { close(discarding: true) }
        } message: {
            Text(editing ? "What you changed here has not been saved." : "It has not been filed, and what you wrote will be lost.")
        }
        .quickLookPreview($looking)
        .modifier(PhoneFilePickers(photos: $choosingPhotos, camera: $takingPicture, files: $choosingFiles) { urls in
            await attach(urls)
        } failed: { why in
            model.failure = why
        })
        .alert("Issues Could Not Do That", isPresented: Binding(get: { model.failure != nil && ready }, set: { if !$0 { model.failure = nil } })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(verbatim: model.failure ?? "")
        }
    }

    /// Reads the issue to change, or sets a new one where it was asked for.
    private func begin() async {
        guard model.loaded, !ready else { return }
        list = sheet.list
        if let issue = sheet.issue {
            guard let made = model.thread(for: issue) else { return }
            thread = made
            made.start()
            // Its words are read once the issue is.
            for _ in 0..<100 where !made.loaded { try? await Task.sleep(for: .milliseconds(50)) }
            guard let now = await made.written() else {
                model.failure = String(localized: "This issue is gone: it was deleted, or you can no longer see it.")
                dismiss()
                return
            }
            written = now
        } else {
            written = IssueWritten(component: sheet.component, milestone: sheet.milestone)
        }
        before = written
        ready = true
        focus = editing ? .words : .title
    }

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        ToolbarItem(placement: .cancellationAction) {
            Button("Cancel", systemImage: "xmark") {
                if written == before { close(discarding: true) } else { confirmingClose = true }
            }
        }
        ToolbarItem(placement: .principal) {
            Text(editing ? "Edit Issue" : "New Issue").font(.heading(18))
        }
        ToolbarItem(placement: .confirmationAction) {
            Button(editing ? "Save" : "File Issue", systemImage: editing ? "checkmark" : "arrow.up", action: file)
                .buttonStyle(.glassProminent)
                .tint(Brand.plum)
                .disabled(!canFile)
                .accessibilityIdentifier("issue-file")
        }
        ToolbarItemGroup(placement: .bottomBar) {
            Menu("Attach", systemImage: "paperclip") {
                Button("Photos", systemImage: "photo.on.rectangle") { choosingPhotos = true }
                if UIImagePickerController.isSourceTypeAvailable(.camera) {
                    Button("Camera", systemImage: "camera") { takingPicture = true }
                }
                Button("File", systemImage: "doc") { choosingFiles = true }
            }
            .disabled(written.files.count >= IssueWritten.mostFiles)
            Spacer()
        }
    }

    private var canFile: Bool {
        written.canFile && !working && (!editing || written != before)
    }

    private var form: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                if !editing {
                    if model.navigation.lists.count > 1 {
                        field("List") {
                            Picker("List", selection: $list) {
                                ForEach(model.navigation.lists) { other in
                                    Text(verbatim: other.name).tag(other.id)
                                }
                            }
                        }
                    }
                    if let components = chosenList?.components, !components.isEmpty {
                        field("Component") {
                            Picker("Component", selection: $written.component) {
                                Text("None").tag(nil as String?)
                                ForEach(components, id: \.self) { Text(verbatim: $0).tag($0 as String?) }
                            }
                        }
                    }
                }
                TextField("Title", text: $written.title, axis: .vertical)
                    .font(.heading(22))
                    .focused($focus, equals: .title)
                    .submitLabel(.next)
                    .onSubmit { focus = .words }
                    .accessibilityIdentifier("issue-title")
                    .padding(.vertical, 12)
                    .overlay(alignment: .bottom) { Brand.line.frame(height: 1) }
                // An "@" offers the org's people, and those named are told once it is filed.
                TextField("What happened, and what you expected…", text: $written.text, selection: $selection, axis: .vertical)
                    .font(.system(size: 17))
                    .lineSpacing(3)
                    .focused($focus, equals: .words)
                    .accessibilityLabel("Description")
                    .accessibilityIdentifier("issue-words")
                    .padding(.vertical, 14)
                if !mentions.isEmpty {
                    PhoneMentionList(mentions: mentions, pick: pick)
                        .padding(.bottom, 10)
                }
                if !written.files.isEmpty {
                    VStack(spacing: 8) {
                        ForEach(written.files) { file in
                            FileRow(file: file, look: { look(file) }, remove: { remove(file) })
                        }
                    }
                    .padding(.bottom, 16)
                }
            }
            .padding(.horizontal, 18)
            .frame(maxWidth: 720)
            .frame(maxWidth: .infinity)
        }
        .onChange(of: list) {
            // Another list has other components.
            if let component = written.component, chosenList?.components.contains(component) != true { written.component = nil }
        }
    }

    private func field<Content: View>(_ name: LocalizedStringKey, @ViewBuilder content: () -> Content) -> some View {
        HStack(spacing: 8) {
            Text(name)
                .foregroundStyle(.secondary)
            content()
                .labelsHidden()
                .pickerStyle(.menu)
            Spacer(minLength: 0)
        }
        .font(.system(size: 17))
        .padding(.vertical, 6)
        .overlay(alignment: .bottom) { Brand.line.frame(height: 1) }
    }

    // MARK: Mentions

    private var mentions: [ChatRules.Mention] {
        guard focus == .words, let before = PhoneMentionList.before(written.text, selection), ChatRules.mentionBegun(in: before) != nil else { return [] }
        return model.mentions(for: before)
    }

    private func pick(_ mention: ChatRules.Mention) {
        guard let before = PhoneMentionList.before(written.text, selection) else { return }
        let (text, caret) = PhoneMentionList.complete(written.text, before: before, with: mention)
        written.text = text
        selection = TextSelection(insertionPoint: caret)
    }

    // MARK: What the person does

    private func file() {
        guard canFile else { return }
        working = true
        Task {
            defer { working = false }
            if let thread {
                thread.save(written, before: before)
            } else if await model.file(written, in: list) == nil {
                // Not filed: the sheet stays, with what was written.
                return
            }
            close(discarding: false)
        }
    }

    /// Closes the sheet. Files attached here and not kept are let go.
    private func close(discarding: Bool) {
        if discarding, let core = model.core {
            for file in added {
                Task { try? await core.perform("cancelAttachment", ["file": file]) }
            }
        }
        dismiss()
    }

    private func attach(_ urls: [URL]) async {
        guard let core = model.core else { return }
        for url in urls where written.files.count < IssueWritten.mostFiles {
            do {
                let file = try await Files(core: core).attach(url)
                written.files.append(file)
                added.insert(file.id)
            } catch {
                model.failure = error.said
            }
        }
    }

    private func remove(_ file: Attachment) {
        written.files.removeAll { $0.id == file.id }
        // One attached here is let go; one the issue already had stays the server's.
        if added.remove(file.id) != nil, let core = model.core {
            Task { try? await core.perform("cancelAttachment", ["file": file.id]) }
        }
    }

    private func look(_ file: Attachment) {
        guard let core = model.core else { return }
        Task {
            do {
                looking = try await Files(core: core).copy(file.id)
            } catch {
                model.failure = error.said
            }
        }
    }
}

/// Making an issue list, or changing one: its name and key, what it is for, and the
/// components and milestones its issues are sorted by (decision 0104).
struct PhoneIssueListSheet: View {
    @Environment(IssuesModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    /// The list being changed; nil for a new one.
    let editing: IssueList?
    @State private var written = IssueListWritten()
    @State private var space = ""
    @State private var component = ""
    @State private var milestone = ""

    var body: some View {
        NavigationStack {
            Form {
                if editing == nil {
                    Section {
                        Picker("Space", selection: $space) {
                            ForEach(model.navigation.spaces) { space in
                                Text(verbatim: space.name).tag(space.id)
                            }
                        }
                    } footer: {
                        Text("Everyone in the space can see its issues and file them.")
                    }
                }
                Section {
                    TextField("Name", text: $written.name)
                        .onChange(of: written.name) { written.named() }
                    TextField("Key", text: Binding(get: { written.key }, set: { typed in
                        written.key = String(typed.uppercased().prefix(10))
                        written.keyTyped = true
                    }))
                    .font(.body.monospaced())
                    .textInputAutocapitalization(.characters)
                    .autocorrectionDisabled()
                } footer: {
                    if written.key.isEmpty || IssueRules.isKey(written.key) {
                        Text("Its issues are numbered from it: \(written.key.isEmpty ? "BUG" : written.key)-42")
                    } else {
                        Text("A capital letter, then one to nine capital letters or digits.")
                            .foregroundStyle(Brand.red)
                    }
                }
                Section("Description") {
                    TextField("What the list is for", text: $written.description, axis: .vertical)
                        .lineLimit(2...6)
                }
                Section("Components") {
                    ForEach(written.components, id: \.self) { name in
                        Text(verbatim: name)
                    }
                    .onDelete { written.components.remove(atOffsets: $0) }
                    HStack {
                        TextField("New Component", text: $component)
                            .onSubmit(addComponent)
                        Button("Add", action: addComponent)
                            .disabled(component.trimmed.isEmpty || written.components.count >= IssueListWritten.mostComponents)
                    }
                }
                Section("Milestones") {
                    ForEach($written.milestones) { $milestone in
                        VStack(alignment: .leading, spacing: 8) {
                            TextField("Name", text: $milestone.name)
                                .accessibilityLabel("Milestone’s name")
                            PhoneDueField(due: $milestone.due)
                            if milestone.id != nil {
                                Toggle("Closed", isOn: $milestone.closed)
                            }
                        }
                        // One not yet made can be taken out again; one that is made is closed.
                        .deleteDisabled(milestone.id != nil)
                    }
                    .onDelete { offsets in
                        written.milestones.remove(atOffsets: offsets)
                    }
                    HStack {
                        TextField("New Milestone", text: $milestone)
                            .onSubmit(addMilestone)
                        Button("Add", action: addMilestone)
                            .disabled(milestone.trimmed.isEmpty)
                    }
                }
            }
            .scrollContentBackground(.hidden)
            .background(Brand.paper)
            .navigationTitle(editing.map { String(localized: "Edit \($0.name)") } ?? String(localized: "New Issue List"))
            .toolbarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel", systemImage: "xmark") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(editing == nil ? "Create" : "Save", systemImage: "checkmark", action: save)
                        .buttonStyle(.glassProminent)
                        .tint(Brand.plum)
                        .disabled(!written.valid || (editing == nil && space.isEmpty))
                }
            }
        }
        .tint(Brand.tint)
        .onAppear {
            if let editing { written = IssueListWritten(editing) }
            space = model.navigation.spaces.first?.id ?? ""
        }
    }

    private func addComponent() {
        let name = component.trimmed
        guard !name.isEmpty, !written.components.contains(name), written.components.count < IssueListWritten.mostComponents else { return }
        written.components.append(name)
        component = ""
    }

    private func addMilestone() {
        guard !milestone.trimmed.isEmpty else { return }
        written.milestones.append(IssueListWritten.Milestone(name: milestone.trimmed))
        milestone = ""
    }

    private func save() {
        // What is typed and not yet added is added.
        addComponent()
        addMilestone()
        if let editing {
            model.save(written, of: editing)
        } else {
            let space = space
            let written = written
            Task { await model.makeList(written, in: space) }
        }
        dismiss()
    }
}

/// The day a milestone is due, if it has one.
private struct PhoneDueField: View {
    @Binding var due: Date?

    var body: some View {
        if let day = due {
            HStack {
                DatePicker("Due", selection: Binding(get: { day }, set: { due = $0 }), displayedComponents: .date)
                Button("No Due Date", systemImage: "xmark.circle.fill") { due = nil }
                    .labelStyle(.iconOnly)
                    .foregroundStyle(.tertiary)
                    .buttonStyle(.borderless)
            }
        } else {
            Button("Set a Due Date") { due = Calendar.current.date(byAdding: .day, value: 14, to: .now) }
                .buttonStyle(.borderless)
        }
    }
}
#endif
