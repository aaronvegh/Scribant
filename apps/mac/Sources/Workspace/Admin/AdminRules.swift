import Foundation

/// One of Admin's areas (spec 10.1): what its sidebar lists.
enum AdminArea: String, CaseIterable, Identifiable {
    case gettingStarted, people, devices, spaces, policies, mailDomains, audit, emergency, health

    var id: String { rawValue }

    var symbol: String {
        switch self {
        case .gettingStarted: "checklist"
        case .people: "person.2"
        case .devices: "laptopcomputer.and.iphone"
        case .spaces: "square.stack.3d.up"
        case .policies: "slider.horizontal.3"
        case .mailDomains: "at"
        case .audit: "list.bullet.rectangle"
        case .emergency: "exclamationmark.shield"
        case .health: "waveform.path.ecg"
        }
    }

    /// The sidebar's two groups: the org itself, and what watches over it.
    static let organisation: [AdminArea] = [.people, .devices, .spaces, .policies, .mailDomains]
    static let oversight: [AdminArea] = [.audit, .emergency, .health]
}

/// How many things wait in an area, as the sidebar counts them: gold for what someone should
/// do, red (`urgent`) for what has gone wrong.
struct AdminCount: Equatable {
    var count = 0
    var urgent = false
}

/// Which of the people an area's list shows.
enum AdminPeopleScope: String, CaseIterable, Identifiable {
    /// Who can sign in and has joined; who was invited and has not joined yet; who has left.
    case people, invited, left
    /// The shared mailboxes, which groups read and answer (spec 8.3): not people, but made,
    /// named and given addresses here, as people are.
    case mailboxes

    var id: String { rawValue }
}

enum AdminDevicesScope: String, CaseIterable, Identifiable {
    /// Every device that may sign in or waits to; those that wait; those revoked.
    case all, waiting, revoked

    var id: String { rawValue }
}

enum AdminSpacesScope: String, CaseIterable, Identifiable {
    /// Those in use, and those archived.
    case open, archived

    var id: String { rawValue }
}

/// What became of a request for emergency access, as it stands now.
enum AdminEmergencyState: Equatable {
    case waiting, open, refused, withdrawn, ended
}

/// One of the policies Admin sets (spec 10.2), by the name `adminSetPolicy` takes.
enum AdminPolicy: String, CaseIterable, Identifiable {
    case deviceApproval, softwareKeys, wipeDays, maxDevices
    case spaceCreation, externalMail, externalPreviews, mailReceipts
    case trashDays, emergencyApproval, mobilePush

    var id: String { rawValue }

    /// Its name in the audit log, and where the server says who changed it: `device_approval`.
    var logName: String {
        rawValue.reduce(into: "") { name, letter in
            if letter.isUppercase { name += "_" + letter.lowercased() } else { name.append(letter) }
        }
    }

    /// The page's groups, in its order.
    static let devices: [AdminPolicy] = [.deviceApproval, .softwareKeys, .wipeDays, .maxDevices]
    static let sharing: [AdminPolicy] = [.spaceCreation, .externalMail, .externalPreviews, .mailReceipts]
    static let keeping: [AdminPolicy] = [.trashDays, .emergencyApproval, .mobilePush]
}

/// What a policy is set to: on or off, a number or none, or one of its words.
enum AdminPolicyValue: Hashable {
    case on(Bool)
    case number(Int?)
    case word(String)

    /// As `adminSetPolicy` takes it.
    var any: Any {
        switch self {
        case .on(let on): on
        case .number(let number): number ?? NSNull()
        case .word(let word): word
        }
    }
}

extension AdminPolicies {
    /// A policy's value. Setting one of another kind changes nothing.
    subscript(policy: AdminPolicy) -> AdminPolicyValue {
        get {
            switch policy {
            case .deviceApproval: .on(deviceApproval)
            case .softwareKeys: .on(softwareKeys)
            case .wipeDays: .number(wipeDays)
            case .maxDevices: .number(maxDevices)
            case .spaceCreation: .word(spaceCreation)
            case .externalMail: .word(externalMail)
            case .externalPreviews: .on(externalPreviews)
            case .mailReceipts: .on(mailReceipts)
            case .trashDays: .number(trashDays)
            case .emergencyApproval: .on(emergencyApproval)
            case .mobilePush: .on(mobilePush)
            }
        }
        set {
            switch (policy, newValue) {
            case (.deviceApproval, .on(let on)): deviceApproval = on
            case (.softwareKeys, .on(let on)): softwareKeys = on
            case (.wipeDays, .number(let days)): wipeDays = days
            case (.maxDevices, .number(let most)): maxDevices = most
            case (.spaceCreation, .word(let who)): spaceCreation = who
            case (.externalMail, .word(let who)): externalMail = who
            case (.externalPreviews, .on(let on)): externalPreviews = on
            case (.mailReceipts, .on(let on)): mailReceipts = on
            case (.trashDays, .number(let days?)): trashDays = days
            case (.emergencyApproval, .on(let on)): emergencyApproval = on
            case (.mobilePush, .on(let on)): mobilePush = on
            default: break
            }
        }
    }

