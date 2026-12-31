#if os(macOS)
import SwiftUI

/// People (spec 10.1): everyone in the org, who was invited and who has left, and for the one
/// chosen their role, groups, mail addresses, devices and what can be done with their
/// account. Its fourth list is the shared mailboxes, which groups read and answer.
struct AdminPeople: View {
    @Environment(AdminModel.self) private var model

    var body: some View {
        if model.peopleScope == .mailboxes { mailboxes } else { people }
    }

    private var scopes: some View {
        @Bindable var model = model
        return AdminScopes(scopes: AdminPeopleScope.allCases, chosen: $model.peopleScope) { scope in
            AdminWords.scope(AdminWords.scope(scope), model.count(in: scope))
        }
    }

    /// The shared mailboxes (spec 8.3): each with who reads it and how many addresses it has.
    private var mailboxes: some View {
        let shown = model.shownMailboxes
        let chosen = shown.first { $0.id == model.mailbox } ?? shown.first
        return AdminSplit {
            scopes
            AdminColumns {
                Text("Name").frame(maxWidth: .infinity, alignment: .leading)
                Text("Read By").frame(width: 150, alignment: .leading)
                Text("Addresses").frame(width: 80, alignment: .trailing)
            }
            AdminRows(loaded: model.people != nil, isEmpty: shown.isEmpty, nothing: "No Shared Mailboxes", symbol: "tray.2") {
                ForEach(shown) { mailbox in
                    AdminRow(selected: chosen?.id == mailbox.id) {
                        model.mailbox = mailbox.id
                    } content: {
                        Image(systemName: "tray.2")
                            .font(.system(size: 15, weight: .medium))
                            .foregroundStyle(.secondary)
                            .frame(width: 30)
                            .accessibilityHidden(true)
                        VStack(alignment: .leading, spacing: 1) {
                            HStack(spacing: 6) {
                                Text(verbatim: mailbox.name).font(.system(size: 13.5, weight: .semibold))
                                if mailbox.tickets { Pill(text: String(localized: "Tickets"), tone: Brand.tint) }
                            }
                            Text(verbatim: "\(mailbox.address)@").font(.system(size: 12)).foregroundStyle(.secondary)
                        }
                        .lineLimit(1)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        Text(verbatim: mailbox.group.map(model.name(of:)) ?? "").lineLimit(1).frame(width: 150, alignment: .leading)
                        Text(verbatim: model.addresses(of: mailbox).count.formatted()).foregroundStyle(.secondary).frame(width: 80, alignment: .trailing)
                    }
                    .font(.system(size: 13))
                }
            }
        } detail: {
            if let chosen {
                AdminMailboxDetail(mailbox: chosen).id(chosen.id)
            } else {
                AdminNothingChosen(title: "No Mailbox Selected", symbol: "tray.2")
            }
        }
    }

    private var people: some View {
        let shown = model.shownPeople
        let chosen = shown.first { $0.id == model.person } ?? shown.first
        return AdminSplit {
            scopes
            AdminColumns {
                Text("Name").frame(maxWidth: .infinity, alignment: .leading)
                Text("Role").frame(width: 80, alignment: .leading)
                Text("Groups").frame(width: 150, alignment: .leading)
                Text("Last Seen").frame(width: 80, alignment: .trailing)
            }
            AdminRows(loaded: model.people != nil, isEmpty: shown.isEmpty, nothing: "No One Here", symbol: "person.2") {
                ForEach(shown) { person in
                    AdminRow(selected: chosen?.id == person.id) {
                        model.person = person.id
                    } content: {
                        Avatar(id: person.id, name: person.name, size: 30)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(verbatim: person.name).font(.system(size: 13.5, weight: .semibold))
                            Text(verbatim: model.under(person)).font(.system(size: 12)).foregroundStyle(.secondary)
                        }
                        .lineLimit(1)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        Text(verbatim: AdminWords.role(of: person.roles)).frame(width: 80, alignment: .leading)
                        Text(verbatim: model.groupNames(of: person).joined(separator: ", ")).lineLimit(1).frame(width: 150, alignment: .leading)
                        Text(verbatim: AdminWords.seen(person.lastSeenAt)).foregroundStyle(.secondary).frame(width: 80, alignment: .trailing)
                    }
                    .font(.system(size: 13))
                }
            }
        } detail: {
            if let chosen {
                AdminPersonDetail(person: chosen).id(chosen.id)
            } else {
                AdminNothingChosen(title: "No One Selected", symbol: "person")
            }
        }
    }
}

