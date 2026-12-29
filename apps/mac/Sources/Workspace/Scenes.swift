#if os(macOS)
import SwiftUI

/// The app's windows: one for each of its apps (decision 0174), Home, Chat, Mail, Docs, Issues,
/// Search and Admin, with Go To over them, for each org this Mac is in (spec 9.4). They share one
/// session: the core, and the orgs. The Go menu opens each org's.
public struct WorkspaceScenes: Scene {
    @State private var session: Session

    /// `updater` is what updates the app, in a published build (spec 9.5).
    public init(updater: (any UpdateEngine)? = nil) {
        _session = State(initialValue: Session(updates: UpdatesModel(engine: updater)))
    }

    public var body: some Scene {
        WindowGroup("Home", id: ScribantApp.home.rawValue, for: String.self) { $org in
            // Home opens what it lists in the other apps' windows.
            AppWindow(org: $org, uses: [.home, .chat, .issues, .docs]) { HomeWindow() }
                .modifier(OpensAskedWindow())
                .environment(session)
        }
        .defaultSize(width: 940, height: 820)
        .commands {
            NewItemCommands()
            MailCommands()
            IssueCommands()
            ChatCommands()
            GoCommands(session: session)
        }

        WindowGroup("Chat", id: ScribantApp.chat.rawValue, for: String.self) { $org in
            AppWindow(org: $org, uses: [.chat]) { ChatWindow() }
                .modifier(OpensAskedWindow())
                .environment(session)
        }
        .defaultSize(width: 1120, height: 740)

        WindowGroup("Mail", id: ScribantApp.mail.rawValue, for: String.self) { $org in
            AppWindow(org: $org, uses: [.mail, .issues]) { MailWindow() }
                .focusedSceneValue(\.inMail, true)
                .modifier(OpensAskedWindow())
                .environment(session)
        }
        .defaultSize(width: 1240, height: 780)

        // A conversation in a window of its own.
        WindowGroup("Conversation", id: "mail-message", for: MailMessageRef.self) { $ref in
            if let ref {
                ItemWindow(org: ref.account, uses: [.mail, .issues]) { MailMessageWindow(ref: ref) }
                    .focusedSceneValue(\.inMail, true)
                    .environment(session)
            } else {
                ClosesItself()
            }
        }
        .defaultSize(width: 780, height: 720)

        // Mail being written, a window for each draft.
        WindowGroup("New Message", id: MailWriter.window, for: OrgItem.self) { $draft in
            if let draft {
                ItemWindow(org: draft.org, uses: [.mail, .issues]) { MailComposeWindow(draft: draft.id) }
                    .focusedSceneValue(\.inMail, true)
                    .environment(session)
            } else {
                ClosesItself()
            }
        }
        .defaultSize(width: 700, height: 640)

        WindowGroup("Docs", id: ScribantApp.docs.rawValue, for: String.self) { $org in
            AppWindow(org: $org, uses: [.docs]) { DocsBrowser() }
                .focusedSceneValue(\.inDocs, true)
                .modifier(OpensAskedWindow())
                .environment(session)
        }
        .defaultSize(width: 1180, height: 760)

        // A document, in a window of its own.
        WindowGroup("Document", id: DocumentOpener.window, for: OrgItem.self) { $document in
            if let document {
                ItemWindow(org: document.org, uses: [.docs]) { DocumentWindow(document: document.id) }
                    .environment(session)
            } else {
                ClosesItself()
            }
        }
        .defaultSize(width: 980, height: 800)

        // A text or Markdown file, changed in a window of its own.
        WindowGroup("Text File", id: DocumentOpener.textWindow, for: OrgItem.self) { $file in
            if let file {
                ItemWindow(org: file.org, uses: [.docs]) { TextFileWindow(file: file.id) }
                    .environment(session)
            } else {
                ClosesItself()
            }
        }
        .defaultSize(width: 900, height: 760)

        WindowGroup("Issues", id: ScribantApp.issues.rawValue, for: String.self) { $org in
            AppWindow(org: $org, uses: [.issues, .mail]) { IssuesWindow() }
                .focusedSceneValue(\.inIssues, true)
                .modifier(OpensAskedWindow())
                .environment(session)
        }
        .defaultSize(width: 1280, height: 780)

        // An issue being written, a window for each.
        WindowGroup("New Issue", id: IssueWriter.window, for: IssueWriteRef.self) { $ref in
            if let ref {
                ItemWindow(org: ref.account, uses: [.issues, .mail]) { IssueWriteWindow(ref: ref) }
                    .focusedSceneValue(\.inIssues, true)
                    .environment(session)
            } else {
                ClosesItself()
            }
        }
        .defaultSize(width: 660, height: 580)
        // What is written in one is not kept if the app quits, so none comes back empty.
        .restorationBehavior(.disabled)

        // Search across every app, a window of its own (decision 0179).
        WindowGroup("Search", id: ScribantApp.search.rawValue, for: String.self) { $org in
            AppWindow(org: $org, uses: [.search, .chat]) { SearchWindow() }
                .environment(session)
        }
        .defaultSize(width: 1120, height: 720)

        // The org's admin console (spec 10.1), for who holds an org role in it: the Go menu
        // offers it to nobody else, and the window shows nothing of it to them.
        WindowGroup("Admin", id: ScribantApp.admin.rawValue, for: String.self) { $org in
            AppWindow(org: $org, uses: [.admin]) { AdminWindow() }
                .environment(session)
        }
        .defaultSize(width: 1280, height: 800)

        // Go To, over the window in front, as Spotlight is, for the org in front.
        WindowGroup("Go To", id: GoToModel.window, for: String.self) { $org in
            if let org {
                ItemWindow(org: org, uses: [.search, .chat]) { GoToPanel() }
                    .environment(session)
            } else {
                ClosesItself()
            }
        }
        .windowStyle(.plain)
        .windowLevel(.floating)
        .windowResizability(.contentSize)
        .restorationBehavior(.disabled)
        .defaultWindowPlacement { _, _ in WindowPlacement(UnitPoint(x: 0.5, y: 0.25)) }
        .commandsRemoved()

        // One more org, joined in a window of its own.
        Window("Add Organisation", id: AddOrgWindow.window) {
            AddOrgWindow()
                .environment(session)
        }
        .defaultSize(width: 880, height: 620)
        .windowResizability(.contentSize)
        .restorationBehavior(.disabled)
        .commandsRemoved()

        // The app's settings, for every app, one org at a time.
        SwiftUI.Settings {
            SettingsWindow()
                .environment(session)
        }
    }
}

/// A developer names the app whose window to open as the app starts, with `SCRIBANT_OPEN`:
/// `mail`, say, or `settings`. Whichever window comes first opens it, for the org last in
/// front, once the orgs are known.
private struct OpensAskedWindow: ViewModifier {
    @Environment(Session.self) private var session
    @Environment(\.openWindow) private var openWindow
    @Environment(\.openSettings) private var openSettings
    private static var opened = false

    func body(content: Content) -> some View {
        content.task(id: session.state) {
            guard !Self.opened, session.state == .ready else { return }
            Self.opened = true
            if Settings.settingsAsked() {
                openSettings()
            } else if let asked = Settings.windowAsked(), let org = session.front {
                openWindow(id: asked, value: org.id)
            }
        }
    }
}

/// Docs' browser, which opens each document in a window of its own.
private struct DocsBrowser: View {
    @Environment(Org.self) private var org
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        let opener = DocumentOpener(openWindow: openWindow, org: org.id)
        DocsWindow(openDocument: opener.open, openTextFile: opener.openText)
    }
}
#endif