    /// Who last changed a policy, if anyone has.
    func change(of policy: AdminPolicy) -> Changed? {
        changed.first { $0.policy == policy.logName }
    }
}

/// One of an owner's devices' groups in Devices: the devices of one person.
struct AdminDeviceGroup: Equatable, Identifiable {
    let owner: String
    let name: String
    let devices: [AdminDevice]

    var id: String { owner }
}

/// One of Getting Started's steps, and whether what the server says shows it done.
struct AdminStep: Equatable, Identifiable {
    enum Kind: String, CaseIterable {
        case server, joined, backups, phone, team, mail, policies
    }

    let kind: Kind
    let done: Bool

    var id: String { kind.rawValue }
}

/// What Admin shows of what it read, worked out apart from the core and the window: tested on
/// its own. The server decides who may do what; nothing here does.
enum AdminRules {
    /// The org roles, the one that may do most first (spec 4.11).
    static let roles = ["owner", "admin", "auditor"]

    /// The areas someone sees: an Owner or an Admin all of them, an Auditor the audit log
    /// alone, and anyone else none (spec 10.1).
    static func areas(for roles: [String]) -> [AdminArea] {
        if roles.contains("owner") || roles.contains("admin") { return AdminArea.allCases }
        if roles.contains("auditor") { return [.audit] }
        return []
    }

    /// The role someone is shown to hold: of those they hold, the one that may do most. None
    /// is a Member.
    static func role(of roles: [String]) -> String? {
        Self.roles.first(where: roles.contains)
    }

    /// Whether someone who holds `roles` gives and takes org roles: only an Owner appoints
    /// Owners, Admins and Auditors (spec 4.11), and the server refuses anyone else. Whoever
    /// may not is shown a person's role, and no menu of them.
    static func givesRoles(_ roles: [String]) -> Bool {
        roles.contains("owner")
    }

    /// Whether someone who holds `roles` changes the org's name: only an Owner does (spec 10.1),
    /// and the server refuses anyone else. Whoever may not is shown the name alone.
    static func renamesOrg(_ roles: [String]) -> Bool {
        roles.contains("owner")
    }

    /// The apps the iPad's switcher and its Go menu hold for someone who holds `roles`: the
    /// org's apps, and Admin after them for whoever has any of it. The iPhone's tab bar holds
    /// the org's apps alone, and Admin opens over them.
    static func apps(_ apps: [ScribantApp], for roles: [String]) -> [ScribantApp] {
        areas(for: roles).isEmpty ? apps : apps + [.admin]
    }

    /// Whether words someone typed are found in any of a row's.
    static func matches(_ text: String, _ fields: String?...) -> Bool {
        let sought = text.trimmed
        guard !sought.isEmpty else { return true }
        return fields.contains { $0?.localizedStandardContains(sought) == true }
    }

    // MARK: What the sidebar counts

    /// What has been read that the sidebar counts.
    struct Read: Equatable {
        var devices: [AdminDevice] = []
        var requests: [AdminEmergencyRequest] = []
        var domains: [AdminMailDomain] = []
        var jobs: [AdminJob] = []
        var backups: AdminBackups?
        var version: AdminServerVersion?
        var chain: AdminAuditChain?
    }

    /// What waits in an area: devices to approve, requests for emergency access to decide,
    /// mail domains whose records are wrong, and what Health says needs someone.
    static func count(of area: AdminArea, in read: Read, now: Date = .now) -> AdminCount {
        switch area {
        case .devices:
            AdminCount(count: read.devices.count(where: \.waiting))
        case .emergency:
            AdminCount(count: read.requests.count { state(of: $0, now: now) == .waiting })
        case .mailDomains:
            urgent(read.domains.count { wrongRecords(of: $0) > 0 })
        case .health:
            health(read)
        default:
            AdminCount()
        }
    }

