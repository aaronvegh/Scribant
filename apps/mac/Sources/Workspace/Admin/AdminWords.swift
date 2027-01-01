import Foundation

/// How Admin words what the core tells it (spec 10.1): its areas, roles, devices, policies,
/// the audit log's actions, and what became of a request for emergency access.
enum AdminWords {
    // MARK: Areas

    static func title(of area: AdminArea) -> String {
        switch area {
        case .gettingStarted: String(localized: "Getting Started")
        case .people: String(localized: "People")
        case .devices: String(localized: "Devices")
        case .spaces: String(localized: "Spaces")
        case .policies: String(localized: "Policies")
        case .mailDomains: String(localized: "Mail Domains")
        case .audit: String(localized: "Audit")
        case .emergency: String(localized: "Emergency Access")
        case .health: String(localized: "Health")
        }
    }

    /// Several things said of an area, as one line: "6 people, 1 invited".
    static func line(_ parts: [String]) -> String {
        parts.joined(separator: ", ")
    }

    static func people(_ count: Int) -> String { String(localized: "\(count) people") }
    static func mailboxes(_ count: Int) -> String { String(localized: "\(count) shared mailboxes") }

    /// What a mailbox's addresses are for, under them.
    static func aboutAddresses(of target: AdminAddressTarget, choice: Bool) -> String {
        switch (target, choice) {
        case (.person, false): String(localized: "Mail from outside to these arrives in their own mailbox, and they send outside the org from them.")
        case (.person, true): String(localized: "Mail from outside to any of these arrives in their own mailbox. New mail and replies go out from the one chosen.")
        case (.mailbox, false): String(localized: "Mail from outside to these arrives here, and its people answer from them.")
        case (.mailbox, true): String(localized: "Mail from outside to any of these arrives here. New mail and replies go out from the one chosen.")
        }
    }

    /// The title of the sheet that gives an address: whose it is to be.
    static func addAddress(for target: AdminAddressTarget) -> String {
        switch target {
        case .person(let person): String(localized: "Add an Address for \(person.name)")
        case .mailbox(let mailbox): String(localized: "Add an Address for \(mailbox.name)")
        }
    }

    /// What an address does, under the sheet's title.
    static func aboutAddress(for target: AdminAddressTarget, org: String) -> String {
        switch target {
        case .person(let person):
            String(localized: "Mail from outside to it arrives in \(person.name)’s own mailbox, and they can send outside \(org) from it.")
        case .mailbox(let mailbox):
            String(localized: "Mail from outside to it arrives in \(mailbox.name), and its people can answer outside \(org) from it.")
        }
    }
    static func devices(_ count: Int) -> String { String(localized: "\(count) devices") }
    static func rows(_ count: Int) -> String { String(localized: "\(count) rows") }
    static func items(_ count: Int) -> String { String(localized: "\(count) items") }

    /// A scope over a list, with how many it holds: "Invited (1)".
    static func scope(_ title: String, _ count: Int) -> String {
        "\(title) (\(count.formatted()))"
    }

    static func scope(_ scope: AdminPeopleScope) -> String {
        switch scope {
        case .people: String(localized: "People")
        case .invited: String(localized: "Invited")
        case .left: String(localized: "Left")
        case .mailboxes: String(localized: "Mailboxes")
        }
    }

    static func scope(_ scope: AdminDevicesScope) -> String {
        switch scope {
        case .all: String(localized: "All")
        case .waiting: String(localized: "Waiting")
        case .revoked: String(localized: "Revoked")
        }
    }

    static func scope(_ scope: AdminSpacesScope) -> String {
        switch scope {
        case .open: String(localized: "Open")
        case .archived: String(localized: "Archived")
        }
    }

    // MARK: Roles

    /// An org role, or Member for none.
    static func role(_ role: String?) -> String {
        switch role {
        case "owner": String(localized: "Owner")
        case "admin": String(localized: "Admin")
        case "auditor": String(localized: "Auditor")
        case nil: String(localized: "Member")
        default: role ?? ""
        }
    }

