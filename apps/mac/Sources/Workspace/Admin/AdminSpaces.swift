#if os(macOS)
import SwiftUI

/// Spaces (spec 10.1): every space of the org by what is known about it, also those the
/// person could not open, and for the one chosen its Managers and archiving it. Nothing in a
/// space is shown (spec 4.11).
struct AdminSpaces: View {
    @Environment(AdminModel.self) private var model

    var body: some View {
        @Bindable var model = model
        let shown = model.shownSpaces
        let chosen = shown.first { $0.id == model.space } ?? shown.first
        AdminSplit {
            AdminScopes(scopes: AdminSpacesScope.allCases, chosen: $model.spacesScope) { scope in
                AdminWords.scope(AdminWords.scope(scope), model.count(in: scope))
            }
            AdminColumns {
                Text("Name").frame(maxWidth: .infinity, alignment: .leading)
                Text("Managers").frame(width: 110, alignment: .leading)
                Text("Size").frame(width: 70, alignment: .trailing)
                Text("Last Active").frame(width: 90, alignment: .trailing)
            }
            AdminRows(loaded: model.spaces != nil, isEmpty: shown.isEmpty, nothing: "No Spaces Here", symbol: "square.stack.3d.up") {
                ForEach(shown) { space in
                    AdminRow(selected: chosen?.id == space.id) {
                        model.space = space.id
                    } content: {
                        VStack(alignment: .leading, spacing: 1) {
                            Text(verbatim: space.name).font(.system(size: 13.5, weight: .semibold))
                            Text(verbatim: AdminWords.line([AdminWords.people(space.people), AdminWords.items(space.items)]))
                                .font(.system(size: 12))
                                .foregroundStyle(.secondary)
                        }
                        .lineLimit(1)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        HStack(spacing: -5) {
                            ForEach(space.managers.prefix(4), id: \.self) { manager in
                                Avatar(id: manager, name: model.name(of: manager), size: 22)
                            }
                        }
                        .frame(width: 110, alignment: .leading)
                        Text(verbatim: AdminWords.size(space.bytes)).monospacedDigit().frame(width: 70, alignment: .trailing)
                        Text(verbatim: AdminWords.seen(space.changedAt)).foregroundStyle(.secondary).frame(width: 90, alignment: .trailing)
                    }
                    .font(.system(size: 13))
                }
            }
        } detail: {
            if let chosen {
                AdminSpaceDetail(space: chosen).id(chosen.id)
            } else {
                AdminNothingChosen(title: "No Space Selected", symbol: "square.stack.3d.up")
            }
        }
    }
}

/// A space chosen in Spaces.
private struct AdminSpaceDetail: View {
    @Environment(AdminModel.self) private var model
    let space: AdminSpace
    @State private var archiving = false

    var body: some View {
        AdminDetail {
            HStack(alignment: .top) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: space.name).font(.system(size: 20, weight: .bold, design: .serif))
                    Text("Created \(AdminWords.day(space.createdAt))").font(.system(size: 12.5)).foregroundStyle(.secondary)
                }
                Spacer(minLength: 8)
                if let status = AdminWords.status(of: space) {
                    Pill(text: status.text, tone: status.tone, symbol: status.symbol)
                }
            }
            if let description = space.description, !description.isEmpty {
                Text(verbatim: description)
                    .font(.system(size: 13))
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                AdminHeading("Managers")
                Spacer()
                Menu("Change…") {
                    Section("People") {
                        ForEach(model.active) { person in manages(person.id, person.name) }
                    }
                    if !model.groups.isEmpty {
                        Section("Groups") {
                            ForEach(model.groups) { group in manages(group.id, group.name) }
                        }
                    }
                }
                .menuStyle(.button)
                .buttonStyle(.bordered)
                .controlSize(.small)
                .fixedSize()
                .disabled(model.busy)
            }
            if space.managers.isEmpty {
                AdminCaption("Nobody manages this space yet.")
            } else {
                VStack(alignment: .leading, spacing: 7) {
                    ForEach(space.managers, id: \.self) { manager in
                        HStack(spacing: 8) {
                            Avatar(id: manager, name: model.name(of: manager), size: 22)
                            Text(verbatim: model.name(of: manager)).font(.system(size: 13.5))
                        }
                    }
                }
            }
            AdminFacts(facts: AdminWords.facts(of: space))
            AdminCaption("You see a space’s names, sizes and activity, not what is in it.")
            if space.archived {
                VStack(alignment: .leading, spacing: 8) {
                    Button("Bring Back", systemImage: "arrow.uturn.backward") { Task { await model.archive(space, false) } }
                        .disabled(model.busy)
                    AdminCaption("An archived space is read-only, with everything in it, until it is brought back.")
                }
            } else if !space.home {
                VStack(alignment: .leading, spacing: 8) {
                    Button("Archive…", systemImage: "archivebox", role: .destructive) { archiving = true }
                        .disabled(model.busy)
                    AdminCaption("Archiving makes the space read-only. Nothing in it is deleted, and it can be brought back.")
                }
            }
        }
        .confirmationDialog(Text("Archive “\(space.name)”?"), isPresented: $archiving) {
            Button("Archive", role: .destructive) { Task { await model.archive(space, true) } }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("It becomes read-only for everyone in it. Nothing in it is deleted, and it can be brought back.")
        }
    }

    /// A menu's row for someone or a group who may manage the space: ticked while they do.
    private func manages(_ principal: String, _ name: String) -> some View {
        Toggle(isOn: Binding(get: { space.managers.contains(principal) }, set: { manages in
            Task { await model.setManager(principal, of: space, manages) }
        })) {
            Text(verbatim: name)
        }
    }
}
#endif