/// Someone chosen in People.
private struct AdminPersonDetail: View {
    @Environment(AdminModel.self) private var model
    let person: AdminPerson
    @State private var disabling = false
    @State private var revoking: AdminDevice?
    @State private var turningDown: AdminDevice?
    @State private var namingGroup = false
    @State private var groupName = ""

    private var scope: AdminPeopleScope { AdminRules.scope(of: person) }

    /// Their devices that may sign in, or wait to.
    private var devices: [AdminDevice] { model.devices(of: person) }

    var body: some View {
        AdminDetail {
            header
            facts
            if let code = person.code { pending(code) }
            if scope != .left {
                AdminHeading("Mail Addresses")
                AdminAddresses(
                    addresses: model.addresses(of: person),
                    target: .person(person)
                )
                AdminHeading(verbatim: AdminWords.devices(devices.count))
                VStack(spacing: 10) {
                    ForEach(devices) { device in row(device) }
                }
            }
            AdminHeading("Their Account")
            account
        }
        .confirmationDialog(Text("Disable \(person.name)?"), isPresented: $disabling) {
            Button("Disable", role: .destructive) { Task { await model.setActive(false, person) } }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Every device of theirs is signed out at once, and they can no longer sign in. Their work stays.")
        }
        .confirmationDialog(
            Text("Revoke “\(revoking?.name ?? "")”?"),
            isPresented: Binding(get: { revoking != nil }, set: { if !$0 { revoking = nil } }),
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
            presenting: turningDown
        ) { device in
            Button("Turn Down", role: .destructive) { Task { await model.revoke(device) } }
            Button("Cancel", role: .cancel) {}
        } message: { _ in
            Text("It is told it was not approved. To join, it needs a new invitation.")
        }
        .alert("New Group", isPresented: $namingGroup) {
            TextField("Name", text: $groupName)
            Button("Create") {
                let name = groupName
                Task { await model.makeGroup(name, holding: person) }
            }
            .disabled(groupName.trimmed.isEmpty)
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("\(person.name) is put in it.")
        }
    }

