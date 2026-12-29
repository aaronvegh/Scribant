#if os(macOS)
import SwiftUI

/// The user's drafts, the newest kept first: mail begun and not sent, and mail waiting for
/// the time it is scheduled for.
struct MailDraftsPane: View {
    @Environment(MailModel.self) private var model
    let edit: (String) -> Void
    @FocusState private var focused: Bool

    var body: some View {
        let drafts = model.draftsShown
        ScrollView {
            LazyVStack(spacing: 2) {
                ForEach(drafts) { draft in
                    MailDraftRow(draft: draft, selected: model.draft == draft.id)
                        .onTapGesture {
                            focused = true
                            model.draft = draft.id
                        }
                        .simultaneousGesture(TapGesture(count: 2).onEnded { edit(draft.id) })
                        .contextMenu {
                            Button("Edit", systemImage: "square.and.pencil") { edit(draft.id) }
                            Divider()
                            Button("Delete Draft", systemImage: "trash", role: .destructive) { model.delete(draft: draft.id) }
                        }
                        .accessibilityAction {
                            focused = true
                            model.draft = draft.id
                        }
                        .id(draft.id)
                }
            }
            .padding(8)
        }
        .background(Brand.paperShade.ignoresSafeArea())
        .overlay {
            if drafts.isEmpty {
                if !model.listLoaded {
                    if model.listSlow { ProgressView() }
                } else if !model.search.trimmed.isEmpty {
                    ContentUnavailableView.search(text: model.search)
                } else {
                    ContentUnavailableView("No Drafts", systemImage: "doc", description: Text("Mail you begin and don’t send is kept here."))
                }
            }
        }
        .focusable(interactions: .edit)
        .focused($focused)
        .focusEffectDisabled()
        .onKeyPress(keys: [.upArrow, .downArrow]) { press in
            move(by: press.key == .downArrow ? 1 : -1, in: drafts)
            return .handled
        }
        .onKeyPress(.return) {
            guard let draft = model.draft else { return .ignored }
            edit(draft)
            return .handled
        }
        .onDeleteCommand {
            if let draft = model.draft { model.delete(draft: draft) }
        }
        .accessibilityLabel("Drafts")
    }

    private func move(by step: Int, in drafts: [MailDraft]) {
        guard !drafts.isEmpty else { return }
        guard let current = drafts.firstIndex(where: { $0.id == model.draft }) else {
            model.draft = step > 0 ? drafts.first?.id : drafts.last?.id
            return
        }
        model.draft = drafts[min(max(current + step, 0), drafts.count - 1)].id
    }
}

/// One draft in the list.
private struct MailDraftRow: View {
    @Environment(MailModel.self) private var model
    let draft: MailDraft
    let selected: Bool
    @State private var hovered = false

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(alignment: .firstTextBaseline) {
                Text(verbatim: MailDraftWords.to(draft, names: model.names))
                    .font(.system(size: 14, weight: .semibold))
                    .lineLimit(1)
                Spacer(minLength: 6)
                Text(verbatim: MailDraftWords.time(draft))
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            Text(verbatim: draft.mail.subject.trimmed.isEmpty ? String(localized: "No subject") : draft.mail.subject)
                .font(.system(size: 13.5))
                .lineLimit(1)
            let words = draft.words
            if !words.isEmpty {
                Text(verbatim: words)
                    .font(.system(size: 12.5))
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
                    .lineSpacing(1.5)
            }
            HStack(spacing: 6) {
                if draft.sendAt != nil {
                    Pill(text: String(localized: "Scheduled"), tone: Brand.tint, symbol: "clock")
                } else {
                    Pill(text: String(localized: "Draft"), tone: .secondary, symbol: "doc")
                }
                if draft.mail.replyTo != nil {
                    Pill(text: String(localized: "Reply"), tone: .secondary, symbol: "arrowshape.turn.up.left")
                } else if draft.mail.forwarded != nil {
                    Pill(text: String(localized: "Forward"), tone: .secondary, symbol: "arrowshape.turn.up.right")
                }
                if !draft.files.isEmpty {
                    Image(systemName: "paperclip").font(.system(size: 11)).foregroundStyle(.secondary).accessibilityLabel("Has attachments")
                }
            }
            .padding(.top, 2)
        }
        .foregroundStyle(Brand.text)
        .padding(.leading, 24)
        .padding(.trailing, 8)
        .padding(.vertical, 9)
        .frame(maxWidth: .infinity, alignment: .leading)
        .rowHighlight(selected: selected, hovered: hovered)
        .contentShape(Rectangle())
        .onHover { hovered = $0 }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
    }
}

/// How a draft is worded in the list and on the page.
enum MailDraftWords {
    /// Who it is to: "To Priya Raman, Engineering", or that it is to nobody yet.
    static func to(_ draft: MailDraft, names: Names) -> String {
        let all = (draft.mail.to + draft.mail.cc + draft.mail.bcc).map { MailWriting.recipient($0, names: names).name }
        return all.isEmpty ? String(localized: "No recipients") : String(localized: "To \(all.joined(separator: ", "))")
    }

    /// When it is to be sent, or when it was last kept.
    static func time(_ draft: MailDraft, now: Date = .now) -> String {
        if let sendAt = draft.sendAt { return String(localized: "Sends \(MailWords.when(sendAt, now: now))") }
        return String(localized: "Saved \(MailWords.short(draft.savedAt, now: now))")
    }
}

/// The draft that is chosen, on the page: as it will be sent, and a way to go on with it.
struct MailDraftReader: View {
    @Environment(MailModel.self) private var model
    let draft: MailDraft
    let edit: () -> Void
    @AppStorage("textSize") private var textSize = 15.0

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                HStack(spacing: 10) {
                    Image(systemName: draft.sendAt == nil ? "doc" : "clock")
                        .foregroundStyle(Brand.tint)
                        .accessibilityHidden(true)
                    Text(verbatim: draft.sendAt.map { String(localized: "A draft, scheduled to send \(MailWords.when($0)).") } ?? String(localized: "A draft. It hasn’t been sent."))
                        .font(.system(size: 13.5, weight: .medium))
                    Spacer(minLength: 8)
                    Button("Edit", action: edit)
                }
                .padding(12)
                .card()
                Text(verbatim: draft.mail.subject.trimmed.isEmpty ? String(localized: "No subject") : draft.mail.subject)
                    .font(.system(size: 26, weight: .bold, design: .serif))
                    .textSelection(.enabled)
                    .accessibilityAddTraits(.isHeader)
                Text(verbatim: MailDraftWords.to(draft, names: model.names))
                    .font(.system(size: 13))
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
                let marks = MailComposeMarks.marks(of: draft.mail)
                if !marks.isEmpty {
                    HStack(spacing: 6) {
                        ForEach(marks, id: \.self) { Pill(text: $0, tone: .secondary) }
                    }
                }
                RichTextView(blocks: Block.blocks(of: draft.node), spacing: 12)
                    .font(.system(size: textSize))
                    .lineSpacing(4)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if !draft.files.isEmpty {
                    VStack(alignment: .leading, spacing: 6) {
                        ForEach(draft.files) { file in
                            FileRow(file: file, look: { model.file(file, .look) }, open: { model.file(file, .open) }, save: { model.file(file, .save) })
                        }
                    }
                }
            }
            .foregroundStyle(Brand.text)
            .frame(maxWidth: 680, alignment: .leading)
            .padding(.horizontal, 28)
            .padding(.vertical, 22)
            .frame(maxWidth: .infinity)
        }
        .background(Brand.paper.ignoresSafeArea())
    }
}
#endif
