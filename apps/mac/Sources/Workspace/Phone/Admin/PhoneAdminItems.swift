#if os(iOS)
import SwiftUI

/// What is chosen in an area's list (spec 10.1): its facts, and what can be done with it.
/// Beside its list it is what was chosen or, as on the Mac, the list's first; pushed over the
/// list, what was chosen.
struct PhoneAdminItem: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.phoneLayout) private var layout
    let area: AdminArea

    var body: some View {
        let id = layout.pushes ? model.chosen(in: area) : model.shownChoice(in: area)
        switch area {
        case .people where model.peopleScope == .mailboxes:
            if let mailbox = model.mailboxes.first(where: { $0.id == id }) {
                PhoneAdminMailbox(mailbox: mailbox).id(mailbox.id)
            } else {
                nothing("No Mailbox Selected", "tray.2")
            }
        case .people:
            if let person = model.people?.first(where: { $0.id == id }) {
                PhoneAdminPerson(person: person).id(person.id)
            } else {
                nothing("No One Selected", "person")
            }
        case .devices:
            if let device = model.devices?.first(where: { $0.id == id }) {
                PhoneAdminDevice(device: device).id(device.id)
            } else {
                nothing("No Device Selected", "laptopcomputer")
            }
        case .spaces:
            if let space = model.spaces?.first(where: { $0.id == id }) {
                PhoneAdminSpace(space: space).id(space.id)
            } else {
                nothing("No Space Selected", "square.stack.3d.up")
            }
        case .mailDomains:
            if let domain = model.domains?.first(where: { $0.id == id }) {
                PhoneAdminDomain(domain: domain).id(domain.id)
            } else {
                nothing("No Domain Selected", "at")
            }
        case .audit:
            if let entry = model.entries?.first(where: { String($0.seq) == id }) {
                PhoneAdminEntry(entry: entry).id(entry.seq)
            } else {
                nothing("No Row Selected", "list.bullet.rectangle")
            }
        case .emergency:
            if let request = model.requests?.first(where: { $0.id == id }) {
                PhoneAdminRequestPage(request: request).id(request.id)
            } else {
                nothing("No Request Selected", "exclamationmark.shield")
            }
        case .gettingStarted, .policies, .health:
            EmptyView()
        }
    }

    private func nothing(_ title: LocalizedStringKey, _ symbol: String) -> some View {
        ContentUnavailableView(title, systemImage: symbol)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Brand.paper)
    }
}

// MARK: Someone

/// Someone chosen in People: their role, groups and devices, and what can be done with
/// their account.
private struct PhoneAdminPerson: View {
    @Environment(AdminModel.self) private var model
    let person: AdminPerson
    @State private var disabling = false
    @State private var revoking: AdminDevice?
    @State private var turningDown: AdminDevice?

    private var scope: AdminPeopleScope { AdminRules.scope(of: person) }

