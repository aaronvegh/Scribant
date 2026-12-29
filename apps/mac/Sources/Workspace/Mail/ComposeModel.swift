import Foundation
import Observation

/// Mail being written in a window of its own (decision 0075). The draft is what the window
/// shows, and what keeps the mail if the app stops: it is kept as it is written, on every
/// device of the person's.
@Observable
final class ComposeModel: Identifiable {
    /// The draft's id, which the mail has when it is sent.
    let draft: String
    /// Made for this window, not a draft that was there before.
    let fresh: Bool
    private(set) var mail = MailComposed()
    /// Its body, as Markdown.
    var text = ""
    /// When the server is to send it, if it is scheduled.
    private(set) var sendAt: Date?
    private(set) var files: [Attachment] = []
    private(set) var loaded = false
    /// Written in since the window opened.
    private(set) var changed = false {
        didSet { if changed, !oldValue { settled?() } }
    }
    /// Written in since it was last kept.
    private var unkept = false
    /// Told once the draft is no longer as it began: written in, sent or deleted.
    var settled: (() -> Void)?
    /// Told when the window lets the draft go.
    var closed: (() -> Void)?
    /// The window is asking which files to attach.
    var choosingFiles = false
    private(set) var sending = false
    /// The draft is no more: sent, or deleted.
    private(set) var gone = false
    /// The window has done its work: the mail was sent, scheduled or discarded.
    private(set) var finished = false {
        didSet { if finished, !oldValue { settled?() } }
    }
    var failure: String?

    private let core: Core
    private var watch: String?
    /// The keeping and sending, one after another.
    private var work: Task<Void, Never>?
    private var pause: Task<Void, Never>?
    private var unsaved: UUID?

    var id: String { draft }

    init(core: Core, draft: String, fresh: Bool) {
        self.core = core
        self.draft = draft
        self.fresh = fresh
    }

    // MARK: The draft

    /// Reads the draft, and follows it for what changes on its own: how far its files have
    /// uploaded.
    func load() async {
        guard watch == nil else { return }
        do {
            let watched = try await core.watch(["kind": "mailDrafts"], as: [MailDraft].self) { [weak self] in self?.follow($0) }
            watch = watched.id
            guard let found = watched.first.first(where: { $0.id == draft }) else {
                failure = String(localized: "This draft is gone: it was sent or deleted on another device.")
                return
            }
            mail = found.mail
            files = found.files
            sendAt = found.sendAt
            if let body = found.mail.body {
                text = (try await core.request("toMarkdown", ["body": body.any], as: String.self)).trimmingCharacters(in: .newlines)
            }
            // Mail just begun opens with room to write above what it begins with: its
            // signature, or the mail it answers.
            if fresh, !text.isEmpty { text = "\n\n" + text }
            loaded = true
            // Quitting keeps what was written since the last pause.
            unsaved = Unsaved.shared.add { [weak self] in await self?.keepUnkept() }
        } catch {
            failure = error.said
        }
    }

    /// What is typed here is never replaced by what was kept; the files' progress is.
    private func follow(_ drafts: [MailDraft]) {
        guard loaded, let found = drafts.first(where: { $0.id == draft }) else { return }
        files = found.files.filter { mail.attachments.contains($0.id) }
    }

    /// Lets go of the draft's watch, when the window closes.
    func close() {
        pause?.cancel()
        Unsaved.shared.remove(unsaved)
        unsaved = nil
        if let watch { core.unwatch(watch) }
        watch = nil
        closed?()
        closed = nil
    }

    // MARK: Writing

    /// Changes who it is to, its subject or its options.
    func set(_ change: (inout MailComposed) -> Void) {
        change(&mail)
        edited()
    }

    /// Something was written: the draft is kept once the person pauses.
    func edited() {
        guard loaded, !finished else { return }
        changed = true
        unkept = true
        pause?.cancel()
        pause = Task {
            try? await Task.sleep(for: .milliseconds(800))
            guard !Task.isCancelled else { return }
            keep()
        }
    }

