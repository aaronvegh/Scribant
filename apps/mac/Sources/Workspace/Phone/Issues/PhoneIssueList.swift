#if os(iOS)
import SwiftUI

/// The place that is shown: what narrows it, and its issues grouped by status.
struct PhoneIssueList: View {
    @Environment(IssuesModel.self) private var model
    @Environment(\.phoneLayout) private var layout
    @Environment(\.issueWriter) private var writer

    var body: some View {
        let issues = model.shown.issues
        List {
            PhoneIssueNarrowing()
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
                .listRowInsets(EdgeInsets(top: 6, leading: 16, bottom: 2, trailing: 16))
            ForEach(IssueRules.groups(of: issues), id: \.self) { status in
                let rows = model.issues(in: status)
                Section {
                    ForEach(rows) { issue in
                        PhoneIssueItem(issue: issue, selected: model.selection == issue.id)
                    }
                } header: {
                    IssueGroupHeading(status: status, count: rows.count, size: .issues(15))
                        .foregroundStyle(Brand.text)
                        .textCase(nil)
                        .padding(.top, 6)
                }
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(Brand.paper)
        .overlay { if issues.isEmpty { PhoneIssuesEmpty() } }
        .navigationTitle(title)
        .toolbarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .principal) {
                VStack(spacing: 0) {
                    Text(verbatim: title).font(.heading(18)).lineLimit(1)
                    if let list = model.list {
                        Text(verbatim: "\(list.name) · \(String(localized: "\(issues.count) issues"))")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }
                .accessibilityElement(children: .combine)
                .accessibilityAddTraits(.isHeader)
            }
            ToolbarItemGroup(placement: .topBarTrailing) {
                // The board needs the room the columns have.
                if layout == .columns {
                    PhoneIssueLayout()
                }
                Button("New Issue", systemImage: "square.and.pencil") { writer.new() }
            }
        }
    }

    private var title: String {
        guard let list = model.list else { return String(localized: "Issues") }
        return IssueWords.title(of: model.place, in: list)
    }
}

/// List or Board, on the iPad, as the Mac's toolbar.
struct PhoneIssueLayout: View {
    @Environment(IssuesModel.self) private var model

    var body: some View {
        @Bindable var model = model
        Picker("Show as", selection: $model.layout) {
            Label("List", systemImage: "list.bullet").accessibilityLabel("List").tag(IssuesModel.Layout.list)
            Label("Board", systemImage: "rectangle.split.3x1").accessibilityLabel("Board").tag(IssuesModel.Layout.board)
        }
        .pickerStyle(.segmented)
        .fixedSize()
    }
}

/// What the place shows when it has nothing.
struct PhoneIssuesEmpty: View {
    @Environment(IssuesModel.self) private var model

    var body: some View {
        if !model.shownLoaded {
            ProgressView()
        } else if model.narrowing != IssueNarrowing() {
            ContentUnavailableView("No Issues Match", systemImage: "line.3.horizontal.decrease.circle")
        } else {
            switch model.place {
            case .view(.triage): ContentUnavailableView("Nothing Needs Triage", systemImage: "flag")
            case .view(.mine): ContentUnavailableView("Nothing Is Assigned to You", systemImage: "person.crop.circle.badge.checkmark")
            default: ContentUnavailableView("No Issues Here", systemImage: "ladybug")
            }
        }
    }
}

/// What narrows the place, as the Mac's: a milestone's progress, then a menu for each field.
struct PhoneIssueNarrowing: View {
    @Environment(IssuesModel.self) private var model

