#if os(macOS)
import AppKit
#else
import UIKit
#endif
import Observation
import SwiftUI

/// Go To (⌘K, spec 8.6; decisions 0035, 0078): a panel over the window in front that finds a
/// place, a person or a saved search by name as it is typed, from what this Mac holds, then
/// what the server finds by its title; its last row searches everything.
@Observable
final class GoToModel {
    static let window = "go-to"

    var text = "" {
        didSet { if text != oldValue { changed() } }
    }

    /// What matches the words; nothing while they are asked for.
    private(set) var items: [GoToRules.Item] = []
    /// The row Return opens: one of the items, or past them, the search of everything.
    var chosen = 0
    var failure: String?

    private var core: Core?
    private var asking: Task<Void, Never>?

    var sections: [GoToRules.Section] { GoToRules.sections(items) }

    /// The items in the order they are shown.
    var rows: [GoToRules.Item] { sections.flatMap(\.items) }

    /// Whether the last row, the search of everything, is the one chosen.
    var everythingChosen: Bool { chosen >= rows.count }

    func use(_ core: Core?) {
        self.core = core
    }

    /// Starts again, empty, as each time the panel opens.
    func reset() {
        asking?.cancel()
        text = ""
        items = []
        chosen = 0
        failure = nil
    }

    private func changed() {
        asking?.cancel()
        failure = nil
        let asked = text
        guard !asked.trimmed.isEmpty, let core else {
            items = []
            chosen = 0
            return
        }
        asking = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(120))
            guard !Task.isCancelled else { return }
            do {
                let found: [GoToRules.Item] = try await core.request("switcher", ["text": asked])
                guard !Task.isCancelled, let self, self.text == asked else { return }
                self.items = found
                self.chosen = 0
            } catch {
                guard !Task.isCancelled, let self, self.text == asked else { return }
                self.items = []
                self.failure = error.said
            }
        }
    }

    /// Moves the chosen row up or down, the search of everything last.
    func move(by step: Int) {
        chosen = min(max(chosen + step, 0), rows.count)
    }
}

#if os(macOS)
/// The Go To panel.
struct GoToPanel: View {
    @Environment(Org.self) private var org
    @Environment(SearchModel.self) private var search
    @Environment(ChatModel.self) private var chat
    @Environment(\.openOrgLink) private var openOrgLink
    @Environment(\.openWindow) private var openWindow
    @Environment(\.dismiss) private var dismiss
    @Environment(\.controlActiveState) private var active
    @State private var model = GoToModel()
    @State private var wasKey = false
    @FocusState private var typing: Bool

    var body: some View {
        @Bindable var model = model
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Image(systemName: "arrow.forward.circle")
                    .font(.system(size: 20, weight: .medium))
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)
                TextField("Go to a channel, person, folder or document", text: $model.text)
                    .textFieldStyle(.plain)
                    .font(.system(size: 20))
                    .focused($typing)
                    .onSubmit { open(everything: NSEvent.modifierFlags.contains(.command)) }
                    .onKeyPress(.downArrow) {
                        model.move(by: 1)
                        return .handled
                    }
                    .onKeyPress(.upArrow) {
                        model.move(by: -1)
                        return .handled
                    }
                    .onKeyPress(.escape) {
                        close()
                        return .handled
                    }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 14)
            Divider()
            if model.text.trimmed.isEmpty {
                VStack(spacing: 6) {
                    Text("Type a name to go to it.")
                    Text("Channels, people, folders, mailboxes, lists, documents and saved searches.")
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                    Text("⌥⌘F searches everything.")
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                }
                .padding(28)
                .frame(maxWidth: .infinity)
            } else {
                found
            }
        }
        .frame(width: 640)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(Brand.line))
        .task(id: org.id) { model.use(org.core) }
        .onAppear {
            model.reset()
            typing = true
        }
        // Like Spotlight, it goes when the person turns to something else.
        .onChange(of: active) { _, now in
            if now == .key { wasKey = true } else if wasKey { close() }
        }
    }

    private var found: some View {
        ScrollViewReader { scroller in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 1) {
                    let rows = model.rows
                    ForEach(model.sections) { section in
                        Text(verbatim: section.title)
                            .textCase(.uppercase)
                            .font(.system(size: 11, weight: .semibold))
                            .tracking(0.6)
                            .foregroundStyle(.secondary)
                            .padding(.horizontal, 12)
                            .padding(.top, 10)
                            .padding(.bottom, 3)
                            .accessibilityAddTraits(.isHeader)
                        ForEach(section.items) { item in
                            let at = rows.firstIndex(of: item) ?? 0
                            GoToRow(item: item, detail: detail(of: item), selected: model.chosen == at) {
                                model.chosen = at
                                open(everything: false)
                            }
                            .id(at)
                        }
                    }
                    if let failure = model.failure {
                        Label(failure, systemImage: "exclamationmark.triangle")
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                            .padding(12)
                    }
                    if !rows.isEmpty { Divider().padding(.vertical, 6) }
                    Button {
                        model.chosen = rows.count
                        open(everything: true)
                    } label: {
                        HStack(spacing: 10) {
                            AppGlyph(app: .search, size: 24)
                            Text("Search everything for “\(model.text.trimmed)”")
                                .font(.system(size: 14))
                                .lineLimit(1)
                            Spacer()
                            Text(verbatim: "⌘↩")
                                .font(.system(size: 12))
                                .foregroundStyle(model.everythingChosen ? AnyShapeStyle(Brand.paper.opacity(0.8)) : AnyShapeStyle(.secondary))
                        }
                        .foregroundStyle(model.everythingChosen ? Brand.paper : Brand.text)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 6)
                        .background(model.everythingChosen ? AnyShapeStyle(Brand.tint) : AnyShapeStyle(Color.clear), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .id(rows.count)
                }
                .padding(6)
            }
            .frame(height: 440)
            .onChange(of: model.chosen) { _, at in scroller.scrollTo(at) }
        }
    }

    private var places: SearchRules.Places {
        SearchRules.Places(
            containers: Dictionary(search.containers.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first }),
            conversation: { [chat] id in chat.entries[id].map { (chat.title(of: $0), $0.isDirect) } }
        )
    }

    private func detail(of item: GoToRules.Item) -> String {
        GoToRules.detail(of: item, places: places, saved: search.saved, name: org.names.name(of:))
    }

    private func close() {
        wasKey = false
        dismiss()
    }

    /// Opens the chosen row, or with ⌘ held, searches everything for the words.
    private func open(everything: Bool) {
        let words = model.text.trimmed
        guard !words.isEmpty else { return }
        let rows = model.rows
        if everything || model.everythingChosen || rows.isEmpty {
            search.show(SearchRules.Query(text: words))
            search.remember()
            openWindow(.search, of: org.id)
            close()
            return
        }
        let item = rows[min(model.chosen, rows.count - 1)]
        switch item.kind {
        case .container, .object:
            openOrgLink("coldline:\(item.id)")
        case .person:
            let person = item.id
            Task {
                await org.start(.chat)
                openWindow(.chat, of: org.id)
                chat.converse(with: [person])
            }
        case .savedSearch:
            search.open(saved: item.id)
            openWindow(.search, of: org.id)
        }
        close()
    }
}

