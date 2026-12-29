#if os(iOS)
import SwiftUI

// Admin's sheets on the iPhone and iPad (spec 10.1), with the fields and the rules of the
// Mac's: inviting someone, a code for someone there is, offboarding, a new space, a mail
// domain to add, a request for emergency access, and the backups' settings. The server
// decides whether each is allowed.

/// A sheet of Admin's: what it is for, its fields, why what it asked could not be done, and
/// in its bar Cancel and the button that does it, by name. One with nothing left to do has
/// Done alone.
private struct PhoneAdminSheet<Content: View>: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let title: String
    let about: String
    /// What its button says; none once there is nothing left to do but read.
    var confirm: String?
    var destructive = false
    var ready = true
    var act: () -> Void = {}
    @ViewBuilder let content: Content

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Text(verbatim: about)
                        .font(.system(size: 15))
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                        .listRowBackground(Color.clear)
                        .listRowInsets(EdgeInsets(top: 0, leading: 4, bottom: 0, trailing: 4))
                }
                content
                // Admin's alert waits for the sheet to close, so the sheet says it itself.
                if let failure = model.failure {
                    Section {
                        Label {
                            Text(verbatim: failure)
                        } icon: {
                            Image(systemName: "exclamationmark.triangle")
                        }
                        .foregroundStyle(AdminTone.wrong)
                    }
                }
            }
            .navigationTitle(Text(verbatim: title))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                if let confirm {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Cancel", systemImage: "xmark") { dismiss() }
                    }
                    ToolbarItem(placement: .confirmationAction) {
                        Button(role: destructive ? .destructive : nil, action: act) {
                            Text(verbatim: confirm)
                        }
                        .disabled(!ready)
                    }
                } else {
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Done", systemImage: "checkmark") { dismiss() }
                    }
                }
            }
        }
        .tint(Brand.tint)
        .onAppear { model.failure = nil }
        .onDisappear { model.failure = nil }
    }
}

/// An invitation, or a code for someone's next device, to give them (spec 10.3, decision
/// 0136): the QR code their device scans, the link to send, and until when it works. It is
/// shown once: the server keeps no copy to show again.
private struct PhoneAdminInvitation: View {
    let invitation: AdminInvitation
    /// Whom it is for.
    let name: String

    var body: some View {
        VStack(spacing: 14) {
            QRCode(modules: invitation.modules)
                .frame(width: 220, height: 220)
                .padding(12)
                .background(.white, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                .accessibilityLabel("A code for their device to scan")
            Text(verbatim: invitation.link)
                .font(.system(size: 13, design: .monospaced))
                .lineLimit(3)
                .truncationMode(.middle)
                .textSelection(.enabled)
            HStack(spacing: 12) {
                Button("Copy Link", systemImage: "doc.on.doc") { Clipboard.copy(invitation.link) }
                ShareLink(item: invitation.link) {
                    Label("Share…", systemImage: "square.and.arrow.up")
                }
            }
            .buttonStyle(.bordered)
            Text("Good for one device, until \(AdminWords.moment(invitation.expiresAt)). Send it in a way only \(name) reads.")
                .font(.system(size: 15))
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 8)
    }
}

/// Inviting someone: who they are and what they join as. It makes a link to send them.
struct PhoneAdminInvite: View {
    @Environment(AdminModel.self) private var model
    @State private var name = ""
    @State private var role: String?
    @State private var groups: [String] = []
    @State private var invitation: AdminInvitation?
    @State private var working = false

