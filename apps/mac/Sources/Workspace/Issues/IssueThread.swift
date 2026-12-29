import Foundation
import Observation

/// The issue that is open: what it says, its fields, which are changed in place, its
/// comments, and what happened to it.
@Observable
final class IssueThread: Identifiable {
    let id: String
    private(set) var detail: IssueDetail?
    /// It has been read, whether or not the device holds it.
    private(set) var loaded = false
    /// Whether the user may change it, and comment on it.
    private(set) var canEdit = false
    private(set) var canComment = false
    /// What happened to it, from the server, oldest first; nil until it is read.
    private(set) var history: [(event: IssueEvent, at: Date, by: String)]?
    /// The server could not be asked for its history.
    private(set) var historyOffline = false
    /// The comment being written, as typed, and its files.
    var commentText = ""
    private(set) var commentFiles: [Attachment] = []
    private(set) var commenting = false
    /// The comment of the user's that is being changed.
    var editing: String?
    /// A plain copy of the file being looked at, in Quick Look.
    var looking: URL?
    var failure: String?

    unowned let issues: IssuesModel
    private let core: Core
    private var watch: String?
    private var outboxWatch: String?
    private var stopped = false
    /// The filing of this issue that the server refused, to discard.
    private var refusedChange: String?
    /// What was last asked about: its history and its notifications are read again as it changes.
    private var seen: IssueSummary?

    init(_ issue: String, issues: IssuesModel, core: Core) {
        id = issue
        self.issues = issues
        self.core = core
    }

    private var me: String { issues.account?.user ?? "" }

    // MARK: Reading

    /// Reads the issue, and follows it as it changes.
    func start() {
        guard watch == nil, !stopped else { return }
        let request = core.begin("watch", ["query": ["kind": "issue", "issue": id]])
        Task {
            do {
                let watched = try await core.watch(begun: request, as: IssueDetail?.self) { [weak self] in self?.apply($0) }
                guard !stopped else {
                    core.unwatch(watched.id)
                    return
                }
                watch = watched.id
                apply(watched.first)
                loaded = true
            } catch {
                failure = error.said
            }
        }
    }

    func stop() {
        stopped = true
        if let watch { core.unwatch(watch) }
        if let outboxWatch { core.unwatch(outboxWatch) }
        watch = nil
        outboxWatch = nil
    }

    private func apply(_ detail: IssueDetail?) {
        guard !stopped else { return }
        self.detail = detail
        guard let detail else { return }
        var people = [detail.issue.reporter] + detail.comments.map(\.author) + detail.reports.compactMap(\.customer)
        if let assignee = detail.issue.assignee { people.append(assignee) }
        issues.names.need(people)
        if detail.issue.refused != nil { findRefused() }
        // Opening an issue marks what it told the user read, again on each change (decision
        // 0145); what the user may do to it, and its history, are read again too.
        guard detail.issue != seen else { return }
        seen = detail.issue
        Task { try? await core.perform("readNotificationsUnder", ["object": id]) }
        readVerbs()
        readHistory()
    }

    private func readVerbs() {
        Task {
            struct Verbs: Decodable {
                let verbs: [String]
            }
            guard let verbs: Verbs = try? await core.request("verbs", ["object": id]), !stopped else { return }
            canEdit = verbs.verbs.contains("edit")
            canComment = verbs.verbs.contains("comment")
        }
    }

    private func readHistory() {
        // One not yet on the server has no history there.
        guard detail?.issue.number != nil else { return }
        Task {
            do {
                let changes: [IssueChange] = try await core.request("issueHistory", ["issue": id])
                guard !stopped else { return }
                history = IssueEvent.events(of: changes)
                historyOffline = false
                issues.names.need(changes.map(\.by))
            } catch {
                historyOffline = history == nil
            }
        }
    }

    /// Finds the change that was refused, among those waiting, so that it can be discarded.
    private func findRefused() {
        guard outboxWatch == nil else { return }
        struct Entry: Decodable {
            let id: String
            let object: String
            let refusal: Refusal?
        }
        Task {
            let found: ([Entry]) -> Void = { [weak self] entries in
                guard let self else { return }
                self.refusedChange = entries.first { $0.object == self.id && $0.refusal != nil }?.id
            }
            if let watched = try? await core.watch(["kind": "outbox"], as: [Entry].self, onChange: found) {
                guard !stopped else {
                    core.unwatch(watched.id)
                    return
                }
                outboxWatch = watched.id
                found(watched.first)
            }
        }
    }

    // MARK: Its fields

    var issue: IssueSummary? { detail?.issue }

    /// The list it is in.
    var list: IssueList? { detail?.list ?? issues.navigation.lists.first { $0.id == detail?.issue.list } }

    private func perform(_ op: String, _ parameters: [String: Any]) {
        Task {
            do {
                try await core.perform(op, parameters)
            } catch {
                failure = error.said
            }
        }
    }

    /// Changes one of its fields; nil clears it.
    private func set(_ field: String, _ value: String?) {
        guard canEdit else { return }
        perform("updateIssue", ["issue": id, "changes": [field: value ?? NSNull()] as [String: Any]])
    }

