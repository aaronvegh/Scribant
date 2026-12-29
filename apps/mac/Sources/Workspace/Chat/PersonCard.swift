#if os(macOS)
import SwiftUI

/// A person's card (mocked in spikes/6-native-mac, approved by Aaron on 2026-12-22): who they
/// are, whether they are here now, and the ways to reach them. It opens in a popover from a
/// mention of them, or from their picture beside a message.
struct PersonCardView: View {
    @Environment(\.openSettings) private var openSettings
    @Environment(\.dismiss) private var dismiss
    let model: ChatModel
    let person: String
    /// Begins mail to them, in a window of its own.
    let mail: (String) -> Void

    var body: some View {
        if let card = model.card(of: person) {
            VStack(spacing: 0) {
                Avatar(id: card.id, name: card.name, size: 64)
                    .padding(.top, 20)
                Text(verbatim: card.name)
                    .font(.system(size: 20, weight: .bold, design: .serif))
                    .multilineTextAlignment(.center)
                    .padding(.top, 10)
                if let standing = card.standing {
                    PersonStanding(standing: standing, orgName: model.orgName)
                        .font(.system(size: 12.5))
                        .padding(.top, 3)
                }
                buttons(card)
                    .controlSize(.large)
                    .padding(.top, 14)
            }
            .padding(.horizontal, 20)
            .padding(.bottom, 18)
            .frame(minWidth: 260)
            .foregroundStyle(Brand.text)
            .onAppear { model.watchPeople() }
            .onDisappear { model.stopPeople() }
            .accessibilityElement(children: .contain)
            .accessibilityLabel(Text(verbatim: card.name))
        }
    }

    @ViewBuilder
    private func buttons(_ card: ChatRules.PersonCard) -> some View {
        if card.standing == .me {
            Button("Settings", systemImage: "gearshape") {
                dismiss()
                openSettings()
            }
        } else if card.reachable {
            HStack(spacing: 8) {
                Button("Message", systemImage: "bubble.left.and.bubble.right.fill") {
                    dismiss()
                    model.converse(with: [card.id])
                }
                .buttonStyle(.borderedProminent)
                .tint(Brand.plum)
                Button("Mail", systemImage: "envelope") {
                    dismiss()
                    mail(card.id)
                }
            }
        }
    }
}

/// Opens a person's card in a popover from the view it is on.
struct ShowsPersonCard: ViewModifier {
    @Environment(ChatModel.self) private var model
    @Environment(Org.self) private var org
    @Environment(\.openWindow) private var openWindow
    @Binding var person: PersonRef?
    let edge: Edge

    func body(content: Content) -> some View {
        content.popover(item: $person, arrowEdge: edge) { person in
            PersonCardView(model: model, person: person.id) { person in
                Task {
                    await org.start(.mail)
                    MailWriter(model: org.mail, openWindow: openWindow).new(to: [person])
                }
            }
        }
    }
}
#endif
