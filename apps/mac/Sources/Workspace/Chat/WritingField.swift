#if os(macOS)
import AppKit
#else
import UIKit
#endif
import SwiftUI

/// The names an "@" being typed could mean, offered above what is being written: chosen with
/// the arrow keys and Return or Tab, or with a click.
@Observable
final class MentionChoices {
    private(set) var offered: [ChatRules.Mention] = []
    /// The one Return would choose.
    var chosen = 0
    /// Puts a name where the "@" and what follows it are.
    @ObservationIgnored var pick: (ChatRules.Mention) -> Void = { _ in }

    func offer(_ mentions: [ChatRules.Mention]) {
        guard mentions.map(\.id) != offered.map(\.id) else { return }
        offered = mentions
        chosen = 0
    }

    func move(by step: Int) {
        guard !offered.isEmpty else { return }
        chosen = (chosen + step + offered.count) % offered.count
    }
}

#if os(macOS)
/// Where a message is typed. Return sends it, and Shift-Return or Option-Return begins a new
/// line, unless Return begins lines in it, as in an issue's words; while names are offered,
/// Return or Tab chooses one and Escape puts them away. A name
/// after an "@" shows as it will in the message sent, and files dropped or pasted are attached.
struct WritingField: NSViewRepresentable {
    @Binding var text: String
    /// What it is, to VoiceOver.
    let label: String
    let size: Double
    /// The most lines it grows to before it scrolls.
    var lines = 10
    /// The names a mention can be of, to show those written as mentions.
    let names: [String]
    /// Whom the "@" before the caret could mean, from the words up to it.
    let mentions: (String) -> [ChatRules.Mention]
    let choices: MentionChoices
    /// Changes when the field should take the keyboard: where it writes to, say.
    var focus: String?
    let submit: () -> Void
    var escape: (() -> Void)?
    var attach: (([URL]) -> Void)?
    /// Return begins a line, and what is written is sent some other way, as with ⌘Return.
    var returnBeginsLine = false
    /// It takes all the height it is offered, as a window's main text does.
    var fills = false

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> WritingScroll {
        let view = TypingView(usingTextLayoutManager: false)
        view.coordinator = context.coordinator
        view.delegate = context.coordinator
        view.isRichText = false
        view.importsGraphics = false
        view.allowsUndo = true
        view.drawsBackground = false
        view.textContainerInset = .zero
        view.textContainer?.lineFragmentPadding = 0
        view.textContainer?.widthTracksTextView = true
        view.isVerticallyResizable = true
        view.isHorizontallyResizable = false
        view.minSize = .zero
        view.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude)
        view.autoresizingMask = [.width]
        view.isContinuousSpellCheckingEnabled = true
        // As the person has set them for every app.
        view.isAutomaticQuoteSubstitutionEnabled = NSSpellChecker.isAutomaticQuoteSubstitutionEnabled
        view.isAutomaticDashSubstitutionEnabled = NSSpellChecker.isAutomaticDashSubstitutionEnabled
        view.isAutomaticTextReplacementEnabled = NSSpellChecker.isAutomaticTextReplacementEnabled
        view.isAutomaticSpellingCorrectionEnabled = NSSpellChecker.isAutomaticSpellingCorrectionEnabled
        view.setAccessibilityLabel(label)
        view.string = text

        let scroll = WritingScroll()
        scroll.documentView = view
        scroll.drawsBackground = false
        scroll.borderType = .noBorder
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.verticalScrollElasticity = .none