    var body: some View {
        PhoneAdminSheet(
            title: String(localized: "Invite Someone"),
            about: String(localized: "You get a link to send them. Opening it on their Mac, iPhone or iPad joins that device as theirs."),
            confirm: invitation == nil ? String(localized: "Invite") : nil,
            ready: !name.trimmed.isEmpty && !working,
            act: invite
        ) {
            if let invitation {
                Section {
                    LabeledContent("Name") { Text(verbatim: name.trimmed) }
                    LabeledContent("Role") { Text(verbatim: AdminWords.role(role)) }
                    if !groups.isEmpty {
                        LabeledContent("Groups") { Text(verbatim: named(groups)) }
                    }
                }
                Section("Their Invitation") {
                    PhoneAdminInvitation(invitation: invitation, name: name.trimmed)
                }
            } else {
                Section {
                    TextField("Name", text: $name)
                        .textContentType(.name)
                        .submitLabel(.done)
                    // Only an Owner gives an org role: anyone else invites a Member.
                    if model.givesRoles {
                        Picker("Role", selection: $role) {
                            Text(verbatim: AdminWords.role(nil)).tag(nil as String?)
                            ForEach(AdminRules.roles.reversed(), id: \.self) { role in
                                Text(verbatim: AdminWords.role(role)).tag(role as String?)
                            }
                        }
                    }
                    if !model.groups.isEmpty {
                        NavigationLink {
                            PhoneAdminChoices(
                                title: String(localized: "Groups"),
                                choices: [("", model.groups.map { ($0.id, $0.name) })],
                                chosen: { groups.contains($0) },
                                set: { group, member in
                                    if member { groups.append(group) } else { groups.removeAll { $0 == group } }
                                }
                            )
                        } label: {
                            LabeledContent("Groups") {
                                Text(verbatim: groups.isEmpty ? String(localized: "None") : named(groups))
                            }
                        }
                    }
                }
            }
        }
        // The invitation is shown this once: it is not put away by a slip of the finger.
        .interactiveDismissDisabled(invitation != nil)
    }

