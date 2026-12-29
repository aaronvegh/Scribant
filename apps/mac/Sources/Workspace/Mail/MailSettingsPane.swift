#if os(macOS)
import SwiftUI

/// Mail's settings (decision 0067): what a person sets up for their own mail. Each change is
/// kept as it is made, and follows their devices.
struct MailSettingsPane: View {
    enum Part: String, CaseIterable, Identifiable {
        case signatures, templates, rules, away, forwarding, tags, delegates, images

        var id: String { rawValue }

        var title: LocalizedStringKey {
            switch self {
            case .signatures: "Signatures"
            case .templates: "Templates"
            case .rules: "Rules"
            case .away: "Out of Office"
            case .forwarding: "Forwarding"
            case .tags: "Folders & Labels"
            case .delegates: "Delegates"
            case .images: "Remote Images"
            }
        }

        var symbol: String {
            switch self {
            case .signatures: "signature"
            case .templates: "doc.on.doc"
            case .rules: "arrow.triangle.branch"
            case .away: "airplane"
            case .forwarding: "arrowshape.turn.up.right"
            case .tags: "folder"
            case .delegates: "person.2"
            case .images: "photo"
            }
        }
    }

    @Environment(MailModel.self) private var model
    @AppStorage("settings.mail.part") private var section = Part.signatures

    var body: some View {
        HStack(spacing: 0) {
            // The parts, listed as System Settings lists its own.
            List(selection: Binding(get: { section }, set: { if let chosen = $0 { section = chosen } })) {
                ForEach(Part.allCases) { item in
                    Label(item.title, systemImage: item.symbol).tag(item)
                }
            }
            .listStyle(.sidebar)
            .safeAreaInset(edge: .bottom, alignment: .leading) {
                if model.settings.pending {
                    Label("Saving…", systemImage: "arrow.triangle.2.circlepath")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .padding(12)
                }
            }
            .frame(width: 200)
            Divider()
            Group {
                if !model.loaded || model.navigation.own == nil {
                    ProgressView()
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    switch section {
                    case .signatures: MailSignatureSettings()
                    case .templates: MailTemplateSettings()
                    case .rules: MailRuleSettings()
                    case .away: MailAwaySettings()
                    case .forwarding: MailForwardingSettings()
                    case .tags: MailTagSettings()
                    case .delegates: MailDelegateSettings()
                    case .images: MailImageSettings()
                    }
                }
            }
        }
        .alert("Mail Could Not Do That", isPresented: Binding(get: { model.failure != nil && model.loaded }, set: { if !$0 { model.failure = nil } })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(verbatim: model.failure ?? "")
        }
    }
}

// MARK: Signatures

/// What new mail from a mailbox ends with.
private struct MailSignatureSettings: View {
    @Environment(MailModel.self) private var model
    @State private var mailbox = ""
    @State private var text = ""
    /// What the mailbox's signature was when it was read: what is typed is kept when it differs.
    @State private var kept: String?

    var body: some View {
        SettingsForm {
            Section {
                let mailboxes = model.navigation.mailboxes
                if mailboxes.count > 1 {
                    Picker("Mailbox", selection: $mailbox) {
                        ForEach(mailboxes) { box in
                            Text(verbatim: model.names.name(of: box.audience)).tag(box.id)
                        }
                    }
                }
                SettingsEditor(title: "Signature", text: $text)
                    .disabled(kept == nil)
                HStack {
                    Spacer()
                    Button("Remove Signature") {
                        text = ""
                        kept = ""
                        model.setSignature("", in: mailbox)
                    }
                    .disabled(kept?.isEmpty ?? true)
                }
            } header: {
                Text("Signatures")
            } footer: {
                SettingsNote("What new mail from a mailbox ends with.")
            }
        }
        .onAppear {
            if mailbox.isEmpty { mailbox = model.navigation.own?.id ?? "" }
        }
        // The mailbox's signature is read as it is typed, to edit.
        .task(id: mailbox) {
            kept = nil
            guard !mailbox.isEmpty else { return }
            let words = await model.typed(model.settings.signatures.first { $0.mailbox == mailbox }?.body)
            guard !Task.isCancelled else { return }
            text = words
            kept = words
        }
        // Kept once the person pauses.
        .task(id: text) {
            guard let kept, text != kept else { return }
            let written = mailbox
            try? await Task.sleep(for: .milliseconds(800))
            // Another mailbox chosen meanwhile has kept this one's already.
            guard !Task.isCancelled, written == mailbox, self.kept != nil else { return }
            self.kept = text
            model.setSignature(text, in: mailbox)
        }
        // Choosing another mailbox keeps what was written for this one first.
        .onChange(of: mailbox) { before, _ in
            if let kept, text != kept, !before.isEmpty { model.setSignature(text, in: before) }
            kept = nil
        }
        .onDisappear {
            if let kept, text != kept { model.setSignature(text, in: mailbox) }
        }
    }
}