    private var header: some View {
        HStack(spacing: 12) {
            Avatar(id: person.id, name: person.name, size: 46)
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: person.name).font(.system(size: 20, weight: .bold, design: .serif))
                ForEach(model.addresses(of: person)) { address in
                    Text(verbatim: address.address)
                        .font(.system(size: 12.5))
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                }
            }
            Spacer(minLength: 0)
            let status = AdminWords.status(of: person)
            Pill(text: status.text, tone: status.tone)
        }
    }

    private var facts: some View {
        Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 18, verticalSpacing: 8) {
            GridRow {
                Text("Role").foregroundStyle(.secondary)
                if model.givesRoles {
                    Picker("Role", selection: Binding(get: { AdminRules.role(of: person.roles) }, set: { role in
                        Task { await model.setRole(role, of: person) }
                    })) {
                        ForEach(AdminRules.roles, id: \.self) { role in
                            Text(verbatim: AdminWords.role(role)).tag(role as String?)
                        }
                        Text(verbatim: AdminWords.role(nil)).tag(nil as String?)
                    }
                    .labelsHidden()
                    .fixedSize()
                } else {
                    // Only an Owner gives and takes org roles: anyone else is told the role.
                    Text(verbatim: AdminWords.role(of: person.roles))
                }
            }
            GridRow {
                Text("Groups").foregroundStyle(.secondary)
                HStack(spacing: 8) {
                    let names = model.groupNames(of: person)
                    Text(verbatim: names.isEmpty ? String(localized: "None") : names.joined(separator: ", "))
                        .fixedSize(horizontal: false, vertical: true)
                    Menu("Change…") {
                        ForEach(model.groups) { group in
                            Toggle(isOn: Binding(get: { person.groups.contains(group.id) }, set: { member in
                                Task { await model.setMember(person, of: group.id, member) }
                            })) {
                                Text(verbatim: group.name)
                            }
                        }
                        if !model.groups.isEmpty { Divider() }
                        Button("New Group…") {
                            groupName = ""
                            namingGroup = true
                        }
                    }
                    .menuStyle(.button)
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .fixedSize()
                }
            }
            GridRow {
                Text("Added").foregroundStyle(.secondary)
                Text(verbatim: AdminWords.day(person.addedAt))
            }
            GridRow {
                Text("Last seen").foregroundStyle(.secondary)
                Text(verbatim: AdminWords.seen(person.lastSeenAt))
            }
        }
        .font(.system(size: 13))
    }

    /// The code that still works for them: their invitation, or one to recover their account.
    /// The code itself was shown once, when it was made.
    private func pending(_ code: AdminPerson.Code) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: "qrcode").foregroundStyle(AdminTone.look).accessibilityHidden(true)
            Text(verbatim: AdminWords.pending(code, for: person))
                .font(.system(size: 12.5))
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 4)
            Button("Withdraw") { Task { await model.withdrawCode(of: person) } }
                .controlSize(.small)
        }
        .padding(11)
        .background(AdminTone.look.opacity(0.1), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 9, style: .continuous).strokeBorder(AdminTone.look.opacity(0.22)))
    }

    private func row(_ device: AdminDevice) -> some View {
        HStack(spacing: 10) {
            Image(systemName: AdminWords.symbol(of: device))
                .font(.system(size: 17))
                .frame(width: 26)
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: device.name).font(.system(size: 13.5, weight: .medium))
                Text(verbatim: AdminWords.kind(of: device)).font(.system(size: 12)).foregroundStyle(.secondary)
            }
            .lineLimit(1)
            Spacer(minLength: 8)
            if device.waiting {
                Button("Approve") { Task { await model.approve(device) } }
                    .controlSize(.small)
                Button("Turn Down…", role: .destructive) { turningDown = device }
                    .controlSize(.small)
            } else {
                Text(verbatim: AdminWords.lastSeen(device.lastSeenAt)).font(.system(size: 12)).foregroundStyle(.secondary).fixedSize()
                Button("Revoke…", role: .destructive) { revoking = device }
                    .controlSize(.small)
            }
        }
    }

    @ViewBuilder private var account: some View {
        VStack(alignment: .leading, spacing: 8) {
            if scope == .left {
                Button("Enable", systemImage: "arrow.uturn.backward") { Task { await model.setActive(true, person) } }
                AdminCaption("They left: their account is disabled, and their work stays. Enabled again, they join with a new code on each device.")
            } else {
                HStack(spacing: 8) {
                    Button(AdminWords.newCode(for: person), systemImage: "key") {
                        Task { await model.issueCode(for: person) }
                    }
                    .help("Make a new code for them, which takes the place of one not yet used")
                }
                HStack(spacing: 8) {
                    Button("Disable…", systemImage: "nosign", role: .destructive) { disabling = true }
                    Button("Offboard…", systemImage: "person.badge.minus", role: .destructive) { model.sheet = .offboard(person) }
                }
                AdminCaption("Disabling signs out every device at once. Their work stays. Offboarding also hands what they owned, and the mail they had claimed, to someone else.")
            }
        }
        .disabled(model.busy)
    }
}
/// The addresses of a mailbox on the org's domains, each with the button that takes it away,
/// and the button that gives it another. Where there is a choice, the one its mail goes out
/// from is chosen here too (spec 8.3).
struct AdminAddresses: View {
    @Environment(AdminModel.self) private var model
    let addresses: [AdminMailAddress]
    let target: AdminAddressTarget
    @State private var removing: AdminMailAddress?