    /// The role someone holds, as a list shows it: the one that may do most.
    static func role(of roles: [String]) -> String {
        role(AdminRules.role(of: roles))
    }

    /// What the sidebar's foot says of the person, since their role decides what is here.
    static func youAre(_ roles: [String]) -> String? {
        switch AdminRules.role(of: roles) {
        case "owner": String(localized: "You’re an Owner")
        case "admin": String(localized: "You’re an Admin")
        case "auditor": String(localized: "You’re an Auditor")
        default: nil
        }
    }

    // MARK: Times and sizes

    /// When someone or something was last seen, in a list: the hour today, then the day,
    /// then the date; Never for what has not connected.
    static func seen(_ date: Date?, now: Date = .now, calendar: Calendar = .current) -> String {
        guard let date else { return String(localized: "Never") }
        return MailWords.short(min(date, now), now: now, calendar: calendar)
    }

    /// The same, under a device's name: "Seen 11:15 AM".
    static func lastSeen(_ date: Date?, now: Date = .now, calendar: Calendar = .current) -> String {
        guard let date else { return String(localized: "Never connected") }
        return String(localized: "Seen \(MailWords.short(min(date, now), now: now, calendar: calendar))")
    }

    /// A day, in full: "Sep 24, 2026".
    static func day(_ date: Date) -> String {
        date.formatted(.dateTime.year().month(.abbreviated).day())
    }

    /// A moment: the day in words when it is near, and the hour.
    static func moment(_ date: Date, now: Date = .now, calendar: Calendar = .current) -> String {
        MailWords.stamp(date, now: now, calendar: calendar)
    }

    /// A size in bytes, as the Finder says one.
    static func size(_ bytes: Int) -> String {
        Int64(bytes).formatted(.byteCount(style: .file))
    }

    // MARK: Devices

    static func platform(_ platform: String) -> String {
        switch platform {
        case "macos": String(localized: "Mac")
        case "ios": String(localized: "iPhone")
        case "ipados": String(localized: "iPad")
        case "windows": String(localized: "Windows")
        case "linux": String(localized: "Linux")
        case "android": String(localized: "Android")
        default: platform
        }
    }

    static func symbol(of device: AdminDevice) -> String {
        switch device.platform {
        case "macos": "laptopcomputer"
        case "ios": "iphone"
        case "ipados": "ipad"
        case "android": "smartphone"
        default: "desktopcomputer"
        }
    }

    /// Whether a device's hardware key is in Apple's Secure Enclave.
    private static func apple(_ device: AdminDevice) -> Bool {
        ["macos", "ios", "ipados"].contains(device.platform)
    }

    /// A device's kind of key, under its name.
    static func key(of device: AdminDevice) -> String {
        if device.keyKind == "software" { return String(localized: "Software key") }
        return apple(device) ? String(localized: "Secure Enclave key") : String(localized: "Hardware key")
    }

    /// Where a device's key is kept, said in full.
    static func keyKept(of device: AdminDevice) -> String {
        if device.keyKind == "software" { return String(localized: "In software, on the device’s disk") }
        return apple(device)
            ? String(localized: "In the Secure Enclave: it cannot leave the device")
            : String(localized: "In the device’s hardware: it cannot leave the device")
    }

    /// A device's line under its name: "Mac · Secure Enclave key".
    static func kind(of device: AdminDevice) -> String {
        "\(platform(device.platform)) · \(key(of: device))"
    }

    // MARK: Policies

    static var orgName: String { String(localized: "Name") }
    static var aboutOrgName: String { String(localized: "What everyone sees in every app.") }

