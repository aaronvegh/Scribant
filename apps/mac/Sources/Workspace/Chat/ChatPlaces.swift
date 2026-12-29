#if os(macOS)
import SwiftUI

// MARK: Around the composer

/// Above a message that is scheduled: when it goes, and changing it, sending it now, or not
/// sending it.
struct ScheduledStrip: View {
    @Environment(ChatModel.self) private var model
    let target: String
    let time: Date

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "clock").foregroundStyle(Brand.tint)
            Text(ChatRules.sends(time)).font(.system(size: 12.5, weight: .medium))
            Spacer()
            Button("Change…") { model.choosingTime = .sendLater(target: target) }
            Button("Send Now") { model.sendNow(target) }
            Button("Cancel") { model.cancelSchedule(target) }
                .help("Keep It as a Draft")
        }
        .buttonStyle(.borderless)
        .foregroundStyle(Brand.tint)
        .controlSize(.small)
        .font(.system(size: 12))
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(Brand.tint.opacity(0.1), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
    }
}

/// Who is writing here, under the messages.
struct TypingLine: View {
    @Environment(ChatModel.self) private var model

    var body: some View {
        if let line = model.typingLine {
            HStack(spacing: 6) {
                Image(systemName: "ellipsis.bubble").font(.system(size: 11))
                Text(verbatim: line)
            }
            .font(.system(size: 11.5))
            .foregroundStyle(.secondary)
            .frame(maxWidth: 720, alignment: .leading)
            .padding(.horizontal, 36)
            .padding(.bottom, -4)
            .accessibilityElement(children: .combine)
        }
    }
}

/// Where the composer would be, in a channel one is reading without having joined.
struct JoinBar: View {
    @Environment(ChatModel.self) private var model
    let entry: Entry
    let title: String

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: "number").font(.system(size: 16, weight: .semibold)).foregroundStyle(Brand.tint)
            VStack(alignment: .leading, spacing: 2) {
                Text("You’re reading \(title)").font(.system(size: 13.5, weight: .semibold))
                Text("Join it to post, and to have it in your list and hear of what’s new.")
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
            }
            Spacer()
            Button("Join Channel") { model.join(entry) }
                .buttonStyle(.borderedProminent)
                .tint(Brand.plum)
        }
        .padding(14)
        .glassEffect(.regular, in: .rect(cornerRadius: 20))
        .padding(.horizontal, 22)
        .padding(.top, 6)
        .padding(.bottom, 14)
    }
}

/// Where the composer would be, in an archived channel: nothing more is said in it.
struct ArchivedBar: View {
    @Environment(ChatModel.self) private var model
    let entry: Entry

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: "archivebox").font(.system(size: 15)).foregroundStyle(.secondary)
            Text("This channel is archived. It can be read, but nothing more is said in it.")
                .font(.system(size: 12.5))
                .foregroundStyle(.secondary)
            Spacer()
            if model.verbs.contains("edit") {
                Button("Unarchive") {
                    model.showDetails()
                }
                .help("Unarchive it from its details")
            }
        }
        .padding(14)
        .glassEffect(.regular, in: .rect(cornerRadius: 20))
        .padding(.horizontal, 22)
        .padding(.top, 6)
        .padding(.bottom, 14)
    }
}

/// Send Later… and Remind Me's Custom…: a day and a time, from now to a year ahead.
struct ChatTimeSheet: View {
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
        VStack(alignment: .leading, spacing: 12) {
            Text(sending ? "Send Later" : "Remind Me").font(.system(size: 17, weight: .bold, design: .serif))
            DatePicker("Day", selection: $time, in: now...ChatRules.furthest(from: now), displayedComponents: .date)
                .datePickerStyle(.graphical)
                .labelsHidden()
            HStack {
                Text("Time")
                DatePicker("Time", selection: $time, in: now...ChatRules.furthest(from: now), displayedComponents: .hourAndMinute)
                    .labelsHidden()
                    .fixedSize()
            }
            .font(.system(size: 13))
            Text("Choose a time from now to a year ahead.").font(.system(size: 11.5)).foregroundStyle(.secondary)
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button(sending ? "Schedule" : "Remind Me") {
                    model.chose(time, for: choice)
                    dismiss()
                }
                .buttonStyle(.borderedProminent)
                .tint(Brand.plum)
                .keyboardShortcut(.defaultAction)
                .disabled(time <= .now)
            }
        }
        .padding(20)
        .frame(width: 300)
        .foregroundStyle(Brand.text)
        .tint(Brand.tint)
        .onAppear {
            if case .sendLater(let target) = choice, let scheduled = model.scheduled[target] { time = scheduled }
        }
    }
}

// MARK: Kept for later

