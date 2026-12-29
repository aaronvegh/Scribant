import SwiftUI

/// One of the fields mail is addressed in: who is chosen, as chips, and room to type the
/// next. What is typed is offered as people, groups and mailboxes of the org, or taken as an
/// email address outside it.
struct RecipientField: View {
    let title: LocalizedStringKey
    @Binding var chosen: [String]
    /// Everyone the mail is to already, in any field: nobody is offered twice.
    let taken: [String]
    let candidates: [MailRecipient]
    let names: Names
    /// Whether an email address outside the org can be typed: in mail, not in its settings.
    var outside = true
    /// The most that can be chosen.
    var most = MailWriting.mostRecipients
    /// What the empty field says can be typed, where its name is not beside it.
    var prompt: LocalizedStringKey?
    @State private var typed = ""
    /// The suggestions last offered: a completion says which of them it is.
    @State private var offered: [MailRecipient] = []
    @FocusState private var focused: Bool

    var body: some View {
        #if os(macOS)
        chips
        #else
        // The iPhone and iPad offer what is typed in a list under the field.
        VStack(alignment: .leading, spacing: 0) {
            chips
            if focused, !suggestions.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(suggestions.prefix(6)) { recipient in
                        Button {
                            add(recipient)
                            typed = ""
                        } label: {
                            HStack(spacing: 10) {
                                if recipient.kind == .person {
                                    Avatar(id: recipient.id, name: recipient.name, size: 28)
                                } else {
                                    Image(systemName: RecipientChip.symbol(of: recipient.kind))
                                        .frame(width: 28)
                                        .accessibilityHidden(true)
                                }
                                Text(verbatim: recipient.name)
                                    .font(.system(size: 16))
                                    .foregroundStyle(Brand.text)
                                Spacer(minLength: 0)
                            }
                            .padding(.vertical, 7)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.top, 6)
            }
        }
        #endif
    }

    private var chips: some View {
        FlowLayout(spacing: 6) {
            ForEach(chosen, id: \.self) { id in
                RecipientChip(recipient: MailWriting.recipient(id, names: names)) {
                    chosen.removeAll { $0 == id }
                }
            }
            TextField(title, text: $typed, prompt: chosen.isEmpty ? prompt.map { Text($0) } ?? Text(verbatim: "") : Text(verbatim: ""))
                .textFieldStyle(.plain)
                .labelsHidden()
                .accessibilityLabel(title)
                .font(.system(size: .mail(13.5)))
                .focused($focused)
                .frame(minWidth: 140)
                .layoutValue(key: FlowLayout.Fills.self, value: true)
                #if os(macOS)
                .textInputSuggestions {
                    ForEach(Array(suggestions.enumerated()), id: \.element.id) { index, recipient in
                        Label(recipient.name, systemImage: RecipientChip.symbol(of: recipient.kind))
                            .textInputCompletion(MailWriting.completion(of: recipient, at: index))
                    }
                }
                #else
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .keyboardType(.emailAddress)
                #endif
                .onChange(of: typed) { changed() }
                .onSubmit { take(typed) }
                .onChange(of: focused) {
                    // Leaving the field with an address typed whole takes it.
                    if !focused, outside, MailWriting.looksLikeAddress(typed.trimmed.lowercased()) { take(typed) }
                }
                // Backspace in an empty field takes the last one off.
                .onKeyPress(.delete) {
                    guard typed.isEmpty, !chosen.isEmpty else { return .ignored }
                    chosen.removeLast()
                    return .handled
                }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
        .onTapGesture { focused = true }
    }

    private var suggestions: [MailRecipient] {
        chosen.count < most ? MailWriting.suggestions(for: typed, among: candidates, chosen: taken, outside: outside) : []
    }

    private func changed() {
        // A suggestion was chosen: the field holds its completion.
        if let index = MailWriting.completed(typed) {
            if offered.indices.contains(index) { add(offered[index]) }
            typed = ""
            return
        }
        let (recipients, rest) = MailWriting.taken(from: typed, among: candidates, chosen: taken, outside: outside)
        recipients.forEach(add)
        if rest != typed { typed = rest }
        offered = suggestions
    }

    /// Return takes what is typed: the first suggestion, as the list shows it.
    private func take(_ text: String) {
        guard !text.trimmed.isEmpty else { return }
        if let recipient = MailWriting.whole(text, among: candidates, chosen: taken, outside: outside) ?? suggestions.first {
            add(recipient)
            typed = ""
        }
    }

    private func add(_ recipient: MailRecipient) {
        guard !taken.contains(recipient.id), chosen.count < most else { return }
        chosen.append(recipient.id)
    }
}

/// Someone mail is to: a person, a group, a mailbox, or an address outside.
struct RecipientChip: View {
    let recipient: MailRecipient
    var remove: (() -> Void)?
    @State private var hovered = false

    static func symbol(of kind: MailRecipient.Kind) -> String {
        switch kind {
        case .person: "person.fill"
        case .group: "person.2.fill"
        case .mailbox: "tray.fill"
        case .outside: "globe"
        }
    }

    private var outside: Bool { recipient.kind == .outside }

    #if os(iOS)
    private static let touch = true
    #else
    private static let touch = false
    #endif

    var body: some View {
        let orange = Color.orange
        HStack(spacing: 5) {
            if recipient.kind == .person {
                Avatar(id: recipient.id, name: recipient.name, size: .mail(16))
            } else {
                Image(systemName: Self.symbol(of: recipient.kind))
                    .font(.system(size: 10, weight: .semibold))
                    .accessibilityHidden(true)
            }
            Text(verbatim: recipient.name)
                .font(.system(size: .mail(13), weight: .medium))
                .lineLimit(1)
            // Taken off with the pointer over it on the Mac; on the iPhone and iPad always.
            if let remove, hovered || Self.touch {
                Button(action: remove) {
                    Image(systemName: "xmark")
                        .font(.system(size: .mail(8.5), weight: .bold))
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Remove \(recipient.name)")
            }
        }
        .padding(.leading, recipient.kind == .person ? 3 : 8)
        .padding(.trailing, 9)
        .padding(.vertical, 3)
        .foregroundStyle(outside ? orange : Brand.text)
        .background(outside ? orange.opacity(0.14) : Brand.paperShade, in: Capsule())
        .overlay(Capsule().strokeBorder(outside ? orange.opacity(0.4) : Brand.line))
        .onHover { hovered = $0 }
        .contextMenu {
            if let remove { Button("Remove", action: remove) }
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel(outside ? Text("\(recipient.name), outside your team") : Text(verbatim: recipient.name))
        .accessibilityAction(named: "Remove") { remove?() }
    }
}
