#if os(iOS)
import QuickLook
import SwiftUI

/// What is pushed over the mailboxes on the iPhone.
enum MailRoute: Hashable {
    /// The list, its conversation, and one opened from elsewhere over them.
    case list, conversation, linked
}

/// Mail being written, in a sheet: its draft, and a picker to open on it, when the person
/// began it to attach something.
struct MailSheet: Identifiable, Hashable {
    let draft: String
    var attaching: MailAttaching?
    var id: String { draft }
}

enum MailAttaching: Hashable {
    case photos, camera, files
}

/// Begins mail and opens it to be written, in a sheet over Mail.
struct PhoneMailWriter {
    var model: MailModel?
    var show: (MailSheet) -> Void = { _ in }

    /// New mail, to these people when it is begun for them.
    func new(to people: [String] = []) {
        guard let model else { return }
        Task {
            if let draft = await model.beginNew(to: people) { show(MailSheet(draft: draft)) }
        }
    }

    /// A reply to the conversation's newest mail, to its sender or to everyone on it, or a
    /// forward of it; to attach to, when `attaching` says how.
    func begin(_ kind: MailWriting.Kind, all: Bool = false, in thread: MailThread, attaching: MailAttaching? = nil) {
        guard let model else { return }
        Task {
            // What the reply box holds is gone on with, not begun again.
            if kind == .reply, !all, let draft = await thread.replyInFull() {
                show(MailSheet(draft: draft, attaching: attaching))
            } else if let draft = await model.begin(kind, all: all, in: thread) {
                show(MailSheet(draft: draft, attaching: attaching))
            }
        }
    }

    func edit(_ draft: String) {
        show(MailSheet(draft: draft))
    }
}

extension EnvironmentValues {
    @Entry var mailWriter = PhoneMailWriter()
    /// Deletes conversations: at once to the Trash, or for good once the person agrees.
    @Entry var mailDelete = MailDelete()
}

/// Mail on the iPhone and iPad (mocked in spikes/6-native-mac/iOS, approved by Aaron on
/// 2026-12-21). With room for them, three columns as the Mac's window: the mailboxes, the
/// list, and the conversation. In the wide layout, the mailboxes beside the list, and a
/// conversation pushed over the list (Aaron, 2026-12-22). In a compact width, a stack as
/// Apple's Mail: it opens at the list, with the mailboxes behind it, and a conversation is
/// pushed over the list.
struct PhoneMail: View {
    @Environment(MailModel.self) private var model
    @Environment(PhoneApps.self) private var apps
    @Environment(\.phoneLayout) private var layout
    @SceneStorage("mail.conversation") private var remembered: String?
    /// What a stack has pushed over the mailboxes.
    @State private var stackPath: [MailRoute] = []
    /// What the wide layout has pushed over the list.
    @State private var widePath: [MailRoute] = []
    /// The layout the paths were last made right for.
    @State private var settled: PhoneLayout?
    /// What a screen showed is closed once it has gone.
    @State private var leaving = Leaving()

    /// What is pushed in the layout shown. Each layout's stack has a path of its own: a path
    /// changed as its stack is taken away, as when the iPhone Duo closes, stops the app.
    private var path: [MailRoute] {
        get { layout == .stack ? stackPath : widePath }
        nonmutating set {
            if layout == .stack { stackPath = newValue } else { widePath = newValue }
        }
    }

    /// What a stack holds under a conversation: the list, which the wide layout has as the
    /// column's own.
    private var under: [MailRoute] { layout == .stack ? [.list] : [] }

    /// Search shows mail over its results: the stack leaves it to Search.
    private var lent: Bool { apps.lent == .mail }