/// What is pinned in the open conversation, newest first, beside it as a thread is.
struct PinnedPane: View {
    @Environment(ChatModel.self) private var model
    let title: String

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                Text("Pinned in \(title)")
                    .font(.system(size: 15, weight: .semibold))
                    .padding(.horizontal, 14)
                    .padding(.top, 14)
                    .padding(.bottom, 8)
                    .accessibilityAddTraits(.isHeader)
                ForEach(model.pins) { kept in
                    if kept.id != model.pins.first?.id {
                        Brand.line.frame(height: 1).padding(.horizontal, 12)
                    }
                    KeptRow(kept: kept, size: 24, place: nil) { model.show(pinned: kept) }
                        .contextMenu {
                            Button("Unpin from Conversation") { model.pin(kept.message) }
                        }
                }
            }
            .padding(.horizontal, 4)
            .padding(.bottom, 12)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .overlay {
            if model.pins.isEmpty {
                ContentUnavailableView("Nothing Pinned", systemImage: "pin", description: Text("Pin a message from its menu to keep it at hand."))
            }
        }
        .foregroundStyle(Brand.text)
        .background(Brand.paperShade.ignoresSafeArea())
        .toolbar {
            ToolbarItem {
                Button {
                    model.closePins()
                } label: {
                    Label("Close Pinned", systemImage: "sidebar.trailing")
                }
            }
        }
    }
}

/// Every message one has saved or asked to be reminded of, across Chat: reminders first,
/// soonest first, then what is saved, newest first.
struct SavedPane: View {
    @Environment(ChatModel.self) private var model

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 4) {
                if !model.saved.reminders.isEmpty {
                    heading("Reminders")
                    ForEach(model.saved.reminders) { row($0) }
                }
                if !model.saved.saved.isEmpty {
                    heading("Saved")
                    ForEach(model.saved.saved) { row($0) }
                }
            }
            .padding(12)
            .frame(maxWidth: 760, alignment: .leading)
            .frame(maxWidth: .infinity)
        }
        .overlay {
            if model.saved.reminders.isEmpty, model.saved.saved.isEmpty {
                ContentUnavailableView("Nothing Saved", systemImage: "bookmark", description: Text("Save a message, or ask to be reminded of it, from its menu."))
            }
        }
        .foregroundStyle(Brand.text)
        .background(Brand.paper.ignoresSafeArea())
        .navigationTitle("Saved")
        .navigationSubtitle(ChatRules.savedSummary(model.saved))
    }

    private func heading(_ title: LocalizedStringKey) -> some View {
        Text(title)
            .textCase(.uppercase)
            .font(.system(size: 11, weight: .semibold))
            .tracking(0.7)
            .foregroundStyle(.secondary)
            .padding(.horizontal, 8)
            .padding(.top, 10)
            .accessibilityAddTraits(.isHeader)
    }

    private func row(_ kept: KeptMessage) -> some View {
        KeptRow(kept: kept, size: 28, place: model.place(of: kept), showsReminder: true) { model.go(to: kept) }
            .contextMenu {
                Button("Go to Message") { model.go(to: kept) }
                Divider()
                Button(kept.message.saved ? "Remove from Saved" : "Save for Later") { model.toggleSaved(kept.message) }
                Menu("Remind Me") {
                    ForEach(ChatRules.reminderTimes(), id: \.self) { offered in
                        Button(offered.title) { model.remind(kept.id, at: offered.time) }
                    }
                    Divider()
                    Button("Custom…") { model.choosingTime = .remind(message: kept.id) }
                }
                if kept.message.reminder != nil {
                    Button("Remove Reminder") { model.remind(kept.id, at: nil) }
                }
            }
    }
}

/// A message kept for later, in a list: who said it, where and when, and its first words.
private struct KeptRow: View {
    @Environment(ChatModel.self) private var model
    let kept: KeptMessage
    let size: CGFloat
    let place: String?
    var showsReminder = false
    let go: () -> Void
    @State private var hovered = false

    var body: some View {
        let message = kept.message
        let name = model.name(of: message.author)
        Button(action: go) {
            HStack(alignment: .top, spacing: 10) {
                Avatar(id: message.author, name: name, size: size)
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(verbatim: name).font(.system(size: 13, weight: .semibold))
                        Text(verbatim: [place, MailWords.when(message.createdAt)].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · "))
                            .font(.system(size: 11.5))
                            .foregroundStyle(.secondary)
                    }
                    Text(verbatim: Block.plain(of: message.body))
                        .font(.system(size: 13.5))
                        .lineLimit(showsReminder ? 2 : 3)
                        .multilineTextAlignment(.leading)
                    if showsReminder, let reminder = message.reminder {
                        Label(ChatRules.reminder(reminder), systemImage: "bell.fill")
                            .labelStyle(TightLabel())
                            .font(.system(size: 11.5, weight: .medium))
                            .foregroundStyle(Brand.tint)
                            .padding(.top, 1)
                    }
                }
                Spacer(minLength: 0)
            }
            .padding(8)
            .background(Brand.tint.opacity(hovered ? 0.1 : 0), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovered = $0 }
        .accessibilityHint("Shows the message where it was said")
    }
}
#endif
