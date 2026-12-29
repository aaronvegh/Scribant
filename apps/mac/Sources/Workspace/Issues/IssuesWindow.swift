#if os(macOS)
import SwiftUI

/// An issue to write in a window of its own: a new one for a list, or one that is there, to
/// change its title and its words.
struct IssueWriteRef: Hashable, Codable {
    /// The org's account.
    var account: String
    var list: String
    /// The issue being edited; nil for a new one.
    var issue: String?
    /// Where a new issue starts: the component or the milestone that was shown.
    var component: String?
    var milestone: String?
    /// Tells new issues' windows apart, so that several can be written at once.
    var token: UUID?
}

/// Issues' window: the list that is chosen, the place in it, and the issue that is open.
struct IssuesWindow: View {
    @Environment(IssuesModel.self) private var model
    @Environment(ChatModel.self) private var chat
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        @Bindable var model = model
        NavigationSplitView {
            IssuesSidebar(newList: { model.listSheet = .new }, editList: editList)
                .navigationSplitViewColumnWidth(min: 200, ideal: 230, max: 300)
        } detail: {
            if let failure = model.failure, !model.loaded {
                ContentUnavailableView("Issues Could Not Be Shown", systemImage: "exclamationmark.triangle", description: Text(verbatim: failure))
            } else if model.list == nil {
                start
            } else {
                HStack(spacing: 0) {
                    IssuesListPane()
                        .frame(minWidth: 340)
                    Rectangle().fill(Brand.line).frame(width: 1)
                    Group {
                        if let thread = model.thread {
                            IssueReader(thread: thread)
                                .id(thread.id)
                        } else {
                            ContentUnavailableView("No Issue Selected", systemImage: "ladybug")
                                .frame(maxWidth: .infinity, maxHeight: .infinity)
                                .background(Brand.paperShade.opacity(0.6))
                        }
                    }
                    .frame(width: 420)
                }
                .background(Brand.paper.ignoresSafeArea())
            }
        }
        .tint(Brand.tint)
        .navigationTitle(title)
        .toolbar { toolbar }
        .focusedSceneValue(\.issueThread, model.thread)
        .sheet(item: $model.listSheet) { sheet in
            IssueListSheet(editing: sheet.list)
        }
        .alert("Issues Could Not Do That", isPresented: Binding(get: { (model.failure ?? model.thread?.failure) != nil && model.loaded }, set: { shown in
            if !shown {
                model.failure = nil
                model.thread?.failure = nil
            }
        })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(verbatim: model.failure ?? model.thread?.failure ?? "")
        }
    }

    private var title: String {
        guard let list = model.list else { return String(localized: "Issues") }
        return "\(list.name) · \(IssueWords.title(of: model.place, in: list))"
    }

    private func editList() {
        if let list = model.list { model.listSheet = .edit(list) }
    }

    /// Before there is a list: what Issues is for, and a way to make one for whoever may.
    private var start: some View {
        ContentUnavailableView {
            Label("Track bugs and work to be done", systemImage: "ladybug")
        } description: {
            if !model.loaded {
                ProgressView()
            } else if model.canMakeList {
                Text("An issue list belongs to a space. Everyone in the space can see its issues and file them.")
            } else {
                Text("No issue lists yet. Someone who can make one in a space will set one up.")
            }
        } actions: {
            if model.loaded, model.canMakeList {
                Button("Make an Issue List…") { model.listSheet = .new }
                    .buttonStyle(.borderedProminent)
                    .tint(Brand.plum)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Brand.paper.ignoresSafeArea())
    }

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        @Bindable var model = model
        if model.list != nil {
            ToolbarItem {
                Picker("Show as", selection: $model.layout) {
                    // Named for VoiceOver, which otherwise reads the symbols' own names.
                    Label("List", systemImage: "list.bullet").accessibilityLabel("List").tag(IssuesModel.Layout.list)
                    Label("Board", systemImage: "rectangle.split.3x1").accessibilityLabel("Board").tag(IssuesModel.Layout.board)
                }
                .pickerStyle(.segmented)
                .help("Show as a List or a Board (⇧⌘B)")
            }
            ToolbarSpacer(.fixed)
            ToolbarItemGroup {
                let thread = model.thread
                if thread?.canReopen == true {
                    Button("Reopen", systemImage: "arrow.uturn.backward.circle") { thread?.reopen() }
                } else {
                    Button("Mark Fixed", systemImage: "checkmark.circle") { thread?.markFixed() }
                        .disabled(thread?.canMarkFixed != true)
                        .help("Mark Fixed (⇧⌘F)")
                }
                Menu("More", systemImage: "ellipsis.circle") {
                    Button("Assign to Me", systemImage: "person.crop.circle.badge.checkmark") { thread?.assignToMe() }
                        .disabled(thread?.canTake != true)
                    Button("Discuss in Chat", systemImage: "bubble.left.and.bubble.right") {
                        thread?.discuss(with: DiscussInChat(chat: chat, openWindow: openWindow))
                    }
                    .disabled(thread?.canDiscuss != true)
                    Button("Edit Issue…", systemImage: "pencil") {
                        if let thread { IssueWriter(model: model, openWindow: openWindow).edit(thread) }
                    }
                    .disabled(thread?.canEdit != true)
                }
                .accessibilityLabel("More")
                .disabled(thread?.issue == nil)
            }
            ToolbarSpacer(.fixed)
            ToolbarItem {
                Button("New Issue", systemImage: "plus") { IssueWriter(model: model, openWindow: openWindow).new() }
                    .help("New Issue (⌘N)")
            }
        }
    }
}

/// How Issues opens a window to write in.
struct IssueWriter {
    let model: IssuesModel
    let openWindow: OpenWindowAction

    static let window = "issue-write"

    /// A new issue for the list that is shown, starting in the component or the milestone
    /// that is shown.
    func new() {
        guard let list = model.listID, let account = model.account?.id else { return }
        var ref = IssueWriteRef(account: account, list: list, token: UUID())
        switch model.place {
        case .component(let name): ref.component = name
        case .milestone(let id): ref.milestone = id
        case .view: break
        }
        openWindow(id: Self.window, value: ref)
    }

    /// Changes an issue's title and its words.
    func edit(_ thread: IssueThread) {
        guard let issue = thread.issue, thread.canEdit, let account = model.account?.id else { return }
        openWindow(id: Self.window, value: IssueWriteRef(account: account, list: issue.list, issue: issue.id))
    }
}
#endif