    var body: some View {
        let devices = model.devices(of: person)
        let groups = model.groupNames(of: person)
        List {
            Section {
                PhoneAdminTop(name: person.name, about: model.addresses(of: person).map(\.address), status: AdminWords.status(of: person)) {
                    Avatar(id: person.id, name: person.name, size: 56)
                }
            }
            Section {
                role
                NavigationLink {
                    PhoneAdminGroups(person: person.id)
                } label: {
                    LabeledContent("Groups") {
                        Text(verbatim: groups.isEmpty ? String(localized: "None") : groups.joined(separator: ", "))
                    }
                }
                LabeledContent("Added") { Text(verbatim: AdminWords.day(person.addedAt)) }
                LabeledContent("Last seen") { Text(verbatim: AdminWords.seen(person.lastSeenAt)) }
            }
            if let code = person.code {
                Section { pending(code) }
            }
            if scope != .left {
                PhoneAdminAddresses(
                    addresses: model.addresses(of: person),
                    target: .person(person)
                )
                Section {
                    ForEach(devices) { device in row(device) }
                } header: {
                    Text(verbatim: AdminWords.devices(devices.count))
                } footer: {
                    if devices.contains(where: { !$0.waiting }) {
                        Text("Swipe a device to revoke it.")
                    }
                }
            }
            account
        }
        .adminPage()
        .navigationTitle(Text(verbatim: person.name))
        .confirmationDialog(Text("Disable \(person.name)?"), isPresented: $disabling, titleVisibility: .visible) {
            Button("Disable", role: .destructive) { Task { await model.setActive(false, person) } }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Every device of theirs is signed out at once, and they can no longer sign in. Their work stays.")
        }
        .confirmationDialog(
            Text("Revoke “\(revoking?.name ?? "")”?"),
            isPresented: Binding(get: { revoking != nil }, set: { if !$0 { revoking = nil } }),
            titleVisibility: .visible,
            presenting: revoking
        ) { device in
            Button("Revoke", role: .destructive) { Task { await model.revoke(device) } }
            Button("Cancel", role: .cancel) {}
        } message: { _ in
            Text("It can never connect again, and it deletes what it holds of the org when it next tries.")
        }
        .confirmationDialog(
            Text("Turn down “\(turningDown?.name ?? "")”?"),
            isPresented: Binding(get: { turningDown != nil }, set: { if !$0 { turningDown = nil } }),
            titleVisibility: .visible,
            presenting: turningDown
        ) { device in
            Button("Turn Down", role: .destructive) { Task { await model.revoke(device) } }
            Button("Cancel", role: .cancel) {}
        } message: { _ in
            Text("It is told it was not approved. To join, it needs a new invitation.")
        }
    }

    /// Their org role: a menu of them for an Owner, who alone gives and takes them, and the
    /// role's name for anyone else.
    @ViewBuilder private var role: some View {
        if model.givesRoles {
            Picker("Role", selection: Binding(get: { AdminRules.role(of: person.roles) }, set: { role in
                Task { await model.setRole(role, of: person) }
            })) {
                ForEach(AdminRules.roles, id: \.self) { role in
                    Text(verbatim: AdminWords.role(role)).tag(role as String?)
                }
                Text(verbatim: AdminWords.role(nil)).tag(nil as String?)
            }
        } else {
            LabeledContent("Role") { Text(verbatim: AdminWords.role(of: person.roles)) }
        }
    }

    /// The code that still works for them: their invitation, or one to recover their account.
    /// The code itself was shown once, when it was made.
    private func pending(_ code: AdminPerson.Code) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: "qrcode").foregroundStyle(AdminTone.look).accessibilityHidden(true)
            Text(verbatim: AdminWords.pending(code, for: person))
                .font(.system(size: 15))
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 4)
            Button("Withdraw") { Task { await model.withdrawCode(of: person) } }
                .buttonStyle(.bordered)
                .controlSize(.small)
                .disabled(model.busy)
        }
        .listRowBackground(AdminTone.look.opacity(0.12))
    }

    /// One of their devices: approved or turned down while it waits, and revoked by a swipe
    /// once it may sign in.
    private func row(_ device: AdminDevice) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                PhoneAdminDeviceLabel(device: device)
                Spacer(minLength: 8)
                if let status = AdminWords.status(of: device, brief: true) {
                    PhoneAdminPill(status: status)
                } else {
                    Text(verbatim: AdminWords.seen(device.lastSeenAt)).font(.system(size: 13)).foregroundStyle(.secondary)
                }
            }
            if device.waiting {
                HStack(spacing: 10) {
                    Button("Approve") { Task { await model.approve(device) } }
                        .buttonStyle(.borderedProminent)
                        .tint(Brand.plum)
                    Button("Turn Down…", role: .destructive) { turningDown = device }
                        .buttonStyle(.bordered)
                }
                .disabled(model.busy)
            }
        }
        .swipeActions {
            if !device.waiting {
                Button("Revoke", role: .destructive) { revoking = device }
            }
        }
        .contextMenu {
            if !device.waiting {
                Button("Revoke…", systemImage: "xmark.circle", role: .destructive) { revoking = device }
            }
        }
    }

    @ViewBuilder private var account: some View {
        if scope == .left {
            Section {
                Button("Enable", systemImage: "arrow.uturn.backward") { Task { await model.setActive(true, person) } }
                    .disabled(model.busy)
            } header: {
                Text("Their Account")
            } footer: {
                Text("They left: their account is disabled, and their work stays. Enabled again, they join with a new code on each device.")
            }
        } else {
            Section("Their Account") {
                Button(AdminWords.newCode(for: person), systemImage: "key") { Task { await model.issueCode(for: person) } }
                    .disabled(model.busy)
            }
            Section {
                Button("Disable…", systemImage: "nosign", role: .destructive) { disabling = true }
                Button("Offboard…", systemImage: "person.badge.minus", role: .destructive) { model.sheet = .offboard(person) }
            } footer: {
                Text("Disabling signs out every device at once. Their work stays. Offboarding also hands what they owned, and the mail they had claimed, to someone else.")
            }
            .disabled(model.busy)
        }
    }
}