// MARK: Templates

/// Words kept to start mail from.
private struct MailTemplateSettings: View {
    @Environment(MailModel.self) private var model
    @State private var editing: Edited?
    @State private var deleting: MailTemplate?

    /// A template being written: a new one has no id.
    struct Edited: Identifiable {
        var template: String?
        var name = ""
        var subject = ""
        var text = ""
        let id = UUID()
    }

    var body: some View {
        SettingsForm {
            Section {
                ForEach(model.settings.templates) { template in
                    HStack(spacing: 10) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: template.name)
                            if let subject = template.subject, !subject.isEmpty {
                                Text(verbatim: subject).font(.callout).foregroundStyle(.secondary).lineLimit(1)
                            }
                        }
                        Spacer()
                        Button("Edit") { edit(template) }
                        Button("Delete", systemImage: "trash") { deleting = template }
                            .labelStyle(.iconOnly)
                            .accessibilityLabel("Delete \(template.name)")
                    }
                }
                HStack {
                    Spacer()
                    Button("New Template…") { editing = Edited() }
                }
            } header: {
                Text("Templates")
            } footer: {
                SettingsNote("Words kept to start mail from: in a new message, choose one under Templates.")
            }
        }
        .sheet(item: $editing) { edited in
            MailTemplateSheet(edited: edited) { done in
                model.saveTemplate(done.template, name: done.name, subject: done.subject, text: done.text)
            }
        }
        .confirmationDialog("Delete the template “\(deleting?.name ?? "")”?", isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } })) {
            Button("Delete", role: .destructive) {
                if let deleting { model.deleteTemplate(deleting.id) }
            }
        }
    }

    private func edit(_ template: MailTemplate) {
        Task {
            let text = await model.typed(template.body)
            editing = Edited(template: template.id, name: template.name, subject: template.subject ?? "", text: text)
        }
    }
}

private struct MailTemplateSheet: View {
    @Environment(\.dismiss) private var dismiss
    @State var edited: MailTemplateSettings.Edited
    let save: (MailTemplateSettings.Edited) -> Void

    var body: some View {
        SettingsSheet(title: edited.template == nil ? "New Template" : "Edit Template", width: 480) {
            Section {
                TextField("Name", text: $edited.name, prompt: Text("Its name in the Templates menu"))
                TextField("Subject", text: $edited.subject, prompt: Text("The subject it fills in, if any"))
                SettingsEditor(title: "Words", text: $edited.text, height: 180)
            }
        } buttons: {
            Spacer()
            Button("Cancel", role: .cancel) { dismiss() }
                .keyboardShortcut(.cancelAction)
            Button("Save") {
                save(edited)
                dismiss()
            }
            .keyboardShortcut(.defaultAction)
            .disabled(edited.name.trimmed.isEmpty || (edited.subject.trimmed.isEmpty && edited.text.trimmed.isEmpty))
        }
    }
}

// MARK: Rules

/// What Mail does by itself with mail as it arrives.
private struct MailRuleSettings: View {
    @Environment(MailModel.self) private var model
    @State private var editing: MailRuleSheet.Edited?
    @State private var deleting: MailRule?

