import SwiftUI

// What Admin shows the same on the Mac, the iPhone and the iPad, whatever draws it: its tones,
// how something stands, the facts of what is chosen, what each area's list holds, and the
// order of Health's cards.

/// Admin's tones: good, worth a look, and wrong, each readable on the page in light and dark.
enum AdminTone {
    static let good = Brand.adaptive(light: 0x1F7A4D, dark: 0x6FCB9A)
    static let look = Brand.adaptive(light: 0x8A5A00, dark: 0xF2A93B)
    static let wrong = Brand.adaptive(light: 0xB02A1D, dark: 0xF2917F)

    /// A request's tone: gold for what waits on someone, red while access is open.
    static func of(_ state: AdminEmergencyState) -> Color {
        switch state {
        case .waiting: look
        case .open: wrong
        default: .secondary
        }
    }

    /// What the last check found of a record, in its tone.
    static func found(_ record: AdminMailDomain.Record) -> Color {
        AdminRules.isWrong(record) ? wrong : record.status == "warning" ? look : .secondary
    }
}

/// How something stands, as a small label says it: its words, its tone and its mark.
struct AdminStatus {
    let text: String
    let tone: Color
    var symbol: String?
}

/// A DNS record's mark, by what the last check found of it.
struct AdminRecordMark: View {
    let record: AdminMailDomain.Record

    var body: some View {
        switch record.status {
        case "ok":
            Image(systemName: "checkmark.circle.fill").foregroundStyle(AdminTone.good).accessibilityLabel("Right")
        case "warning":
            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(AdminTone.look).accessibilityLabel("Worth a look")
        case "unchecked":
            Image(systemName: "questionmark.circle").foregroundStyle(.secondary).accessibilityLabel("Not checked yet")
        default:
            Image(systemName: "xmark.circle.fill").foregroundStyle(AdminTone.wrong).accessibilityLabel("Wrong")
        }
    }
}

/// A fact of what is chosen: its name and its value.
struct AdminFact: Identifiable {
    let name: String
    let value: String
    /// Set as the server wrote it: an id, a hash, an action's name.
    var mono = false

    var id: String { name }
}

/// One of Health's cards (spec 10.1).
enum AdminHealthCard: CaseIterable, Identifiable {
    case version, jobs, backups, chain, index, storage

    var id: Self { self }
}

/// How one of Health's cards stands: nothing to say of it, good, worth a look, or wrong.
enum AdminStanding {
    case plain, good, look, wrong

    /// Its place on the page: what has gone wrong first, then what is worth a look.
    var rank: Int {
        switch self {
        case .wrong: 0
        case .look: 1
        case .plain, .good: 2
        }
    }

    /// The label a card wears; none for one with nothing to say.
    var status: AdminStatus? {
        switch self {
        case .wrong: AdminStatus(text: String(localized: "Look at this"), tone: AdminTone.wrong, symbol: "exclamationmark")
        case .look: AdminStatus(text: String(localized: "Look at this"), tone: AdminTone.look, symbol: "exclamationmark")
        case .good: AdminStatus(text: String(localized: "Good"), tone: AdminTone.good, symbol: "checkmark")
        case .plain: nil
        }
    }

    /// A card's border: its tone where it needs someone.
    var border: Color {
        switch self {
        case .wrong: AdminTone.wrong.opacity(0.55)
        case .look: AdminTone.look.opacity(0.55)
        case .plain, .good: Brand.line
        }
    }
}

extension AdminStep.Kind {
    var symbol: String {
        switch self {
        case .server: "server.rack"
        case .joined: "person.badge.key"
        case .backups: "archivebox"
        case .phone: "iphone"
        case .team: "person.badge.plus"
        case .mail: "at"
        case .policies: "slider.horizontal.3"
        }
    }
}

extension AdminWords {
    /// Whether someone is in the org, was invited, or has left.
    static func status(of person: AdminPerson) -> AdminStatus {
        switch AdminRules.scope(of: person) {
        case .people: AdminStatus(text: String(localized: "Active"), tone: AdminTone.good)
        case .invited: AdminStatus(text: String(localized: "Invited"), tone: AdminTone.look)
        // Nobody's: it is the list of shared mailboxes.
        case .left, .mailboxes: AdminStatus(text: String(localized: "Left"), tone: .secondary)
        }
    }

