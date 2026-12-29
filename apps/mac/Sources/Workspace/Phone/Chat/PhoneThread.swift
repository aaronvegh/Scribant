#if os(iOS)
import SwiftUI

/// A thread: the message replied to, a rule with the count, and the replies, on a cooler paper
/// than the conversation's. On the iPhone it is pushed over the conversation; on the iPad it is
/// beside it, in the inspector, where it draws its own top in the sidebar's colour.
struct PhoneThread: View {
    @Environment(ChatModel.self) private var model
    /// In the iPad's inspector, beside the conversation.
    let beside: Bool

    private var channel: String? {
        model.openedEntry.flatMap { $0.isDirect ? nil : model.title(of: $0) }
    }

    private var place: String {
        guard let entry = model.openedEntry else { return "" }
        return entry.isDirect ? model.title(of: entry) : "#" + model.title(of: entry)
    }

    /// The messages whose changes are made in this thread's composer: its replies, and the
    /// message replied to when the conversation is not beside it.
    private var edits: Set<String> {
        Set(model.thread.map(\.id).filter { beside ? $0 != model.threadRoot : true })
    }

    var body: some View {
        ScrollView {
            // Not lazy, as a conversation's messages are not: it settles exactly at its end.
            VStack(alignment: .leading, spacing: 0) {
                ForEach(model.thread) { item in
                    PhoneMessageRow(item: item, inThread: true)
                    if item.id == model.threadRoot, model.thread.count > 1 {
                        PhoneRuled {
                            Text(model.thread.count == 2 ? "1 reply" : "\(model.thread.count - 1) replies")
                                .font(.footnote.weight(.semibold))
                                .foregroundStyle(.secondary)
                        }
                        .padding(.top, 14)
                    }
                }
                if model.thread.isEmpty {
                    ProgressView().frame(maxWidth: .infinity).padding(.top, 40)
                }
            }
            .frame(maxWidth: 720, alignment: .leading)
            .padding(.bottom, 8)
            .frame(maxWidth: .infinity)
        }
        .defaultScrollAnchor(.bottom)
        .modifier(PutsKeyboardAway())
        // A thread is on a cooler paper than its conversation, so the two read apart side by side.
        .background(Brand.threadPaper.ignoresSafeArea())
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if let root = model.threadRoot {
                PhoneComposer(prompt: String(localized: "Reply…"), target: root, channel: channel, edits: edits, identifier: "reply")
                    .frame(maxWidth: 720 + 24)
                    .frame(maxWidth: .infinity)
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) {
            if beside { PhoneThreadTop(place: place) { model.closeThread() } }
        }
        .navigationTitle("Thread")
        .toolbarTitleDisplayMode(.inline)
        .toolbarVisibility(.hidden, for: .tabBar)
        .toolbar {
            if !beside {
                ToolbarItem(placement: .principal) {
                    PhoneHeading(title: String(localized: "Thread"), subtitle: place)
                }
            }
        }
    }
}

/// The thread's own top in the iPad's inspector, which has no bar: in the sidebar's colour,
/// as a panel of its own.
private struct PhoneThreadTop: View {
    @OrgSidebarColour private var colour
    let place: String
    let close: () -> Void

    var body: some View {
        HStack(spacing: 14) {
            VStack(alignment: .leading, spacing: 1) {
                Text("Thread").font(.heading(19)).accessibilityAddTraits(.isHeader)
                Text(verbatim: place).font(.footnote).opacity(0.7).lineLimit(1)
            }
            Spacer()
            Button("Close Thread", systemImage: "xmark", action: close)
                .labelStyle(.iconOnly)
                .font(.body.weight(.semibold))
        }
        .foregroundStyle(Brand.cream)
        .tint(Brand.cream)
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .background(colour.fill.ignoresSafeArea(edges: .top))
    }
}
#endif