    /// What waits in all of Admin, for the mark that opens it on the iPhone: what the areas
    /// someone sees count, together, and urgent if any of it is. Nothing for an Auditor, whose
    /// one area counts nothing, or for anyone with no org role.
    static func waiting(for roles: [String], in read: Read, now: Date = .now) -> AdminCount {
        areas(for: roles).reduce(into: AdminCount()) { all, area in
            let count = count(of: area, in: read, now: now)
            all.count += count.count
            all.urgent = all.urgent || count.urgent
        }
    }

    /// How many of Health's cards need looking at. It is urgent when something has gone
    /// wrong: a job stopped, the backups warn, the audit chain is broken, or an upgrade failed. A release that
    /// waits is only worth a look.
    static func health(_ read: Read) -> AdminCount {
        let failed = upgradeFailed(read.version)
        let wrong = [!read.jobs.isEmpty, backupsWarn(read.backups), chainBroken(read.chain), failed].count { $0 }
        let waits = read.version?.waiting != nil && !failed
        return AdminCount(count: wrong + (waits ? 1 : 0), urgent: wrong > 0)
    }

    /// What the Server Version card is about. An upgrade under way comes first. One that failed is
    /// told of until a later release waits, and one that worked until the next one does.
    static func upgradeStage(_ version: AdminServerVersion) -> AdminUpgradeStage {
        if let upgrade = version.upgrade {
            switch upgrade.outcome {
            case nil:
                return .running(upgrade)
            case "done":
                if version.waiting == nil, upgrade.version == version.version { return .done(upgrade) }
            default:
                // The server has just started again, and may not have read its feed yet.
                if version.version == upgrade.from, version.waiting.map({ $0.version == upgrade.version }) ?? true { return .failed(upgrade) }
            }
        }
        guard version.waiting != nil else { return .current }
        return version.canUpgrade == true ? .ready : .command
    }

    static func upgradeFailed(_ version: AdminServerVersion?) -> Bool {
        if case .failed = version.map(upgradeStage) { true } else { false }
    }

    /// The steps of an upgrade under way. The server is away only while a version starts, so one
    /// that does not answer (`away`) has come that far, whatever was last heard of it.
    static func steps(of upgrade: AdminUpgrade, away: Bool) -> [AdminUpgradeStep] {
        var at = ["backup": 0, "fetch": 1, "start": 2, "back": 3][upgrade.step ?? ""] ?? 0
        if away { at = max(at, 2) }
        var names = [
            String(localized: "Take a backup and check it"),
            String(localized: "Fetch \(upgrade.version)"),
            String(localized: "Start the new version"),
        ]
        if at == 3 { names.append(String(localized: "Go back to \(upgrade.from)")) }
        return names.enumerated().map { AdminUpgradeStep(name: $1, state: $0 < at ? .done : $0 == at ? .now : .next) }
    }

    /// A count of what has gone wrong: urgent, if there is any.
    private static func urgent(_ count: Int) -> AdminCount {
        AdminCount(count: count, urgent: count > 0)
    }

    static func backupsWarn(_ backups: AdminBackups?) -> Bool {
        backups.map { !$0.warnings.isEmpty } ?? false
    }

    static func chainBroken(_ chain: AdminAuditChain?) -> Bool {
        chain?.brokenAt != nil
    }

    // MARK: People

    static func scope(of person: AdminPerson) -> AdminPeopleScope {
        if !person.active { return .left }
        return person.enrolled ? .people : .invited
    }