/// One of Go To's rows: a picture of what it is, its name, and what and where it is.
private struct GoToRow: View {
    let item: GoToRules.Item
    let detail: String
    let selected: Bool
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            HStack(spacing: 10) {
                picture
                Text(verbatim: GoToRules.name(of: item))
                    .font(.system(size: 14, weight: selected ? .semibold : .regular))
                    .lineLimit(1)
                Text(verbatim: detail)
                    .font(.system(size: 12))
                    .foregroundStyle(selected ? AnyShapeStyle(Brand.paper.opacity(0.8)) : AnyShapeStyle(.secondary))
                    .lineLimit(1)
                Spacer()
                if selected {
                    Text(verbatim: "↩")
                        .font(.system(size: 12))
                        .foregroundStyle(Brand.paper.opacity(0.8))
                        .accessibilityHidden(true)
                }
            }
            .foregroundStyle(selected ? Brand.paper : Brand.text)
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .background(selected ? AnyShapeStyle(Brand.tint) : AnyShapeStyle(Color.clear), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    @ViewBuilder
    private var picture: some View {
        switch item.kind {
        case .person:
            Avatar(id: item.id, name: item.name, size: 24)
        case .savedSearch:
            glyph(symbol: "bookmark", colour: ScribantApp.search.colour)
        case .container, .object:
            glyph(symbol: SearchRules.symbol(for: item.typeName), colour: SearchRules.app(of: item.typeName ?? "").colour)
        }
    }

    private func glyph(symbol: String, colour: Color) -> some View {
        RoundedRectangle(cornerRadius: 6, style: .continuous)
            .fill(colour.gradient)
            .frame(width: 24, height: 24)
            .overlay {
                Image(systemName: symbol)
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(Brand.cream)
            }
            .accessibilityHidden(true)
    }
}

/// The Go menu: Go To and Search, which reach anything in the org in front, then Chat's next
/// and previous conversation; then a submenu for each org on this Mac, holding its apps, and
/// adding one more (spec 9.4). ⌘1 to ⌘5 open the apps of the org in front, and ⌘6 its Admin,
/// for who holds an org role in it (spec 10.1).
struct GoCommands: Commands {
    let session: Session
    @FocusedValue(\.org) private var focused
    @Environment(\.openWindow) private var openWindow

    /// The apps each org's submenu opens, with their keys.
    static let apps: [(app: ScribantApp, key: KeyEquivalent)] = [(.home, "1"), (.chat, "2"), (.mail, "3"), (.docs, "4"), (.issues, "5")]
    /// Admin's key, in the submenu of an org the person holds a role in.
    static let adminKey: KeyEquivalent = "6"

    /// The org in front: that of the window in front, or the one last in front.
    private var shown: Org? { focused ?? session.front }

    /// Whether there is nothing to go to: no org, or one this Mac waits to be approved for.
    private var nothing: Bool { shown?.waiting != false }

