#if os(iOS)
import QuickLook
import SwiftUI

/// Chat on the iPhone and iPad (mocked in spikes/6-native-mac/iOS, approved by Aaron on
/// 2026-12-20). With room for its columns, a split view: the conversations beside the open
/// one, with a thread, what is pinned, or its details in the inspector. In the wide layout,
/// the conversations beside the open one: a thread is pushed over the conversation, the list
/// staying, and its details or what is pinned float over it in a popover (Aaron, 2026-12-22).
/// In a compact width, a stack: the conversations, then a conversation, then a thread, its
/// details or what is pinned.
struct PhoneChat: View {
    @Environment(ChatModel.self) private var model
    @Environment(PhoneApps.self) private var apps
    @Environment(\.phoneLayout) private var layout
    @SceneStorage("conversation") private var remembered: String?
    /// What a stack has pushed over the conversations.
    @State private var stackPath: [ChatRoute] = []
    /// What is pushed over the conversation beside the list: in the wide layout a thread, and
    /// in either its search.
    @State private var besidePath: [ChatRoute] = []
    /// The layout the paths were last made right for.
    @State private var settled: PhoneLayout?
    /// What a screen showed is closed once it has gone.
    @State private var leaving = Leaving()

    /// What is pushed in the layout shown. Each layout's stack has a path of its own: a path
    /// changed as its stack is taken away, as when the iPhone Duo closes, stops the app.
    private var path: [ChatRoute] {
        get { layout == .stack ? stackPath : besidePath }
        nonmutating set {
            if layout == .stack { stackPath = newValue } else { besidePath = newValue }
        }
    }
    /// The columns: the list folds away while a thread, the details or what is pinned is
    /// beside a conversation in a window too narrow for all three.
    @State private var columns = NavigationSplitViewVisibility.all
    @State private var width: CGFloat = 0

    /// Search shows a conversation of Chat's over its results: the stack leaves it to Search.
    private var lent: Bool { apps.lent == .chat }

    var body: some View {
        Group {
            if let failure = model.failure {
                ContentUnavailableView("Chat Could Not Be Shown", systemImage: "exclamationmark.triangle", description: Text(verbatim: failure))
                    .background(Brand.paper)
            } else {
                switch layout {
                case .stack: stack
                case .wide: wide
                case .columns: split
                }
            }
        }
        .environment(\.pushChat, PushChat { route in
            if !path.contains(route) { path.append(route) }
        })
        .onChange(of: model.selection) { _, id in
            if let id { remembered = id }
            follow()
        }
        .onChange(of: model.threadRoot) { follow() }
        .onChange(of: model.showingSaved) { follow() }
        .onChange(of: model.detailsOpen) { follow() }
        .onChange(of: model.showingPins) { follow() }
        .onChange(of: path) {
            let was = ChatRoute.Open(model)
            leaving.close { went(back: path, from: was) }
        }
        // A message chosen among those found is shown where it was said, and the search goes.
        .onChange(of: model.landed) { _, landed in
            guard !lent, landed != nil, path.contains(.search) else { return }
            path.removeAll { $0 == .search }
            follow()
        }
        // Lent to Search, the stack goes back to the list; given back, it shows what is open.
        .onChange(of: lent) { _, lent in
            if lent {
                if !path.isEmpty { path = [] }
            } else {
                follow()
            }
        }
        .onChange(of: model.loaded) { openChosen() }
        .onAppear {
            settled = layout
            openChosen()
        }
        // The window's room changed, as the iPhone Duo opening or closing: what is open stays
        // open, shown as the new layout shows it.
        .onChange(of: layout) {
            settled = layout
            openChosen()
            follow()
        }
    }

    // MARK: The iPhone

    private var stack: some View {
        NavigationStack(path: $stackPath) {
            PhoneConversations(detailed: true)
                .navigationDestination(for: ChatRoute.self) { route in
                    route.screen(model)
                        .leaves(leaving)
                }
        }
    }

    // MARK: The wide layout

    private var wide: some View {
        NavigationSplitView {
            PhoneConversations(detailed: false)
                .modifier(WideSidebar())
        } detail: {
            // One stack, whatever it shows: see `path`.
            NavigationStack(path: $besidePath) {
                beside(pushing: true)
                    .navigationDestination(for: ChatRoute.self) { route in
                        Group {
                            switch route {
                            case .thread: PhoneThread(beside: false)
                            case .search: PhoneChatSearch()
                            case .conversation, .saved, .details, .pinned: EmptyView()
                            }
                        }
                        .leaves(leaving)
                    }
            }
        }
        .navigationSplitViewStyle(.balanced)
    }

