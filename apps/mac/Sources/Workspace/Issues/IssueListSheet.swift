#if os(macOS)
import SwiftUI

/// Making an issue list, or changing one: its name and key, what it is for, and the
/// components and milestones its issues are sorted by (decision 0104).
struct IssueListSheet: View {
    @Environment(IssuesModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    /// The list being changed; nil for a new one.
    let editing: IssueList?
    @State private var written = IssueListWritten()
    @State private var space = ""
    @State private var component = ""
    @State private var milestone = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(editing.map { "Edit \($0.name)" } ?? "New Issue List")
                .font(.system(size: 17, weight: .bold, design: .serif))
            if editing == nil {
                labelled("Space") {
                    Picker("Space", selection: $space) {
                        ForEach(model.navigation.spaces) { space in
                            Text(verbatim: space.name).tag(space.id)
                        }
                    }
                    .labelsHidden()
                    .fixedSize()
                    note("Everyone in the space can see its issues and file them.")
                }
            }
            HStack(alignment: .top, spacing: 12) {
                labelled("Name") {
                    TextField("Name", text: $written.name)
                        .textFieldStyle(.roundedBorder)
                        .accessibilityLabel("Name")
                        .onChange(of: written.name) { written.named() }
                }
                labelled("Key") {
                    TextField("Key", text: Binding(get: { written.key }, set: { typed in
                        written.key = String(typed.uppercased().prefix(10))
                        written.keyTyped = true
                    }))
                    .textFieldStyle(.roundedBorder)
                    .font(.system(size: 13, design: .monospaced))
                    .frame(width: 110)
                    .accessibilityLabel("Key")
                    if written.key.isEmpty || IssueRules.isKey(written.key) {
                        note("Its issues are numbered from it: \(written.key.isEmpty ? "BUG" : written.key)-42")
                    } else {
                        Text("A capital letter, then one to nine capital letters or digits.")
                            .font(.system(size: 11.5))
                            .foregroundStyle(Brand.red)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                .frame(width: 230, alignment: .leading)
            }
            labelled("Description") {
                SettingsEditor(title: "Description", text: $written.description, height: 64)
            }
            HStack(alignment: .top, spacing: 14) {
                labelled("Components") { components }
                labelled("Milestones") { milestones }
            }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button(editing == nil ? "Create" : "Save", action: save)
                    .keyboardShortcut(.defaultAction)
                    .disabled(!written.valid || (editing == nil && space.isEmpty))
            }
        }
        .padding(20)
        .frame(width: 640)
        .foregroundStyle(Brand.text)
        .tint(Brand.tint)
        .onAppear {
            if let editing { written = IssueListWritten(editing) }
            space = model.navigation.spaces.first?.id ?? ""
        }
    }

    private var components: some View {
        VStack(spacing: 0) {
            ForEach(Array(written.components.enumerated()), id: \.offset) { index, name in
                HStack {
                    Text(verbatim: name).font(.system(size: 13))
                    Spacer()
                    Button {
                        written.components.remove(at: index)
                    } label: {
                        Image(systemName: "minus.circle").foregroundStyle(.secondary)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Remove \(name)")
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                Brand.line.frame(height: 1)
            }
            HStack(spacing: 6) {
                Image(systemName: "plus").foregroundStyle(.secondary).accessibilityHidden(true)
                TextField("New Component", text: $component)
                    .textFieldStyle(.plain)
                    .font(.system(size: 13))
                    .accessibilityLabel("New Component")
                    .onSubmit(addComponent)
                Button("Add", action: addComponent)
                    .controlSize(.small)
                    .disabled(component.trimmed.isEmpty || written.components.count >= IssueListWritten.mostComponents)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
        }
        .card()
    }

    private var milestones: some View {
        VStack(spacing: 0) {
            ForEach($written.milestones) { $milestone in
                HStack(spacing: 8) {
                    TextField("Name", text: $milestone.name)
                        .textFieldStyle(.plain)
                        .font(.system(size: 13))
                        .accessibilityLabel("Milestone’s name")
                    IssueDueField(due: $milestone.due)
                    if milestone.id != nil {
                        Toggle("Closed", isOn: $milestone.closed)
                            .toggleStyle(.checkbox)
                            .font(.system(size: 12))
                    } else {
                        // One not yet made can be taken out again; one that is made is closed.
                        Button {
                            written.milestones.removeAll { $0.row == milestone.row }
                        } label: {
                            Image(systemName: "minus.circle").foregroundStyle(.secondary)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Remove \(milestone.name)")
                    }
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 5)
                Brand.line.frame(height: 1)
            }
            HStack(spacing: 6) {
                Image(systemName: "plus").foregroundStyle(.secondary).accessibilityHidden(true)
                TextField("New Milestone", text: $milestone)
                    .textFieldStyle(.plain)
                    .font(.system(size: 13))
                    .accessibilityLabel("New Milestone")
                    .onSubmit(addMilestone)
                Button("Add", action: addMilestone)
                    .controlSize(.small)
                    .disabled(milestone.trimmed.isEmpty)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
        }
        .card()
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

    private func labelled<Content: View>(_ name: LocalizedStringKey, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(name).font(.system(size: 12.5, weight: .semibold))
            content()
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func note(_ text: LocalizedStringKey) -> some View {
        Text(text)
            .font(.system(size: 11.5))
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
    }
}

/// The day a milestone is due, if it has one.
private struct IssueDueField: View {
    @Binding var due: Date?

    var body: some View {
        if let day = due {
            DatePicker("Due", selection: Binding(get: { day }, set: { due = $0 }), displayedComponents: .date)
                .labelsHidden()
                .controlSize(.small)
                .fixedSize()
            Button {
                due = nil
            } label: {
                Image(systemName: "xmark.circle.fill").foregroundStyle(.tertiary)
            }
            .buttonStyle(.plain)
            .help("No Due Date")
            .accessibilityLabel("No Due Date")
        } else {
            Button("Set a Due Date") { due = Calendar.current.date(byAdding: .day, value: 14, to: .now) }
                .buttonStyle(.link)
                .font(.system(size: 12))
        }
    }
}
#endif
