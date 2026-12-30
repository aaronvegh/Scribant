import Foundation
import Observation

/// A conversation that is open: in Mail's window beside the list, or in a window of its own.
/// Its items, what is folded away, the HTML and images of mail from outside, and the reply
/// being written under it.
@Observable
final class MailThread: Identifiable {
    /// The conversation: its first item's id.
    let id: String
    /// The mailbox it is read in: what a reply is from, and where it is filed.
    let mailbox: Mailbox?
    private(set) var conversation: MailConversation?
    /// Earlier items that were read when the conversation was opened, shown as one line until
    /// asked for.
    private(set) var folded: Set<String> = []
    /// The HTML of its items from outside, by item, once read.
    private(set) var html: [String: String] = [:]
    /// Items whose remote images the person asked to load, here and now.
    private(set) var imagesLoaded: Set<String> = []
    /// The reply being written under it, as Markdown.
    var replyText = ""
    /// In a ticket, the box writes an internal note for the mailbox's people, not a reply.
    var noting = false {
        didSet { if noting != oldValue { kindChanged() } }
    }
    private(set) var sendingReply = false
    var failure: String?

    private unowned let mail: MailModel
    private let core: Core
    private var watch: String?
    private var stopped = false
    /// Items marked read because they were shown, so that marking one unread again sticks.
    private var marked: Set<String> = []
    /// The reply's draft, once it is kept; what was last kept of it; and the keeping and
    /// sending, one after another.
    private(set) var replyDraft: String?
    private var replyKept = ""
    private var replyWork: Task<Void, Never>?
    private var replyPause: Task<Void, Never>?
    private var unsaved: UUID?

    init(_ conversation: String, in mailbox: Mailbox?, mail: MailModel, core: Core) {
        id = conversation
        self.mailbox = mailbox
        self.mail = mail
        self.core = core
    }

    private var names: Names { mail.names }
    private var me: String { mail.account?.user ?? "" }

    // MARK: The conversation

    /// Reads the conversation, and follows it as it changes.
    func start() {
        guard watch == nil, !stopped else { return }
        mail.opened(self)
        // Quitting keeps what was written since the last pause.
        unsaved = Unsaved.shared.add { [weak self] in await self?.keepReply() }
        let request = core.begin("watch", ["query": ["kind": "mailConversation", "conversation": id]])
        Task {
            do {
                let watched = try await core.watch(begun: request, as: MailConversation.self) { [weak self] in self?.apply($0) }
                guard !stopped else {
                    core.unwatch(watched.id)
                    return
                }
                watch = watched.id
                folded = Self.folded(watched.first.items)
                apply(watched.first)
            } catch {
                failure = error.said
            }
        }
    }

    /// Lets the conversation go: what was being written under it is kept first.
    func stop() {
        keepReplyNow()
        stopped = true
        mail.closed(self)
        Unsaved.shared.remove(unsaved)
        unsaved = nil
        if let watch { core.unwatch(watch) }
        watch = nil
    }

    private func apply(_ conversation: MailConversation) {
        guard !stopped else { return }
        self.conversation = conversation
        var principals: [String] = []
        for item in conversation.items {
            principals += [item.from, item.author]
            principals += item.to
            principals += item.cc
            principals += item.bcc
            principals += item.delivery.map(\.contact)
            principals += item.decisions.map(\.by)
            principals += item.receipts.map(\.reader)
            principals += item.claims.map(\.by)
        }
        names.need(principals)
        readHTML(of: conversation)
        takeUpReply(in: conversation)
    }

    /// The earlier items to fold away when a conversation opens: those already read. The
    /// newest always shows, and so does anything unread.
    static func folded(_ items: [MailItem]) -> Set<String> {
        Set(items.dropLast().filter(\.read).map(\.id))
    }

    func unfold() {
        folded = []
    }

    /// An item came on screen: it is read. Each is marked once, so that marking it unread
    /// while it is open sticks.
    func shown(_ item: MailItem) {
        guard !item.read, !item.pending, marked.insert(item.id).inserted else { return }
        perform("markMailRead", ["items": [item.id], "read": true])
    }

    /// Items marked unread from elsewhere stay unread while this is open.
    func keepUnread(_ items: [String]) {
        marked.formUnion(items)
    }

