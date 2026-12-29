#if os(macOS)
import QuickLook
import SwiftUI

/// The conversation that is open: its items, oldest first, on the page.
struct MailReader: View {
    @Environment(MailModel.self) private var model
    let thread: MailThread
    @AppStorage("textSize") private var textSize = 15.0
    @State private var confirmingDelete = false

    var body: some View {
        @Bindable var thread = thread
        page
            .environment(thread)
            .quickLookPreview($thread.looking)
            .confirmationDialog("Delete this mail for everyone it was sent to?", isPresented: $confirmingDelete) {
                Button("Delete", role: .destructive) { thread.settleHeld(release: false) }
            } message: {
                Text("Held mail is deleted for all its recipients in your team. This can’t be undone.")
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
                                .font(.system(size: 12.5, weight: .medium))
                                .padding(.horizontal, 10)
                                .padding(.vertical, 5)
                                .background(Brand.paperShade, in: Capsule())
                                .overlay(Capsule().strokeBorder(Brand.line))
                        }
                        .buttonStyle(.plain)
                        .foregroundStyle(Brand.tint)
                    }
                    ForEach(conversation.items.filter { !thread.folded.contains($0.id) }) { item in
                        if item.id != conversation.items.first(where: { !thread.folded.contains($0.id) })?.id {
                            Brand.line.frame(height: 1)
                        }
                        MailItemView(item: item, textSize: textSize)
                            .onAppear { thread.shown(item) }
                    }
                    if thread.held != nil {
                        HStack {
                            Button("Release to Inbox") { thread.settleHeld(release: true) }
                            Button("Delete…", role: .destructive) { confirmingDelete = true }
                        }
                        .controlSize(.large)
                    }
                }
                .foregroundStyle(Brand.text)
                .frame(maxWidth: 680, alignment: .leading)
                .padding(.horizontal, 28)
                .padding(.vertical, 22)
                .frame(maxWidth: .infinity)
            }
        }
        .background(Brand.paper.ignoresSafeArea())
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if let item = thread.answered {
                let to = model.names.name(of: (item.author == model.account?.user ? item.to.first : nil) ?? item.from)
                let ticket = thread.ticket != nil
                VStack(alignment: .leading, spacing: 0) {
                    if ticket {
                        MailReplyKind(to: to)
                            .padding(.leading, 24)
                            .padding(.top, 8)
                    }
                    MailReplyBox(to: to, mailbox: thread.mailbox.map { model.names.name(of: $0.audience) } ?? "")
                }
                .frame(maxWidth: 680 + 44)
                .frame(maxWidth: .infinity)
                // A ticket's switch stands on the page, not over the conversation behind it.
                .background(ticket ? AnyShapeStyle(Brand.paper) : AnyShapeStyle(.clear))
                .overlay(alignment: .top) {
                    if ticket { Brand.line.frame(height: 1) }
                }
            }
        }
    }

    @ViewBuilder private func heading(_ conversation: MailConversation, first: MailItem) -> some View {
        let mailbox = thread.mailbox
        VStack(alignment: .leading, spacing: 10) {
            if let reason = thread.held {
                MailHeldBanner(reason: reason, item: first)
            }
            Text(verbatim: first.subject.isEmpty ? String(localized: "No subject") : first.subject)
                .font(.system(size: 26, weight: .bold, design: .serif))
                .textSelection(.enabled)
                .accessibilityAddTraits(.isHeader)
            let labels = Set(conversation.items.flatMap(\.labels))
            let named = model.navigation.labels.filter { labels.contains($0.id) }
            if !named.isEmpty {
                HStack(spacing: 6) {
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
                MailDraftStrip(draft: draft)
            }
            if let mailbox, mailbox.isRole, mailbox.ticketKey == nil {
                MailClaimStrip(mailbox: mailbox, claim: first.claims.first { $0.mailbox == mailbox.id })
            }
        }
    }

    /// Whether an item asks the user to approve or decline it, and they have not.
    private func asksMe(_ item: MailItem) -> Bool {
        guard let me = model.account?.user else { return false }
        return item.approval && item.author != me && !item.decisions.contains { $0.by == me }
    }
}

/// A draft of the user's that answers the conversation, written in a window: a way back to it.
private struct MailDraftStrip: View {
    @Environment(MailModel.self) private var model
    @Environment(\.openWindow) private var openWindow
    let draft: MailDraft

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: draft.sendAt == nil ? "doc" : "clock")
                .foregroundStyle(Brand.tint)
                .accessibilityHidden(true)
            Text(verbatim: draft.sendAt.map { String(localized: "Your answer is scheduled to send \(MailWords.when($0)).") }
                ?? (draft.mail.forwarded != nil ? String(localized: "You have a draft forwarding this.") : String(localized: "You have a draft answering this.")))
                .font(.system(size: 13.5))
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 8)
            Button(draft.sendAt == nil ? "Continue" : "Edit") {
                MailWriter(model: model, openWindow: openWindow).edit(draft.id)
            }
        }
        .padding(12)
        .card()
    }
}

/// The reply under a conversation: written as in Chat, kept as a draft as it is written, and
/// sent with ⌘Return.
private struct MailReplyBox: View {
    @Environment(MailModel.self) private var model
    @Environment(MailThread.self) private var thread
    @AppStorage("textSize") private var size = 15.0
    let to: String
    /// The mailbox whose people alone read a note written here.
    let mailbox: String

    private var prompt: String {
        thread.noting ? String(localized: "A note only \(mailbox) people read…") : String(localized: "Reply to \(to)…")
    }

    var body: some View {
        @Bindable var thread = thread
        let ready = !thread.replyText.trimmed.isEmpty && !thread.sendingReply
        HStack(alignment: .bottom, spacing: 8) {
            TextEditor(text: $thread.replyText)
                .font(.system(size: size))
                .scrollContentBackground(.hidden)
                .frame(minHeight: 22, maxHeight: 220)
                .fixedSize(horizontal: false, vertical: true)
                .overlay(alignment: .topLeading) {
                    if thread.replyText.isEmpty {
                        Text(verbatim: prompt)
                            .font(.system(size: size))
                            .foregroundStyle(.tertiary)
                            .padding(.leading, 5)
                            .allowsHitTesting(false)
                            .accessibilityHidden(true)
                    }
                }
                .accessibilityLabel(thread.noting ? Text("Internal note") : Text("Reply to \(to)"))
                .padding(.vertical, 3)
            Button {
                thread.sendReply()
            } label: {
                Image(systemName: "arrow.up.circle.fill")
                    .font(.system(size: 24))
                    .symbolRenderingMode(.hierarchical)
            }
            .buttonStyle(.plain)
            .foregroundStyle(ready ? AnyShapeStyle(Brand.tint) : AnyShapeStyle(.tertiary))
            .disabled(!ready)
            .keyboardShortcut(.return, modifiers: .command)
            .help("Send (⌘Return)")
            .accessibilityLabel("Send")
        }
        .padding(.leading, 12)
        .padding(.trailing, 8)
        .padding(.vertical, 8)
        .glassEffect(.regular, in: .rect(cornerRadius: 20))
        .padding(.horizontal, 22)
        .padding(.top, 6)
        .padding(.bottom, 14)
        .onChange(of: thread.replyText) { thread.replyChanged() }
    }
}
#endif