    var body: some View {
        Group {
            if let failure = model.failure, !model.loaded {
                ContentUnavailableView("Mail Could Not Be Shown", systemImage: "exclamationmark.triangle", description: Text(verbatim: failure))
                    .background(Brand.paper)
            } else {
                switch layout {
                case .stack: stack
                case .wide: wide
                case .columns: split
                }
            }
        }
        .onChange(of: model.selection) {
            if model.listLoaded { remembered = model.selection.count == 1 ? model.selection.first : nil }
        }
        // Beside its list, the conversation open when Mail was last used is opened again.
        .onChange(of: model.listLoaded) {
            if model.listLoaded, layout == .columns, !lent { model.restore(remembered) }
        }
        // In a stack, Mail opens at its list, with the mailboxes behind it.
        .onChange(of: model.place, initial: true) { _, place in
            if place != nil, path.isEmpty, layout == .stack { path = [.list] }
        }
        // The open conversation left the list with none after it: back to the list.
        .onChange(of: model.opened) { _, opened in
            if opened == nil, layout.pushes { path.removeAll { $0 == .conversation } }
        }
        // Back from a conversation, none is chosen; back from one opened from elsewhere, it is
        // closed: once its screen has gone.
        .onChange(of: path) {
            // What was open then: a conversation opened in the moment since is another.
            let chosen = model.selection
            let linked = model.linked?.id
            leaving.close {
                // Not as the layout changes: the new layout's path is made right for what is open.
                guard !lent, layout.pushes, settled == layout else { return }
                if !path.contains(.conversation), !model.selection.isEmpty, model.selection == chosen { model.selection = [] }
                if !path.contains(.linked), model.linked != nil, model.linked?.id == linked { model.closeLinked() }
            }
        }
        // A conversation opened from elsewhere is pushed over the list.
        .onChange(of: model.linked?.id, initial: true) { _, linked in
            if linked != nil, !lent, layout.pushes, path.last != .linked { path = under + [.linked] }
        }
        // Lent to Search, the stack goes back to its list; given back, it shows what is open.
        .onChange(of: lent) { _, lent in
            guard layout.pushes else { return }
            if lent {
                path.removeAll { $0 == .linked }
            } else if model.linked != nil, path.last != .linked {
                path = under + [.linked]
            }
        }
        // The window's room changed, as the iPhone Duo opening or closing: what is open stays
        // open, shown as the new layout shows it.
        .onChange(of: layout) { settle() }
        // Between the tab bar and a sidebar the shell makes the app anew: it shows what is open.
        .onAppear { settle() }
    }

    /// What is pushed, for what Mail has open.
    private func settle() {
        defer { settled = layout }
        guard layout.pushes else { return }
        var wanted = model.place == nil ? [] : under
        if !lent {
            if model.linked != nil {
                wanted.append(.linked)
            } else if model.thread != nil {
                wanted.append(.conversation)
            }
        }
        if path != wanted { path = wanted }
    }

    // MARK: The iPhone

    private var stack: some View {
        NavigationStack(path: $stackPath) {
            PhoneMailboxes(choose: { path = [.list] })
                .navigationDestination(for: MailRoute.self) { screen($0) }
        }
    }

    private func screen(_ route: MailRoute) -> some View {
        Group {
            switch route {
            case .list:
                PhoneMailList(open: { path.append(.conversation) })
            case .conversation:
                if let thread = model.thread {
                    PhoneMailReader(thread: thread)
                        .id(thread.id)
                } else {
                    ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity).background(Brand.paper)
                }
            case .linked:
                if let linked = model.linked {
                    PhoneMailReader(thread: linked)
                        .id(linked.id)
                }
            }
        }
        .leaves(leaving)
    }

    // MARK: The wide layout

    private var wide: some View {
        NavigationSplitView {
            PhoneMailboxes(choose: { path = [] })
                .modifier(WideSidebar())
        } detail: {
            NavigationStack(path: $widePath) {
                PhoneMailList(open: { if path.last != .conversation { path = [.conversation] } })
                    .navigationDestination(for: MailRoute.self) { screen($0) }
            }
        }
        .navigationSplitViewStyle(.balanced)
    }

    // MARK: The columns

    private var split: some View {
        NavigationSplitView {
            PhoneMailboxes(choose: {})
                .safeAreaInset(edge: .bottom, spacing: 0) { AppSwitcher() }
                .toolbar(removing: .sidebarToggle)
                .navigationSplitViewColumnWidth(min: 240, ideal: 280, max: 340)
        } content: {
            PhoneMailList(open: {})
                .navigationSplitViewColumnWidth(min: 300, ideal: 360, max: 440)
        } detail: {
            NavigationStack {
                if let linked = model.linked {
                    PhoneMailReader(thread: linked)
                        .id(linked.id)
                } else if let thread = model.thread {
                    PhoneMailReader(thread: thread)
                        .id(thread.id)
                } else {
                    ContentUnavailableView(model.place == .drafts ? "No Draft Selected" : "No Conversation Selected", systemImage: model.place == .drafts ? "doc" : "envelope")
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .background(Brand.paper)
                }
            }
        }
        .navigationSplitViewStyle(.balanced)
    }
}