    /// The code that still works for someone: their invitation, or one for another device.
    static func pending(_ code: AdminPerson.Code, for person: AdminPerson) -> String {
        person.enrolled
            ? String(localized: "A code for another device works until \(moment(code.expiresAt)).")
            : String(localized: "Their invitation works until \(moment(code.expiresAt)).")
    }

    /// What issuing someone a new code is called: inviting them again, or helping them back in.
    static func newCode(for person: AdminPerson) -> String {
        AdminRules.scope(of: person) == .invited ? String(localized: "Invite Again…") : String(localized: "Help Them Recover…")
    }

    /// What a device's row says in place of when it was seen, where it waits or was revoked:
    /// in a word, where the row is as narrow as an iPhone's.
    static func status(of device: AdminDevice, brief: Bool = false) -> AdminStatus? {
        if device.waiting {
            return AdminStatus(text: brief ? scope(AdminDevicesScope.waiting) : String(localized: "Waiting for approval"), tone: AdminTone.look, symbol: "clock")
        }
        if device.revoked { return AdminStatus(text: String(localized: "Revoked"), tone: .secondary) }
        return nil
    }

    static func facts(of device: AdminDevice) -> [AdminFact] {
        var facts = [
            AdminFact(name: String(localized: "Kind"), value: platform(device.platform)),
            AdminFact(name: String(localized: "Its key"), value: keyKept(of: device)),
            AdminFact(name: String(localized: "Enrolled"), value: day(device.addedAt)),
            AdminFact(name: String(localized: "Last connected"), value: device.waiting ? String(localized: "Waiting for approval") : seen(device.lastSeenAt)),
        ]
        if let revoked = device.revokedAt {
            facts.append(AdminFact(name: String(localized: "Revoked"), value: day(revoked)))
        }
        return facts
    }

    /// What is known about a space: never what is in it (spec 4.11).
    static func facts(of space: AdminSpace) -> [AdminFact] {
        [
            AdminFact(name: String(localized: "Who can see it"), value: space.open ? String(localized: "Everyone in the org") : String(localized: "Only those it is shared with")),
            AdminFact(name: String(localized: "People"), value: space.people.formatted()),
            AdminFact(name: String(localized: "Items"), value: space.items.formatted()),
            AdminFact(name: String(localized: "Size"), value: size(space.bytes)),
            AdminFact(name: String(localized: "Last active"), value: moment(space.changedAt)),
        ]
    }

    /// How a space stands, where that is worth a label: archived, or the org's home.
    static func status(of space: AdminSpace) -> AdminStatus? {
        if space.archived { return AdminStatus(text: String(localized: "Archived"), tone: .secondary, symbol: "archivebox") }
        if space.home { return AdminStatus(text: String(localized: "The org’s home"), tone: Brand.tint, symbol: "house") }
        return nil
    }

    /// When a domain's records were last looked up.
    static func checked(_ domain: AdminMailDomain) -> String {
        domain.checkedAt.map { String(localized: "Checked \(moment($0))") } ?? String(localized: "Not checked yet")
    }

    /// How a domain stands: verified, how many of its records are wrong, or not yet known.
    static func status(of domain: AdminMailDomain) -> AdminStatus {
        let wrong = AdminRules.wrongRecords(of: domain)
        if AdminRules.verified(domain), wrong == 0 {
            return AdminStatus(text: String(localized: "Verified"), tone: AdminTone.good, symbol: "checkmark")
        }
        if wrong > 0 {
            return AdminStatus(text: String(localized: "\(wrong) records wrong"), tone: AdminTone.wrong, symbol: "xmark")
        }
        return AdminStatus(text: String(localized: "Not verified"), tone: AdminTone.look, symbol: "clock")
    }

    /// What needs someone about the backups, under the line that says how they stand: without
    /// what that line has said already.
    static func warnings(of backups: AdminBackups) -> [String] {
        let said = AdminWords.backups(backups)
        return backups.warnings.map(warning).filter { $0 != said }
    }

    /// How many backups are kept, how large, and for how long.
    static func kept(_ backups: AdminBackups) -> String {
        guard let kept = backups.kept else { return String(localized: "Not counted yet") }
        return line([String(localized: "\(kept.count) backups"), size(kept.bytes), String(localized: "for \(keep(backups.settings.keepDays))")])
    }