/// The groups someone is in, to change: each of the org's ticked while they are in it, and a
/// new one to make with them in it.
private struct PhoneAdminGroups: View {
    @Environment(AdminModel.self) private var model
    /// Whose, by id: they are read again each time a group is changed.
    let person: String
    @State private var naming = false
    @State private var name = ""

    var body: some View {
        if let person = model.people?.first(where: { $0.id == person }) {
            PhoneAdminChoices(
                title: String(localized: "Groups"),
                choices: [("", model.groups.map { ($0.id, $0.name) })],
                chosen: { person.groups.contains($0) },
                set: { group, member in Task { await model.setMember(person, of: group, member) } }
            ) {
                Section {
                    Button("New Group…", systemImage: "plus") {
                        name = ""
                        naming = true
                    }
                }
            }
            .alert("New Group", isPresented: $naming) {
                TextField("Name", text: $name)
                Button("Create") {
                    let name = name
                    Task { await model.makeGroup(name, holding: person) }
                }
                .disabled(name.trimmed.isEmpty)
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("\(person.name) is put in it.")
            }
        }
    }
}

// MARK: Mail addresses and a shared mailbox

/// The addresses of a mailbox on the org's domains: swiped away, and added to. Where there is
/// a choice, the one its mail goes out from is chosen here too (spec 8.3).
private struct PhoneAdminAddresses: View {
    @Environment(AdminModel.self) private var model
    let addresses: [AdminMailAddress]
    let target: AdminAddressTarget
    @State private var removing: AdminMailAddress?

    /// The addresses to choose from to send, if there is a choice.
    private var sending: [AdminMailAddress] { AdminRules.sending(addresses) }

    var body: some View {
        Section {
            ForEach(addresses) { address in
                Label {
                    Text(verbatim: address.address).textSelection(.enabled)
                } icon: {
                    Image(systemName: "at")
                }
                .swipeActions {
                    Button("Remove", role: .destructive) { removing = address }
                }
            }
            Button("Add Address…", systemImage: "plus") { model.sheet = .addAddress(target) }
            if !sending.isEmpty {
                Picker("Send from", selection: Binding(
                    get: { sending.first(where: \.sends)?.address ?? "" },
                    set: { address in Task { await model.send(from: address) } }
                )) {
                    ForEach(sending) { address in
                        Text(verbatim: address.address).tag(address.address)
                    }
                }
            }
        } header: {
            Text("Mail Addresses")
        } footer: {
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: AdminWords.aboutAddresses(of: target, choice: !sending.isEmpty))
                if !addresses.isEmpty { Text("Swipe an address to remove it.") }
            }
        }
        .disabled(model.busy)
        .confirmationDialog(
            Text("Remove “\(removing?.address ?? "")”?"),
            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            titleVisibility: .visible,
            presenting: removing
        ) { address in
            Button("Remove", role: .destructive) { Task { await model.remove(address) } }
            Button("Cancel", role: .cancel) {}
        } message: { _ in
            Text("Mail from outside to it is refused from now on. The mailbox, and the mail in it, stay.")
        }
    }
}

