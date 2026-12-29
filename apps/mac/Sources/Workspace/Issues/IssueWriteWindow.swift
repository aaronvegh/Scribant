#if os(macOS)
import QuickLook
import SwiftUI
import UniformTypeIdentifiers

/// An issue being written, in a window of its own (decision 0176), so that the list, or the
/// mail it is about, can be read beside it: a new one to file, or one there to change.
struct IssueWriteWindow: View {
    @Environment(IssuesModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let ref: IssueWriteRef
    @State private var list = ""
    @State private var written = IssueWritten()
    /// What it was when the window opened, to know what was changed.
    @State private var before = IssueWritten()
    /// The issue being edited.
    @State private var thread: IssueThread?
    @State private var ready = false
    @State private var working = false
    @State private var choosingFiles = false
    @State private var choices = MentionChoices()
    /// Counts the times the title asked the words to take the keyboard, with Return.
    @State private var wordsAsked = 0
    @State private var confirmingClose = false
    /// The window has done its work, or the person said to discard it.
    @State private var settled = false
    @State private var looking: URL?
    /// The files attached in this window, which are let go if it is closed without saving.
    @State private var added: Set<String> = []
    @AppStorage("textSize") private var textSize = 15.0
    @FocusState private var focus: Field?

    private enum Field {
        case title
    }

    private var editing: Bool { ref.issue != nil }
    private var chosenList: IssueList? { model.navigation.lists.first { $0.id == list } }

    var body: some View {
        VStack(spacing: 0) {
            if ready {
                form
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .foregroundStyle(Brand.text)
        .background(Brand.paper.ignoresSafeArea())
        .tint(Brand.tint)
        .frame(minWidth: 580, minHeight: 480)
        .navigationTitle(title)
        // The issue is read once Issues knows the user's lists.
        .task(id: model.loaded) { await begin() }
        .onDisappear {
            thread?.stop()
            thread = nil
        }
        .onWindowClosing {
            if settled || written == before { return true }
            confirmingClose = true
            return false
        }
        .confirmationDialog(editing ? "Discard your changes to this issue?" : "Discard this issue?", isPresented: $confirmingClose) {
            Button(editing ? "Discard Changes" : "Discard Issue", role: .destructive) { close(discarding: true) }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text(editing ? "What you changed here has not been saved." : "It has not been filed, and what you wrote will be lost.")
        }
        .quickLookPreview($looking)
        .fileImporter(isPresented: $choosingFiles, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            if case .success(let urls) = result { attach(urls) }
        }
        .dropDestination(for: URL.self) { urls, _ in
            let files = urls.filter(\.isFileURL)
            attach(files)
            return !files.isEmpty
        }
        .alert("Issues Could Not Do That", isPresented: Binding(get: { model.failure != nil && ready }, set: { if !$0 { model.failure = nil } })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(verbatim: model.failure ?? "")
        }
    }

    private var title: String {
        let words = written.title.trimmed
        if !words.isEmpty { return words }
        return editing ? String(localized: "Edit Issue") : String(localized: "New Issue")
    }

    /// Reads the issue to change, or sets a new one where it was asked for.
    private func begin() async {
        guard model.loaded, !ready else { return }
        list = ref.list
        if let issue = ref.issue {
            guard let made = model.thread(for: issue) else { return }
            thread = made
            made.start()
            // Its words are read once the issue is.
            for _ in 0..<100 where !made.loaded { try? await Task.sleep(for: .milliseconds(50)) }
            guard let now = await made.written() else {
                model.failure = String(localized: "This issue is gone: it was deleted, or you can no longer see it.")
                return
            }
            written = now
        } else {
            written = IssueWritten(component: ref.component, milestone: ref.milestone)
        }
        before = written
        ready = true
        focus = .title
    }

    private var form: some View {
        VStack(spacing: 0) {
            actions
            if !editing {
                if model.navigation.lists.count > 1 {
                    field("List") {
                        Picker("List", selection: $list) {
                            ForEach(model.navigation.lists) { other in
                                Text(verbatim: other.name).tag(other.id)
                            }
                        }
                    }
                    rule
                }
                if let components = chosenList?.components, !components.isEmpty {
                    field("Component") {
                        Picker("Component", selection: $written.component) {
                            Text("None").tag(nil as String?)
                            ForEach(components, id: \.self) { Text(verbatim: $0).tag($0 as String?) }
                        }
                    }
                    rule
                }
            }
            TextField("Title", text: $written.title, prompt: Text("Title"))
                .textFieldStyle(.plain)
                .font(.system(size: 20, weight: .bold, design: .serif))
                .focused($focus, equals: .title)
                .accessibilityLabel("Title")
                .padding(.horizontal, 20)
                .padding(.vertical, 10)
                .onSubmit { wordsAsked += 1 }
            rule
            // An "@" offers the org's people, and those named are told once it is filed.
            WritingField(
                text: $written.text,
                label: String(localized: "Description"),
                size: textSize,
                names: model.mentionNames,
                mentions: model.mentions(for:),
                choices: choices,
                focus: wordsAsked == 0 ? nil : String(wordsAsked),
                submit: {},
                attach: attach,
                returnBeginsLine: true,
                fills: true
            )
            .padding(.horizontal, 20)
            .padding(.top, 12)
            .overlay(alignment: .topLeading) {
                if written.text.isEmpty {
                    Text("What happened, and what you expected…")
                        .font(.system(size: textSize))
                        .foregroundStyle(.tertiary)
                        .padding(.leading, 20)
                        .padding(.top, 12)
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
            }
            // Whom an "@" could mean, at the foot of the words.
            .overlay(alignment: .bottomLeading) {
                if !choices.offered.isEmpty {
                    MentionList(choices: choices)
                        .padding(.leading, 20)
                        .padding(.bottom, 10)
                }
            }
            files
        }
        .onChange(of: list) {
            // Another list has other components.
            if let component = written.component, chosenList?.components.contains(component) != true { written.component = nil }
        }
    }

    /// What is done with the issue, in a bar of its own, as in a new message's window.
    private var actions: some View {
        HStack(spacing: 16) {
            Button(action: file) {
                Label(editing ? "Save" : "File Issue", systemImage: editing ? "checkmark" : "ladybug.fill")
                    .font(.system(size: 13, weight: .semibold))
                    .padding(.horizontal, 11)
                    .padding(.vertical, 5)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .foregroundStyle(Brand.cream)
            .background(Brand.plum, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
            .opacity(canFile ? 1 : 0.45)
            .disabled(!canFile)
            .keyboardShortcut(.return, modifiers: .command)
            .help(editing ? "Save (⌘Return)" : "File Issue (⌘Return)")
            Button {
                choosingFiles = true
            } label: {
                Label("Attach", systemImage: "paperclip")
            }
            .disabled(written.files.count >= IssueWritten.mostFiles)
            Spacer()
        }
        .labelStyle(.titleAndIcon)
        .buttonStyle(.borderless)
        .tint(Brand.text)
        .foregroundStyle(Brand.text)
        .font(.system(size: 13))
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .background(Brand.paperShade)
        .overlay(alignment: .bottom) { Brand.line.frame(height: 1) }
    }

    private var canFile: Bool {
        written.canFile && !working && (!editing || written != before)
    }

    private var rule: some View { Brand.line.frame(height: 1).padding(.leading, 20) }

    private func field<Content: View>(_ name: LocalizedStringKey, @ViewBuilder content: () -> Content) -> some View {
        HStack(spacing: 6) {
            Text(name)
                .font(.system(size: 13))
                .foregroundStyle(.secondary)
                .frame(width: 84, alignment: .leading)
            content()
                .labelsHidden()
                .pickerStyle(.menu)
                .buttonStyle(.borderless)
                .fixedSize()
            Spacer()
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 7)
    }

    @ViewBuilder private var files: some View {
        if !written.files.isEmpty {
            ScrollView(.horizontal) {
                HStack(spacing: 8) {
                    ForEach(written.files) { file in
                        FileRow(file: file, look: { look(file) }, open: { look(file) }, save: {}, remove: { remove(file) })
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

    // MARK: What the person does

    private func file() {
        guard canFile else { return }
        working = true
        Task {
            defer { working = false }
            if let thread {
                thread.save(written, before: before)
            } else if await model.file(written, in: list) == nil {
                // Not filed: the window stays, with what was written.
                return
            }
            close(discarding: false)
        }
    }

    /// Closes the window. Files attached here and not kept are let go.
    private func close(discarding: Bool) {
        if discarding, let core = model.core {
            for file in added {
                Task { try? await core.perform("cancelAttachment", ["file": file]) }
            }
        }
        settled = true
        dismiss()
    }

    private func attach(_ urls: [URL]) {
        guard let core = model.core, !urls.isEmpty else { return }
        Task {
            let scoped = urls.filter { $0.startAccessingSecurityScopedResource() }
            for url in urls where written.files.count < IssueWritten.mostFiles {
                do {
                    let file = try await Files(core: core).attach(url)
                    written.files.append(file)
                    added.insert(file.id)
                } catch {
                    model.failure = error.said
                }
            }
            scoped.forEach { $0.stopAccessingSecurityScopedResource() }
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
#endif
