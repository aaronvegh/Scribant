#if os(iOS)
import SwiftUI

// MARK: Kept for later

/// Every message one has saved or asked to be reminded of, across Chat: reminders first,
/// soonest first, then what is saved, newest first. Choosing one shows it where it was said.
struct PhoneSaved: View {
    @Environment(ChatModel.self) private var model
    @Environment(\.phoneLayout) private var layout

    var body: some View {
        List {
            if !model.saved.reminders.isEmpty {
                Section("Reminders") {
                    ForEach(model.saved.reminders) { row($0) }
                }
            }
            if !model.saved.saved.isEmpty {
                Section("Saved") {
                    ForEach(model.saved.saved) { row($0) }
                }
            }
        }
        .listStyle(.insetGrouped)
        .scrollContentBackground(.hidden)
        .background(Brand.paper.ignoresSafeArea())
        .overlay {
            if model.saved.reminders.isEmpty, model.saved.saved.isEmpty {
                ContentUnavailableView("Nothing Saved", systemImage: "bookmark", description: Text("Save a message, or ask to be reminded of it, from its menu."))
            }
        }
        .navigationTitle("Saved")
        .toolbarTitleDisplayMode(.inline)
        .toolbarVisibility(.hidden, for: .tabBar)
        .toolbar {
            ToolbarItem(placement: .principal) {
                PhoneHeading(title: String(localized: "Saved"), subtitle: ChatRules.savedSummary(model.saved))
            }
            if layout.sidebar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Close Saved", systemImage: "xmark") { model.closeSaved() }
                }
            }
        }
    }

    private func row(_ kept: KeptMessage) -> some View {
        PhoneKeptRow(kept: kept, place: model.place(of: kept), showsReminder: true) { model.go(to: kept) }
            .listRowBackground(Brand.paperShade)
            .swipeActions(edge: .trailing) {
                if kept.message.saved {
                    Button("Remove from Saved", systemImage: "bookmark.slash") { model.toggleSaved(kept.message) }
                        .tint(Brand.red)
                }
                if kept.message.reminder != nil {
                    Button("Remove Reminder", systemImage: "bell.slash") { model.remind(kept.id, at: nil) }
                        .tint(Brand.gold)
                }
            }
            .contextMenu {
                Button("Go to Message", systemImage: "arrow.right.circle") { model.go(to: kept) }
                Divider()
                Button(kept.message.saved ? "Remove from Saved" : "Save for Later", systemImage: kept.message.saved ? "bookmark.slash" : "bookmark") {
                    model.toggleSaved(kept.message)
                }
                PhoneRemindMenu(message: kept.id, reminded: kept.message.reminder != nil)
                    .environment(model)
            }
    }
}

/// What is pinned in the open conversation, newest first. Choosing one shows it where it was
/// said.
struct PhonePinned: View {
    @Environment(ChatModel.self) private var model
    @Environment(\.phoneLayout) private var layout
    let entry: Entry

    private var title: String {
        entry.isDirect ? model.title(of: entry) : "#" + model.title(of: entry)
    }

    var body: some View {
        List {
            ForEach(model.pins) { kept in
                PhoneKeptRow(kept: kept, place: nil) { model.show(pinned: kept) }
                    .listRowBackground(Brand.paperShade)
                    .swipeActions(edge: .trailing) {
                        Button("Unpin", systemImage: "pin.slash") { model.pin(kept.message) }
                            .tint(Brand.red)
                    }
                    .contextMenu {
                        Button("Go to Message", systemImage: "arrow.right.circle") { model.show(pinned: kept) }
                        Button("Unpin from Conversation", systemImage: "pin.slash") { model.pin(kept.message) }
                    }
            }
        }
        .listStyle(.insetGrouped)
        .scrollContentBackground(.hidden)
        .background(Brand.threadPaper.ignoresSafeArea())
        .overlay {
            if model.pins.isEmpty {
                ContentUnavailableView("Nothing Pinned", systemImage: "pin", description: Text("Pin a message from its menu to keep it at hand."))
            }
        }
        .navigationTitle("Pinned")
        .toolbarTitleDisplayMode(.inline)
        .toolbarVisibility(.hidden, for: .tabBar)
        .toolbar {
            ToolbarItem(placement: .principal) {
                PhoneHeading(title: String(localized: "Pinned"), subtitle: title)
            }
            if layout.sidebar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Close Pinned", systemImage: "xmark") { model.closePins() }
                }
            }
        }
    }
}

