import Foundation

// What Admin reads of the org (spec 10.1), as the core answers each of its requests
// (crates/scribant-bridge/src/admin.rs). Nothing here is kept on the device: each is read from
// the server when its area is shown.

/// A person, as People lists them: who they are in the org, and nothing they made.
struct AdminPerson: Decodable, Equatable, Identifiable {
    /// A code an Owner or Admin issued for them that still works: their invitation, or one
    /// to recover their account. It is told by its times alone; the code is shown once, as
    /// it is made.
    struct Code: Decodable, Equatable {
        let issuedAt: Date
        let expiresAt: Date
    }

    let id: String
    let name: String
    /// Whether they may sign in. Someone disabled has left; their work stays.
    let active: Bool
    let addedAt: Date
    /// The org roles they hold: `owner`, `admin` or `auditor`. None is a Member.
    let roles: [String]
    /// The groups they were put in, by id, without All Members.
    let groups: [String]
    /// How many of their devices may sign in.
    let devices: Int
    /// Whether a device of theirs ever enrolled. Someone with none yet is invited.
    let enrolled: Bool
    let lastSeenAt: Date?
    let code: Code?
}

/// A device of the org's, as Devices lists it.
struct AdminDevice: Decodable, Equatable, Identifiable {
    let id: String
    /// Whose it is.
    let user: String
    let name: String
    /// `macos`, `ios`, `ipados`, `windows`, `linux` or `android`.
    let platform: String
    /// `hardware` or `software`.
    let keyKind: String
    /// `pending`, `active` or `revoked`.
    let state: String
    let addedAt: Date
    let lastSeenAt: Date?
    let revokedAt: Date?

    /// It waits for an Owner or Admin to approve it (spec 5.3).
    var waiting: Bool { state == "pending" }
    var revoked: Bool { state == "revoked" }
}

/// A space, by what is known about it and nothing in it (spec 4.11).
struct AdminSpace: Decodable, Equatable, Identifiable {
    let id: String
    let name: String
    let description: String?
    /// Whether every member is in it. A restricted space reaches only those it is shared with.
    let open: Bool
    /// The org's home, which is never archived.
    let home: Bool
    /// Read-only, with everything in it, until it is brought back.
    let archived: Bool
    let createdAt: Date
    /// The people and groups made Manager of it.
    let managers: [String]
    /// How many people who may sign in it reaches.
    let people: Int
    /// How many things are in it that have not been trashed.
    let items: Int
    /// The bytes of its files, every version kept.
    let bytes: Int
    /// When it, or anything in it, last changed.
    let changedAt: Date
}

/// The org's policies (spec 10.2), with who last changed each.
struct AdminPolicies: Decodable, Equatable {
    /// Who last changed a policy, and when.
    struct Changed: Decodable, Equatable {
        /// The policy, as the audit log names it: `device_approval`.
        let policy: String
        let by: String
        let at: Date
    }

    var deviceApproval: Bool
    var softwareKeys: Bool
    /// The most devices one person may have; none is no limit.
    var maxDevices: Int?
    /// `members` or `admins`.
    var spaceCreation: String
    /// `members`, `admins` or `nobody`.
    var externalMail: String
    var externalPreviews: Bool
    var mailReceipts: Bool
    var emergencyApproval: Bool
    var mobilePush: Bool
    var trashDays: Int
    /// After how many days away a device deletes what it holds of the org; none is never.
    var wipeDays: Int?
    /// Whether Getting Started is hidden.
    var startedHidden: Bool
    var changed: [Changed]
}

/// One of the org's mail domains, with the DNS records it needs (spec 6.8).
struct AdminMailDomain: Decodable, Equatable, Identifiable {
    /// A record the domain needs, and what its last check found.
    struct Record: Decodable, Equatable, Identifiable {
        /// `mx`, `spf`, `dkim` or `dmarc`.
        let kind: String
        /// Where it is published.
        let name: String
        /// `MX` or `TXT`.
        let recordType: String
        /// What to publish.
        let value: String
        /// `unchecked`, `ok`, `warning`, `missing`, `wrong` or `failed`.
        let status: String
        /// What the last check found there.
        let found: [String]
        /// Why, when it is not simply ok.
        let note: String?

        var id: String { kind }
    }

    let id: String
    let name: String
    let createdAt: Date
    let checkedAt: Date?
    /// When the last check found every record working, if it did.
    let verifiedAt: Date?
    let records: [Record]
}

