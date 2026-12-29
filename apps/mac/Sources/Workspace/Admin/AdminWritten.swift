import Foundation

// What someone writes in Admin's sheets, and what of it is asked of the core. The server
// decides whether each is allowed; these only say when there is enough to ask.

/// A space to make (spec 10.1): its name, what it is for, who sees it and who manages it.
struct AdminSpaceWritten: Equatable {
    var name = ""
    var description = ""
    /// Only those its Managers add see it; otherwise everyone in the org does.
    var restricted = false
    /// The people and groups to make its Managers.
    var managers: [String] = []

    var valid: Bool { !name.trimmed.isEmpty }
}

/// A shared mailbox to make (spec 8.3): its name, its name in Mail, the group that reads and
/// answers it, an address on one of the org's domains if it is to have one, and whether
/// customers' mail to it becomes tickets.
struct AdminMailboxWritten: Equatable {
    var name = ""
    /// Its name in Mail, without the `@`: offered from its name until it is typed over.
    var address = ""
    var group = ""
    /// What is before the `@` of its address outside the org: its name in Mail, until typed over.
    var local = ""
    /// The verified domain its address is on; empty for no address yet.
    var domain = ""
    var tickets = false
    var key = ""

    /// Enough to ask the server: a name, a name in Mail, a group; an address that could be
    /// one, if a domain was chosen; and a ticket key, if its mail becomes tickets.
    var valid: Bool {
        !name.trimmed.isEmpty && AdminRules.mailboxAddress(address) != nil && !group.isEmpty
            && (domain.isEmpty || AdminRules.local(local) != nil)
            && (!tickets || AdminRules.ticketKey(key) != nil)
    }
}

/// A request for emergency access (spec 4.11): to what, for how long, and why.
struct AdminRequestWritten: Equatable {
    /// The space asked for, by its id.
    var object = ""
    var hours = 24
    var reason = ""

    var valid: Bool { !object.isEmpty && !reason.trimmed.isEmpty }
}

/// Which rows of the audit log are read: what was typed, and who and what was chosen.
struct AdminAuditQuery: Equatable {
    var text = ""
    /// Only what this person did.
    var actor: String?
    /// Only this action, as the server names it.
    var action: String?

    /// As `adminAudit` takes it.
    var parameters: [String: Any] {
        var parameters: [String: Any] = [:]
        if !text.trimmed.isEmpty { parameters["text"] = text.trimmed }
        if let actor { parameters["actor"] = actor }
        if let action { parameters["action"] = action }
        return parameters
    }
}

/// The backups' settings as they are written (decision 0190): when, for how long, and where.
struct AdminBackupsWritten: Equatable {
    /// How often a backup may be taken, in hours; 0 is never.
    static let schedules = [0, 1, 2, 3, 4, 6, 8, 12, 24]
    /// For how many days backups may be kept, with what they are kept for now.
    static let keeps = [7, 14, 30, 90, 365]

    var everyHours = 0
    var atHour = 3
    var timeZone = "UTC"
    var keepDays = 14
    /// Whether they go to an S3 bucket, not the server's own folder.
    var toBucket = false
    var bucket = ""
    var region = ""
    /// The service's address; empty for AWS.
    var endpoint = ""
    var accessKeyID = ""
    /// The bucket's secret, when it changes: the server keeps the one it has otherwise, and
    /// never sends it here.
    var secret = ""

    init() {}

    /// The settings as they are, to change.
    init(_ settings: AdminBackups.Settings) {
        everyHours = settings.everyHours
        atHour = settings.atHour
        timeZone = settings.timeZone
        keepDays = settings.keepDays
        toBucket = settings.place.kind == "s3"
        bucket = settings.place.bucket ?? ""
        region = settings.place.region ?? ""
        endpoint = settings.place.endpoint ?? ""
        accessKeyID = settings.place.accessKeyId ?? ""
    }

    /// Whether there is enough to ask the server, which checks the rest.
    var valid: Bool {
        !toBucket || (!bucket.trimmed.isEmpty && !region.trimmed.isEmpty && !accessKeyID.trimmed.isEmpty)
    }

    /// The days backups may be kept for, with what is chosen among them.
    var keeps: [Int] {
        Self.keeps.contains(keepDays) ? Self.keeps : (Self.keeps + [keepDays]).sorted()
    }

    /// As `adminSetBackups` takes it.
    var parameters: [String: Any] {
        var place: [String: Any] = ["kind": "folder"]
        if toBucket {
            place = ["kind": "s3", "bucket": bucket.trimmed, "region": region.trimmed, "accessKeyId": accessKeyID.trimmed]
            if !endpoint.trimmed.isEmpty { place["endpoint"] = endpoint.trimmed }
        }
        var parameters: [String: Any] = ["everyHours": everyHours, "atHour": atHour, "timeZone": timeZone, "keepDays": keepDays, "place": place]
        if toBucket, !secret.isEmpty { parameters["secret"] = secret }
        return parameters
    }
}
