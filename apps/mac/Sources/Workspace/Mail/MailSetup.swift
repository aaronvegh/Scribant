import Foundation
import SwiftUI

/// What a person sets up for their own mail (spec 8.3, decision 0067): each is theirs alone,
/// kept on the Mail container, and follows their devices.
extension MailModel {
    /// Rich text as it is typed, to edit: a signature, a template, an out-of-office reply.
    func typed(_ body: JSON?) async -> String {
        guard let body, let core = core else { return "" }
        let text: String? = try? await core.request("toMarkdown", ["body": body.any])
        return (text ?? "").trimmingCharacters(in: .newlines)
    }

    /// Sets the signature new mail from a mailbox ends with; with no words, takes it off.
    func setSignature(_ text: String, in mailbox: String) {
        var request: [String: Any] = ["mailbox": mailbox]
        request["text"] = text.trimmed.isEmpty ? nil : text
        perform("setMailSignature", request)
    }

    /// Makes a template, or changes one.
    func saveTemplate(_ id: String?, name: String, subject: String, text: String) {
        var request: [String: Any] = ["name": name.trimmed, "text": text]
        request["template"] = id
        request["subject"] = subject.trimmed.isEmpty ? nil : subject.trimmed
        perform("saveMailTemplate", request)
    }

    func deleteTemplate(_ id: String) {
        perform("deleteMailTemplate", ["template": id])
    }

    /// Makes a filing rule, or changes one. A new rule runs after those made before it.
    func save(_ rule: MailRule) {
        guard rule.complete else { return }
        perform("saveMailRule", ["rule": rule.parameters])
    }

    func deleteRule(_ id: String) {
        perform("deleteMailRule", ["rule": id])
    }

    /// Sets the out-of-office reply; with none, ends it.
    func setAway(_ away: AwayWritten?) {
        guard let away else {
            perform("setMailAway")
            return
        }
        guard away.valid else { return }
        var written: [String: Any] = ["starts": away.starts.formatted(.iso8601), "ends": away.ends.formatted(.iso8601), "subject": away.subject.trimmed]
        written["text"] = away.text.trimmed.isEmpty ? nil : away.text
        perform("setMailAway", ["away": written])
    }

    /// Sets who the user's mail is forwarded on to; nobody stops it.
    func setForwarding(_ to: [String]) {
        perform("setMailForwarding", ["to": Array(to.prefix(MailSetupRules.mostForwarded))])
    }

    /// Makes a folder or a label, or renames one.
    func saveTag(_ kind: MailTagKind, _ id: String? = nil, name: String) {
        guard !name.trimmed.isEmpty else { return }
        var request: [String: Any] = ["kind": kind.rawValue, "name": name.trimmed]
        request["tag"] = id
        perform("saveMailTag", request)
    }

    /// Deletes a folder, whose mail then shows in the Archive, or a label.
    func deleteTag(_ kind: MailTagKind, _ id: String) {
        perform("deleteMailTag", ["kind": kind.rawValue, "tag": id])
    }

    /// Lets someone read and send mail from the user's own mailbox, or stops them.
    func setDelegate(_ person: String, on: Bool) {
        guard let own = navigation.own else { return }
        perform("setMailDelegate", ["mailbox": own.id, "delegate": person, "on": on])
    }

    /// Stops remote images from a domain loading without asking.
    func stopTrusting(_ domain: String) {
        perform("setMailImages", ["domain": domain, "always": false])
    }
}

enum MailTagKind: String {
    case folder, label
}

/// An out-of-office reply as it is written in the settings.
struct AwayWritten: Equatable {
    var starts: Date
    var ends: Date
    var subject: String
    var text: String

    /// It has a subject, and ends after it starts.
    var valid: Bool { !subject.trimmed.isEmpty && ends > starts }

    /// One to begin from: from now, for a week.
    static func new(now: Date = .now, calendar: Calendar = .current) -> AwayWritten {
        let starts = calendar.date(bySetting: .second, value: 0, of: now) ?? now
        return AwayWritten(starts: starts, ends: calendar.date(byAdding: .day, value: 7, to: starts) ?? starts, subject: String(localized: "Out of office"), text: "")
    }
}

/// The rules of what can be set up.
enum MailSetupRules {
    /// Mail is forwarded on to at most this many people or groups (decision 0067).
    static let mostForwarded = 10

    /// Who a rule's mail can be from: the org's people, but not the user, and its role
    /// mailboxes.
    static func senders(names: Names, me: String) -> [MailRecipient] {
        MailWriting.candidates(names: names, me: me).filter { $0.kind != .group }
    }

    /// Who mail can be forwarded on to: people and groups.
    static func forwardees(names: Names, me: String) -> [MailRecipient] {
        MailWriting.candidates(names: names, me: me).filter { $0.kind != .mailbox }
    }

    /// Who can be a delegate: the org's people, but not the user.
    static func delegates(names: Names, me: String) -> [MailRecipient] {
        MailWriting.candidates(names: names, me: me).filter { $0.kind == .person }
    }
}

extension MailWords {
    /// What a rule asks of mail: "From **Ada**, subject contains **“standup”**".
    static func when(_ rule: MailRule, names: Names, navigation: MailNavigation) -> AttributedString {
        var parts: [AttributedString] = []
        if !rule.from.isEmpty {
            parts.append(phrase(String(localized: "From"), rule.from.map(names.name(of:)).joined(separator: String(localized: " or "))))
        }
        if let subject = rule.subject, !subject.trimmed.isEmpty {
            parts.append(phrase(String(localized: "Subject contains"), "“\(subject.trimmed)”"))
        }
        if let mailbox = rule.mailbox, let audience = navigation.mailboxes.first(where: { $0.id == mailbox })?.audience {
            parts.append(phrase(String(localized: "To"), names.name(of: audience)))
        }
        return joined(parts)
    }

    /// What a rule does with it: "File in **Receipts**, mark as read".
    static func then(_ rule: MailRule, navigation: MailNavigation) -> AttributedString {
        var parts: [AttributedString] = []
        if let folder = rule.folder {
            let name = folder == "archive" ? String(localized: "Archive") : (navigation.folders.first { $0.id == folder }?.name ?? String(localized: "a folder that is gone"))
            parts.append(phrase(String(localized: "File in"), name))
        }
        if let label = rule.label {
            parts.append(phrase(String(localized: "Label"), navigation.labels.first { $0.id == label }?.name ?? String(localized: "a label that is gone")))
        }
        if rule.star { parts.append(AttributedString(parts.isEmpty ? String(localized: "Star") : String(localized: "star"))) }
        if rule.read { parts.append(AttributedString(parts.isEmpty ? String(localized: "Mark as read") : String(localized: "mark as read"))) }
        return joined(parts)
    }

    private static func phrase(_ words: String, _ name: String) -> AttributedString {
        var bold = AttributedString(name)
        bold.inlinePresentationIntent = .stronglyEmphasized
        return AttributedString(words + " ") + bold
    }

    private static func joined(_ parts: [AttributedString]) -> AttributedString {
        var whole = AttributedString()
        for (index, part) in parts.enumerated() {
            if index > 0 { whole.append(AttributedString(", ")) }
            whole.append(part)
        }
        return whole
    }
}
