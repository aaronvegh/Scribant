#if os(iOS)
import SwiftUI

/// A document's comments and suggestions, in the order of the words they are about, or its
/// versions: beside the page on the iPad, pushed over it on the iPhone.
struct PhoneDocumentPanel: View {
    let model: DocumentModel
    /// Beside the page, on the iPad, where the page's bar is the only one.
    let beside: Bool
    let nameVersion: () -> Void

    var body: some View {
        let versions = model.panel == .versions
        ScrollView {
            Group {
                if versions {
                    PhoneDocumentVersions(model: model, beside: beside, nameVersion: nameVersion)
                } else {
                    PhoneDocumentComments(model: model, beside: beside)
                }
            }
            .foregroundStyle(Brand.text)
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .scrollDismissesKeyboard(.interactively)
        .background(Brand.paper)
        .tint(Brand.tint)
        .modifier(PhonePanelBar(title: versions ? "Versions" : "Comments", detail: versions ? nil : commentCount, beside: beside))
    }

    /// How many comments are open, and suggestions wait.
    private var commentCount: String? {
        var threads = 0
        var suggestions = 0
        for item in model.items {
            switch item {
            case .thread(let thread, _): if !thread.resolved { threads += 1 }
            case .suggestion: suggestions += 1
            }
        }
        var parts: [String] = []
        if threads > 0 { parts.append(String(localized: "\(threads) open")) }
        if suggestions > 0 { parts.append(String(localized: "\(suggestions) suggestions")) }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }
}

/// A panel's bar, when it is pushed over the page on the iPhone. Beside the page, on the iPad,
/// the page's bar is the only one, and the panel names itself at its top.
private struct PhonePanelBar: ViewModifier {
    let title: LocalizedStringKey
    let detail: String?
    let beside: Bool

    func body(content: Content) -> some View {
        if beside {
            content
        } else {
            content
                .navigationTitle(title)
                .toolbarTitleDisplayMode(.inline)
                .toolbarVisibility(.hidden, for: .tabBar)
                .toolbar {
                    ToolbarItem(placement: .principal) {
                        VStack(spacing: 0) {
                            Text(title).font(.heading(18))
                            if let detail {
                                Text(verbatim: detail).font(.caption).foregroundStyle(.secondary)
                            }
                        }
                        .accessibilityElement(children: .combine)
                    }
                }
        }
    }
}

/// A panel's name at its top, beside the page.
private struct PhonePanelHeading: View {
    let title: LocalizedStringKey
    var detail: String?

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(title).font(.heading(22))
            if let detail {
                Text(verbatim: detail).font(.system(size: 14)).foregroundStyle(.secondary)
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }
}

/// A card in the panel: lit while it is the one chosen.
private struct PanelCard: ViewModifier {
    var lit = false

    func body(content: Content) -> some View {
        content
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(lit ? Brand.paper : Brand.paperShade, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .strokeBorder(lit ? Brand.tint.opacity(0.5) : Brand.line, lineWidth: lit ? 1.5 : 1)
            )
    }
}

// MARK: Comments

private struct PhoneDocumentComments: View {
    let model: DocumentModel
    let beside: Bool

    var body: some View {
        let items = model.items
        let resolved = model.resolvedCount
        VStack(alignment: .leading, spacing: 12) {
            if beside { PhonePanelHeading(title: "Comments") }
            if let draft = model.draft {
                PhoneDraftCard(model: model, draft: draft)
            }
            ForEach(items) { item in
                switch item {
                case .suggestion(let suggestion): PhoneSuggestionCard(model: model, suggestion: suggestion)
                case .thread(let thread, let orphaned): PhoneThreadCard(model: model, thread: thread, orphaned: orphaned)
                }
            }
            if items.isEmpty, model.draft == nil {
                Text(model.access == .view ? "No comments or suggestions." : "No comments or suggestions. Select some words and choose Comment.")
                    .font(.system(size: 15))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if resolved > 0 {
                Button(model.showResolved ? "Hide Resolved" : "Show \(resolved) Resolved") { model.showResolved.toggle() }
                    .font(.system(size: 15, weight: .medium))
                    .padding(.top, 4)
            }
        }
    }
}

/// The words a comment is about.
private struct PhoneQuote: View {
    let quote: String
    var gone = false