    private func perform(_ op: String, _ parameters: [String: Any] = [:]) {
        Task {
            do {
                try await core.perform(op, parameters)
            } catch {
                failure = error.said
            }
        }
    }

    // MARK: Mail from outside

    /// Reads the HTML of the items from outside that have any, once each.
    private func readHTML(of conversation: MailConversation) {
        // Held mail is read as its words alone.
        guard held == nil else { return }
        for item in conversation.items where item.outside?.html != nil && html[item.id] == nil {
            Task {
                do {
                    let found: String? = try await core.request("mailHtml", ["item": item.id])
                    if let found, !stopped { html[item.id] = found }
                } catch {
                    failure = error.said
                }
            }
        }
    }

    /// The address an item from outside came from, or its sender's name when it is not known.
    func address(of item: MailItem) -> String {
        names.outsideAddress(of: item.from) ?? names.name(of: item.from)
    }

    /// Whether an item's remote images load: the person asked, or trusts its sender's domain.
    func showsImages(_ item: MailItem) -> Bool {
        imagesLoaded.contains(item.id) || mail.settings.images.contains(MailHTML.domain(of: address(of: item)))
    }

    /// Loads an item's remote images, this once. Loading them tells the sender it was read.
    func loadImages(of item: MailItem) {
        imagesLoaded.insert(item.id)
    }

    /// Loads remote images from an item's sender's domain from now on, without asking.
    func alwaysLoadImages(from item: MailItem) {
        perform("setMailImages", ["domain": MailHTML.domain(of: address(of: item)), "always": true])
    }

    /// An image in an item's HTML: one it attaches, or a remote one, fetched by the server
    /// and only when its images load.
    func image(_ url: URL, in item: MailItem) async throws -> (Data, String) {
        struct Bytes: Decodable {
            let mediaType: String
            let data: String
        }
        let source = url.absoluteString
        let bytes: Bytes
        if source.hasPrefix(MailHTML.attachedSource) {
            guard let index = Int(source.dropFirst(MailHTML.attachedSource.count)), item.attachments.indices.contains(index), !item.attachments[index].restricted else {
                throw URLError(.fileDoesNotExist)
            }
            bytes = try await core.request("readFile", ["file": item.attachments[index].id])
        } else if source.hasPrefix(MailHTML.remoteSource), showsImages(item) {
            bytes = try await core.request("mailImage", ["item": item.id, "url": String(source.dropFirst(MailHTML.remoteSource.count))])
        } else {
            throw URLError(.noPermissionsToReadFile)
        }
        guard let data = Data(base64Encoded: bytes.data) else { throw URLError(.cannotDecodeContentData) }
        return (data, bytes.mediaType)
    }

    // MARK: What the person does to it

    /// Approves or declines an item that asks for it. The answer is final.
    func decide(_ item: MailItem, approve: Bool) {
        perform("decideMail", ["item": item.id, "approve": approve])
    }

    /// Claims the conversation in its role mailbox, or lets it go.
    func claim(_ on: Bool) {
        guard let mailbox else { return }
        perform("claimMail", ["item": id, "mailbox": mailbox.id, "on": on])
    }

    func markDone(_ done: Bool) {
        guard let mailbox else { return }
        perform("mailDone", ["item": id, "mailbox": mailbox.id, "done": done])
    }

    /// A plain copy of the file being looked at, in Quick Look.
    var looking: URL?

    /// Looks at a file an item attaches, without leaving Mail.
    func look(_ file: Attachment) {
        guard !file.restricted else { return }
        Task {
            do {
                looking = try await Files(core: core).copy(file.id)
            } catch {
                failure = error.said
            }
        }
    }

    #if os(macOS)
    /// Opens a file an item attaches, in the app that opens its kind.
    func open(_ file: Attachment) {
        guard !file.restricted else { return }
        Task {
            do {
                try await Files(core: core).open(file.id)
            } catch {
                failure = error.said
            }
        }
    }
    #endif

    #if os(macOS)
    /// Saves a file an item attaches where the person chooses.
    func save(_ file: Attachment) {
        guard !file.restricted else { return }
        Task {
            do {
                _ = try await Files(core: core).save(file.id)
            } catch {
                failure = error.said
            }
        }
    }
    #endif

    private var items: [MailItem] { conversation?.items ?? [] }

    /// Why the gateway holds this mail in quarantine, if it does: `spam`, `forged` or
    /// `failed`. Held mail is read alone, and is not answered.
    var held: String? { items.first?.outside?.quarantine }