/// A shared mailbox chosen in People: its name, who reads and answers it, its addresses, and
/// whether customers' mail to it becomes tickets.
private struct PhoneAdminMailbox: View {
    @Environment(AdminModel.self) private var model
    let mailbox: AdminSharedMailbox
    @State private var renaming = false
    @State private var name = ""
    @State private var keying = false
    @State private var key = ""
    @State private var stopping = false

    var body: some View {
        List {
            Section {
                PhoneAdminTop(
                    name: mailbox.name,
                    about: ["\(mailbox.address)@"],
                    status: mailbox.tickets ? AdminStatus(text: String(localized: "Tickets"), tone: Brand.tint) : nil
                ) {
                    Image(systemName: "tray.2").font(.system(size: 30, weight: .light)).frame(width: 56).accessibilityHidden(true)
                }
            }
            Section {
                Button {
                    name = mailbox.name
                    renaming = true
                } label: {
                    LabeledContent("Name") { Text(verbatim: mailbox.name) }
                }
                .foregroundStyle(Brand.text)
                Picker("Read and answered by", selection: Binding(get: { mailbox.group ?? "" }, set: { group in
                    Task { await model.setReaders(group, of: mailbox) }
                })) {
                    ForEach(model.groups) { group in
                        Text(verbatim: group.name).tag(group.id)
                    }
                }
                .pickerStyle(.navigationLink)
            } footer: {
                Text(verbatim: model.readers(of: mailbox))
            }
            PhoneAdminAddresses(
                addresses: model.addresses(of: mailbox),
                target: .mailbox(mailbox)
            )
            Section {
                Toggle("Customers’ mail becomes tickets", isOn: Binding(get: { mailbox.tickets }, set: { on in
                    if on {
                        key = AdminRules.ticketKey(suggestedFor: mailbox.address)
                        keying = true
                    } else {
                        stopping = true
                    }
                }))
                if let key = mailbox.ticketKey {
                    LabeledContent("Ticket key") { Text(verbatim: key).monospaced() }
                }
            } header: {
                Text("Tickets")
            } footer: {
                if let key = mailbox.ticketKey {
                    Text("Each conversation with a customer is a ticket, numbered from the key: \(key)-1. It has a status, a priority and whoever took it.")
                } else {
                    Text("Off, its people claim mail and mark it done, with no numbers or statuses.")
                }
            }
        }
        .adminPage()
        .navigationTitle(Text(verbatim: mailbox.name))
        .disabled(model.busy)
        .alert("Rename the Mailbox", isPresented: $renaming) {
            TextField("Name", text: $name)
            Button("Rename") {
                let name = name
                Task { await model.rename(mailbox, to: name) }
            }
            .disabled(name.trimmed.isEmpty)
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Its name in Mail, \(mailbox.address)@, stays.")
        }
        .alert("Ticket Key", isPresented: $keying) {
            TextField("Ticket key", text: $key)
                .textInputAutocapitalization(.characters)
                .autocorrectionDisabled()
            Button("Turn On") {
                let key = key
                Task { await model.setTickets(true, key: key, of: mailbox) }
            }
            .disabled(AdminRules.ticketKey(key) == nil)
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Tickets are numbered after it, as SUPPORT-1: a capital letter, then letters or digits, two to ten in all.")
        }
        .confirmationDialog(Text("Stop making tickets in \(mailbox.name)?"), isPresented: $stopping, titleVisibility: .visible) {
            Button("Stop Making Tickets", role: .destructive) { Task { await model.setTickets(false, of: mailbox) } }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Customers’ mail to it is then only mail: its people claim it and mark it done.")
        }
    }
}

// MARK: A device

/// A device chosen in Devices: approving it, turning it down or revoking it.
private struct PhoneAdminDevice: View {
    @Environment(AdminModel.self) private var model
    let device: AdminDevice
    @State private var revoking = false
    @State private var turningDown = false

