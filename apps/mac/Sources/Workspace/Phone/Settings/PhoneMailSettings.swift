#if os(iOS)
import SwiftUI

/// Mail's settings (decision 0067): what a person sets up for their own mail, each kept as it
/// is changed, and following their devices. Out of office, signatures, templates and rules on
/// the pane, as the mock draws them; forwarding, folders and labels, delegates and remote
/// images each pushed from the foot.
struct PhoneMailSettings: View {
    @Environment(MailModel.self) private var model
    @State private var template: PhoneTemplateSheet.Edited?
    @State private var rule: PhoneRuleSheet.Edited?

    var body: some View {
        Group {
            if !model.loaded || model.navigation.own == nil {
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                list
            }
        }
        .navigationTitle("Mail")
        .toolbar {
            if model.settings.pending {
                ToolbarItem(placement: .status) {
                    Label("Saving…", systemImage: "arrow.triangle.2.circlepath")
                        .labelStyle(.titleAndIcon)
                        .font(.system(size: 13))
                        .foregroundStyle(.secondary)
                }
            }
        }
        .sheet(item: $template) { edited in
            PhoneTemplateSheet(edited: edited) { done in
                model.saveTemplate(done.template, name: done.name, subject: done.subject, text: done.text)
            }
        }
        .sheet(item: $rule) { edited in
            PhoneRuleSheet(rule: edited.rule) { model.save($0) }
        }
        .onAppear { model.names.need(model.settings.rules.flatMap(\.from)) }
        .alert("Mail Could Not Do That", isPresented: Binding(get: { model.failure != nil && model.loaded }, set: { if !$0 { model.failure = nil } })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(verbatim: model.failure ?? "")
        }
    }

    private var list: some View {
        List {
            PhoneAwaySettings()
            Section {
                ForEach(model.navigation.mailboxes) { box in
                    NavigationLink {
                        PhoneSignature(mailbox: box.id)
                    } label: {
                        LabeledContent(model.names.name(of: box.audience), value: signature(of: box.id))
                    }
                }
            } header: {
                Text("Signatures")
            } footer: {
                Text("What new mail from a mailbox ends with.")
            }
            Section {
                ForEach(model.settings.templates) { template in
                    Button { edit(template) } label: {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: template.name)
                                .foregroundStyle(Brand.text)
                            if let subject = template.subject, !subject.isEmpty {
                                Text(verbatim: subject)
                                    .font(.system(size: 15))
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                            }
                        }
                    }
                    .swipeActions {
                        Button("Delete", systemImage: "trash", role: .destructive) { model.deleteTemplate(template.id) }
                    }
                }
                Button("New Template…", systemImage: "plus") { self.template = PhoneTemplateSheet.Edited() }
            } header: {
                Text("Templates")
            } footer: {
                Text("Words kept to start mail from: in new mail, choose one under Templates.")
            }
            Section {
                ForEach(model.settings.rules) { rule in
                    Button { self.rule = .init(rule: rule) } label: {
                        VStack(alignment: .leading, spacing: 2) {
                            Text("When: \(Text(MailWords.when(rule, names: model.names, navigation: model.navigation)))")
                                .foregroundStyle(Brand.text)
                            Text("Then: \(Text(MailWords.then(rule, navigation: model.navigation)))")
                                .font(.system(size: 15))
                                .foregroundStyle(.secondary)
                        }
                    }
                    .swipeActions {
                        Button("Delete", systemImage: "trash", role: .destructive) { model.deleteRule(rule.id) }
                    }
                }
                Button("New Rule…", systemImage: "plus") { rule = .init(rule: MailRule()) }
            } header: {
                Text("Rules")
            } footer: {
                Text("What Mail does by itself with mail as it arrives, in this order.")
            }
            Section {
                NavigationLink {
                    PhoneForwarding()
                } label: {
                    LabeledContent("Forwarding", value: model.settings.forwarding.isEmpty ? String(localized: "Off") : model.settings.forwarding.map(model.names.name(of:)).formatted(.list(type: .and)))
                }
                NavigationLink {
                    PhoneMailTags()
                } label: {
                    Text("Folders & Labels")
                }
                NavigationLink {
                    PhoneDelegates()
                } label: {
                    LabeledContent("Delegates", value: (model.navigation.own?.delegates ?? []).isEmpty ? String(localized: "None") : "\(model.navigation.own?.delegates.count ?? 0)")
                }
                NavigationLink {
                    PhoneRemoteImages()
                } label: {
                    LabeledContent("Remote Images", value: model.settings.images.isEmpty ? String(localized: "Ask") : "\(model.settings.images.count)")
                }
            }
        }
    }

    /// Whether a mailbox has a signature, beside its name.
    private func signature(of mailbox: String) -> String {
        model.settings.signatures.contains { $0.mailbox == mailbox } ? String(localized: "On") : String(localized: "None")
    }

    private func edit(_ template: MailTemplate) {
        Task {
            let text = await model.typed(template.body)
            self.template = PhoneTemplateSheet.Edited(template: template.id, name: template.name, subject: template.subject ?? "", text: text)
        }
    }
}

