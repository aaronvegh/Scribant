#if os(macOS)
import SwiftUI

/// Naming something: a new folder, or an item under another name.
struct DocsNameSheet: View {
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
        VStack(alignment: .leading, spacing: 14) {
            Text(title).font(.system(size: 17, weight: .bold, design: .serif))
            TextField(label, text: $name)
                .textFieldStyle(.roundedBorder)
                .accessibilityLabel(label)
                .focused($focused)
                .onSubmit(save)
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button(confirm, action: save)
                    .keyboardShortcut(.defaultAction)
                    .disabled(name.trimmed.isEmpty && !allowsEmpty)
            }
        }
        .padding(20)
        .frame(width: 380)
        .foregroundStyle(Brand.text)
        .tint(Brand.tint)
        .onAppear { focused = true }
    }

    private func save() {
        guard !name.trimmed.isEmpty || allowsEmpty else { return }
        done(name)
        dismiss()
    }
}

/// Moving an item: the folder it goes into, chosen from the user's own files and the spaces.
struct DocsMoveSheet: View {
    @Environment(DocsModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let item: DocsItem
    @State private var chosen: String?

    private var destinations: [DocsRules.Destination] {
        DocsRules.destinations(in: model.roots, moving: item.id)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Move “\(item.name)”").font(.system(size: 17, weight: .bold, design: .serif)).lineLimit(2)
            ScrollView {
                LazyVStack(spacing: 1) {
                    ForEach(destinations) { destination in
                        let here = destination.id == item.parent
                        Button {
                            chosen = destination.id
                        } label: {
                            HStack(spacing: 8) {
                                Image(systemName: symbol(of: destination.kind))
                                    .foregroundStyle(destination.kind == "folder" ? Brand.gold : Brand.tint)
                                    .frame(width: 18)
                                    .accessibilityHidden(true)
                                Text(verbatim: destination.name).font(.system(size: 13)).lineLimit(1)
                                Spacer(minLength: 4)
                                if here { Text("It is here").font(.system(size: 11.5)).foregroundStyle(.secondary) }
                            }
                            .padding(.leading, CGFloat(destination.depth) * 16 + 8)
                            .padding(.trailing, 8)
                            .padding(.vertical, 5)
                            .rowHighlight(selected: chosen == destination.id, hovered: false)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .disabled(here)
                        .opacity(here ? 0.55 : 1)
                        .accessibilityAddTraits(chosen == destination.id ? .isSelected : [])
                    }
                }
                .padding(6)
            }
            .frame(height: 280)
            .card()
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Move") {
                    if let chosen { model.move(item, to: chosen) }
                    dismiss()
                }
                .keyboardShortcut(.defaultAction)
                .disabled(chosen == nil)
            }
        }
        .padding(20)
        .frame(width: 440)
        .foregroundStyle(Brand.text)
        .tint(Brand.tint)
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
struct DocsShareSheet: View {
    @Environment(DocsModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let item: DocsItem
    @State private var typed = ""
    @State private var role = DocsRole.editor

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
        VStack(alignment: .leading, spacing: 14) {
            Text("Share “\(item.name)”")
                .font(.system(size: 17, weight: .bold, design: .serif))
                .lineLimit(2)
            if canShare { adding }
            Text("Who has access")
                .textCase(.uppercase)
                .font(.system(size: 11, weight: .semibold))
                .tracking(0.7)
                .foregroundStyle(.secondary)
                .accessibilityAddTraits(.isHeader)
            if model.sharing == nil {
                ProgressView().controlSize(.small).frame(maxWidth: .infinity)
            } else if entries.isEmpty {
                Text("Nobody else.").font(.system(size: 12.5)).foregroundStyle(.secondary)
            } else {
                ScrollView {
                    VStack(spacing: 0) {
                        ForEach(Array(entries.enumerated()), id: \.element.id) { index, entry in
                            if index > 0 { Brand.line.frame(height: 1) }
                            row(entry, canShare: canShare)
                        }
                    }
                    .card()
                }
                .frame(maxHeight: 260)
                .fixedSize(horizontal: false, vertical: true)
            }
            // Only a folder has the choice, and it takes managing it (spec 4.10).
            if item.isFolder, model.sharingVerbs.contains("manage"), let inherits = model.sharingInherits {
                VStack(alignment: .leading, spacing: 3) {
                    Toggle("Everyone with access to what it is in can reach it", isOn: Binding(get: { inherits }, set: { model.setInherits(item, $0) }))
                        .font(.system(size: 12.5))
                    Text(inherits ? "Turn this off to keep the folder to the people named here." : "Only the people named here can reach this folder and what it holds.")
                        .font(.system(size: 11.5))
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            HStack {
                Button("Copy Link") { model.copyLink(to: item) }
                Spacer()
                Button("Done") { dismiss() }
                    .buttonStyle(.borderedProminent)
                    .tint(Brand.plum)
                    .keyboardShortcut(.cancelAction)
            }
        }
        .padding(20)
        .frame(width: 500)
        .foregroundStyle(Brand.text)
        .tint(Brand.tint)
        .onAppear { model.readAccess(of: item) }
        .onDisappear { model.closeSharing() }
    }

    private var adding: some View {
        let found = DocsRules.chosen(typed, among: candidates)
        return HStack(spacing: 8) {
            TextField("Add a person or a group", text: $typed)
                .textFieldStyle(.roundedBorder)
                .accessibilityLabel("Add a person or a group")
                .textInputSuggestions {
                    ForEach(DocsRules.suggestions(for: typed, among: candidates)) { candidate in
                        Label(candidate.name, systemImage: candidate.group ? "person.2" : "person")
                            .textInputCompletion(candidate.completion)
                    }
                }
                .onSubmit(add)
            Picker("Role", selection: $role) {
                ForEach(DocsRole.allCases) { Text(verbatim: DocsWords.role($0.rawValue)).tag($0) }
            }
            .labelsHidden()
            .fixedSize()
            .accessibilityLabel("Role")
            Button("Add", action: add)
                .disabled(found == nil)
        }
    }

    private func add() {
        guard let found = DocsRules.chosen(typed, among: candidates) else { return }
        model.share(item, with: found.id, as: role)
        typed = ""
    }

    private func row(_ entry: DocsRules.AccessEntry, canShare: Bool) -> some View {
        HStack(spacing: 9) {
            DocsAccessLine(entry: entry, object: item.id, size: 24)
            Spacer(minLength: 4)
            // A role given on the item itself can be changed and taken back; one that comes
            // from above is changed where it was given.
            if entry.direct, canShare, let role = DocsRole(rawValue: entry.role) {
                let name = model.names.name(of: entry.grant.principal)
                Picker("Role", selection: Binding(get: { role }, set: { model.change(DocsGrant(grant: entry.grant), on: item, to: $0) })) {
                    ForEach(DocsRole.allCases) { Text(verbatim: DocsWords.role($0.rawValue)).tag($0) }
                }
                .labelsHidden()
                .controlSize(.small)
                .fixedSize()
                .accessibilityLabel("\(name)’s role")
                Button {
                    model.unshare(item, DocsGrant(grant: entry.grant))
                } label: {
                    Image(systemName: "xmark.circle.fill").foregroundStyle(.tertiary)
                }
                .buttonStyle(.plain)
                .help("Stop sharing with \(name)")
                .accessibilityLabel("Stop sharing with \(name)")
            } else if entry.direct {
                Text(verbatim: DocsWords.role(entry.role)).font(.system(size: 12)).foregroundStyle(.secondary)
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
    }
}

/// A new document from a template: the space's own, then the starters every org has.
struct DocsTemplateSheet: View {
    @Environment(DocsModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let openDocument: (String) -> Void
    @State private var templates: [DocsTemplate]?
    @State private var chosen: String?
    @State private var making = false

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("New from Template").font(.system(size: 17, weight: .bold, design: .serif))
            if let templates {
                ScrollView {
                    LazyVStack(spacing: 1) {
                        ForEach(templates) { template in
                            Button {
                                chosen = template.id
                            } label: {
                                HStack(spacing: 9) {
                                    Image(systemName: template.starter == nil ? "doc.text.fill" : "doc.badge.plus")
                                        .foregroundStyle(Color(hex: 0x5B4A8A))
                                        .frame(width: 20)
                                        .accessibilityHidden(true)
                                    VStack(alignment: .leading, spacing: 1) {
                                        Text(verbatim: template.starter.map(DocsWords.starter) ?? template.title)
                                            .font(.system(size: 13, weight: .medium))
                                            .lineLimit(1)
                                        Text(template.starter == nil ? "From this space’s Templates" : "Comes with every workspace")
                                            .font(.system(size: 11.5))
                                            .foregroundStyle(.secondary)
                                    }
                                    Spacer(minLength: 4)
                                }
                                .padding(.horizontal, 8)
                                .padding(.vertical, 6)
                                .rowHighlight(selected: chosen == template.id, hovered: false)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityAddTraits(chosen == template.id ? .isSelected : [])
                        }
                    }
                    .padding(6)
                }
                .frame(height: 240)
                .card()
            } else {
                ProgressView().frame(maxWidth: .infinity, minHeight: 240)
            }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Create", action: create)
                    .keyboardShortcut(.defaultAction)
                    .disabled(chosen == nil || making)
            }
        }
        .padding(20)
        .frame(width: 440)
        .foregroundStyle(Brand.text)
        .tint(Brand.tint)
        .task {
            let found = await model.templates()
            templates = found
            chosen = found.first?.id
        }
    }

    private func create() {
        guard let template = templates?.first(where: { $0.id == chosen }) else { return }
        making = true
        Task {
            if let document = await model.newDocument(from: template) { openDocument(document) }
            dismiss()
        }
    }
}
#endif
