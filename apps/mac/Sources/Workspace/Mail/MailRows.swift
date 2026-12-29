import SwiftUI

// A conversation's row in a mail list, on the Mac and on the iPhone and iPad.

/// One conversation in a list: who, what, a little of it, and its marks.
struct MailRowContent: View {
    @Environment(MailModel.self) private var model
    let row: MailRow
    let sent: Bool

    private var who: String {
        if sent {
            let names = row.to.map(model.names.name(of:)).joined(separator: ", ")
            return String(localized: "To \(names)")
        }
        return model.names.name(of: row.from)
    }

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            Circle()
                .fill(Brand.tint)
                .frame(width: .mail(8), height: .mail(8))
                .padding(.top, 6)
                .opacity(row.unread ? 1 : 0)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                HStack(alignment: .firstTextBaseline, spacing: 5) {
                    Text(verbatim: who)
                        .font(.system(size: .mail(14), weight: row.unread ? .bold : .semibold))
                        .lineLimit(1)
                    if row.count > 1 {
                        Text(row.count, format: .number)
                            .font(.system(size: .mail(11.5), weight: .medium))
                            .foregroundStyle(.secondary)
                            .accessibilityLabel("\(row.count) messages")
                    }
                    Spacer(minLength: 6)
                    if row.attached {
                        Image(systemName: "paperclip").font(.system(size: .mail(11))).foregroundStyle(.secondary).accessibilityLabel("Has attachments")
                    }
                    if row.starred {
                        Image(systemName: "star.fill").font(.system(size: .mail(11))).foregroundStyle(Brand.gold).accessibilityLabel("Starred")
                    }
                    Text(verbatim: MailWords.short(row.at))
                        .font(.system(size: .mail(12)))
                        .foregroundStyle(.secondary)
                }
                Text(verbatim: row.subject.isEmpty ? String(localized: "No subject") : row.subject)
                    .font(.system(size: .mail(13.5), weight: row.unread ? .semibold : .regular))
                    .lineLimit(1)
                Text(verbatim: row.snippet)
                    .font(.system(size: .mail(12.5)))
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
                    .lineSpacing(1.5)
                MailMarks(row: row)
            }
        }
        .foregroundStyle(Brand.text)
        .opacity(row.pending ? 0.6 : 1)
        .accessibilityElement(children: .combine)
        .accessibilityValue(row.unread ? Text("Unread") : Text(""))
    }
}

/// What a row says of its conversation beyond who and what: in the order that matters.
struct MailMarks: View {
    @Environment(MailModel.self) private var model
    let row: MailRow

    var body: some View {
        let marks = Self.marks(of: row, names: model.names)
        if !marks.isEmpty {
            // Wraps when the list is narrow.
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 6) { pills(marks) }
                VStack(alignment: .leading, spacing: 4) { pills(marks) }
            }
            .padding(.top, 2)
        }
    }

    private func pills(_ marks: [Mark]) -> some View {
        ForEach(marks, id: \.text) { mark in
            Pill(text: mark.text, tone: mark.tone, symbol: mark.symbol)
        }
    }

    struct Mark: Equatable {
        let text: String
        let tone: Color
        var symbol: String?
    }

    static func marks(of row: MailRow, names: Names) -> [Mark] {
        var marks: [Mark] = []
        if let refused = row.refused {
            marks.append(Mark(text: String(localized: "Not sent: \(refused.refusal.said)"), tone: Brand.red, symbol: "exclamationmark.triangle.fill"))
        }
        if row.undelivered {
            marks.append(Mark(text: String(localized: "Not delivered"), tone: Brand.red, symbol: "exclamationmark.triangle.fill"))
        }
        if row.importance == "high" {
            marks.append(Mark(text: String(localized: "Important"), tone: Brand.red, symbol: "exclamationmark"))
        }
        if row.awaitingDecision {
            marks.append(Mark(text: String(localized: "Awaiting your decision"), tone: Brand.tint, symbol: "checkmark.seal"))
        }
        if let by = row.waitingOnMe {
            marks.append(Mark(text: String(localized: "Respond by \(MailWords.day(by))"), tone: Color.orange, symbol: "clock"))
        }
        if let by = row.waitingOnOthers {
            marks.append(Mark(text: String(localized: "Reply asked for by \(MailWords.day(by))"), tone: .secondary, symbol: "clock"))
        }
        if let held = row.held {
            marks.append(Mark(text: MailWords.held(held), tone: held == "failed" ? Color.orange : Brand.red, symbol: "shield"))
        } else if let ticket = row.ticket {
            marks.append(Mark(text: MailWords.ticketStatus(ticket.status), tone: MailWords.ticketTone(ticket.status), symbol: "lifepreserver"))
            if ticket.priority == "high" { marks.append(Mark(text: String(localized: "High"), tone: Color.orange)) }
            if ticket.priority == "urgent" { marks.append(Mark(text: String(localized: "Urgent"), tone: Brand.red)) }
            for issue in ticket.issues where !issue.key.isEmpty {
                marks.append(Mark(text: issue.key, tone: .secondary, symbol: issue.done ? "checkmark.circle" : "ladybug"))
            }
        } else if let claim = row.claim {
            let name = names.name(of: claim.by)
            marks.append(Mark(text: claim.done ? String(localized: "Done by \(name)") : String(localized: "Claimed by \(name)"), tone: .secondary, symbol: claim.done ? "checkmark" : "hand.raised"))
        }
        if row.outside {
            marks.append(Mark(text: String(localized: "Outside"), tone: .secondary, symbol: "globe"))
        }
        return marks
    }
}
