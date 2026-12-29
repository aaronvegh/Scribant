#if os(macOS)
import SwiftUI

/// Starting a conversation: the people it is with, added as to a new mail message. With
/// people the user already has a conversation with, it opens that one.
struct NewConversationSheet: View {
    @Environment(ChatModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var chosen: [String] = []
    @State private var typed = ""
    @FocusState private var focused: Bool

    private var candidates: [DocsRules.Candidate] { model.candidates(besides: chosen) }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("New Conversation").font(.system(size: 17, weight: .bold, design: .serif))
            FlowLayout(spacing: 6) {
                Text("To:").foregroundStyle(.secondary).padding(.vertical, 3)
                ForEach(chosen, id: \.self) { person in
                    chip(person)
                }
                TextField("Name", text: $typed)
                    .textFieldStyle(.plain)
                    .focused($focused)
                    .frame(minWidth: 140)
                    .layoutValue(key: FlowLayout.Fills.self, value: true)
                    .accessibilityLabel("To")
                    .textInputSuggestions {
                        ForEach(DocsRules.suggestions(for: typed, among: candidates)) { candidate in
                            Label(candidate.name, systemImage: "person")
                                .textInputCompletion(candidate.completion)
                        }
                    }
                    .onChange(of: typed) { take() }
                    .onSubmit {
                        if typed.trimmed.isEmpty { open() } else { take(whole: true) }
                    }
                    // Backspace in an empty field takes the last one off.
                    .onKeyPress(.delete) {
                        guard typed.isEmpty, !chosen.isEmpty else { return .ignored }
                        chosen.removeLast()
                        return .handled
                    }
            }
            .font(.system(size: 13.5))
            .padding(8)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Brand.paperShade, in: RoundedRectangle(cornerRadius: 9, style: .continuous))
            .contentShape(Rectangle())
            .onTapGesture { focused = true }
            if !chosen.isEmpty, model.direct(with: chosen) != nil {
                Label(chosen.count == 1 ? "You already have a conversation with \(names). Open goes to it." : "You already have a conversation with \(names). With only them, Open goes to it.", systemImage: "info.circle")
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Open", action: open)
                    .buttonStyle(.borderedProminent)
                    .tint(Brand.plum)
                    .keyboardShortcut(.defaultAction)
                    .disabled(chosen.isEmpty)
            }
        }
        .padding(20)
        .frame(width: 460)
        .foregroundStyle(Brand.text)
        .tint(Brand.tint)
        .onAppear { focused = true }
    }

    /// The people chosen, by their first names: "Maya and Théo".
    private var names: String {
        chosen.map { model.name(of: $0).split(separator: " ").first.map(String.init) ?? model.name(of: $0) }.formatted(.list(type: .and))
    }

    private func chip(_ person: String) -> some View {
        let name = model.name(of: person)
        return HStack(spacing: 5) {
            Avatar(id: person, name: name, size: 16)
            Text(verbatim: name).lineLimit(1)
            Button {
                chosen.removeAll { $0 == person }
            } label: {
                Image(systemName: "xmark").font(.system(size: 8, weight: .bold)).opacity(0.6)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Remove \(name)")
        }
        .padding(.leading, 4)
        .padding(.trailing, 8)
        .padding(.vertical, 3)
        .background(Brand.tint.opacity(0.16), in: Capsule())
    }

    /// Takes the person the field names: one chosen from the suggestions as it changes, or,
    /// asked for the whole of what is typed, the only one with that name.
    private func take(whole: Bool = false) {
        let found = whole ? DocsRules.chosen(typed, among: candidates) : candidates.first { $0.completion == typed }
        guard let found else { return }
        chosen.append(found.id)
        typed = ""
    }

    private func open() {
        guard !chosen.isEmpty else { return }
        model.converse(with: chosen)
        dismiss()
    }
}

/// What a search of Chat found, in place of the conversation: by where each message is.
/// Choosing one goes to it.
struct ChatSearchPane: View {
    @Environment(ChatModel.self) private var model