    var body: some View {
        Text(verbatim: "“\(quote)”")
            .font(.system(size: 15, design: .serif))
            .foregroundStyle(.secondary)
            .strikethrough(gone)
            .lineLimit(3)
            .multilineTextAlignment(.leading)
            .padding(.leading, 10)
            .overlay(alignment: .leading) { RoundedRectangle(cornerRadius: 1).fill(Brand.gold).frame(width: 3) }
    }
}

/// A comment being written on words just marked.
private struct PhoneDraftCard: View {
    let model: DocumentModel
    let draft: DocumentModel.Draft
    @State private var text = ""
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            PhoneQuote(quote: draft.quote)
            TextField("Comment", text: $text, axis: .vertical)
                .lineLimit(1...6)
                .focused($focused)
                .font(.system(size: 16))
                .padding(.horizontal, 12)
                .padding(.vertical, 9)
                .background(Brand.paperShade, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                .accessibilityLabel("Comment")
                .accessibilityIdentifier("doc-comment")
            HStack(spacing: 8) {
                Spacer()
                Button("Cancel", role: .cancel) { model.cancelDraft() }
                    .buttonStyle(.glass)
                Button("Comment") { model.post(text) }
                    .buttonStyle(.glassProminent)
                    .foregroundStyle(.white)
                    .tint(Brand.plum)
                    .disabled(text.trimmed.isEmpty)
                    .accessibilityIdentifier("doc-comment-post")
            }
        }
        .modifier(PanelCard(lit: true))
        .onAppear { focused = true }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Comment on “\(draft.quote)”")
    }
}

private struct PhoneSuggestionCard: View {
    let model: DocumentModel
    let suggestion: DocumentSuggestion

    var body: some View {
        let name = model.names.name(of: suggestion.by)
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Avatar(id: suggestion.by, name: name, size: 26)
                Text(verbatim: name).font(.system(size: 16, weight: .semibold)).lineLimit(1)
                Text("suggests").font(.system(size: 15)).foregroundStyle(.secondary)
            }
            Text(verbatim: DocumentWords.suggestion(suggestion))
                .font(.system(size: 16))
                .lineLimit(6)
                .fixedSize(horizontal: false, vertical: true)
            // Those who may edit accept and reject (decision 0108).
            if model.access == .edit {
                HStack(spacing: 8) {
                    Button("Accept", systemImage: "checkmark") { model.settle(suggestion, accept: true) }
                        .buttonStyle(.glassProminent)
                        .foregroundStyle(.white)
                        .tint(Brand.green)
                    Button("Reject", systemImage: "xmark") { model.settle(suggestion, accept: false) }
                        .buttonStyle(.glass)
                }
            }
        }
        .modifier(PanelCard())
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Suggestion by \(name)")
    }
}

private struct PhoneThreadCard: View {
    let model: DocumentModel
    let thread: DocumentThread
    let orphaned: Bool
    @State private var reply = ""

