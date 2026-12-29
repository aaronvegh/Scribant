#if os(iOS)
import SwiftUI

/// A result that is one thing to read is shown over Search's results, in the screens of the
/// app that shows it (decision 0153): a message, a mail, an issue, a document or a file. The
/// app lends Search its screens, and its own tab leaves them meanwhile; Back returns to the
/// results and leaves the app at its list. A place opens in its app's tab, and a space narrows
/// the search to what is in it.
struct PhoneLentScreens: ViewModifier {
    /// Search's stack, from the results on.
    @Binding var path: [SearchRoute]
    @Environment(PhoneApps.self) private var apps
    @Environment(ChatModel.self) private var chat
    @Environment(MailModel.self) private var mail
    @Environment(IssuesModel.self) private var issues
    @Environment(DocsModel.self) private var docs
    /// What a screen showed is closed once it has gone.
    @State private var leaving = Leaving()

    func body(content: Content) -> some View {
        content
            .navigationDestination(for: SearchRoute.self) { route in
                screen(route)
                    // A result's screens are those its app pushes in a stack, whatever the window.
                    .environment(\.horizontalSizeClass, .compact)
                    .environment(\.phoneLayout, .stack)
                    .leaves(leaving)
            }
            .onChange(of: chat.selection) { followChat() }
            .onChange(of: chat.threadRoot) { followChat() }
            .onChange(of: chat.detailsOpen) { followChat() }
            .onChange(of: chat.showingPins) { followChat() }
            // A message chosen among a conversation's found is shown where it was said.
            .onChange(of: chat.landed) { _, landed in
                guard apps.lent == .chat, landed != nil, path.contains(.chat(.search)) else { return }
                path.removeAll { $0 == .chat(.search) }
                followChat()
            }
            // What was shown was closed by its app, as a mail deleted or an issue gone.
            .onChange(of: mail.linked?.id) { _, linked in
                if linked == nil, apps.lent == .mail { path.removeAll { $0.app == .mail } }
            }
            .onChange(of: issues.thread?.id) { _, opened in
                if opened == nil, apps.lent == .issues { path.removeAll { $0.app == .issues } }
            }
            .onChange(of: path) {
                // What was open then: what is opened in the moment since is another.
                let was = Open(chat: ChatRoute.Open(chat), mail: mail.linked?.id, issue: issues.selection)
                leaving.close { went(back: path, from: was) }
            }
    }

    /// What the apps had open as the path changed.
    private struct Open {
        let chat: ChatRoute.Open
        let mail: String?
        let issue: String?
    }

    @ViewBuilder
    private func screen(_ route: SearchRoute) -> some View {
        switch route {
        case .results:
            PhoneSearchResults()
        case .chat(let shown):
            shown.screen(chat)
                .environment(\.pushChat, PushChat { route in
                    if !path.contains(.chat(route)) { path.append(.chat(route)) }
                })
        case .mail:
            if let linked = mail.linked {
                PhoneMailReader(thread: linked)
                    .id(linked.id)
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity).background(Brand.paper)
            }
        case .issues(let shown):
            shown.screen(issues)
        case .docs(let shown):
            shown.screen
                .environment(\.docsActions, docsActions)
        }
    }

    /// What Docs' screens ask, over the results: an item, a document or a text file is pushed
    /// there; a place, or an item shown where it is, opens in Docs.
    private var docsActions: DocsActions {
        DocsActions(show: { route in
            if case .place(let place) = route {
                apps.app = .docs
                docs.choose(place)
                return
            }
            if case .item(let id) = route { docs.selection = id }
            if path.last != .docs(route) { path.append(.docs(route)) }
        }, reveal: { item, folder in
            apps.app = .docs
            docs.reveal(item, in: folder)
        }, close: {
            if let last = path.last, last.app == .docs { path.removeLast() }
        })
    }

    /// The conversation's screens follow what Chat has open, as in Chat's own stack.
    private func followChat() {
        guard apps.lent == .chat else { return }
        leaving.settle()
        let shown = path.compactMap(\.chat)
        let wanted = ChatRoute.following(chat, conversation: true, thread: true, asides: true, searching: shown.contains(.search))
        guard wanted != shown else { return }
        path = path.filter { $0.app != .chat } + wanted.map(SearchRoute.chat)
    }

    /// The person went back: what is no longer shown is closed, once its screen has gone, and
    /// when nothing of the app's is shown, it has its screens back.
    private func went(back path: [SearchRoute], from was: Open) {
        guard let lent = apps.lent else { return }
        let left = path.filter { $0.app == lent }
        switch lent {
        case .chat:
            ChatRoute.close(chat, leaving: left.compactMap(\.chat), conversation: true, from: was.chat)
        case .mail:
            if left.isEmpty, mail.linked?.id == was.mail { mail.closeLinked() }
        case .issues:
            if left.isEmpty, issues.selection != nil, issues.selection == was.issue { issues.selection = nil }
        default:
            break
        }
        if left.isEmpty { apps.lent = nil }
    }
}

