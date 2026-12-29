#if os(macOS)
import SwiftUI

/// Beside a document's page: its comments and suggestions, in the order of the words they
/// are about, or its versions (decision 0178).
struct DocumentPanel: View {
    let model: DocumentModel
    let nameVersion: () -> Void

    var body: some View {
        ScrollView {
            Group {
                if model.panel == .versions {
                    DocumentVersions(model: model, nameVersion: nameVersion)
                } else {
                    DocumentComments(model: model)
                }
            }
            .foregroundStyle(Brand.text)
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .background(Brand.paperShade.opacity(0.6))
    }
}

private func heading(_ text: LocalizedStringKey) -> some View {
    Text(text)
        .textCase(.uppercase)
        .font(.system(size: 11, weight: .semibold))
        .tracking(0.7)
        .foregroundStyle(.secondary)
        .accessibilityAddTraits(.isHeader)
}

// MARK: Comments

private struct DocumentComments: View {
    let model: DocumentModel

    var body: some View {
        let items = model.items
        let resolved = model.resolvedCount
        VStack(alignment: .leading, spacing: 10) {
            heading("Comments")
            if let draft = model.draft {
                DocumentDraftCard(model: model, draft: draft)
            }
            ForEach(items) { item in
                switch item {
                case .suggestion(let suggestion): DocumentSuggestionCard(model: model, suggestion: suggestion)
                case .thread(let thread, let orphaned): DocumentThreadCard(model: model, thread: thread, orphaned: orphaned)
                }
            }
            if items.isEmpty, model.draft == nil {
                Text(model.access == .view ? "No comments or suggestions." : "No comments or suggestions. Select some words and choose Comment.")
                    .font(.system(size: 12.5))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if resolved > 0 {
                Button(model.showResolved ? "Hide Resolved" : "Show \(resolved) Resolved") { model.showResolved.toggle() }
                    .buttonStyle(.link)
                    .font(.system(size: 12))
            }
        }
    }
}

/// The words a comment is about.
private struct DocumentQuote: View {
    let quote: String
    var gone = false

    var body: some View {
        Text(verbatim: "“\(quote)”")
            .font(.system(size: 12, design: .serif))
            .foregroundStyle(.secondary)
            .strikethrough(gone)
            .lineLimit(3)
            .multilineTextAlignment(.leading)
            .padding(.leading, 8)
            .overlay(alignment: .leading) { RoundedRectangle(cornerRadius: 1).fill(Brand.gold).frame(width: 2) }
    }
}

/// A comment being written on words just marked.
private struct DocumentDraftCard: View {
    let model: DocumentModel
    let draft: DocumentModel.Draft
    @State private var text = ""
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            DocumentQuote(quote: draft.quote)
            TextField("Comment", text: $text, axis: .vertical)
                .textFieldStyle(.roundedBorder)
                .lineLimit(1...6)
                .focused($focused)
                .accessibilityLabel("Comment")
                .onSubmit(post)
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { model.cancelDraft() }
                Button("Comment", action: post)
                    .buttonStyle(.borderedProminent)
                    .tint(Brand.plum)
                    .disabled(text.trimmed.isEmpty)
            }
            .controlSize(.small)
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Brand.paper, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Brand.tint.opacity(0.5)))
        .onAppear { focused = true }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Comment on “\(draft.quote)”")
    }

    private func post() {
        model.post(text)
    }
}

private struct DocumentSuggestionCard: View {
    let model: DocumentModel
    let suggestion: DocumentSuggestion

    var body: some View {
        let name = model.names.name(of: suggestion.by)
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                Avatar(id: suggestion.by, name: name, size: 18)
                Text(verbatim: name).font(.system(size: 12.5, weight: .semibold)).lineLimit(1)
                Text("suggests").font(.system(size: 12)).foregroundStyle(.secondary)
            }
            Text(verbatim: DocumentWords.suggestion(suggestion))
                .font(.system(size: 12.5))
                .lineLimit(6)
                .fixedSize(horizontal: false, vertical: true)
            // Those who may edit accept and reject (decision 0108).
            if model.access == .edit {
                HStack {
                    Button("Accept") { model.settle(suggestion, accept: true) }
                    Button("Reject") { model.settle(suggestion, accept: false) }
                }
                .controlSize(.small)
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Suggestion by \(name)")
    }
}

