#if os(macOS)
import SwiftUI

// Admin's sheets (spec 10.1): inviting someone, a code for someone there is, offboarding, a
// new space, the org's name, a mail domain to add, and a request for emergency access. Backup Settings is in
// AdminBackupsSheet.swift.

/// An invitation, or a code for someone's next device, to give them (spec 10.3, decision
/// 0136): the QR code their device scans, the link to send, and until when it works. It is
/// shown once: the server keeps no copy to show again.
struct AdminInvitationView: View {
    let invitation: AdminInvitation
    /// Whom it is for.
    let name: String

    var body: some View {
        HStack(alignment: .top, spacing: 16) {
            QRCode(modules: invitation.modules)
                .frame(width: 116, height: 116)
                .padding(8)
                .background(.white, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                .accessibilityLabel("A code for their device to scan")
            VStack(alignment: .leading, spacing: 8) {
                Text(verbatim: invitation.link)
                    .font(.system(size: 11.5, design: .monospaced))
                    .lineLimit(3)
                    .truncationMode(.middle)
                    .textSelection(.enabled)
                HStack(spacing: 8) {
                    Button("Copy Link", systemImage: "doc.on.doc") { Clipboard.copy(invitation.link) }
                    ShareLink(item: invitation.link) {
                        Label("Share…", systemImage: "square.and.arrow.up")
                    }
                }
                AdminCaption("Good for one device, until \(AdminWords.moment(invitation.expiresAt)). Send it in a way only \(name) reads.")
            }
        }
        .padding(.vertical, 4)
    }
}

/// Groups or people chosen in a sheet, each named, with a menu that adds and takes away.
private struct AdminChosen: View {
    @Binding var chosen: [String]
    /// What can be chosen, by id and name, in the menu's sections.
    let choices: [(title: String, rows: [(id: String, name: String)])]
    let name: (String) -> String

    var body: some View {
        HStack(spacing: 6) {
            FlowLayout(spacing: 6) {
                ForEach(chosen, id: \.self) { id in
                    Pill(text: name(id), tone: Brand.tint)
                }
            }
            Menu("Add…") {
                ForEach(choices, id: \.title) { group in
                    if !group.rows.isEmpty {
                        Section {
                            ForEach(group.rows, id: \.id) { row in
                                Toggle(isOn: Binding(get: { chosen.contains(row.id) }, set: { on in
                                    if on { chosen.append(row.id) } else { chosen.removeAll { $0 == row.id } }
                                })) {
                                    Text(verbatim: row.name)
                                }
                            }
                        } header: {
                            if !group.title.isEmpty { Text(verbatim: group.title) }
                        }
                    }
                }
            }
            .menuStyle(.button)
            .buttonStyle(.bordered)
            .controlSize(.small)
            .fixedSize()
            .disabled(choices.allSatisfy(\.rows.isEmpty))
        }
    }
}

/// Inviting someone: who they are and what they join as. It makes a link to send them.
struct AdminInviteSheet: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    @State private var role: String?
    @State private var groups: [String] = []
    @State private var invitation: AdminInvitation?
    @State private var working = false

    var body: some View {
        AdminSheet(
            title: String(localized: "Invite Someone"),
            about: String(localized: "You get a link to send them. Opening it on their Mac, iPhone or iPad joins that device as theirs."),
            height: invitation == nil ? 190 : 380
        ) {
            Section {
                if invitation == nil {
                    TextField("Name", text: $name)
                        .onSubmit(invite)
                    // Only an Owner gives an org role: anyone else invites a Member.
                    if model.givesRoles {
                        Picker("Role", selection: $role) {
                            Text(verbatim: AdminWords.role(nil)).tag(nil as String?)
                            ForEach(AdminRules.roles.reversed(), id: \.self) { role in
                                Text(verbatim: AdminWords.role(role)).tag(role as String?)
                            }
                        }
                    }
                    LabeledContent("Groups") {
                        AdminChosen(chosen: $groups, choices: [("", model.groups.map { ($0.id, $0.name) })], name: model.name(of:))
                    }
                } else {
                    LabeledContent("Name") { Text(verbatim: name.trimmed) }
                    LabeledContent("Role") { Text(verbatim: AdminWords.role(role)) }
                    if !groups.isEmpty {
                        LabeledContent("Groups") { Text(verbatim: groups.map(model.name(of:)).joined(separator: ", ")) }
                    }
                }
            }
            if let invitation {
                Section("Their Invitation") {
                    AdminInvitationView(invitation: invitation, name: name.trimmed)
                }
            }
        } buttons: {
            if invitation == nil {
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Invite", action: invite)
                    .keyboardShortcut(.defaultAction)
                    .disabled(name.trimmed.isEmpty || working)
            } else {
                Button("Done") { dismiss() }
                    .keyboardShortcut(.defaultAction)
            }
        }
    }

