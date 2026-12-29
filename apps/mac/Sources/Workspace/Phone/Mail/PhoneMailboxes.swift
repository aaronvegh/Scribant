#if os(iOS)
import SwiftUI

/// The mailboxes, as the Mac's sidebar: the user's own lists, their folders and labels, and
/// the mailboxes they share, on the org's colour.
struct PhoneMailboxes: View {
    @Environment(MailModel.self) private var model
    @Environment(\.mailWriter) private var writer
    /// A list was chosen: on the iPhone, it is pushed.
    let choose: () -> Void
    @State private var adding: MailTagKind?
    @State private var name = ""
    @State private var deleting: (kind: MailTagKind, tag: MailTag)?
    @State private var renaming: (kind: MailTagKind, tag: MailTag)?

    var body: some View {
        @Bindable var model = model
        List {
            ListTop(app: .mail, filter: $model.search, filtering: "Filter Mail")
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
                .listRowInsets(EdgeInsets(top: 4, leading: 20, bottom: 8, trailing: 20))
            if !model.loaded {
                ProgressView()
                    .frame(maxWidth: .infinity)
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
            }
            if let own = model.navigation.own {
                section("Mailboxes") {
                    entry("tray.fill", .list(mailbox: own.id, folder: .inbox), count: own.unread)
                    entry("star", .list(mailbox: own.id, folder: .starred))
                    entry("paperplane", .list(mailbox: own.id, folder: .sent))
                    entry("doc", .drafts, count: model.navigation.drafts)
                    entry("archivebox", .list(mailbox: own.id, folder: .archive))
                    entry("trash", .list(mailbox: own.id, folder: .trash))
                    // Shown only while mail is held.
                    if model.navigation.quarantined > 0 || model.place == .quarantine {
                        entry("shield.lefthalf.filled", .quarantine, count: model.navigation.quarantined, urgent: true)
                    }
                }
                if !model.navigation.folders.isEmpty {
                    section("Folders") {
                        ForEach(model.navigation.folders) { folder in
                            tagEntry(folder, kind: .folder, in: own)
                        }
                    }
                }
                if !model.navigation.labels.isEmpty {
                    section("Labels") {
                        ForEach(model.navigation.labels) { label in
                            tagEntry(label, kind: .label, in: own)
                        }
                    }
                }
            }
            let shared = model.navigation.mailboxes.filter { !$0.own }
            if !shared.isEmpty {
                section("Shared") {
                    ForEach(shared) { mailbox in
                        // A shared mailbox opens at its Inbox; its other lists are chosen above the list.
                        entry(
                            mailbox.ticketKey != nil ? "lifepreserver" : mailbox.isRole ? "tray.2" : "person.2",
                            .list(mailbox: mailbox.id, folder: .inbox),
                            title: model.names.name(of: mailbox.audience),
                            count: mailbox.unread,
                            selected: model.mailbox?.id == mailbox.id
                        )
                    }
                }
            }
        }
        .listStyle(.plain)
        .listSectionSpacing(4)
        .modifier(SidebarLook())
        .navigationTitle("Mailboxes")
        .toolbarTitleDisplayMode(.inline)
        .toolbar {
            // The list's own top names the app; the bar holds only its buttons.
            ToolbarItem(placement: .principal) { Color.clear.frame(width: 1, height: 1) }
            ToolbarItemGroup(placement: .topBarTrailing) {
                Menu("More", systemImage: "ellipsis") {
                    Button("New Folder…", systemImage: "folder.badge.plus") { add(.folder) }
                    Button("New Label…", systemImage: "tag") { add(.label) }
                }
                .disabled(model.navigation.own == nil)
                Button("New Message", systemImage: "square.and.pencil") { writer.new() }
                    .disabled(model.navigation.own == nil)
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
        .alert(renaming?.kind == .label ? "Rename Label" : "Rename Folder", isPresented: Binding(get: { renaming != nil }, set: { if !$0 { renaming = nil } })) {
            TextField("Name", text: $name)
            Button("Rename") {
                if let renaming, !name.trimmed.isEmpty, name.trimmed != renaming.tag.name { model.saveTag(renaming.kind, renaming.tag.id, name: name) }
            }
            .disabled(name.trimmed.isEmpty)
            Button("Cancel", role: .cancel) {}
        }
        .confirmationDialog(
            deleting?.kind == .folder ? "Delete the folder “\(deleting?.tag.name ?? "")”?" : "Delete the label “\(deleting?.tag.name ?? "")”?",
            isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
            titleVisibility: .visible
        ) {
            Button("Delete", role: .destructive) {
                if let deleting { model.deleteTag(deleting.kind, deleting.tag.id) }
            }
        } message: {
            Text(deleting?.kind == .folder ? "Its mail is not deleted: it shows in the Archive." : "It is taken off the mail that has it.")
        }
    }

    private func section<Content: View>(_ title: LocalizedStringKey, @ViewBuilder content: () -> Content) -> some View {
        Section {
            content()
        } header: {
            Text(title)
                .textCase(.uppercase)
                .font(.caption.weight(.semibold))
                .tracking(0.8)
                .foregroundStyle(Brand.cream.opacity(0.6))
                .padding(.top, 10)
                .accessibilityAddTraits(.isHeader)
        }
    }

    private func title(of place: MailModel.Place) -> String {
        switch place {
        case .drafts: String(localized: "Drafts")
        case .quarantine: String(localized: "Quarantine")
        case .list(_, let folder): MailWords.title(of: folder, in: model.navigation)
        }
    }

    private func entry(_ symbol: String, _ place: MailModel.Place, title: String? = nil, count: Int = 0, urgent: Bool = false, selected: Bool? = nil) -> some View {
        let chosen = selected ?? (model.place == place)
        return PhoneMailboxRow(symbol: symbol, title: title ?? self.title(of: place), count: count, urgent: urgent)
            .contentShape(Rectangle())
            .onTapGesture {
                model.choose(place)
                choose()
            }
            .accessibilityAddTraits(chosen ? [.isButton, .isSelected] : .isButton)
            .accessibilityAction {
                model.choose(place)
                choose()
            }
            .listRowBackground(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .fill(.white.opacity(chosen ? 0.2 : 0))
                    .padding(.horizontal, 10)
            )
            .listRowSeparator(.hidden)
            .listRowInsets(EdgeInsets(top: 2, leading: 20, bottom: 2, trailing: 20))
    }

    /// A folder or a label, with its menu.
    private func tagEntry(_ tag: MailTag, kind: MailTagKind, in mailbox: Mailbox) -> some View {
        entry(kind == .folder ? "folder" : "tag", .list(mailbox: mailbox.id, folder: kind == .folder ? .folder(tag.id) : .label(tag.id)))
            .contextMenu {
                Button(kind == .folder ? "Rename Folder" : "Rename Label", systemImage: "pencil") {
                    name = tag.name
                    renaming = (kind, tag)
                }
                Button(kind == .folder ? "Delete Folder…" : "Delete Label…", systemImage: "trash", role: .destructive) { deleting = (kind, tag) }
            }
    }

    private func add(_ kind: MailTagKind) {
        name = ""
        adding = kind
    }
}

private struct PhoneMailboxRow: View {
    let symbol: String
    let title: String
    let count: Int
    let urgent: Bool

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: symbol)
                .font(.system(size: 17))
                .frame(width: 26)
                .opacity(0.8)
                .accessibilityHidden(true)
            Text(verbatim: title)
                .font(.system(size: 17, weight: count > 0 ? .semibold : .regular))
                .lineLimit(1)
            Spacer(minLength: 4)
            if count > 0 {
                Text(count, format: .number)
                    .font(.system(size: 13, weight: .bold))
                    .monospacedDigit()
                    .foregroundStyle(urgent ? Brand.cream : Brand.ink)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 2)
                    .background(urgent ? Brand.red : Brand.gold, in: Capsule())
            }
        }
        .foregroundStyle(Brand.cream)
        .padding(.vertical, 6)
        .accessibilityElement(children: .combine)
    }
}
#endif