    /// The addresses to choose from to send, if there is a choice.
    private var sending: [AdminMailAddress] { AdminRules.sending(addresses) }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(addresses) { address in
                HStack(spacing: 10) {
                    Image(systemName: "at")
                        .font(.system(size: 13, weight: .medium))
                        .frame(width: 26)
                        .foregroundStyle(.secondary)
                        .accessibilityHidden(true)
                    Text(verbatim: address.address)
                        .font(.system(size: 13.5, weight: .medium))
                        .textSelection(.enabled)
                    Spacer(minLength: 8)
                    Button("Remove…", role: .destructive) { removing = address }
                        .controlSize(.small)
                        .accessibilityLabel(Text("Remove \(address.address)"))
                }
            }
            Button("Add Address…", systemImage: "plus") { model.sheet = .addAddress(target) }
                .controlSize(.small)
            if !sending.isEmpty {
                Picker("Send from", selection: Binding(
                    get: { sending.first(where: \.sends)?.address ?? "" },
                    set: { address in Task { await model.send(from: address) } }
                )) {
                    ForEach(sending) { address in
                        Text(verbatim: address.address).tag(address.address)
                    }
                }
                .pickerStyle(.menu)
                .font(.system(size: 13))
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 4)
            }
            AdminCaption(verbatim: AdminWords.aboutAddresses(of: target, choice: !sending.isEmpty))
        }
        .disabled(model.busy)
        .confirmationDialog(
            Text("Remove “\(removing?.address ?? "")”?"),
            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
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
private struct AdminMailboxDetail: View {
    @Environment(AdminModel.self) private var model
    let mailbox: AdminSharedMailbox
    @State private var renaming = false
    @State private var name = ""
    @State private var keying = false
    @State private var key = ""
    @State private var stopping = false

    var body: some View {
        AdminDetail {
            HStack(spacing: 12) {
                Image(systemName: "tray.2")
                    .font(.system(size: 22, weight: .medium))
                    .foregroundStyle(.secondary)
                    .frame(width: 46, height: 46)
                    .background(Brand.paperShade, in: RoundedRectangle(cornerRadius: 11, style: .continuous))
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: mailbox.name).font(.system(size: 20, weight: .bold, design: .serif))
                    Text(verbatim: "\(mailbox.address)@")
                        .font(.system(size: 12.5))
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                }
                Spacer(minLength: 0)
                if mailbox.tickets { Pill(text: String(localized: "Tickets"), tone: Brand.tint, symbol: "ticket") }
            }
            Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 18, verticalSpacing: 8) {
                GridRow {
                    Text("Name").foregroundStyle(.secondary)
                    HStack(spacing: 8) {
                        Text(verbatim: mailbox.name)
                        Button("Rename…") {
                            name = mailbox.name
                            renaming = true
                        }
                        .controlSize(.small)
                    }
                }
                GridRow {
                    Text("Read and answered by").foregroundStyle(.secondary)
                    HStack(spacing: 8) {
                        Text(verbatim: model.readers(of: mailbox)).fixedSize(horizontal: false, vertical: true)
                        Menu("Change…") {
                            Picker("Read and answered by", selection: Binding(get: { mailbox.group ?? "" }, set: { group in
                                Task { await model.setReaders(group, of: mailbox) }
                            })) {
                                ForEach(model.groups) { group in
                                    Text(verbatim: group.name).tag(group.id)
                                }
                            }
                            .pickerStyle(.inline)
                            .labelsHidden()
                        }
                        .menuStyle(.button)
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                        .fixedSize()
                    }
                }
            }
            .font(.system(size: 13))
            AdminHeading("Mail Addresses")
            AdminAddresses(
                addresses: model.addresses(of: mailbox),
                target: .mailbox(mailbox)
            )
            AdminHeading("Tickets")
            VStack(alignment: .leading, spacing: 8) {
                Toggle("Customers’ mail becomes tickets", isOn: Binding(get: { mailbox.tickets }, set: { on in
                    if on {
                        key = AdminRules.ticketKey(suggestedFor: mailbox.address)
                        keying = true
                    } else {
                        stopping = true
                    }
                }))
                .toggleStyle(.switch)
                .controlSize(.small)
                .font(.system(size: 13))
                if let key = mailbox.ticketKey {
                    AdminFacts(facts: [AdminFact(name: String(localized: "Ticket key"), value: key, mono: true)])
                    AdminCaption("Each conversation with a customer is a ticket, numbered from the key: \(key)-1. It has a status, a priority and whoever took it.")
                } else {
                    AdminCaption("Off, its people claim mail and mark it done, with no numbers or statuses.")
                }
            }
        }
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
            Button("Turn On") {
                let key = key
                Task { await model.setTickets(true, key: key, of: mailbox) }
            }
            .disabled(AdminRules.ticketKey(key) == nil)
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Tickets are numbered after it, as SUPPORT-1: a capital letter, then letters or digits, two to ten in all.")
        }
        .confirmationDialog(Text("Stop making tickets in \(mailbox.name)?"), isPresented: $stopping) {
            Button("Stop Making Tickets", role: .destructive) { Task { await model.setTickets(false, of: mailbox) } }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Customers’ mail to it is then only mail: its people claim it and mark it done.")
        }
    }
}
#endif
