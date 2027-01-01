import Foundation
import Observation

/// What Admin asks of the core: each of its requests is one call to the server, which decides
/// it (crates/scribant-bridge/src/admin.rs).
protocol AdminAsking: AnyObject {
    /// Sends a request about the org's account, and gives the core's answer as it came: a
    /// line of JSON whose `ok` is the answer.
    func ask(_ op: String, _ parameters: [String: Any]) async throws -> Data
}

extension Core: AdminAsking {
    func ask(_ op: String, _ parameters: [String: Any]) async throws -> Data {
        try await answer(begin(op, parameters))
    }
}

/// Admin's window (spec 10.1): the areas the person's org roles let them see, what the server
/// says of the one that is shown, and what they do there. Nothing is live or kept on the
/// device: an area is read when it is shown, read again after each thing done in it, and
/// when the person asks.
@Observable
final class AdminModel {
    /// What a sheet over the window is for.
    enum Sheet: Identifiable {
        case invite
        /// A code just issued for someone there is, shown once.
        case code(AdminPerson, AdminInvitation)
        case offboard(AdminPerson)
        /// An address on one of the org's domains, for someone's mailbox or a shared one.
        case addAddress(AdminAddressTarget)
        case newMailbox
        case newSpace, renameOrg, addDomain, requestAccess, backups

        var id: String {
            switch self {
            case .invite: "invite"
            case .code(let person, _): "code-\(person.id)"
            case .offboard(let person): "offboard-\(person.id)"
            case .addAddress(let target): "address-\(target.id)"
            case .newMailbox: "mailbox"
            case .newSpace: "space"
            case .renameOrg: "rename-org"
            case .addDomain: "domain"
            case .requestAccess: "request"
            case .backups: "backups"
            }
        }
    }

    /// Something done that is worth saying once it is done.
    struct Notice: Equatable {
        let title: String
        let message: String
    }

    /// The area that is shown; none for someone with no org role.
    private(set) var area: AdminArea?
    /// What was typed in the sidebar's field: it narrows the area's list, and the audit log
    /// is searched for it.
    var filter = ""
    var peopleScope = AdminPeopleScope.people
    var devicesScope = AdminDevicesScope.all
    var spacesScope = AdminSpacesScope.open
    /// What is chosen in each area's list, by id.
    var person: String?
    /// The shared mailbox chosen in People's Mailboxes.
    var mailbox: String?
    var device: String?
    var space: String?
    var domain: String?
    var entry: Int?
    var request: String?
    /// Whose rows of the audit log are read, and of which action; everyone's and all, if none.
    var auditActor: String?
    var auditAction: String?

    private(set) var people: [AdminPerson]?
    private(set) var devices: [AdminDevice]?
    private(set) var spaces: [AdminSpace]?
    private(set) var policies: AdminPolicies?
    private(set) var domains: [AdminMailDomain]?
    private(set) var addresses: [AdminMailAddress] = []
    /// The audit log's rows that match, newest first, as far as they have been read.
    private(set) var entries: [AdminAuditEntry]?
    /// Whether the log has earlier rows that match.
    private(set) var moreEntries = false
    private(set) var chain: AdminAuditChain?
    /// When the server last walked the chain for this window.
    private(set) var chainChecked: Date?
    private(set) var requests: [AdminEmergencyRequest]?
    private(set) var health: AdminHealth?
    private(set) var version: AdminServerVersion?
    private(set) var backups: AdminBackups?
    private(set) var jobs: [AdminJob]?

    /// The first of it has been read.
    private(set) var loaded = false
    /// How many things the person asked for are being done.
    private var working = 0
    var busy: Bool { working > 0 }
    var failure: String?
    var notice: Notice?
    var sheet: Sheet?

    private(set) var account: Account?
    private(set) var names = Names()
    private var core: (any AdminAsking)?
    /// Whether the server did not answer when an upgrade was last asked after.
    private(set) var serverAway = false
    /// The roles whose areas were last read.
    private var followed: [String]?
    private var readingMore = false