    var body: some View {
        let owner = model.name(of: device.user)
        List {
            Section {
                PhoneAdminTop(name: device.name, about: [String(localized: "\(owner)’s device")]) {
                    Image(systemName: AdminWords.symbol(of: device))
                        .font(.system(size: 38, weight: .light))
                        .frame(width: 56)
                        .accessibilityHidden(true)
                }
            }
            if device.waiting {
                Section {
                    PhoneAdminNotice(
                        symbol: "clock",
                        tone: AdminTone.look,
                        lead: String(localized: "This device is waiting for approval."),
                        rest: String(localized: "\(owner) enrolled it with a code. Approve it only if you know it is theirs.")
                    )
                }
            }
            Section {
                PhoneAdminFacts(facts: AdminWords.facts(of: device))
            }
            if device.waiting {
                Section {
                    PhoneAdminDecision(yes: "Approve", no: "Turn Down…") {
                        Task { await model.approve(device) }
                    } refuse: {
                        turningDown = true
                    }
                    .disabled(model.busy)
                }
            } else if !device.revoked {
                Section {
                    Button("Revoke…", systemImage: "xmark.circle", role: .destructive) { revoking = true }
                        .disabled(model.busy)
                } footer: {
                    Text("Revoking stops the device connecting, at once. It deletes what it holds of the org when it next tries to connect.")
                }
            } else {
                Section {} footer: {
                    Text("This device was revoked. It can never connect again; to use it, its person adds it as a new device.")
                }
            }
        }
        .adminPage()
        .navigationTitle(Text(verbatim: device.name))
        .confirmationDialog(Text("Revoke “\(device.name)”?"), isPresented: $revoking, titleVisibility: .visible) {
            Button("Revoke", role: .destructive) { Task { await model.revoke(device) } }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("It can never connect again, and it deletes what it holds of the org when it next tries.")
        }
        .confirmationDialog(Text("Turn down “\(device.name)”?"), isPresented: $turningDown, titleVisibility: .visible) {
            Button("Turn Down", role: .destructive) { Task { await model.revoke(device) } }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("It is told it was not approved. To join, it needs a new invitation.")
        }
    }
}

// MARK: A space

/// A space chosen in Spaces: its Managers, what is known about it, and archiving it.
private struct PhoneAdminSpace: View {
    @Environment(AdminModel.self) private var model
    let space: AdminSpace
    @State private var archiving = false

    var body: some View {
        List {
            Section {
                PhoneAdminTop(name: space.name, about: [String(localized: "Created \(AdminWords.day(space.createdAt))")], status: AdminWords.status(of: space))
                if let description = space.description, !description.isEmpty {
                    Text(verbatim: description)
                        .fixedSize(horizontal: false, vertical: true)
                        .listRowBackground(Color.clear)
                        .listRowInsets(EdgeInsets(top: 0, leading: 4, bottom: 8, trailing: 4))
                }
            }
            Section {
                ForEach(space.managers, id: \.self) { manager in
                    Label {
                        Text(verbatim: model.name(of: manager))
                    } icon: {
                        Avatar(id: manager, name: model.name(of: manager), size: 26)
                    }
                }
                NavigationLink("Change…") {
                    PhoneAdminManagers(space: space.id)
                }
            } header: {
                Text("Managers")
            } footer: {
                if space.managers.isEmpty { Text("Nobody manages this space yet.") }
            }
            Section {
                PhoneAdminFacts(facts: AdminWords.facts(of: space))
            } footer: {
                Text("You see a space’s names, sizes and activity, not what is in it.")
            }
            if space.archived {
                Section {
                    Button("Bring Back", systemImage: "arrow.uturn.backward") { Task { await model.archive(space, false) } }
                        .disabled(model.busy)
                } footer: {
                    Text("An archived space is read-only, with everything in it, until it is brought back.")
                }
            } else if !space.home {
                Section {
                    Button("Archive…", systemImage: "archivebox", role: .destructive) { archiving = true }
                        .disabled(model.busy)
                } footer: {
                    Text("Archiving makes the space read-only. Nothing in it is deleted, and it can be brought back.")
                }
            }
        }
        .adminPage()
        .navigationTitle(Text(verbatim: space.name))
        .confirmationDialog(Text("Archive “\(space.name)”?"), isPresented: $archiving, titleVisibility: .visible) {
            Button("Archive", role: .destructive) { Task { await model.archive(space, true) } }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("It becomes read-only for everyone in it. Nothing in it is deleted, and it can be brought back.")
        }
    }
}