    static func title(of policy: AdminPolicy) -> String {
        switch policy {
        case .deviceApproval: String(localized: "Approve new devices")
        case .softwareKeys: String(localized: "Allow software keys")
        case .wipeDays: String(localized: "Wipe a device not seen for")
        case .maxDevices: String(localized: "Devices per person")
        case .spaceCreation: String(localized: "Who can create spaces")
        case .externalMail: String(localized: "Who can send mail outside the org")
        case .externalPreviews: String(localized: "Link previews")
        case .mailReceipts: String(localized: "Read receipts on mail inside the org")
        case .trashDays: String(localized: "Keep what is in the Trash for")
        case .emergencyApproval: String(localized: "Emergency access needs a second approver")
        case .mobilePush: String(localized: "Push through the relay")
        }
    }

    static func about(_ policy: AdminPolicy) -> String {
        switch policy {
        case .deviceApproval: String(localized: "An Owner or Admin approves each device before it can connect. Off, an invitation is enough.")
        case .softwareKeys: String(localized: "Devices without a Secure Enclave, such as the command line, keep their key in software. They are labelled.")
        case .wipeDays: String(localized: "A device that has not connected for this long deletes what it holds of the org.")
        case .maxDevices: String(localized: "The most devices one person may enrol.")
        case .spaceCreation: String(localized: "Whoever creates a space manages it.")
        case .externalMail: String(localized: "From a mailbox with an address on a verified domain.")
        case .externalPreviews: String(localized: "The server fetches a preview of links from outside the org. Turning it off forgets those kept.")
        case .mailReceipts: String(localized: "Senders see when their mail was read.")
        case .trashDays: String(localized: "After this long, what was trashed is deleted for good.")
        case .emergencyApproval: String(localized: "Another Owner or Admin approves a request before anything is seen. Recommended for teams over 20.")
        case .mobilePush: String(localized: "Alerts reach iPhones and iPads through the project’s relay, which sees no content.")
        }
    }

    /// A policy by the name the audit log gives it, if it is one of these.
    static func policy(logged name: String) -> String? {
        AdminPolicy.allCases.first { $0.logName == name }.map(title(of:))
    }

    static func days(_ count: Int) -> String { String(localized: "\(count) days") }

    /// One of a policy's values, in its menu.
    static func value(_ value: AdminPolicyValue, of policy: AdminPolicy) -> String {
        switch (policy, value) {
        case (.wipeDays, .number(nil)): String(localized: "Never")
        case (.maxDevices, .number(nil)): String(localized: "No limit")
        case (.maxDevices, .number(let most?)): most.formatted()
        case (_, .number(let count?)): days(count)
        case (_, .number(nil)): String(localized: "None")
        case (.spaceCreation, .word("members")): String(localized: "All members")
        case (.externalMail, .word("members")): String(localized: "Each mailbox’s people")
        case (_, .word("admins")): String(localized: "Owners and Admins")
        case (_, .word("nobody")): String(localized: "Nobody")
        case (_, .word(let word)): word
        case (_, .on(let on)): on ? String(localized: "On") : String(localized: "Off")
        }
    }

    /// Who last changed a policy, and when, under it.
    static func changed(by name: String, on date: Date, now: Date = .now, calendar: Calendar = .current) -> String {
        let day = calendar.isDate(date, equalTo: now, toGranularity: .year)
            ? date.formatted(.dateTime.month(.abbreviated).day())
            : AdminWords.day(date)
        return String(localized: "Changed by \(name) on \(day)")
    }

    // MARK: Mail domains

    /// A record's kind, as DNS people say it.
    static func record(_ kind: String) -> String {
        kind.uppercased()
    }

    /// What the last check found of a record, when it is not right.
    static func found(_ record: AdminMailDomain.Record) -> String? {
        guard record.status != "ok" else { return nil }
        if let note = record.note, !note.isEmpty { return note }
        switch record.status {
        case "unchecked": return String(localized: "Not checked yet.")
        case "missing": return String(localized: "DNS has no such record.")
        case "wrong", "warning":
            return record.found.isEmpty ? String(localized: "DNS has another record there.") : String(localized: "DNS has: \(record.found.joined(separator: " · "))")
        case "failed": return String(localized: "The record could not be looked up.")
        default: return record.status
        }
    }

