#if os(iOS)
import QuickLook
import SwiftUI

/// What is pushed over the list's places on the iPhone.
enum IssueRoute: Hashable {
    case list, issue

    /// Its screen, wherever it is pushed: in Issues' stack, or over Search's results.
    @MainActor @ViewBuilder
    func screen(_ model: IssuesModel) -> some View {
        switch self {
        case .list:
            PhoneIssueList()
        case .issue:
            if let thread = model.thread {
                PhoneIssuePage(thread: thread)
                    .id(thread.id)
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity).background(Brand.paper)
            }
        }
    }
}

/// An issue being written, in a sheet: a new one for a list, or one there to change.
struct IssueSheet: Identifiable, Hashable {
    let id = UUID()
    var list: String
    /// The issue being edited; nil for a new one.
    var issue: String?
    /// Where a new issue starts: the component or the milestone that was shown.
    var component: String?
    var milestone: String?
}

/// Opens an issue to be written, in a sheet over Issues.
struct PhoneIssueWriter {
    var model: IssuesModel?
    var show: (IssueSheet) -> Void = { _ in }

    /// A new issue for the list that is shown, starting in the component or the milestone
    /// that is shown.
    func new() {
        guard let model, let list = model.listID else { return }
        var sheet = IssueSheet(list: list)
        switch model.place {
        case .component(let name): sheet.component = name
        case .milestone(let id): sheet.milestone = id
        case .view: break
        }
        show(sheet)
    }

    /// Changes an issue's title, its words and its files.
    func edit(_ issue: IssueSummary) {
        show(IssueSheet(list: issue.list, issue: issue.id))
    }
}

/// Discusses an issue in Chat, and shows Chat.
struct DiscussIssue {
    var discuss: (ChatRules.Linked, [String]) -> Void = { _, _ in }

    func callAsFunction(_ discussion: (linked: ChatRules.Linked, people: [String])) {
        discuss(discussion.linked, discussion.people)
    }
}

extension EnvironmentValues {
    @Entry var issueWriter = PhoneIssueWriter()
    @Entry var discussIssue = DiscussIssue()
}

/// Issues on the iPhone and iPad (mocked in spikes/6-native-mac/iOS, approved by Aaron on
/// 2026-12-21). On the iPad, three columns as the Mac's window: the list's places, its issues
/// grouped by status, and the issue; or, as a board, the columns beside the places with the
/// issue in an inspector. On the iPhone, a stack: it opens at the list, with the places behind
/// it, and an issue is pushed over the list.
struct PhoneIssues: View {
    @Environment(IssuesModel.self) private var model
    @Environment(PhoneApps.self) private var apps
    @Environment(\.phoneLayout) private var layout
    /// What a stack has pushed over the places.
    @State private var stackPath: [IssueRoute] = []
    /// What the wide layout has pushed over the list.
    @State private var widePath: [IssueRoute] = []
    /// The layout the paths were last made right for.
    @State private var settled: PhoneLayout?
    /// What a screen showed is closed once it has gone.
    @State private var leaving = Leaving()

    /// What is pushed in the layout shown. Each layout's stack has a path of its own: a path
    /// changed as its stack is taken away, as when the iPhone Duo closes, stops the app.
    private var path: [IssueRoute] {
        get { layout == .stack ? stackPath : widePath }
        nonmutating set {
            if layout == .stack { stackPath = newValue } else { widePath = newValue }
        }
    }

    /// What a stack holds under an issue: the list, which the wide layout has as the column's
    /// own.
    private var under: [IssueRoute] { layout == .stack ? [.list] : [] }

    /// Search shows an issue over its results: the stack leaves it to Search.
    private var lent: Bool { apps.lent == .issues }

    var body: some View {
        Group {
            if let failure = model.failure, !model.loaded {
                ContentUnavailableView("Issues Could Not Be Shown", systemImage: "exclamationmark.triangle", description: Text(verbatim: failure))
                    .background(Brand.paper)
            } else {
                switch layout {
                case .stack: stack
                case .wide: wide
                case .columns:
                    if model.layout == .board, model.list != nil { board } else { split }
                }
            }
        }
        // In a stack, Issues opens at its list, with the places behind it.
        .onChange(of: model.listID, initial: true) { _, list in
            if list != nil, path.isEmpty, layout == .stack { path = [.list] }
        }
        // An issue chosen, filed or shown from elsewhere is pushed over the list.
        .onChange(of: model.thread?.id, initial: true) { _, opened in
            guard layout.pushes, !lent else { return }
            if opened != nil {
                if path.last != .issue { path = under + [.issue] }
            } else {
                path.removeAll { $0 == .issue }
            }
        }
        // Back from an issue, none is chosen: once its screen has gone.
        .onChange(of: path) {
            // The issue open then: one chosen in the moment since is another.
            let chosen = model.selection
            leaving.close {
                // Not as the layout changes: the new layout's path is made right for what is open.
                if !lent, !path.contains(.issue), layout.pushes, settled == layout, model.selection != nil, model.selection == chosen { model.selection = nil }
            }
        }
        // Lent to Search, the stack goes back to its list; given back, it shows what is open.
        .onChange(of: lent) { _, lent in
            guard layout.pushes else { return }
            if lent {
                path.removeAll { $0 == .issue }
            } else if model.thread != nil, path.last != .issue {
                path = under + [.issue]
            }
        }
        // The window's room changed, as the iPhone Duo opening or closing: what is open stays
        // open, shown as the new layout shows it.
        .onChange(of: layout) { settle() }
        // Between the tab bar and a sidebar the shell makes the app anew: it shows what is open.
        .onAppear { settle() }
    }

