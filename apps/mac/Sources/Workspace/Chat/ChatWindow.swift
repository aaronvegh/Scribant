#if os(macOS)
import QuickLook
import SwiftUI

/// Chat's window: the sidebar, the conversation that is open, and a thread beside it.
struct ChatWindow: View {
    @Environment(ChatModel.self) private var model
    @SceneStorage("conversation") private var remembered: String?

    var body: some View {
        @Bindable var model = model
        NavigationSplitView {
            Sidebar()
                .navigationSplitViewColumnWidth(min: 220, ideal: 264, max: 340)
        } detail: {
            if let failure = model.failure {
                ContentUnavailableView("Chat Could Not Be Shown", systemImage: "exclamationmark.triangle", description: Text(failure))
            } else if model.isSearching {
                ChatSearchPane()
            } else if model.showingSaved {
                SavedPane()
            } else if let entry = model.openedEntry {
                TranscriptPane(entry: entry)
            } else {
                ContentUnavailableView("No Conversation Selected", systemImage: "bubble.left.and.bubble.right")
            }
        }
        .tint(Brand.tint)
        .searchable(text: $model.search, placement: .toolbar, prompt: "Search Chat")
        .focusedSceneValue(\.inChat, true)
        .sheet(isPresented: $model.startingConversation) { NewConversationSheet() }
        .sheet(isPresented: $model.makingChannel) { NewChannelSheet() }
        .sheet(item: $model.choosingTime) { ChatTimeSheet(choice: $0) }
        .confirmationDialog("Leave this private channel?", isPresented: Binding(get: { model.leaving != nil }, set: { if !$0 { model.leaving = nil } })) {
            Button("Leave Channel", role: .destructive) {
                if let leaving = model.leaving { model.leave(leaving, asked: true) }
            }
            Button("Cancel", role: .cancel) { model.leaving = nil }
        } message: {
            Text("You can come back only if someone in it adds you again.")
        }
        .alert("Chat Could Not Do That", isPresented: Binding(get: { model.trouble != nil }, set: { if !$0 { model.trouble = nil } })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(verbatim: model.trouble ?? "")
        }
        .confirmationDialog("Delete this message?", isPresented: Binding(get: { model.deleting != nil }, set: { if !$0 { model.deleting = nil } })) {
            Button("Delete Message", role: .destructive) { model.deleteAsked() }
            Button("Cancel", role: .cancel) { model.deleting = nil }
        } message: {
            Text("It is taken out of the conversation for everyone.")
        }
        .quickLookPreview($model.looking)
        .inspector(isPresented: $model.sideOpen) {
            Group {
                if model.detailsOpen, let entry = model.openedEntry {
                    DetailsPane(entry: entry)
                } else if model.showingPins, let entry = model.openedEntry {
                    PinnedPane(title: entry.isDirect ? model.title(of: entry) : "#" + model.title(of: entry))
                } else {
                    ThreadPane()
                }
            }
            .inspectorColumnWidth(min: 300, ideal: 340, max: 480)
        }
        .onChange(of: model.selection) { _, id in
            model.closeSaved()
            model.open(id, asked: model.opening != id)
            model.opening = nil
            remembered = id
        }
        .onChange(of: model.loaded) { openChosen() }
        .onAppear { openChosen() }
    }

    /// Once Chat is read, a conversation chosen before the window was there is opened: one
    /// asked for from Home, or the one that was open last, or the first channel.
    private func openChosen() {
        guard model.loaded else { return }
        if let chosen = model.selection {
            if model.opened != chosen { model.open(chosen, asked: false) }
            return
        }
        let first = model.list.spaces.flatMap(\.channels).first { $0.joined }?.id
        model.opening = remembered.flatMap { model.entries[$0]?.id } ?? first
        model.selection = model.opening
    }
}

struct ChatCommands: Commands {
    /// The org of the window in front.
    @FocusedValue(\.org) private var org
    @AppStorage("textSize") private var textSize = 15.0
    @AppStorage(SidebarColours.sharedKey) private var sharedColour = SidebarColour.plum
    @AppStorage(SidebarColours.key) private var colours = SidebarColours()
    @AppStorage("showTimings") private var showTimings = false
    @FocusedValue(\.inChat) private var inChat

    var body: some Commands {
        CommandGroup(after: .newItem) {
            Button("New Channel…") { org?.chat.makingChannel = true }
                .disabled(inChat != true || org?.chat.loaded != true)
        }
        CommandGroup(after: .toolbar) {
            Button("Bigger") { textSize = min(textSize + 1, 22) }
                .keyboardShortcut("+", modifiers: .command)
            Button("Smaller") { textSize = max(textSize - 1, 12) }
                .keyboardShortcut("-", modifiers: .command)
            Button("Actual Size") { textSize = 15 }
                .keyboardShortcut("0", modifiers: .command)
            Divider()
            // The colour of the front window's org.
            Picker("Sidebar Colour", selection: Binding(
                get: { org.flatMap { colours[$0.id] } ?? sharedColour },
                set: { colour in
                    if let org { colours[org.id] = colour } else { sharedColour = colour }
                }
            )) {
                ForEach(SidebarColour.allCases) { Text($0.title).tag($0) }
            }
            Toggle("Show Timings", isOn: $showTimings)
            Divider()
        }
    }
}

extension FocusedValues {
    /// The window in front is Chat's.
    @Entry var inChat: Bool?
}
#endif
