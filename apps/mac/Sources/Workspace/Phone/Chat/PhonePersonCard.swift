#if os(iOS)
import SwiftUI

/// A person's card (mocked in spikes/6-native-mac/iOS, approved by Aaron on 2026-12-22): who
/// they are, whether they are here now, and the ways to reach them. It opens from a mention of
/// them, or from their picture beside a message: a short sheet on the iPhone, and a popover
/// where there is room.
struct PhonePersonCard: View {
    @Environment(\.dismiss) private var dismiss
    let model: ChatModel
    let person: String
    /// What Message, Mail and Settings do, once the card has gone.
    let reach: PersonReach
    /// What was chosen: done when the card has gone, since what it opens may be a sheet too.
    @State private var chosen: (() -> Void)?

    var body: some View {
        if let card = model.card(of: person) {
            VStack(spacing: 0) {
                Avatar(id: card.id, name: card.name, size: 76)
                    .padding(.top, 26)
                Text(verbatim: card.name)
                    .font(.heading(24))
                    .multilineTextAlignment(.center)
                    .padding(.top, 12)
                if let standing = card.standing {
                    PersonStanding(standing: standing, orgName: model.orgName)
                        .font(.subheadline)
                        .padding(.top, 4)
                }
                buttons(card)
                    .controlSize(.large)
                    .padding(.top, 18)
            }
            .padding(.bottom, 24)
            .padding(.horizontal, 24)
            .frame(maxWidth: .infinity)
            .frame(minWidth: 300)
            .foregroundStyle(Brand.text)
            .onAppear { model.watchPeople() }
            .onDisappear {
                model.stopPeople()
                chosen?()
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("person card")
        }
    }

    @ViewBuilder
    private func buttons(_ card: ChatRules.PersonCard) -> some View {
        if card.standing == .me {
            Button("Settings", systemImage: "gearshape") { choose(reach.settings) }
                .buttonStyle(.glass)
        } else if card.reachable {
            HStack(spacing: 10) {
                Button("Message", systemImage: "bubble.left.and.bubble.right.fill") { choose { reach.message(card.id) } }
                    .buttonStyle(.glassProminent)
                    .foregroundStyle(.white)
                    .tint(Brand.plum)
                Button("Mail", systemImage: "envelope") { choose { reach.mail(card.id) } }
                    .buttonStyle(.glass)
            }
        }
    }

    private func choose(_ action: @escaping () -> Void) {
        chosen = action
        dismiss()
    }
}

/// What a person's card can do.
struct PersonReach {
    var message: (String) -> Void = { _ in }
    var mail: (String) -> Void = { _ in }
    var settings: () -> Void = {}
}

/// Opens a person's card from a message: from the picture beside it (`pictured`), or from a
/// mention in its words.
struct PhoneShowsPersonCard: ViewModifier {
    @Environment(ChatModel.self) private var model
    @Environment(Org.self) private var org
    @Environment(PhoneApps.self) private var apps
    @Environment(\.mailWriter) private var writer
    @Binding var person: PersonRef?
    /// Where the picture is in the row, when the card opens from it.
    let picture: CGRect?
    @State private var height: CGFloat = 300

    func body(content: Content) -> some View {
        content.popover(item: $person, attachmentAnchor: picture.map { .rect(.rect($0)) } ?? .rect(.bounds), arrowEdge: picture == nil ? .bottom : .leading) { person in
            PhonePersonCard(model: model, person: person.id, reach: reach)
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { height = $0 }
                .presentationDetents([.height(height)])
                .presentationDragIndicator(.visible)
        }
    }

    private var reach: PersonReach {
        PersonReach(
            message: { model.converse(with: [$0]) },
            // Written over Chat, which is still there once it is sent.
            mail: { person in
                Task {
                    await org.start(.mail)
                    writer.new(to: [person])
                }
            },
            settings: { apps.settings = true }
        )
    }
}
#endif