private struct DocumentThreadCard: View {
    let model: DocumentModel
    let thread: DocumentThread
    let orphaned: Bool
    @State private var reply = ""

    var body: some View {
        let active = model.active == thread.id
        VStack(alignment: .leading, spacing: 7) {
            Button {
                model.active = active ? nil : thread.id
            } label: {
                DocumentQuote(quote: thread.words ?? thread.quote ?? "", gone: orphaned)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help(orphaned ? "These words are no longer in the document" : "Show these words")
            ForEach(thread.comments) { comment in
                DocumentCommentLine(model: model, comment: comment, deletable: active && model.access != .view && model.canDelete(comment))
            }
            if active, model.access != .view {
                HStack {
                    if !thread.resolved {
                        TextField("Reply…", text: $reply)
                            .textFieldStyle(.roundedBorder)
                            .accessibilityLabel("Reply")
                            .onSubmit(send)
                    } else {
                        Spacer()
                    }
                    Button(thread.resolved ? "Reopen" : "Resolve") { model.resolve(thread, !thread.resolved) }
                }
                .controlSize(.small)
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(active ? Brand.paper : Brand.paperShade, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(active ? Brand.tint.opacity(0.5) : Brand.line))
        .opacity(thread.resolved && !active ? 0.7 : 1)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Comment on “\(thread.words ?? thread.quote ?? "")”")
    }

    private func send() {
        model.reply(to: thread.id, reply)
        reply = ""
    }
}

private struct DocumentCommentLine: View {
    let model: DocumentModel
    let comment: DocumentComment
    let deletable: Bool

    var body: some View {
        let name = model.names.name(of: comment.author)
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 6) {
                Avatar(id: comment.author, name: name, size: 18)
                Text(verbatim: name).font(.system(size: 12.5, weight: .semibold)).lineLimit(1)
                Text(verbatim: MailWords.short(comment.at)).font(.system(size: 11)).foregroundStyle(.secondary)
                Spacer(minLength: 0)
                if deletable {
                    Button {
                        model.delete(comment)
                    } label: {
                        Image(systemName: "trash").font(.system(size: 10.5)).foregroundStyle(.secondary)
                    }
                    .buttonStyle(.plain)
                    .help("Delete \(name)’s comment")
                    .accessibilityLabel("Delete \(name)’s comment")
                }
            }
            Text(verbatim: comment.text)
                .font(.system(size: 12.5))
                .lineSpacing(2)
                .fixedSize(horizontal: false, vertical: true)
                .textSelection(.enabled)
        }
    }
}

// MARK: Versions

private struct DocumentVersions: View {
    let model: DocumentModel
    let nameVersion: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            heading("Versions").padding(.bottom, 4)
            if let versions = model.versions {
                if versions.isEmpty {
                    note("The first version is kept shortly after the first change.")
                }
                ForEach(Array(versions.enumerated()), id: \.element.id) { index, version in
                    let newest = index == 0
                    let chosen = model.comparing.map { $0.version == version.version } ?? newest
                    let detail = DocumentWords.detail(of: version, newest: newest, names: model.names.name(of:))
                    Button {
                        model.compare(version)
                    } label: {
                        VStack(alignment: .leading, spacing: 1) {
                            Text(verbatim: DocumentWords.version(version, newest: newest)).font(.system(size: 13, weight: .medium)).lineLimit(1)
                            if !detail.isEmpty {
                                Text(verbatim: detail).font(.system(size: 11.5)).foregroundStyle(.secondary).lineLimit(2)
                            }
                        }
                        .padding(.horizontal, 8)
                        .padding(.vertical, 6)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .rowHighlight(selected: chosen, hovered: false)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(chosen ? .isSelected : [])
                }
                if model.access == .edit, !versions.isEmpty {
                    Button("Name This Version…", action: nameVersion)
                        .controlSize(.small)
                        .padding(.top, 8)
                }
            } else {
                note("Versions show when you’re online.")
            }
        }
    }

    private func note(_ text: LocalizedStringKey) -> some View {
        Text(text)
            .font(.system(size: 12.5))
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
    }
}
#endif
