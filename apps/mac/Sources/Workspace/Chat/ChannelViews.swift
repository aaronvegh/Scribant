#if os(macOS)
import SwiftUI

/// A conversation's details, beside its messages: what it is, how it notifies, who is in it,
/// and leaving or archiving it. Those who may edit it change it here (decision 0059).
struct DetailsPane: View {
    @Environment(ChatModel.self) private var model
    let entry: Entry
    @State private var name = ""
    @State private var topic = ""
    @State private var about = ""
    @State private var everyone = false
    @State private var adding = false

    private var details: ChannelDetails? { model.details?.channel == entry.id ? model.details : nil }
    private var editable: Bool { model.verbs.contains("edit") && !entry.archived && !entry.isDirect }
    private var sharing: Bool { model.verbs.contains("share") && !entry.archived }

    private var taken: Bool {
        guard let space = entry.space else { return false }
        return model.nameTaken(name, in: space, except: entry.id)
    }

    private var changed: Bool {
        guard let details else { return false }
        return ChatRules.channelName(name) != (entry.name ?? "") || topic.trimmed != (entry.topic ?? "")
            || about.trimmed != (details.description ?? "") || (entry.kind != "announcement" && everyone != details.mentionAll)
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                header
                if !entry.isDirect {
                    field("Name", text: $name, lines: 1)
                    if editable && taken {
                        ChannelWords.taken(name, in: entry.spaceName)
                    }
                    field("Topic", text: $topic, lines: 1)
                    field("Description", text: $about, lines: 3)
                }
                notifications
                people
                if entry.kind == "announcement" { posters }
                if model.isHome(entry) {
                    Text("Everyone in the org is in #\(model.title(of: entry)), and nobody leaves it.")
                        .font(.system(size: 11.5))
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                } else if !entry.isDirect {
                    HStack {
                        if entry.joined {
                            Button("Leave Channel\(entry.kind == "private" ? "…" : "")") { model.leave(entry) }
                        }
                        if model.verbs.contains("edit") {
                            Button(entry.archived ? "Unarchive Channel" : "Archive Channel") { model.setArchived(entry, !entry.archived) }
                        }
                        Spacer()
                    }
                    .controlSize(.small)
                }
                if editable {
                    Button("Save Changes") {
                        model.saveDetails(of: entry, name: name, topic: topic, description: about, mentionAll: everyone)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(Brand.plum)
                    .controlSize(.small)
                    .disabled(!changed || ChatRules.channelName(name).isEmpty || taken)
                    .frame(maxWidth: .infinity, alignment: .trailing)
                }
            }
            .padding(16)
        }
        .foregroundStyle(Brand.text)
        .background(Brand.paperShade.ignoresSafeArea())
        .toolbar {
            ToolbarItem {
                Button {
                    model.closeDetails()
                } label: {
                    Label("Hide Details", systemImage: "sidebar.trailing")
                }
            }
        }
        .onAppear(perform: fill)
        .onChange(of: entry) { fill() }
        .onChange(of: details?.version) { fill() }
    }

    /// The fields hold what the channel says now.
    private func fill() {
        name = entry.name ?? ""
        topic = entry.topic ?? ""
        about = details?.description ?? ""
        everyone = details?.mentionAll ?? false
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 4) {
            Label {
                Text(verbatim: model.title(of: entry))
            } icon: {
                Image(systemName: ChannelViews.symbol(of: entry))
            }
            .font(.system(size: 17, weight: .bold, design: .serif))
            Text(ChannelViews.kind(of: entry))
                .font(.system(size: 11.5))
                .foregroundStyle(.secondary)
        }
    }

    private func field(_ label: LocalizedStringKey, text: Binding<String>, lines: Int) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label).font(.system(size: 11.5, weight: .semibold)).foregroundStyle(.secondary)
            TextField(label, text: text, axis: .vertical)
                .lineLimit(lines, reservesSpace: lines > 1)
                .labelsHidden()
                .font(.system(size: 13))
                .disabled(!editable)
        }
    }

    // MARK: Notifications

    private var notifications: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Notify me about").font(.system(size: 11.5, weight: .semibold)).foregroundStyle(.secondary)
            if let details {
                Picker("Notify me about", selection: Binding(get: { details.level ?? "" }, set: { model.setLevel($0.isEmpty ? nil : $0, for: entry) })) {
                    Text("As in Settings: \(Text(NotificationSettingsPane.title(of: NotificationPreferences.Level(rawValue: details.inherited) ?? .mentions)))").tag("")
                    Divider()
                    ForEach(NotificationPreferences.Level.allCases) { level in
                        Text(NotificationSettingsPane.title(of: level)).tag(level.rawValue)
                    }
                }
                .labelsHidden()
            }
            if model.verbs.contains("edit"), !entry.isDirect, entry.kind != "announcement" {
                Toggle("Anyone here can use @channel and @here", isOn: $everyone)
                    .font(.system(size: 12.5))
                    .toggleStyle(.checkbox)
                    .disabled(!editable)
            }
        }
    }

    // MARK: People

    private var members: [ChatRules.Member] {
        if entry.isDirect {
            return ([model.me] + entry.participants.filter { $0 != model.me }).map { ChatRules.Member(id: $0, note: $0 == model.me ? .you : nil) }
        }
        return ChatRules.members(kind: entry.kind, joined: details?.joined ?? [], grants: details?.grants, me: model.me, isGroup: model.isGroup, name: model.principalName)
    }

    private var people: some View {
        let members = members
        let addable = entry.kind == "private" && sharing
        return VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text("\(members.count) People")
                    .font(.system(size: 11.5, weight: .semibold))
                    .foregroundStyle(.secondary)
                Spacer()
                if addable {
                    Button("Add People…") { adding = true }
                        .controlSize(.small)
                        .popover(isPresented: $adding, arrowEdge: .leading) {
                            PersonPicker(taken: Set(members.map(\.id))) { model.setPerson($0, in: entry, true) }
                        }
                }
            }
            ForEach(members) { member in
                MemberRow(id: member.id, note: member.note, removable: addable && member.note != .you) {
                    model.setPerson(member.id, in: entry, false)
                }
            }
        }
    }

    private var posters: some View {
        let posters = ChatRules.posters(details?.grants)
        return VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text("\(posters.count) Posters")
                    .font(.system(size: 11.5, weight: .semibold))
                    .foregroundStyle(.secondary)
                Spacer()
                if sharing {
                    Button("Add Posters…") { adding = true }
                        .controlSize(.small)
                        .popover(isPresented: $adding, arrowEdge: .leading) {
                            PersonPicker(taken: Set(posters)) { model.setPerson($0, in: entry, true) }
                        }
                }
            }
            Text("Everyone reads and replies here; the people named post.")
                .font(.system(size: 11.5))
                .foregroundStyle(.secondary)
            ForEach(posters, id: \.self) { poster in
                MemberRow(id: poster, note: poster == model.me ? .you : nil, removable: sharing) {
                    model.setPerson(poster, in: entry, false)
                }
            }
        }
    }
}