    // MARK: Starting

    /// Shows `account`'s org, asked of the server through `core`; with no account, shows
    /// nothing. `names` says which org roles the person holds, which decide what there is.
    func use(_ core: (any AdminAsking)?, _ account: Account?, names: Names) async {
        guard let core, let account else {
            reset()
            return
        }
        if self.account?.id == account.id, self.core === core {
            self.account = account
            return
        }
        reset()
        self.core = core
        self.account = account
        self.names = names
        await follow()
    }

    private func reset() {
        core = nil
        account = nil
        followed = nil
        forget()
    }

    /// Lets go of everything read and chosen.
    private func forget() {
        area = nil
        filter = ""
        peopleScope = .people
        devicesScope = .all
        spacesScope = .open
        person = nil
        mailbox = nil
        device = nil
        space = nil
        domain = nil
        entry = nil
        request = nil
        auditActor = nil
        auditAction = nil
        people = nil
        devices = nil
        spaces = nil
        policies = nil
        domains = nil
        addresses = []
        entries = nil
        moreEntries = false
        chain = nil
        chainChecked = nil
        requests = nil
        health = nil
        version = nil
        backups = nil
        jobs = nil
        loaded = false
        failure = nil
        notice = nil
        sheet = nil
    }

    /// The org roles the person holds.
    var roles: [String] { names.orgRoles }

    /// The areas the person's roles let them see: none without an org role.
    var areas: [AdminArea] { core == nil ? [] : AdminRules.areas(for: roles) }

    /// Whether Getting Started is listed: for who runs the org, until one of them hides it.
    var showsStarted: Bool { areas.contains(.gettingStarted) && policies?.startedHidden == false }

    /// Reads what the person's roles let them see: as Admin starts, and again when their
    /// roles change, which its window tells it. Someone who holds no role is shown nothing,
    /// and nothing is asked of the server for them.
    func follow() async {
        guard core != nil else { return }
        let roles = roles
        guard roles != followed else { return }
        followed = roles
        let areas = areas
        guard !areas.isEmpty else {
            forget()
            return
        }
        guard areas.contains(.people) else {
            // An Auditor: the audit log alone.
            forget()
            area = .audit
            loaded = await read(parts(of: .audit))
            return
        }
        // Whether Getting Started is hidden says which area comes first.
        loaded = await read([.policies])
        if area.map({ areas.contains($0) }) != true || (area == .gettingStarted && !showsStarted) {
            area = showsStarted ? .gettingStarted : .people
        }
        guard loaded, let area else { return }
        await read(Self.each(parts(of: area) + Self.counted))
    }

    /// Reads again what is shown, and what the sidebar counts.
    func refresh() async {
        failure = nil
        guard loaded, let area else {
            followed = nil
            await follow()
            return
        }
        await read(Self.each(parts(of: area) + (areas.contains(.people) ? Self.counted : [])))
    }

    /// Shows an area, and reads it. Getting Started is no area to go to once it is hidden.
    func show(_ area: AdminArea) async {
        guard areas.contains(area), area != self.area, area != .gettingStarted || showsStarted else { return }
        self.area = area
        filter = ""
        await read(parts(of: area))
    }

    // MARK: Reading

    /// What is read of the server, each in one request.
    private enum Part: Hashable {
        case people, devices, spaces, policies, domains, addresses, audit, chain, requests, health, version, backups, jobs
    }

    /// What the sidebar counts and Getting Started goes by, for who runs the org.
    private static let counted: [Part] = [.devices, .requests, .domains, .jobs, .backups, .version, .people, .chain]

    private static func each(_ parts: [Part]) -> [Part] {
        var seen = Set<Part>()
        return parts.filter { seen.insert($0).inserted }
    }