    var body: some View {
        @Bindable var model = model
        VStack(alignment: .leading, spacing: 10) {
            if let milestone = model.milestone {
                HStack(spacing: 10) {
                    Text(verbatim: IssueWords.due(milestone))
                        .font(.system(size: 15, weight: .medium))
                    ProgressView(value: Double(milestone.done), total: Double(max(milestone.done + milestone.open, 1)))
                        .tint(Brand.green)
                        .accessibilityLabel("Done")
                    Text("\(milestone.done) of \(milestone.done + milestone.open) done")
                        .font(.system(size: 15))
                        .foregroundStyle(.secondary)
                }
            }
            ScrollView(.horizontal) {
                HStack(spacing: 8) {
                    chip("Severity", $model.narrowing.severity, IssueSummary.severities.map { ($0, IssueWords.severity($0)) } + [(IssueNarrowing.none, IssueWords.severity(nil))])
                    if let list = model.list, !list.components.isEmpty, !model.place.isComponent {
                        chip("Component", $model.narrowing.component, list.components.map { ($0, $0) })
                    }
                    if let list = model.list, !list.milestones.isEmpty, !model.place.isMilestone {
                        chip("Milestone", $model.narrowing.milestone, list.milestones.map { ($0.id, $0.name) } + [(IssueNarrowing.none, String(localized: "None"))])
                    }
                }
            }
            .scrollIndicators(.never)
        }
    }

    /// A menu that narrows by one field: any, or one of its values.
    private func chip(_ name: LocalizedStringKey, _ chosen: Binding<String?>, _ choices: [(value: String, title: String)]) -> some View {
        let picked = choices.first { $0.value == chosen.wrappedValue }?.title
        return Menu {
            Picker(selection: chosen) {
                Text("Any").tag(nil as String?)
                ForEach(choices, id: \.value) { choice in
                    Text(verbatim: choice.title).tag(choice.value as String?)
                }
            } label: {
                Text(name)
            }
            .pickerStyle(.inline)
        } label: {
            HStack(spacing: 4) {
                if let picked {
                    Text("\(Text(name)): \(picked)")
                } else {
                    Text(name)
                }
                Image(systemName: "chevron.down")
                    .font(.system(size: 11, weight: .semibold))
                    .accessibilityHidden(true)
            }
            .font(.system(size: 15, weight: .medium))
            .foregroundStyle(picked == nil ? Brand.text : Brand.tint)
            .padding(.horizontal, 12)
            .padding(.vertical, 7)
            .background(picked == nil ? Brand.paperShade : Brand.tint.opacity(0.12), in: Capsule())
            .overlay(Capsule().strokeBorder(Brand.line))
        }
        .accessibilityLabel(picked.map { Text("\(Text(name)): \($0)") } ?? Text("\(Text(name)): any"))
    }
}

/// An issue in the list, with its swipes and its menu.
private struct PhoneIssueItem: View {
    @Environment(IssuesModel.self) private var model
    let issue: IssueSummary
    let selected: Bool

    var body: some View {
        PhoneIssueRow(issue: issue)
            .contentShape(Rectangle())
            .onTapGesture { model.selection = issue.id }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(IssueWords.spoken(issue, names: model.names))
            .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
            .accessibilityAction { model.selection = issue.id }
            .swipeActions(edge: .leading) {
                if model.canTake(issue) {
                    Button("Assign to Me", systemImage: "person.crop.circle.badge.checkmark") { model.assignToMe(issue) }
                        .tint(Brand.plum)
                }
            }
            .swipeActions(edge: .trailing) {
                if model.canMarkFixed(issue) {
                    Button("Mark Fixed", systemImage: "checkmark.circle") { model.setStatus("fixed", of: issue) }
                        .tint(Brand.green)
                } else if issue.done {
                    Button("Reopen", systemImage: "arrow.uturn.backward.circle") { model.setStatus("open", of: issue) }
                        .tint(Brand.plum)
                }
            }
            .contextMenu { PhoneIssueActions(issue: issue) } preview: {
                PhoneIssueRow(issue: issue)
                    .padding(16)
                    .frame(width: 360)
                    .background(Brand.paper)
                    .environment(model)
            }
            .listRowBackground(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .fill(Brand.tint.opacity(selected ? 0.13 : 0))
                    .padding(.horizontal, 8)
            )
            .listRowSeparatorTint(Brand.line)
            .listRowInsets(EdgeInsets(top: 10, leading: 16, bottom: 10, trailing: 16))
    }
}

/// An issue's key, component and age, its title, and its marks.
private struct PhoneIssueRow: View {
    @Environment(IssuesModel.self) private var model
    let issue: IssueSummary

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(verbatim: issue.key)
                    .font(.system(size: 14, weight: .medium, design: .monospaced))
                    .foregroundStyle(.secondary)
                if let component = issue.component {
                    Text(verbatim: component)
                        .font(.system(size: 14))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                Spacer(minLength: 6)
                Text(verbatim: MailWords.short(issue.modifiedAt))
                    .font(.system(size: 14))
                    .foregroundStyle(.secondary)
            }
            HStack(alignment: .top, spacing: 10) {
                Text(verbatim: issue.title)
                    .font(.system(size: 17))
                    .lineLimit(2)
                    .fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 6)
                IssueAssignee(person: issue.assignee, size: 26)
            }
            PhoneIssueMarks(issue: issue)
        }
        .foregroundStyle(Brand.text)
        .opacity(issue.pending ? 0.6 : 1)
    }
}