    /// Lets the held mail through to the Inbox, or deletes it; either way for everyone it
    /// reached.
    func settleHeld(release: Bool) {
        guard held != nil else { return }
        perform(release ? "releaseHeldMail" : "deleteHeldMail", ["item": id])
    }

    // MARK: A ticket

    /// The conversation's ticket in the support mailbox it is read in.
    var ticket: MailTicket? {
        guard let mailbox, mailbox.ticketKey != nil else { return nil }
        return items.first?.tickets.first { $0.mailbox == mailbox.id }
    }

    /// Who has taken the ticket, or the conversation in a role mailbox.
    var claimed: MailClaim? {
        guard let mailbox else { return nil }
        return items.first?.claims.first { $0.mailbox == mailbox.id }
    }

    func setTicket(status: String? = nil, priority: String? = nil) {
        guard let mailbox, ticket != nil else { return }
        var request: [String: Any] = ["conversation": id, "mailbox": mailbox.id]
        request["status"] = status
        request["priority"] = priority
        perform("setMailTicket", request)
    }

    /// Says the ticket reports an issue, or no longer does.
    func link(_ issue: String, _ linked: Bool) {
        guard let mailbox, ticket != nil else { return }
        perform("linkMailIssue", ["conversation": id, "mailbox": mailbox.id, "issue": issue, "linked": linked])
    }

    /// The issues the ticket could report, by words of their key or title: those it does
    /// not report already.
    func issues(matching text: String) async -> [TicketIssue] {
        let found: [TicketIssue] = (try? await core.request("findMailIssues", ["text": text])) ?? []
        let linked = Set(ticket?.issues.map(\.id) ?? [])
        return found.filter { !linked.contains($0.id) }
    }

    var starred: Bool { items.contains(where: \.starred) }

    /// The user's labels on any of its items.
    var labels: Set<String> { Set(items.flatMap(\.labels)) }

    /// Where it is filed in its mailbox: `archive`, `trash` or a folder's id; nil in the Inbox.
    var filed: String? {
        guard let mailbox else { return nil }
        return items.last?.filed.first { $0.mailbox == mailbox.id }?.folder
    }

    /// Files the whole conversation in its mailbox.
    func file(in folder: String) {
        guard let mailbox, !items.isEmpty else { return }
        perform("fileMail", ["items": items.map(\.id), "mailbox": mailbox.id, "folder": folder])
    }

    /// Stars it, on its newest item; or takes the star off every item.
    func star(_ on: Bool) {
        for item in on ? items.suffix(1) : items.filter(\.starred) {
            perform("starMail", ["item": item.id, "on": on])
        }
    }

    /// Labels it, on its newest item; or takes the label off every item that has it.
    func label(_ label: String, on: Bool) {
        for item in on ? items.suffix(1) : items.filter({ $0.labels.contains(label) }) {
            perform("labelMail", ["item": item.id, "label": label, "on": on])
        }
    }

    /// Marks it unread: the newest item someone else wrote, since what the person wrote is
    /// always read.
    func markUnread() {
        guard let item = items.last(where: { $0.author != me }) else { return }
        marked.insert(item.id)
        perform("markMailRead", ["items": [item.id], "read": false])
    }

    // MARK: Writing a reply

    /// The item a reply answers: the conversation's newest that is not an internal note.
    /// There is none while everything in it is mail Mail sent by itself.
    var answered: MailItem? {
        guard !items.isEmpty, held == nil, !items.allSatisfy({ $0.auto != nil }), sender != nil else { return nil }
        return items.last { !$0.note }
    }

    /// The mailbox a reply is from: the one the conversation is read in, or the user's own.
    private var sender: String? { mailbox?.id ?? mail.navigation.own?.id }

    private func reply(to item: MailItem) -> MailComposed {
        if noting, let mailbox, ticket != nil { return MailWriting.note(on: item, in: mailbox) }
        return MailWriting.reply(to: item, all: false, from: sender, mine: MailWriting.mine(me: me, navigation: mail.navigation))
    }

    /// The box was switched between a reply and a note: what was written goes with it, kept
    /// as the other kind.
    private func kindChanged() {
        guard !replyText.trimmed.isEmpty else { return }
        replyKept = ""
        keepReplyNow()
    }