/// Who manages a space, to change: the people who can sign in and the org's groups, each
/// ticked while they do.
private struct PhoneAdminManagers: View {
    @Environment(AdminModel.self) private var model
    /// Which, by id: it is read again each time a Manager is changed.
    let space: String

    var body: some View {
        if let space = model.spaces?.first(where: { $0.id == space }) {
            PhoneAdminChoices(
                title: String(localized: "Managers"),
                choices: [
                    (String(localized: "People"), model.active.map { ($0.id, $0.name) }),
                    (String(localized: "Groups"), model.groups.map { ($0.id, $0.name) }),
                ],
                chosen: { space.managers.contains($0) },
                set: { principal, manages in Task { await model.setManager(principal, of: space, manages) } }
            )
        }
    }
}

// MARK: A mail domain

/// A domain chosen in Mail Domains: the DNS records it needs, what the last check found of
/// each, and the addresses on it.
private struct PhoneAdminDomain: View {
    @Environment(AdminModel.self) private var model
    let domain: AdminMailDomain
    @State private var removing = false

    var body: some View {
        let addresses = AdminRules.addresses(model.addresses, on: domain)
        List {
            Section {
                PhoneAdminTop(name: domain.name, about: [AdminWords.checked(domain)], status: AdminWords.status(of: domain))
            }
            if !AdminRules.verified(domain) {
                Section {
                    PhoneAdminNotice(
                        symbol: "exclamationmark.circle",
                        tone: AdminTone.wrong,
                        lead: String(localized: "Mail cannot be sent from this domain yet."),
                        rest: String(localized: "Set the records marked below with your DNS provider, then check again. Changes can take an hour to appear.")
                    )
                }
            }
            Section("DNS Records") {
                ForEach(domain.records) { record in card(record) }
            }
            Section {
                Button("Check Again", systemImage: "arrow.clockwise") { Task { await model.check(domain) } }
                    .disabled(model.busy)
            }
            Section {
                ForEach(addresses) { address in
                    LabeledContent {
                        Text(verbatim: model.reaches(address))
                    } label: {
                        Text(verbatim: address.address)
                    }
                }
            } header: {
                Text("Addresses")
            } footer: {
                if addresses.isEmpty { Text("No mailbox has an address on this domain yet. Addresses are given in People, to a person or a shared mailbox, once the domain is verified.") }
            }
            Section {
                Button("Remove Domain…", systemImage: "trash", role: .destructive) { removing = true }
                    .disabled(model.busy)
            } footer: {
                Text("Removing a domain stops mail being sent and received on it.")
            }
        }
        .adminPage()
        .navigationTitle(Text(verbatim: domain.name))
        .confirmationDialog(Text("Remove “\(domain.name)”?"), isPresented: $removing, titleVisibility: .visible) {
            Button("Remove", role: .destructive) { Task { await model.remove(domain) } }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Mail is no longer sent or received on it.")
        }
    }

    /// One record: whether the last check found it, where it is published, what to publish
    /// there, and what was found instead.
    private func card(_ record: AdminMailDomain.Record) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                AdminRecordMark(record: record)
                Text(verbatim: AdminWords.record(record.kind)).font(.system(size: 17, weight: .semibold))
                Spacer(minLength: 4)
                Button("Copy") { Clipboard.copy(record.value) }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .accessibilityLabel("Copy the \(AdminWords.record(record.kind)) record’s value")
            }
            Text(verbatim: "\(record.recordType)  \(record.name)")
                .font(.system(size: 13, design: .monospaced))
                .foregroundStyle(.secondary)
                .lineLimit(2)
                .truncationMode(.middle)
                .textSelection(.enabled)
            Text(verbatim: record.value)
                .font(.system(size: 14, design: .monospaced))
                .lineLimit(4)
                .textSelection(.enabled)
            if let found = AdminWords.found(record) {
                Text(verbatim: found)
                    .font(.system(size: 14))
                    .foregroundStyle(AdminTone.found(record))
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
            }
        }
        .padding(.vertical, 2)
    }
}