/// What a row and a card say of an issue under its title: its severity, whether it was filed,
/// and its comments.
private struct PhoneIssueMarks: View {
    let issue: IssueSummary

    var body: some View {
        if issue.severity != nil || issue.refused != nil || issue.comments > 0 {
            HStack(spacing: 8) {
                if let severity = issue.severity {
                    Pill(text: IssueWords.severity(severity), tone: IssueTones.severity(severity))
                }
                if issue.refused != nil {
                    Label("Not filed", systemImage: "exclamationmark.triangle.fill")
                        .font(.system(size: 14))
                        .foregroundStyle(Brand.red)
                }
                if issue.comments > 0 {
                    Label("\(issue.comments)", systemImage: "bubble.left")
                        .font(.system(size: 14))
                        .foregroundStyle(.secondary)
                }
            }
        }
    }
}

/// An issue's actions, in the list's and the board's menu: changed without opening it, once
/// the core says the user may.
struct PhoneIssueActions: View {
    @Environment(IssuesModel.self) private var model
    @Environment(\.issueWriter) private var writer
    @Environment(\.discussIssue) private var discuss
    let issue: IssueSummary

    var body: some View {
        if model.canMarkFixed(issue) {
            Button("Mark Fixed", systemImage: "checkmark.circle") { model.setStatus("fixed", of: issue) }
        } else if issue.done {
            Button("Reopen", systemImage: "arrow.uturn.backward.circle") { model.setStatus("open", of: issue) }
        }
        if model.canTake(issue) {
            Button("Assign to Me", systemImage: "person.crop.circle.badge.checkmark") { model.assignToMe(issue) }
        }
        Menu("Status", systemImage: "circle.dashed") {
            Picker("Status", selection: Binding(get: { issue.status }, set: { model.setStatus($0, of: issue) })) {
                ForEach(IssueSummary.statuses, id: \.self) { Text(verbatim: IssueWords.status($0)).tag($0) }
            }
        }
        Menu("Severity", systemImage: "exclamationmark.triangle") {
            Picker("Severity", selection: Binding(get: { issue.severity }, set: { model.setSeverity($0, of: issue) })) {
                Text(verbatim: IssueWords.severity(nil)).tag(nil as String?)
                ForEach(IssueSummary.severities, id: \.self) { Text(verbatim: IssueWords.severity($0)).tag($0 as String?) }
            }
        }
        Divider()
        let discussion = IssueRules.discussion(of: issue, in: model.list, people: model.names.people, me: model.account?.user ?? "")
        if !discussion.people.isEmpty {
            Button("Discuss in Chat", systemImage: "bubble.left.and.bubble.right") { discuss(discussion) }
        }
        Button("Edit Issue…", systemImage: "pencil") { writer.edit(issue) }
        Button("Copy Link", systemImage: "link") { Clipboard.copy(ChatRules.link(to: issue.id)) }
    }
}

// MARK: - The board