/// A message kept for later, in a list: who said it, where and when, and its first words.
private struct PhoneKeptRow: View {
    @Environment(ChatModel.self) private var model
    let kept: KeptMessage
    let place: String?
    var showsReminder = false
    let go: () -> Void

    var body: some View {
        let message = kept.message
        let name = model.name(of: message.author)
        Button(action: go) {
            HStack(alignment: .top, spacing: 12) {
                Avatar(id: message.author, name: name, size: 32)
                VStack(alignment: .leading, spacing: 3) {
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Text(verbatim: name).fontWeight(.semibold)
                        Text(verbatim: [place, MailWords.when(message.createdAt)].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · "))
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                    Text(verbatim: Block.plain(of: message.body))
                        .font(.subheadline)
                        .lineLimit(3)
                        .multilineTextAlignment(.leading)
                    if showsReminder, let reminder = message.reminder {
                        Label(ChatRules.reminder(reminder), systemImage: "bell.fill")
                            .labelStyle(TightLabel())
                            .font(.footnote.weight(.medium))
                            .foregroundStyle(Brand.tint)
                    }
                }
                Spacer(minLength: 0)
            }
            .foregroundStyle(Brand.text)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityHint("Shows the message where it was said")
    }
}

// MARK: Searching

/// Searching Chat: all of it, or the open conversation. What is found is grouped by where it
/// was said; choosing a message shows it there.
struct PhoneChatSearch: View {
    @Environment(ChatModel.self) private var model
    @State private var presented = true

    var body: some View {
        @Bindable var model = model
        let hits = model.found?.hits ?? []
        List {
            if let open = model.openedEntry {
                Picker("Where to search", selection: $model.scope) {
                    Text("All of Chat").tag(ChatRules.Scope.everywhere)
                    Text(verbatim: open.isDirect ? model.title(of: open) : "#" + model.title(of: open)).tag(ChatRules.Scope.conversation)
                }
                .pickerStyle(.segmented)
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets(top: 4, leading: 16, bottom: 4, trailing: 16))
            }
            if model.isSearching {
                ForEach(ChatRules.groups(of: hits) { model.entries[$0] != nil }, id: \.conversation) { group in
                    Section(place(group.conversation)) {
                        ForEach(group.hits) { hit in
                            PhoneHitRow(hit: hit)
                                .listRowBackground(Brand.paperShade)
                        }
                    }
                }
                if model.found?.next != nil {
                    Button("Show More") { model.moreFound() }
                        .frame(maxWidth: .infinity)
                        .listRowBackground(Color.clear)
                }
            }
        }
        .listStyle(.insetGrouped)
        .scrollContentBackground(.hidden)
        .scrollDismissesKeyboard(.immediately)
        .background(Brand.paper.ignoresSafeArea())
        .overlay {
            if let failure = model.searchFailure {
                ContentUnavailableView("Chat Could Not Be Searched", systemImage: "magnifyingglass", description: Text(verbatim: failure))
            } else if !model.isSearching {
                ContentUnavailableView("Search Chat", systemImage: "magnifyingglass", description: Text("Find messages by their words."))
            } else if model.found == nil {
                ProgressView()
            } else if hits.isEmpty {
                ContentUnavailableView.search(text: model.search.trimmed)
            }
        }
        .searchable(text: $model.search, isPresented: $presented, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search Chat")
        .navigationTitle("Search")
        .toolbarTitleDisplayMode(.inline)
        .toolbarVisibility(.hidden, for: .tabBar)
    }

    /// What a group of hits is under: its conversation, as the list names it.
    private func place(_ conversation: String?) -> String {
        guard let entry = conversation.flatMap({ model.entries[$0] }) else { return String(localized: "Elsewhere") }
        return entry.isDirect ? model.title(of: entry) : "#" + model.title(of: entry)
    }
}

private struct PhoneHitRow: View {
    @Environment(ChatModel.self) private var model
    let hit: ChatRules.Hit

    /// The words round what matched, with what matched marked.
    private var snippet: AttributedString {
        hit.snippet.reduce(into: AttributedString()) { text, part in
            var piece = AttributedString(part.text)
            if part.highlighted {
                piece.inlinePresentationIntent = .stronglyEmphasized
                piece.foregroundColor = Brand.tint
            }
            text += piece
        }
    }

    var body: some View {
        let name = model.name(of: hit.createdBy)
        Button {
            model.go(to: hit)
        } label: {
            HStack(alignment: .top, spacing: 12) {
                Avatar(id: hit.createdBy, name: name, size: 32)
                VStack(alignment: .leading, spacing: 3) {
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Text(verbatim: name).fontWeight(.semibold)
                        Text(verbatim: MailWords.short(hit.modifiedAt)).font(.footnote).foregroundStyle(.secondary)
                    }
                    Text(snippet)
                        .font(.subheadline)
                        .lineLimit(3)
                        .multilineTextAlignment(.leading)
                }
                Spacer(minLength: 0)
            }
            .foregroundStyle(Brand.text)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

// MARK: Choosing

/// Send Later… and Remind Me's Custom…: a day and a time, from now to a year ahead.
struct PhoneTimeSheet: View {
    @Environment(ChatModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let choice: ChatRules.TimeChoice
    @State private var time = ChatRules.laterTimes().first ?? .now

    private var sending: Bool {
        if case .sendLater = choice { return true }
        return false
    }

    var body: some View {
        let now = Date.now
        NavigationStack {
            Form {
                Section {
                    DatePicker("Day", selection: $time, in: now...ChatRules.furthest(from: now), displayedComponents: .date)
                        .datePickerStyle(.graphical)
                    DatePicker("Time", selection: $time, in: now...ChatRules.furthest(from: now), displayedComponents: .hourAndMinute)
                } footer: {
                    Text("Choose a time from now to a year ahead.")
                }
            }
            .scrollContentBackground(.hidden)
            .background(Brand.paper)
            .tint(Brand.tint)
            .navigationTitle(sending ? "Send Later" : "Remind Me")
            .toolbarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel", role: .cancel) { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(sending ? "Schedule" : "Remind Me") {
                        model.chose(time, for: choice)
                        dismiss()
                    }
                    .disabled(time <= .now)
                }
            }
        }
        .presentationDetents([.large])
        .onAppear {
            if case .sendLater(let target) = choice, let scheduled = model.scheduled[target] { time = scheduled }
        }
    }
}

/// Any emoji, to react with or to write: those used lately, then every emoji, found by name.
struct PhoneEmojiPicker: View {
    @Environment(\.dismiss) private var dismiss
    var title: LocalizedStringKey = "Add Reaction"
    let chosen: (String) -> Void
    @State private var search = ""
    @AppStorage("recentEmoji") private var recentlyUsed = ""

    private var recent: [String] {
        recentlyUsed.split(separator: " ").map(String.init)
    }

    var body: some View {
        let shown = EmojiCatalogue.matching(search)
        NavigationStack {
            ScrollView {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 44), spacing: 4)], alignment: .leading, spacing: 4) {
                    if search.isEmpty, !recent.isEmpty {
                        Section {
                            ForEach(recent, id: \.self) { cell($0, name: $0) }
                        } header: {
                            heading("Recently Used")
                        }
                    }
                    Section {
                        ForEach(shown) { cell($0.character, name: $0.name) }
                    } header: {
                        if search.isEmpty { heading("All Emoji") }
                    }
                }
                .padding(.horizontal, 12)
            }
            .overlay {
                if !search.isEmpty, shown.isEmpty {
                    ContentUnavailableView.search(text: search)
                }
            }
            .searchable(text: $search, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search Emoji")
            .navigationTitle(title)
            .toolbarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel", role: .cancel) { dismiss() }
                }
            }
        }
        .presentationDetents([.medium, .large])
    }

    private func heading(_ title: LocalizedStringKey) -> some View {
        Text(title)
            .font(.footnote.weight(.semibold))
            .foregroundStyle(.secondary)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.top, 8)
    }

    private func cell(_ emoji: String, name: String) -> some View {
        Button {
            recentlyUsed = EmojiCatalogue.used(emoji, recent: recent).joined(separator: " ")
            chosen(emoji)
        } label: {
            Text(verbatim: emoji).font(.system(size: 30)).frame(width: 44, height: 44)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(name)
    }
}
#endif