    // MARK: Audit

    /// What an audit row's action means, in words; one this version does not know is said
    /// as the server names it, with spaces.
    static func action(_ action: String) -> String {
        switch action {
        case "grant": String(localized: "Gave access")
        case "revoke": String(localized: "Took access away")
        case "grant_lapsed": String(localized: "Access ran out")
        case "owner": String(localized: "Changed an owner")
        case "update": String(localized: "Changed something")
        case "transition": String(localized: "Moved something on")
        case "trash": String(localized: "Moved something to the Trash")
        case "purge": String(localized: "Deleted something for good")
        case "text_read": String(localized: "Read something")
        case "attachment_access": String(localized: "Opened a file")
        case "link_created": String(localized: "Made a link")
        case "link_removed": String(localized: "Removed a link")
        case "user_created": String(localized: "Invited someone")
        case "user_disabled": String(localized: "Disabled someone")
        case "user_enabled": String(localized: "Enabled someone")
        case "user_offboarded": String(localized: "Offboarded someone")
        case "org_role_assigned": String(localized: "Gave an org role")
        case "org_role_removed": String(localized: "Took an org role away")
        case "group_created": String(localized: "Made a group")
        case "member_added": String(localized: "Added someone to a group")
        case "member_removed": String(localized: "Took someone out of a group")
        case "enrolment_code_issued": String(localized: "Issued a code")
        case "enrolment_code_withdrawn": String(localized: "Withdrew a code")
        case "enrolment_refused": String(localized: "An enrolment was refused")
        case "device_enrolled": String(localized: "Enrolled a device")
        case "device_approved": String(localized: "Approved a device")
        case "device_refused": String(localized: "Turned a device down")
        case "device_withdrawn": String(localized: "Took back a request to join")
        case "device_revoked": String(localized: "Revoked a device")
        case "device_away_too_long": String(localized: "A device was away too long")
        case "sign_in": String(localized: "Signed in")
        case "policy_changed": String(localized: "Changed a policy")
        case "emergency_access_requested": String(localized: "Asked for emergency access")
        case "emergency_access": String(localized: "Emergency access opened")
        case "emergency_access_refused": String(localized: "Refused emergency access")
        case "emergency_access_ended": String(localized: "Ended emergency access")
        case "audit_exported": String(localized: "Exported the audit log")
        case "backups_changed": String(localized: "Changed the backup settings")
        case "backup_asked": String(localized: "Asked for a backup")
        case "upgrade_asked": String(localized: "Asked for a server upgrade")
        case "upgrade_ended": String(localized: "A server upgrade ended")
        case "address_moved": String(localized: "Moved the org to a new address")
        case "address_removed": String(localized: "Removed an old address")
        case "job_retried": String(localized: "Ran a stopped job again")
        case "mail_domain_added": String(localized: "Added a mail domain")
        case "mail_domain_removed": String(localized: "Removed a mail domain")
        case "mail_address_added": String(localized: "Gave a mail address")
        case "mail_address_chosen": String(localized: "Chose the address a mailbox sends from")
        case "mail_address_removed": String(localized: "Took a mail address away")
        case "org_created": String(localized: "Made the org")
        case "org_renamed": String(localized: "Renamed the org")
        default: readable(action)
        }
    }

    /// A name the server gives something, made readable: `types_registered` is "Types registered".
    static func readable(_ name: String) -> String {
        let words = name.replacing("_", with: " ").replacing(".", with: " ")
        return words.prefix(1).uppercased() + words.dropFirst()
    }

    /// Who did what an audit row records; the server, for what it did itself.
    static func actor(_ entry: AdminAuditEntry, name: (String) -> String) -> String {
        entry.actor.map(name) ?? String(localized: "The server")
    }