    var body: some Commands {
        CommandMenu("Go") {
            Button("Go To…") { if let shown { openWindow(id: GoToModel.window, value: shown.id) } }
                .keyboardShortcut("k", modifiers: .command)
                .disabled(nothing)
            Button("Search") { if let shown { openWindow(.search, of: shown.id) } }
                .keyboardShortcut("f", modifiers: [.option, .command])
                .disabled(nothing)
            Divider()
            Button("Next Conversation") { focused?.chat.move(by: 1) }
                .keyboardShortcut(.downArrow, modifiers: .option)
            Button("Previous Conversation") { focused?.chat.move(by: -1) }
                .keyboardShortcut(.upArrow, modifiers: .option)
            Divider()
            ForEach(session.orgs) { org in
                Menu {
                    OrgMenu(org: org, inFront: org.id == shown?.id, session: session)
                } label: {
                    Label {
                        Text(verbatim: org.name)
                    } icon: {
                        Image(nsImage: OrgRules.markImage(name: org.name, fingerprint: org.account.orgFingerprint))
                    }
                }
            }
            if !session.orgs.isEmpty { Divider() }
            Button("Add Organisation…") { openWindow(id: AddOrgWindow.window) }
                .disabled(session.state != .ready)
        }
    }
}

/// An org's submenu of Go: how it is doing, when there is something to say, its apps, and
/// taking it off this Mac.
private struct OrgMenu: View {
    let org: Org
    /// Its org is the one in front, whose apps ⌘1 to ⌘5 open.
    let inFront: Bool
    let session: Session
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        if let status = OrgRules.status(of: org.account) {
            Text(verbatim: status)
            Divider()
        }
        ForEach(GoCommands.apps, id: \.app) { item in
            let button = Button(item.app.title) { openWindow(item.app, of: org.id) }
            if inFront {
                button.keyboardShortcut(item.key, modifiers: .command)
            } else {
                button
            }
        }
        // Admin, for an Owner, an Admin or an Auditor of this org: nobody else is offered it.
        if org.hasAdmin, !org.waiting {
            let button = Button(ScribantApp.admin.title) { openWindow(.admin, of: org.id) }
            if inFront {
                button.keyboardShortcut(GoCommands.adminKey, modifiers: .command)
            } else {
                button
            }
        }
        Divider()
        if org.waiting {
            // It holds nothing of the org yet, and the org lists it as waiting: taking it
            // off this Mac takes the request back there too.
            Button("Cancel Request to Join “\(org.name)”…") {
                OrgRemoval.askToWithdraw(org, session: session)
            }
        } else {
            Button("Remove “\(org.name)” from This Mac…") {
                OrgRemoval.ask(org, session: session)
            }
        }
    }
}

/// Taking an org off this Mac, asked first (spec 5.11): its data and key are deleted here,
/// and the Mac stays on the org's list of devices until it is signed out there.
enum OrgRemoval {
    /// What the alert says.
    static func words(org: String, pending: Int) -> (title: String, body: String) {
        var body = String(localized: "Its messages, mail and files on this Mac are deleted, with this Mac’s key for it.")
        if pending > 0 {
            body += " " + String(localized: "\(pending) changes you made haven’t been sent and will be lost.")
        }
        body += "\n\n" + String(localized: "This Mac stays on \(org)’s list of devices until it is signed out from another of your devices, or by an admin.")
        return (String(localized: "Remove “\(org)” from This Mac?"), body)
    }

    static func ask(_ org: Org, session: Session) {
        let said = words(org: org.name, pending: org.account.pending)
        let alert = NSAlert()
        alert.messageText = said.title
        alert.informativeText = said.body
        alert.icon = OrgRules.markImage(name: org.name, fingerprint: org.account.orgFingerprint, size: 64)
        let remove = alert.addButton(withTitle: String(localized: "Remove"))
        remove.hasDestructiveAction = true
        alert.addButton(withTitle: String(localized: "Cancel"))
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        Task {
            do {
                try await session.remove(org)
            } catch {
                let failed = NSAlert()
                failed.messageText = String(localized: "“\(org.name)” Couldn’t Be Removed")
                failed.informativeText = error.said
                failed.runModal()
            }
        }
    }

    /// Taking back a request to join that waits for approval, asked first (spec 5.3): the org
    /// removes this Mac from its devices, and the account goes from here.
    static func askToWithdraw(_ org: Org, session: Session) {
        let said = ApprovalWords.cancelling(org: org.name)
        let alert = NSAlert()
        alert.messageText = said.title
        alert.informativeText = said.body
        alert.icon = OrgRules.markImage(name: org.name, fingerprint: org.account.orgFingerprint, size: 64)
        let cancel = alert.addButton(withTitle: String(localized: "Cancel Request"))
        cancel.hasDestructiveAction = true
        alert.addButton(withTitle: String(localized: "Keep Waiting"))
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        Task {
            do {
                try await session.withdraw(org)
            } catch {
                let failed = NSAlert()
                failed.messageText = String(localized: "The Request Couldn’t Be Cancelled")
                failed.informativeText = error.said
                failed.runModal()
            }
        }
    }
}
#endif