    var body: some View {
        let active = model.active == thread.id
        VStack(alignment: .leading, spacing: 10) {
            Button {
                model.active = active ? nil : thread.id
            } label: {
                PhoneQuote(quote: thread.words ?? thread.quote ?? "", gone: orphaned)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityHint(orphaned ? String(localized: "These words are no longer in the document") : String(localized: "Shows these words"))
            ForEach(thread.comments) { comment in
                PhoneCommentLine(model: model, comment: comment, deletable: active && model.access != .view && model.canDelete(comment))
            }
            if active, model.access != .view {
                HStack(spacing: 8) {
                    if !thread.resolved {
                        TextField("Reply…", text: $reply, axis: .vertical)
                            .lineLimit(1...4)
                            .padding(.horizontal, 12)
                            .padding(.vertical, 9)
                            .background(Brand.paperShade, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                            .accessibilityLabel("Reply")
                            .onSubmit(send)
                        if !reply.trimmed.isEmpty {
                            Button("Send", systemImage: "arrow.up", action: send)
                                .labelStyle(.iconOnly)
                                .buttonStyle(.glassProminent)
                                .foregroundStyle(.white)
                                .tint(Brand.plum)
                        }
                    } else {
                        Spacer()
                    }
                    Button(thread.resolved ? "Reopen" : "Resolve", systemImage: thread.resolved ? "arrow.uturn.backward" : "checkmark") {
                        model.resolve(thread, !thread.resolved)
                    }
                    .buttonStyle(.glass)
                }
                .font(.system(size: 16))
            }
        }
        .modifier(PanelCard(lit: active))
        .opacity(thread.resolved && !active ? 0.7 : 1)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Comment on “\(thread.words ?? thread.quote ?? "")”")
    }

    private func send() {
        guard !reply.trimmed.isEmpty else { return }
        model.reply(to: thread.id, reply)
        reply = ""
    }
}

private struct PhoneCommentLine: View {
    let model: DocumentModel
    let comment: DocumentComment
    let deletable: Bool

    var body: some View {
        let name = model.names.name(of: comment.author)
        HStack(alignment: .top, spacing: 10) {
            Avatar(id: comment.author, name: name, size: 30)
            VStack(alignment: .leading, spacing: 2) {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text(verbatim: name).font(.system(size: 15, weight: .semibold)).lineLimit(1)
                    Text(verbatim: MailWords.short(comment.at)).font(.system(size: 13)).foregroundStyle(.secondary)
                    Spacer(minLength: 0)
                    if deletable {
                        Button("Delete \(name)’s comment", systemImage: "trash") { model.delete(comment) }
                            .labelStyle(.iconOnly)
                            .font(.system(size: 14))
                            .foregroundStyle(.secondary)
                            .buttonStyle(.plain)
                    }
                }
                Text(verbatim: comment.text)
                    .font(.system(size: 16))
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

// MARK: Versions

/// The document's versions, kept as people edit: one is chosen to compare with now, and may
/// be named to find it again.
private struct PhoneDocumentVersions: View {
    let model: DocumentModel
    let beside: Bool
    let nameVersion: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if beside { PhonePanelHeading(title: "Versions").padding(.bottom, 8) }
            if let versions = model.versions {
                if versions.isEmpty {
                    note("The first version is kept shortly after the first change.")
                }
                ForEach(Array(versions.enumerated()), id: \.element.id) { index, version in
                    row(version, newest: index == 0)
                }
                if model.access == .edit, !versions.isEmpty {
                    Button("Name This Version…", systemImage: "tag", action: nameVersion)
                        .buttonStyle(.glass)
                        .padding(.top, 12)
                }
                if !versions.isEmpty {
                    note("Choose a version to see what has changed since.")
                        .padding(.top, 6)
                }
            } else {
                note("Versions show when you’re online.")
            }
        }
    }

    private func row(_ version: DocumentVersion, newest: Bool) -> some View {
        let chosen = model.comparing.map { $0.version == version.version } ?? newest
        let detail = DocumentWords.detail(of: version, newest: newest, names: model.names.name(of:))
        return Button {
            model.compare(version)
            // On the iPhone, the page is shown again with what changed.
            if !beside, model.comparing != nil { model.showComparison() }
        } label: {
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: DocumentWords.version(version, newest: newest))
                    .font(.system(size: 17, weight: .medium))
                    .lineLimit(1)
                if !detail.isEmpty {
                    Text(verbatim: detail)
                        .font(.system(size: 14))
                        .foregroundStyle(.secondary)
                        .lineLimit(2)
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Brand.tint.opacity(chosen ? 0.13 : 0), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }

    private func note(_ text: LocalizedStringKey) -> some View {
        Text(text)
            .font(.system(size: 14))
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
    }
}
#endif