/// Opens what Search found (decision 0153).
struct SearchOpening {
    var org: Org?
    var apps: PhoneApps?
    var show = PhoneShow()

    @MainActor
    func open(_ hit: SearchRules.Hit) async {
        guard let org, let apps else { return }
        let search = org.search
        search.selected = hit.id
        search.remember()
        // A space narrows the search to what is in it (decision 0078).
        if hit.typeName == SearchRules.Types.space {
            search.query.within = hit.id
            return
        }
        guard case .leads(let destination) = await OrgOpener.seek(hit.id, core: org.core) else {
            // Shown as a link to it is, which says why it cannot be.
            show.object(hit.id)
            return
        }
        let shown: [SearchRoute]
        switch destination {
        case .conversation(let conversation):
            await org.start(.chat)
            lend(.chat, in: org, apps: apps)
            org.chat.closeSaved()
            org.chat.selection = conversation
            shown = [.chat(.conversation)]
        case .message(let message, let conversation, let thread):
            await org.start(.chat)
            lend(.chat, in: org, apps: apps)
            org.chat.closeSaved()
            org.chat.land(on: message, in: conversation, thread: thread)
            shown = ChatRoute.following(org.chat, conversation: true, thread: true, asides: true, searching: false).map(SearchRoute.chat)
        case .mail(let conversation, let mailbox):
            await org.start(.mail)
            lend(.mail, in: org, apps: apps)
            org.mail.show(conversation: conversation, in: mailbox)
            shown = [.mail(.linked)]
        case .issue(let issue):
            await org.start(.issues)
            lend(.issues, in: org, apps: apps)
            await org.issues.show(issue: issue)
            shown = [.issues(.issue)]
        case .document(let document):
            await org.start(.docs)
            lend(.docs, in: org, apps: apps)
            shown = [.docs(.document(document))]
        case .fileInDocs(let file, let folder):
            await org.start(.docs)
            lend(.docs, in: org, apps: apps)
            org.docs.reveal(file, in: folder)
            shown = [.docs(.item(file))]
        case .mailbox, .issueList, .folder, .file:
            // A place opens in its app's tab; a file elsewhere is looked at.
            show.object(hit.id)
            return
        }
        apps.searchPath = [.results] + shown
    }

    /// Search takes the app's screens: what it showed of another app goes back to that app,
    /// closed, as Back would close it.
    @MainActor
    private func lend(_ app: ScribantApp, in org: Org, apps: PhoneApps) {
        if let before = apps.lent, before != app {
            switch before {
            case .chat: ChatRoute.close(org.chat, leaving: [], conversation: true)
            case .mail: org.mail.closeLinked()
            case .issues: org.issues.selection = nil
            default: break
            }
        }
        apps.lent = app
    }
}

/// What Search shows, wherever it is: how it names the places a result is in, and what opens
/// one. Set for the window, so that Home's search and the iPad's Search share it.
struct PhoneSearchHost: ViewModifier {
    @Environment(Org.self) private var org
    @Environment(SearchModel.self) private var search
    @Environment(ChatModel.self) private var chat
    @Environment(PhoneApps.self) private var apps
    @Environment(\.phoneShow) private var show

    func body(content: Content) -> some View {
        content
            .environment(\.searchPlaces, SearchRules.Places(
                containers: Dictionary(search.containers.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first }),
                conversation: { [chat] id in chat.entries[id].map { (chat.title(of: $0), $0.isDirect) } }
            ))
            .environment(\.searchOpening, SearchOpening(org: org, apps: apps, show: show))
            .alert("Search Could Not Do That", isPresented: Binding(get: { search.failure != nil && search.found?.hits.isEmpty != true }, set: { if !$0 { search.failure = nil } })) {
                Button("OK", role: .cancel) {}
            } message: {
                Text(verbatim: search.failure ?? "")
            }
    }
}

extension EnvironmentValues {
    /// How Search names the places a result is in.
    @Entry var searchPlaces = SearchRules.Places()
    /// Opens what Search found.
    @Entry var searchOpening = SearchOpening()
}
#endif