        let coordinator = context.coordinator
        coordinator.view = view
        coordinator.size = size
        choices.pick = { [weak coordinator] in coordinator?.pick($0) }
        coordinator.restyle()
        return scroll
    }

    func updateNSView(_ scroll: WritingScroll, context: Context) {
        let coordinator = context.coordinator
        coordinator.field = self
        guard let view = coordinator.view else { return }
        view.setAccessibilityLabel(label)
        var changed = false
        if view.string != text, !view.hasMarkedText() {
            view.string = text
            changed = true
        }
        if coordinator.size != size || coordinator.names != names {
            coordinator.size = size
            changed = true
        }
        if changed {
            coordinator.restyle()
            // Not while the view is being drawn: what is offered is the view's state.
            DispatchQueue.main.async { coordinator.offer() }
        }
        if coordinator.focused != focus {
            coordinator.focused = focus
            view.wantsFocus = true
            if let window = view.window {
                window.makeFirstResponder(view)
                view.wantsFocus = false
            }
        }
    }

    func sizeThatFits(_ proposal: ProposedViewSize, nsView: WritingScroll, context: Context) -> CGSize? {
        // Measured apart from the view, which is not changed while it is laid out.
        let width = max(proposal.width ?? 320, 40)
        let font = NSFont.systemFont(ofSize: size)
        var words = context.coordinator.view?.textStorage.map { NSAttributedString(attributedString: $0) } ?? NSAttributedString()
        // A last line begun shows as a line.
        if words.length == 0 || words.string.hasSuffix("\n") {
            let more = NSMutableAttributedString(attributedString: words)
            more.append(NSAttributedString(string: "x", attributes: [.font: font]))
            words = more
        }
        let used = words.boundingRect(with: NSSize(width: width, height: .greatestFiniteMagnitude), options: [.usesLineFragmentOrigin, .usesFontLeading]).height
        let line = NSLayoutManager().defaultLineHeight(for: font)
        if fills, let offered = proposal.height, offered.isFinite { return CGSize(width: width, height: max(offered, line)) }
        return CGSize(width: width, height: ceil(min(max(used, line), line * CGFloat(lines))))
    }

    static func dismantleNSView(_ scroll: WritingScroll, coordinator: Coordinator) {
        coordinator.field.choices.offer([])
    }

    final class Coordinator: NSObject, NSTextViewDelegate {
        var field: WritingField
        weak var view: TypingView?
        var size = 0.0
        var names: [String] = []
        var focused: String?
        /// Where the "@" is whose names were put away with Escape, until it is typed again.
        private var dismissed: Int?

        init(_ field: WritingField) {
            self.field = field
        }

        func textDidChange(_ notification: Notification) {
            guard let view else { return }
            if !view.hasMarkedText() { restyle() }
            if field.text != view.string { field.text = view.string }
            offer()
        }

        func textViewDidChangeSelection(_ notification: Notification) {
            offer()
        }

        /// The words up to the caret, when nothing is selected or being composed.
        private var beforeCaret: String? {
            guard let view, !view.hasMarkedText() else { return nil }
            let selection = view.selectedRange()
            guard selection.length == 0 else { return nil }
            return (view.string as NSString).substring(to: selection.location)
        }

        /// Offers whom the "@" before the caret could mean.
        func offer() {
            guard let before = beforeCaret, let begun = ChatRules.mentionBegun(in: before) else {
                dismissed = nil
                field.choices.offer([])
                return
            }
            let at = NSRange(begun.at..., in: before).location
            if dismissed == at {
                field.choices.offer([])
                return
            }
            dismissed = nil
            field.choices.offer(field.mentions(before))
        }

        /// Puts the name where the "@" and what follows it are, and a space after it.
        func pick(_ mention: ChatRules.Mention) {
            guard let view, let before = beforeCaret, let begun = ChatRules.mentionBegun(in: before) else { return }
            let range = NSRange(begun.at..., in: before)
            let name = "@" + mention.name + " "
            guard view.shouldChangeText(in: range, replacementString: name) else { return }
            view.replaceCharacters(in: range, with: name)
            view.didChangeText()
            view.setSelectedRange(NSRange(location: range.location + (name as NSString).length, length: 0))
        }

        /// Shows the words in the field's font, and the names after an "@" as a mention shows.
        func restyle() {
            guard let view, let storage = view.textStorage else { return }
            names = field.names
            let plain: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: size), .foregroundColor: NSColor(Brand.text)]
            let mention: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: size, weight: .semibold), .foregroundColor: NSColor.controlAccentColor]
            let text = view.string
            storage.beginEditing()
            storage.setAttributes(plain, range: NSRange(location: 0, length: storage.length))
            for range in ChatRules.mentionRanges(in: text, names: names) {
                storage.addAttributes(mention, range: NSRange(range, in: text))
            }
            storage.endEditing()
            view.typingAttributes = plain
        }

        func textView(_ textView: NSTextView, doCommandBy selector: Selector) -> Bool {
            let choices = field.choices
            let offering = !choices.offered.isEmpty
            switch selector {
            case #selector(NSResponder.moveDown(_:)) where offering:
                choices.move(by: 1)
            case #selector(NSResponder.moveUp(_:)) where offering:
                choices.move(by: -1)
            case #selector(NSResponder.insertNewline(_:)) where offering,
                 #selector(NSResponder.insertTab(_:)) where offering:
                pick(choices.offered[min(choices.chosen, choices.offered.count - 1)])
            case #selector(NSResponder.cancelOperation(_:)) where offering:
                if let before = beforeCaret, let begun = ChatRules.mentionBegun(in: before) {
                    dismissed = NSRange(begun.at..., in: before).location
                }
                choices.offer([])
            case #selector(NSResponder.insertNewline(_:)):
                // Shift-Return begins a line, as Option-Return does.
                if field.returnBeginsLine || NSApp.currentEvent?.modifierFlags.contains(.shift) == true {
                    textView.insertNewlineIgnoringFieldEditor(nil)
                } else {
                    field.submit()
                }
            case #selector(NSResponder.insertTab(_:)):
                textView.window?.selectNextKeyView(nil)
            case #selector(NSResponder.insertBacktab(_:)):
                textView.window?.selectPreviousKeyView(nil)
            case #selector(NSResponder.cancelOperation(_:)):
                guard let escape = field.escape else { return false }
                escape()
            default:
                return false
            }
            return true
        }
    }

    /// The scroll view the words are in: its text view is always as wide as it is.
    final class WritingScroll: NSScrollView {
        override func tile() {
            super.tile()
            guard let view = documentView, view.frame.width != contentSize.width else { return }
            view.setFrameSize(NSSize(width: contentSize.width, height: view.frame.height))
        }
    }

    /// The text view itself: it takes the keyboard once it is in a window if asked to, and
    /// gives files dropped or pasted on it to be attached rather than writing their paths.
    final class TypingView: NSTextView {
        weak var coordinator: Coordinator?
        var wantsFocus = false

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard wantsFocus, let window else { return }
            wantsFocus = false
            DispatchQueue.main.async { window.makeFirstResponder(self) }
        }

        private func files(on pasteboard: NSPasteboard) -> [URL] {
            guard coordinator?.field.attach != nil else { return [] }
            return pasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? []
        }

        override func draggingEntered(_ sender: any NSDraggingInfo) -> NSDragOperation {
            files(on: sender.draggingPasteboard).isEmpty ? super.draggingEntered(sender) : .copy
        }

        override func draggingUpdated(_ sender: any NSDraggingInfo) -> NSDragOperation {
            files(on: sender.draggingPasteboard).isEmpty ? super.draggingUpdated(sender) : .copy
        }

        override func performDragOperation(_ sender: any NSDraggingInfo) -> Bool {
            let urls = files(on: sender.draggingPasteboard)
            guard !urls.isEmpty, let attach = coordinator?.field.attach else { return super.performDragOperation(sender) }
            attach(urls)
            return true
        }

        override func paste(_ sender: Any?) {
            let urls = files(on: .general)
            guard !urls.isEmpty, let attach = coordinator?.field.attach else {
                // Words alone: what is pasted takes the field's own look.
                pasteAsPlainText(sender)
                return
            }
            attach(urls)
        }
    }
}

