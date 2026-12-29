import SwiftUI

/// A support ticket's fields, above its conversation: its number, status and priority, who
/// has taken it, and the issues it reports (decisions 0103, 0106).
struct MailTicketCard: View {
    @Environment(MailModel.self) private var model
    @Environment(MailThread.self) private var thread
    #if os(macOS)
    @Environment(IssuesModel.self) private var issues
    @Environment(\.openWindow) private var openWindow
    #else
    @Environment(\.phoneShow) private var show
    #endif
    let ticket: MailTicket
    @State private var linking = false

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            // On an iPhone the three do not fit one line: a field goes to the next, whole.
            FlowLayout(spacing: 14) {
                Pill(text: "\(ticket.key)-\(ticket.number)", tone: Brand.tint, symbol: "lifepreserver")
                field("Status") {
                    Picker("Status", selection: Binding(get: { ticket.status }, set: { thread.setTicket(status: $0) })) {
                        ForEach(MailTicket.statuses, id: \.self) { Text(verbatim: MailWords.ticketStatus($0)).tag($0) }
                    }
                }
                field("Priority") {
                    Picker("Priority", selection: Binding(get: { ticket.priority }, set: { thread.setTicket(priority: $0) })) {
                        ForEach(MailTicket.priorities, id: \.self) { Text(verbatim: MailWords.ticketPriority($0)).tag($0) }
                    }
                }
            }
            assignee
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text("Reports").font(.system(size: .mail(12.5))).foregroundStyle(.secondary)
                FlowLayout(spacing: 6) {
                    ForEach(ticket.issues) { issue in
                        #if os(macOS)
                        // Pressed, an issue opens in Issues.
                        Button {
                            if let account = issues.account?.id { openWindow(.issues, of: account) }
                            Task { await issues.show(issue: issue.id) }
                        } label: {
                            MailIssuePill(issue: issue) { thread.link(issue.id, false) }
                        }
                        .buttonStyle(.plain)
                        .help("Open in Issues")
                        #else
                        // Tapped, an issue opens in Issues.
                        Button {
                            show.object(issue.id)
                        } label: {
                            MailIssuePill(issue: issue) { thread.link(issue.id, false) }
                        }
                        .buttonStyle(.plain)
                        .accessibilityHint("Opens in Issues")
                        #endif
                    }
                    Button("Link an Issue…", systemImage: "plus") { linking = true }
                        .controlSize(.small)
                        .popover(isPresented: $linking, arrowEdge: .bottom) {
                            MailIssueFinder { issue in
                                thread.link(issue.id, true)
                                linking = false
                            }
                            .presentationCompactAdaptation(.sheet)
                            .presentationDetents([.medium, .large])
                        }
                }
            }
        }
        .opacity(ticket.pending ? 0.6 : 1)
        .padding(14)
        .card()
    }

    @ViewBuilder private var assignee: some View {
        let claim = thread.claimed
        HStack(spacing: 8) {
            if let claim {
                let name = model.names.name(of: claim.by)
                Text("Assigned to").font(.system(size: .mail(12.5))).foregroundStyle(.secondary)
                Avatar(id: claim.by, name: name, size: .mail(18))
                Text(verbatim: name).font(.system(size: .mail(13), weight: .medium))
                if claim.by == model.account?.user {
                    Button("Let Go") { thread.claim(false) }.controlSize(.small)
                }
            } else {
                Text("Nobody has taken this yet.").font(.system(size: .mail(12.5))).foregroundStyle(.secondary)
                Button("Assign to Me") { thread.claim(true) }.controlSize(.small)
            }
            Spacer(minLength: 0)
        }
        .opacity(claim?.pending == true ? 0.6 : 1)
    }

    private func field<Content: View>(_ name: LocalizedStringKey, @ViewBuilder content: () -> Content) -> some View {
        HStack(spacing: 5) {
            Text(name).font(.system(size: .mail(12.5))).foregroundStyle(.secondary)
            content()
                .labelsHidden()
                .controlSize(.small)
        }
        .fixedSize()
    }
}

/// An issue a ticket reports: its key and title, in the colour of whether its work is over.
struct MailIssuePill: View {
    let issue: TicketIssue
    var unlink: (() -> Void)?

