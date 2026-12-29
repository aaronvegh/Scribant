#if os(macOS)
import SwiftUI

/// Mail's sidebar: the user's own lists, their folders and labels, and the mailboxes they
/// share. Folders and labels are made, renamed and deleted from its menus, as in Settings.
struct MailSidebar: View {
    @Environment(MailModel.self) private var model
    @Environment(\.openSettings) private var openSettings
    @AppStorage(SettingsTab.key) private var settingsTab = SettingsTab.appearance
    /// A new folder or label being named.
    @State private var adding: MailTagKind?
    /// The folder or label being renamed, in place.
    @State private var renaming: String?
    @State private var name = ""
    @State private var deleting: (kind: MailTagKind, tag: MailTag)?

    var body: some View {
        @Bindable var model = model
        SidebarShell(app: .mail, org: model.names.orgName.isEmpty ? (model.account?.orgName ?? "") : model.names.orgName, filter: $model.search, filtering: "Filter Mail") {
            if let own = model.navigation.own {
                SidebarHeading(title: "Mailboxes")
                entry("tray.fill", .inbox, in: own, count: own.unread)
                entry("star", .starred, in: own)
                entry("paperplane", .sent, in: own)
                SidebarItem(symbol: "doc", title: String(localized: "Drafts"), count: model.navigation.drafts, selected: model.place == .drafts) {
                    model.choose(.drafts)
                }
                entry("archivebox", .archive, in: own)
                entry("trash", .trash, in: own)
                // Shown only while mail is held.
                if model.navigation.quarantined > 0 || model.place == .quarantine {
                    SidebarItem(symbol: "shield.lefthalf.filled", title: String(localized: "Quarantine"), count: model.navigation.quarantined, urgent: true, selected: model.place == .quarantine) {
                        model.choose(.quarantine)
                    }
                }
                if !model.navigation.folders.isEmpty {
                    SidebarHeading(title: "Folders")
                    ForEach(model.navigation.folders) { folder in
                        tagEntry(folder, kind: .folder, in: own)
                    }
                }
                if !model.navigation.labels.isEmpty {
                    SidebarHeading(title: "Labels")
                    ForEach(model.navigation.labels) { label in
                        tagEntry(label, kind: .label, in: own)
                    }
                }
            }
            let shared = model.navigation.mailboxes.filter { !$0.own }
            if !shared.isEmpty {
                SidebarHeading(title: "Shared")
                ForEach(shared) { mailbox in
                    // A shared mailbox opens at its Inbox; its other lists are chosen above the list.
                    SidebarItem(
                        symbol: mailbox.ticketKey != nil ? "lifepreserver" : mailbox.isRole ? "tray.2" : "person.2",
                        title: model.names.name(of: mailbox.audience),
                        count: mailbox.unread,
                        selected: model.mailbox?.id == mailbox.id
                    ) {
                        model.choose(.list(mailbox: mailbox.id, folder: .inbox))
                    }
                }
            }
        } actions: {
            if model.navigation.own != nil {
                newButtons
            }
        } footer: {
            if model.navigation.own != nil {
                SidebarFooterButton(symbol: "gearshape", title: "Mail Settings") {
                    settingsTab = .mail
                    openSettings()
                }
            }
        }
        .alert(adding == .label ? "New Label" : "New Folder", isPresented: Binding(get: { adding != nil }, set: { if !$0 { adding = nil } })) {
            TextField("Name", text: $name)
            Button("Add") {
                if let adding, !name.trimmed.isEmpty { model.saveTag(adding, name: name) }
            }
            .disabled(name.trimmed.isEmpty)
            Button("Cancel", role: .cancel) {}
        }
        .confirmationDialog(
            deleting?.kind == .folder ? "Delete the folder “\(deleting?.tag.name ?? "")”?" : "Delete the label “\(deleting?.tag.name ?? "")”?",
            isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } })
        ) {
            Button("Delete", role: .destructive) {
                if let deleting { model.deleteTag(deleting.kind, deleting.tag.id) }
            }
        } message: {
            Text(deleting?.kind == .folder ? "Its mail is not deleted: it shows in the Archive." : "It is taken off the mail that has it.")
        }
    }

    private func entry(_ symbol: String, _ folder: MailFolder, in mailbox: Mailbox, count: Int = 0) -> some View {
        let place = MailModel.Place.list(mailbox: mailbox.id, folder: folder)
        return MailDropEntry(
            symbol: symbol,
            title: MailWords.title(of: folder, in: model.navigation),
            count: count,
            selected: model.place == place,
            folder: folder
        ) {
            model.choose(place)
        }
    }

    /// A folder or a label: renamed in place, or with its menu.
    @ViewBuilder private func tagEntry(_ tag: MailTag, kind: MailTagKind, in mailbox: Mailbox) -> some View {
        let symbol = kind == .folder ? "folder" : "tag"
        if renaming == tag.id {
            SidebarRenameField(symbol: symbol, name: $name) {
                guard renaming == tag.id else { return }
                renaming = nil
                if !name.trimmed.isEmpty, name.trimmed != tag.name { model.saveTag(kind, tag.id, name: name) }
            } cancel: {
                renaming = nil
            }
        } else {
            entry(symbol, kind == .folder ? .folder(tag.id) : .label(tag.id), in: mailbox)
                .contextMenu {
                    Button(kind == .folder ? "Rename Folder" : "Rename Label") {
                        name = tag.name
                        renaming = tag.id
                    }
                    Button(kind == .folder ? "Delete Folder…" : "Delete Label…", role: .destructive) { deleting = (kind, tag) }
                    Divider()
                    newButtons
                }
        }
    }

    @ViewBuilder private var newButtons: some View {
        Button("New Folder…") { add(.folder) }
        Button("New Label…") { add(.label) }
    }

    private func add(_ kind: MailTagKind) {
        name = ""
        adding = kind
    }
}

/// A list in the sidebar that mail dragged from the list is filed in, or given as a label:
/// while the mail is over it, it shows that is where it will go.
private struct MailDropEntry: View {
    @Environment(MailModel.self) private var model
    let symbol: String
    let title: String
    let count: Int
    let selected: Bool
    let folder: MailFolder
    let choose: () -> Void
    @State private var targeted = false

    var body: some View {
        SidebarItem(symbol: symbol, title: title, count: count, selected: selected, targeted: targeted, action: choose)
            .dropDestination(for: MailDrag.self, isEnabled: model.accepts(dropOn: folder)) { drags, _ in
                targeted = false
                model.drop(drags.flatMap(\.conversations), on: folder)
            }
            // Filing moves mail, and a label is added to it.
            .dropConfiguration { _ in
                if case .label = folder { return DropConfiguration(operation: .copy) }
                return DropConfiguration(operation: .move)
            }
            .onDropSessionUpdated { session in
                switch session.phase {
                case .entering, .active: targeted = true
                default: targeted = false
                }
            }
    }
}
#endif
