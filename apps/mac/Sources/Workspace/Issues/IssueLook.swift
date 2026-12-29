import SwiftUI

// What Issues draws the same way on the Mac, the iPhone and the iPad.

extension CGFloat {
    /// A size of Issues' type, as on the Mac: on the iPhone and iPad a little larger, as the
    /// system's own type is there.
    static func issues(_ size: CGFloat) -> CGFloat {
        #if os(iOS)
        (size * 1.18).rounded()
        #else
        size
        #endif
    }
}

/// How Issues colours what an issue is.
enum IssueTones {
    static func status(_ status: String) -> Color {
        switch status {
        case "triage": Color(hex: 0x8A6FC2)
        case "progress": Brand.tint
        case "fixed": Color.green
        default: Color.gray
        }
    }

    static func severity(_ severity: String?) -> Color {
        switch severity {
        case "high", "critical": Brand.red
        case "medium": Color.orange
        default: .secondary
        }
    }
}

extension IssueWords {
    /// An issue as VoiceOver reads it.
    static func spoken(_ issue: IssueSummary, names: Names) -> String {
        var parts = [issue.key, issue.title, IssueWords.status(issue.status)]
        if let severity = issue.severity { parts.append(String(localized: "severity \(IssueWords.severity(severity))")) }
        parts.append(issue.assignee.map { String(localized: "assigned to \(names.name(of: $0))") } ?? String(localized: "nobody yet"))
        if issue.comments > 0 { parts.append(String(localized: "\(issue.comments) comments")) }
        return parts.joined(separator: ", ")
    }
}

/// A status, over the issues that have it: in a list's group and a board's column.
struct IssueGroupHeading: View {
    let status: String
    let count: Int
    let size: CGFloat

    var body: some View {
        HStack(spacing: 8) {
            Circle()
                .fill(IssueTones.status(status))
                .frame(width: 9, height: 9)
                .accessibilityHidden(true)
            Text(verbatim: IssueWords.status(status))
                .font(.system(size: size, weight: .semibold, design: .serif))
            Text(count, format: .number)
                .font(.system(size: .issues(12), weight: .medium))
                .foregroundStyle(.secondary)
        }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }
}

/// Who has an issue: their picture, or an empty ring for nobody yet.
struct IssueAssignee: View {
    @Environment(IssuesModel.self) private var model
    let person: String?
    let size: CGFloat

    var body: some View {
        if let person {
            Avatar(id: person, name: model.names.name(of: person), size: size)
                .help(model.names.name(of: person))
        } else {
            Circle()
                .strokeBorder(Brand.line, style: StrokeStyle(lineWidth: 1.5, dash: [3, 3]))
                .frame(width: size, height: size)
                .help("Nobody yet")
                .accessibilityHidden(true)
        }
    }
}

/// The name of a part of the issue's page.
struct IssueHeading: View {
    let text: String

    var body: some View {
        Text(verbatim: text)
            .textCase(.uppercase)
            .font(.system(size: .issues(11), weight: .semibold))
            .tracking(0.7)
            .foregroundStyle(.secondary)
            .padding(.top, 4)
            .accessibilityAddTraits(.isHeader)
    }
}

/// A newly filed issue waits for someone to say how bad it is and whose it is.
struct IssueTriageNote: View {
    var body: some View {
        let tone = IssueTones.status("triage")
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Image(systemName: "flag.fill")
                .foregroundStyle(tone)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text("Needs triage.")
                    .font(.system(size: .issues(13.5), weight: .semibold))
                Text("Give it a severity and an assignee, and it joins the open issues.")
                    .font(.system(size: .issues(13)))
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(tone.opacity(0.1), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(tone.opacity(0.3)))
        .accessibilityElement(children: .combine)
    }
}

/// An issue the server would not file stays on this device, marked, until it is discarded.
struct IssueRefused: View {
    @Environment(IssuesModel.self) private var model
    @Environment(IssueThread.self) private var thread
    let refusal: Refusal

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(Brand.red)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text("This issue wasn’t filed.")
                    .font(.system(size: .issues(13.5), weight: .semibold))
                Text(verbatim: refusal.said)
                    .font(.system(size: .issues(13)))
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 8)
            Button("Discard") {
                thread.discardRefused()
                model.selection = nil
            }
        }
        .padding(12)
        .background(Brand.red.opacity(0.08), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Brand.red.opacity(0.3)))
    }
}

/// What happened to the issue, from the server.
struct IssueHistory: View {
    @Environment(IssuesModel.self) private var model
    @Environment(IssueThread.self) private var thread

    var body: some View {
        IssueHeading(text: String(localized: "History"))
        if let history = thread.history {
            VStack(alignment: .leading, spacing: 4) {
                ForEach(Array(history.enumerated()), id: \.offset) { _, entry in
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Circle()
                            .fill(Brand.line)
                            .frame(width: 6, height: 6)
                            .accessibilityHidden(true)
                        Text(verbatim: "\(model.names.name(of: entry.by)) \(said(entry.event, by: entry.by))")
                            .font(.system(size: .issues(12.5)))
                            .fixedSize(horizontal: false, vertical: true)
                        Text(verbatim: MailWords.short(entry.at))
                            .font(.system(size: .issues(11.5)))
                            .foregroundStyle(.secondary)
                    }
                    .accessibilityElement(children: .combine)
                }
            }
        } else {
            Text(thread.historyOffline ? "Its history shows when you’re online." : thread.issue?.number == nil ? "Its history starts once it is sent." : "Loading its history…")
                .font(.system(size: .issues(12.5)))
                .foregroundStyle(.secondary)
        }
    }

    private func said(_ event: IssueEvent, by: String) -> String {
        IssueWords.event(event, by: by, name: model.names.name(of:)) { id in
            thread.list?.milestones.first { $0.id == id }?.name
        }
    }
}