    var body: some View {
        Pill(
            text: issue.key.isEmpty ? issue.title : "\(issue.key) \(issue.title)",
            tone: issue.done ? Brand.green : Brand.red,
            symbol: issue.done ? "checkmark.circle" : "ladybug"
        )
        .lineLimit(1)
        .opacity(issue.pending ? 0.6 : 1)
        .help(String(localized: "\(issue.waiting) customers wait on this"))
        .contextMenu {
            if let unlink { Button("Remove from This Ticket", action: unlink) }
        }
        .accessibilityAction(named: "Remove from This Ticket") { unlink?() }
    }
}

/// Finding an issue for a ticket to report: by words of its key or its title.
private struct MailIssueFinder: View {
    @Environment(MailThread.self) private var thread
    let choose: (TicketIssue) -> Void
    @State private var text = ""
    @State private var found: [TicketIssue] = []
    @State private var looked = false
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            TextField("Find an issue by its key or title", text: $text)
                .textFieldStyle(.roundedBorder)
                .accessibilityLabel("Find an issue")
                .focused($focused)
            if found.isEmpty, looked {
                Text("No issue matches.")
                    .font(.system(size: .mail(12.5)))
                    .foregroundStyle(.secondary)
                    .padding(.vertical, 6)
            }
            ScrollView {
                VStack(alignment: .leading, spacing: 1) {
                    ForEach(found) { issue in
                        MailIssueChoice(issue: issue) { choose(issue) }
                    }
                }
            }
            .frame(maxHeight: 260)
        }
        .padding(12)
        #if os(macOS)
        .frame(width: 380)
        #endif
        .onAppear { focused = true }
        // Only the newest search's answer is kept.
        .task(id: text) {
            let asked = text
            let issues = await thread.issues(matching: asked)
            guard asked == text, !Task.isCancelled else { return }
            found = issues
            looked = true
        }
    }
}

private struct MailIssueChoice: View {
    let issue: TicketIssue
    let choose: () -> Void
    @State private var hovered = false

    var body: some View {
        Button(action: choose) {
            HStack(spacing: 8) {
                Image(systemName: issue.done ? "checkmark.circle" : "ladybug")
                    .foregroundStyle(issue.done ? Brand.green : Brand.red)
                    .accessibilityHidden(true)
                Text(verbatim: issue.key)
                    .font(.system(size: .mail(12.5), weight: .semibold))
                    .monospacedDigit()
                Text(verbatim: issue.title)
                    .font(.system(size: .mail(13)))
                    .lineLimit(1)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 5)
            .rowHighlight(selected: false, hovered: hovered)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovered = $0 }
    }
}

/// Above the reply box in a ticket: whether it writes a reply to the customer, or a note that
/// only the mailbox's people read.
struct MailReplyKind: View {
    @Environment(MailThread.self) private var thread
    let to: String

    var body: some View {
        @Bindable var thread = thread
        Picker("Write", selection: $thread.noting) {
            Text("Reply to \(to)").tag(false)
            Text("Internal Note").tag(true)
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .fixedSize()
    }
}

/// Mail held in quarantine: why, what the gateway's checks found, and what can be done.
struct MailHeldBanner: View {
    @Environment(MailThread.self) private var thread
    let reason: String
    let item: MailItem

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Image(systemName: "shield.lefthalf.filled")
                .foregroundStyle(Brand.red)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                Text("Held in quarantine.")
                    .font(.system(size: .mail(14), weight: .semibold))
                Text(verbatim: MailWords.heldBecause(reason, domain: MailHTML.domain(of: thread.address(of: item))))
                    .font(.system(size: .mail(13)))
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Brand.red.opacity(0.08), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Brand.red.opacity(0.3)))
        .accessibilityElement(children: .combine)
    }
}

/// What the gateway's checks found of held mail.
struct MailChecksLine: View {
    let checks: MailFromOutside.Checks

    var body: some View {
        FlowLayout(spacing: 8) {
            Text("Checks").font(.system(size: .mail(12.5))).foregroundStyle(.secondary)
            if checks.failed {
                Pill(text: String(localized: "The checks could not run"), tone: Color.orange, symbol: "questionmark")
            } else {
                ForEach([("SPF", checks.spf), ("DKIM", checks.dkim), ("DMARC", checks.dmarc)], id: \.0) { name, result in
                    let found = MailWords.check(result)
                    Pill(text: "\(name): \(found.words)", tone: found.tone, symbol: found.symbol)
                }
            }
            if let score = checks.score {
                Pill(text: String(localized: "Spam score \(score.formatted(.number.precision(.fractionLength(1)))) of 10"), tone: score >= 5 ? Brand.red : .secondary)
            }
        }
    }
}