    var body: some View {
        @Bindable var model = model
        let hits = model.found?.hits ?? []
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Group {
                    if model.found == nil {
                        Text("Searching…")
                    } else if hits.isEmpty {
                        Text("No messages match “\(model.search.trimmed)”")
                    } else if model.found?.next != nil {
                        Text("The first \(hits.count) messages that match “\(model.search.trimmed)”")
                    } else {
                        Text("\(hits.count) messages match “\(model.search.trimmed)”")
                    }
                }
                .font(.system(size: 12.5, weight: .medium))
                .lineLimit(1)
                Spacer()
                if let open = model.openedEntry {
                    Picker("Where", selection: $model.scope) {
                        Text("All of Chat").tag(ChatRules.Scope.everywhere)
                        Text(verbatim: open.isDirect ? model.title(of: open) : "#" + model.title(of: open)).tag(ChatRules.Scope.conversation)
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .fixedSize()
                    .accessibilityLabel("Where to search")
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            .background(Brand.paperShade)
            .overlay(alignment: .bottom) { Brand.line.frame(height: 1) }
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 4) {
                    ForEach(ChatRules.groups(of: hits) { model.entries[$0] != nil }, id: \.conversation) { group in
                        Text(verbatim: place(group.conversation))
                            .textCase(.uppercase)
                            .font(.system(size: 11, weight: .semibold))
                            .tracking(0.7)
                            .foregroundStyle(.secondary)
                            .padding(.horizontal, 8)
                            .padding(.top, 10)
                            .accessibilityAddTraits(.isHeader)
                        ForEach(group.hits) { hit in
                            ChatHitRow(hit: hit)
                        }
                    }
                    if model.found?.next != nil {
                        Button("Show More") { model.moreFound() }
                            .buttonStyle(.link)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 10)
                    }
                }
                .padding(12)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .overlay {
                if let failure = model.searchFailure {
                    ContentUnavailableView("Chat Could Not Be Searched", systemImage: "magnifyingglass", description: Text(verbatim: failure))
                } else if model.found != nil, hits.isEmpty {
                    ContentUnavailableView.search(text: model.search.trimmed)
                }
            }
        }
        .foregroundStyle(Brand.text)
        .background(Brand.paper.ignoresSafeArea())
        .navigationTitle("Search")
        .navigationSubtitle("")
    }
}

extension ChatSearchPane {
    /// What a group of hits is under: its conversation, as the sidebar names it.
    private func place(_ conversation: String?) -> String {
        guard let entry = conversation.flatMap({ model.entries[$0] }) else { return String(localized: "Elsewhere") }
        return entry.isDirect ? model.title(of: entry) : "#" + model.title(of: entry)
    }
}

private struct ChatHitRow: View {
    @Environment(ChatModel.self) private var model
    let hit: ChatRules.Hit
    @State private var hovered = false

    /// The words round what matched, with what matched marked.
    private var snippet: Text {
        hit.snippet.reduce(Text(verbatim: "")) { text, part in
            text + (part.highlighted ? Text(verbatim: part.text).bold().foregroundStyle(Brand.tint) : Text(verbatim: part.text))
        }
    }

    var body: some View {
        let name = model.name(of: hit.createdBy)
        Button {
            model.go(to: hit)
        } label: {
            HStack(alignment: .top, spacing: 10) {
                Avatar(id: hit.createdBy, name: name, size: 28)
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(verbatim: name).font(.system(size: 13, weight: .semibold))
                        Text(verbatim: MailWords.short(hit.modifiedAt)).font(.system(size: 11.5)).foregroundStyle(.secondary)
                    }
                    snippet
                        .font(.system(size: 13.5))
                        .lineLimit(2)
                        .multilineTextAlignment(.leading)
                }
                Spacer(minLength: 0)
            }
            .padding(8)
            .rowHighlight(selected: false, hovered: hovered)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovered = $0 }
    }
}
#endif