/// Mail's sheets and alerts, and what follows a conversation chosen, wherever its screens are
/// shown: in Mail, or over Search's results (decision 0153).
struct PhoneMailHost: ViewModifier {
    @Environment(MailModel.self) private var model
    @Environment(ChatModel.self) private var chat
    @Environment(PhoneApps.self) private var apps
    @State private var writing: MailSheet?
    @State private var confirmingDelete: [MailRow]?
    @State private var confirmingEmpty = false

    func body(content: Content) -> some View {
        @Bindable var model = model
        content
            .environment(\.mailWriter, PhoneMailWriter(model: model) { writing = $0 })
            .environment(\.mailDelete, MailDelete(delete: delete))
            .environment(\.discussMail, DiscussMail { linked, people in
                chat.discuss(linked, with: people)
                apps.app = .chat
            })
            .environment(\.emptyTrash, EmptyTrash { confirmingEmpty = true })
            .sheet(item: $writing) { sheet in
                PhoneMailWriting(sheet: sheet)
            }
            .quickLookPreview($model.looking)
            .onChange(of: model.selection) {
                model.selectionChanged()
                // One chosen in the list takes the place of one opened from elsewhere.
                if !model.selection.isEmpty { model.closeLinked() }
            }
            .alert("Mail Could Not Do That", isPresented: Binding(get: { (model.failure ?? model.thread?.failure ?? model.linked?.failure) != nil && model.loaded }, set: { shown in
                if !shown {
                    model.failure = nil
                    model.thread?.failure = nil
                    model.linked?.failure = nil
                }
            })) {
                Button("OK", role: .cancel) {}
            } message: {
                Text(verbatim: model.failure ?? model.thread?.failure ?? model.linked?.failure ?? "")
            }
            .confirmationDialog(deleteQuestion, isPresented: Binding(get: { confirmingDelete != nil }, set: { if !$0 { confirmingDelete = nil } }), titleVisibility: .visible) {
                Button(model.place == .quarantine ? "Delete" : "Delete Forever", role: .destructive) {
                    guard let rows = confirmingDelete else { return }
                    if model.place == .quarantine {
                        model.settle(held: rows, release: false)
                    } else {
                        model.delete(rows)
                    }
                }
            } message: {
                Text(model.place == .quarantine ? "Held mail is deleted for all its recipients in your team. This can’t be undone." : "This can’t be undone.")
            }
            .confirmationDialog("Delete everything in the Trash for good?", isPresented: $confirmingEmpty, titleVisibility: .visible) {
                Button("Empty Trash", role: .destructive) { model.emptyTrash() }
            } message: {
                Text("This can’t be undone.")
            }
    }

    private var deleteQuestion: String {
        let count = confirmingDelete?.count ?? 0
        if model.place == .quarantine {
            return count == 1 ? String(localized: "Delete this mail for everyone it was sent to?") : String(localized: "Delete these \(count) for everyone they were sent to?")
        }
        return count == 1 ? String(localized: "Delete this conversation for good?") : String(localized: "Delete \(count) conversations for good?")
    }

    /// Deletes conversations: at once to the Trash, or from it for good once the person agrees.
    private func delete(_ rows: [MailRow]) {
        guard !rows.isEmpty else { return }
        if model.folder == .trash || model.place == .quarantine {
            confirmingDelete = rows
        } else {
            model.delete(rows)
        }
    }
}

/// Discusses mail in Chat, and shows Chat.
struct DiscussMail {
    var discuss: (ChatRules.Linked, [String]) -> Void = { _, _ in }

    func callAsFunction(_ linked: ChatRules.Linked, _ people: [String]) {
        discuss(linked, people)
    }
}

struct MailDelete {
    var delete: ([MailRow]) -> Void = { _ in }

    func callAsFunction(_ rows: [MailRow]) {
        delete(rows)
    }
}

struct EmptyTrash {
    var empty: () -> Void = {}

    func callAsFunction() {
        empty()
    }
}

extension EnvironmentValues {
    @Entry var discussMail = DiscussMail()
    /// Empties the Trash, once the person agrees.
    @Entry var emptyTrash = EmptyTrash()
}
#endif
