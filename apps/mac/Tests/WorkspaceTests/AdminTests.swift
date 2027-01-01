import Foundation
import Testing
@testable import Workspace

private func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
    try Core.decoder.decode(type, from: Data(json.utf8))
}

// What the core answers Admin's requests with, as crates/scribant-bridge/src/admin.rs sends
// it: the server's types with their keys in camel case, and an audit row's details as the
// log wrote them.

private let people = """
[{"id": "u-ada", "name": "Ada Lovelace", "active": true, "addedAt": "2026-09-24T14:00:00Z", "roles": ["owner"], "groups": ["g-eng"],
  "devices": 2, "enrolled": true, "lastSeenAt": "2026-12-24T19:02:11.123456Z", "code": null},
 {"id": "u-bob", "name": "Bob Stone", "active": true, "addedAt": "2026-12-20T10:00:00Z", "roles": [], "groups": [],
  "devices": 0, "enrolled": false, "lastSeenAt": null, "code": {"issuedAt": "2026-12-23T10:00:00Z", "expiresAt": "2026-12-26T10:00:00Z"}},
 {"id": "u-cy", "name": "Cy Young", "active": false, "addedAt": "2026-10-01T10:00:00Z", "roles": ["auditor", "admin"], "groups": [],
  "devices": 0, "enrolled": true, "lastSeenAt": "2026-11-01T10:00:00Z", "code": null}]
"""

private func device(_ id: String, _ user: String, _ name: String, _ platform: String, state: String = "active", key: String = "hardware") -> String {
    """
    {"id": "\(id)", "user": "\(user)", "name": "\(name)", "platform": "\(platform)", "keyKind": "\(key)", "state": "\(state)",
     "addedAt": "2026-11-18T09:00:00Z", "lastSeenAt": \(state == "pending" ? "null" : "\"2026-12-24T16:15:00Z\""),
     "revokedAt": \(state == "revoked" ? "\"2026-12-01T08:00:00Z\"" : "null")}
    """
}

private let devices = "[" + [
    device("d1", "u-ada", "Ada’s MacBook Pro", "macos"),
    device("d2", "u-ada", "Ada’s iPhone", "ios"),
    device("d3", "u-bob", "Bob’s iPad", "ipados", state: "pending"),
    device("d4", "u-ada", "build-01", "linux", state: "revoked", key: "software"),
].joined(separator: ",") + "]"

/// The same, once Bob's iPad has been approved.
private let devicesApproved = devices.replacing("\"state\": \"pending\"", with: "\"state\": \"active\"")

private let spaces = """
[{"id": "s-plat", "name": "Platform", "description": "What we build.", "open": true, "home": false, "archived": false,
  "createdAt": "2026-10-04T12:00:00Z", "managers": ["u-ada", "g-eng"], "people": 5, "items": 1284, "bytes": 96000000000,
  "changedAt": "2026-12-24T18:58:00Z"},
 {"id": "s-board", "name": "Board", "description": null, "open": false, "home": false, "archived": true,
  "createdAt": "2026-11-01T12:00:00Z", "managers": [], "people": 2, "items": 14, "bytes": 0, "changedAt": "2026-11-20T08:00:00Z"}]
"""

private func policies(hidden: Bool, wipe: String = "30") -> String {
    """
    {"deviceApproval": true, "softwareKeys": true, "maxDevices": null, "spaceCreation": "members", "externalMail": "admins",
     "externalPreviews": true, "mailReceipts": true, "emergencyApproval": false, "mobilePush": true, "trashDays": 90,
     "wipeDays": \(wipe), "startedHidden": \(hidden),
     "changed": [{"policy": "device_approval", "by": "u-ada", "at": "2026-09-19T10:00:00Z"},
                 {"policy": "trash_days", "by": "u-cy", "at": "2026-11-06T10:00:00Z"}]}
    """
}

private let domains = """
[{"id": "m1", "name": "northwind.example", "createdAt": "2026-10-01T10:00:00Z", "checkedAt": "2026-12-24T11:00:00Z",
  "verifiedAt": "2026-12-24T11:00:00Z",
  "records": [{"kind": "mx", "name": "northwind.example", "recordType": "MX", "value": "10 mail.northwind.example.", "status": "ok", "found": ["10 mail.northwind.example."], "note": null}]},
 {"id": "m2", "name": "northwind.dev", "createdAt": "2026-12-20T10:00:00Z", "checkedAt": "2026-12-24T18:30:00Z", "verifiedAt": null,
  "records": [{"kind": "mx", "name": "northwind.dev", "recordType": "MX", "value": "10 mail.northwind.example.", "status": "ok", "found": [], "note": null},
              {"kind": "spf", "name": "northwind.dev", "recordType": "TXT", "value": "v=spf1 a:mail.northwind.example -all", "status": "wrong", "found": ["v=spf1 include:_spf.google.com ~all"], "note": null},
              {"kind": "dkim", "name": "scribant-202611._domainkey.northwind.dev", "recordType": "TXT", "value": "v=DKIM1; k=rsa; p=MIIB", "status": "missing", "found": [], "note": null},
              {"kind": "dmarc", "name": "_dmarc.northwind.dev", "recordType": "TXT", "value": "v=DMARC1; p=quarantine", "status": "unchecked", "found": [], "note": null}]}]
"""

private let addresses = """
[{"address": "ada@northwind.example", "mailbox": "mb1", "user": "u-ada", "roleAddress": null, "createdAt": "2026-10-02T10:00:00Z", "verified": true, "sends": true},
 {"address": "support@northwind.example", "mailbox": "mb2", "user": null, "roleAddress": "support", "createdAt": "2026-10-02T10:00:00Z", "verified": true, "sends": true}]
"""

private let audit = """
[{"seq": 48213, "at": "2026-12-24T16:42:00Z", "actor": "u-ada", "action": "update", "object": "o-contract",
  "details": {"emergency": "e1", "properties": ["body.title"]}, "hash": "0d6e4f81c2a973b0e5d418fc9a276b3e0d6e4f81c2a973b0e5d418fc9a276b3e"},
 {"seq": 48212, "at": "2026-12-24T16:30:00Z", "actor": "u-ada", "action": "emergency_access", "object": "s-plat",
  "details": {"expires_at": 1798100000, "request": "e1"}, "hash": "aa"},
 {"seq": 48211, "at": "2026-12-24T14:12:00Z", "actor": null, "action": "device_away_too_long", "object": null,
  "details": {"device": "d4", "principal": "u-ada"}, "hash": "bb"},
 {"seq": 48210, "at": "2026-11-06T10:00:00Z", "actor": "u-cy", "action": "policy_changed", "object": null,
  "details": {"wipe_days": null}, "hash": "cc"}]
"""

private let chain = """
{"rows": 48213, "head": "0d6e4f81c2a973b0e5d418fc9a276b3e0d6e4f81c2a973b0e5d418fc9a276b3e", "brokenAt": null}
"""

private func request(_ id: String, state: String, by requester: String = "u-ada", expires: String? = nil) -> String {
    """
    {"id": "\(id)", "object": "s-plat", "objectType": "coldline.space", "spaceName": "Platform", "requester": "\(requester)",
     "reason": "A dispute", "hours": 2, "state": "\(state)", "requestedAt": "2026-12-24T16:30:00Z", "decidedBy": null, "decidedAt": null,
     "expiresAt": \(expires.map { "\"\($0)\"" } ?? "null")}
    """
}

private let requests = "[" + [
    request("e1", state: "granted", expires: "2099-01-01T00:00:00Z"),
    request("e2", state: "waiting", by: "u-cy"),
    request("e3", state: "granted", expires: "2026-01-01T00:00:00Z"),
    request("e4", state: "refused"),
].joined(separator: ",") + "]"

private let health = """
{"jobs": [{"kind": "send_mail", "waiting": 3, "oldestDueAt": "2026-12-24T19:00:00Z"}], "contents": 4120, "contentBytes": 171000000000,
 "databaseBytes": 9000000000, "indexed": 99996, "indexHead": 100000}
"""

private let version = """
{"version": "0.4.0", "readAt": "2026-12-24T12:00:00Z",
 "waiting": {"version": "0.4.1", "published": "2026-12-23", "summary": "Fixes.", "changes": ["Mail: replies to a ticket keep its labels."],
             "notes": "https://scribant.app/releases/0.4.1", "apps": "0.4.0"}}
"""

private func backups(warnings: String = "[]", every: Int = 24, good: Bool = true) -> String {
    let run = """
    {"asked": false, "place": "s3", "startedAt": "2026-12-24T08:00:00Z", "finishedAt": "2026-12-24T08:04:00Z", "good": true,
     "name": "2026-12-24T08-00-00Z", "bytes": 13700000000, "error": null}
    """
    return """
    {"settings": {"everyHours": \(every), "atHour": 3, "timeZone": "America/Toronto", "keepDays": 30,
                  "place": {"kind": "s3", "bucket": "northwind-backups", "region": "ca-central-1", "endpoint": null, "accessKeyId": "AKIA4N7WQ2EXAMPLE"}},
     "now": "2026-12-24T19:00:00Z", "askedAt": null, "serviceSeenAt": "2026-12-24T18:59:30Z", "runningSince": null,
     "kept": {"count": 30, "bytes": 412000000000, "at": "2026-12-24T08:05:00Z"}, "placeError": null,
     "lastGood": \(good ? run : "null"), "last": \(good ? run : "null"), "serviceRunning": true, "warnings": \(warnings)}
    """
}

private let jobs = """
[{"id": "j1", "kind": "send_mail", "attempts": 10, "lastError": "smtp: 550 5.7.1 relay denied", "createdAt": "2026-12-24T14:12:00Z"}]
"""