    /// What is beside the list: Saved, the open conversation, or that there is none.
    @ViewBuilder
    private func beside(pushing: Bool) -> some View {
        if model.showingSaved {
            PhoneSaved()
        } else if let entry = model.openedEntry {
            PhoneTranscript(entry: entry, beside: !pushing)
                .id(entry.id)
        } else if model.selection != nil {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity).background(Brand.paper)
        } else {
            ContentUnavailableView("No Conversation", systemImage: "bubble.left.and.bubble.right", description: Text("Choose a channel or a person."))
                .background(Brand.paper)
        }
    }

    // MARK: The columns

    private var split: some View {
        @Bindable var model = model
        return NavigationSplitView(columnVisibility: $columns) {
            PhoneConversations(detailed: false)
                .safeAreaInset(edge: .bottom, spacing: 0) { AppSwitcher() }
                .toolbar(removing: .sidebarToggle)
        } detail: {
            NavigationStack(path: $besidePath) {
                beside(pushing: false)
                    .navigationDestination(for: ChatRoute.self) { route in
                        if route == .search { PhoneChatSearch() }
                    }
            }
            .inspector(isPresented: $model.sideOpen) {
                Group {
                    if let entry = model.openedEntry {
                        if model.detailsOpen {
                            NavigationStack { PhoneDetails(entry: entry) }
                        } else if model.showingPins {
                            NavigationStack { PhonePinned(entry: entry) }
                        } else {
                            PhoneThread(beside: true)
                        }
                    }
                }
                .inspectorColumnWidth(min: 320, ideal: 380, max: 460)
            }
        }
        .navigationSplitViewStyle(.balanced)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .onChange(of: model.sideOpen) { fitColumns() }
        .onChange(of: width) { fitColumns() }
    }

    /// The list, a conversation of a readable width, and what is beside it: the list goes
    /// while all three do not fit, and comes back when what is beside it closes.
    private func fitColumns() {
        let fits = width >= Self.threeColumns
        let wanted: NavigationSplitViewVisibility = model.sideOpen && !fits ? .detailOnly : .all
        if columns != wanted { withAnimation { columns = wanted } }
    }

    /// The width that holds the list (320), a conversation (500) and what is beside it (380).
    private static let threeColumns: CGFloat = 1200

    // MARK: Following the model

    /// The stack shows what the model has open: a conversation chosen from a search, a
    /// notification or Saved is pushed, and a thread opened is pushed over it.
    private func follow() {
        guard !lent else { return }
        leaving.settle()
        let wanted = ChatRoute.following(model, conversation: layout == .stack, thread: layout.pushes, asides: layout == .stack, searching: path.contains(.search))
        if path != wanted { path = wanted }
    }

    /// The person went back: what is no longer on the stack is closed, once its screen has gone.
    private func went(back path: [ChatRoute], from was: ChatRoute.Open) {
        // Not as the layout changes: the new layout's path is made right for what is open.
        guard !lent, layout.pushes, settled == layout else { return }
        ChatRoute.close(model, leaving: path, conversation: layout == .stack, asides: layout == .stack, from: was)
    }

    /// Once Chat is read, a conversation chosen before the screen was there is opened: one a
    /// link or a notification asked for. Beside its list, the one open last is opened, or the
    /// first channel; a stack shows its list.
    private func openChosen() {
        guard model.loaded, !lent else { return }
        if let chosen = model.selection {
            if model.opened != chosen { model.open(chosen, asked: false) }
            model.followLevel(of: chosen)
            follow()
            return
        }
        guard layout.sidebar else { return }
        let first = model.list.spaces.flatMap(\.channels).first { $0.joined }?.id
        model.opening = remembered.flatMap { model.entries[$0]?.id } ?? first
        model.selection = model.opening
    }
}

/// What the iPhone's stack holds over the conversations.
enum ChatRoute: Hashable {
    case conversation, thread, details, pinned, saved, search

    /// What a stack shows of what the model has open: the conversation or Saved, when the
    /// stack holds them (`conversation`); its search; its thread, where a thread is pushed
    /// (`thread`); and its details or what is pinned, where those are pushed (`asides`) and
    /// not in a popover or an inspector.
    static func following(_ model: ChatModel, conversation: Bool, thread: Bool, asides: Bool, searching: Bool) -> [ChatRoute] {
        var wanted: [ChatRoute] = []
        if conversation {
            if model.showingSaved {
                wanted.append(.saved)
            } else if model.selection != nil {
                wanted.append(.conversation)
            }
        }
        if searching, !thread || (model.selection != nil && !model.showingSaved) { wanted.append(.search) }
        if model.selection != nil, !model.showingSaved {
            if thread, model.threadRoot != nil {
                wanted.append(.thread)
            } else if asides, model.detailsOpen {
                wanted.append(.details)
            } else if asides, model.showingPins {
                wanted.append(.pinned)
            }
        }
        return wanted
    }

