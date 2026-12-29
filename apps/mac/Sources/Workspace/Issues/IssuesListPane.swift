import SwiftUI
import UniformTypeIdentifiers

#if os(macOS)
/// The place that is shown: what narrows it, and its issues as a list grouped by status or
/// as a board with a column for each.
struct IssuesListPane: View {
    @Environment(IssuesModel.self) private var model
    @FocusState private var focused: Bool

    var body: some View {
        VStack(spacing: 0) {
            narrowing
            ZStack {
                if model.layout == .board {
                    board
                } else {
                    list
                }
                if model.shown.issues.isEmpty { empty }
            }
        }
    }

    // MARK: What narrows it

    private var narrowing: some View {
        @Bindable var model = model
        return VStack(alignment: .leading, spacing: 8) {
            if let milestone = model.milestone {
                HStack(spacing: 10) {
                    Text(verbatim: IssueWords.due(milestone))
                        .font(.system(size: 12.5, weight: .medium))
                    ProgressView(value: Double(milestone.done), total: Double(max(milestone.done + milestone.open, 1)))
                        .frame(maxWidth: 220)
                        .accessibilityLabel("Done")
                    Text("\(milestone.done) of \(milestone.done + milestone.open) done")
                        .font(.system(size: 12.5))
                        .foregroundStyle(.secondary)
                    Spacer(minLength: 0)
                }
            }
            HStack(spacing: 8) {
                chip("Severity", $model.narrowing.severity, IssueSummary.severities.map { ($0, IssueWords.severity($0)) } + [(IssueNarrowing.none, IssueWords.severity(nil))])
                if let list = model.list, !list.components.isEmpty, !model.place.isComponent {
                    chip("Component", $model.narrowing.component, list.components.map { ($0, $0) })
                }
                if let list = model.list, !list.milestones.isEmpty, !model.place.isMilestone {
                    chip("Milestone", $model.narrowing.milestone, list.milestones.map { ($0.id, $0.name) } + [(IssueNarrowing.none, String(localized: "None"))])
                }
                Spacer(minLength: 0)
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
        .background(Brand.paperShade)
        .overlay(alignment: .bottom) { Brand.line.frame(height: 1) }
    }

    /// A menu that narrows by one field: any, or one of its values.
    private func chip(_ name: LocalizedStringKey, _ chosen: Binding<String?>, _ choices: [(value: String, title: String)]) -> some View {
        Picker(name, selection: chosen) {
            Text("\(Text(name)): any").tag(nil as String?)
            ForEach(choices, id: \.value) { choice in
                Text("\(Text(name)): \(choice.title)").tag(choice.value as String?)
            }
        }
        .labelsHidden()
        .controlSize(.small)
        .fixedSize()
    }

    // MARK: As a list

    private var list: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 2) {
                    ForEach(IssueRules.groups(of: model.shown.issues), id: \.self) { status in
                        let rows = model.issues(in: status)
                        IssueGroupHeading(status: status, count: rows.count, size: 15)
                            .padding(.horizontal, 10)
                            .padding(.top, 14)
                            .padding(.bottom, 4)
                        ForEach(rows) { issue in
                            IssueRow(issue: issue, selected: model.selection == issue.id)
                                .onTapGesture {
                                    focused = true
                                    model.selection = issue.id
                                }
                                .accessibilityAction {
                                    focused = true
                                    model.selection = issue.id
                                }
                                .id(issue.id)
                        }
                    }
                }
                .foregroundStyle(Brand.text)
                .padding(.horizontal, 12)
                .padding(.bottom, 16)
            }
            .onChange(of: model.selection) { _, id in
                if let id { proxy.scrollTo(id) }
            }
        }
        .focusable(interactions: .edit)
        .focused($focused)
        .focusEffectDisabled()
        .onKeyPress(keys: [.upArrow, .downArrow]) { press in
            model.move(by: press.key == .downArrow ? 1 : -1)
            return .handled
        }
        .accessibilityLabel("Issues")
    }

    // MARK: As a board

    private var board: some View {
        GeometryReader { window in
            ScrollView {
                HStack(alignment: .top, spacing: 10) {
                    ForEach(IssueRules.columns(of: model.shown.issues), id: \.self) { status in
                        IssueColumn(status: status)
                    }
                }
                .foregroundStyle(Brand.text)
                .padding(14)
                // Each column reaches the foot of the window, to drop a card anywhere in it.
                .frame(minHeight: window.size.height, alignment: .top)
            }
        }
        .accessibilityLabel("Board")
    }

    @ViewBuilder private var empty: some View {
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

/// One issue in the list.
private struct IssueRow: View {
    @Environment(IssuesModel.self) private var model
    let issue: IssueSummary
    let selected: Bool
    @State private var hovered = false

    var body: some View {
        HStack(spacing: 10) {
            Text(verbatim: issue.key)
                .font(.system(size: 12, weight: .medium, design: .monospaced))
                .foregroundStyle(.secondary)
                .frame(minWidth: 62, alignment: .leading)
            // Its component shows beside its title where there is room for both.
            ViewThatFits(in: .horizontal) {
                if let component = issue.component {
                    HStack(spacing: 10) {
                        title
                        Text(verbatim: component)
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                            .fixedSize()
                    }
                }
                title
            }
            Spacer(minLength: 8)
            IssueMarks(issue: issue)
        }
        .opacity(issue.pending ? 0.6 : 1)
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .rowHighlight(selected: selected, hovered: hovered)
        .contentShape(Rectangle())
        .onHover { hovered = $0 }
        .accessibilityElement(children: .combine)
        .accessibilityLabel(IssueWords.spoken(issue, names: model.names))
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
    }
}

extension IssueRow {
    fileprivate var title: some View {
        Text(verbatim: issue.title)
            .font(.system(size: 14))
            .lineLimit(1)
    }
}

/// An issue on the board: pressed to open it, dragged to another column to change its status.
private struct IssueCard: View {
    @Environment(IssuesModel.self) private var model
    let issue: IssueSummary
    let selected: Bool
    let choose: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            Text(verbatim: issue.key)
                .font(.system(size: 11.5, weight: .medium, design: .monospaced))
                .foregroundStyle(.secondary)
            Text(verbatim: issue.title)
                .font(.system(size: 13.5, weight: .medium))
                .multilineTextAlignment(.leading)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 6) {
                IssueMarks(issue: issue, spread: true)
            }
        }
        .opacity(issue.pending ? 0.6 : 1)
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(selected ? AnyShapeStyle(Brand.tint.opacity(0.12)) : AnyShapeStyle(Brand.paperShade), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(selected ? Brand.tint.opacity(0.5) : Brand.line))
        .contentShape(Rectangle())
        .onTapGesture(perform: choose)
        .draggable(IssueDrag(issue: issue.id, status: issue.status))
        .dragConfiguration(DragConfiguration(operationsWithinApp: .init(allowMove: true)))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(IssueWords.spoken(issue, names: model.names))
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { choose() }
    }
}