    /// What an audit row was done to, where the row or what Admin has read can name it: the
    /// policy changed, a name the log recorded, or whoever or whatever `known` names by id.
    static func subject(of entry: AdminAuditEntry, known: (String) -> String?) -> String? {
        var details: [String: JSON] = [:]
        if case .object(let recorded) = entry.details { details = recorded }
        if entry.action == "policy_changed", let policy = details.keys.sorted().compactMap(AdminWords.policy(logged:)).first {
            return policy
        }
        for key in ["name", "address"] {
            if case .string(let said)? = details[key], !said.isEmpty { return said }
        }
        for key in ["principal", "user", "device", "group", "space"] {
            if case .string(let id)? = details[key], let name = known(id) { return name }
        }
        return entry.object.flatMap(known)
    }

    /// What else an audit row recorded, a line each, as the log wrote it.
    static func details(of entry: AdminAuditEntry) -> [(name: String, value: String)] {
        guard case .object(let details) = entry.details else { return [] }
        return details.keys.sorted().map { ($0, written(details[$0] ?? .null)) }
    }

    /// A value of the log's, as JSON writes it; words without their quotes.
    static func written(_ value: JSON) -> String {
        switch value {
        case .null: return "null"
        case .bool(let flag): return flag ? "true" : "false"
        case .number(let number):
            return number == number.rounded() && abs(number) < 1e15 ? String(Int64(number)) : String(number)
        case .string(let text): return text
        case .array, .object:
            let data = try? JSONSerialization.data(withJSONObject: value.any, options: [.sortedKeys, .withoutEscapingSlashes])
            return data.map { String(decoding: $0, as: UTF8.self) } ?? ""
        }
    }

    /// A hash in groups of four, to read or compare.
    static func grouped(_ hash: String) -> String {
        let plain = Array(hash)
        return stride(from: 0, to: plain.count, by: 4).map { String(plain[$0..<min($0 + 4, plain.count)]) }.joined(separator: " ")
    }

    /// How the audit chain stands, over the log.
    static func chain(_ chain: AdminAuditChain, checked: Date) -> String {
        let time = checked.formatted(date: .omitted, time: .shortened)
        if let broken = chain.brokenAt {
            return String(localized: "Broken at row \(broken.formatted()): the log was changed. Checked \(time).")
        }
        return String(localized: "Unbroken: \(rows(chain.rows)), checked \(time).")
    }

    // MARK: Emergency access

    static func state(_ state: AdminEmergencyState) -> String {
        switch state {
        case .waiting: String(localized: "Waiting")
        case .open: String(localized: "Open now")
        case .refused: String(localized: "Refused")
        case .withdrawn: String(localized: "Withdrawn")
        case .ended: String(localized: "Ended")
        }
    }

    static func hours(_ count: Int) -> String { String(localized: "\(count) hours") }

    /// What a request asks access to: the space by its name, or what kind of thing it is.
    static func target(of request: AdminEmergencyRequest) -> String {
        if let space = request.spaceName, !space.isEmpty { return space }
        return readable(request.objectType.split(separator: ".").last.map(String.init) ?? request.objectType)
    }

    // MARK: Health

    /// When backups are taken.
    static func schedule(_ settings: AdminBackups.Settings) -> String {
        let hour = AdminWords.hour(settings.atHour)
        switch settings.everyHours {
        case 0: return String(localized: "Only when asked for")
        case 24: return String(localized: "Every day at \(hour) (\(settings.timeZone))")
        default: return String(localized: "\(every(settings.everyHours)), counted from \(hour) (\(settings.timeZone))")
        }
    }

    /// How often: "Every 6 hours".
    static func every(_ hours: Int) -> String {
        switch hours {
        case 0: String(localized: "Never")
        case 1: String(localized: "Every hour")
        case 24: String(localized: "Every day")
        default: String(localized: "Every \(hours) hours")
        }
    }

