import SwiftUI

/// Links to things in the org, as rich text writes them: `coldline:` and an object's id
/// (decision 0027). Following one opens the thing in the window of the app that shows it.
enum OrgLinks {
    /// The object a link names, if it names one. A mention's link names a person or a
    /// group, and leads nowhere.
    static func object(_ link: String) -> String? {
        let prefix = "coldline:"
        guard link.lowercased().hasPrefix(prefix) else { return nil }
        let rest = link.dropFirst(prefix.count)
        guard !rest.isEmpty, !rest.hasPrefix("/"), rest.allSatisfy({ $0.isHexDigit || $0 == "-" }) else { return nil }
        return String(rest)
    }

    /// What is known of an object on the way to it.
    struct Found: Equatable {
        let id: String
        /// As the model names its type: a stored name, which keeps the code's first name.
        let type: String
        let parent: String?
        /// A mail item's conversation, where its body names one.
        var conversation: String?
    }

    /// Where following a link leads.
    enum Destination: Equatable {
        case conversation(String)
        /// A message, in its conversation; a reply, in its thread too, by the message it
        /// replies to.
        case message(String, conversation: String, thread: String?)
        case mailbox(String)
        case mail(conversation: String, mailbox: String?)
        case issue(String)
        case issueList(String)
        case document(String)
        case folder(String)
        /// A file that is in one of Docs' places: shown there, chosen.
        case fileInDocs(String, folder: String)
        /// A file anywhere else, as one attached to a message: opened in its app.
        case file(String)
    }

    private static let conversations: Set<String> = ["coldline.chat.channel", "coldline.chat.direct"]
    private static let folders: Set<String> = ["coldline.files.folder", "coldline.docs.templates", "coldline.files.my_files"]
    /// The containers whose files Docs shows.
    private static let docsPlaces: Set<String> = folders.union(["coldline.space"])

    /// Where an object is shown, from the object and what it is in: `above` is its container,
    /// then that one's, as far as they were read.
    static func destination(of object: Found, above: [Found] = []) -> Destination? {
        switch object.type {
        case let type where conversations.contains(type):
            return .conversation(object.id)
        case "coldline.chat.message":
            // A message is shown where it was said, in its conversation; a reply, in its
            // thread too.
            guard let conversation = above.first(where: { conversations.contains($0.type) }) else { return nil }
            let thread = object.parent.flatMap { $0 == conversation.id ? nil : $0 }
            return .message(object.id, conversation: conversation.id, thread: thread)
        case "coldline.mail.mailbox":
            return .mailbox(object.id)
        case "coldline.mail.item":
            return .mail(conversation: object.conversation ?? object.id, mailbox: object.parent)
        case "coldline.issues.issue":
            return .issue(object.id)
        case "coldline.issues.comment":
            return object.parent.map { .issue($0) }
        case "coldline.issues.list":
            return .issueList(object.id)
        case "coldline.issues.milestone":
            return object.parent.map { .issueList($0) }
        case "coldline.docs.document":
            return .document(object.id)
        case let type where folders.contains(type):
            return .folder(object.id)
        case "coldline.space":
            return .folder(object.id)
        case "coldline.files.file":
            if let folder = above.first, folder.id == object.parent, docsPlaces.contains(folder.type) { return .fileInDocs(object.id, folder: folder.id) }
            return .file(object.id)
        default:
            return nil
        }
    }
}

/// Opens things in an org from anywhere in its windows: each in the org's window of the app
/// that shows it.
struct OrgOpener {
    let org: Org

    private struct Read: Decodable {
        struct Object: Decodable {
            struct Body: Decodable {
                let conversation: String?
            }
            let id: String
            let typeName: String
            let parent: String?
            let body: Body?
        }
        let value: Object?
    }

    private static func read(_ id: String, core: Core) async -> OrgLinks.Found? {
        let read: Read? = try? await core.request("read", ["query": ["kind": "object", "id": id]])
        return read?.value.map { OrgLinks.Found(id: $0.id, type: $0.typeName, parent: $0.parent, conversation: $0.body?.conversation) }
    }

    /// What became of looking for an object.
    enum Sought: Equatable {
        case leads(OrgLinks.Destination)
        /// It is not on the device, and the user may not have it.
        case missing
        /// It is here, and no window shows its kind.
        case nowhere
    }

    /// Where an object is shown. One the device does not hold is fetched first, when the user
    /// may see it.
    static func seek(_ id: String, core: Core) async -> Sought {
        var found = await read(id, core: core)
        if found == nil, (try? await core.request("reveal", ["object": id]) as Bool) == true {
            found = await read(id, core: core)
        }
        guard let found else { return .missing }
        // What it is in, and what that is in: enough to place a file, or a reply in a thread.
        var above: [OrgLinks.Found] = []
        var next = found.parent
        while let id = next, above.count < 2, let container = await read(id, core: core) {
            above.append(container)
            next = container.parent
        }
        return OrgLinks.destination(of: found, above: above).map(Sought.leads) ?? .nowhere
    }

    #if os(iOS)
    /// What an object leads to on the iPhone and iPad: the app where it is shown, a file to
    /// look at, or why it cannot be shown.
    enum Shown: Equatable {
        case app(ScribantApp)
        case file(URL)
        case not(String)
    }

