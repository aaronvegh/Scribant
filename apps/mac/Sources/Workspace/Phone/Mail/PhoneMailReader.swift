#if os(iOS)
import SwiftUI

/// The conversation that is open: its items, oldest first, on the page, with the reply on
/// glass under it.
struct PhoneMailReader: View {
    @Environment(MailModel.self) private var model
    @Environment(\.mailWriter) private var writer
    @Environment(\.mailDelete) private var delete
    @Environment(\.phoneLayout) private var layout
    let thread: MailThread
    @State private var confirmingDelete = false
    /// One opened from elsewhere, in the Trash, is being deleted for good.
    @State private var confirmingForever = false

    /// The type of the words, as the system's body on the iPhone and iPad.
    private let textSize = 17.0

    var body: some View {
        @Bindable var thread = thread
        page
            .environment(thread)
            .quickLookPreview($thread.looking)
            .navigationTitle(thread.conversation?.items.first?.subject ?? "")
            .toolbarTitleDisplayMode(.inline)
            .toolbarVisibility(.hidden, for: .tabBar)
            .toolbar {
                // The subject heads the page; the bar holds only the buttons, as in Apple's Mail.
                ToolbarItem(placement: .principal) { Color.clear.frame(width: 1, height: 1) }
                ToolbarItemGroup(placement: .topBarTrailing) { tools }
            }
            .confirmationDialog("Delete this mail for everyone it was sent to?", isPresented: $confirmingDelete, titleVisibility: .visible) {
                Button("Delete", role: .destructive) { thread.settleHeld(release: false) }
            } message: {
                Text("Held mail is deleted for all its recipients in your team. This can’t be undone.")
            }
            .confirmationDialog("Delete this conversation for good?", isPresented: $confirmingForever, titleVisibility: .visible) {
                Button("Delete Forever", role: .destructive) {
                    thread.file(in: "deleted")
                    model.closeLinked()
                }
            } message: {
                Text("This can’t be undone.")
            }
    }

