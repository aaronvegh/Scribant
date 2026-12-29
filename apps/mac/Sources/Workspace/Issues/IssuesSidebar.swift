#if os(macOS)
import SwiftUI

/// Issues' sidebar: the list that is shown, chosen from a menu, and its views, milestones and
/// components, each with how many of its issues wait there (decision 0104).
struct IssuesSidebar: View {
    @Environment(IssuesModel.self) private var model
    let newList: () -> Void
    let editList: () -> Void

    var body: some View {
        @Bindable var model = model
        SidebarShell(app: .issues, org: model.names.orgName.isEmpty ? (model.account?.orgName ?? "") : model.names.orgName, filter: $model.narrowing.text, filtering: "Filter Issues") {
            if let list = model.list {
                chooser(list)
                SidebarHeading(title: "Views")
                ForEach(IssuePlace.View.allCases, id: \.self) { view in
                    SidebarItem(
                        symbol: Self.symbol(of: view),
                        title: IssueWords.view(view),
                        count: IssueWords.count(of: view, in: list),
                        urgent: view == .triage,
                        selected: model.place == .view(view)
                    ) {
                        model.choose(.view(view))
                    }
                }
                let milestones = model.milestones
                if !milestones.isEmpty {
                    SidebarHeading(title: "Milestones")
                    ForEach(milestones) { milestone in
                        SidebarItem(symbol: "flag.checkered", title: milestone.name, count: milestone.open, selected: model.place == .milestone(milestone.id)) {
                            model.choose(.milestone(milestone.id))
                        }
                    }
                }
                if !list.components.isEmpty {
                    SidebarHeading(title: "Components")
                    ForEach(list.components, id: \.self) { component in
                        let open = list.componentCounts.first { $0.name == component }?.open ?? 0
                        SidebarItem(symbol: "square.on.square", title: component, count: open, selected: model.place == .component(component)) {
                            model.choose(.component(component))
                        }
                    }
                }
            }
        } actions: {
            EmptyView()
        } footer: {
            // The list's name, components and milestones, as Mail's settings are reached.
            // Shown to all, so it is found, and pressed by those who may change the list.
            if model.list != nil {
                SidebarFooterButton(
                    symbol: "gearshape",
                    title: "List Settings",
                    help: model.canEditList ? nil : "Only the list’s editors can change its settings.",
                    action: editList
                )
                .disabled(!model.canEditList)
            }
        }
    }

    static func symbol(of view: IssuePlace.View) -> String {
        switch view {
        case .triage: "flag"
        case .open: "square.stack"
        case .mine: "person.crop.circle.badge.checkmark"
        case .unassigned: "person.crop.circle.dashed"
        case .closed: "archivebox"
        }
    }

    /// One list at a time: which, and what can be done with it.
    private func chooser(_ list: IssueList) -> some View {
        Menu {
            Picker("Issue List", selection: Binding(get: { list.id }, set: { model.choose(list: $0) })) {
                ForEach(model.navigation.lists) { other in
                    Text(verbatim: other.spaceName.map { "\(other.name) (\($0))" } ?? other.name).tag(other.id)
                }
            }
            .pickerStyle(.inline)
            .labelsHidden()
            Divider()
            Button("Edit List…", action: editList)
                .disabled(!model.canEditList)
            if model.canMakeList {
                Button("New Issue List…", action: newList)
            }
        } label: {
            HStack(spacing: 8) {
                Image(systemName: "ladybug.fill")
                    .font(.system(size: 12, weight: .medium))
                    .frame(width: 18)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 0) {
                    Text(verbatim: list.name)
                        .font(.system(size: 14, weight: .semibold))
                        .lineLimit(1)
                    if let space = list.spaceName {
                        Text("in \(space)")
                            .font(.system(size: 11))
                            .opacity(0.65)
                            .lineLimit(1)
                    }
                }
                Spacer(minLength: 4)
                Image(systemName: "chevron.up.chevron.down")
                    .font(.system(size: 10, weight: .semibold))
                    .opacity(0.6)
                    .accessibilityHidden(true)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 6)
            .background(.white.opacity(0.1), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
            .contentShape(Rectangle())
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        .padding(.top, 4)
        .accessibilityLabel("Issue list: \(list.name)")
    }
}
#endif