/// A place to type in the settings, as tall as a few lines.
private struct PhoneSettingsEditor: View {
    let title: LocalizedStringKey
    @Binding var text: String
    var height: CGFloat = 160

    var body: some View {
        TextEditor(text: $text)
            .font(.body)
            .frame(minHeight: height)
            .accessibilityLabel(title)
    }
}

// MARK: Out of office

/// A reply Mail sends by itself while the person is away.
private struct PhoneAwaySettings: View {
    @Environment(MailModel.self) private var model
    @State private var on = false
    @State private var away = AwayWritten.new()
    /// What is kept: what is written is kept when it differs.
    @State private var kept: AwayWritten?
    @State private var read = false

    var body: some View {
        Section {
            Toggle("Send an out-of-office reply", isOn: $on)
                .disabled(!read)
            if on {
                DatePicker("Starts", selection: $away.starts)
                DatePicker("Ends", selection: $away.ends)
                TextField("Subject", text: $away.subject)
                PhoneSettingsEditor(title: "Reply", text: $away.text, height: 120)
            }
        } header: {
            Text("Out of Office")
        } footer: {
            if on, !away.valid {
                Label(away.subject.trimmed.isEmpty ? "It needs a subject." : "It must end after it starts.", systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.red)
            } else if on, away.ends < .now {
                Label("This one has ended: no reply is sent now.", systemImage: "clock")
            } else {
                Text("Mail sent to you is answered once per sender while you’re away.")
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

// MARK: Signatures

/// What new mail from a mailbox ends with, kept as the person pauses.
private struct PhoneSignature: View {
    let mailbox: String
    @Environment(MailModel.self) private var model
    @State private var text = ""
    /// What the signature was when it was read: what is typed is kept when it differs.
    @State private var kept: String?

    var body: some View {
        List {
            Section {
                PhoneSettingsEditor(title: "Signature", text: $text)
                    .disabled(kept == nil)
            } footer: {
                Text("What new mail from this mailbox ends with. It is kept as you type.")
            }
            Section {
                Button("Remove Signature", role: .destructive) {
                    text = ""
                    kept = ""
                    model.setSignature("", in: mailbox)
                }
                .disabled(kept?.isEmpty ?? true)
            }
        }
        .navigationTitle(model.navigation.mailboxes.first { $0.id == mailbox }.map { model.names.name(of: $0.audience) } ?? String(localized: "Signature"))
        .navigationBarTitleDisplayMode(.inline)
        // The signature is read as it is typed, to edit.
        .task {
            let words = await model.typed(model.settings.signatures.first { $0.mailbox == mailbox }?.body)
            guard !Task.isCancelled else { return }
            text = words
            kept = words
        }
        // Kept once the person pauses.
        .task(id: text) {
            guard let kept, text != kept else { return }
            try? await Task.sleep(for: .milliseconds(800))
            guard !Task.isCancelled, self.kept != nil else { return }
            self.kept = text
            model.setSignature(text, in: mailbox)
        }
        .onDisappear {
            if let kept, text != kept { model.setSignature(text, in: mailbox) }
        }
    }
}

// MARK: Templates

private struct PhoneTemplateSheet: View {
    /// A template being written: a new one has no id.
    struct Edited: Identifiable {
        var template: String?
        var name = ""
        var subject = ""
        var text = ""
        let id = UUID()
    }

    @Environment(\.dismiss) private var dismiss
    @State var edited: Edited
    let save: (Edited) -> Void

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField("Name", text: $edited.name, prompt: Text("Its name under Templates"))
                    TextField("Subject", text: $edited.subject, prompt: Text("The subject it fills in, if any"))
                }
                Section("Words") {
                    PhoneSettingsEditor(title: "Words", text: $edited.text, height: 200)
                }
            }
            .navigationTitle(edited.template == nil ? "New Template" : "Edit Template")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel", systemImage: "xmark", role: .cancel) { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save", systemImage: "checkmark") {
                        save(edited)
                        dismiss()
                    }
                    .disabled(edited.name.trimmed.isEmpty || (edited.subject.trimmed.isEmpty && edited.text.trimmed.isEmpty))
                }
            }
        }
    }
}

// MARK: Rules

private struct PhoneRuleSheet: View {
    struct Edited: Identifiable {
        let rule: MailRule
        let id = UUID()
    }

    @Environment(MailModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State var rule: MailRule
    let save: (MailRule) -> Void

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    RecipientField(
                        title: "From",
                        chosen: $rule.from,
                        taken: rule.from,
                        candidates: MailSetupRules.senders(names: model.names, me: model.account?.user ?? ""),
                        names: model.names,
                        outside: false,
                        prompt: "From anyone"
                    )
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
                    Text("Every condition given must hold.")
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
            }
            .navigationTitle(rule.id.isEmpty ? "New Rule" : "Edit Rule")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel", systemImage: "xmark", role: .cancel) { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save", systemImage: "checkmark") {
                        save(rule)
                        dismiss()
                    }
                    .disabled(!rule.complete)
                }
            }
        }
    }
}

// MARK: Forwarding

/// Who the person's mail is sent on to.
private struct PhoneForwarding: View {
    @Environment(MailModel.self) private var model