    /// The draft as it is kept and sent: its words are what is written here.
    private var request: [String: Any] {
        var mail = mail
        mail.body = nil
        return ["draft": draft, "mail": mail.parameters, "text": text]
    }

    /// Keeps the draft now, after whatever is being kept already.
    @discardableResult
    private func keep(sendAt: Date?? = nil) -> Task<Void, Never> {
        pause?.cancel()
        unkept = false
        var request = request
        let at = sendAt ?? self.sendAt
        request["sendAt"] = at.map { $0.formatted(.iso8601) }
        let before = work
        let task = Task {
            await before?.value
            do {
                try await core.perform("saveMailDraft", request)
            } catch {
                failure = error.said
            }
        }
        work = task
        return task
    }

    /// Keeps what was written, when the person chooses Save Draft as the window closes.
    func keepNow() async {
        await keep().value
    }

    /// Keeps what was written since it was last kept, if anything was.
    func keepUnkept() async {
        if unkept, !finished { await keep().value }
        await work?.value
    }

    var canSend: Bool { loaded && !sending && !finished && MailWriting.canSend(mail, text: text) }

    /// What closing the window does with the draft.
    var closing: MailWriting.Closing {
        finished || !loaded ? .keep : MailWriting.closing(changed: changed, fresh: fresh, empty: MailWriting.isEmpty(mail, text: text))
    }

    /// Sends it now, scheduled or not.
    func send() async {
        guard canSend else { return }
        pause?.cancel()
        sending = true
        defer { sending = false }
        let request = request
        let before = work
        let task = Task {
            await before?.value
            do {
                try await core.perform("sendMail", request)
                gone = true
                finished = true
            } catch {
                failure = error.said
            }
        }
        work = task
        await task.value
    }

    /// Schedules it to be sent by the server at a time, which closes the window; or, with no
    /// time, takes it off the schedule.
    func schedule(at time: Date?) async {
        guard loaded, !finished, time == nil || canSend else { return }
        await keep(sendAt: .some(time)).value
        guard failure == nil else { return }
        sendAt = time
        if time != nil { finished = true }
    }

    /// Deletes the draft.
    func discard() async {
        pause?.cancel()
        let before = work
        let task = Task {
            await before?.value
            do {
                try await core.perform("clearMailDraft", ["draft": draft])
                gone = true
                finished = true
            } catch {
                failure = error.said
            }
        }
        work = task
        await task.value
    }

    // MARK: Files

    /// Attaches files: each is copied, sealed, into the cache and uploaded, and the draft
    /// names it at once.
    func attach(_ urls: [URL]) async {
        for url in urls {
            do {
                let file = try await Files(core: core).attach(url)
                mail.attachments.append(file.id)
                files.append(file)
            } catch {
                failure = error.said
            }
        }
        changed = true
        keep()
    }

    /// A plain copy of the file being looked at, in Quick Look.
    var looking: URL?

    /// Looks at a file the mail attaches, without leaving the window.
    func look(_ file: Attachment) {
        Task {
            do {
                looking = try await Files(core: core).copy(file.id)
            } catch {
                failure = error.said
            }
        }
    }

    #if os(macOS)
    /// Opens a file the mail attaches, in the app that opens its kind.
    func open(_ file: Attachment) {
        Task {
            do {
                try await Files(core: core).open(file.id)
            } catch {
                failure = error.said
            }
        }
    }
    #endif

    /// Takes a file off, and stops its upload if nothing else names it.
    func remove(_ file: String) {
        guard mail.attachments.contains(file) else { return }
        mail.attachments.removeAll { $0 == file }
        files.removeAll { $0.id == file }
        changed = true
        keep()
        Task { try? await core.perform("cancelAttachment", ["file": file]) }
    }

    /// Starts from a template: its subject and its words replace what is there, each when
    /// the template has one.
    func use(_ template: MailTemplate) async {
        if let subject = template.subject, !subject.isEmpty { mail.subject = subject }
        if let body = template.body, let words: String = try? await core.request("toMarkdown", ["body": body.any]) {
            text = words.trimmingCharacters(in: .newlines)
        }
        edited()
    }
}