    /// A scope's people, by name, narrowed by what was typed.
    static func people(_ people: [AdminPerson], in scope: AdminPeopleScope, matching text: String = "") -> [AdminPerson] {
        people
            .filter { self.scope(of: $0) == scope && matches(text, $0.name) }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    // MARK: Mail addresses and shared mailboxes

    /// The domains an address can be given on: those that are verified, by name. Mail is
    /// not sent from any other (spec 6.8).
    static func addressDomains(_ domains: [AdminMailDomain]) -> [AdminMailDomain] {
        domains.filter(verified).sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    /// What is written before an address's `@`, as it is asked for: lower case, with no
    /// space around it; nil if it is empty or could not be one. The server decides the rest.
    static func local(_ written: String) -> String? {
        let local = written.trimmed.lowercased()
        guard !local.isEmpty, !local.contains("@"), !local.contains(where: \.isWhitespace) else { return nil }
        return local
    }

    /// A shared mailbox's name in Mail, as it is asked for: lower-case letters, digits, `.`,
    /// `_` and `-` (spec 8.3), without the `@` it is shown with; nil if it is not one.
    static func mailboxAddress(_ written: String) -> String? {
        let address = written.trimmed.lowercased().trimmingCharacters(in: CharacterSet(charactersIn: "@"))
        let allowed = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyz0123456789._-")
        guard !address.isEmpty, address.unicodeScalars.allSatisfy(allowed.contains) else { return nil }
        return address
    }

    /// The name in Mail to offer for a mailbox called `name`: "Customer Support" is
    /// `customer-support`.
    static func mailboxAddress(suggestedFor name: String) -> String {
        let folded = name.trimmed.lowercased().folding(options: .diacriticInsensitive, locale: nil)
        let words = folded.split { !($0.isASCII && ($0.isLetter || $0.isNumber)) }
        return words.joined(separator: "-")
    }

    /// A ticket key, as it is asked for: a capital letter, then capital letters or digits,
    /// two to ten in all (decision 0103); nil if it is not one.
    static func ticketKey(_ written: String) -> String? {
        let key = written.trimmed.uppercased()
        guard (2...10).contains(key.count), key.first?.isLetter == true,
              key.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber) })
        else { return nil }
        return key
    }

    /// The ticket key to offer for a mailbox at `address`: `support` is `SUPPORT`.
    static func ticketKey(suggestedFor address: String) -> String {
        let letters = address.uppercased().filter { $0.isASCII && ($0.isLetter || $0.isNumber) }
        return String(letters.drop { !$0.isLetter }.prefix(10))
    }

    /// The shared mailboxes, by their name in Mail, narrowed by what was typed.
    static func mailboxes(_ mailboxes: [AdminSharedMailbox], matching text: String = "") -> [AdminSharedMailbox] {
        mailboxes
            .filter { matches(text, $0.name, $0.address) }
            .sorted { $0.address.localizedStandardCompare($1.address) == .orderedAscending }
    }

    // MARK: Devices

    static func devices(_ devices: [AdminDevice], in scope: AdminDevicesScope) -> [AdminDevice] {
        switch scope {
        case .all: devices.filter { !$0.revoked }
        case .waiting: devices.filter(\.waiting)
        case .revoked: devices.filter(\.revoked)
        }
    }

    /// Devices grouped by whose they are (spec 10.1): the people with a device that waits
    /// first, then by name; and each person's that wait first, then by name.
    static func groups(of devices: [AdminDevice], name: (String) -> String) -> [AdminDeviceGroup] {
        let ordered = { (first: String, second: String) in first.localizedStandardCompare(second) == .orderedAscending }
        return Dictionary(grouping: devices, by: \.user)
            .map { owner, theirs in
                AdminDeviceGroup(owner: owner, name: name(owner), devices: theirs.sorted {
                    $0.waiting != $1.waiting ? $0.waiting : ($0.name == $1.name ? $0.id < $1.id : ordered($0.name, $1.name))
                })
            }
            .sorted { first, second in
                let waits = (first.devices.contains(where: \.waiting), second.devices.contains(where: \.waiting))
                if waits.0 != waits.1 { return waits.0 }
                return first.name == second.name ? first.owner < second.owner : ordered(first.name, second.name)
            }
    }

    // MARK: Spaces

    static func spaces(_ spaces: [AdminSpace], in scope: AdminSpacesScope, matching text: String = "") -> [AdminSpace] {
        spaces
            .filter { $0.archived == (scope == .archived) && matches(text, $0.name, $0.description) }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    // MARK: Policies

    /// What a policy can be set to from its menu, with what it is now among them; none for
    /// one that is on or off.
    static func choices(for policy: AdminPolicy, now value: AdminPolicyValue) -> [AdminPolicyValue] {
        let offered: [AdminPolicyValue] = switch policy {
        case .wipeDays: [.number(30), .number(60), .number(90), .number(nil)]
        case .maxDevices: [.number(nil), .number(2), .number(3), .number(5), .number(10)]
        case .trashDays: [.number(7), .number(30), .number(90)]
        case .spaceCreation: [.word("members"), .word("admins")]
        case .externalMail: [.word("members"), .word("admins"), .word("nobody")]
        default: []
        }
        return offered.isEmpty || offered.contains(value) ? offered : offered + [value]
    }

    /// Whether a policy is set less safely than it starts (spec 10.2), which the page says:
    /// a device that is never wiped, however long it stays away.
    static func lessSafe(_ policy: AdminPolicy, _ value: AdminPolicyValue) -> Bool {
        policy == .wipeDays && value == .number(nil)
    }

    // MARK: Mail domains

    /// How many of a domain's records the last check found missing or wrong.
    static func wrongRecords(of domain: AdminMailDomain) -> Int {
        domain.records.count { isWrong($0) }
    }

    static func isWrong(_ record: AdminMailDomain.Record) -> Bool {
        ["missing", "wrong", "failed"].contains(record.status)
    }

    /// Whether the last check found every record working: mail is sent from the domain.
    static func verified(_ domain: AdminMailDomain) -> Bool {
        domain.verifiedAt != nil
    }

    /// The addresses on a domain.
    static func addresses(_ addresses: [AdminMailAddress], on domain: AdminMailDomain) -> [AdminMailAddress] {
        addresses.filter { $0.address.lowercased().hasSuffix("@" + domain.name.lowercased()) }
    }

    /// The addresses of a mailbox its mail could go out from, where there is a choice of them.
    static func sending(_ addresses: [AdminMailAddress]) -> [AdminMailAddress] {
        let able = addresses.filter(\.verified)
        return able.count > 1 ? able : []
    }

    // MARK: Audit

    /// The actions the audit log's filter offers: those an Owner, Admin or Auditor looks for.
    static let auditActions = [
        "user_created", "user_disabled", "user_enabled", "user_offboarded", "org_role_assigned", "org_role_removed",
        "enrolment_code_issued", "enrolment_code_withdrawn", "device_enrolled", "device_approved", "device_refused",
        "device_revoked", "member_added", "member_removed", "grant", "revoke", "policy_changed", "org_renamed",
        "emergency_access_requested", "emergency_access", "emergency_access_refused", "emergency_access_ended",
        "trash", "purge", "audit_exported", "backups_changed", "mail_domain_added", "mail_domain_removed",
    ]

    /// Whether a row is of emergency access: asking for it, deciding it, or something done
    /// while it reached what was done to, which the log tags with the request (spec 4.11).
    static func underEmergency(_ entry: AdminAuditEntry) -> Bool {
        entry.action.hasPrefix("emergency_access") || emergencyRequest(of: entry) != nil
    }

    /// The request for emergency access a row was done under, if it was.
    static func emergencyRequest(of entry: AdminAuditEntry) -> String? {
        guard case .object(let details) = entry.details else { return nil }
        for key in ["emergency", "request"] {
            if case .string(let request)? = details[key] { return request }
        }
        return nil
    }

    /// How many rows a page of the log asks for, and an export's page (the server's most).
    static let auditPage = 100
    static let exportPage = 1000

    // MARK: Emergency access

    /// How a request stands now: one that opened and has run out has ended, whether or not
    /// anyone closed it.
    static func state(of request: AdminEmergencyRequest, now: Date = .now) -> AdminEmergencyState {
        switch request.state {
        case "waiting": .waiting
        case "granted": request.expiresAt.map { $0 > now } ?? true ? .open : .ended
        case "refused": .refused
        case "withdrawn": .withdrawn
        default: .ended
        }
    }

    /// Whether a request is still before someone: it waits, or its access is open.
    static func isNow(_ request: AdminEmergencyRequest, now: Date = .now) -> Bool {
        [.waiting, .open].contains(state(of: request, now: now))
    }

    /// How long access may be asked for, in hours.
    static let emergencyHours = [1, 8, 24]

    // MARK: Getting Started

    /// Getting Started's steps, each done or not by what was read: the server answers and the
    /// person is in; backups have a schedule and a good one was made; they have a phone or a
    /// tablet enrolled; the org has more than one person; a mail domain's records are right;
    /// and someone has changed a policy.
    static func steps(
        backups: AdminBackups?, devices: [AdminDevice], people: [AdminPerson], domains: [AdminMailDomain],
        policies: AdminPolicies?, me: String
    ) -> [AdminStep] {
        AdminStep.Kind.allCases.map { kind in
            let done = switch kind {
            case .server, .joined: true
            case .backups: backups.map { $0.settings.everyHours != 0 && $0.lastGood != nil } ?? false
            case .phone: devices.contains { $0.user == me && $0.state == "active" && ["ios", "ipados", "android"].contains($0.platform) }
            case .team: people.count > 1
            case .mail: domains.contains(where: verified)
            // Hiding this list is kept as a policy too, and is not looking them over.
            case .policies: policies?.changed.contains { $0.policy != "started_hidden" } ?? false
            }
            return AdminStep(kind: kind, done: done)
        }
    }
}