    private func invite() {
        guard !name.trimmed.isEmpty, !working, invitation == nil else { return }
        working = true
        Task {
            invitation = await model.invite(name, role: role, groups: groups)
            working = false
        }
    }
}

/// A code just made for someone there is, to recover their account or join again: shown once.
struct AdminCodeSheet: View {
    @Environment(\.dismiss) private var dismiss
    let person: AdminPerson
    let invitation: AdminInvitation

    var body: some View {
        AdminSheet(
            title: String(localized: "A Code for \(person.name)"),
            about: String(localized: "Opening the link on their Mac, iPhone or iPad joins that device as theirs. A code made for them before and not yet used no longer works."),
            height: 220
        ) {
            Section {
                AdminInvitationView(invitation: invitation, name: person.name)
            }
        } buttons: {
            Button("Done") { dismiss() }
                .keyboardShortcut(.defaultAction)
        }
    }
}

/// Offboarding (spec 10.3): the account disabled and its devices revoked, and who takes the
/// person's work.
struct AdminOffboardSheet: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let person: AdminPerson
    @State private var successor: String?
    @State private var handOver = false
    @State private var working = false

    private var others: [AdminPerson] { model.active.filter { $0.id != person.id } }

    var body: some View {
        AdminSheet(
            title: String(localized: "Offboard \(person.name)"),
            about: AdminWords.offboarding(person),
            height: 270
        ) {
            Section {
                Picker("Hand their work to", selection: $successor) {
                    Text("Nobody").tag(nil as String?)
                    ForEach(others) { other in
                        Text(verbatim: other.name).tag(other.id as String?)
                    }
                }
            } footer: {
                if let successor {
                    AdminCaption("\(model.name(of: successor)) becomes the owner of what they owned in the org’s spaces, and takes the mail they had claimed in the mailboxes \(model.name(of: successor)) reads.")
                } else {
                    AdminCaption("With nobody to take it, what they owned stays theirs, and can be handed over later by offboarding them again.")
                }
            }
            Section {
                Toggle(isOn: $handOver) {
                    VStack(alignment: .leading, spacing: 3) {
                        Text("Also hand over their own mailbox and My files")
                        Text("Otherwise they are kept, read-only, and can be handed over later. Handing them over is recorded in the audit log.")
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                .disabled(successor == nil)
            }
        } buttons: {
            Button("Cancel", role: .cancel) { dismiss() }
                .keyboardShortcut(.cancelAction)
            Button("Offboard", role: .destructive, action: offboard)
                .disabled(working)
        }
        .onChange(of: successor) { _, successor in
            // Their own mailbox and files are handed to someone, or not at all.
            if successor == nil { handOver = false }
        }
    }

    private func offboard() {
        working = true
        let successor = others.first { $0.id == successor }
        Task {
            let done = await model.offboard(person, successor: successor, handOver: handOver)
            working = false
            if done { dismiss() }
        }
    }
}

/// A new space: its name, who sees it, and who manages it.
struct AdminNewSpaceSheet: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var written = AdminSpaceWritten()
    @State private var working = false

    var body: some View {
        AdminSheet(
            title: String(localized: "New Space"),
            about: String(localized: "A space holds a team’s channels, documents, files and issue lists. Its Managers decide who is in it."),
            height: 230
        ) {
            Section {
                TextField("Name", text: $written.name)
                TextField("What it is for", text: $written.description, prompt: Text("Optional"))
                Picker("Who can see it", selection: $written.restricted) {
                    Text("Everyone in the org").tag(false)
                    Text("Only those its Managers add").tag(true)
                }
                LabeledContent("Managers") {
                    AdminChosen(
                        chosen: $written.managers,
                        choices: [
                            (String(localized: "People"), model.active.map { ($0.id, $0.name) }),
                            (String(localized: "Groups"), model.groups.map { ($0.id, $0.name) }),
                        ],
                        name: model.name(of:)
                    )
                }
            }
        } buttons: {
            Button("Cancel", role: .cancel) { dismiss() }
                .keyboardShortcut(.cancelAction)
            Button("Create Space", action: create)
                .keyboardShortcut(.defaultAction)
                .disabled(!written.valid || working)
        }
    }

    private func create() {
        working = true
        Task {
            let made = await model.makeSpace(written)
            working = false
            if made { dismiss() }
        }
    }
}