/// The names offered for an "@", as a menu shows its items.
struct MentionList: View {
    let choices: MentionChoices

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(choices.offered.enumerated()), id: \.element.id) { index, mention in
                let chosen = index == choices.chosen
                Button {
                    choices.pick(mention)
                } label: {
                    HStack(spacing: 8) {
                        Image(systemName: MentionList.symbol(of: mention.kind))
                            .frame(width: 16)
                            .foregroundStyle(chosen ? AnyShapeStyle(.white) : AnyShapeStyle(.secondary))
                        Text(verbatim: mention.kind == .everyone ? "@\(mention.name)" : mention.name)
                            .lineLimit(1)
                        Spacer(minLength: 0)
                    }
                    .font(.system(size: 13))
                    .foregroundStyle(chosen ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
                    .padding(.horizontal, 8)
                    .frame(height: 24)
                    .background(chosen ? AnyShapeStyle(Color.accentColor) : AnyShapeStyle(.clear), in: RoundedRectangle(cornerRadius: 5, style: .continuous))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .onHover { if $0 { choices.chosen = index } }
                .accessibilityAddTraits(chosen ? .isSelected : [])
            }
        }
        .padding(5)
        .frame(width: 260)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(.separator))
        .shadow(color: .black.opacity(0.16), radius: 12, y: 4)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Mention")
    }

    static func symbol(of kind: ChatRules.Mention.Kind) -> String {
        switch kind {
        case .person: "person"
        case .group: "person.2"
        case .everyone: "megaphone"
        }
    }
}

/// Something drawn above where it is put, its bottom there, taking no room.
struct Above<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        Color.clear
            .frame(width: 0, height: 0)
            .overlay(alignment: .bottomLeading) { content.fixedSize() }
    }
}
#endif