/// The board, on the iPad: a column for each status, as the Mac's. A card is dragged to
/// another column to change its status, and opens in the inspector beside the board.
struct PhoneIssueBoard: View {
    @Environment(IssuesModel.self) private var model
    @Environment(\.issueWriter) private var writer

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                // The bar is the inspector's while an issue is open, so the place heads the board.
                Text(verbatim: title)
                    .font(.heading(28))
                    .foregroundStyle(Brand.text)
                    .accessibilityAddTraits(.isHeader)
                PhoneIssueNarrowing()
                HStack(alignment: .top, spacing: 12) {
                    ForEach(IssueRules.columns(of: model.shown.issues), id: \.self) { status in
                        PhoneIssueColumn(status: status)
                    }
                }
            }
            .padding(16)
        }
        .background(Brand.paper)
        .overlay { if model.shown.issues.isEmpty { PhoneIssuesEmpty() } }
        .navigationTitle(title)
        .toolbarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .principal) { Color.clear.frame(width: 1, height: 1) }
            ToolbarItemGroup(placement: .topBarTrailing) {
                PhoneIssueLayout()
                Button("New Issue", systemImage: "square.and.pencil") { writer.new() }
            }
        }
        .accessibilityLabel("Board")
    }

    private var title: String {
        guard let list = model.list else { return String(localized: "Issues") }
        return IssueWords.title(of: model.place, in: list)
    }
}

/// A status's column on the board, over the issues that have it. A card dropped on it takes
/// the status, if the user may change the issue.
private struct PhoneIssueColumn: View {
    @Environment(IssuesModel.self) private var model
    let status: String
    @State private var targeted = false

    var body: some View {
        let cards = model.issues(in: status)
        VStack(alignment: .leading, spacing: 10) {
            IssueGroupHeading(status: status, count: cards.count, size: .issues(14))
                .foregroundStyle(Brand.text)
                .padding(.horizontal, 4)
            if cards.isEmpty, !model.shown.issues.isEmpty {
                Text("Nothing here.")
                    .font(.system(size: 15))
                    .foregroundStyle(.tertiary)
                    .padding(.horizontal, 4)
            }
            ForEach(cards) { issue in
                PhoneIssueCard(issue: issue, selected: model.selection == issue.id)
            }
        }
        .padding(4)
        .frame(maxWidth: .infinity, minHeight: 200, alignment: .topLeading)
        .background {
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(Brand.tint.opacity(targeted ? 0.08 : 0))
                .strokeBorder(Brand.tint, lineWidth: targeted ? 2 : 0)
        }
        .padding(-4)
        .contentShape(Rectangle())
        .dropDestination(for: IssueDrag.self) { drags, _ in
            targeted = false
            model.move(drags, to: status)
            return true
        } isTargeted: { over in
            targeted = over
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(verbatim: IssueWords.status(status)))
    }
}

/// An issue on the board: tapped to open it, dragged to another column to change its status.
private struct PhoneIssueCard: View {
    @Environment(IssuesModel.self) private var model
    let issue: IssueSummary
    let selected: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(verbatim: issue.key)
                .font(.system(size: 13, weight: .medium, design: .monospaced))
                .foregroundStyle(.secondary)
            Text(verbatim: issue.title)
                .font(.system(size: 16, weight: .medium))
                .multilineTextAlignment(.leading)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 6) {
                PhoneIssueMarks(issue: issue)
                Spacer(minLength: 0)
                IssueAssignee(person: issue.assignee, size: 24)
            }
        }
        .foregroundStyle(Brand.text)
        .opacity(issue.pending ? 0.6 : 1)
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(selected ? AnyShapeStyle(Brand.tint.opacity(0.12)) : AnyShapeStyle(Brand.paperShade), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(selected ? Brand.tint.opacity(0.5) : Brand.line))
        .contentShape(.interaction, RoundedRectangle(cornerRadius: 12, style: .continuous))
        .contentShape(.contextMenuPreview, RoundedRectangle(cornerRadius: 12, style: .continuous))
        .onTapGesture { model.selection = issue.id }
        .draggable(IssueDrag(issue: issue.id, status: issue.status))
        .contextMenu { PhoneIssueActions(issue: issue) }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(IssueWords.spoken(issue, names: model.names))
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { model.selection = issue.id }
    }
}
#endif