// MARK: A row of the audit log

/// A row of the audit log, chosen: everything the log recorded of it.
private struct PhoneAdminEntry: View {
    @Environment(AdminModel.self) private var model
    let entry: AdminAuditEntry

    var body: some View {
        let recorded = AdminWords.details(of: entry)
        List {
            Section {
                PhoneAdminTop(
                    name: AdminWords.action(entry.action),
                    about: [AdminWords.moment(entry.at)],
                    status: AdminRules.underEmergency(entry) ? AdminStatus(text: String(localized: "Emergency access"), tone: AdminTone.wrong) : nil
                )
            }
            Section {
                PhoneAdminFacts(facts: model.facts(of: entry))
            } footer: {
                if model.checked(entry) {
                    Label("This row is part of the checked chain. It cannot be changed or deleted.", systemImage: "checkmark.seal")
                }
            }
            if !recorded.isEmpty {
                Section("Recorded with It") {
                    PhoneAdminFacts(facts: recorded.map { AdminFact(name: $0.name, value: $0.value, mono: true) })
                }
            }
        }
        .adminPage()
        .navigationTitle("Audit Row")
    }
}

// MARK: A request for emergency access

/// A request chosen in Emergency Access: why it was asked, and approving, refusing or ending
/// it. The server says who may do each.
private struct PhoneAdminRequestPage: View {
    @Environment(AdminModel.self) private var model
    let request: AdminEmergencyRequest
    @State private var refusing = false
    @State private var ending = false

    var body: some View {
        let state = AdminRules.state(of: request)
        let requester = model.name(of: request.requester)
        let mine = request.requester == model.account?.user
        List {
            Section {
                PhoneAdminTop(
                    name: AdminWords.target(of: request),
                    about: [String(localized: "Asked by \(requester), \(AdminWords.moment(request.requestedAt))")],
                    status: AdminStatus(text: AdminWords.state(state), tone: AdminTone.of(state))
                )
            }
            if let notice = model.notice(of: request) {
                Section {
                    PhoneAdminNotice(symbol: notice.symbol, tone: notice.tone, lead: notice.lead, rest: notice.rest)
                }
            }
            Section("Their Reason") {
                Text(verbatim: request.reason)
                    .italic()
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Section {
                PhoneAdminFacts(facts: model.facts(of: request))
                LabeledContent("Done under it") {
                    Button("Show in Audit") { Task { await model.showAudit(of: request) } }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                }
            }
            Section {
                if state == .waiting, mine {
                    Button("Withdraw Request", systemImage: "arrow.uturn.backward") { Task { await model.end(request) } }
                } else if state == .waiting {
                    PhoneAdminDecision(yes: "Approve", no: "Refuse") {
                        Task { await model.decide(request, approve: true) }
                    } refuse: {
                        refusing = true
                    }
                } else if state == .open {
                    Button("End Access Now", systemImage: "xmark.circle", role: .destructive) { ending = true }
                }
            } footer: {
                Text("Those who manage what it asks for, and every Owner and Admin, were told of this request. Everything done under it is in the audit log.")
            }
            .disabled(model.busy)
        }
        .adminPage()
        .navigationTitle("Request")
        .confirmationDialog(Text("Refuse \(requester)’s request?"), isPresented: $refusing, titleVisibility: .visible) {
            Button("Refuse", role: .destructive) { Task { await model.decide(request, approve: false) } }
            Button("Cancel", role: .cancel) {}
        }
        .confirmationDialog(Text("End \(requester)’s access now?"), isPresented: $ending, titleVisibility: .visible) {
            Button("End Access Now", role: .destructive) { Task { await model.end(request) } }
            Button("Cancel", role: .cancel) {}
        }
    }
}
#endif