    /// How a stopped job failed, under its name.
    static func tried(_ job: AdminJob) -> String {
        line([String(localized: "Tried \(job.attempts) times"), String(localized: "queued \(moment(job.createdAt))")])
    }

    /// What offboarding someone does at once, over the sheet that asks who takes their work.
    static func offboarding(_ person: AdminPerson) -> String {
        person.devices == 0
            ? String(localized: "Their account is disabled, at once. Everything they made stays where it is.")
            : String(localized: "Their account is disabled and their \(person.devices) devices are revoked, at once. Everything they made stays where it is.")
    }

    /// Whether a request for emergency access waits for someone else, as the org's policy has it.
    static func approval(_ policies: AdminPolicies) -> String {
        policies.emergencyApproval
            ? String(localized: "Your org asks another Owner or Admin to approve before you see anything.")
            : String(localized: "Your org asks for no second approver: access opens as soon as you send this.")
    }
}

extension AdminModel {
    // MARK: What each list holds

    /// The people of the scope that is shown, narrowed by what was typed.
    var shownPeople: [AdminPerson] {
        AdminRules.people(people ?? [], in: peopleScope, matching: filter)
    }

    /// The devices of the scope that is shown, narrowed by what was typed, by whose they are.
    var shownDevices: [AdminDeviceGroup] {
        let shown = AdminRules.devices(devices ?? [], in: devicesScope).filter {
            AdminRules.matches(filter, $0.name, name(of: $0.user))
        }
        return AdminRules.groups(of: shown, name: name(of:))
    }

    var shownSpaces: [AdminSpace] {
        AdminRules.spaces(spaces ?? [], in: spacesScope, matching: filter)
    }

    var shownDomains: [AdminMailDomain] {
        (domains ?? []).filter { AdminRules.matches(filter, $0.name) }
    }

    /// The requests that what was typed finds: those before someone now, and those that are over.
    var shownRequests: (now: [AdminEmergencyRequest], history: [AdminEmergencyRequest]) {
        let shown = (requests ?? []).filter {
            AdminRules.matches(filter, name(of: $0.requester), AdminWords.target(of: $0), $0.reason)
        }
        return (shown.filter { AdminRules.isNow($0) }, shown.filter { !AdminRules.isNow($0) })
    }

    /// Whether what was typed finds the org's name, which Policies begins with.
    var showsOrgName: Bool {
        AdminRules.matches(filter, AdminWords.orgName, AdminWords.aboutOrgName, orgName)
    }

    /// The policies of a group that what was typed finds.
    func shown(_ policies: [AdminPolicy]) -> [AdminPolicy] {
        policies.filter { AdminRules.matches(filter, AdminWords.title(of: $0), AdminWords.about($0)) }
    }

    /// How many are in each scope of a list, for the strip over it.
    func count(in scope: AdminPeopleScope) -> Int {
        scope == .mailboxes ? mailboxes.count : (people ?? []).count { AdminRules.scope(of: $0) == scope }
    }

    func count(in scope: AdminDevicesScope) -> Int {
        AdminRules.devices(devices ?? [], in: scope).count
    }

    func count(in scope: AdminSpacesScope) -> Int {
        (spaces ?? []).count { $0.archived == (scope == .archived) }
    }

    // MARK: Someone, and what is theirs

    /// Under someone's name in the list: their address outside the org if they have one, or
    /// when they were added.
    func under(_ person: AdminPerson) -> String {
        addresses(of: person).first?.address ?? String(localized: "Added \(AdminWords.day(person.addedAt))")
    }

    /// The groups someone was put in, by name.
    func groupNames(of person: AdminPerson) -> [String] {
        person.groups.map(name(of:)).sorted()
    }