/// An address on one of the org's domains, for someone's mailbox or a shared one: what is
/// before the `@`, and which verified domain.
struct AdminAddAddressSheet: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let target: AdminAddressTarget
    @State private var local = ""
    @State private var domain = ""
    @State private var working = false

    private var domains: [AdminMailDomain] { model.addressDomains }

    private var valid: Bool { AdminRules.local(local) != nil && domains.contains { $0.name == domain } }

    var body: some View {
        AdminSheet(title: AdminWords.addAddress(for: target), about: AdminWords.aboutAddress(for: target, org: model.account?.orgName ?? ""), height: 130) {
            Section {
                AdminAddressField(local: $local, domain: $domain, domains: domains, none: false, submit: add)
            } footer: {
                if let note = model.addressDomainsNote {
                    Text(verbatim: note)
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        } buttons: {
            Button("Cancel", role: .cancel) { dismiss() }
                .keyboardShortcut(.cancelAction)
            Button("Add Address", action: add)
                .keyboardShortcut(.defaultAction)
                .disabled(!valid || working)
        }
        .onAppear {
            domain = domains.first?.name ?? ""
            if case .mailbox(let mailbox) = target { local = mailbox.address }
        }
    }

    private func add() {
        guard valid, !working else { return }
        working = true
        Task {
            let added = await model.addAddress(local, at: domain, to: target)
            working = false
            if added { dismiss() }
        }
    }
}

/// The field for an address: what is before the `@`, and the domain after it.
struct AdminAddressField: View {
    @Binding var local: String
    @Binding var domain: String
    let domains: [AdminMailDomain]
    /// Whether no address at all can be chosen, for a mailbox that may get one later.
    let none: Bool
    var submit: () -> Void = {}

    var body: some View {
        LabeledContent("Address") {
            HStack(spacing: 4) {
                TextField("Address", text: $local, prompt: Text(verbatim: "name"))
                    .labelsHidden()
                    .multilineTextAlignment(.trailing)
                    .textContentType(.username)
                    .disabled(domain.isEmpty)
                    .onSubmit(submit)
                Text(verbatim: "@").foregroundStyle(.secondary)
                Picker("Domain", selection: $domain) {
                    ForEach(domains) { domain in
                        Text(verbatim: domain.name).tag(domain.name)
                    }
                    if none || domains.isEmpty { Text("None Yet").tag("") }
                }
                .labelsHidden()
                .fixedSize()
            }
        }
    }
}

/// A shared mailbox to make: its name, the group that reads and answers it, its first
/// address, and whether customers' mail to it becomes tickets.
struct AdminNewMailboxSheet: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var written = AdminMailboxWritten()
    /// What was typed over: until then each is offered from what comes before it.
    @State private var typedAddress = false
    @State private var typedLocal = false
    @State private var typedKey = false
    @State private var working = false

    var body: some View {
        AdminSheet(
            title: String(localized: "New Shared Mailbox"),
            about: String(localized: "A mailbox that a group reads and answers together, such as support@ or billing@."),
            height: 330
        ) {
            Section {
                TextField("Name", text: $written.name, prompt: Text(verbatim: "Support"))
                    .onChange(of: written.name) { offer() }
                TextField("Its name in Mail", text: Binding(get: { written.address }, set: { typed in
                    written.address = typed
                    typedAddress = true
                    offer()
                }), prompt: Text(verbatim: "support"))
                Picker("Read and answered by", selection: $written.group) {
                    Text("Choose a Group").tag("")
                    ForEach(model.groups) { group in
                        Text(verbatim: group.name).tag(group.id)
                    }
                }
            } footer: {
                if model.groups.isEmpty {
                    Text("Make a group first: open someone in People, and choose Change… beside Groups.")
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            Section {
                AdminAddressField(local: Binding(get: { written.local }, set: { typed in
                    written.local = typed
                    typedLocal = true
                }), domain: $written.domain, domains: model.addressDomains, none: true)
                Toggle("Customers’ mail becomes tickets", isOn: $written.tickets)
                if written.tickets {
                    TextField("Ticket key", text: Binding(get: { written.key }, set: { typed in
                        written.key = typed.uppercased()
                        typedKey = true
                    }), prompt: Text(verbatim: "SUPPORT"))
                }
            } header: {
                Text("Mail from Outside")
            } footer: {
                if let note = model.addressDomainsNote {
                    Text(verbatim: note)
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        } buttons: {
            Button("Cancel", role: .cancel) { dismiss() }
                .keyboardShortcut(.cancelAction)
            Button("Create Mailbox", action: create)
                .keyboardShortcut(.defaultAction)
                .disabled(!written.valid || working)
        }
        .onAppear { written.domain = model.addressDomains.first?.name ?? "" }
    }

    /// Offers what has not been typed over: its name in Mail from its name, and its address
    /// and its ticket key from its name in Mail.
    private func offer() {
        if !typedAddress { written.address = AdminRules.mailboxAddress(suggestedFor: written.name) }
        if !typedLocal { written.local = written.address }
        if !typedKey { written.key = AdminRules.ticketKey(suggestedFor: written.address) }
    }

    private func create() {
        guard written.valid, !working else { return }
        working = true
        Task {
            let made = await model.makeMailbox(written)
            working = false
            if made { dismiss() }
        }
    }
}

/// A mail domain to add: its name. Its DNS records come next, in its detail.
struct AdminAddDomainSheet: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    @State private var working = false

    var body: some View {
        AdminSheet(
            title: String(localized: "Add a Mail Domain"),
            about: String(localized: "You get the DNS records to set with your DNS provider. Mail is sent and received on the domain once they check out."),
            height: 90
        ) {
            Section {
                TextField("Domain", text: $name, prompt: Text(verbatim: "example.com"))
                    .onSubmit(add)
            }
        } buttons: {
            Button("Cancel", role: .cancel) { dismiss() }
                .keyboardShortcut(.cancelAction)
            Button("Add Domain", action: add)
                .keyboardShortcut(.defaultAction)
                .disabled(name.trimmed.isEmpty || working)
        }
    }

    private func add() {
        guard !name.trimmed.isEmpty, !working else { return }
        working = true
        Task {
            let added = await model.addDomain(name)
            working = false
            if added { dismiss() }
        }
    }
}

/// The org's name, which an Owner changes (spec 10.1).
struct AdminRenameOrgSheet: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    @State private var working = false

    var body: some View {
        AdminSheet(
            title: String(localized: "Rename the Organisation"),
            about: String(localized: "Everyone sees the new name on their devices within moments. The space named for the organisation takes it too. Its address and mail addresses stay as they are."),
            height: 90
        ) {
            Section {
                TextField("Name", text: $name)
                    .onSubmit(rename)
            }
        } buttons: {
            Button("Cancel", role: .cancel) { dismiss() }
                .keyboardShortcut(.cancelAction)
            Button("Rename", action: rename)
                .keyboardShortcut(.defaultAction)
                .disabled(name.trimmed.isEmpty || working)
        }
        .onAppear { name = model.orgName }
    }

    private func rename() {
        guard !name.trimmed.isEmpty, !working else { return }
        working = true
        Task {
            let renamed = await model.renameOrg(to: name)
            working = false
            if renamed { dismiss() }
        }
    }
}

/// Asking for emergency access (spec 4.11): to which space, for how long, and why.
struct AdminRequestSheet: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var written = AdminRequestWritten()
    @State private var working = false

    private var spaces: [AdminSpace] {
        AdminRules.spaces(model.spaces ?? [], in: .open)
    }

    var body: some View {
        AdminSheet(
            title: String(localized: "Request Emergency Access"),
            about: String(localized: "For when the people who can open something cannot be reached. Those who manage it, and every Owner and Admin, are told at once, and everything you do under it is in the audit log."),
            height: 340
        ) {
            Section {
                Picker("Access to", selection: $written.object) {
                    Text("Choose a Space").tag("")
                    ForEach(spaces) { space in
                        Text(verbatim: space.name).tag(space.id)
                    }
                }
                Picker("For", selection: $written.hours) {
                    ForEach(AdminRules.emergencyHours, id: \.self) { hours in
                        Text(verbatim: AdminWords.hours(hours)).tag(hours)
                    }
                }
                LabeledContent("As") { Text("Viewer: you can read, not change") }
            }
            Section("Your Reason") {
                TextField("Your Reason", text: $written.reason, axis: .vertical)
                    .lineLimit(3...6)
                    .labelsHidden()
            }
            if let policies = model.policies {
                Section {
                    Label {
                        Text(verbatim: AdminWords.approval(policies))
                    } icon: {
                        Image(systemName: "person.2.badge.key")
                    }
                    .font(.system(size: 12.5))
                    .foregroundStyle(.secondary)
                }
            }
        } buttons: {
            Button("Cancel", role: .cancel) { dismiss() }
                .keyboardShortcut(.cancelAction)
            Button("Send Request", action: send)
                .keyboardShortcut(.defaultAction)
                .disabled(!written.valid || working)
        }
    }

    private func send() {
        working = true
        Task {
            let asked = await model.requestAccess(written)
            working = false
            if asked { dismiss() }
        }
    }
}
#endif
