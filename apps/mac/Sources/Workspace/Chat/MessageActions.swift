#if os(macOS)
import SwiftUI

/// On the message under the pointer, at its corner: three quick reactions, any emoji, reply in
/// thread, and the menu with the rest (decision 0058).
struct MessageToolbar: View {
    @Environment(ChatModel.self) private var model
    let message: Message
    let inThread: Bool
    @Binding var held: Bool
    @State private var choosingEmoji = false

    var body: some View {
        HStack(spacing: 2) {
            ForEach(["👍", "❤️", "😂"], id: \.self) { emoji in
                Button {
                    model.react(message, emoji)
                } label: {
                    Text(emoji).font(.system(size: 15)).frame(width: 28, height: 26).contentShape(Rectangle())
                }
                .help("React with \(emoji)")
                .accessibilityLabel("React with \(emoji)")
            }
            Brand.line.frame(width: 1, height: 16).padding(.horizontal, 2)
            Button {
                choosingEmoji = true
            } label: {
                symbol("face.smiling")
            }
            .help("Add Reaction")
            .accessibilityLabel("Add Reaction")
            .onChange(of: choosingEmoji) { held = choosingEmoji }
            .popover(isPresented: $choosingEmoji, arrowEdge: .bottom) {
                EmojiPicker { emoji in
                    choosingEmoji = false
                    model.react(message, emoji)
                }
            }
            if !inThread {
                Button {
                    model.openThread(message)
                } label: {
                    symbol("arrowshape.turn.up.left")
                }
                .help("Reply in Thread")
                .accessibilityLabel("Reply in Thread")
            }
            Menu {
                MessageMenu(message: message, inThread: inThread)
            } label: {
                symbol("ellipsis")
            }
            .menuStyle(.button)
            .menuIndicator(.hidden)
            .fixedSize()
            .help("More")
            .accessibilityLabel("More")
        }
        .buttonStyle(.plain)
        .padding(3)
        .background(Brand.paper, in: RoundedRectangle(cornerRadius: 9, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(Brand.line))
        .shadow(color: .black.opacity(0.1), radius: 6, y: 2)
    }

    private func symbol(_ name: String) -> some View {
        Image(systemName: name)
            .font(.system(size: 13))
            .foregroundStyle(.secondary)
            .frame(width: 28, height: 26)
            .contentShape(Rectangle())
    }
}

/// What can be done with a message: in its context menu, and in the toolbar's "…".
struct MessageMenu: View {
    @Environment(ChatModel.self) private var model
    let message: Message
    let inThread: Bool

    var body: some View {
        if message.notice == nil {
            if !inThread {
                Button("Reply in Thread") { model.openThread(message) }
            }
            Menu("React") {
                ForEach(["👍", "❤️", "😂", "🎉", "👀", "✅"], id: \.self) { emoji in
                    Button(emoji) { model.react(message, emoji) }
                }
            }
            Button("Copy Link") { model.copyLink(message) }
            if !message.pending {
                Divider()
                Button(message.pinned ? "Unpin from Conversation" : "Pin to Conversation") { model.pin(message) }
                Button(message.saved ? "Remove from Saved" : "Save for Later") { model.toggleSaved(message) }
                remindMenu
                if !inThread, model.conversation?.messages.first?.id != message.id {
                    Button("Mark Unread from Here") { model.markUnread(from: message) }
                }
            }
            if model.canEdit(message) || model.canDelete(message) {
                Divider()
                if model.canEdit(message) {
                    Button("Edit Message") { model.beginEdit(message) }
                }
                if model.canDelete(message) {
                    Button("Delete Message…", role: .destructive) { model.deleting = message }
                }
            }
        }
    }

    private var remindMenu: some View {
        Menu("Remind Me") {
            ForEach(ChatRules.reminderTimes(), id: \.self) { offered in
                Button(offered.title) { model.remind(message.id, at: offered.time) }
            }
            Divider()
            Button("Custom…") { model.choosingTime = .remind(message: message.id) }
            if message.reminder != nil {
                Divider()
                Button("Remove Reminder") { model.remind(message.id, at: nil) }
            }
        }
    }
}



/// Any emoji, to react with: those used lately, then every emoji, found by name.
struct EmojiPicker: View {
    let chosen: (String) -> Void
    @State private var search = ""
    @AppStorage("recentEmoji") private var recentlyUsed = ""

    private var recent: [String] {
        recentlyUsed.split(separator: " ").map(String.init)
    }

    private var shown: [EmojiCatalogue.Emoji] {
        EmojiCatalogue.matching(search)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            TextField("Search Emoji", text: $search)
                .textFieldStyle(.roundedBorder)
            ScrollView {
                LazyVGrid(columns: Array(repeating: GridItem(.fixed(30), spacing: 2), count: 9), alignment: .leading, spacing: 2) {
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
            }
            .frame(height: 260)
            if !search.isEmpty, shown.isEmpty {
                Text("No emoji found").font(.callout).foregroundStyle(.secondary)
            }
        }
        .padding(10)
        .frame(width: 300)
    }

    private func heading(_ title: LocalizedStringKey) -> some View {
        Text(title)
            .font(.system(size: 11, weight: .semibold))
            .foregroundStyle(.secondary)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.top, 4)
    }

    private func cell(_ emoji: String, name: String) -> some View {
        Button {
            recentlyUsed = EmojiCatalogue.used(emoji, recent: recent).joined(separator: " ")
            chosen(emoji)
        } label: {
            Text(emoji).font(.system(size: 20)).frame(width: 30, height: 30)
        }
        .buttonStyle(.plain)
        .help(name)
        .accessibilityLabel(name)
    }
}

#endif