/// A status's column on the board, over the issues that have it. A card dropped on it takes
/// the status, if the user may change the issue.
private struct IssueColumn: View {
    @Environment(IssuesModel.self) private var model
    let status: String
    @State private var targeted = false

    var body: some View {
        let cards = model.issues(in: status)
        VStack(alignment: .leading, spacing: 8) {
            IssueGroupHeading(status: status, count: cards.count, size: 14)
                .padding(.horizontal, 4)
            if cards.isEmpty, !model.shown.issues.isEmpty {
                Text("Nothing here.")
                    .font(.system(size: 12.5))
                    .foregroundStyle(.tertiary)
                    .padding(.horizontal, 4)
            }
            ForEach(cards) { issue in
                IssueCard(issue: issue, selected: model.selection == issue.id) { model.selection = issue.id }
            }
        }
        .padding(4)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background {
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(Brand.tint.opacity(targeted ? 0.08 : 0))
                .strokeBorder(Brand.tint, lineWidth: targeted ? 2 : 0)
        }
        .padding(-4)
        .contentShape(Rectangle())
        .dropDestination(for: IssueDrag.self) { drags, _ in
            targeted = false
            model.move(drags, to: status)
        }
        .dropConfiguration { _ in DropConfiguration(operation: .move) }
        .onDropSessionUpdated { session in
            switch session.phase {
            case .entering, .active: targeted = true
            default: targeted = false
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(verbatim: IssueWords.status(status)))
    }
}

/// What a row and a card say of an issue beside its title: its comments, its severity, and
/// who has it.
private struct IssueMarks: View {
    @Environment(IssuesModel.self) private var model
    let issue: IssueSummary
    /// On a card the severity leads and the assignee is at the far edge.
    var spread = false

    var body: some View {
        if spread, let severity = issue.severity {
            Pill(text: IssueWords.severity(severity), tone: IssueTones.severity(severity))
        }
        if issue.refused != nil {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.system(size: 11.5))
                .foregroundStyle(Brand.red)
                .accessibilityLabel("Not filed")
        }
        if issue.comments > 0 {
            Label("\(issue.comments)", systemImage: "bubble.left")
                .font(.system(size: 11.5))
                .foregroundStyle(.secondary)
        }
        if spread { Spacer(minLength: 0) }
        if !spread, let severity = issue.severity {
            Pill(text: IssueWords.severity(severity), tone: IssueTones.severity(severity))
        }
        IssueAssignee(person: issue.assignee, size: 20)
    }
}

#endif
/// An issue dragged on the board, to drop in another column.
nonisolated struct IssueDrag: Codable, Transferable {
    let issue: String
    /// The status it had as it was dragged.
    let status: String

    static var transferRepresentation: some TransferRepresentation {
        CodableRepresentation(contentType: .issue)
    }
}

extension UTType {
    /// Declared in the app's Info.plist (apps/mac/build.sh).
    nonisolated static let issue = UTType(exportedAs: "dev.scribant.issue")
}