    private func parts(of area: AdminArea) -> [Part] {
        switch area {
        case .gettingStarted: [.policies, .people, .devices, .domains, .backups, .version]
        // The domains say where an address can be given.
        case .people: [.people, .devices, .addresses, .domains]
        case .devices: [.devices, .people]
        case .spaces: [.spaces]
        case .policies: [.policies]
        case .mailDomains: [.domains, .addresses]
        // The chain is walked once for the window, and again when the person asks.
        case .audit: chain == nil ? [.audit, .chain] : [.audit]
        case .emergency: [.requests, .spaces, .policies]
        case .health: [.health, .version, .backups, .jobs, .chain]
        }
    }

    /// The org this was reading for has gone: its answer is dropped.
    private struct Gone: Error {}

    /// Asks the server for something, and reads its answer as `T`.
    private func answer<T: Decodable>(_ op: String, _ parameters: [String: Any] = [:], as type: T.Type = T.self) async throws -> T {
        try Core.decoder.decode(Answer<T>.self, from: try await raw(op, parameters)).ok
    }

    /// Asks the server to do something whose answer says nothing.
    private func send(_ op: String, _ parameters: [String: Any] = [:]) async throws {
        _ = try await raw(op, parameters)
    }

    private func raw(_ op: String, _ parameters: [String: Any]) async throws -> Data {
        guard let core else { throw Gone() }
        let data = try await core.ask(op, parameters)
        guard self.core === core else { throw Gone() }
        return data
    }

    /// Reads parts of what the server says, one after another. Whether all were read; if one
    /// was not, why is said, and the rest are left as they were.
    @discardableResult
    private func read(_ parts: [Part]) async -> Bool {
        do {
            for part in parts { try await read(part) }
            return true
        } catch is Gone {
            return false
        } catch {
            failure = error.said
            return false
        }
    }

    private func read(_ part: Part) async throws {
        switch part {
        case .people: people = try await answer("adminPeople")
        case .devices: devices = try await answer("adminDevices")
        case .spaces: spaces = try await answer("adminSpaces")
        case .policies: policies = try await answer("adminPolicies")
        case .domains: domains = try await answer("adminDomains")
        case .addresses: addresses = try await answer("adminAddresses")
        case .requests: requests = try await answer("adminEmergency")
        case .health: health = try await answer("adminHealth")
        case .version: version = try await answer("adminVersion")
        case .backups: backups = try await answer("adminBackups")
        case .jobs: jobs = try await answer("adminJobs")
        case .chain:
            chain = try await answer("adminAuditChain")
            chainChecked = .now
        case .audit:
            let asked = auditQuery
            var parameters = asked.parameters
            parameters["limit"] = AdminRules.auditPage
            let page: [AdminAuditEntry] = try await answer("adminAudit", parameters)
            // What was asked has changed since: the answer to that is on its way.
            guard asked == auditQuery else { return }
            entries = page
            moreEntries = page.count == AdminRules.auditPage
        }
    }

    // MARK: What is shown

    /// What has been read that the sidebar counts.
    private var whatCounts: AdminRules.Read {
        AdminRules.Read(
            devices: devices ?? [], requests: requests ?? [], domains: domains ?? [], jobs: jobs ?? [],
            backups: backups, version: version, chain: chain
        )
    }

    /// How many things wait in an area, for the sidebar.
    func count(of area: AdminArea) -> AdminCount {
        AdminRules.count(of: area, in: whatCounts)
    }

    /// How many things wait in all the person's areas, for the mark that opens Admin on the
    /// iPhone.
    var waiting: AdminCount {
        core == nil ? AdminCount() : AdminRules.waiting(for: roles, in: whatCounts)
    }

    /// Whether the person gives and takes org roles: an Owner alone.
    var givesRoles: Bool { AdminRules.givesRoles(roles) }

    /// Whether the person may change the org's name: an Owner alone.
    var renamesOrg: Bool { AdminRules.renamesOrg(roles) }

    /// The org's name: the directory's, which follows a rename.
    var orgName: String { names.orgName.isEmpty ? account?.orgName ?? "" : names.orgName }