    /// Closes what is no longer on a stack that pushes: the conversation, when the stack holds
    /// it, and what was over it; its details and what is pinned only where those are pushed.
    static func close(_ model: ChatModel, leaving path: [ChatRoute], conversation: Bool, asides: Bool = true, from was: Open? = nil) {
        if conversation, !path.contains(.conversation), !path.contains(.saved) {
            if model.selection != nil, was.map({ $0.selection == model.selection }) ?? true { model.selection = nil }
        }
        if !path.contains(.saved), model.showingSaved { model.closeSaved() }
        if !path.contains(.thread), model.threadRoot != nil, was.map({ $0.thread == model.threadRoot }) ?? true { model.closeThread() }
        if asides {
            if !path.contains(.details), model.detailsOpen { model.closeDetails() }
            if !path.contains(.pinned), model.showingPins { model.closePins() }
        }
        if !path.contains(.search), !model.search.isEmpty { model.search = "" }
    }

    /// The conversation and the thread the model had open as a path changed. What was open
    /// is closed a moment later, once its screen has gone (`Leaving`): a conversation or a
    /// thread opened in that moment is another, and stays open.
    struct Open {
        let selection: String?
        let thread: String?

        @MainActor
        init(_ model: ChatModel) {
            selection = model.selection
            thread = model.threadRoot
        }
    }

    /// A conversation's screens, wherever they are pushed: in Chat's stack, or over Search's
    /// results.
    @MainActor @ViewBuilder
    func screen(_ model: ChatModel) -> some View {
        switch self {
        case .conversation:
            if let entry = model.openedEntry ?? model.selection.flatMap({ model.entries[$0] }) {
                PhoneTranscript(entry: entry, beside: false)
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity).background(Brand.paper)
            }
        case .thread:
            PhoneThread(beside: false)
        case .details:
            if let entry = model.openedEntry { PhoneDetails(entry: entry) }
        case .pinned:
            if let entry = model.openedEntry { PhonePinned(entry: entry) }
        case .saved:
            PhoneSaved()
        case .search:
            PhoneChatSearch()
        }
    }
}

/// Chat's sheets and alerts, and what follows a conversation chosen, wherever it is shown: in
/// Chat, or over Search's results (decision 0153).
struct PhoneChatHost: ViewModifier {
    @Environment(ChatModel.self) private var model

    func body(content: Content) -> some View {
        @Bindable var model = model
        content
            .sheet(isPresented: $model.startingConversation) { PhoneNewConversation() }
            .sheet(isPresented: $model.makingChannel) { PhoneNewChannel() }
            .sheet(item: $model.choosingTime) { PhoneTimeSheet(choice: $0) }
            .confirmationDialog("Leave this private channel?", isPresented: Binding(get: { model.leaving != nil }, set: { if !$0 { model.leaving = nil } }), titleVisibility: .visible) {
                Button("Leave Channel", role: .destructive) {
                    if let leaving = model.leaving { model.leave(leaving, asked: true) }
                }
                Button("Cancel", role: .cancel) { model.leaving = nil }
            } message: {
                Text("You can come back only if someone in it adds you again.")
            }
            .confirmationDialog("Delete this message?", isPresented: Binding(get: { model.deleting != nil }, set: { if !$0 { model.deleting = nil } }), titleVisibility: .visible) {
                Button("Delete Message", role: .destructive) { model.deleteAsked() }
                Button("Cancel", role: .cancel) { model.deleting = nil }
            } message: {
                Text("It is taken out of the conversation for everyone.")
            }
            .alert("Chat Could Not Do That", isPresented: Binding(get: { model.trouble != nil }, set: { if !$0 { model.trouble = nil } })) {
                Button("OK", role: .cancel) {}
            } message: {
                Text(verbatim: model.trouble ?? "")
            }
            .quickLookPreview($model.looking)
            .onChange(of: model.selection) { _, id in
                model.open(id, asked: model.opening != id)
                model.opening = nil
                model.followLevel(of: id)
            }
    }
}

/// Pushes a route on Chat's stack, from a screen on it.
struct PushChat {
    var push: (ChatRoute) -> Void = { _ in }

    func callAsFunction(_ route: ChatRoute) {
        push(route)
    }
}

extension EnvironmentValues {
    @Entry var pushChat = PushChat()
}
#endif