    var body: some View {
        SettingsForm {
            Section {
                ForEach(model.settings.rules) { rule in
                    HStack(spacing: 10) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text("When: \(Text(MailWords.when(rule, names: model.names, navigation: model.navigation)))")
                            Text("Then: \(Text(MailWords.then(rule, navigation: model.navigation)))")
                                .font(.callout)
                                .foregroundStyle(.secondary)
                        }
                        .fixedSize(horizontal: false, vertical: true)
                        Spacer()
                        Button("Edit") { editing = .init(rule: rule) }
                        Button("Delete", systemImage: "trash") { deleting = rule }
                            .labelStyle(.iconOnly)
                            .accessibilityLabel("Delete Rule")
                    }
                }
                HStack {
                    Spacer()
                    Button("New Rule…") { editing = .init(rule: MailRule()) }
                }
            } header: {
                Text("Rules")
            } footer: {
                SettingsNote("What Mail does by itself with mail as it arrives, in this order.")
            }
        }
        .onAppear { model.names.need(model.settings.rules.flatMap(\.from)) }
        .sheet(item: $editing) { edited in
            MailRuleSheet(rule: edited.rule) { model.save($0) }
        }
        .confirmationDialog("Delete this rule?", isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } })) {
            Button("Delete", role: .destructive) {
                if let deleting { model.deleteRule(deleting.id) }
            }
        }
    }
}

private struct MailRuleSheet: View {
    struct Edited: Identifiable {
        let rule: MailRule
        let id = UUID()
    }

    @Environment(MailModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State var rule: MailRule
    let save: (MailRule) -> Void

    var body: some View {
        SettingsSheet(title: rule.id.isEmpty ? "New Rule" : "Edit Rule", width: 520) {
            Section {
                LabeledContent("From") {
                    RecipientField(
                        title: "From",
                        chosen: $rule.from,
                        taken: rule.from,
                        candidates: MailSetupRules.senders(names: model.names, me: model.account?.user ?? ""),
                        names: model.names,
                        outside: false,
                        prompt: "Anyone"
                    )
                }
                TextField("Subject has", text: Binding(get: { rule.subject ?? "" }, set: { rule.subject = $0.isEmpty ? nil : $0 }), prompt: Text("Words in its subject"))
                if model.navigation.mailboxes.count > 1 {
                    Picker("Sent to", selection: $rule.mailbox) {
                        Text("Any of my mailboxes").tag(nil as String?)
                        ForEach(model.navigation.mailboxes) { box in
                            Text(verbatim: model.names.name(of: box.audience)).tag(box.id as String?)
                        }
                    }
                }
            } header: {
                Text("When mail arrives that is")
            } footer: {
                SettingsNote("Every condition given must hold.")
            }
            Section("Then") {
                Picker("File in", selection: $rule.folder) {
                    Text("Leave in the Inbox").tag(nil as String?)
                    Text("Archive").tag("archive" as String?)
                    ForEach(model.navigation.folders) { folder in
                        Text(verbatim: folder.name).tag(folder.id as String?)
                    }
                }
                if !model.navigation.labels.isEmpty {
                    Picker("Label", selection: $rule.label) {
                        Text("No label").tag(nil as String?)
                        ForEach(model.navigation.labels) { label in
                            Text(verbatim: label.name).tag(label.id as String?)
                        }
                    }
                }
                Toggle("Star it", isOn: $rule.star)
                Toggle("Mark it as read", isOn: $rule.read)
            }
        } buttons: {
            Spacer()
            Button("Cancel", role: .cancel) { dismiss() }
                .keyboardShortcut(.cancelAction)
            Button("Save") {
                save(rule)
                dismiss()
            }
            .keyboardShortcut(.defaultAction)
            .disabled(!rule.complete)
        }
    }
}

// MARK: Out of office

/// A reply Mail sends by itself while the person is away.
private struct MailAwaySettings: View {
    @Environment(MailModel.self) private var model
    @State private var on = false
    @State private var away = AwayWritten.new()
    /// What is kept: what is written is kept when it differs.
    @State private var kept: AwayWritten?
    @State private var read = false