    /// What the window says under an area's name: how much it holds, and what waits in it.
    var subtitle: String {
        switch area {
        case .gettingStarted:
            let steps = steps
            return String(localized: "\(steps.count(where: \.done)) of \(steps.count) done")
        case .people where peopleScope == .mailboxes:
            return AdminWords.mailboxes(mailboxes.count)
        case .people:
            guard let people else { return "" }
            let invited = people.count { AdminRules.scope(of: $0) == .invited }
            return AdminWords.line([AdminWords.people(people.count { AdminRules.scope(of: $0) == .people })] + (invited > 0 ? [String(localized: "\(invited) invited")] : []))
        case .devices:
            guard let devices else { return "" }
            let waiting = devices.count(where: \.waiting)
            return AdminWords.line([AdminWords.devices(devices.count { !$0.revoked })] + (waiting > 0 ? [String(localized: "\(waiting) waiting for approval")] : []))
        case .spaces:
            guard let spaces else { return "" }
            let archived = spaces.count(where: \.archived)
            return AdminWords.line([String(localized: "\(spaces.count - archived) open")] + (archived > 0 ? [String(localized: "\(archived) archived")] : []))
        case .policies:
            return String(localized: "Every change is recorded in the audit log")
        case .mailDomains:
            guard let domains, !domains.isEmpty else { return "" }
            return String(localized: "\(domains.count(where: AdminRules.verified)) of \(domains.count) verified")
        case .audit:
            return chain.map { AdminWords.rows($0.rows) } ?? ""
        case .emergency:
            guard let requests else { return "" }
            let waiting = requests.count { AdminRules.state(of: $0) == .waiting }
            let open = requests.count { AdminRules.state(of: $0) == .open }
            return AdminWords.line((waiting > 0 ? [String(localized: "\(waiting) waiting")] : []) + (open > 0 ? [String(localized: "\(open) open now")] : []))
        case .health:
            return AdminWords.things(count(of: .health).count)
        case nil:
            return ""
        }
    }

    /// Getting Started's steps, by what has been read.
    var steps: [AdminStep] {
        AdminRules.steps(backups: backups, devices: devices ?? [], people: people ?? [], domains: domains ?? [], policies: policies, me: account?.user ?? "")
    }

    /// What to call someone, or a group: by what Admin read, then the org's directory.
    func name(of id: String) -> String {
        people?.first { $0.id == id }?.name ?? names.name(of: id)
    }

    /// Who or what an id names, of what Admin has read and the directory lists; nil for
    /// anything else, which is not guessed at.
    func known(_ id: String) -> String? {
        if let person = people?.first(where: { $0.id == id }) { return person.name }
        if let person = names.people[id] { return person.name }
        if let group = names.groups[id] { return group.name }
        if let space = spaces?.first(where: { $0.id == id }) { return space.name }
        return devices?.first { $0.id == id }?.name
    }