    private var page: some View {
        ScrollView {
            if let conversation = thread.conversation, let first = conversation.items.first {
                VStack(alignment: .leading, spacing: 18) {
                    heading(conversation, first: first)
                    let folded = conversation.items.filter { thread.folded.contains($0.id) }
                    if !folded.isEmpty {
                        Button {
                            thread.unfold()
                        } label: {
                            Label("\(folded.count) earlier messages", systemImage: "chevron.down")
                                .font(.system(size: 14, weight: .medium))
                                .padding(.horizontal, 12)
                                .padding(.vertical, 6)
                                .background(Brand.paperShade, in: Capsule())
                                .overlay(Capsule().strokeBorder(Brand.line))
                        }
                        .buttonStyle(.plain)
                        .foregroundStyle(Brand.tint)
                    }
                    let shown = conversation.items.filter { !thread.folded.contains($0.id) }
                    ForEach(shown) { item in
                        if item.id != shown.first?.id {
                            Brand.line.frame(height: 1)
                        }
                        MailItemView(item: item, textSize: textSize)
                            .onAppear { thread.shown(item) }
                    }
                    if thread.held != nil {
                        HStack {
                            Button("Release to Inbox") { thread.settleHeld(release: true) }
                                .buttonStyle(.borderedProminent)
                                .tint(Brand.plum)
                            Button("Delete…", role: .destructive) { confirmingDelete = true }
                                .buttonStyle(.bordered)
                        }
                        .controlSize(.large)
                    }
                }
                .foregroundStyle(Brand.text)
                .frame(maxWidth: 680, alignment: .leading)
                .padding(.horizontal, layout.pushes ? 18 : 28)
                .padding(.vertical, 18)
                .frame(maxWidth: .infinity)
            } else {
                ProgressView()
                    .frame(maxWidth: .infinity)
                    .padding(.top, 80)
            }
        }
        .modifier(PutsKeyboardAway())
        .background(Brand.paper)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if let item = thread.answered {
                let to = model.names.name(of: (item.author == model.account?.user ? item.to.first : nil) ?? item.from)
                PhoneMailReplyBar(
                    to: to,
                    ticket: thread.ticket != nil,
                    mailbox: thread.mailbox.map { model.names.name(of: $0.audience) } ?? ""
                )
                .frame(maxWidth: 680 + 40)
                .frame(maxWidth: .infinity)
            }
        }
    }

    @ViewBuilder private func heading(_ conversation: MailConversation, first: MailItem) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            if let reason = thread.held {
                MailHeldBanner(reason: reason, item: first)
            }
            Text(verbatim: first.subject.isEmpty ? String(localized: "No subject") : first.subject)
                .font(.heading(layout.pushes ? 25 : 28))
                .fixedSize(horizontal: false, vertical: true)
                .textSelection(.enabled)
                .accessibilityAddTraits(.isHeader)
            let labels = Set(conversation.items.flatMap(\.labels))
            let named = model.navigation.labels.filter { labels.contains($0.id) }
            if !named.isEmpty {
                FlowLayout(spacing: 6) {
                    ForEach(named) { Pill(text: $0.name, tone: .secondary, symbol: "tag") }
                }
            }
            if thread.held != nil, let outside = first.outside {
                MailChecksLine(checks: outside.checks)
            }
            if let ticket = thread.ticket {
                MailTicketCard(ticket: ticket)
            }
            ForEach(conversation.items.filter { asksMe($0) }) { item in
                MailApproval(item: item)
            }
            ForEach(thread.drafts) { draft in
                PhoneMailDraftStrip(draft: draft)
            }
            if let mailbox = thread.mailbox, mailbox.isRole, mailbox.ticketKey == nil {
                MailClaimStrip(mailbox: mailbox, claim: first.claims.first { $0.mailbox == mailbox.id })
            }
        }
    }

    /// Whether an item asks the user to approve or decline it, and they have not.
    private func asksMe(_ item: MailItem) -> Bool {
        guard let me = model.account?.user else { return false }
        return item.approval && item.author != me && !item.decisions.contains { $0.by == me }
    }

    // MARK: The bar

    @ViewBuilder private var tools: some View {
        if thread.held != nil {
            Button("Release to Inbox", systemImage: "tray.and.arrow.down") { thread.settleHeld(release: true) }
            Button("Delete…", systemImage: "trash") { confirmingDelete = true }
        } else {
            // One opened from elsewhere is filed where it is, not where the list is.
            let linked = model.linked === thread
            let row = linked ? nil : model.openedRow
            let inTrash = linked ? thread.filed == "trash" : model.folder == .trash
            let toInbox = linked ? thread.filed != nil : (model.folder == .archive || model.folder == .trash)
            if linked ? thread.mailbox != nil : model.mailbox != nil {
                Button(toInbox ? "Move to Inbox" : "Archive", systemImage: toInbox ? "tray.and.arrow.down" : "archivebox") {
                    thread.file(in: toInbox ? "inbox" : "archive")
                    if linked { model.closeLinked() }
                }
                Button(inTrash ? "Delete Forever" : "Delete", systemImage: "trash") {
                    if let row {
                        delete([row])
                    } else if inTrash {
                        confirmingForever = true
                    } else {
                        thread.file(in: "trash")
                        if linked { model.closeLinked() }
                    }
                }
            }
            Menu("More", systemImage: "ellipsis") {
                ControlGroup {
                    Button("Reply", systemImage: "arrowshape.turn.up.left") { writer.begin(.reply, in: thread) }
                    Button("Reply All", systemImage: "arrowshape.turn.up.left.2") { writer.begin(.reply, all: true, in: thread) }
                    Button("Forward", systemImage: "arrowshape.turn.up.right") { writer.begin(.forward, in: thread) }
                }
                .disabled(thread.answered == nil)
                PhoneMailActions(rows: row.map { [$0] } ?? [], thread: thread)
            }
        }
    }
}

/// A draft of the user's that answers the conversation, written in full: a way back to it.
private struct PhoneMailDraftStrip: View {
    @Environment(\.mailWriter) private var writer
    let draft: MailDraft

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: draft.sendAt == nil ? "doc" : "clock")
                .foregroundStyle(Brand.tint)
                .accessibilityHidden(true)
            Text(verbatim: draft.sendAt.map { String(localized: "Your answer is scheduled to send \(MailWords.when($0)).") }
                ?? (draft.mail.forwarded != nil ? String(localized: "You have a draft forwarding this.") : String(localized: "You have a draft answering this.")))
                .font(.system(size: 15))
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 8)
            Button(draft.sendAt == nil ? "Continue" : "Edit") { writer.edit(draft.id) }
                .buttonStyle(.bordered)
        }
        .padding(12)
        .card()
    }
}

