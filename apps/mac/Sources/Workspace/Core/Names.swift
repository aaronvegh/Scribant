import Foundation
import Observation

/// A group in the org's directory.
struct DirectoryGroup: Decodable, Equatable, Identifiable {
    let id: String
    let name: String
    /// Whether it is All Members, which holds everyone and whose members nobody changes
    /// (decision 0061).
    var everyone: Bool?
}

/// One of the org's mailboxes, as an address (decision 0065).
struct DirectoryMailbox: Decodable, Equatable, Identifiable {
    let id: String
    /// The principal mail to it is addressed to.
    let audience: String
    /// A personal mailbox's user.
    let user: String?
    /// A role mailbox's address, without the `@`.
    let address: String?
    let name: String?
    /// A role mailbox's group, whose members read and answer it (decision 0066).
    var group: String?
    /// A support mailbox's ticket key; none while its mail does not become tickets.
    var ticketKey: String?
}

/// Someone outside the org that mail came from or went to.
struct Contact: Decodable, Equatable, Identifiable {
    let id: String
    let address: String
    let name: String?
}

/// Who a principal is, to show: a person, a group, a mailbox or an outside contact. The
/// directory names the first three; contacts are asked for as mail names them.
@Observable
final class Names {
    private(set) var orgName = ""
    private(set) var people: [String: Person] = [:]
    private(set) var groups: [String: DirectoryGroup] = [:]
    /// The org's mailboxes, by audience.
    private(set) var mailboxes: [String: DirectoryMailbox] = [:]
    private(set) var contacts: [String: Contact] = [:]
    /// The org roles the person holds, `owner`, `admin` or `auditor` (spec 4.11): who holds one
    /// has Admin, and which says what of it they see.
    private(set) var orgRoles: [String] = []

    private var core: Core?
    private var watch: String?
    private var asked: Set<String> = []

    /// Follows the directory of the account `core` is about; with none, forgets everything.
    func use(_ core: Core?) async {
        if let watch { self.core?.unwatch(watch) }
        watch = nil
        self.core = core
        asked = []
        contacts = [:]
        apply(nil)
        guard let core else { return }
        if let watched = try? await core.watch(["kind": "directory"], as: Directory?.self, onChange: { [weak self] in self?.apply($0) }) {
            watch = watched.id
            apply(watched.first)
        }
    }

    func apply(_ directory: Directory?) {
        orgName = directory?.orgName ?? ""
        people = Dictionary((directory?.people ?? []).map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        groups = Dictionary((directory?.groups ?? []).map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        mailboxes = Dictionary((directory?.mailboxes ?? []).map { ($0.audience, $0) }, uniquingKeysWith: { first, _ in first })
        orgRoles = directory?.myOrgRoles ?? []
    }

    func apply(_ contacts: [Contact]) {
        for contact in contacts { self.contacts[contact.id] = contact }
    }

    /// What to call a principal.
    func name(of principal: String) -> String {
        if let person = people[principal] { return person.name }
        if let mailbox = mailboxes[principal] {
            if let user = mailbox.user, let person = people[user] { return person.name }
            if let name = mailbox.name, !name.isEmpty { return name }
            if let address = mailbox.address { return "\(address)@" }
        }
        if let group = groups[principal] { return group.name }
        if let contact = contacts[principal] { return contact.name.flatMap { $0.isEmpty ? nil : $0 } ?? contact.address }
        return String(localized: "Someone")
    }

    /// What to call a principal, asking who an outside contact is first if need be; nil for
    /// one nobody here can name.
    func resolve(_ principal: String) async -> String? {
        func known() -> Bool {
            people[principal] != nil || mailboxes[principal] != nil || groups[principal] != nil || contacts[principal] != nil
        }
        if !known(), let core, let found: [Contact] = try? await core.request("contacts", ["ids": [principal]]) {
            apply(found)
        }
        return known() ? name(of: principal) : nil
    }

    /// An outside contact's address; nil for anyone in the org.
    func outsideAddress(of principal: String) -> String? {
        contacts[principal]?.address
    }

    func isOutside(_ principal: String) -> Bool {
        contacts[principal] != nil
    }

    /// Finds out who the principals are that the directory does not name: outside contacts,
    /// asked for once each.
    func need(_ principals: some Sequence<String>) {
        let unknown = Set(principals).filter { people[$0] == nil && mailboxes[$0] == nil && groups[$0] == nil && !asked.contains($0) }
        guard !unknown.isEmpty, let core else { return }
        asked.formUnion(unknown)
        Task {
            if let found: [Contact] = try? await core.request("contacts", ["ids": unknown.sorted()]) {
                apply(found)
            }
        }
    }
}