    var body: some View {
        SettingsForm {
            Section {
                Toggle("Send an out-of-office reply", isOn: $on)
                    .disabled(!read)
            } header: {
                Text("Out of Office")
            } footer: {
                SettingsNote("A reply Mail sends by itself, once to each person who writes to you while you are away.")
            }
            if on {
                Section {
                    DatePicker("Starts", selection: $away.starts)
                    DatePicker("Ends", selection: $away.ends)
                    TextField("Subject", text: $away.subject)
                    SettingsEditor(title: "Reply", text: $away.text, height: 110)
                } footer: {
                    if !away.valid {
                        Label(away.subject.trimmed.isEmpty ? "It needs a subject." : "It must end after it starts.", systemImage: "exclamationmark.triangle")
                            .foregroundStyle(.red)
                    } else if away.ends < .now {
                        Label("This one has ended: no reply is sent now.", systemImage: "clock")
                            .foregroundStyle(.secondary)
                    }
                }
            }
        }
        // What is set is read once, to edit.
        .task {
            if let set = model.settings.away {
                let text = await model.typed(set.body)
                away = AwayWritten(starts: set.starts, ends: set.ends, subject: set.subject, text: text)
                kept = away
                on = true
            }
            read = true
        }
        .onChange(of: on) {
            guard read else { return }
            if on {
                if kept == nil, away.valid {
                    kept = away
                    model.setAway(away)
                }
            } else if kept != nil {
                kept = nil
                model.setAway(nil)
            }
        }
        // Kept once the person pauses.
        .task(id: away) {
            guard read, on, away.valid, away != kept else { return }
            try? await Task.sleep(for: .milliseconds(800))
            guard !Task.isCancelled else { return }
            kept = away
            model.setAway(away)
        }
        .onDisappear {
            if read, on, away.valid, away != kept { model.setAway(away) }
        }
    }
}

// MARK: Forwarding

/// Who the person's mail is sent on to.
private struct MailForwardingSettings: View {
    @Environment(MailModel.self) private var model

    var body: some View {
        SettingsForm {
            let to = model.settings.forwarding
            Section {
                LabeledContent("Forward to") {
                    RecipientField(
                        title: "Forward to",
                        chosen: Binding(get: { to }, set: { model.setForwarding($0) }),
                        taken: to,
                        candidates: MailSetupRules.forwardees(names: model.names, me: model.account?.user ?? ""),
                        names: model.names,
                        outside: false,
                        most: MailSetupRules.mostForwarded,
                        prompt: "The name of a person or a group"
                    )
                }
            } header: {
                Text("Forwarding")
            } footer: {
                SettingsNote(to.isEmpty
                    ? "Mail to your own mailbox is sent on to these people and groups as well, up to \(MailSetupRules.mostForwarded). You still get it. Your mail is not forwarded now."
                    : "Mail to your own mailbox is sent on to these people and groups as well, up to \(MailSetupRules.mostForwarded). You still get it.")
            }
        }
    }
}

// MARK: Folders and labels

/// The person's folders, where mail is filed, and labels, put on mail.
private struct MailTagSettings: View {
    @Environment(MailModel.self) private var model

    var body: some View {
        SettingsForm {
            MailTagList(kind: .folder, title: "Folders", new: "New Folder", tags: model.navigation.folders, note: "A conversation is filed in one folder. Deleting a folder doesn’t delete its mail: it shows in the Archive.")
            MailTagList(kind: .label, title: "Labels", new: "New Label", tags: model.navigation.labels, note: "A conversation can have any number of labels. Folders and labels are yours alone.")
        }
    }
}

private struct MailTagList: View {
    @Environment(MailModel.self) private var model
    let kind: MailTagKind
    let title: LocalizedStringKey
    let new: LocalizedStringKey
    let tags: [MailTag]
    let note: LocalizedStringKey
    @State private var name = ""
    @State private var renaming: String?
    @State private var renamed = ""
    @State private var deleting: MailTag?
    @FocusState private var typing: Bool