    /// The groups someone can be put in: the org's, by name, without All Members.
    var groups: [DirectoryGroup] {
        names.groups.values.filter { $0.everyone != true }.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    /// The people who can sign in, by name: who a space's Manager or a leaver's successor can be.
    var active: [AdminPerson] {
        (people ?? []).filter(\.active).sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    /// The outside addresses of someone's own mailbox.
    func addresses(of person: AdminPerson) -> [AdminMailAddress] {
        addresses.filter { $0.user == person.id }
    }

    // MARK: Doing things

    /// Does something the person asked for, then reads again what it changed. What it gave,
    /// or nil if it could not be done, which is said.
    @discardableResult
    private func act<T>(_ changed: [Part], _ work: () async throws -> T) async -> T? {
        guard core != nil else { return nil }
        working += 1
        defer { working -= 1 }
        do {
            let done = try await work()
            await read(changed)
            return done
        } catch is Gone {
            return nil
        } catch {
            let said = error.said
            // As the server has it, whatever was shown while it was asked.
            await read(changed)
            failure = said
            return nil
        }
    }

    // MARK: People

    /// Invites someone by name, then gives them the org role and puts them in the groups
    /// chosen for them. Their invitation, to give them: it is shown this once.
    func invite(_ name: String, role: String? = nil, groups: [String] = []) async -> AdminInvitation? {
        let invited: AdminInvited? = await act([.people]) { try await answer("adminInvite", ["name": name.trimmed]) }
        guard let invited else { return nil }
        peopleScope = .invited
        person = invited.user
        if role != nil || !groups.isEmpty {
            // If one of these is refused it is said, and they are invited all the same.
            await act([.people]) {
                if let role { try await send("adminSetRole", ["person": invited.user, "role": role, "held": true]) }
                for group in groups {
                    try await send("adminSetGroupMember", ["group": group, "member": invited.user, "memberOf": true])
                }
            }
        }
        return invited.invitation
    }

    /// Issues a new code for someone there is, to recover their account or add a device:
    /// shown this once, in a sheet.
    func issueCode(for person: AdminPerson) async {
        let invitation: AdminInvitation? = await act([.people]) { try await answer("adminIssueCode", ["person": person.id]) }
        if let invitation { sheet = .code(person, invitation) }
    }

    /// Withdraws the code that still works for someone.
    func withdrawCode(of person: AdminPerson) async {
        await act([.people]) { try await send("adminWithdrawCode", ["person": person.id]) }
    }

    /// Disables someone, which signs out every device of theirs, or enables them again.
    func setActive(_ active: Bool, _ person: AdminPerson) async {
        await act([.people, .devices]) { try await send("adminSetActive", ["person": person.id, "active": active]) }
    }

    /// Gives someone an org role, or takes it from them.
    func setRole(_ role: String, held: Bool, of person: AdminPerson) async {
        await act([.people]) { try await send("adminSetRole", ["person": person.id, "role": role, "held": held]) }
    }

    /// Makes someone hold one org role, or none: the one chosen is given, then the others
    /// they held are taken. The server says whether the person may, each time.
    func setRole(_ role: String?, of person: AdminPerson) async {
        await act([.people]) {
            if let role, !person.roles.contains(role) {
                try await send("adminSetRole", ["person": person.id, "role": role, "held": true])
            }
            for other in person.roles where other != role {
                try await send("adminSetRole", ["person": person.id, "role": other, "held": false])
            }
        }
    }

    /// Puts someone in a group, or takes them out.
    func setMember(_ person: AdminPerson, of group: String, _ member: Bool) async {
        await act([.people]) { try await send("adminSetGroupMember", ["group": group, "member": person.id, "memberOf": member]) }
    }

    /// Makes a group, with someone in it.
    func makeGroup(_ name: String, holding person: AdminPerson) async {
        await act([.people]) {
            let group: String = try await answer("adminCreateGroup", ["name": name.trimmed])
            try await send("adminSetGroupMember", ["group": group, "member": person.id, "memberOf": true])
        }
    }

    /// Offboards someone who leaves (spec 10.3): they are disabled and their devices revoked.
    /// A successor, if there is one, takes what they owned; handing over their own mailbox
    /// and files as well needs a successor to hand them to. Whether it was done.
    func offboard(_ person: AdminPerson, successor: AdminPerson?, handOver: Bool) async -> Bool {
        var parameters: [String: Any] = ["person": person.id]
        if let successor {
            parameters["successor"] = successor.id
            parameters["handOver"] = handOver
        }
        let done: AdminOffboarded? = await act([.people, .devices]) { try await answer("adminOffboard", parameters) }
        guard let done else { return false }
        notice = Notice(title: AdminWords.offboarded(person.name), message: AdminWords.offboarded(done, to: successor?.name))
        return true
    }

    // MARK: Devices

    /// Approves a device that waits.
    func approve(_ device: AdminDevice) async {
        await act([.devices, .people]) { try await send("adminApproveDevice", ["device": device.id]) }
    }

    /// Revokes a device, or turns down one that waits: it can never connect.
    func revoke(_ device: AdminDevice) async {
        await act([.devices, .people]) { try await send("adminRevokeDevice", ["device": device.id]) }
    }

    // MARK: Spaces

    /// Makes a space, and names its Managers. Whether it was made.
    func makeSpace(_ written: AdminSpaceWritten) async -> Bool {
        guard written.valid else { return false }
        var parameters: [String: Any] = ["name": written.name.trimmed, "restricted": written.restricted]
        if !written.description.trimmed.isEmpty { parameters["description"] = written.description.trimmed }
        let made: String? = await act([.spaces]) {
            let space: String = try await answer("adminCreateSpace", parameters)
            for manager in written.managers {
                try await send("adminAppointManager", ["space": space, "principal": manager])
            }
            return space
        }
        guard let made else { return false }
        spacesScope = .open
        space = made
        return true
    }

    /// Makes someone, or a group, a Manager of a space, or takes that from them.
    func setManager(_ principal: String, of space: AdminSpace, _ manages: Bool) async {
        await act([.spaces]) {
            try await send(manages ? "adminAppointManager" : "adminDismissManager", ["space": space.id, "principal": principal])
        }
    }

    /// Archives a space, which makes it read-only, or brings it back.
    func archive(_ space: AdminSpace, _ archived: Bool) async {
        await act([.spaces]) { try await send("adminArchiveSpace", ["space": space.id, "archived": archived]) }
    }

    // MARK: Policies

    /// Sets a policy. It shows as set at once, and as the server has it once that is read.
    func set(_ policy: AdminPolicy, to value: AdminPolicyValue) async {
        guard let now = policies?[policy], now != value else { return }
        policies?[policy] = value
        await act([.policies]) { try await send("adminSetPolicy", ["policy": policy.rawValue, "value": value.any]) }
    }

    /// Changes the org's name, which every device then shows as its directory comes. Whether it
    /// was changed.
    func renameOrg(to name: String) async -> Bool {
        guard !name.trimmed.isEmpty else { return false }
        guard name.trimmed != orgName else { return true }
        return await act([]) { try await send("adminRenameOrg", ["name": name.trimmed]) } != nil
    }

    /// Hides Getting Started, for everyone who runs the org.
    func hideStarted() async {
        policies?.startedHidden = true
        if area == .gettingStarted { area = .people }
        await act(Self.each([.policies] + parts(of: .people))) {
            try await send("adminSetPolicy", ["policy": "startedHidden", "value": true])
        }
    }

    // MARK: Mail domains

    /// Adds a mail domain, whose DNS records its detail then shows. Whether it was added.
    func addDomain(_ name: String) async -> Bool {
        let added: AdminMailDomain? = await act([.domains]) { try await answer("adminAddDomain", ["name": name.trimmed.lowercased()]) }
        guard let added else { return false }
        domain = added.id
        return true
    }

    /// Looks a domain's DNS records up again.
    func check(_ domain: AdminMailDomain) async {
        await act([.domains]) { try await send("adminCheckDomain", ["name": domain.name]) }
    }

    func remove(_ domain: AdminMailDomain) async {
        await act([.domains, .addresses]) { try await send("adminRemoveDomain", ["name": domain.name]) }
    }

    // MARK: Mail addresses and shared mailboxes

    /// Gives someone's mailbox, or a shared one, an address on one of the org's domains.
    /// Whether it was given.
    func addAddress(_ local: String, at domain: String, to target: AdminAddressTarget) async -> Bool {
        guard let local = AdminRules.local(local) else { return false }
        var parameters: [String: Any] = ["address": "\(local)@\(domain)"]
        switch target {
        case .person(let person): parameters["user"] = person.id
        case .mailbox(let mailbox): parameters["mailbox"] = mailbox.id
        }
        let added: AdminMailAddress? = await act([.addresses]) { try await answer("adminAddAddress", parameters) }
        return added != nil
    }

    /// Chooses the address its mailbox's mail goes out from.
    func send(from address: String) async {
        await act([.addresses]) { try await send("adminSendFrom", ["address": address]) }
    }

    /// Takes an address away. Its mailbox, and the mail in it, stay.
    func remove(_ address: AdminMailAddress) async {
        await act([.addresses]) { try await send("adminRemoveAddress", ["address": address.address]) }
    }

    /// Makes a shared mailbox, then gives it the address and the tickets that were asked for
    /// with it. Whether the mailbox was made: if what follows could not be done, why is
    /// said, and the mailbox is there to do it to.
    func makeMailbox(_ written: AdminMailboxWritten) async -> Bool {
        guard written.valid, let address = AdminRules.mailboxAddress(written.address) else { return false }
        let made: String? = await act([]) {
            try await answer("adminCreateMailbox", ["address": address, "name": written.name.trimmed, "group": written.group])
        }
        guard let made else { return false }
        peopleScope = .mailboxes
        mailbox = made
        await act([.addresses]) {
            if !written.domain.isEmpty, let local = AdminRules.local(written.local) {
                let _: AdminMailAddress = try await answer("adminAddAddress", ["address": "\(local)@\(written.domain)", "mailbox": made])
            }
            if written.tickets, let key = AdminRules.ticketKey(written.key) {
                try await send("adminUpdateMailbox", ["mailbox": made, "support": true, "ticketKey": key])
            }
        }
        return true
    }

    /// Gives a shared mailbox another name.
    func rename(_ mailbox: AdminSharedMailbox, to name: String) async {
        guard !name.trimmed.isEmpty else { return }
        await act([]) { try await send("adminUpdateMailbox", ["mailbox": mailbox.id, "name": name.trimmed]) }
    }

    /// Has another group read and answer a shared mailbox: its members then read all of its
    /// mail, and the group before no longer does.
    func setReaders(_ group: String, of mailbox: AdminSharedMailbox) async {
        guard group != mailbox.group else { return }
        await act([]) { try await send("adminUpdateMailbox", ["mailbox": mailbox.id, "group": group]) }
    }

    /// Has customers' mail to a shared mailbox become tickets, numbered after `key`, or
    /// stops that.
    func setTickets(_ on: Bool, key: String? = nil, of mailbox: AdminSharedMailbox) async {
        var parameters: [String: Any] = ["mailbox": mailbox.id, "support": on]
        if on {
            guard let key = key.flatMap(AdminRules.ticketKey) else { return }
            parameters["ticketKey"] = key
        }
        await act([]) { try await send("adminUpdateMailbox", parameters) }
    }

    // MARK: Audit

    /// Which rows of the log are read: what was typed, and who and what was chosen.
    var auditQuery: AdminAuditQuery {
        AdminAuditQuery(text: filter, actor: auditActor, action: auditAction)
    }

    /// Reads the log again, from its newest row: what narrows it has changed.
    func searchAudit() async {
        await read([.audit])
    }

    /// Reads the page of rows before those shown.
    func readMoreAudit() async {
        guard moreEntries, !readingMore, let last = entries?.last else { return }
        readingMore = true
        defer { readingMore = false }
        let asked = auditQuery
        var parameters = asked.parameters
        parameters["limit"] = AdminRules.auditPage
        parameters["before"] = last.seq
        do {
            let page: [AdminAuditEntry] = try await answer("adminAudit", parameters)
            guard asked == auditQuery, entries?.last?.seq == last.seq else { return }
            entries?.append(contentsOf: page)
            moreEntries = page.count == AdminRules.auditPage
        } catch is Gone {
        } catch {
            failure = error.said
        }
    }

    /// Has the server walk the audit chain again.
    func checkChain() async {
        await act([.chain]) {}
    }

    /// Writes the rows that match to a file, oldest first, a line of JSON each, as the server
    /// gave them. The export is itself recorded in the log. How many rows were written.
    @discardableResult
    func exportAudit(to file: URL) async -> Int? {
        let asked = auditQuery
        let count: Int? = await act([.audit]) {
            var pages: [[[String: Any]]] = []
            var before: Int?
            while true {
                var parameters = asked.parameters
                parameters["limit"] = AdminRules.exportPage
                parameters["export"] = true
                if let before { parameters["before"] = before }
                let answer = try JSONSerialization.jsonObject(with: try await raw("adminAudit", parameters)) as? [String: Any]
                guard let page = answer?["ok"] as? [[String: Any]] else {
                    throw Core.Failure(message: String(localized: "the audit log could not be read"))
                }
                guard let last = page.last?["seq"] as? Int else { break }
                before = last
                pages.append(page)
                if page.count < AdminRules.exportPage { break }
            }
            // Newest first is how it is read; the file runs oldest first, as a log does.
            var lines = Data()
            var count = 0
            for row in pages.reversed().flatMap({ $0.reversed() }) {
                lines.append(try JSONSerialization.data(withJSONObject: row, options: [.sortedKeys, .withoutEscapingSlashes]))
                lines.append(0x0A)
                count += 1
            }
            try lines.write(to: file, options: .atomic)
            return count
        }
        if let count {
            notice = Notice(title: String(localized: "The Audit Log Was Exported"), message: AdminWords.exported(count, to: file.lastPathComponent))
        }
        return count
    }

    /// Shows the audit log's rows that name a request for emergency access: what was done
    /// under it.
    func showAudit(of request: AdminEmergencyRequest) async {
        guard areas.contains(.audit) else { return }
        area = .audit
        auditActor = nil
        auditAction = nil
        filter = request.id
        await read(parts(of: .audit))
    }

    // MARK: Emergency access

    /// Asks for emergency access to a space (spec 4.11). Whether it was asked.
    func requestAccess(_ written: AdminRequestWritten) async -> Bool {
        guard written.valid else { return false }
        let asked: AdminEmergencyRequest? = await act([.requests]) {
            try await answer("adminRequestEmergency", ["object": written.object, "reason": written.reason.trimmed, "hours": written.hours])
        }
        guard let asked else { return false }
        request = asked.id
        return true
    }

    /// Approves or refuses a request that waits.
    func decide(_ request: AdminEmergencyRequest, approve: Bool) async {
        await act([.requests]) { try await send("adminDecideEmergency", ["request": request.id, "approve": approve]) }
    }

    /// Takes back a request that waits, or closes access that is open.
    func end(_ request: AdminEmergencyRequest) async {
        await act([.requests]) { try await send("adminEndEmergency", ["request": request.id]) }
    }

    // MARK: Health

    /// Asks for the server to be upgraded to `release`, the one that was read about.
    func upgrade(to release: String) async {
        serverAway = false
        await act([.version]) { try await send("adminUpgrade", ["version": release]) }
    }

    /// Follows an upgrade while it is under way and Health is shown. The server is away for part
    /// of it, which is no failure to tell of: it is asked again until it answers.
    func followUpgrade() async {
        while upgrading != nil, !Task.isCancelled {
            try? await Task.sleep(for: .seconds(2))
            if Task.isCancelled { return }
            do {
                try await read(.version)
                serverAway = false
            } catch is Gone {
                return
            } catch {
                serverAway = true
            }
        }
    }

    /// Asks the backup service for a backup now.
    func backUpNow() async {
        await act([.backups]) { try await send("adminBackUpNow") }
    }

    /// Changes when backups are taken, where they go and how long they are kept. Whether
    /// they were changed.
    func setBackups(_ written: AdminBackupsWritten) async -> Bool {
        guard written.valid else { return false }
        return await act([.backups]) { try await send("adminSetBackups", written.parameters) } != nil
    }

    /// Runs a job that stopped again.
    func retry(_ job: AdminJob) async {
        await act([.jobs, .health]) { try await send("adminRetryJob", ["job": job.id]) }
    }
}