    /// Someone's devices that may sign in, or wait to.
    func devices(of person: AdminPerson) -> [AdminDevice] {
        (devices ?? []).filter { $0.user == person.id && !$0.revoked }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    // MARK: Mail addresses and shared mailboxes

    /// The org's shared mailboxes, as its directory lists them: it is sent again whenever
    /// one is made or changed, so these are as the server has them.
    var mailboxes: [AdminSharedMailbox] {
        AdminRules.mailboxes(names.mailboxes.values.compactMap(AdminSharedMailbox.init))
    }

    /// The shared mailboxes, narrowed by what was typed.
    var shownMailboxes: [AdminSharedMailbox] {
        AdminRules.mailboxes(mailboxes, matching: filter)
    }

    /// The outside addresses of a shared mailbox.
    func addresses(of mailbox: AdminSharedMailbox) -> [AdminMailAddress] {
        addresses.filter { $0.mailbox == mailbox.id }
    }

    /// Who reads and answers a shared mailbox: its group, and how many people are in it.
    func readers(of mailbox: AdminSharedMailbox) -> String {
        guard let group = mailbox.group else { return String(localized: "Nobody") }
        let members = (people ?? []).count { $0.active && $0.groups.contains(group) }
        return AdminWords.line([name(of: group), AdminWords.people(members)])
    }

    /// The domains an address can be given on: the verified ones.
    var addressDomains: [AdminMailDomain] {
        AdminRules.addressDomains(domains ?? [])
    }

    /// Why no address can be given yet, or which domain is still to be verified: said under
    /// the field for one. Nothing, once every domain is verified.
    var addressDomainsNote: String? {
        let waiting = (domains ?? []).filter { !AdminRules.verified($0) }.map(\.name).sorted()
        if addressDomains.isEmpty {
            return waiting.isEmpty
                ? String(localized: "Add a mail domain first, in Mail Domains.")
                : String(localized: "No mail domain is verified yet: see Mail Domains.")
        }
        guard let first = waiting.first else { return nil }
        return String(localized: "Only verified domains are offered. \(first) is not verified yet: see Mail Domains.")
    }

    /// Whose mailbox an address reaches: a person's own, or a role mailbox by its address
    /// inside the org.
    func reaches(_ address: AdminMailAddress) -> String {
        if let user = address.user { return name(of: user) }
        if let role = address.roleAddress { return "\(role)@" }
        return name(of: address.mailbox)
    }

    // MARK: The audit log and emergency access

    /// The people whose rows the audit log can be narrowed to, by name.
    var auditActors: [Person] {
        names.people.values.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    /// Whether a row is of the chain as it was last checked: before where it broke, if it did.
    func checked(_ entry: AdminAuditEntry) -> Bool {
        guard let chain else { return false }
        return chain.brokenAt.map { entry.seq < $0 } ?? true
    }

    func facts(of entry: AdminAuditEntry) -> [AdminFact] {
        var facts = [AdminFact(name: String(localized: "Who"), value: AdminWords.actor(entry, name: name(of:)))]
        if let subject = AdminWords.subject(of: entry, known: known) {
            facts.append(AdminFact(name: String(localized: "On"), value: subject))
        }
        if let id = AdminRules.emergencyRequest(of: entry), let request = requests?.first(where: { $0.id == id }) {
            facts.append(AdminFact(name: String(localized: "Request"), value: title(of: request)))
        }
        facts.append(AdminFact(name: String(localized: "Action"), value: entry.action, mono: true))
        if let object = entry.object {
            facts.append(AdminFact(name: String(localized: "Object"), value: object, mono: true))
        }
        facts.append(AdminFact(name: String(localized: "Row"), value: entry.seq.formatted()))
        facts.append(AdminFact(name: String(localized: "Hash"), value: AdminWords.grouped(entry.hash), mono: true))
        return facts
    }

    /// A request in a line: who asked, and for what.
    func title(of request: AdminEmergencyRequest) -> String {
        "\(name(of: request.requester)): \(AdminWords.target(of: request))"
    }

    func facts(of request: AdminEmergencyRequest) -> [AdminFact] {
        var facts = [AdminFact(name: String(localized: "Access"), value: String(localized: "Viewer for \(request.hours) hours"))]
        if let by = request.decidedBy, let at = request.decidedAt {
            facts.append(AdminFact(name: String(localized: "Decided by"), value: "\(name(of: by)), \(AdminWords.moment(at))"))
        }
        if let until = request.expiresAt {
            let open = AdminRules.state(of: request) == .open
            facts.append(AdminFact(name: open ? String(localized: "Ends") : String(localized: "Ended"), value: AdminWords.moment(until)))
        }
        return facts
    }

    /// What someone should know of a request before they act on it: that it waits for a
    /// second approver, or that its access is open.
    func notice(of request: AdminEmergencyRequest) -> (symbol: String, tone: Color, lead: String, rest: String)? {
        let requester = name(of: request.requester)
        switch AdminRules.state(of: request) {
        case .waiting:
            return ("clock", AdminTone.look, String(localized: "This request needs a second approver."), String(localized: "Your org asks another Owner or Admin to approve before \(requester) sees anything."))
        case .open:
            guard let until = request.expiresAt else { return nil }
            return ("eye", AdminTone.wrong, String(localized: "Access is open."), String(localized: "\(requester) can read what it asks for until \(AdminWords.moment(until))."))
        default:
            return nil
        }
    }

    // MARK: Health

    /// Whether what a card shows has been read.
    func has(_ card: AdminHealthCard) -> Bool {
        switch card {
        case .version: version != nil
        case .jobs: jobs != nil
        case .backups: backups != nil
        case .chain: chain != nil && chainChecked != nil
        case .index, .storage: health != nil
        }
    }

    func standing(of card: AdminHealthCard) -> AdminStanding {
        switch card {
        case .version:
            switch version.map(AdminRules.upgradeStage) {
            case .failed: .wrong
            case .running, .ready, .command: .look
            case .current, .done, nil: .good
            }
        case .jobs: jobs?.isEmpty == false ? .wrong : .good
        case .backups: AdminRules.backupsWarn(backups) ? .wrong : .good
        case .chain: AdminRules.chainBroken(chain) ? .wrong : .good
        case .index: health?.indexBehind == 0 ? .good : .plain
        case .storage: .plain
        }
    }

    /// The label a card wears: its standing's, but for an upgrade, which says how it goes.
    func status(of card: AdminHealthCard) -> AdminStatus? {
        if card == .version, let version {
            switch AdminRules.upgradeStage(version) {
            case .running: return AdminStatus(text: String(localized: "Upgrading"), tone: Brand.tint, symbol: "arrow.up")
            case .failed: return AdminStatus(text: String(localized: "Failed"), tone: AdminTone.wrong, symbol: "xmark")
            default: break
            }
        }
        return standing(of: card).status
    }

    /// The upgrade under way, if one is.
    var upgrading: AdminUpgrade? {
        if case .running(let upgrade) = version.map(AdminRules.upgradeStage) { upgrade } else { nil }
    }

    /// Whether any of Health has been read.
    var healthRead: Bool { health != nil || version != nil || backups != nil }

    /// Health's cards that have been read: those that need someone first, each kind in its
    /// own order.
    var healthCards: [AdminHealthCard] {
        AdminHealthCard.allCases.enumerated()
            .filter { has($0.element) }
            .sorted { (standing(of: $0.element).rank, $0.offset) < (standing(of: $1.element).rank, $1.offset) }
            .map(\.element)
    }

    /// How many of the server's jobs are due or running.
    var jobsWaiting: Int {
        health?.jobs.reduce(0) { $0 + $1.waiting } ?? 0
    }

    // MARK: Getting Started

    /// What a step's button does that is Admin's own: the sheet that does it, or the area
    /// where it is done. A code for the person's phone is their own devices' to show, which
    /// each screen does for itself.
    func begin(_ step: AdminStep.Kind) {
        switch step {
        case .server, .joined, .phone: break
        case .backups: sheet = .backups
        case .team: sheet = .invite
        case .mail:
            Task {
                await show(.mailDomains)
                sheet = .addDomain
            }
        case .policies: Task { await show(.policies) }
        }
    }
}

/// Asks the audit log again once what narrows it has changed and stayed so for a moment: the
/// words typed, and who and what was chosen. The area reads the log as it opens.
struct AdminAuditSearching: ViewModifier {
    @Environment(AdminModel.self) private var model
    /// What the log was last asked for.
    @State private var asked: AdminAuditQuery?

    func body(content: Content) -> some View {
        content.task(id: model.auditQuery) {
            guard let last = asked else {
                asked = model.auditQuery
                return
            }
            guard last != model.auditQuery else { return }
            try? await Task.sleep(for: .milliseconds(300))
            guard !Task.isCancelled else { return }
            asked = model.auditQuery
            await model.searchAudit()
        }
    }
}