    private func named(_ groups: [String]) -> String {
        groups.map(model.name(of:)).joined(separator: ", ")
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
struct PhoneAdminCode: View {
    let person: AdminPerson
    let invitation: AdminInvitation

    var body: some View {
        PhoneAdminSheet(
            title: String(localized: "A Code for \(person.name)"),
            about: String(localized: "Opening the link on their Mac, iPhone or iPad joins that device as theirs. A code made for them before and not yet used no longer works.")
        ) {
            Section {
                PhoneAdminInvitation(invitation: invitation, name: person.name)
            }
        }
        .interactiveDismissDisabled()
    }
}

/// Offboarding (spec 10.3): the account disabled and its devices revoked, and who takes the
/// person's work.
struct PhoneAdminOffboard: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let person: AdminPerson
    @State private var successor: String?
    @State private var handOver = false
    @State private var working = false

    private var others: [AdminPerson] { model.active.filter { $0.id != person.id } }

    var body: some View {
        PhoneAdminSheet(
            title: String(localized: "Offboard \(person.name)"),
            about: AdminWords.offboarding(person),
            confirm: String(localized: "Offboard"),
            destructive: true,
            ready: !working,
            act: offboard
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
                    Text("\(model.name(of: successor)) becomes the owner of what they owned in the org’s spaces, and takes the mail they had claimed in the mailboxes \(model.name(of: successor)) reads.")
                } else {
                    Text("With nobody to take it, what they owned stays theirs, and can be handed over later by offboarding them again.")
                }
            }
            Section {
                Toggle("Also hand over their own mailbox and My files", isOn: $handOver)
                    .tint(Brand.plum)
                    .disabled(successor == nil)
            } footer: {
                Text("Otherwise they are kept, read-only, and can be handed over later. Handing them over is recorded in the audit log.")
            }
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
struct PhoneAdminNewSpace: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var written = AdminSpaceWritten()
    @State private var working = false

    var body: some View {
        PhoneAdminSheet(
            title: String(localized: "New Space"),
            about: String(localized: "A space holds a team’s channels, documents, files and issue lists. Its Managers decide who is in it."),
            confirm: String(localized: "Create Space"),
            ready: written.valid && !working,
            act: create
        ) {
            Section {
                TextField("Name", text: $written.name)
                TextField("What it is for", text: $written.description, prompt: Text("Optional"))
                Picker("Who can see it", selection: $written.restricted) {
                    Text("Everyone in the org").tag(false)
                    Text("Only those its Managers add").tag(true)
                }
                NavigationLink {
                    PhoneAdminChoices(
                        title: String(localized: "Managers"),
                        choices: [
                            (String(localized: "People"), model.active.map { ($0.id, $0.name) }),
                            (String(localized: "Groups"), model.groups.map { ($0.id, $0.name) }),
                        ],
                        chosen: { written.managers.contains($0) },
                        set: { principal, manages in
                            if manages { written.managers.append(principal) } else { written.managers.removeAll { $0 == principal } }
                        }
                    )
                } label: {
                    LabeledContent("Managers") {
                        Text(verbatim: written.managers.isEmpty ? String(localized: "None") : written.managers.map(model.name(of:)).joined(separator: ", "))
                    }
                }
            }
        }
    }

    private func create() {
        guard written.valid, !working else { return }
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
struct PhoneAdminAddAddress: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let target: AdminAddressTarget
    @State private var local = ""
    @State private var domain = ""
    @State private var working = false

    private var domains: [AdminMailDomain] { model.addressDomains }

    private var valid: Bool { AdminRules.local(local) != nil && domains.contains { $0.name == domain } }

    var body: some View {
        PhoneAdminSheet(
            title: AdminWords.addAddress(for: target),
            about: AdminWords.aboutAddress(for: target, org: model.account?.orgName ?? ""),
            confirm: String(localized: "Add Address"),
            ready: valid && !working,
            act: add
        ) {
            Section {
                PhoneAdminAddressFields(local: $local, domain: $domain, domains: domains, none: false, submit: add)
            } footer: {
                if let note = model.addressDomainsNote { Text(verbatim: note) }
            }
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

/// The fields for an address: what is before the `@`, and the domain after it.
private struct PhoneAdminAddressFields: View {
    @Binding var local: String
    @Binding var domain: String
    let domains: [AdminMailDomain]
    /// Whether no address at all can be chosen, for a mailbox that may get one later.
    let none: Bool
    var submit: () -> Void = {}

    var body: some View {
        if !domain.isEmpty {
            LabeledContent("Address") {
                TextField("Address", text: $local, prompt: Text(verbatim: "name"))
                    .multilineTextAlignment(.trailing)
                    .keyboardType(.emailAddress)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.done)
                    .onSubmit(submit)
            }
        }
        Picker("Domain", selection: $domain) {
            ForEach(domains) { domain in
                Text(verbatim: "@\(domain.name)").tag(domain.name)
            }
            if none || domains.isEmpty { Text("None Yet").tag("") }
        }
    }
}

/// A shared mailbox to make: its name, the group that reads and answers it, its first
/// address, and whether customers' mail to it becomes tickets.
struct PhoneAdminNewMailbox: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var written = AdminMailboxWritten()
    /// What was typed over: until then each is offered from what comes before it.
    @State private var typedAddress = false
    @State private var typedLocal = false
    @State private var typedKey = false
    @State private var working = false

    var body: some View {
        PhoneAdminSheet(
            title: String(localized: "New Shared Mailbox"),
            about: String(localized: "A mailbox that a group reads and answers together, such as support@ or billing@."),
            confirm: String(localized: "Create Mailbox"),
            ready: written.valid && !working,
            act: create
        ) {
            Section {
                TextField("Name", text: $written.name, prompt: Text(verbatim: "Support"))
                    .onChange(of: written.name) { offer() }
                LabeledContent("Its name in Mail") {
                    TextField("Its name in Mail", text: Binding(get: { written.address }, set: { typed in
                        written.address = typed
                        typedAddress = true
                        offer()
                    }), prompt: Text(verbatim: "support"))
                        .multilineTextAlignment(.trailing)
                        .keyboardType(.emailAddress)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                }
                Picker("Read and answered by", selection: $written.group) {
                    Text("Choose a Group").tag("")
                    ForEach(model.groups) { group in
                        Text(verbatim: group.name).tag(group.id)
                    }
                }
            } footer: {
                if model.groups.isEmpty {
                    Text("Make a group first: open someone in People, and choose Groups.")
                }
            }
            Section {
                PhoneAdminAddressFields(local: Binding(get: { written.local }, set: { typed in
                    written.local = typed
                    typedLocal = true
                }), domain: $written.domain, domains: model.addressDomains, none: true)
                Toggle("Customers’ mail becomes tickets", isOn: $written.tickets)
                if written.tickets {
                    LabeledContent("Ticket key") {
                        TextField("Ticket key", text: Binding(get: { written.key }, set: { typed in
                            written.key = typed.uppercased()
                            typedKey = true
                        }), prompt: Text(verbatim: "SUPPORT"))
                            .multilineTextAlignment(.trailing)
                            .textInputAutocapitalization(.characters)
                            .autocorrectionDisabled()
                    }
                }
            } header: {
                Text("Mail from Outside")
            } footer: {
                if let note = model.addressDomainsNote { Text(verbatim: note) }
            }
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

/// A mail domain to add: its name. Its DNS records come next, on its own screen.
struct PhoneAdminAddDomain: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    @State private var working = false

    var body: some View {
        PhoneAdminSheet(
            title: String(localized: "Add a Mail Domain"),
            about: String(localized: "You get the DNS records to set with your DNS provider. Mail is sent and received on the domain once they check out."),
            confirm: String(localized: "Add Domain"),
            ready: !name.trimmed.isEmpty && !working,
            act: add
        ) {
            Section {
                TextField("Domain", text: $name, prompt: Text(verbatim: "example.com"))
                    .keyboardType(.URL)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.done)
                    .onSubmit(add)
            }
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

/// Asking for emergency access (spec 4.11): to which space, for how long, and why.
struct PhoneAdminRequest: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var written = AdminRequestWritten()
    @State private var working = false

    private var spaces: [AdminSpace] {
        AdminRules.spaces(model.spaces ?? [], in: .open)
    }

    var body: some View {
        PhoneAdminSheet(
            title: String(localized: "Request Emergency Access"),
            about: String(localized: "For when the people who can open something cannot be reached. Those who manage it, and every Owner and Admin, are told at once, and everything you do under it is in the audit log."),
            confirm: String(localized: "Send Request"),
            ready: written.valid && !working,
            act: send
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
                    .font(.system(size: 15))
                    .foregroundStyle(.secondary)
                }
            }
        }
    }

    private func send() {
        guard written.valid, !working else { return }
        working = true
        Task {
            let asked = await model.requestAccess(written)
            working = false
            if asked { dismiss() }
        }
    }
}

/// When the server's backups are taken, where they go and how long they are kept (spec 6.9,
/// decision 0190). The server checks what is written, and a bucket's secret is only ever sent
/// to it: it is never read back.
struct PhoneAdminBackups: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var written = AdminBackupsWritten()
    /// Whether the server holds a bucket's secret already, which it keeps unless one is typed.
    @State private var kept = false
    @State private var working = false

    var body: some View {
        PhoneAdminSheet(
            title: String(localized: "Backup Settings"),
            about: String(localized: "The server takes its own backups and checks each one after it is made. The newest good backup is never removed."),
            confirm: String(localized: "Save"),
            ready: written.valid && !working && model.backups != nil,
            act: save
        ) {
            Section("When") {
                Picker("Back up", selection: $written.everyHours) {
                    ForEach(AdminBackupsWritten.schedules, id: \.self) { hours in
                        Text(verbatim: AdminWords.every(hours)).tag(hours)
                    }
                }
                Picker(written.everyHours == 24 ? String(localized: "At") : String(localized: "Counted from"), selection: $written.atHour) {
                    ForEach(0..<24, id: \.self) { hour in
                        Text(verbatim: AdminWords.hour(hour)).tag(hour)
                    }
                }
                .disabled(written.everyHours == 0)
                NavigationLink {
                    PhoneTimeZones(chosen: written.timeZone) { written.timeZone = $0 }
                } label: {
                    LabeledContent("Time zone") { Text(verbatim: written.timeZone) }
                }
                .disabled(written.everyHours == 0)
                Picker("Keep backups for", selection: $written.keepDays) {
                    ForEach(written.keeps, id: \.self) { days in
                        Text(verbatim: AdminWords.keep(days)).tag(days)
                    }
                }
            }
            Section("Where") {
                Picker("Backups go to", selection: $written.toBucket) {
                    Text("A folder on the server").tag(false)
                    Text("An S3 bucket").tag(true)
                }
                if written.toBucket {
                    Group {
                        TextField("Bucket", text: $written.bucket)
                        TextField("Region", text: $written.region)
                        TextField("Service address", text: $written.endpoint, prompt: Text(verbatim: "AWS"))
                            .keyboardType(.URL)
                        TextField("Access key ID", text: $written.accessKeyID)
                            .monospaced()
                    }
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    SecureField("Secret", text: $written.secret, prompt: kept ? Text("Kept. Type a new one to change it.") : nil)
                }
            }
        }
        .onAppear {
            guard let settings = model.backups?.settings else { return }
            written = AdminBackupsWritten(settings)
            kept = settings.place.kind == "s3"
        }
    }

    private func save() {
        guard written.valid, !working else { return }
        working = true
        Task {
            let saved = await model.setBackups(written)
            working = false
            if saved { dismiss() }
        }
    }
}
#endif