    var body: some View {
        let to = model.settings.forwarding
        List {
            Section {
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
            } footer: {
                Text(to.isEmpty
                    ? "Mail to your own mailbox is sent on to these people and groups as well, up to \(MailSetupRules.mostForwarded). You still get it. Your mail is not forwarded now."
                    : "Mail to your own mailbox is sent on to these people and groups as well, up to \(MailSetupRules.mostForwarded). You still get it.")
            }
        }
        .navigationTitle("Forwarding")
        .navigationBarTitleDisplayMode(.inline)
    }
}

// MARK: Folders and labels

/// The person's folders, where mail is filed, and labels, put on mail.
private struct PhoneMailTags: View {
    @Environment(MailModel.self) private var model
    /// A folder or a label being named: a new one, or one renamed.
    @State private var naming: (kind: MailTagKind, tag: MailTag?)?
    @State private var name = ""
    @State private var deleting: (kind: MailTagKind, tag: MailTag)?

    var body: some View {
        List {
            tags(.folder, model.navigation.folders, title: "Folders", new: "New Folder…", note: "A conversation is filed in one folder. Deleting a folder doesn’t delete its mail: it shows in the Archive.")
            tags(.label, model.navigation.labels, title: "Labels", new: "New Label…", note: "A conversation can have any number of labels. Folders and labels are yours alone.")
        }
        .navigationTitle("Folders & Labels")
        .navigationBarTitleDisplayMode(.inline)
        .alert(naming?.tag == nil ? (naming?.kind == .label ? "New Label" : "New Folder") : "Rename", isPresented: Binding(get: { naming != nil }, set: { if !$0 { naming = nil } })) {
            TextField("Name", text: $name)
            Button(naming?.tag == nil ? "Create" : "Rename") {
                if let naming, !name.trimmed.isEmpty, name.trimmed != naming.tag?.name { model.saveTag(naming.kind, naming.tag?.id, name: name) }
            }
            Button("Cancel", role: .cancel) {}
        }
        .confirmationDialog(
            deleting?.kind == .folder ? "Delete the folder “\(deleting?.tag.name ?? "")”?" : "Delete the label “\(deleting?.tag.name ?? "")”?",
            isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
            titleVisibility: .visible
        ) {
            Button("Delete", role: .destructive) {
                if let deleting { model.deleteTag(deleting.kind, deleting.tag.id) }
            }
        } message: {
            Text(deleting?.kind == .folder ? "Its mail is not deleted: it shows in the Archive." : "It is taken off the mail that has it.")
        }
    }

    private func tags(_ kind: MailTagKind, _ tags: [MailTag], title: LocalizedStringKey, new: LocalizedStringKey, note: LocalizedStringKey) -> some View {
        Section {
            ForEach(tags) { tag in
                Label(tag.name, systemImage: kind == .folder ? "folder" : "tag")
                    .opacity(tag.pending ? 0.6 : 1)
                    .swipeActions {
                        Button("Delete", systemImage: "trash", role: .destructive) { deleting = (kind, tag) }
                        Button("Rename", systemImage: "pencil") {
                            name = tag.name
                            naming = (kind, tag)
                        }
                    }
                    .contextMenu {
                        Button("Rename…", systemImage: "pencil") {
                            name = tag.name
                            naming = (kind, tag)
                        }
                        Button("Delete…", systemImage: "trash", role: .destructive) { deleting = (kind, tag) }
                    }
            }
            Button(new, systemImage: "plus") {
                name = ""
                naming = (kind, nil)
            }
        } header: {
            Text(title)
        } footer: {
            Text(note)
        }
    }
}

// MARK: Delegates

/// Who can read and send mail from the person's own mailbox.
private struct PhoneDelegates: View {
    @Environment(MailModel.self) private var model

    var body: some View {
        let delegates = model.navigation.own?.delegates ?? []
        List {
            Section {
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
            } footer: {
                Text(delegates.isEmpty
                    ? "People who can read your mailbox and send mail from it. What they send says who wrote it. Nobody else reads your mailbox now."
                    : "People who can read your mailbox and send mail from it. What they send says who wrote it.")
            }
        }
        .navigationTitle("Delegates")
        .navigationBarTitleDisplayMode(.inline)
    }
}

// MARK: Remote images

/// The senders' domains whose remote images load without asking.
private struct PhoneRemoteImages: View {
    @Environment(MailModel.self) private var model

    var body: some View {
        let domains = model.settings.images.sorted()
        List {
            Section {
                if domains.isEmpty {
                    Text("None yet. Choose “Always for…” above mail from outside to add one.")
                        .foregroundStyle(.secondary)
                }
                ForEach(domains, id: \.self) { domain in
                    Text(verbatim: domain)
                        .swipeActions {
                            Button("Remove", role: .destructive) { model.stopTrusting(domain) }
                        }
                }
            } footer: {
                Text("Loading a remote image tells its sender that you read the mail, so Mail asks first. These are the senders’ domains you chose to load images from always. Swipe to remove one.")
            }
        }
        .navigationTitle("Remote Images")
        .navigationBarTitleDisplayMode(.inline)
    }
}
#endif
