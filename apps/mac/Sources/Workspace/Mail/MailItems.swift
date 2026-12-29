import SwiftUI

// The items of a mail conversation and what stands above them, on the Mac and on the iPhone
// and iPad: each platform's reader lays them out on its page.

extension CGFloat {
    /// A size of Mail's type, as on the Mac: on the iPhone and iPad a little larger, as the
    /// system's own type is there.
    static func mail(_ size: CGFloat) -> CGFloat {
        #if os(iOS)
        (size * 1.18).rounded()
        #else
        size
        #endif
    }
}

/// An item's request for the user's approval.
struct MailApproval: View {
    @Environment(MailModel.self) private var model
    @Environment(MailThread.self) private var thread
    let item: MailItem

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: "checkmark.seal")
                .foregroundStyle(Brand.tint)
                .accessibilityHidden(true)
            Text("\(model.names.name(of: item.author)) asks you to approve or decline this. Your answer is final.")
                .font(.system(size: .mail(13.5)))
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 8)
            Button("Decline") { thread.decide(item, approve: false) }
            Button("Approve") { thread.decide(item, approve: true) }
                .buttonStyle(.borderedProminent)
                .tint(Brand.plum)
        }
        .padding(12)
        .card()
    }
}

/// Who has taken a conversation in a role mailbox: the earliest claim stands.
struct MailClaimStrip: View {
    @Environment(MailModel.self) private var model
    @Environment(MailThread.self) private var thread
    let mailbox: Mailbox
    let claim: MailClaim?

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: claim?.done == true ? "checkmark.circle.fill" : "hand.raised")
                .foregroundStyle(claim?.done == true ? Brand.green : Color.secondary)
                .accessibilityHidden(true)
            if let claim {
                let mine = claim.by == model.account?.user
                let name = model.names.name(of: claim.by)
                Text(claim.done ? (mine ? "You marked this done." : "Done by \(name).") : (mine ? "You claimed this." : "Claimed by \(name)."))
                    .font(.system(size: .mail(13.5)))
                Spacer(minLength: 8)
                if mine {
                    Button(claim.done ? "Not Done" : "Mark Done") { thread.markDone(!claim.done) }
                    Button("Let Go") { thread.claim(false) }
                }
            } else {
                Text("Nobody has claimed this yet.")
                    .font(.system(size: .mail(13.5)))
                Spacer(minLength: 8)
                Button("Claim") { thread.claim(true) }
            }
        }
        .opacity(claim?.pending == true ? 0.6 : 1)
        .padding(12)
        .card()
    }
}

/// One item of the conversation.
struct MailItemView: View {
    @Environment(MailModel.self) private var model
    @Environment(MailThread.self) private var thread
    @Environment(\.openURL) private var openURL
    let item: MailItem
    let textSize: Double

    private var names: Names { model.names }
    private var mine: Bool { item.author == model.account?.user }

    var body: some View {
        if item.note {
            // An internal note is set apart: it is the team's, and was never sent.
            let orange = Color.orange
            content
                .padding(14)
                .background(orange.opacity(0.07), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(orange.opacity(0.25)))
        } else {
            content
        }
    }

    private var held: Bool { thread.held != nil }

