#if os(iOS)
import SwiftUI

/// Naming something: a new folder, an item under another name, or a document's version.
struct PhoneDocsName: View {
    @Environment(\.dismiss) private var dismiss
    let title: LocalizedStringKey
    let label: LocalizedStringKey
    let confirm: LocalizedStringKey
    @State var name: String
    /// Whether no name at all is an answer, as it is for a version, whose name can be taken away.
    let allowsEmpty: Bool
    let done: (String) -> Void
    @FocusState private var focused: Bool

    init(title: LocalizedStringKey, label: LocalizedStringKey, confirm: LocalizedStringKey, name: String, allowsEmpty: Bool = false, done: @escaping (String) -> Void) {
        self.title = title
        self.label = label
        self.confirm = confirm
        _name = State(initialValue: name)
        self.allowsEmpty = allowsEmpty
        self.done = done
    }

    var body: some View {
        NavigationStack {
            Form {
                TextField(label, text: $name)
                    .focused($focused)
                    .submitLabel(.done)
                    .onSubmit(save)
                    .accessibilityLabel(label)
            }
            .scrollContentBackground(.hidden)
            .background(Brand.paper)
            .navigationTitle(title)
            .toolbarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel", systemImage: "xmark", role: .cancel) { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(confirm, action: save)
                        .disabled(name.trimmed.isEmpty && !allowsEmpty)
                }
            }
        }
        .tint(Brand.tint)
        .presentationDetents([.height(220), .medium])
        .onAppear { focused = true }
    }

    private func save() {
        guard !name.trimmed.isEmpty || allowsEmpty else { return }
        done(name)
        dismiss()
    }
}

/// Moving an item: the folder it goes into, chosen from the user's own files and the spaces.
struct PhoneDocsMove: View {
    @Environment(DocsModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let item: DocsItem
    @State private var chosen: String?

    var body: some View {
        NavigationStack {
            List(DocsRules.destinations(in: model.roots, moving: item.id)) { destination in
                let here = destination.id == item.parent
                Button {
                    chosen = destination.id
                } label: {
                    HStack(spacing: 10) {
                        Image(systemName: symbol(of: destination.kind))
                            .foregroundStyle(destination.kind == "folder" ? Brand.gold : Brand.tint)
                            .frame(width: 24)
                            .accessibilityHidden(true)
                        Text(verbatim: destination.name).lineLimit(1)
                        Spacer(minLength: 4)
                        if here {
                            Text("It is here").font(.system(size: 14)).foregroundStyle(.secondary)
                        } else if chosen == destination.id {
                            Image(systemName: "checkmark").foregroundStyle(Brand.tint).accessibilityHidden(true)
                        }
                    }
                    .padding(.leading, CGFloat(destination.depth) * 20)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .foregroundStyle(Brand.text)
                .disabled(here)
                .opacity(here ? 0.55 : 1)
                .accessibilityAddTraits(chosen == destination.id ? .isSelected : [])
                .listRowBackground(Brand.tint.opacity(chosen == destination.id ? 0.13 : 0))
            }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
            .background(Brand.paper)
            .navigationTitle("Move “\(item.name)”")
            .toolbarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel", systemImage: "xmark", role: .cancel) { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Move") {
                        if let chosen { model.move(item, to: chosen) }
                        dismiss()
                    }
                    .disabled(chosen == nil)
                }
            }
        }
        .tint(Brand.tint)
        .presentationDetents([.medium, .large])
    }

    private func symbol(of kind: String) -> String {
        switch kind {
        case "space": "square.stack.3d.up"
        case "myFiles": "internaldrive"
        default: "folder.fill"
        }
    }
}