    /// What is pushed, for what Issues has open.
    private func settle() {
        defer { settled = layout }
        guard layout.pushes else { return }
        var wanted = model.listID == nil ? [] : under
        if !lent, model.thread != nil { wanted.append(.issue) }
        if path != wanted { path = wanted }
    }

    // MARK: The iPhone

    private var stack: some View {
        NavigationStack(path: $stackPath) {
            PhoneIssuePlaces(choose: { path = [.list] })
                .navigationDestination(for: IssueRoute.self) { route in
                    route.screen(model)
                        .leaves(leaving)
                }
        }
    }

    // MARK: The wide layout

    private var wide: some View {
        NavigationSplitView {
            PhoneIssuePlaces(choose: { path = [] })
                .modifier(WideSidebar())
        } detail: {
            NavigationStack(path: $widePath) {
                Group {
                    if model.list != nil {
                        PhoneIssueList()
                    } else {
                        PhoneIssuesStart()
                    }
                }
                .navigationDestination(for: IssueRoute.self) { route in
                    route.screen(model)
                        .leaves(leaving)
                }
            }
        }
        .navigationSplitViewStyle(.balanced)
    }

    // MARK: The columns

    private var places: some View {
        PhoneIssuePlaces(choose: {})
            .safeAreaInset(edge: .bottom, spacing: 0) { AppSwitcher() }
            .toolbar(removing: .sidebarToggle)
            .navigationSplitViewColumnWidth(min: 240, ideal: 280, max: 340)
    }

    private var split: some View {
        NavigationSplitView {
            places
        } content: {
            Group {
                if model.list != nil {
                    PhoneIssueList()
                } else {
                    Brand.paper
                }
            }
            .navigationSplitViewColumnWidth(min: 320, ideal: 380, max: 460)
        } detail: {
            NavigationStack {
                if model.list == nil {
                    PhoneIssuesStart()
                } else if let thread = model.thread {
                    PhoneIssuePage(thread: thread)
                        .id(thread.id)
                } else {
                    ContentUnavailableView("No Issue Selected", systemImage: "ladybug", description: Text("Choose an issue from the list."))
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .background(Brand.paper)
                }
            }
        }
        .navigationSplitViewStyle(.balanced)
    }

    /// The board beside the places, with the chosen issue in an inspector.
    private var board: some View {
        @Bindable var model = model
        return NavigationSplitView {
            places
        } detail: {
            NavigationStack {
                PhoneIssueBoard()
            }
            .inspector(isPresented: Binding(get: { model.selection != nil }, set: { if !$0 { model.selection = nil } })) {
                NavigationStack {
                    if let thread = model.thread {
                        PhoneIssuePage(thread: thread)
                            .id(thread.id)
                    } else {
                        ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity).background(Brand.paper)
                    }
                }
                .inspectorColumnWidth(min: 360, ideal: 420, max: 520)
            }
        }
    }
}

/// Issues' sheets and alerts, wherever its screens are shown: in Issues, or over Search's
/// results (decision 0153).
struct PhoneIssuesHost: ViewModifier {
    @Environment(IssuesModel.self) private var model
    @Environment(ChatModel.self) private var chat
    @Environment(PhoneApps.self) private var apps
    @State private var writing: IssueSheet?

    func body(content: Content) -> some View {
        @Bindable var model = model
        content
            .environment(\.issueWriter, PhoneIssueWriter(model: model) { writing = $0 })
            .environment(\.discussIssue, DiscussIssue { linked, people in
                chat.discuss(linked, with: people)
                apps.app = .chat
            })
            .sheet(item: $writing) { sheet in
                PhoneIssueWriting(sheet: sheet)
            }
            .sheet(item: $model.listSheet) { sheet in
                PhoneIssueListSheet(editing: sheet.list)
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
}

/// Before there is a list: what Issues is for, and a way to make one for whoever may.
struct PhoneIssuesStart: View {
    @Environment(IssuesModel.self) private var model

    var body: some View {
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
        .background(Brand.paper)
    }
}
#endif