    var body: some View {
        Section {
            ForEach(tags) { tag in
                HStack(spacing: 8) {
                    Image(systemName: kind == .folder ? "folder" : "tag")
                        .foregroundStyle(.secondary)
                        .frame(width: 18)
                        .accessibilityHidden(true)
                    if renaming == tag.id {
                        TextField("Name", text: $renamed)
                            .labelsHidden()
                            .accessibilityLabel("Name")
                            .focused($typing)
                            .onSubmit { rename(tag) }
                            .onExitCommand { renaming = nil }
                        Button("Save") { rename(tag) }
                    } else {
                        Text(verbatim: tag.name)
                        Spacer()
                        Button("Rename") {
                            renamed = tag.name
                            renaming = tag.id
                            typing = true
                        }
                        Button("Delete", systemImage: "trash") { deleting = tag }
                            .labelStyle(.iconOnly)
                            .accessibilityLabel("Delete \(tag.name)")
                    }
                }
                .opacity(tag.pending ? 0.6 : 1)
            }
            HStack(spacing: 8) {
                TextField(new, text: $name, prompt: Text(new))
                    .labelsHidden()
                    .accessibilityLabel(new)
                    .onSubmit(add)
                Button("Add", action: add)
                    .disabled(name.trimmed.isEmpty)
            }
        } header: {
            Text(title)
        } footer: {
            SettingsNote(note)
        }
        .confirmationDialog(
            kind == .folder ? "Delete the folder “\(deleting?.name ?? "")”?" : "Delete the label “\(deleting?.name ?? "")”?",
            isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } })
        ) {
            Button("Delete", role: .destructive) {
                if let deleting { model.deleteTag(kind, deleting.id) }
            }
        } message: {
            Text(kind == .folder ? "Its mail is not deleted: it shows in the Archive." : "It is taken off the mail that has it.")
        }
    }

    private func add() {
        guard !name.trimmed.isEmpty else { return }
        model.saveTag(kind, name: name)
        name = ""
    }

    private func rename(_ tag: MailTag) {
        if !renamed.trimmed.isEmpty, renamed.trimmed != tag.name { model.saveTag(kind, tag.id, name: renamed) }
        renaming = nil
    }
}

// MARK: Delegates

/// Who can read and send mail from the person's own mailbox.
private struct MailDelegateSettings: View {
    @Environment(MailModel.self) private var model

    var body: some View {
        SettingsForm {
            let delegates = model.navigation.own?.delegates ?? []
            Section {
                LabeledContent("Delegates") {
                    RecipientField(
                        title: "Delegates",
                        chosen: Binding(get: { delegates }, set: { chosen in
                            for person in delegates where !chosen.contains(person) { model.setDelegate(person, on: false) }
                            for person in chosen where !delegates.contains(person) { model.setDelegate(person, on: true) }
                        }),
                        taken: delegates,
                        candidates: MailSetupRules.delegates(names: model.names, me: model.account?.user ?? ""),
                        names: model.names,
                        outside: false,
                        prompt: "A person’s name"
                    )
                }
            } header: {
                Text("Delegates")
            } footer: {
                SettingsNote(delegates.isEmpty
                    ? "People who can read your mailbox and send mail from it. What they send says who wrote it. Nobody else reads your mailbox now."
                    : "People who can read your mailbox and send mail from it. What they send says who wrote it.")
            }
        }
    }
}

// MARK: Remote images

/// The senders' domains whose remote images load without asking.
private struct MailImageSettings: View {
    @Environment(MailModel.self) private var model

    var body: some View {
        SettingsForm {
            let domains = model.settings.images.sorted()
            Section {
                if domains.isEmpty {
                    Text("None yet. Choose “Always for…” above mail from outside to add one.")
                        .foregroundStyle(.secondary)
                } else {
                    ForEach(domains, id: \.self) { domain in
                        HStack {
                            Text(verbatim: domain)
                            Spacer()
                            Button("Remove") { model.stopTrusting(domain) }
                        }
                    }
                }
            } header: {
                Text("Remote Images")
            } footer: {
                SettingsNote("Loading a remote image tells its sender that you read the mail, so Mail asks first. These are the senders’ domains you chose to load images from always.")
            }
        }
    }
}
#endif