    /// An hour of the day, as the person's clock says it: "3:00 AM".
    static func hour(_ hour: Int) -> String {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .gmt
        let date = calendar.date(from: DateComponents(year: 2001, month: 1, day: 1, hour: hour)) ?? .distantPast
        var style = Date.FormatStyle(date: .omitted, time: .shortened)
        style.timeZone = .gmt
        return date.formatted(style)
    }

    /// For how long backups are kept.
    static func keep(_ days: Int) -> String {
        days == 365 ? String(localized: "1 year") : AdminWords.days(days)
    }

    /// Where backups go.
    static func place(_ place: AdminBackups.Place) -> String {
        if place.kind == "s3", let bucket = place.bucket { return String(localized: "The bucket \(bucket)") }
        return String(localized: "A folder on the server")
    }

    /// Something about the backups that needs someone, as the server found it.
    static func warning(_ warning: AdminBackups.Warning) -> String {
        switch warning.warning {
        case "service_not_running": String(localized: "The backup service is not running, so no backup is being taken. On the server’s machine: docker compose up -d")
        case "no_schedule": String(localized: "No schedule is set: backups are taken only when asked for.")
        case "no_good_backup": String(localized: "No good backup has been made.")
        case "late": String(localized: "The newest good backup is from \(warning.lastGood.map { moment($0) } ?? ""), which is too long ago.")
        case "last_failed": String(localized: "The newest backup failed: \(warning.error ?? "")")
        case "place": String(localized: "The backups could not be listed or tidied: \(warning.error ?? "")")
        default: readable(warning.warning)
        }
    }

    /// How the backups stand, in a line.
    static func backups(_ backups: AdminBackups) -> String {
        if let since = backups.runningSince { return String(localized: "A backup is being taken, since \(moment(since)).") }
        if let asked = backups.askedAt { return String(localized: "A backup was asked for at \(moment(asked)).") }
        if let good = backups.lastGood { return String(localized: "The last good backup was \(moment(good.finishedAt)).") }
        return String(localized: "No good backup has been made.")
    }

    static func things(_ count: Int) -> String {
        count == 0 ? String(localized: "Nothing needs looking at") : String(localized: "\(count) things need looking at")
    }

    // MARK: What was done

    static func offboarded(_ name: String) -> String {
        String(localized: "\(name) Was Offboarded")
    }

    /// What offboarding did, as the server counted it.
    static func offboarded(_ done: AdminOffboarded, to successor: String?) -> String {
        var lines = [String(localized: "Their account is disabled and their devices are revoked. Everything they made stays where it is.")]
        if let successor {
            lines.append(String(localized: "Things they owned, now owned by \(successor): \(done.reowned.formatted())"))
            lines.append(String(localized: "Mail they had claimed, handed to \(successor): \(done.claimsHanded.formatted())"))
        }
        if done.claimsReleased > 0 {
            lines.append(String(localized: "Mail they had claimed, back with its mailbox: \(done.claimsReleased.formatted())"))
        }
        return lines.joined(separator: "\n")
    }

    static func exported(_ count: Int, to file: String) -> String {
        String(localized: "\(rows(count)) written to \(file).")
    }

    // MARK: Getting Started

    static func title(of step: AdminStep.Kind, roles: [String]) -> String {
        switch step {
        case .server: String(localized: "Your server is running")
        case .joined: roles.contains("owner") ? String(localized: "You joined as an Owner") : String(localized: "You joined as an Admin")
        case .backups: String(localized: "Choose where backups go")
        case .phone: String(localized: "Add your phone")
        case .team: String(localized: "Invite your team")
        case .mail: String(localized: "Send and receive mail outside the org")
        case .policies: String(localized: "Look over the policies")
        }
    }

