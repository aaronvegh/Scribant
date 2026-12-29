#if os(iOS)
import SwiftUI
import UIKit

/// The field a message is written in: plain words, with the names after an "@" drawn as a
/// mention is in a message, as they are typed (Aaron, 2026-12-22). The Mac's `WritingField`
/// does the same. It grows with what is written, to six lines, and scrolls after that.
struct PhoneWritingField: UIViewRepresentable {
    @Binding var text: String
    /// What is selected, as the field says it, in the text's UTF-16 units: the caret, when it
    /// is empty.
    @Binding var selection: NSRange?
    /// Where the selection is to be put: done once for each turn, and not held there, since
    /// the field's own selection moves with every tap and key.
    let placing: Placing?
    @Binding var focused: Bool
    /// The names a mention can be of, to draw those written as mentions.
    let names: [String]
    /// What says what the field is for, to someone who cannot see its prompt.
    let prompt: String
    let identifier: String
    @Environment(\.colorScheme) private var scheme
    @Environment(\.dynamicTypeSize) private var typeSize

    static let lines = 6

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> UITextView {
        let view = UITextView()
        view.backgroundColor = .clear
        view.textContainerInset = .zero
        view.textContainer.lineFragmentPadding = 0
        view.isScrollEnabled = false
        view.adjustsFontForContentSizeCategory = false
        view.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        view.accessibilityIdentifier = identifier
        view.text = text
        context.coordinator.restyle(view)
        context.coordinator.placed = placing?.turn
        // Only now: what the view says of itself while it is made is not the person's doing.
        view.delegate = context.coordinator
        return view
    }

    func updateUIView(_ view: UITextView, context: Context) {
        let coordinator = context.coordinator
        coordinator.field = self
        coordinator.applying = true
        defer { coordinator.applying = false }
        view.accessibilityLabel = prompt
        let look = Look(scheme: scheme, typeSize: typeSize, names: names)
        var moved = false
        if view.text != text {
            // Words from elsewhere: a draft read, what was sent cleared, a name chosen.
            view.text = text
            coordinator.restyle(view)
            coordinator.look = look
            view.invalidateIntrinsicContentSize()
            moved = true
        } else if coordinator.look != look {
            coordinator.restyle(view)
            coordinator.look = look
            view.invalidateIntrinsicContentSize()
        }
        if let placing, coordinator.placed != placing.turn {
            coordinator.placed = placing.turn
            if NSMaxRange(placing.range) <= (view.text as NSString).length {
                view.selectedRange = placing.range
                moved = true
            }
        }
        if moved, selection != view.selectedRange {
            // The view moved its selection without the person: said once this update is done.
            let now = view.selectedRange
            DispatchQueue.main.async { coordinator.field.selection = now }
        }
        if focused, !view.isFirstResponder {
            // Once the field is in its window: it cannot take the keyboard before.
            DispatchQueue.main.async { [weak view] in
                guard let view, !view.isFirstResponder else { return }
                if !view.becomeFirstResponder() { coordinator.field.focused = false }
            }
        } else if !focused, view.isFirstResponder {
            view.resignFirstResponder()
        }
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView view: UITextView, context: Context) -> CGSize? {
        guard let width = proposal.width, width.isFinite, width > 0 else { return nil }
        let line = Coordinator.font(of: view).lineHeight
        let most = (line * CGFloat(Self.lines)).rounded(.up)
        let wanted = view.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height
        let scrolls = wanted > most
        if view.isScrollEnabled != scrolls { view.isScrollEnabled = scrolls }
        return CGSize(width: width, height: max(line.rounded(.up), min(wanted, most)))
    }

    /// A selection asked for: `turn` tells one asking from the next.
    struct Placing: Equatable {
        let range: NSRange
        let turn: Int
    }

    /// What the styling depends on, besides the words.
    struct Look: Equatable {
        let scheme: ColorScheme
        let typeSize: DynamicTypeSize
        let names: [String]
    }

    final class Coordinator: NSObject, UITextViewDelegate {
        var field: PhoneWritingField
        /// The view is being made to match the field: what it says of itself meanwhile is not
        /// the person's doing.
        var applying = false
        var look: Look?
        /// The turn of the selection last put where it was asked.
        var placed: Int?

        init(_ field: PhoneWritingField) {
            self.field = field
        }

        static func font(of view: UITextView) -> UIFont {
            .preferredFont(forTextStyle: .body, compatibleWith: view.traitCollection)
        }

        /// Shows the words in the field's font, and the names after an "@" as a mention shows.
        func restyle(_ view: UITextView) {
            // Not while a word is being composed, as with a Japanese keyboard: its marks are
            // the keyboard's.
            guard view.markedTextRange == nil else { return }
            let font = Self.font(of: view)
            let plain: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: UIColor(Brand.text)]
            let mention: [NSAttributedString.Key: Any] = [.font: UIFont.systemFont(ofSize: font.pointSize, weight: .semibold), .foregroundColor: UIColor(Brand.tint)]
            let text = view.text ?? ""
            let storage = view.textStorage
            storage.beginEditing()
            storage.setAttributes(plain, range: NSRange(location: 0, length: storage.length))
            for range in ChatRules.mentionRanges(in: text, names: field.names) {
                storage.addAttributes(mention, range: NSRange(range, in: text))
            }
            storage.endEditing()
            view.typingAttributes = plain
        }

        func textViewDidChange(_ view: UITextView) {
            guard !applying else { return }
            restyle(view)
            if field.text != view.text { field.text = view.text }
            view.invalidateIntrinsicContentSize()
        }

        func textViewDidChangeSelection(_ view: UITextView) {
            guard !applying else { return }
            if field.selection != view.selectedRange { field.selection = view.selectedRange }
        }

        func textViewDidBeginEditing(_ view: UITextView) {
            if !field.focused { field.focused = true }
        }

        func textViewDidEndEditing(_ view: UITextView) {
            if field.focused { field.focused = false }
        }
    }
}
#endif