/// An outside address on one of the org's mail domains.
struct AdminMailAddress: Decodable, Equatable, Identifiable {
    /// `local@domain`.
    let address: String
    let mailbox: String
    /// For a person's own mailbox, who.
    let user: String?
    /// For a role mailbox, its address inside the org, without the `@`.
    let roleAddress: String?
    let createdAt: Date
    /// Whether its domain is verified, so that mail can go out from it.
    let verified: Bool
    /// Whether its mailbox's mail goes out from it.
    let sends: Bool

    var id: String { address }
}

/// A shared mailbox (spec 8.3): one a group reads and answers together, such as `support@`,
/// as the org's directory lists it.
struct AdminSharedMailbox: Equatable, Identifiable {
    let id: String
    /// Its name in Mail, without the `@`.
    let address: String
    let name: String
    /// The group whose members read and answer it.
    let group: String?
    /// The key its tickets are numbered after; none while customers' mail to it is only mail.
    let ticketKey: String?

    var tickets: Bool { ticketKey != nil }

    /// A mailbox of the directory's, if it is a shared one.
    init?(_ mailbox: DirectoryMailbox) {
        guard mailbox.user == nil, let address = mailbox.address else { return nil }
        id = mailbox.id
        self.address = address
        name = mailbox.name ?? ""
        group = mailbox.group
        ticketKey = mailbox.ticketKey
    }
}

/// Whose an address is to be: someone's own mailbox, or a shared one.
enum AdminAddressTarget: Equatable, Identifiable {
    case person(AdminPerson)
    case mailbox(AdminSharedMailbox)

    var id: String {
        switch self {
        case .person(let person): person.id
        case .mailbox(let mailbox): mailbox.id
        }
    }
}

/// One row of the org's audit log (spec 6.12).
struct AdminAuditEntry: Decodable, Equatable, Identifiable {
    /// Its place in the org's chain, from 1.
    let seq: Int
    let at: Date
    /// Who did it; nobody for what the server did itself.
    let actor: String?
    /// What was done, as the server names it: `grant`, `device_revoked`.
    let action: String
    /// What it was done to, if that is an object.
    let object: String?
    /// What else the log recorded of it, as the log wrote it. Never content.
    let details: JSON
    /// The row's hash, in hex, which covers it and the row before it.
    let hash: String

    var id: Int { seq }
}

/// How the org's audit chain stands (spec 6.12).
struct AdminAuditChain: Decodable, Equatable {
    let rows: Int
    /// The newest row's hash, to keep somewhere else.
    let head: String?
    /// The first row that does not match its contents or the row before it; none if all hold.
    let brokenAt: Int?
}

/// A request for emergency access (spec 4.11), and what became of it.
struct AdminEmergencyRequest: Decodable, Equatable, Identifiable {
    let id: String
    /// What access was asked to.
    let object: String
    let objectType: String
    /// The object's name, if it is a space.
    let spaceName: String?
    let requester: String
    /// Why, in their words.
    let reason: String
    /// How long access lasts once it opens.
    let hours: Int
    /// `waiting`, `granted`, `refused`, `withdrawn` or `ended`.
    let state: String
    let requestedAt: Date
    /// Who approved or refused it, or ended it early.
    let decidedBy: String?
    let decidedAt: Date?
    /// When access ends, or ended, if it opened.
    let expiresAt: Date?
}

/// The org's health in numbers.
struct AdminHealth: Decodable, Equatable {
    /// The jobs of one kind that are due or running.
    struct Backlog: Decodable, Equatable, Identifiable {
        let kind: String
        let waiting: Int
        let oldestDueAt: Date

        var id: String { kind }
    }

    let jobs: [Backlog]
    /// How many pieces of file content are kept, shared content counted once.
    let contents: Int
    let contentBytes: Int
    /// The bytes of the whole database, every org of the server together.
    let databaseBytes: Int
    /// The last event the search index reflects, and the org's latest.
    let indexed: Int
    let indexHead: Int

    /// How many events the search index has yet to take in.
    var indexBehind: Int { max(0, indexHead - indexed) }
}

/// The server's version, and the release that waits for it (decision 0189).
struct AdminServerVersion: Decodable, Equatable {
    /// A release newer than the server's own.
    struct Release: Decodable, Equatable {
        let version: String
        /// The day it was published.
        let published: String
        let summary: String
        /// What changed, a line each.
        let changes: [String]
        /// Where its notes are in full.
        let notes: String?
        /// The oldest version of the apps that works with it, if it names one.
        let apps: String?
    }

    let version: String
    let waiting: Release?
    /// When the server last read its releases feed, if it has.
    let readAt: Date?
    /// Whether an Owner can have the server upgraded from here (decision 0200).
    var canUpgrade: Bool?
    /// The newest upgrade asked for from here.
    var upgrade: AdminUpgrade?
}