/// Sharing an item: who to add and as what, and who has access now, with where each one's
/// access comes from (spec 4.10).
struct PhoneDocsShare: View {
    @Environment(DocsModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let item: DocsItem
    @State private var typed = ""
    @State private var role = DocsRole.editor
    @FocusState private var typing: Bool

    private var entries: [DocsRules.AccessEntry] {
        DocsRules.access(model.sharing ?? [], on: item.id, groups: model.names.groups)
    }

    private var candidates: [DocsRules.Candidate] {
        DocsRules.candidates(
            people: Array(model.names.people.values),
            groups: Array(model.names.groups.values),
            taken: Set(entries.filter(\.direct).map(\.grant.principal))
        )
    }

    var body: some View {
        let canShare = model.sharingVerbs.contains("share")
        NavigationStack {
            Form {
                if canShare {
                    Section {
                        HStack(spacing: 8) {
                            TextField("Add a person or a group", text: $typed)
                                .focused($typing)
                                .textInputAutocapitalization(.words)
                                .autocorrectionDisabled()
                                .submitLabel(.done)
                                .onSubmit(add)
                            Picker("Role", selection: $role) {
                                ForEach(DocsRole.allCases) { Text(verbatim: DocsWords.role($0.rawValue)).tag($0) }
                            }
                            .labelsHidden()
                            .fixedSize()
                        }
                        ForEach(DocsRules.suggestions(for: typed, among: candidates)) { candidate in
                            Button {
                                typed = candidate.completion
                                add()
                            } label: {
                                Label(candidate.name, systemImage: candidate.group ? "person.2" : "person")
                                    .foregroundStyle(Brand.text)
                            }
                            .accessibilityHint("Shares it as \(DocsWords.role(role.rawValue))")
                        }
                    } footer: {
                        Text("Viewers can read it. Commenters can comment and suggest changes. Editors can change it, and managers can share it too.")
                    }
                }
                Section("Who has access") {
                    if model.sharing == nil {
                        ProgressView().frame(maxWidth: .infinity)
                    } else if entries.isEmpty {
                        Text("Nobody else.").foregroundStyle(.secondary)
                    }
                    ForEach(entries) { entry in
                        row(entry, canShare: canShare)
                    }
                }
                // Only a folder has the choice, and it takes managing it (spec 4.10).
                if item.isFolder, model.sharingVerbs.contains("manage"), let inherits = model.sharingInherits {
                    Section {
                        Toggle("Everyone with access to what it is in can reach it", isOn: Binding(get: { inherits }, set: { model.setInherits(item, $0) }))
                    } footer: {
                        Text(inherits ? "Turn this off to keep the folder to the people named here." : "Only the people named here can reach this folder and what it holds.")
                    }
                }
                Section {
                    Button("Copy Link", systemImage: "link") { model.copyLink(to: item) }
                }
            }
            .scrollContentBackground(.hidden)
            .background(Brand.paper)
            .navigationTitle("Share")
            .toolbarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .principal) {
                    VStack(spacing: 0) {
                        Text("Share").font(.heading(18))
                        Text(verbatim: item.name).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                    .accessibilityElement(children: .combine)
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done", systemImage: "checkmark") { dismiss() }
                }
            }
        }
        .tint(Brand.tint)
        .presentationDetents([.medium, .large])
        .onAppear { model.readAccess(of: item) }
        .onDisappear { model.closeSharing() }
    }

    private func add() {
        guard let found = DocsRules.chosen(typed, among: candidates) else { return }
        model.share(item, with: found.id, as: role)
        typed = ""
    }

    private func row(_ entry: DocsRules.AccessEntry, canShare: Bool) -> some View {
        HStack(spacing: 8) {
            PhoneDocsAccessLine(entry: entry, object: item.id, inSheet: true)
            // A role given on the item itself can be changed and taken back; one that comes from
            // above is changed where it was given.
            if entry.direct, canShare, let role = DocsRole(rawValue: entry.role) {
                let name = model.names.name(of: entry.grant.principal)
                Menu {
                    Picker("Role", selection: Binding(get: { role }, set: { model.change(DocsGrant(grant: entry.grant), on: item, to: $0) })) {
                        ForEach(DocsRole.allCases) { Text(verbatim: DocsWords.role($0.rawValue)).tag($0) }
                    }
                    Divider()
                    Button("Remove Access", systemImage: "person.crop.circle.badge.minus", role: .destructive) {
                        model.unshare(item, DocsGrant(grant: entry.grant))
                    }
                } label: {
                    HStack(spacing: 3) {
                        Text(verbatim: DocsWords.role(role.rawValue))
                        Image(systemName: "chevron.up.chevron.down").font(.system(size: 11, weight: .semibold))
                    }
                }
                .accessibilityLabel("\(name)’s role, \(DocsWords.role(role.rawValue))")
            } else if entry.direct {
                Text(verbatim: DocsWords.role(entry.role)).font(.system(size: 15)).foregroundStyle(.secondary)
            }
        }
    }
}

/// A new document from a template: the space's own, then the starters every org has.
struct PhoneDocsTemplates: View {
    @Environment(DocsModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let openDocument: (String) -> Void
    @State private var templates: [DocsTemplate]?
    @State private var making = false

    var body: some View {
        NavigationStack {
            Group {
                if let templates {
                    List(templates) { template in
                        Button {
                            create(template)
                        } label: {
                            HStack(spacing: 12) {
                                Image(systemName: template.starter == nil ? "doc.text.fill" : "doc.badge.plus")
                                    .font(.system(size: 18))
                                    .foregroundStyle(Color(hex: 0x5B4A8A))
                                    .frame(width: 28)
                                    .accessibilityHidden(true)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(verbatim: template.starter.map(DocsWords.starter) ?? template.title)
                                        .font(.system(size: 17, weight: .medium))
                                        .lineLimit(1)
                                    Text(template.starter == nil ? "From this space’s Templates" : "Comes with every workspace")
                                        .font(.system(size: 14))
                                        .foregroundStyle(.secondary)
                                }
                                Spacer(minLength: 4)
                            }
                            .foregroundStyle(Brand.text)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .disabled(making)
                        .listRowBackground(Color.clear)
                    }
                    .listStyle(.plain)
                } else {
                    ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
            .scrollContentBackground(.hidden)
            .background(Brand.paper)
            .navigationTitle("New from Template")
            .toolbarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel", systemImage: "xmark", role: .cancel) { dismiss() }
                }
            }
        }
        .tint(Brand.tint)
        .presentationDetents([.medium, .large])
        .task { templates = await model.templates() }
    }

    private func create(_ template: DocsTemplate) {
        making = true
        Task {
            let document = await model.newDocument(from: template)
            dismiss()
            if let document { openDocument(document) }
        }
    }
}
#endif