    /// A reply kept from before is taken up again when its conversation opens, unless one is
    /// being written already.
    private func takeUpReply(in conversation: MailConversation) {
        guard replyDraft == nil, replyText.isEmpty, replyKept.isEmpty else { return }
        guard let draft = conversation.drafts.last(where: { isBoxReply($0) && !mail.composing.contains($0.id) && !mail.gone.contains($0.id) }),
              let body = draft.mail.body
        else { return }
        // A note kept from before is gone on with as a note.
        noting = draft.mail.note
        replyDraft = draft.id
        Task {
            guard let text: String = try? await core.request("toMarkdown", ["body": body.any]), !stopped, replyText.isEmpty else { return }
            // A window may have opened on the draft meanwhile, and the box let go of it. Reply
            // opens one on a draft that holds the quoted mail, which the box must not keep
            // (Aaron, 2026-12-29).
            guard replyDraft == draft.id else { return }
            replyText = text.trimmed
            replyKept = replyText
        }
    }

    /// Whether a draft is one the reply box wrote, or could have: a reply to the item the
    /// box answers, to whom the box would send it, with nothing a window alone can add.
    private func isBoxReply(_ draft: MailDraft) -> Bool {
        guard let item = answered, draft.sendAt == nil else { return false }
        var plain = draft.mail
        plain.body = nil
        if plain.note, let mailbox, ticket != nil { return plain == MailWriting.note(on: item, in: mailbox) }
        return plain == MailWriting.reply(to: item, all: false, from: sender, mine: MailWriting.mine(me: me, navigation: mail.navigation))
    }

    /// The user's other drafts answering the conversation: those written in a window, to go
    /// on with there.
    var drafts: [MailDraft] {
        (conversation?.drafts ?? []).filter { $0.id != replyDraft && !isBoxReply($0) && !mail.gone.contains($0.id) }
    }

    /// A window opened on a draft: if the reply box was going on with it, it lets it go.
    func yield(_ draft: String) {
        guard replyDraft == draft else { return }
        replyPause?.cancel()
        replyDraft = nil
        replyText = ""
        replyKept = ""
    }

    /// Keeps the reply as it is now, and waits until it is kept.
    func keepReply() async {
        keepReplyNow()
        await replyWork?.value
    }

    /// The reply box's words, to go on with in full: kept as its draft first, whose id is
    /// given. Nil while the box holds nothing.
    func replyInFull() async -> String? {
        guard !replyText.trimmed.isEmpty else { return nil }
        await keepReply()
        return replyDraft
    }

    /// The reply changed: it is kept as a draft once the person pauses, on every device of
    /// theirs, and the draft is deleted when the reply is emptied.
    func replyChanged() {
        replyPause?.cancel()
        replyPause = Task {
            try? await Task.sleep(for: .milliseconds(800))
            guard !Task.isCancelled else { return }
            keepReplyNow()
        }
    }

    private func keepReplyNow() {
        replyPause?.cancel()
        let text = replyText.trimmed
        guard text != replyKept, let item = answered else { return }
        replyKept = text
        let mail = reply(to: item).parameters
        let before = replyWork
        replyWork = Task {
            await before?.value
            do {
                if text.isEmpty {
                    if let draft = replyDraft {
                        replyDraft = nil
                        try await core.perform("clearMailDraft", ["draft": draft])
                    }
                } else {
                    var request: [String: Any] = ["mail": mail, "text": text]
                    request["draft"] = replyDraft
                    replyDraft = try await core.request("saveMailDraft", request)
                }
            } catch {
                failure = error.said
            }
        }
    }

    /// Sends the reply: as the draft it was kept as, which that clears.
    func sendReply() {
        let text = replyText.trimmed
        guard !text.isEmpty, !sendingReply, let item = answered else { return }
        replyPause?.cancel()
        sendingReply = true
        let mail = reply(to: item).parameters
        let before = replyWork
        replyText = ""
        replyKept = ""
        replyWork = Task {
            await before?.value
            defer { sendingReply = false }
            do {
                var request: [String: Any] = ["mail": mail, "text": text]
                request["draft"] = replyDraft
                replyDraft = nil
                try await core.perform("sendMail", request)
            } catch {
                // Not sent: the words are given back to go on with.
                if replyText.isEmpty { replyText = text }
                failure = error.said
            }
        }
    }
}
