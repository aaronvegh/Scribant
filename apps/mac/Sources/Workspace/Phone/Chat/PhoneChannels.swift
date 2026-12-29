#if os(iOS)
import SwiftUI

/// A conversation's details: what it is, how it notifies, who is in it, and leaving or
/// archiving it. Those who may edit it change it here (decision 0059). Pushed on the iPhone,
/// in the inspector on the iPad.
struct PhoneDetails: View {
    @Environment(ChatModel.self) private var model
    @Environment(\.phoneLayout) private var layout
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
        Form {
            Section {
                VStack(alignment: .leading, spacing: 4) {
                    Label {
                        Text(verbatim: model.title(of: entry))
                    } icon: {
                        Image(systemName: ChannelViews.symbol(of: entry))
                    }
                    .font(.heading(22))
                    Text(ChannelViews.kind(of: entry))
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets(top: 8, leading: 4, bottom: 0, trailing: 4))
            }
            if !entry.isDirect {
                Section {
                    LabeledContent("Name") {
                        TextField("Name", text: $name)
                            .multilineTextAlignment(.trailing)
                            .textInputAutocapitalization(.never)
                    }
                    LabeledContent("Topic") {
                        TextField("Topic", text: $topic, prompt: Text("None"))
                            .multilineTextAlignment(.trailing)
                    }
                    TextField("Description", text: $about, axis: .vertical)
                        .lineLimit(2...6)
                } footer: {
                    if editable && taken {
                        Text(verbatim: ChannelWords.takenText(name, in: entry.spaceName)).foregroundStyle(Brand.red)
                    }
                }
                .disabled(!editable)
            }
            notifications
            people
            if entry.kind == "announcement" { posters }
            leaving
        }
        .scrollContentBackground(.hidden)
        .background(Brand.threadPaper.ignoresSafeArea())
        .tint(Brand.tint)
        .navigationTitle(entry.isDirect ? "Details" : "Channel Details")
        .toolbarTitleDisplayMode(.inline)
        .toolbarVisibility(.hidden, for: .tabBar)
        .toolbar {
            if editable {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        model.saveDetails(of: entry, name: name, topic: topic, description: about, mentionAll: everyone)
                    }
                    .disabled(!changed || ChatRules.channelName(name).isEmpty || taken)
                }
            }
            if layout.sidebar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close Details", systemImage: "xmark") { model.closeDetails() }
                }
            }
        }
        .sheet(isPresented: $adding) {
            PhonePersonPicker(
                title: entry.kind == "announcement" ? String(localized: "Add Posters") : String(localized: "Add People"),
                taken: Set(entry.kind == "announcement" ? ChatRules.posters(details?.grants) : members.map(\.id))
            ) { model.setPerson($0, in: entry, true) }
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

    // MARK: Notifications

    @ViewBuilder private var notifications: some View {
        Section {
            if let details {
                Picker("Notify Me About", selection: Binding(get: { details.level ?? "" }, set: { model.setLevel($0.isEmpty ? nil : $0, for: entry) })) {
                    Text("As in Settings: \(Text(PhoneLevels.title(of: NotificationPreferences.Level(rawValue: details.inherited) ?? .mentions)))").tag("")
                    ForEach(NotificationPreferences.Level.allCases) { level in
                        Text(PhoneLevels.title(of: level)).tag(level.rawValue)
                    }
                }
                .pickerStyle(.navigationLink)
            } else {
                ProgressView().frame(maxWidth: .infinity)
            }
            if model.verbs.contains("edit"), !entry.isDirect, entry.kind != "announcement" {
                Toggle("Anyone here can use @channel and @here", isOn: $everyone)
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
        return Section {
            ForEach(members) { member in
                PhoneMemberRow(id: member.id, note: member.note)
                    .deleteDisabled(!(addable && member.note != .you))
            }
            .onDelete { offsets in
                for offset in offsets { model.setPerson(members[offset].id, in: entry, false) }
            }
            if addable {
                Button("Add People…", systemImage: "person.badge.plus") { adding = true }
            }
        } header: {
            Text("\(members.count) People")
        }
    }

    private var posters: some View {
        let posters = ChatRules.posters(details?.grants)
        return Section {
            ForEach(posters, id: \.self) { poster in
                PhoneMemberRow(id: poster, note: poster == model.me ? .you : nil)
                    .deleteDisabled(!sharing)
            }
            .onDelete { offsets in
                for offset in offsets { model.setPerson(posters[offset], in: entry, false) }
            }
            if sharing {
                Button("Add Posters…", systemImage: "person.badge.plus") { adding = true }
            }
        } header: {
            Text("\(posters.count) Posters")
        } footer: {
            Text("Everyone reads and replies here; the people named post.")
        }
    }

    // MARK: Leaving

    @ViewBuilder private var leaving: some View {
        if model.isHome(entry) {
            Section {
            } footer: {
                Text("Everyone in the org is in #\(model.title(of: entry)), and nobody leaves it.")
            }
        } else if !entry.isDirect {
            Section {
                if entry.joined {
                    Button(entry.kind == "private" ? "Leave Channel…" : "Leave Channel", role: .destructive) { model.leave(entry) }
                }
                if model.verbs.contains("edit") {
                    Button(entry.archived ? "Unarchive Channel" : "Archive Channel") { model.setArchived(entry, !entry.archived) }
                }
            }
        }
    }
}

/// Someone in a channel, or a group added to it.
private struct PhoneMemberRow: View {
    @Environment(ChatModel.self) private var model
    let id: String
    let note: ChatRules.Member.Note?

    var body: some View {
        let name = model.principalName(id)
        HStack(spacing: 12) {
            if note == .group {
                Image(systemName: "person.2.fill")
                    .font(.footnote)
                    .frame(width: 30, height: 30)
                    .background(Brand.line, in: RoundedRectangle(cornerRadius: 9, style: .continuous))
            } else {
                Avatar(id: id, name: name, size: 30)
            }
            Text(verbatim: name)
            Spacer()
            if let note {
                Group {
                    switch note {
                    case .you: Text("You")
                    case .manager: Text("Manager")
                    case .group: Text("Group")
                    }
                }
                .font(.footnote)
                .foregroundStyle(.secondary)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

/// Someone to add, found by name: people in the org, and groups.
private struct PhonePersonPicker: View {
    @Environment(ChatModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let title: String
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
        NavigationStack {
            List(found, id: \.id) { candidate in
                Button {
                    chosen(candidate.id)
                    dismiss()
                } label: {
                    HStack(spacing: 12) {
                        if candidate.group {
                            Image(systemName: "person.2.fill")
                                .font(.footnote)
                                .frame(width: 30, height: 30)
                                .background(Brand.line, in: RoundedRectangle(cornerRadius: 9, style: .continuous))
                        } else {
                            Avatar(id: candidate.id, name: candidate.name, size: 30)
                        }
                        Text(verbatim: candidate.name)
                        Spacer()
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
            .listStyle(.plain)
            .searchable(text: $search, placement: .navigationBarDrawer(displayMode: .always), prompt: "Name")
            .navigationTitle(title)
            .toolbarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel", role: .cancel) { dismiss() }
                }
            }
        }
    }
}

// MARK: New conversations and channels

/// Starting a conversation: the people it is with, chosen by name. With people the user
/// already has a conversation with, it opens that one.
struct PhoneNewConversation: View {
    @Environment(ChatModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var chosen: [String] = []
    @State private var typed = ""
    @FocusState private var focused: Bool

    private var candidates: [DocsRules.Candidate] { model.candidates(besides: chosen) }

    private var shown: [DocsRules.Candidate] {
        let typed = typed.trimmed.lowercased()
        return candidates.filter { !$0.group && (typed.isEmpty || $0.name.lowercased().contains(typed)) }
    }

    var body: some View {
        NavigationStack {
            List {
                Section {
                    FlowLayout(spacing: 6) {
                        Text("To:").foregroundStyle(.secondary).padding(.vertical, 4)
                        ForEach(chosen, id: \.self) { chip($0) }
                        TextField("Name", text: $typed)
                            .focused($focused)
                            .frame(minWidth: 120)
                            .layoutValue(key: FlowLayout.Fills.self, value: true)
                            .textInputAutocapitalization(.words)
                            .autocorrectionDisabled()
                            .accessibilityLabel("To")
                            .onSubmit {
                                if let only = DocsRules.chosen(typed, among: candidates) { take(only) }
                            }
                    }
                } footer: {
                    if !chosen.isEmpty, model.direct(with: chosen) != nil {
                        Text(chosen.count == 1 ? "You already have a conversation with \(names). Open goes to it." : "You already have a conversation with \(names). With only them, Open goes to it.")
                    }
                }
                Section {
                    ForEach(shown) { candidate in
                        Button {
                            take(candidate)
                        } label: {
                            HStack(spacing: 12) {
                                Avatar(id: candidate.id, name: candidate.name, size: 30)
                                Text(verbatim: candidate.name)
                                Spacer()
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            .scrollDismissesKeyboard(.interactively)
            .navigationTitle("New Conversation")
            .toolbarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel", role: .cancel) { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Open", action: open).disabled(chosen.isEmpty)
                }
            }
        }
        .tint(Brand.tint)
        .onAppear { focused = true }
    }

    /// The people chosen, by their first names: "Maya and Théo".
    private var names: String {
        chosen.map { model.name(of: $0).split(separator: " ").first.map(String.init) ?? model.name(of: $0) }.formatted(.list(type: .and))
    }

    private func chip(_ person: String) -> some View {
        let name = model.name(of: person)
        return Button {
            chosen.removeAll { $0 == person }
        } label: {
            HStack(spacing: 5) {
                Avatar(id: person, name: name, size: 20)
                Text(verbatim: name).lineLimit(1)
                Image(systemName: "xmark").font(.caption2.weight(.bold)).opacity(0.6)
            }
            .padding(.leading, 4)
            .padding(.trailing, 9)
            .padding(.vertical, 4)
            .background(Brand.tint.opacity(0.16), in: Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Remove \(name)")
    }

    private func take(_ candidate: DocsRules.Candidate) {
        chosen.append(candidate.id)
        typed = ""
    }

    private func open() {
        guard !chosen.isEmpty else { return }
        model.converse(with: chosen)
        dismiss()
    }
}

/// A new channel, in a space where the person may make one, or in a new space.
struct PhoneNewChannel: View {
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
        NavigationStack {
            Form {
                Section {
                    Picker("Space", selection: $space) {
                        ForEach(spaces) { Text(verbatim: $0.name).tag($0.id) }
                        Text("New Space…").tag(Self.newSpace)
                    }
                    LabeledContent("Name") {
                        TextField("Name", text: $name, prompt: Text("plans"))
                            .multilineTextAlignment(.trailing)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .focused($naming)
                    }
                } footer: {
                    if taken {
                        Text(verbatim: ChannelWords.takenText(name, in: spaceName)).foregroundStyle(Brand.red)
                    }
                }
                Section {
                    Picker("Who can join", selection: $kind) {
                        choice("Open", spaceName.isEmpty ? "Anyone in the space can read, join and post." : "Anyone in \(spaceName) can read, join and post.").tag("open")
                        choice("Private", "Only people added to it.").tag("private")
                        choice("Announcements", "Everyone reads and replies; people you name post.").tag("announcement")
                    }
                    .pickerStyle(.inline)
                    .labelsHidden()
                } header: {
                    Text("Who can join")
                } footer: {
                    Text("This can’t be changed once the channel is made.")
                }
                Section {
                    TextField("Topic", text: $topic, prompt: Text("Topic (optional)"))
                    TextField("Description", text: $about, prompt: Text("Description (optional)"), axis: .vertical)
                        .lineLimit(3...6)
                }
            }
            .navigationTitle("New Channel")
            .toolbarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel", role: .cancel) { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Create") {
                        model.makeChannel(in: space, name: name, kind: kind, topic: topic, description: about)
                        dismiss()
                    }
                    .disabled(ChatRules.channelName(name).isEmpty || space.isEmpty || space == Self.newSpace || taken)
                }
            }
        }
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
            PhoneNewSpace { made in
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
        VStack(alignment: .leading, spacing: 2) {
            Text(title)
            Text(about).font(.footnote).foregroundStyle(.secondary)
        }
    }
}

/// A new space: open to everyone in the org, or only to those added to it.
private struct PhoneNewSpace: View {
    @Environment(ChatModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let made: (DirectoryPlace?) -> Void
    @State private var name = ""
    @State private var about = ""
    @State private var open = true
    @State private var making = false

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField("Name", text: $name, prompt: Text("Engineering"))
                    TextField("Description", text: $about, prompt: Text("Description (optional)"), axis: .vertical)
                        .lineLimit(2...5)
                }
                Section("Who can see it") {
                    Picker("Who can see it", selection: $open) {
                        Text("Everyone in the org").tag(true)
                        Text("Only people added to it").tag(false)
                    }
                    .pickerStyle(.inline)
                    .labelsHidden()
                }
            }
            .navigationTitle("New Space")
            .toolbarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel", role: .cancel) {
                        made(nil)
                        dismiss()
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Create") {
                        making = true
                        Task {
                            let space = await model.makeSpace(name: name, description: about, open: open)
                            made(space)
                            dismiss()
                        }
                    }
                    .disabled(name.trimmed.isEmpty || making)
                }
            }
        }
        .tint(Brand.tint)
        .interactiveDismissDisabled(making)
    }
}
#endif