/// Someone in a channel, or a group added to it; under the pointer, the way to take them off.
private struct MemberRow: View {
    @Environment(ChatModel.self) private var model
    let id: String
    let note: ChatRules.Member.Note?
    let removable: Bool
    let remove: () -> Void
    @State private var hovered = false

    var body: some View {
        let name = model.principalName(id)
        HStack(spacing: 8) {
            if note == .group {
                Image(systemName: "person.2.fill")
                    .font(.system(size: 11))
                    .frame(width: 24, height: 24)
                    .background(Brand.line, in: RoundedRectangle(cornerRadius: 7, style: .continuous))
            } else {
                Avatar(id: id, name: name, size: 24)
            }
            Text(verbatim: name).font(.system(size: 13))
            if let note {
                Group {
                    switch note {
                    case .you: Text("You")
                    case .manager: Text("Manager")
                    case .group: Text("Group")
                    }
                }
                .font(.system(size: 11.5))
                .foregroundStyle(.secondary)
            }
            Spacer()
            if removable {
                Button(action: remove) {
                    Image(systemName: "minus.circle.fill")
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .opacity(hovered ? 1 : 0)
                .help("Remove \(name)")
                .accessibilityLabel("Remove \(name)")
            }
        }
        .padding(.horizontal, 6)
        .padding(.vertical, 4)
        .background(Brand.text.opacity(hovered ? 0.06 : 0), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
        .onHover { hovered = $0 }
    }
}

/// Someone to add, found by name: people in the org, and groups.
private struct PersonPicker: View {
    @Environment(ChatModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let taken: Set<String>
    let chosen: (String) -> Void
    @State private var search = ""

    private var found: [(id: String, name: String, group: Bool)] {
        let people = model.people.values.filter { $0.active && !taken.contains($0.id) }.map { ($0.id, $0.name, false) }
        let groups = model.groups.filter { !taken.contains($0.id) }.map { ($0.id, $0.name, true) }
        let typed = search.trimmed.lowercased()
        return (people + groups)
            .filter { typed.isEmpty || $0.1.lowercased().contains(typed) }
            .sorted { $0.1.localizedStandardCompare($1.1) == .orderedAscending }
            .map { (id: $0.0, name: $0.1, group: $0.2) }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            TextField("Name", text: $search)
                .textFieldStyle(.roundedBorder)
            List(found, id: \.id) { candidate in
                Button {
                    chosen(candidate.id)
                    dismiss()
                } label: {
                    Label(candidate.name, systemImage: candidate.group ? "person.2" : "person")
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
            .listStyle(.plain)
            .frame(height: 220)
        }
        .padding(10)
        .frame(width: 260)
    }
}


/// A new channel, in a space where the person may make one, or in a new space.
struct NewChannelSheet: View {
    @Environment(ChatModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var spaces: [DirectoryPlace] = []
    @State private var space = ""
    @State private var name = ""
    @State private var kind = "open"
    @State private var topic = ""
    @State private var about = ""
    @State private var makingSpace = false
    @FocusState private var naming: Bool

    /// The picker's choice that makes a new space.
    private static let newSpace = "new"

    private var spaceName: String {
        spaces.first { $0.id == space }?.name ?? ""
    }

    private var taken: Bool { model.nameTaken(name, in: space) }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("New Channel").font(.system(size: 17, weight: .bold, design: .serif))
            Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 12, verticalSpacing: 12) {
                GridRow {
                    Text("Space:").gridColumnAlignment(.trailing)
                    Picker("Space", selection: $space) {
                        ForEach(spaces) { Text(verbatim: $0.name).tag($0.id) }
                        if !spaces.isEmpty { Divider() }
                        Text("New Space…").tag(Self.newSpace)
                    }
                    .labelsHidden()
                    .fixedSize()
                }
                GridRow {
                    Text("Name:")
                    TextField("Name", text: $name, prompt: Text("plans"))
                        .labelsHidden()
                        .focused($naming)
                }
                if taken {
                    GridRow {
                        Color.clear.gridCellUnsizedAxes([.horizontal, .vertical])
                        ChannelWords.taken(name, in: spaceName)
                    }
                }
                GridRow(alignment: .top) {
                    Text("Who can join:")
                    VStack(alignment: .leading, spacing: 6) {
                        Picker("Who can join", selection: $kind) {
                            choice("Open", spaceName.isEmpty ? "Anyone in the space can read, join and post." : "Anyone in \(spaceName) can read, join and post.").tag("open")
                            choice("Private", "Only people added to it.").tag("private")
                            choice("Announcements", "Everyone reads and replies; people you name post.").tag("announcement")
                        }
                        .pickerStyle(.radioGroup)
                        .labelsHidden()
                        Text("This can’t be changed once the channel is made.")
                            .font(.system(size: 11.5))
                            .foregroundStyle(.secondary)
                    }
                }
                GridRow {
                    Text("Topic:")
                    TextField("Topic", text: $topic, prompt: Text("Optional"))
                        .labelsHidden()
                }
                GridRow(alignment: .top) {
                    Text("Description:")
                    TextField("Description", text: $about, prompt: Text("Optional"), axis: .vertical)
                        .lineLimit(3, reservesSpace: true)
                        .labelsHidden()
                }
            }
            .font(.system(size: 13))
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Create") {
                    model.makeChannel(in: space, name: name, kind: kind, topic: topic, description: about)
                    dismiss()
                }
                .buttonStyle(.borderedProminent)
                .tint(Brand.plum)
                .keyboardShortcut(.defaultAction)
                .disabled(ChatRules.channelName(name).isEmpty || space.isEmpty || space == Self.newSpace || taken)
            }
        }
        .padding(20)
        .frame(width: 470)
        .foregroundStyle(Brand.text)
        .tint(Brand.tint)
        .task {
            spaces = await model.creatableSpaces()
            // The space of the conversation open, if one can be made there; or the first.
            let open = model.openedEntry?.space
            space = spaces.first { $0.id == open }?.id ?? spaces.first?.id ?? ""
            naming = true
        }
        .onChange(of: space) { _, chosen in
            if chosen == Self.newSpace { makingSpace = true }
        }
        .sheet(isPresented: $makingSpace) {
            NewSpaceSheet { made in
                if let made {
                    spaces.append(made)
                    spaces.sort { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
                    space = made.id
                } else if space == Self.newSpace {
                    space = spaces.first?.id ?? ""
                }
            }
        }
    }

    private func choice(_ title: LocalizedStringKey, _ about: LocalizedStringKey) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(title)
            Text(about).font(.system(size: 11.5)).foregroundStyle(.secondary)
        }
        .padding(.bottom, 4)
    }
}