/// The reply under a conversation, on glass as Chat's composer: written as in Chat, and kept
/// as a draft as it is written. A ticket's switches between replying to the customer and a
/// note for the mailbox's people.
private struct PhoneMailReplyBar: View {
    @Environment(MailThread.self) private var thread
    @Environment(\.mailWriter) private var writer
    let to: String
    let ticket: Bool
    /// The mailbox whose people alone read a note written here.
    let mailbox: String

    private var prompt: String {
        thread.noting ? String(localized: "A note only \(mailbox) people read…") : String(localized: "Reply to \(to)…")
    }

    var body: some View {
        @Bindable var thread = thread
        let ready = !thread.replyText.trimmed.isEmpty && !thread.sendingReply
        VStack(alignment: .leading, spacing: 8) {
            if ticket {
                MailReplyKind(to: to)
                    .padding(.leading, 4)
            }
            HStack(alignment: .bottom, spacing: 8) {
                // Files go with a reply written in full, which takes up what is written here.
                Menu {
                    Button("Photos", systemImage: "photo.on.rectangle") { writer.begin(.reply, in: thread, attaching: .photos) }
                    if UIImagePickerController.isSourceTypeAvailable(.camera) {
                        Button("Camera", systemImage: "camera") { writer.begin(.reply, in: thread, attaching: .camera) }
                    }
                    Button("File", systemImage: "doc") { writer.begin(.reply, in: thread, attaching: .files) }
                } label: {
                    Image(systemName: "plus")
                        .font(.system(size: 18, weight: .semibold))
                        .frame(width: 40, height: 40)
                }
                .glassEffect(.regular.interactive(), in: .circle)
                .disabled(thread.noting)
                .accessibilityLabel("Attach")

                HStack(alignment: .bottom, spacing: 4) {
                    TextField(prompt, text: $thread.replyText, axis: .vertical)
                        .lineLimit(1...8)
                        .padding(.vertical, 10)
                        .padding(.leading, 14)
                        .accessibilityLabel(thread.noting ? Text("Internal note") : Text("Reply to \(to)"))
                        .accessibilityIdentifier("mail-reply")
                    Menu {
                        Button("Reply All", systemImage: "arrowshape.turn.up.left.2") { writer.begin(.reply, all: true, in: thread) }
                        Button("Forward", systemImage: "arrowshape.turn.up.right") { writer.begin(.forward, in: thread) }
                        Divider()
                        Button("Write in Full", systemImage: "arrow.up.left.and.arrow.down.right") { writer.begin(.reply, in: thread) }
                    } label: {
                        Image(systemName: "ellipsis")
                            .frame(width: 30, height: 40)
                    }
                    .foregroundStyle(.secondary)
                    .disabled(thread.noting)
                    .accessibilityLabel("More")
                    Button {
                        thread.sendReply()
                    } label: {
                        Image(systemName: "arrow.up")
                            .font(.system(size: 15, weight: .bold))
                            .foregroundStyle(.white)
                            .frame(width: 30, height: 30)
                            .background(ready ? Brand.plum : Color.secondary.opacity(0.4), in: Circle())
                    }
                    .disabled(!ready)
                    .padding(.trailing, 5)
                    .padding(.bottom, 5)
                    .accessibilityLabel("Send")
                }
                .glassEffect(.regular, in: .rect(cornerRadius: 20))
            }
        }
        .padding(.horizontal, 12)
        .padding(.top, ticket ? 10 : 0)
        .padding(.bottom, 6)
        // A ticket's switch stands on the page, not over the conversation behind it, as on the Mac.
        .background(ticket ? AnyShapeStyle(Brand.paper) : AnyShapeStyle(.clear))
        .overlay(alignment: .top) {
            if ticket { Brand.line.frame(height: 1) }
        }
        .onChange(of: thread.replyText) { thread.replyChanged() }
    }
}
#endif