    func setStatus(_ status: String) {
        guard canEdit, status != issue?.status else { return }
        perform("setIssueStatus", ["issue": id, "status": status])
    }

    func setSeverity(_ severity: String?) { set("severity", severity) }
    func setAssignee(_ person: String?) { set("assignee", person) }
    func setComponent(_ component: String?) { set("component", component) }
    func setMilestone(_ milestone: String?) { set("milestone", milestone) }

    /// Whether the user can take it: they may edit it, it is not theirs already, and the
    /// work on it is not over.
    var canTake: Bool {
        guard let issue else { return false }
        return canEdit && issue.assignee != me && !issue.done
    }

    func assignToMe() {
        if canTake { setAssignee(me) }
    }

    /// Whether it can be marked fixed: it is being worked on, not waiting for triage.
    var canMarkFixed: Bool {
        guard let issue else { return false }
        return canEdit && !issue.done && issue.status != "triage"
    }

    var canReopen: Bool { canEdit && issue?.done == true }

    func markFixed() {
        if canMarkFixed { setStatus("fixed") }
    }

    func reopen() {
        if canReopen { setStatus("open") }
    }

    /// Saves what was changed of its title, its words and its files.
    func save(_ written: IssueWritten, before: IssueWritten) {
        guard canEdit, written.canFile else { return }
        var changes: [String: Any] = [:]
        if written.title.trimmed != before.title.trimmed { changes["title"] = written.title.trimmed }
        if written.text != before.text { changes["text"] = written.text }
        if written.files.map(\.id) != before.files.map(\.id) { changes["attachments"] = written.files.map(\.id) }
        if !changes.isEmpty { perform("updateIssue", ["issue": id, "changes": changes]) }
    }

    /// The issue as it is, to edit: its words as they are typed.
    func written() async -> IssueWritten? {
        guard let detail else { return nil }
        var text = ""
        if let body = detail.description, let typed: String = try? await core.request("toMarkdown", ["body": body.json.any]) {
            text = typed.trimmingCharacters(in: .newlines)
        }
        return IssueWritten(title: detail.issue.title, text: text, component: detail.issue.component, milestone: detail.issue.milestone, files: detail.attachments)
    }

    /// Discards the filing the server refused: the issue is gone from this device.
    func discardRefused() {
        guard let refusedChange else { return }
        perform("discardIssueChange", ["change": refusedChange])
    }

    // MARK: Comments

    var canSendComment: Bool {
        canComment && !commenting && (!commentText.trimmed.isEmpty || !commentFiles.isEmpty)
    }

    /// Posts the comment being written.
    func sendComment() {
        guard canSendComment else { return }
        let text = commentText
        let files = commentFiles
        commentText = ""
        commentFiles = []
        commenting = true
        Task {
            defer { commenting = false }
            do {
                try await core.perform("postIssueComment", ["issue": id, "text": text, "attachments": files.map(\.id)])
            } catch {
                // Not posted: the words are given back to go on with.
                if commentText.isEmpty { commentText = text }
                if commentFiles.isEmpty { commentFiles = files }
                failure = error.said
            }
        }
    }

    /// Attaches files to the comment being written.
    func attach(_ urls: [URL]) async {
        for url in urls where commentFiles.count < IssueWritten.mostFiles {
            do {
                commentFiles.append(try await Files(core: core).attach(url))
            } catch {
                failure = error.said
            }
        }
    }

    func removeFile(_ file: String) {
        guard commentFiles.contains(where: { $0.id == file }) else { return }
        commentFiles.removeAll { $0.id == file }
        Task { try? await core.perform("cancelAttachment", ["file": file]) }
    }

    /// Whether a comment is the user's to change or delete: theirs, and on the server.
    func isMine(_ comment: IssueComment) -> Bool {
        comment.author == me && !comment.pending
    }

    /// A comment as it is typed, to edit.
    func typed(_ comment: IssueComment) async -> String {
        let text: String? = try? await core.request("toMarkdown", ["body": comment.body.json.any])
        return (text ?? "").trimmingCharacters(in: .newlines)
    }

    func saveComment(_ comment: String, text: String) {
        guard !text.trimmed.isEmpty else { return }
        perform("editIssueComment", ["comment": comment, "text": text])
        editing = nil
    }

    func deleteComment(_ comment: String) {
        perform("deleteIssueComment", ["comment": comment])
    }

    // MARK: Its files

    func look(_ file: Attachment) { act(file) { [core] in self.looking = try await Files(core: core).copy(file.id) } }
    #if os(macOS)
    func open(_ file: Attachment) { act(file) { [core] in try await Files(core: core).open(file.id) } }
    func save(_ file: Attachment) { act(file) { [core] in _ = try await Files(core: core).save(file.id) } }
    #endif

    private func act(_ file: Attachment, _ what: @escaping () async throws -> Void) {
        guard !file.restricted else { return }
        Task {
            do {
                try await what()
            } catch {
                failure = error.said
            }
        }
    }
}