    static func about(_ step: AdminStep.Kind, version: String?) -> String {
        switch step {
        case .server: version.map { String(localized: "Version \($0).") } ?? ""
        case .joined: ThisDevice.says(
            mac: String(localized: "This Mac holds your key. Nobody else can sign in as you."),
            pad: String(localized: "This iPad holds your key. Nobody else can sign in as you."),
            phone: String(localized: "This iPhone holds your key. Nobody else can sign in as you.")
        )
        case .backups: String(localized: "A folder or an S3 bucket away from this machine. Without a backup, a failed disk loses everything.")
        case .phone: String(localized: "Get the iPhone app, then scan a code from here. Each device has its own key.")
        case .team: String(localized: "Each person gets a link that joins their first device.")
        case .mail: String(localized: "Optional. Add your domain and set the DNS records it shows you.")
        case .policies: String(localized: "The defaults are safe for most teams. Change what yours needs.")
        }
    }

    /// What a step's button says; none for what is done by being here.
    static func button(of step: AdminStep.Kind) -> String? {
        switch step {
        case .server, .joined: nil
        case .backups: String(localized: "Set Up Backups…")
        case .phone: String(localized: "Show a Code…")
        case .team: String(localized: "Invite People…")
        case .mail: String(localized: "Add a Domain…")
        case .policies: String(localized: "See the Policies")
        }
    }
}

// MARK: Upgrading the server (decision 0200)

extension AdminWords {
    /// What the Server Version card says first.
    static func upgrade(_ stage: AdminUpgradeStage, _ version: AdminServerVersion) -> String {
        switch stage {
        case .current, .done: String(localized: "This server runs \(version.version).")
        case .command, .ready: String(localized: "Version \(version.waiting?.version ?? "") is ready to install.")
        case .running(let upgrade): String(localized: "Upgrading to \(upgrade.version).")
        case .failed(let upgrade):
            switch upgrade.outcome {
            case "stopped": String(localized: "The upgrade to \(upgrade.version) stopped. Nothing was changed.")
            case "undone": String(localized: "\(upgrade.version) did not start, so this server went back to \(upgrade.from).")
            default: String(localized: "\(upgrade.version) did not start, and neither did \(upgrade.from) at first.")
            }
        }
    }

    /// Who began an upgrade, and when. `who` is their name, if they are of this org.
    static func began(_ upgrade: AdminUpgrade, who: String?) -> String {
        let at = upgrade.startedAt ?? upgrade.askedAt
        guard Calendar.current.isDateInToday(at) else {
            return who.map { String(localized: "Started by \($0), \(moment(at)).") } ?? String(localized: "Started \(moment(at)).")
        }
        return who.map { String(localized: "Started by \($0) at \(clock(at)).") } ?? String(localized: "Started at \(clock(at)).")
    }

    /// What came of an upgrade that failed, under why it did.
    static func after(_ upgrade: AdminUpgrade, who: String?) -> String {
        guard upgrade.outcome != "stopped" else {
            return String(localized: "This server still runs \(upgrade.from).") + " " + began(upgrade, who: who)
        }
        let log = String(localized: "What the new version said is in upgrade.log, in the server’s folder.")
        guard let from = upgrade.awayFrom, let to = upgrade.finishedAt else { return log }
        return String(localized: "Nothing was lost. The server was away from \(clock(from)) to \(clock(to)).") + " " + log
    }

    static func facts(of upgrade: AdminUpgrade, who: String?) -> [AdminFact] {
        var facts = [AdminFact(name: String(localized: "Upgraded"), value: moment(upgrade.finishedAt ?? upgrade.askedAt))]
        if let who { facts.append(AdminFact(name: String(localized: "By"), value: who)) }
        facts.append(AdminFact(name: String(localized: "From"), value: upgrade.from))
        if let at = upgrade.backupAt { facts.append(AdminFact(name: String(localized: "Backup"), value: moment(at))) }
        return facts
    }

    private static func clock(_ date: Date) -> String {
        date.formatted(date: .omitted, time: .shortened)
    }
}