private let invitation = """
{"link": "scribant://enrol?org=scribant.northwind.example&key=3f9a&code=K7QW", "modules": [[true, false], [false, true]],
 "address": "scribant.northwind.example", "code": "K7QW-2M9D", "fingerprint": "3f9a71c2", "expiresAt": "2026-12-27T19:10:00Z"}
"""

private func directory(roles: [String], mailboxes: String = "[]") -> String {
    """
    {"orgId": "o1", "orgName": "Northwind",
     "people": [{"id": "u-ada", "name": "Ada Lovelace", "active": true}, {"id": "u-cy", "name": "Cy Young", "active": false}],
     "groups": [{"id": "g-all", "name": "All Members", "everyone": true}, {"id": "g-eng", "name": "Engineering", "everyone": false}],
     "mailboxes": \(mailboxes), "myGroups": ["g-all"], "myOrgRoles": [\(roles.map { "\"\($0)\"" }.joined(separator: ", "))], "navigation": []}
    """
}

/// The directory's mailboxes: Ada's own, and two shared ones, one of them with tickets.
private let sharedMailboxes = """
[{"id": "mb1", "audience": "a-ada", "user": "u-ada", "address": null, "name": null, "group": null, "delegates": [], "ticketKey": null},
 {"id": "mb2", "audience": "a-support", "user": null, "address": "support", "name": "Support", "group": "g-eng", "delegates": [], "ticketKey": "SUPPORT"},
 {"id": "mb3", "audience": "a-billing", "user": null, "address": "billing", "name": "Billing", "group": "g-eng", "delegates": []}]
"""

/// A core that answers Admin's requests from what a test gives it, and notes what was asked.
private final class FakeCore: AdminAsking {
    /// Each request's answer, as JSON; one with none answers nothing, as a change does.
    var answers: [String: String]
    /// The requests the server refuses, and why.
    var failures: [String: Core.Failure] = [:]
    private(set) var asked: [(op: String, parameters: NSDictionary)] = []

    init(hidden: Bool = true) {
        answers = [
            "adminPeople": people, "adminDevices": devices, "adminSpaces": spaces, "adminPolicies": policies(hidden: hidden),
            "adminDomains": domains, "adminAddresses": addresses, "adminAudit": audit, "adminAuditChain": chain,
            "adminEmergency": requests, "adminHealth": health, "adminVersion": version, "adminBackups": backups(), "adminJobs": jobs,
        ]
    }

    var ops: [String] { asked.map(\.op) }

    func parameters(of op: String) -> NSDictionary? { asked.last { $0.op == op }?.parameters }

    func forget() { asked = [] }

    func ask(_ op: String, _ parameters: [String: Any]) async throws -> Data {
        asked.append((op, parameters as NSDictionary))
        if let failure = failures[op] { throw failure }
        return Data("{\"id\": \(asked.count), \"ok\": \(answers[op] ?? "null")}".utf8)
    }
}

/// The admin console (spec 10.1): what it reads, how it says it, and what its model asks of
/// the core for an Owner, an Auditor and a member.
@Suite struct AdminTests {
    private let account = Account(id: "a1", connection: .init(kind: "live"), orgName: "Northwind", user: "u-ada", userName: "Ada Lovelace")

    private func names(_ roles: [String]) throws -> Names {
        let names = Names()
        names.apply(try decode(Directory.self, directory(roles: roles)))
        return names
    }

    private func started(_ roles: [String] = ["owner"], hidden: Bool = true) async throws -> (AdminModel, FakeCore) {
        let core = FakeCore(hidden: hidden)
        let model = AdminModel()
        await model.use(core, account, names: try names(roles))
        return (model, core)
    }

    // MARK: What the core answers

    @Test func peopleDevicesAndSpacesAreRead() throws {
        let read = try decode([AdminPerson].self, people)
        #expect(read.map(\.name) == ["Ada Lovelace", "Bob Stone", "Cy Young"])
        #expect(read[0].roles == ["owner"] && read[0].groups == ["g-eng"] && read[0].devices == 2 && read[0].lastSeenAt != nil)
        #expect(read[1].code?.expiresAt == Core.date("2026-12-26T10:00:00Z") && !read[1].enrolled && read[1].lastSeenAt == nil)
        #expect(!read[2].active)

        let listed = try decode([AdminDevice].self, devices)
        #expect(listed.map(\.state) == ["active", "active", "pending", "revoked"])
        #expect(listed[2].waiting && listed[2].lastSeenAt == nil && listed[3].revoked && listed[3].revokedAt != nil)
        #expect(listed[3].keyKind == "software" && listed[0].platform == "macos")

        let all = try decode([AdminSpace].self, spaces)
        #expect(all[0].managers == ["u-ada", "g-eng"] && all[0].open && all[0].items == 1284 && all[0].bytes == 96_000_000_000)
        #expect(all[1].archived && all[1].description == nil && !all[1].open)
    }

    @Test func policiesDomainsAndAddressesAreRead() throws {
        let read = try decode(AdminPolicies.self, policies(hidden: false, wipe: "null"))
        #expect(read.deviceApproval && read.maxDevices == nil && read.wipeDays == nil && read.trashDays == 90 && !read.startedHidden)
        #expect(read.externalMail == "admins" && read.changed.map(\.policy) == ["device_approval", "trash_days"])
        #expect(read.change(of: .deviceApproval)?.by == "u-ada" && read.change(of: .wipeDays) == nil)

        let listed = try decode([AdminMailDomain].self, domains)
        #expect(listed[0].verifiedAt != nil && listed[1].verifiedAt == nil)
        #expect(listed[1].records.map(\.status) == ["ok", "wrong", "missing", "unchecked"])
        #expect(listed[1].records[1].found == ["v=spf1 include:_spf.google.com ~all"] && listed[1].records[2].recordType == "TXT")

        let given = try decode([AdminMailAddress].self, addresses)
        #expect(given[0].user == "u-ada" && given[1].roleAddress == "support")
        #expect(AdminRules.addresses(given, on: listed[0]).count == 2 && AdminRules.addresses(given, on: listed[1]).isEmpty)
    }

    /// Which address to send from is asked only where there is a choice of those that can.
    @Test func theAddressToSendFromIsAChoiceOfTheVerifiedOnes() throws {
        func address(_ name: String, verified: Bool, sends: Bool = false) -> AdminMailAddress {
            AdminMailAddress(address: name, mailbox: "mb1", user: nil, roleAddress: "support", createdAt: .now, verified: verified, sends: sends)
        }
        let (support, help, soon) = (address("support@a.example", verified: true), address("help@a.example", verified: true, sends: true), address("help@b.example", verified: false))
        #expect(AdminRules.sending([support]).isEmpty && AdminRules.sending([support, soon]).isEmpty)
        #expect(AdminRules.sending([support, help, soon]) == [support, help])
    }

    @Test func theAuditLogItsChainAndEmergencyRequestsAreRead() throws {
        let rows = try decode([AdminAuditEntry].self, audit)
        #expect(rows.map(\.seq) == [48213, 48212, 48211, 48210])
        #expect(rows[2].actor == nil && rows[2].object == nil)
        // A row's details are the log's own: their keys are not the app's.
        #expect(rows[1].details == .object(["expires_at": .number(1_798_100_000), "request": .string("e1")]))
        #expect(rows[3].details == .object(["wipe_days": .null]))

        let walked = try decode(AdminAuditChain.self, chain)
        #expect(walked.rows == 48213 && walked.brokenAt == nil && walked.head?.count == 64)
        #expect(try decode(AdminAuditChain.self, #"{"rows": 9, "head": "ab", "brokenAt": 4}"#).brokenAt == 4)

        let asked = try decode([AdminEmergencyRequest].self, requests)
        #expect(asked[0].spaceName == "Platform" && asked[0].hours == 2 && asked[0].expiresAt != nil && asked[1].decidedBy == nil)
    }

