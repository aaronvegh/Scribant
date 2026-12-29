#if os(iOS)
import SwiftUI

/// The list's places, as the Mac's sidebar: which list, chosen from a menu, and its views,
/// milestones and components, each with how many of its issues wait there (decision 0104).
struct PhoneIssuePlaces: View {
    @Environment(IssuesModel.self) private var model
    @Environment(\.phoneLayout) private var layout
    @Environment(\.issueWriter) private var writer
    /// A place was chosen: on the iPhone, its list is pushed.
    let choose: () -> Void

    var body: some View {
        @Bindable var model = model
        List {
            VStack(alignment: .leading, spacing: 14) {
                ListTop(app: .issues, filter: $model.narrowing.text, filtering: "Filter Issues")
                if let list = model.list { chooser(list) }
            }
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
            .listRowInsets(EdgeInsets(top: 4, leading: 20, bottom: 8, trailing: 20))
            if !model.loaded {
                ProgressView()
                    .frame(maxWidth: .infinity)
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
            } else if let list = model.list {
                section("Views") {
                    ForEach(IssuePlace.View.allCases, id: \.self) { view in
                        entry(.view(view), symbol: Self.symbol(of: view), title: IssueWords.view(view), count: IssueWords.count(of: view, in: list), urgent: view == .triage)
                    }
                }
                let milestones = model.milestones
                if !milestones.isEmpty {
                    section("Milestones") {
                        ForEach(milestones) { milestone in
                            entry(.milestone(milestone.id), symbol: "flag.checkered", title: milestone.name, count: milestone.open)
                        }
                    }
                }
                if !list.components.isEmpty {
                    section("Components") {
                        ForEach(list.components, id: \.self) { component in
                            entry(.component(component), symbol: "square.on.square", title: component, count: list.componentCounts.first { $0.name == component }?.open ?? 0)
                        }
                    }
                }
            } else if layout == .stack {
                // In a stack the places are all there is until there is a list.
                start
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                    .listRowInsets(EdgeInsets(top: 24, leading: 20, bottom: 8, trailing: 20))
            }
        }
        .listStyle(.plain)
        .listSectionSpacing(4)
        .modifier(SidebarLook())
        .navigationTitle(model.list?.name ?? String(localized: "Issues"))
        .toolbarTitleDisplayMode(.inline)
        .toolbar {
            // The list's own top names the app; the bar holds only its buttons.
            ToolbarItem(placement: .principal) { Color.clear.frame(width: 1, height: 1) }
            ToolbarItemGroup(placement: .topBarTrailing) {
                Menu("More", systemImage: "ellipsis") { listActions }
                    .disabled(model.list == nil && !model.canMakeList)
                Button("New Issue", systemImage: "square.and.pencil") { writer.new() }
                    .disabled(model.list == nil)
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

    /// What can be done with the list: its settings, for its editors, and a new one.
    @ViewBuilder private var listActions: some View {
        if let list = model.list {
            Button("List Settings", systemImage: "gearshape") { model.listSheet = .edit(list) }
                .disabled(!model.canEditList)
        }
        if model.canMakeList {
            Button("New Issue List…", systemImage: "plus.rectangle.on.rectangle") { model.listSheet = .new }
        }
    }

    /// One list at a time, as on the Mac: which, in its space, and the others in a menu.
    private func chooser(_ list: IssueList) -> some View {
        Menu {
            Picker("Issue List", selection: Binding(get: { list.id }, set: { model.choose(list: $0) })) {
                ForEach(model.navigation.lists) { other in
                    Text(verbatim: other.spaceName.map { "\(other.name) (\($0))" } ?? other.name).tag(other.id)
                }
            }
            .pickerStyle(.inline)
            Divider()
            listActions
        } label: {
            HStack(spacing: 10) {
                Image(systemName: "ladybug.fill")
                    .font(.system(size: 15, weight: .medium))
                    .frame(width: 24)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 1) {
                    Text(verbatim: list.name)
                        .font(.system(size: 17, weight: .semibold))
                        .lineLimit(1)
                    if let space = list.spaceName {
                        Text("in \(space)")
                            .font(.system(size: 13))
                            .opacity(0.65)
                            .lineLimit(1)
                    }
                }
                Spacer(minLength: 4)
                Image(systemName: "chevron.up.chevron.down")
                    .font(.system(size: 12, weight: .semibold))
                    .opacity(0.6)
                    .accessibilityHidden(true)
            }
            .foregroundStyle(Brand.cream)
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .background(.white.opacity(0.1), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
            .contentShape(Rectangle())
        }
        .accessibilityLabel("Issue list: \(list.name)")
    }

    /// Before there is a list, on the iPhone: what Issues is for, and a way to make one.
    private var start: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Track bugs and work to be done")
                .font(.heading(22))
            Text(model.canMakeList
                ? "An issue list belongs to a space. Everyone in the space can see its issues and file them."
                : "No issue lists yet. Someone who can make one in a space will set one up.")
                .font(.system(size: 16))
                .opacity(0.75)
            if model.canMakeList {
                Button("Make an Issue List…") { model.listSheet = .new }
                    .buttonStyle(.glassProminent)
                    .tint(Brand.cream.opacity(0.25))
            }
        }
        .foregroundStyle(Brand.cream)
    }

    private func section<Content: View>(_ title: LocalizedStringKey, @ViewBuilder content: () -> Content) -> some View {
        Section {
            content()
        } header: {
            Text(title)
                .textCase(.uppercase)
                .font(.caption.weight(.semibold))
                .tracking(0.8)
                .foregroundStyle(Brand.cream.opacity(0.6))
                .padding(.top, 10)
                .accessibilityAddTraits(.isHeader)
        }
    }

    private func entry(_ place: IssuePlace, symbol: String, title: String, count: Int, urgent: Bool = false) -> some View {
        let chosen = model.place == place
        return PhoneIssuePlaceRow(symbol: symbol, title: title, count: count, urgent: urgent)
            .contentShape(Rectangle())
            .onTapGesture {
                model.choose(place)
                choose()
            }
            .accessibilityAddTraits(chosen ? [.isButton, .isSelected] : .isButton)
            .accessibilityAction {
                model.choose(place)
                choose()
            }
            .listRowBackground(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .fill(.white.opacity(chosen ? 0.2 : 0))
                    .padding(.horizontal, 10)
            )
            .listRowSeparator(.hidden)
            .listRowInsets(EdgeInsets(top: 2, leading: 20, bottom: 2, trailing: 20))
    }
}

private struct PhoneIssuePlaceRow: View {
    let symbol: String
    let title: String
    let count: Int
    let urgent: Bool

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: symbol)
                .font(.system(size: 17))
                .frame(width: 26)
                .opacity(0.8)
                .accessibilityHidden(true)
            Text(verbatim: title)
                .font(.system(size: 17, weight: urgent && count > 0 ? .semibold : .regular))
                .lineLimit(1)
            Spacer(minLength: 4)
            if count > 0 {
                Text(count, format: .number)
                    .font(.system(size: 13, weight: .bold))
                    .monospacedDigit()
                    .foregroundStyle(urgent ? Brand.cream : Brand.ink)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 2)
                    .background(urgent ? Brand.red : Brand.gold, in: Capsule())
            }
        }
        .foregroundStyle(Brand.cream)
        .padding(.vertical, 6)
        .accessibilityElement(children: .combine)
    }
}
#endif