    /// Opens an object by its id: a conversation or a message in Chat, a mailbox or mail in
    /// Mail, an issue or a list in Issues, a document, a folder or a file in Docs, and any
    /// other file to look at.
    func show(_ id: String) async -> Shown {
        let destination: OrgLinks.Destination
        switch await Self.seek(id, core: org.core) {
        case .leads(let found): destination = found
        case .missing:
            return .not(ThisDevice.says(
                mac: String(localized: "It is not on this Mac, or you can no longer see it."),
                pad: String(localized: "It is not on this iPad, or you can no longer see it."),
                phone: String(localized: "It is not on this iPhone, or you can no longer see it.")
            ))
        case .nowhere: return .not(String(localized: "There is nowhere to show that yet."))
        }
        switch destination {
        case .conversation(let conversation):
            await org.start(.chat)
            org.chat.closeSaved()
            org.chat.selection = conversation
            return .app(.chat)
        case .message(let message, let conversation, let thread):
            await org.start(.chat)
            org.chat.closeSaved()
            org.chat.land(on: message, in: conversation, thread: thread)
            return .app(.chat)
        case .mailbox(let mailbox):
            await org.start(.mail)
            org.mail.choose(.list(mailbox: mailbox, folder: .inbox))
            return .app(.mail)
        case .mail(let conversation, let mailbox):
            await org.start(.mail)
            org.mail.show(conversation: conversation, in: mailbox)
            return .app(.mail)
        case .issue(let issue):
            await org.start(.issues)
            await org.issues.show(issue: issue)
            return .app(.issues)
        case .issueList(let list):
            await org.start(.issues)
            org.issues.choose(list: list)
            return .app(.issues)
        case .document(let document):
            await org.start(.docs)
            org.docs.opening = document
            return .app(.docs)
        case .folder(let folder):
            await org.start(.docs)
            org.docs.choose(.folder(folder))
            return .app(.docs)
        case .fileInDocs(let file, let folder):
            await org.start(.docs)
            org.docs.reveal(file, in: folder)
            return .app(.docs)
        case .file(let file):
            do {
                return .file(try await Files(core: org.core).copy(file))
            } catch {
                return .not(error.said)
            }
        }
    }
    #endif

    #if os(macOS)
    /// Opens an object by its id. What it returns is why it could not be opened, if it could
    /// not.
    func open(_ id: String, openWindow: OpenWindowAction) async -> String? {
        let destination: OrgLinks.Destination
        switch await Self.seek(id, core: org.core) {
        case .leads(let found): destination = found
        case .missing: return String(localized: "It is not on this Mac, or you can no longer see it.")
        case .nowhere: return String(localized: "There is nowhere to show that yet.")
        }
        switch destination {
        case .conversation(let conversation):
            await org.start(.chat)
            org.chat.selection = conversation
            openWindow(.chat, of: org.id)
        case .message(let message, let conversation, let thread):
            await org.start(.chat)
            openWindow(.chat, of: org.id)
            org.chat.land(on: message, in: conversation, thread: thread)
        case .mailbox(let mailbox):
            await org.start(.mail)
            org.mail.choose(.list(mailbox: mailbox, folder: .inbox))
            openWindow(.mail, of: org.id)
        case .mail(let conversation, let mailbox):
            openWindow(id: "mail-message", value: MailMessageRef(account: org.id, conversation: conversation, mailbox: mailbox))
        case .issue(let issue):
            await org.start(.issues)
            openWindow(.issues, of: org.id)
            await org.issues.show(issue: issue)
        case .issueList(let list):
            await org.start(.issues)
            org.issues.choose(list: list)
            openWindow(.issues, of: org.id)
        case .document(let document):
            DocumentOpener(openWindow: openWindow, org: org.id).open(document)
        case .folder(let folder):
            await org.start(.docs)
            org.docs.choose(.folder(folder))
            openWindow(.docs, of: org.id)
        case .fileInDocs(let file, let folder):
            await org.start(.docs)
            org.docs.reveal(file, in: folder)
            openWindow(.docs, of: org.id)
        case .file(let file):
            do {
                try await Files(core: org.core).open(file)
            } catch {
                return error.said
            }
        }
        return nil
    }
    #endif
}

#if os(macOS)
extension EnvironmentValues {
    /// Opens a link to something in the org, where a view is handed a link as words and not
    /// as an address the system would open: a document's page.
    @Entry var openOrgLink: (String) -> Void = { _ in }
}

/// Makes the links in a window lead into the org: one that names an object opens it where it
/// is shown, and any other goes to the system as before.
struct OpensOrgLinks: ViewModifier {
    let opener: OrgOpener
    @Environment(\.openWindow) private var openWindow
    /// What could not be opened, said over the window that asked.
    @State private var trouble: String?

    func body(content: Content) -> some View {
        content
            .environment(\.openURL, OpenURLAction { url in
                guard let object = OrgLinks.object(url.absoluteString) else { return .systemAction }
                open(object)
                return .handled
            })
            .environment(\.openOrgLink) { link in
                if let object = OrgLinks.object(link) { open(object) }
            }
            // A click on an alert opens what it is about in the window that shows it.
            .task {
                opener.org.notifications.opensWith { object in
                    trouble = await opener.open(object, openWindow: openWindow)
                }
            }
            .alert("That Could Not Be Opened", isPresented: Binding(get: { trouble != nil }, set: { if !$0 { trouble = nil } })) {
                Button("OK", role: .cancel) {}
            } message: {
                Text(verbatim: trouble ?? "")
            }
    }

    private func open(_ object: String) {
        Task { trouble = await opener.open(object, openWindow: openWindow) }
    }
}
#endif