    private var content: some View {
        VStack(alignment: .leading, spacing: 12) {
            ForEach(Self.deliveryNotes(of: item, mine: mine, names: names), id: \.self) { note in
                MailNote(text: note, symbol: "exclamationmark.triangle.fill", tone: Brand.red)
            }
            if let refused = item.refused {
                MailNote(text: String(localized: "Not sent: \(refused.refusal.said)"), symbol: "exclamationmark.triangle.fill", tone: Brand.red)
            }
            header
            marks
            if let outside = item.outside, !outside.checks.relayed, !held {
                let address = names.outsideAddress(of: item.from) ?? names.name(of: item.from)
                let passed = outside.checks.passed
                MailNote(
                    text: passed.isEmpty
                        ? String(localized: "From outside your team. \(address) came in through the mail gateway, but its sender could not be checked. Take care with links and attachments.")
                        : String(localized: "From outside your team. \(address) came in through the mail gateway. The sender checks out (\(passed.joined(separator: ", "))). Replies leave \(Product.name) as email."),
                    symbol: passed.isEmpty ? "exclamationmark.shield" : "checkmark.shield",
                    tone: passed.isEmpty ? Color.orange : .secondary
                )
            }
            if let html = thread.html[item.id] {
                if let outside = item.outside, !outside.remoteImages.isEmpty, !thread.showsImages(item) {
                    MailImagesHeld(item: item)
                }
                MailHTMLBody(item: item, html: html, textSize: textSize)
            } else {
                RichTextView(blocks: Block.blocks(of: item.body?.node), spacing: 12)
                    .font(.system(size: textSize))
                    .lineSpacing(4)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    // Held mail's links lead nowhere until it is released.
                    .environment(\.openURL, held ? OpenURLAction { _ in .discarded } : openURL)
            }
            if held {
                ForEach(item.attachments) { file in
                    Label("\(file.name ?? String(localized: "A file")) · blocked", systemImage: "paperclip")
                        .font(.system(size: .mail(13)))
                        .foregroundStyle(.secondary)
                }
            } else if !item.attachments.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(item.attachments) { file in
                        #if os(macOS)
                        FileRow(file: file, look: { thread.look(file) }, open: { thread.open(file) }, save: { thread.save(file) })
                        #else
                        // Quick Look on an iPhone or iPad opens a file in another app, or saves it.
                        FileRow(file: file, look: { thread.look(file) })
                        #endif
                    }
                }
            }
            ForEach(item.decisions, id: \.by) { decision in
                Label(
                    decision.decision == "approved" ? "Approved by \(names.name(of: decision.by))" : "Declined by \(names.name(of: decision.by))",
                    systemImage: decision.decision == "approved" ? "checkmark.seal.fill" : "xmark.seal.fill"
                )
                .font(.system(size: .mail(12.5), weight: .medium))
                .foregroundStyle(decision.decision == "approved" ? Brand.green : Brand.red)
                .opacity(decision.pending ? 0.6 : 1)
            }
            if mine, !item.receipts.isEmpty {
                Text("Opened by \(item.receipts.map { names.name(of: $0.reader) }.joined(separator: ", "))")
                    .font(.system(size: .mail(12)))
                    .foregroundStyle(.secondary)
            }
        }
        .opacity(item.pending ? 0.6 : 1)
    }

    private var header: some View {
        // A note is its writer's; mail is its mailbox's.
        let who = item.note ? item.author : item.from
        return HStack(alignment: .top, spacing: 10) {
            Avatar(id: who, name: names.name(of: who), size: .mail(36))
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(verbatim: names.name(of: who))
                        .font(.system(size: .mail(14.5), weight: .semibold))
                    if !item.note, names.isOutside(item.from) {
                        Pill(text: String(localized: "Outside"), tone: .secondary, symbol: "globe")
                    }
                    if item.note {
                        Pill(text: String(localized: "Internal note"), tone: Color.orange, symbol: "lock.fill")
                    }
                }
                Text(verbatim: item.note ? String(localized: "only \(names.name(of: item.from)) people") : Self.recipients(of: item, names: names))
                    .font(.system(size: .mail(12.5)))
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 8)
            Text(verbatim: MailWords.stamp(item.at))
                .font(.system(size: .mail(12.5)))
                .foregroundStyle(.secondary)
        }
    }

    @ViewBuilder private var marks: some View {
        let marks = Self.marks(of: item)
        if !marks.isEmpty {
            HStack(spacing: 6) {
                ForEach(marks, id: \.self) { Pill(text: $0, tone: .secondary) }
            }
        }
    }

    /// Who an item is from and to, in a line: the sender's address when they are outside,
    /// who wrote it when a delegate did, then To, Cc and what the user may see of Bcc.
    static func recipients(of item: MailItem, names: Names) -> String {
        var parts: [String] = []
        if let address = names.outsideAddress(of: item.from), address != names.name(of: item.from) {
            parts.append(address)
        }
        if names.mailboxes[item.from]?.user != item.author, names.people[item.author] != nil, names.name(of: item.author) != names.name(of: item.from) {
            parts.append(String(localized: "sent by \(names.name(of: item.author))"))
        }
        func list(_ principals: [String]) -> String { principals.map(names.name(of:)).joined(separator: ", ") }
        if !item.to.isEmpty { parts.append(String(localized: "to \(list(item.to))")) }
        if !item.cc.isEmpty { parts.append(String(localized: "cc \(list(item.cc))")) }
        if !item.bcc.isEmpty { parts.append(String(localized: "bcc \(list(item.bcc))")) }
        // Where the sender asks for answers to go, when not to themselves.
        if let asked = item.outside?.answerTo, !asked.isEmpty {
            let who = asked.map { answer in answer.name.map { "\($0) <\(answer.address)>" } ?? answer.address }
            parts.append(String(localized: "replies go to \(who.joined(separator: ", "))"))
        }
        return parts.joined(separator: " · ")
    }

    static func marks(of item: MailItem) -> [String] {
        var marks: [String] = []
        if item.importance == "high" { marks.append(String(localized: "Important")) }
        if item.importance == "low" { marks.append(String(localized: "Low importance")) }
        if let by = item.respondBy { marks.append(String(localized: "Respond by \(MailWords.day(by))")) }
        if item.auto == "away" { marks.append(String(localized: "Automatic reply")) }
        if item.auto == "forwarded" { marks.append(String(localized: "Forwarded automatically")) }
        if item.forwarded != nil, item.auto == nil { marks.append(String(localized: "Forwarded")) }
        return marks
    }

    /// What to say of the user's own mail that has not reached someone outside. What was
    /// sent says nothing.
    static func deliveryNotes(of item: MailItem, mine: Bool, names: Names) -> [String] {
        guard mine else { return [] }
        return item.delivery.compactMap { delivery in
            let who = names.name(of: delivery.contact)
            switch delivery.status {
            case "failed":
                if let reply = delivery.reply, !reply.isEmpty {
                    return String(localized: "Not delivered to \(who). Their server said: \(reply)")
                }
                return String(localized: "Not delivered to \(who).")
            case "waiting":
                if let next = delivery.next {
                    return String(localized: "Still sending to \(who); trying again at \(next.formatted(date: .omitted, time: .shortened)).")
                }
                return String(localized: "Still sending to \(who).")
            default:
                return nil
            }
        }
    }
}