/// An upgrade of the server that an Owner asked for from Admin (decision 0200), as the helper on
/// the server's machine records it.
struct AdminUpgrade: Decodable, Equatable {
    /// Who asked, if they are of this org.
    let askedBy: String?
    let askedAt: Date
    /// The version that ran, and the one asked for.
    let from: String
    let version: String
    let startedAt: Date?
    /// What is being done, or was last: `backup`, `fetch`, `start` or `back`.
    let step: String?
    let backupAt: Date?
    /// From when the server was away.
    let awayFrom: Date?
    let finishedAt: Date?
    /// `done`; `stopped`, with nothing changed; `undone`, when the version before runs again; or
    /// `stuck`, when neither did.
    let outcome: String?
    let error: String?
}

/// What Health's Server Version card is about.
enum AdminUpgradeStage: Equatable {
    /// Nothing newer waits, and no upgrade is worth telling of.
    case current
    /// A release waits, and this install is upgraded at its machine.
    case command
    /// A release waits, and an Owner can install it from here.
    case ready
    case running(AdminUpgrade)
    /// The version that runs was installed from here.
    case done(AdminUpgrade)
    /// It failed: nothing was changed, or the version before runs again.
    case failed(AdminUpgrade)
}

/// A step of an upgrade under way.
struct AdminUpgradeStep: Identifiable, Equatable {
    enum State { case done, now, next }
    let name: String
    let state: State
    var id: String { name }
}

/// The server's backups (spec 6.9, decision 0190): their settings, the newest, and what needs
/// someone.
struct AdminBackups: Decodable, Equatable {
    /// Where backups go: the server's own folder, or a bucket. A bucket's secret is never
    /// sent to an app.
    struct Place: Decodable, Equatable {
        /// `folder` or `s3`.
        let kind: String
        var bucket: String?
        var region: String?
        /// The service's address, if it is not AWS.
        var endpoint: String?
        var accessKeyId: String?
    }

    struct Settings: Decodable, Equatable {
        /// A backup every 1, 2, 3, 4, 6, 8, 12 or 24 hours; 0 is no schedule.
        let everyHours: Int
        /// The hour of the day the schedule counts from, in `timeZone`.
        let atHour: Int
        let timeZone: String
        let keepDays: Int
        let place: Place
    }

    /// One backup the backup service finished.
    struct Run: Decodable, Equatable {
        /// Whether a person asked for it, not the schedule.
        let asked: Bool
        let place: String
        let startedAt: Date
        let finishedAt: Date
        /// Whether it was made, checked and found whole.
        let good: Bool
        let name: String?
        let bytes: Int
        let error: String?
    }

    /// What the backups' place holds.
    struct Kept: Decodable, Equatable {
        let count: Int
        let bytes: Int
        let at: Date
    }

    /// Something about the backups that needs someone: `service_not_running`, `no_schedule`,
    /// `no_good_backup`, `late`, `last_failed` or `place`.
    struct Warning: Decodable, Equatable {
        let warning: String
        /// For `late`, when the newest good backup was made.
        var lastGood: Date?
        /// For `last_failed` and `place`, why.
        var error: String?
    }

    let settings: Settings
    /// The server's clock when this was read.
    let now: Date
    /// When a backup was asked for that has not begun.
    let askedAt: Date?
    let serviceSeenAt: Date?
    /// When the backup being taken began, if one is.
    let runningSince: Date?
    let kept: Kept?
    let placeError: String?
    let lastGood: Run?
    let last: Run?
    let serviceRunning: Bool
    /// What needs someone, the most pressing first, as the core worked it out.
    let warnings: [Warning]
}

/// A background job that failed too often and stopped (decision 0026).
struct AdminJob: Decodable, Equatable, Identifiable {
    let id: String
    let kind: String
    let attempts: Int
    let lastError: String?
    let createdAt: Date
}

/// What to give someone with a code an Owner or Admin issued for them (spec 10.3, decision
/// 0136): the link to send, and what a device needs to scan it or type it.
struct AdminInvitation: Decodable, Equatable {
    let link: String
    /// The link's QR code, row by row.
    let modules: [[Bool]]
    let address: String
    let code: String
    let fingerprint: String
    let expiresAt: Date
}

/// Someone just invited: who they now are, and their invitation.
struct AdminInvited: Decodable, Equatable {
    let user: String
    let invitation: AdminInvitation
}

/// What offboarding someone did (spec 10.3).
struct AdminOffboarded: Decodable, Equatable {
    /// How many objects the successor now owns in the leaver's place.
    let reowned: Int
    /// How many of the leaver's claims in role mailboxes went to the successor.
    let claimsHanded: Int
    /// How many went back to their mailbox's group.
    let claimsReleased: Int
}