/// A new space: open to everyone in the org, or only to those added to it.
private struct NewSpaceSheet: View {
    @Environment(ChatModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let made: (DirectoryPlace?) -> Void
    @State private var name = ""
    @State private var about = ""
    @State private var open = true
    @State private var making = false

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("New Space").font(.system(size: 17, weight: .bold, design: .serif))
            Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 12, verticalSpacing: 12) {
                GridRow {
                    Text("Name:").gridColumnAlignment(.trailing)
                    TextField("Name", text: $name, prompt: Text("Engineering"))
                        .labelsHidden()
                }
                GridRow(alignment: .top) {
                    Text("Description:")
                    TextField("Description", text: $about, prompt: Text("Optional"), axis: .vertical)
                        .lineLimit(2, reservesSpace: true)
                        .labelsHidden()
                }
                GridRow {
                    Text("Who can see it:")
                    Picker("Who can see it", selection: $open) {
                        Text("Everyone in the org").tag(true)
                        Text("Only people added to it").tag(false)
                    }
                    .pickerStyle(.radioGroup)
                    .labelsHidden()
                }
            }
            .font(.system(size: 13))
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) {
                    made(nil)
                    dismiss()
                }
                .keyboardShortcut(.cancelAction)
                Button("Create") {
                    making = true
                    Task {
                        let space = await model.makeSpace(name: name, description: about, open: open)
                        made(space)
                        dismiss()
                    }
                }
                .buttonStyle(.borderedProminent)
                .tint(Brand.plum)
                .keyboardShortcut(.defaultAction)
                .disabled(name.trimmed.isEmpty || making)
            }
        }
        .padding(20)
        .frame(width: 420)
        .foregroundStyle(Brand.text)
        .tint(Brand.tint)
    }
}

#endif