/// An item's HTML, as its sender wrote it. Mail whose sender chose colours was written for
/// a light page, and is shown on one in a dark window too.
struct MailHTMLBody: View {
    @Environment(MailModel.self) private var model
    @Environment(MailThread.self) private var thread
    @Environment(\.colorScheme) private var colorScheme
    let item: MailItem
    let html: String
    let textSize: Double
    @State private var height: CGFloat = 40

    var body: some View {
        let sheet = colorScheme == .dark && MailHTML.setsColours(html)
        let images = thread.showsImages(item)
        MailHTMLView(
            page: MailHTML.document(html, textSize: textSize, dark: colorScheme == .dark && !sheet, images: images),
            version: images ? 1 : 0,
            fetch: { [thread, item] url in try await thread.image(url, in: item) },
            height: $height
        )
        .frame(height: height)
        .frame(maxWidth: .infinity)
        .padding(sheet ? 14 : 0)
        .background(sheet ? Color(hex: 0xFFFCF5) : Color.clear, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .accessibilityLabel("The message as its sender wrote it")
    }
}

/// An item's remote images are held back until the person asks for them: loading them tells
/// the sender the mail was read.
struct MailImagesHeld: View {
    @Environment(MailModel.self) private var model
    @Environment(MailThread.self) private var thread
    let item: MailItem

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: "photo")
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 1) {
                Text("Remote images are held back.")
                    .font(.system(size: .mail(13), weight: .medium))
                Text("Loading them tells the sender when you read this.")
                    .font(.system(size: .mail(12)))
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 8)
            Button("Load Images") { thread.loadImages(of: item) }
            Button("Always for \(MailHTML.domain(of: thread.address(of: item)))") { thread.alwaysLoadImages(from: item) }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .card()
    }
}

/// Something the reader should know about an item, above or within it.
struct MailNote: View {
    let text: String
    let symbol: String
    let tone: Color

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: symbol)
                .foregroundStyle(tone)
                .accessibilityHidden(true)
            Text(verbatim: text)
                .font(.system(size: .mail(13)))
                .fixedSize(horizontal: false, vertical: true)
                .textSelection(.enabled)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(tone.opacity(0.08), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(tone.opacity(0.25)))
    }
}