    @Test func healthTheVersionBackupsAndJobsAreRead() throws {
        let numbers = try decode(AdminHealth.self, health)
        #expect(numbers.jobs.first?.waiting == 3 && numbers.indexBehind == 4 && numbers.databaseBytes == 9_000_000_000)

        let runs = try decode(AdminServerVersion.self, version)
        #expect(runs.version == "0.4.0" && runs.waiting?.version == "0.4.1" && runs.waiting?.apps == "0.4.0" && runs.readAt != nil)
        #expect(try decode(AdminServerVersion.self, #"{"version": "0.4.1", "waiting": null, "readAt": null}"#).waiting == nil)

        let warned = try decode(AdminBackups.self, backups(warnings: """
        [{"warning": "late", "lastGood": "2026-12-20T08:04:00Z"}, {"warning": "last_failed", "error": "disk full"}, {"warning": "no_schedule"}]
        """))
        #expect(warned.settings.place.kind == "s3" && warned.settings.place.accessKeyId == "AKIA4N7WQ2EXAMPLE" && warned.settings.place.endpoint == nil)
        #expect(warned.kept?.count == 30 && warned.lastGood?.good == true && warned.serviceRunning)
        #expect(warned.warnings.map(\.warning) == ["late", "last_failed", "no_schedule"])
        #expect(warned.warnings[0].lastGood != nil && warned.warnings[1].error == "disk full")
        let folder = try decode(AdminBackups.Settings.self, #"{"everyHours": 0, "atHour": 3, "timeZone": "UTC", "keepDays": 14, "place": {"kind": "folder"}}"#)
        #expect(folder.place.kind == "folder" && folder.place.bucket == nil)

        let stopped = try decode([AdminJob].self, jobs)
        #expect(stopped[0].attempts == 10 && stopped[0].lastError == "smtp: 550 5.7.1 relay denied")
    }

    @Test func anInvitationAndWhatOffboardingDidAreRead() throws {
        let invited = try decode(AdminInvited.self, "{\"user\": \"u-new\", \"invitation\": \(invitation)}")
        #expect(invited.user == "u-new" && invited.invitation.link.hasPrefix("scribant://enrol?"))
        #expect(invited.invitation.modules == [[true, false], [false, true]] && invited.invitation.expiresAt == Core.date("2026-12-27T19:10:00Z"))
        let done = try decode(AdminOffboarded.self, #"{"reowned": 214, "claimsHanded": 3, "claimsReleased": 1}"#)
        #expect(done == AdminOffboarded(reowned: 214, claimsHanded: 3, claimsReleased: 1))
        let said = AdminWords.offboarded(done, to: "Maya Chen")
        #expect(said.contains("now owned by Maya Chen: 214") && said.contains("handed to Maya Chen: 3") && said.contains("back with its mailbox: 1"))
        #expect(!AdminWords.offboarded(AdminOffboarded(reowned: 0, claimsHanded: 0, claimsReleased: 0), to: nil).contains("owned by"))
    }

    @Test func thePersonsOrgRolesComeWithTheDirectory() throws {
        #expect(try names(["admin"]).orgRoles == ["admin"])
        #expect(try names([]).orgRoles.isEmpty)
        // A directory kept before Admin read them names none.
        let kept = try decode(Directory.self, #"{"orgName": "Northwind", "people": [], "groups": []}"#)
        #expect(kept.myOrgRoles == nil)
        let names = Names()
        names.apply(kept)
        #expect(names.orgRoles.isEmpty)
        // All Members is told apart, since nobody changes who is in it.
        #expect(try self.names(["owner"]).groups["g-all"]?.everyone == true)
    }

    // MARK: Rules

    @Test func rolesDecideWhichAreasThereAre() {
        #expect(AdminRules.areas(for: ["owner"]) == AdminArea.allCases && AdminArea.allCases.count == 9)
        #expect(AdminRules.areas(for: ["admin"]) == AdminArea.allCases)
        #expect(AdminRules.areas(for: ["auditor", "admin"]) == AdminArea.allCases)
        #expect(AdminRules.areas(for: ["auditor"]) == [.audit])
        #expect(AdminRules.areas(for: []).isEmpty)
        #expect(AdminRules.areas(for: ["member"]).isEmpty)
        #expect(Set(AdminArea.organisation + AdminArea.oversight + [.gettingStarted]) == Set(AdminArea.allCases))
        // The role someone is shown to hold is the one that may do most.
        #expect(AdminRules.role(of: ["auditor", "admin"]) == "admin" && AdminRules.role(of: []) == nil)
        #expect(AdminWords.role(of: ["auditor", "owner"]) == "Owner" && AdminWords.role(of: []) == "Member")
        #expect(AdminWords.youAre(["owner"]) == "You’re an Owner" && AdminWords.youAre(["auditor"]) == "You’re an Auditor")
        #expect(AdminWords.youAre(["admin"]) == "You’re an Admin" && AdminWords.youAre([]) == nil)
    }

    @Test func theSidebarCountsWhatWaitsAndWhatHasGoneWrong() throws {
        var read = AdminRules.Read()
        for area in AdminArea.allCases { #expect(AdminRules.count(of: area, in: read) == AdminCount()) }
        read.devices = try decode([AdminDevice].self, devices)
        read.requests = try decode([AdminEmergencyRequest].self, requests)
        read.domains = try decode([AdminMailDomain].self, domains)
        #expect(AdminRules.count(of: .devices, in: read) == AdminCount(count: 1))
        // Only what still waits for someone: not what is open, over or refused.
        #expect(AdminRules.count(of: .emergency, in: read) == AdminCount(count: 1))
        // One domain has records that are wrong, however many of them: that is urgent.
        #expect(AdminRules.count(of: .mailDomains, in: read) == AdminCount(count: 1, urgent: true))
        #expect(AdminRules.wrongRecords(of: read.domains[1]) == 2 && AdminRules.wrongRecords(of: read.domains[0]) == 0)
        #expect(AdminRules.verified(read.domains[0]) && !AdminRules.verified(read.domains[1]))
        #expect(AdminRules.count(of: .people, in: read) == AdminCount() && AdminRules.count(of: .audit, in: read) == AdminCount())

        // Health: a release that waits is worth a look; a stopped job, a warning from the
        // backups or a broken chain is urgent.
        read.version = try decode(AdminServerVersion.self, version)
        read.backups = try decode(AdminBackups.self, backups())
        read.chain = try decode(AdminAuditChain.self, chain)
        #expect(AdminRules.count(of: .health, in: read) == AdminCount(count: 1))
        read.jobs = try decode([AdminJob].self, jobs)
        #expect(AdminRules.count(of: .health, in: read) == AdminCount(count: 2, urgent: true))
        read.backups = try decode(AdminBackups.self, backups(warnings: #"[{"warning": "no_good_backup"}]"#))
        read.chain = AdminAuditChain(rows: 9, head: "ab", brokenAt: 4)
        #expect(AdminRules.count(of: .health, in: read) == AdminCount(count: 4, urgent: true))
        read.version = nil
        read.jobs = []
        read.backups = nil
        #expect(AdminRules.count(of: .health, in: read) == AdminCount(count: 1, urgent: true))
    }

    @Test func theShieldCountsWhatWaitsInEveryAreaSomeoneSees() throws {
        var read = AdminRules.Read()
        #expect(AdminRules.waiting(for: ["owner"], in: read) == AdminCount())
        // A device to approve is something to do, and nothing gone wrong.
        read.devices = try decode([AdminDevice].self, devices)
        #expect(AdminRules.waiting(for: ["admin"], in: read) == AdminCount(count: 1))
        read.requests = try decode([AdminEmergencyRequest].self, requests)
        read.domains = try decode([AdminMailDomain].self, domains)
        read.version = try decode(AdminServerVersion.self, version)
        read.backups = try decode(AdminBackups.self, backups())
        read.chain = try decode(AdminAuditChain.self, chain)
        read.jobs = try decode([AdminJob].self, jobs)
        // A device, a request, a domain and two of Health's cards: what the sidebar counts,
        // together, and urgent since some of it has gone wrong.
        let all = AdminArea.allCases.reduce(0) { $0 + AdminRules.count(of: $1, in: read).count }
        #expect(all == 5)
        #expect(AdminRules.waiting(for: ["owner"], in: read) == AdminCount(count: 5, urgent: true))
        #expect(AdminRules.waiting(for: ["auditor", "admin"], in: read) == AdminCount(count: 5, urgent: true))
        // An Auditor's one area counts nothing, and someone with no org role has no areas.
        #expect(AdminRules.waiting(for: ["auditor"], in: read) == AdminCount())
        #expect(AdminRules.waiting(for: [], in: read) == AdminCount())
    }

    @Test func adminIsTheSixthAppOnlyForWhoHoldsAnOrgRole() {
        let five: [ScribantApp] = [.home, .chat, .mail, .docs, .issues]
        for roles in [["owner"], ["admin"], ["auditor"], ["auditor", "admin"]] {
            #expect(AdminRules.apps(five, for: roles) == five + [.admin])
        }
        // A member has the five apps, and no Admin among them.
        #expect(AdminRules.apps(five, for: []) == five)
        #expect(AdminRules.apps(five, for: ["member"]) == five)
    }

    @Test func onlyAnOwnerGivesAndTakesOrgRoles() {
        #expect(AdminRules.givesRoles(["owner"]) && AdminRules.givesRoles(["auditor", "owner"]))
        // The server refuses an Admin, so they are shown the role and no menu of them.
        #expect(!AdminRules.givesRoles(["admin"]) && !AdminRules.givesRoles(["auditor", "admin"]))
        #expect(!AdminRules.givesRoles(["auditor"]) && !AdminRules.givesRoles([]))
    }

    @Test func theBackupsCardSaysOnceThatNoGoodBackupWasMade() throws {
        // With no good backup, the card's first line says so: the list under it does not
        // say it again, and keeps what else needs someone.
        let none = try decode(AdminBackups.self, backups(warnings: #"[{"warning": "no_good_backup"}, {"warning": "no_schedule"}]"#, good: false))
        #expect(AdminWords.backups(none) == "No good backup has been made.")
        #expect(AdminWords.warnings(of: none) == [AdminWords.warning(.init(warning: "no_schedule"))])
        let only = try decode(AdminBackups.self, backups(warnings: #"[{"warning": "no_good_backup"}]"#, good: false))
        #expect(AdminWords.warnings(of: only).isEmpty && AdminRules.backupsWarn(only))
        // While the first line says something else, every warning is listed.
        let late = try decode(AdminBackups.self, backups(warnings: #"[{"warning": "last_failed", "error": "disk full"}]"#))
        #expect(AdminWords.warnings(of: late) == ["The newest backup failed: disk full"])
        #expect(AdminWords.warnings(of: try decode(AdminBackups.self, backups())).isEmpty)
    }

    @Test func peopleDevicesAndSpacesAreScopedAndGrouped() throws {
        let everyone = try decode([AdminPerson].self, people)
        #expect(everyone.map { AdminRules.scope(of: $0) } == [.people, .invited, .left])
        #expect(AdminRules.people(everyone, in: .people).map(\.id) == ["u-ada"])
        #expect(AdminRules.people(everyone, in: .invited).map(\.id) == ["u-bob"])
        #expect(AdminRules.people(everyone, in: .left, matching: "cy").map(\.id) == ["u-cy"])
        #expect(AdminRules.people(everyone, in: .left, matching: "ada").isEmpty)

        let all = try decode([AdminDevice].self, devices)
        #expect(AdminRules.devices(all, in: .all).map(\.id) == ["d1", "d2", "d3"])
        #expect(AdminRules.devices(all, in: .waiting).map(\.id) == ["d3"])
        #expect(AdminRules.devices(all, in: .revoked).map(\.id) == ["d4"])
        // By whose they are: whoever has a device that waits first, then by name.
        let owner: (String) -> String = { $0 == "u-ada" ? "Ada Lovelace" : "Bob Stone" }
        let groups = AdminRules.groups(of: AdminRules.devices(all, in: .all), name: owner)
        #expect(groups.map(\.name) == ["Bob Stone", "Ada Lovelace"])
        #expect(groups[1].devices.map(\.name) == ["Ada’s iPhone", "Ada’s MacBook Pro"])
        let calm = AdminRules.groups(of: try decode([AdminDevice].self, devicesApproved).filter { !$0.revoked }, name: owner)
        #expect(calm.map(\.owner) == ["u-ada", "u-bob"])

        let listed = try decode([AdminSpace].self, spaces)
        #expect(AdminRules.spaces(listed, in: .open).map(\.name) == ["Platform"])
        #expect(AdminRules.spaces(listed, in: .archived).map(\.name) == ["Board"])
        #expect(AdminRules.spaces(listed, in: .open, matching: "build").map(\.name) == ["Platform"], "found by what it is for")
        #expect(AdminRules.matches("  ", "anything") && AdminRules.matches("ÉNG", "Engineering") && !AdminRules.matches("x", nil, "abc"))
    }

    @Test func aPolicyIsNamedSetAndSaidLessSafe() throws {
        var read = try decode(AdminPolicies.self, policies(hidden: true))
        #expect(AdminPolicy.allCases.count == 11, "no row holds back app updates")
        #expect(AdminPolicy.deviceApproval.logName == "device_approval" && AdminPolicy.wipeDays.logName == "wipe_days" && AdminPolicy.mobilePush.logName == "mobile_push")
        #expect(Set(AdminPolicy.devices + AdminPolicy.sharing + AdminPolicy.keeping) == Set(AdminPolicy.allCases))
        #expect(read[.deviceApproval] == .on(true) && read[.maxDevices] == .number(nil) && read[.externalMail] == .word("admins") && read[.trashDays] == .number(90))
        read[.wipeDays] = .number(nil)
        read[.spaceCreation] = .word("admins")
        read[.mobilePush] = .on(false)
        // A value of another kind changes nothing: the trash is always kept for some days.
        read[.trashDays] = .number(nil)
        read[.deviceApproval] = .word("yes")
        #expect(read.wipeDays == nil && read.spaceCreation == "admins" && !read.mobilePush && read.trashDays == 90 && read.deviceApproval)

        #expect(AdminRules.lessSafe(.wipeDays, .number(nil)))
        #expect(!AdminRules.lessSafe(.wipeDays, .number(90)) && !AdminRules.lessSafe(.maxDevices, .number(nil)) && !AdminRules.lessSafe(.deviceApproval, .on(false)))
        #expect(AdminRules.choices(for: .wipeDays, now: .number(30)) == [.number(30), .number(60), .number(90), .number(nil)])
        #expect(AdminRules.choices(for: .trashDays, now: .number(30)) == [.number(7), .number(30), .number(90)])
        // What it is set to is always among its choices, as a limit set from the command line.
        #expect(AdminRules.choices(for: .maxDevices, now: .number(4)).last == .number(4))
        #expect(AdminRules.choices(for: .deviceApproval, now: .on(true)).isEmpty)

        #expect(AdminWords.value(.number(nil), of: .wipeDays) == "Never" && AdminWords.value(.number(60), of: .wipeDays) == "60 days")
        #expect(AdminWords.value(.number(nil), of: .maxDevices) == "No limit" && AdminWords.value(.number(5), of: .maxDevices) == "5")
        #expect(AdminWords.value(.word("members"), of: .spaceCreation) == "All members" && AdminWords.value(.word("admins"), of: .spaceCreation) == "Owners and Admins")
        #expect(AdminWords.value(.word("members"), of: .externalMail) == "Each mailbox’s people" && AdminWords.value(.word("nobody"), of: .externalMail) == "Nobody")
        #expect(AdminWords.value(.number(7), of: .trashDays) == "7 days")
        #expect(AdminWords.title(of: .wipeDays) == "Wipe a device not seen for" && AdminWords.policy(logged: "trash_days") == "Keep what is in the Trash for")
        #expect(AdminWords.policy(logged: "started_hidden") == nil)
        #expect(AdminPolicyValue.number(nil).any is NSNull && AdminPolicyValue.number(60).any as? Int == 60 && AdminPolicyValue.on(true).any as? Bool == true)
        let calendar = Calendar(identifier: .gregorian)
        let now = try #require(Core.date("2026-12-24T19:00:00Z"))
        #expect(AdminWords.changed(by: "Ada Lovelace", on: try #require(Core.date("2026-09-19T15:00:00Z")), now: now, calendar: calendar).hasPrefix("Changed by Ada Lovelace on Sep 19"))
    }

    @Test func anAuditRowSaysWhatWasDoneAndToWhat() throws {
        let rows = try decode([AdminAuditEntry].self, audit)
        for (action, said) in [
            ("grant", "Gave access"), ("revoke", "Took access away"), ("device_revoked", "Revoked a device"), ("policy_changed", "Changed a policy"),
            ("emergency_access", "Emergency access opened"), ("purge", "Deleted something for good"), ("transition", "Moved something on"),
            ("user_offboarded", "Offboarded someone"), ("user_created", "Invited someone"), ("audit_exported", "Exported the audit log"),
        ] {
            #expect(AdminWords.action(action) == said)
        }
        // One this version does not know is said as the server names it, readably.
        #expect(AdminWords.action("types_registered") == "Types registered" && AdminWords.action("mail.deliver_external") == "Mail deliver external")
        for action in AdminRules.auditActions { #expect(AdminWords.action(action) != AdminWords.readable(action), "\(action) has words of its own") }

        // What was done under emergency access stands out: by its action, or by the request
        // the log tagged it with.
        #expect(rows.map { AdminRules.underEmergency($0) } == [true, true, false, false])
        #expect(AdminRules.emergencyRequest(of: rows[0]) == "e1" && AdminRules.emergencyRequest(of: rows[2]) == nil)

        let named = ["u-ada": "Ada Lovelace", "d4": "build-01", "s-plat": "Platform"]
        let known: (String) -> String? = { named[$0] }
        #expect(AdminWords.subject(of: rows[3], known: known) == "Wipe a device not seen for")
        #expect(AdminWords.subject(of: rows[2], known: known) == "Ada Lovelace")
        #expect(AdminWords.subject(of: rows[1], known: known) == "Platform")
        // What nothing names is not guessed at.
        #expect(AdminWords.subject(of: rows[0], known: known) == nil)
        #expect(AdminWords.actor(rows[2], name: { _ in "?" }) == "The server" && AdminWords.actor(rows[0], name: { named[$0] ?? "" }) == "Ada Lovelace")
        // Everything else the log recorded is shown as it wrote it.
        #expect(AdminWords.details(of: rows[1]).map(\.name) == ["expires_at", "request"])
        #expect(AdminWords.details(of: rows[1]).map(\.value) == ["1798100000", "e1"])
        #expect(AdminWords.details(of: rows[3]).map(\.value) == ["null"])
        #expect(AdminWords.details(of: rows[0]).last?.value == #"["body.title"]"#)
        #expect(AdminWords.grouped("0d6e4f81c2") == "0d6e 4f81 c2")

        let checked = try #require(Core.date("2026-12-24T19:00:00Z"))
        let unbroken = AdminWords.chain(try decode(AdminAuditChain.self, chain), checked: checked)
        #expect(unbroken.hasPrefix("Unbroken: 48") && unbroken.contains("213 rows, checked "))
        #expect(AdminWords.chain(AdminAuditChain(rows: 9, head: "ab", brokenAt: 4), checked: checked).hasPrefix("Broken at row 4"))
        #expect(AdminAuditQuery(text: "  kestrel ", actor: "u-ada", action: nil).parameters as NSDictionary == ["text": "kestrel", "actor": "u-ada"])
        #expect((AdminAuditQuery().parameters as NSDictionary).count == 0)
    }

    @Test func anEmergencyRequestSaysHowItStands() throws {
        let asked = try decode([AdminEmergencyRequest].self, requests)
        let now = try #require(Core.date("2026-12-24T19:00:00Z"))
        // One that opened and has run out is over, whether or not anyone closed it.
        #expect(asked.map { AdminRules.state(of: $0, now: now) } == [.open, .waiting, .ended, .refused])
        #expect(asked.map { AdminRules.isNow($0, now: now) } == [true, true, false, false])
        #expect(AdminRules.state(of: try decode(AdminEmergencyRequest.self, request("e5", state: "withdrawn"))) == .withdrawn)
        #expect(AdminRules.state(of: try decode(AdminEmergencyRequest.self, request("e6", state: "ended"))) == .ended)
        let states: [AdminEmergencyState] = [.waiting, .open, .refused, .withdrawn, .ended]
        #expect(states.map { AdminWords.state($0) } == ["Waiting", "Open now", "Refused", "Withdrawn", "Ended"])
        #expect(AdminWords.target(of: asked[0]) == "Platform")
        #expect(AdminRequestWritten(object: "s-plat", hours: 8, reason: " ").valid == false && AdminRequestWritten(object: "s-plat", hours: 8, reason: "Why").valid)
        #expect(AdminRules.emergencyHours == [1, 8, 24])
    }

    @Test func sizesTimesDevicesAndBackupsAreSaid() throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .gmt
        let now = try #require(Core.date("2026-12-24T19:00:00Z"))
        #expect(AdminWords.seen(nil) == "Never" && AdminWords.lastSeen(nil) == "Never connected")
        #expect(AdminWords.seen(now.addingTimeInterval(-26 * 3600), now: now, calendar: calendar) == "Yesterday")
        #expect(AdminWords.lastSeen(now.addingTimeInterval(-26 * 3600), now: now, calendar: calendar) == "Seen Yesterday")
        // A clock a little ahead on the server is not a day to come.
        #expect(AdminWords.seen(now.addingTimeInterval(90), now: now, calendar: calendar) == AdminWords.seen(now, now: now, calendar: calendar))
        #expect(AdminWords.size(96_000_000_000).contains("GB"))
        #expect(AdminWords.line(["6 people", "1 invited"]) == "6 people, 1 invited" && AdminWords.line(["4 open"]) == "4 open")
        #expect(AdminWords.scope("Invited", 1) == "Invited (1)" && AdminWords.people(6) == "6 people" && AdminWords.rows(48213).hasSuffix("213 rows"))

        let all = try decode([AdminDevice].self, devices)
        #expect(AdminWords.kind(of: all[0]) == "Mac · Secure Enclave key" && AdminWords.kind(of: all[3]) == "Linux · Software key")
        #expect(AdminWords.symbol(of: all[1]) == "iphone" && AdminWords.symbol(of: all[2]) == "ipad" && AdminWords.symbol(of: all[0]) == "laptopcomputer")
        #expect(AdminWords.keyKept(of: all[0]).hasPrefix("In the Secure Enclave") && AdminWords.keyKept(of: all[3]).hasPrefix("In software"))
        #expect(AdminWords.platform("ipados") == "iPad" && AdminWords.platform("plan9") == "plan9")

        let kept = try decode(AdminBackups.self, backups())
        #expect(AdminWords.schedule(kept.settings).hasPrefix("Every day at ") && AdminWords.schedule(kept.settings).hasSuffix("(America/Toronto)"))
        #expect(AdminWords.place(kept.settings.place) == "The bucket northwind-backups")
        #expect(AdminWords.every(0) == "Never" && AdminWords.every(1) == "Every hour" && AdminWords.every(6) == "Every 6 hours" && AdminWords.every(24) == "Every day")
        #expect(AdminWords.keep(365) == "1 year" && AdminWords.keep(30) == "30 days")
        #expect(AdminWords.hour(3) != AdminWords.hour(15))
        #expect(AdminWords.backups(kept).hasPrefix("The last good backup was "))
        #expect(AdminWords.warning(.init(warning: "no_schedule")).hasPrefix("No schedule is set"))
        #expect(AdminWords.warning(.init(warning: "last_failed", error: "disk full")) == "The newest backup failed: disk full")
        #expect(AdminWords.warning(.init(warning: "something_new")) == "Something new")
        #expect(AdminWords.things(0) == "Nothing needs looking at" && AdminWords.things(2) == "2 things need looking at")

        // The settings as they are written go back as the core takes them; a bucket's secret
        // only when one is typed.
        var written = AdminBackupsWritten(kept.settings)
        #expect(written.toBucket && written.bucket == "northwind-backups" && written.valid && written.keeps == AdminBackupsWritten.keeps)
        #expect(written.parameters as NSDictionary == [
            "everyHours": 24, "atHour": 3, "timeZone": "America/Toronto", "keepDays": 30,
            "place": ["kind": "s3", "bucket": "northwind-backups", "region": "ca-central-1", "accessKeyId": "AKIA4N7WQ2EXAMPLE"],
        ])
        written.secret = "s3cr3t"
        written.endpoint = " https://s3.example "
        #expect(written.parameters["secret"] as? String == "s3cr3t")
        #expect((written.parameters["place"] as? [String: Any])?["endpoint"] as? String == "https://s3.example")
        written.bucket = " "
        #expect(!written.valid)
        written.toBucket = false
        written.keepDays = 45
        #expect(written.valid && written.parameters["secret"] == nil && written.parameters["place"] as? [String: String] == ["kind": "folder"])
        #expect(written.keeps == [7, 14, 30, 45, 90, 365])
    }

    @Test func gettingStartedMarksWhatIsDone() throws {
        func done(_ steps: [AdminStep]) -> [AdminStep.Kind] { steps.filter(\.done).map(\.kind) }
        // A new org: the server runs and its first Owner is in. Nothing else is done.
        let new = AdminRules.steps(backups: nil, devices: [], people: [], domains: [], policies: nil, me: "u-ada")
        #expect(new.map(\.kind) == [.server, .joined, .backups, .phone, .team, .mail, .policies])
        #expect(done(new) == [.server, .joined])

        let everyone = try decode([AdminPerson].self, people)
        let all = try decode([AdminDevice].self, devices)
        let listed = try decode([AdminMailDomain].self, domains)
        let set = try decode(AdminPolicies.self, policies(hidden: false))
        let full = AdminRules.steps(backups: try decode(AdminBackups.self, backups()), devices: all, people: everyone, domains: listed, policies: set, me: "u-ada")
        #expect(full.filter { !$0.done }.isEmpty)

        // Backups need a schedule and a good backup; the phone is the person's own, and one
        // that may sign in; a domain counts once its records are right; and hiding this list,
        // kept as a policy, is not looking the policies over.
        let unscheduled = try decode(AdminBackups.self, backups(every: 0))
        let none = try decode(AdminBackups.self, backups(good: false))
        var hiddenOnly = set
        hiddenOnly.changed = [.init(policy: "started_hidden", by: "u-ada", at: .now)]
        let good = try decode(AdminBackups.self, backups())
        let cases: [(AdminBackups, String, [AdminMailDomain], AdminPolicies, AdminStep.Kind)] = [
            (unscheduled, "u-ada", listed, set, .backups), (none, "u-ada", listed, set, .backups),
            (good, "u-bob", listed, set, .phone), (good, "u-ada", [listed[1]], set, .mail), (good, "u-ada", listed, hiddenOnly, .policies),
        ]
        for (backups, me, domains, policies, missing) in cases {
            let steps = AdminRules.steps(backups: backups, devices: all, people: everyone, domains: domains, policies: policies, me: me)
            #expect(steps.filter { !$0.done }.map(\.kind) == [missing])
        }
        #expect(done(AdminRules.steps(backups: nil, devices: [], people: [everyone[0]], domains: [], policies: nil, me: "u-ada")) == [.server, .joined])
        #expect(AdminWords.title(of: .joined, roles: ["admin"]) == "You joined as an Admin" && AdminWords.title(of: .joined, roles: ["owner"]) == "You joined as an Owner")
        #expect(AdminWords.button(of: .server) == nil && AdminWords.button(of: .backups) == "Set Up Backups…")
        #expect(AdminWords.about(.server, version: "0.4.0") == "Version 0.4.0.")
    }

    /// The Server Version card (decision 0200): what it is about, for each thing the server says.
    @Test func theServersCardFollowsAnUpgrade() throws {
        func said(_ outcome: String?, step: String = "start", runs: String = "0.6.1", waits: String? = "0.7.0", can: Bool = true) throws -> AdminServerVersion {
            let waiting = waits.map { #"{"version": "\#($0)", "published": "2026-12-30", "summary": "", "changes": [], "notes": null, "apps": null}"# } ?? "null"
            let ended = outcome.map { #""finishedAt": "2026-12-30T19:18:00Z", "outcome": "\#($0)", "error": "It failed.""# } ?? #""finishedAt": null, "outcome": null, "error": null"#
            return try decode(AdminServerVersion.self, """
            {"version": "\(runs)", "readAt": null, "waiting": \(waiting), "canUpgrade": \(can),
             "upgrade": {"askedBy": "u-ada", "askedAt": "2026-12-30T19:10:00Z", "from": "0.6.1", "version": "0.7.0", "startedAt": "2026-12-30T19:10:02Z",
                         "step": "\(step)", "backupAt": "2026-12-30T19:11:00Z", "awayFrom": "2026-12-30T19:12:00Z", \(ended)}}
            """)
        }
        let running = try said(nil, step: "fetch")
        let upgrade = try #require(running.upgrade)
        #expect(AdminRules.upgradeStage(running) == .running(upgrade))
        #expect(AdminRules.steps(of: upgrade, away: false).map(\.state) == [.done, .now, .next])
        // The server is away only once the new version starts.
        #expect(AdminRules.steps(of: upgrade, away: true).map(\.state) == [.done, .done, .now])
        let back = try #require(try said(nil, step: "back").upgrade)
        #expect(AdminRules.steps(of: back, away: true).map(\.state) == [.done, .done, .done, .now])

        let undone = try said("undone")
        let failed = try #require(undone.upgrade)
        #expect(AdminRules.upgradeStage(undone) == .failed(failed) && AdminRules.upgradeFailed(undone))
        #expect(AdminWords.upgrade(AdminRules.upgradeStage(undone), undone) == "0.7.0 did not start, so this server went back to 0.6.1.")
        // Just started again, it has not read its feed; and a later release is what waits then.
        let restarted = try said("stopped", waits: nil)
        let later = try said("stopped", waits: "0.7.1")
        let without = try said("stopped", waits: "0.7.1", can: false)
        #expect(AdminRules.upgradeFailed(restarted) && AdminRules.upgradeStage(later) == .ready && AdminRules.upgradeStage(without) == .command)

        let done = try said("done", runs: "0.7.0", waits: nil)
        let worked = try #require(done.upgrade)
        #expect(AdminRules.upgradeStage(done) == .done(worked))
        #expect(AdminWords.began(upgrade, who: "Ada").hasPrefix("Started by Ada") && AdminWords.began(upgrade, who: nil).hasPrefix("Started "))
        #expect(AdminWords.facts(of: upgrade, who: "Ada").map(\.name) == ["Upgraded", "By", "From", "Backup"])
        // Upgraded again since, at the machine.
        let since = try said("done", runs: "0.8.0", waits: nil)
        #expect(AdminRules.upgradeStage(since) == .current)

        // Of a server from before the helper, nothing is said of upgrading from here.
        let old = try decode(AdminServerVersion.self, version)
        #expect(AdminRules.upgradeStage(old) == .command)
        var read = AdminRules.Read()
        read.version = undone
        #expect(AdminRules.health(read) == AdminCount(count: 1, urgent: true))
    }

    /// An Owner asks for the upgrade, and the card follows it through the server's being away.
    @Test func anUpgradeIsAskedForAndFollowed() async throws {
        func answer(_ version: String, _ step: String, _ outcome: String) -> String {
            """
            {"version": "\(version)", "readAt": null, "waiting": null, "canUpgrade": true,
             "upgrade": {"askedBy": "u-ada", "askedAt": "2026-12-30T19:10:00Z", "from": "0.4.0", "version": "0.4.1", "startedAt": "2026-12-30T19:10:02Z",
                         "step": "\(step)", "backupAt": null, "awayFrom": null, "finishedAt": \(outcome == "null" ? "null" : "\"2026-12-30T19:13:00Z\""), "outcome": \(outcome), "error": null}}
            """
        }
        let (model, core) = try await started()
        await model.show(.health)
        core.answers["adminVersion"] = answer("0.4.0", "fetch", "null")
        core.forget()
        await model.upgrade(to: "0.4.1")
        #expect(core.ops == ["adminUpgrade", "adminVersion"] && core.parameters(of: "adminUpgrade") == ["version": "0.4.1"])
        #expect(model.upgrading?.version == "0.4.1" && model.status(of: .version)?.text == "Upgrading" && model.standing(of: .version) == .look)
        // The server is away: nothing is told of but that.
        core.failures["adminVersion"] = Core.Failure(kind: .unreachable, message: "offline")
        let following = Task { await model.followUpgrade() }
        for _ in 0..<100 where !model.serverAway { try await Task.sleep(for: .milliseconds(100)) }
        #expect(model.serverAway && model.failure == nil && model.upgrading != nil)
        core.failures = [:]
        core.answers["adminVersion"] = answer("0.4.1", "start", "\"done\"")
        await following.value
        #expect(!model.serverAway && model.upgrading == nil && model.version?.version == "0.4.1" && model.standing(of: .version) == .good)
    }

    // MARK: The model

    @Test func anOwnerSeesEveryAreaAndThePeopleFirst() async throws {
        let (model, core) = try await started()
        #expect(model.areas == AdminArea.allCases && model.loaded && model.failure == nil)
        // Getting Started was hidden, so People comes first, read with what the sidebar counts.
        #expect(!model.showsStarted && model.area == .people)
        #expect(core.ops.first == "adminPolicies")
        #expect(Set(core.ops) == ["adminPolicies", "adminPeople", "adminDevices", "adminAddresses", "adminEmergency", "adminDomains", "adminJobs", "adminBackups", "adminVersion", "adminAuditChain"])
        #expect(core.ops.count == Set(core.ops).count, "each is asked once")
        #expect(model.people?.count == 3 && model.devices?.count == 4 && model.spaces == nil)
        #expect(model.count(of: .devices) == AdminCount(count: 1) && model.count(of: .emergency) == AdminCount(count: 1))
        #expect(model.count(of: .mailDomains) == AdminCount(count: 1, urgent: true) && model.count(of: .health) == AdminCount(count: 2, urgent: true))
        // The iPhone's shield counts them together, and an Owner gives org roles.
        #expect(model.waiting == AdminCount(count: 5, urgent: true) && model.givesRoles)
        #expect(model.subtitle.hasSuffix(", 1 invited"))
        #expect(model.name(of: "u-bob") == "Bob Stone" && model.name(of: "g-eng") == "Engineering" && model.known("nobody") == nil)
        #expect(model.groups.map(\.name) == ["Engineering"], "All Members is nobody’s to change")
        #expect(model.active.map(\.id) == ["u-ada", "u-bob"])
        #expect(model.addresses(of: try #require(model.people?.first)).map(\.address) == ["ada@northwind.example"])

        // An area is read when it is shown, and not again for being shown still.
        core.forget()
        await model.show(.spaces)
        #expect(core.ops == ["adminSpaces"] && model.area == .spaces && model.spaces?.count == 2 && model.subtitle == "1 open, 1 archived")
        await model.show(.spaces)
        #expect(core.ops == ["adminSpaces"])
        core.forget()
        await model.show(.audit)
        // The chain was walked as the window opened: showing the log does not walk it again.
        #expect(core.ops == ["adminAudit"] && model.entries?.count == 4 && !model.moreEntries && model.subtitle.hasSuffix("213 rows"))
        #expect(core.parameters(of: "adminAudit") == ["limit": 100])
        core.forget()
        await model.show(.health)
        #expect(core.ops == ["adminHealth", "adminVersion", "adminBackups", "adminJobs", "adminAuditChain"] && model.subtitle == "2 things need looking at")
        // Health's cards: what has gone wrong first, then what is worth a look, then the rest.
        #expect(model.healthCards.prefix(2) == [.jobs, .version] && Set(model.healthCards) == Set(AdminHealthCard.allCases))
        #expect(model.standing(of: .jobs) == .wrong && model.standing(of: .version) == .look && model.standing(of: .backups) == .good)
        // Refresh reads what is shown again, and what the sidebar counts.
        core.forget()
        await model.refresh()
        #expect(Set(core.ops).isSuperset(of: ["adminHealth", "adminDevices", "adminEmergency", "adminDomains"]) && core.ops.count == Set(core.ops).count)

        // The org goes from this device: nothing is left to show.
        await model.use(nil, nil, names: Names())
        #expect(model.areas.isEmpty && model.area == nil && model.people == nil && !model.loaded)
    }

    @Test func anAdminGivesNoRolesAndAnAuditorHasNothingWaiting() async throws {
        let (admin, _) = try await started(["admin"])
        #expect(admin.areas == AdminArea.allCases && !admin.givesRoles && admin.waiting == AdminCount(count: 5, urgent: true))
        let (auditor, _) = try await started(["auditor"])
        #expect(auditor.areas == [.audit] && !auditor.givesRoles && auditor.waiting == AdminCount())
    }

    @Test func aNewOrgsOwnerSeesGettingStartedUntilItIsHidden() async throws {
        let (model, core) = try await started(hidden: false)
        #expect(model.showsStarted && model.area == .gettingStarted)
        #expect(model.steps.allSatisfy(\.done) && model.subtitle == "7 of 7 done")
        core.forget()
        core.answers["adminPolicies"] = policies(hidden: true)
        await model.hideStarted()
        #expect(core.ops.first == "adminSetPolicy" && core.parameters(of: "adminSetPolicy") == ["policy": "startedHidden", "value": true])
        #expect(core.ops.contains("adminPolicies") && !model.showsStarted && model.area == .people)
        // It is no longer an area to go to.
        await model.show(.gettingStarted)
        #expect(model.area == .people)
    }

    @Test func whatIsDoneIsAskedOfTheServerAndReadAgain() async throws {
        let (model, core) = try await started()
        let bobs = try #require(model.devices?.first { $0.id == "d3" })
        core.forget()
        core.answers["adminDevices"] = devicesApproved
        await model.approve(bobs)
        #expect(core.ops == ["adminApproveDevice", "adminDevices", "adminPeople"])
        #expect(core.parameters(of: "adminApproveDevice") == ["device": "d3"])
        #expect(model.count(of: .devices) == AdminCount() && model.failure == nil && !model.busy)

        // A policy shows as set at once, is asked by the name the core takes, and is read again.
        core.forget()
        core.answers["adminPolicies"] = policies(hidden: true, wipe: "null")
        await model.set(.wipeDays, to: .number(nil))
        #expect(core.ops == ["adminSetPolicy", "adminPolicies"])
        #expect(core.parameters(of: "adminSetPolicy") == ["policy": "wipeDays", "value": NSNull()])
        #expect(model.policies?.wipeDays == nil)
        // Set to what it is already, nothing is asked.
        core.forget()
        await model.set(.wipeDays, to: .number(nil))
        #expect(core.ops.isEmpty)

        // Inviting gives the invitation to show, then the role and groups chosen.
        core.forget()
        core.answers["adminInvite"] = "{\"user\": \"u-new\", \"invitation\": \(invitation)}"
        let invited = await model.invite(" Alex Moreau ", role: "auditor", groups: ["g-eng"])
        #expect(invited?.code == "K7QW-2M9D")
        #expect(core.ops == ["adminInvite", "adminPeople", "adminSetRole", "adminSetGroupMember", "adminPeople"])
        #expect(core.parameters(of: "adminInvite") == ["name": "Alex Moreau"])
        #expect(core.parameters(of: "adminSetRole") == ["person": "u-new", "role": "auditor", "held": true])
        #expect(core.parameters(of: "adminSetGroupMember") == ["group": "g-eng", "member": "u-new", "memberOf": true])
        #expect(model.peopleScope == .invited && model.person == "u-new")

        // One role at a time: the one chosen is given, then the others taken.
        let cy = try #require(model.people?.first { $0.id == "u-cy" })
        core.forget()
        await model.setRole("owner", of: cy)
        #expect(core.asked.filter { $0.op == "adminSetRole" }.map(\.parameters) == [
            ["person": "u-cy", "role": "owner", "held": true], ["person": "u-cy", "role": "auditor", "held": false], ["person": "u-cy", "role": "admin", "held": false],
        ])

        // Offboarding hands over only to a successor, and says what it did.
        let ada = try #require(model.people?.first { $0.id == "u-ada" })
        core.forget()
        core.answers["adminOffboard"] = #"{"reowned": 214, "claimsHanded": 3, "claimsReleased": 0}"#
        let alone = await model.offboard(cy, successor: nil, handOver: true)
        #expect(alone && core.parameters(of: "adminOffboard") == ["person": "u-cy"])
        let handed = await model.offboard(cy, successor: ada, handOver: true)
        #expect(handed)
        #expect(core.parameters(of: "adminOffboard") == ["person": "u-cy", "successor": "u-ada", "handOver": true])
        #expect(model.notice?.title == "Cy Young Was Offboarded" && model.notice?.message.contains("214") == true)

        // A space is made, then its Managers named.
        core.forget()
        core.answers["adminCreateSpace"] = "\"s-new\""
        let made = await model.makeSpace(AdminSpaceWritten(name: " Research ", description: "", restricted: true, managers: ["u-ada"]))
        #expect(made)
        #expect(core.ops == ["adminCreateSpace", "adminAppointManager", "adminSpaces"])
        #expect(core.parameters(of: "adminCreateSpace") == ["name": "Research", "restricted": true])
        #expect(core.parameters(of: "adminAppointManager") == ["space": "s-new", "principal": "u-ada"] && model.space == "s-new")
        let unnamed = await model.makeSpace(AdminSpaceWritten(name: "  "))
        #expect(!unnamed)

        // Emergency access is asked for, and decided.
        core.forget()
        core.answers["adminRequestEmergency"] = request("e9", state: "waiting")
        let asked = await model.requestAccess(AdminRequestWritten(object: "s-plat", hours: 8, reason: "A dispute"))
        #expect(asked && core.ops == ["adminRequestEmergency", "adminEmergency"] && model.request == "e9")
        #expect(core.parameters(of: "adminRequestEmergency") == ["object": "s-plat", "reason": "A dispute", "hours": 8])
        let waiting = try #require(model.requests?.first { $0.id == "e2" })
        await model.decide(waiting, approve: false)
        #expect(core.parameters(of: "adminDecideEmergency") == ["request": "e2", "approve": false])
    }

    @Test func anOwnerRenamesTheOrg() async throws {
        let (model, core) = try await started()
        #expect(model.renamesOrg && model.orgName == "Northwind")
        core.forget()
        let renamed = await model.renameOrg(to: " Northwind Labs ")
        #expect(renamed && core.ops == ["adminRenameOrg"] && core.parameters(of: "adminRenameOrg") == ["name": "Northwind Labs"])
        // An empty name is not asked for, nor the one it has.
        core.forget()
        let (empty, same) = (await model.renameOrg(to: "  "), await model.renameOrg(to: "Northwind"))
        #expect(!empty && same && core.ops.isEmpty)
        // What the server refuses is said, in the sheet, which stays.
        core.failures["adminRenameOrg"] = Core.Failure(kind: .refused, message: "no")
        let refused = await model.renameOrg(to: "Other")
        #expect(!refused && model.failure == "The server refused: no")
        // What is typed in the sidebar finds it, as it does a policy.
        model.filter = "northw"
        #expect(model.showsOrgName && model.shown(AdminPolicy.allCases).isEmpty)
        model.filter = "trash"
        #expect(!model.showsOrgName)
        // An Admin sees the name, and has no button to change it.
        let (admin, _) = try await started(["admin"])
        #expect(!admin.renamesOrg && admin.orgName == "Northwind")
    }

    @Test func whatTheServerRefusesIsSaid() async throws {
        let (model, core) = try await started()
        let macbook = try #require(model.devices?.first { $0.id == "d1" })
        core.forget()
        core.failures["adminRevokeDevice"] = Core.Failure(kind: .refused, message: "you may not revoke devices")
        await model.revoke(macbook)
        #expect(model.failure == "The server refused: you may not revoke devices")
        // What is shown is read again all the same: it is as the server has it.
        #expect(core.ops == ["adminRevokeDevice", "adminDevices", "adminPeople"] && !model.busy)
        // A policy that could not be set goes back to what the server says.
        model.failure = nil
        core.failures["adminSetPolicy"] = Core.Failure(kind: .notAllowed, message: "no")
        await model.set(.trashDays, to: .number(7))
        #expect(model.policies?.trashDays == 90 && model.failure == "That can’t be done: no")

        // A server that cannot be reached as the window opens: nothing is shown but why.
        let offline = FakeCore()
        offline.failures["adminPolicies"] = Core.Failure(kind: .unreachable, message: "offline")
        let unread = AdminModel()
        await unread.use(offline, account, names: try names(["admin"]))
        #expect(!unread.loaded && unread.failure == "The server could not be reached. offline" && offline.ops == ["adminPolicies"])
        // Try Again reads it.
        offline.failures = [:]
        await unread.refresh()
        #expect(unread.loaded && unread.failure == nil && unread.people?.count == 3)
    }

    @Test func theAuditLogIsReadByPageAndExported() async throws {
        let (model, core) = try await started(["auditor"])
        // An Auditor sees the audit log alone, and nothing else is asked for them.
        #expect(model.areas == [.audit] && model.area == .audit && model.loaded && !model.showsStarted)
        #expect(core.ops == ["adminAudit", "adminAuditChain"])
        #expect(model.entries?.count == 4 && model.chain?.rows == 48213 && model.chainChecked != nil)
        core.forget()
        await model.show(.people)
        #expect(model.area == .audit && model.people == nil && core.ops.isEmpty, "there is no way to another area")

        // What narrows the log is asked of the server.
        core.forget()
        model.filter = "kestrel"
        model.auditActor = "u-ada"
        model.auditAction = "grant"
        await model.searchAudit()
        #expect(core.parameters(of: "adminAudit") == ["limit": 100, "text": "kestrel", "actor": "u-ada", "action": "grant"])
        // No earlier rows: the page was not full.
        core.forget()
        await model.readMoreAudit()
        #expect(core.ops.isEmpty)

        // A full page has more before it, asked for from its last row.
        let page = (1...100).reversed().map { #"{"seq": \#($0 + 100), "at": "2026-12-24T16:30:00Z", "actor": null, "action": "sign_in", "object": null, "details": {}, "hash": "aa"}"# }
        core.answers["adminAudit"] = "[" + page.joined(separator: ",") + "]"
        await model.searchAudit()
        #expect(model.entries?.count == 100 && model.moreEntries)
        core.answers["adminAudit"] = audit
        core.forget()
        await model.readMoreAudit()
        #expect(core.parameters(of: "adminAudit")?["before"] as? Int == 101)
        #expect(model.entries?.count == 104 && !model.moreEntries)

        // An export asks for the rows as an export, and writes them oldest first, a line each.
        model.filter = ""
        model.auditActor = nil
        model.auditAction = nil
        let file = FileManager.default.temporaryDirectory.appending(path: "audit-\(UUID().uuidString).jsonl")
        defer { try? FileManager.default.removeItem(at: file) }
        core.forget()
        let written = await model.exportAudit(to: file)
        #expect(written == 4)
        #expect(core.parameters(of: "adminAudit") == ["limit": 100] && core.asked.first?.parameters == ["limit": 1000, "export": true])
        let lines = try String(contentsOf: file, encoding: .utf8).split(separator: "\n")
        #expect(lines.count == 4)
        let first = try #require(try JSONSerialization.jsonObject(with: Data(lines[0].utf8)) as? [String: Any])
        #expect(first["seq"] as? Int == 48210 && first["action"] as? String == "policy_changed")
        // A row's details go out as the log wrote them.
        let last = try #require(try JSONSerialization.jsonObject(with: Data(lines[3].utf8)) as? [String: Any])
        #expect(last["seq"] as? Int == 48213 && (last["details"] as? [String: Any])?["emergency"] as? String == "e1")
        #expect(model.notice?.title == "The Audit Log Was Exported")

        // Checking the chain walks it again.
        core.forget()
        core.answers["adminAuditChain"] = #"{"rows": 48214, "head": "ab", "brokenAt": 48000}"#
        await model.checkChain()
        #expect(core.ops == ["adminAuditChain"] && model.chain?.brokenAt == 48000)
    }

    @Test func aMemberSeesNothingAndNothingIsAskedForThem() async throws {
        let core = FakeCore()
        let names = try names([])
        let model = AdminModel()
        await model.use(core, account, names: names)
        #expect(model.areas.isEmpty && model.area == nil && !model.loaded && !model.showsStarted)
        for area in AdminArea.allCases { await model.show(area) }
        await model.refresh()
        #expect(model.area == nil && model.people == nil && model.entries == nil)
        #expect(core.ops.isEmpty, "the server is not asked what it would refuse")
        #expect(model.waiting == AdminCount() && !model.givesRoles)
        #expect(AdminRules.areas(for: names.orgRoles).isEmpty)

        // Made an Admin while the window is open, they are shown it; with the role taken
        // back, nothing again.
        names.apply(try decode(Directory.self, directory(roles: ["admin"])))
        await model.follow()
        #expect(model.areas == AdminArea.allCases && model.area == .people && model.people?.count == 3)
        names.apply(try decode(Directory.self, directory(roles: [])))
        await model.follow()
        #expect(model.areas.isEmpty && model.area == nil && model.people == nil && model.policies == nil)
    }

    // MARK: Health's columns

    @Test func healthsCardsStandInColumnsAndNoneOverAnother() {
        // As many columns as fit, of one width, the space between them counted.
        #expect(ColumnsLayout.columns(in: 1400, least: 300, spacing: 14).count == 4)
        #expect(ColumnsLayout.columns(in: 927, least: 300, spacing: 14) == (2, 456.5))
        #expect(ColumnsLayout.columns(in: 928, least: 300, spacing: 14) == (3, 300))
        // A width too narrow for one still has one, as wide as there is; and one with no end
        // has one of the least width.
        #expect(ColumnsLayout.columns(in: 200, least: 300, spacing: 14) == (1, 200))
        #expect(ColumnsLayout.columns(in: .infinity, least: 300, spacing: 14) == (1, 300))

        // The first cards are along the top; each after goes under the shortest column, and
        // of two as short, the one nearer the start.
        let placed = ColumnsLayout.places(of: [340, 160, 100, 150, 100, 230], columns: 3, spacing: 14)
        #expect(placed.places.map(\.column) == [0, 1, 2, 2, 1, 2])
        #expect(placed.places.map(\.top) == [0, 0, 0, 114, 174, 278])
        #expect(placed.height == 508)
        // None is over another: in each column, a card starts the spacing under the one before.
        let heights: [CGFloat] = [340, 160, 100, 150, 100, 230]
        for column in 0..<3 {
            let cards = placed.places.indices.filter { placed.places[$0].column == column }
            for (before, after) in zip(cards, cards.dropFirst()) {
                #expect(placed.places[after].top == placed.places[before].top + heights[before] + 14)
            }
        }
        // One column is a plain stack; none at all has no height.
        #expect(ColumnsLayout.places(of: [10, 20, 30], columns: 1, spacing: 14).places.map(\.top) == [0, 24, 58])
        #expect(ColumnsLayout.places(of: [], columns: 3, spacing: 14).height == 0)
    }

    // MARK: Mail addresses and shared mailboxes

    @Test func anAddressAndAMailboxAreWrittenAsTheServerTakesThem() {
        // What is before an address's @: lower case, with no space or @ in it.
        #expect(AdminRules.local("  Ada.L ") == "ada.l" && AdminRules.local("") == nil && AdminRules.local("a@b") == nil && AdminRules.local("a b") == nil)
        // A mailbox's name in Mail, with or without the @ it is shown with.
        #expect(AdminRules.mailboxAddress("Support@") == "support" && AdminRules.mailboxAddress("customer-support.1_x") == "customer-support.1_x")
        #expect(AdminRules.mailboxAddress("sup port") == nil && AdminRules.mailboxAddress("@") == nil && AdminRules.mailboxAddress("café") == nil)
        // Offered from the mailbox's name, and the ticket key from that.
        #expect(AdminRules.mailboxAddress(suggestedFor: " Customer Support ") == "customer-support" && AdminRules.mailboxAddress(suggestedFor: "Café & Bar") == "cafe-bar")
        #expect(AdminRules.ticketKey(suggestedFor: "customer-support") == "CUSTOMERSU" && AdminRules.ticketKey(suggestedFor: "2nd-line") == "NDLINE")
        // A ticket key: a capital letter, then capital letters or digits, two to ten in all.
        #expect(AdminRules.ticketKey(" sup ") == "SUP" && AdminRules.ticketKey("A1") == "A1")
        #expect(AdminRules.ticketKey("S") == nil && AdminRules.ticketKey("1AB") == nil && AdminRules.ticketKey("ABCDEFGHIJK") == nil && AdminRules.ticketKey("AB-C") == nil)

        // What is enough to ask the server for a mailbox: its name, its name in Mail and its
        // group; an address, if a domain was chosen; a key, if its mail becomes tickets.
        var written = AdminMailboxWritten(name: "Support", address: "support", group: "g-eng")
        #expect(written.valid)
        written.domain = "northwind.example"
        #expect(!written.valid)
        written.local = "help"
        written.tickets = true
        #expect(!written.valid)
        written.key = "SUP"
        #expect(written.valid)
        written.group = ""
        #expect(!written.valid)
    }

    @Test func addressesAreGivenAndSharedMailboxesAreMadeAndChanged() async throws {
        let core = FakeCore()
        let model = AdminModel()
        let names = Names()
        names.apply(try decode(Directory.self, directory(roles: ["owner"], mailboxes: sharedMailboxes)))
        await model.use(core, account, names: names)

        // An address is given on a verified domain alone, and the one still waiting is named.
        #expect(model.addressDomains.map(\.name) == ["northwind.example"])
        #expect(model.addressDomainsNote == "Only verified domains are offered. northwind.dev is not verified yet: see Mail Domains.")
        // The shared mailboxes are the directory's, by their name in Mail: not Ada's own.
        #expect(model.mailboxes.map(\.address) == ["billing", "support"] && model.count(in: .mailboxes) == 2)
        let billing = try #require(model.mailboxes.first)
        let support = try #require(model.mailboxes.last)
        #expect(support.tickets && support.ticketKey == "SUPPORT" && !billing.tickets && billing.name == "Billing")
        #expect(model.readers(of: support).hasPrefix("Engineering, 1 "))
        #expect(model.addresses(of: support).map(\.address) == ["support@northwind.example"] && model.addresses(of: billing).isEmpty)
        // What was typed narrows them, by either name.
        model.filter = "bill"
        #expect(model.shownMailboxes == [billing])
        model.filter = ""

        // An address for someone's own mailbox, then for a shared one: asked as the server
        // takes it, and the addresses are read again.
        let ada = try #require(model.people?.first)
        core.forget()
        core.answers["adminAddAddress"] = """
        {"address": "ada.l@northwind.example", "mailbox": "mb1", "user": "u-ada", "roleAddress": null, "createdAt": "2026-12-25T10:00:00Z", "verified": true, "sends": false}
        """
        #expect(await model.addAddress(" Ada.L ", at: "northwind.example", to: .person(ada)))
        #expect(core.ops == ["adminAddAddress", "adminAddresses"])
        #expect(core.parameters(of: "adminAddAddress") == ["address": "ada.l@northwind.example", "user": "u-ada"])
        core.forget()
        #expect(await model.addAddress("help", at: "northwind.example", to: .mailbox(support)))
        #expect(core.parameters(of: "adminAddAddress") == ["address": "help@northwind.example", "mailbox": "mb2"])
        // What could not be an address is not asked for.
        core.forget()
        #expect(await model.addAddress("a b", at: "northwind.example", to: .person(ada)) == false && core.ops.isEmpty)
        // The one mail goes out from is chosen by its address.
        core.forget()
        await model.send(from: "ada.l@northwind.example")
        #expect(core.ops == ["adminSendFrom", "adminAddresses"] && core.parameters(of: "adminSendFrom") == ["address": "ada.l@northwind.example"])
        core.forget()
        // One is taken away by its address.
        let given = try #require(model.addresses(of: ada).first)
        await model.remove(given)
        #expect(core.ops == ["adminRemoveAddress", "adminAddresses"] && core.parameters(of: "adminRemoveAddress") == ["address": "ada@northwind.example"])

        // A mailbox is made, then given its address and its tickets, by the id the server
        // gave it; and it is the one shown.
        core.forget()
        core.answers["adminCreateMailbox"] = "\"mb9\""
        let made = await model.makeMailbox(AdminMailboxWritten(name: " Sales ", address: "Sales@", group: "g-eng", local: "sales", domain: "northwind.example", tickets: true, key: "sales"))
        #expect(made && core.ops == ["adminCreateMailbox", "adminAddAddress", "adminUpdateMailbox", "adminAddresses"])
        #expect(core.parameters(of: "adminCreateMailbox") == ["address": "sales", "name": "Sales", "group": "g-eng"])
        #expect(core.parameters(of: "adminAddAddress") == ["address": "sales@northwind.example", "mailbox": "mb9"])
        #expect(core.parameters(of: "adminUpdateMailbox") == ["mailbox": "mb9", "support": true, "ticketKey": "SALES"])
        #expect(model.peopleScope == .mailboxes && model.mailbox == "mb9" && model.failure == nil)
        // With no address and no tickets, it is made and nothing more is asked.
        core.forget()
        #expect(await model.makeMailbox(AdminMailboxWritten(name: "Press", address: "press", group: "g-eng")))
        #expect(core.ops == ["adminCreateMailbox", "adminAddresses"])
        // What the server refuses is said, and nothing follows it.
        core.forget()
        core.failures["adminCreateMailbox"] = Core.Failure(kind: .refused, message: "a mailbox at `press@` already exists")
        #expect(await model.makeMailbox(AdminMailboxWritten(name: "Press", address: "press", group: "g-eng", tickets: true, key: "PR")) == false)
        #expect(core.ops == ["adminCreateMailbox"] && model.failure == "The server refused: a mailbox at `press@` already exists")
        model.failure = nil

        // Its name, who reads it, and its tickets are each changed alone.
        core.forget()
        await model.rename(support, to: " Help desk ")
        #expect(core.ops == ["adminUpdateMailbox"] && core.parameters(of: "adminUpdateMailbox") == ["mailbox": "mb2", "name": "Help desk"])
        core.forget()
        await model.setReaders("g-eng", of: support)
        #expect(core.ops.isEmpty, "the group it has already is not asked for")
        await model.setReaders("g-ops", of: support)
        #expect(core.parameters(of: "adminUpdateMailbox") == ["mailbox": "mb2", "group": "g-ops"])
        core.forget()
        await model.setTickets(false, of: support)
        #expect(core.parameters(of: "adminUpdateMailbox") == ["mailbox": "mb2", "support": false])
        core.forget()
        await model.setTickets(true, key: "b", of: billing)
        #expect(core.ops.isEmpty, "a key that could not be one is not asked for")
        await model.setTickets(true, key: " bill ", of: billing)
        #expect(core.parameters(of: "adminUpdateMailbox") == ["mailbox": "mb3", "support": true, "ticketKey": "BILL"])
    }

    @Test func aCardsNamesTakeTheirWidthAndItsValuesTheRest() {
        // The values have all the width the names leave, not half of it.
        #expect(FactsLayout.columns(names: 40, values: 200, across: 18, in: 286) == (40, 228, true))
        // In the width that gave it, its widest line's, it is laid out the same.
        #expect(FactsLayout.columns(names: 40, values: 200, across: 18, in: 258) == (40, 200, true))
        // A value too long for its line wraps in what the names leave.
        #expect(FactsLayout.columns(names: 40, values: 400, across: 18, in: 286) == (40, 228, false))
        // Names wider than half give way, so the values always have half.
        #expect(FactsLayout.columns(names: 200, values: 90, across: 18, in: 286) == (134, 134, false))
        // With no width to fit in, each is as wide as it likes; with none at all, neither has any.
        #expect(FactsLayout.columns(names: 40, values: 200, across: 18, in: nil) == (40, 200, true))
        #expect(FactsLayout.columns(names: 40, values: 200, across: 18, in: 10) == (0, 0, false))
    }
}
