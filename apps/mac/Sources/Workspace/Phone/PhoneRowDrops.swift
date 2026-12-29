#if os(iOS)
import SwiftUI
import UniformTypeIdentifiers

/// Takes what is dragged onto a row of a list. SwiftUI's own drop modifiers hear nothing of a
/// drag over a `List` whose rows can be dragged: the list's collection view answers for all
/// of it, and takes nothing. So the row's cell is given a drop interaction of its own, which
/// the system asks before the list's. It goes behind the row's content, as its background.
///
/// What is being dragged is read from the drag itself (`seen`). It is not what a row said it
/// would carry as its own drag began: SwiftUI asks that of every row the drag passes over.
struct RowTakesDrops: UIViewRepresentable {
    /// The type that is taken.
    let type: UTType
    /// A drag of that type is over the row, or over it still: what it carries, and a mark of
    /// the drag, the same for as long as it lasts. Told before `takes` is asked.
    let seen: (_ carried: [NSItemProvider], _ drag: ObjectIdentifier) -> Void
    /// The drag ended, wherever.
    let ended: () -> Void
    /// Whether the row takes what is being dragged now.
    let takes: () -> Bool
    /// What is dragged came over the row, or left it.
    let over: (Bool) -> Void
    /// It was dropped on the row.
    let dropped: ([NSItemProvider]) -> Void

    func makeUIView(context: Context) -> Catcher {
        let view = Catcher()
        view.isUserInteractionEnabled = false
        return view
    }

    func updateUIView(_ view: Catcher, context: Context) {
        view.row = self
        view.setNeedsLayout()
    }

    static func dismantleUIView(_ view: Catcher, coordinator: ()) {
        view.detach()
    }

    /// Finds the cell it is in, and answers for it while it is there.
    final class Catcher: UIView, UIDropInteractionDelegate {
        var row: RowTakesDrops?
        private weak var cell: UIView?
        private var interaction: UIDropInteraction?

        override func didMoveToWindow() {
            super.didMoveToWindow()
            attach()
        }

        // The list moves a row's content from cell to cell without taking it from the window,
        // as when the list is shown again after another screen: where it is, is looked at
        // again whenever it is laid out.
        override func layoutSubviews() {
            super.layoutSubviews()
            attach()
        }

        /// The interaction is on the cell that holds this view, and on no other.
        private func attach() {
            var above = superview
            while let view = above, !(view is UICollectionViewCell) { above = view.superview }
            let found = window == nil ? nil : above
            guard found !== cell || (found == nil && interaction != nil) else { return }
            detach()
            guard let found else { return }
            let interaction = UIDropInteraction(delegate: self)
            found.addInteraction(interaction)
            cell = found
            self.interaction = interaction
        }

        func detach() {
            if let interaction { cell?.removeInteraction(interaction) }
            interaction = nil
            cell = nil
        }

        /// The row is told what is over it before it is asked whether it takes it.
        private func told(of session: any UIDropSession) -> RowTakesDrops? {
            guard let row, session.hasItemsConforming(toTypeIdentifiers: [row.type.identifier]) else { return nil }
            row.seen(session.items.map(\.itemProvider), ObjectIdentifier(session))
            return row
        }

        // Whether the row takes it is asked again as it moves: what it carries is read from
        // the drag, which takes a moment.
        func dropInteraction(_ interaction: UIDropInteraction, canHandle session: any UIDropSession) -> Bool {
            told(of: session) != nil
        }

        func dropInteraction(_ interaction: UIDropInteraction, sessionDidEnter session: any UIDropSession) {
            _ = told(of: session)
            row?.over(true)
        }

        func dropInteraction(_ interaction: UIDropInteraction, sessionDidUpdate session: any UIDropSession) -> UIDropProposal {
            UIDropProposal(operation: told(of: session)?.takes() == true ? .move : .cancel)
        }

        func dropInteraction(_ interaction: UIDropInteraction, sessionDidExit session: any UIDropSession) {
            row?.over(false)
        }

        func dropInteraction(_ interaction: UIDropInteraction, sessionDidEnd session: any UIDropSession) {
            row?.over(false)
            row?.ended()
        }

        func dropInteraction(_ interaction: UIDropInteraction, performDrop session: any UIDropSession) {
            row?.over(false)
            row?.dropped(session.items.map(\.itemProvider))
        }
    }
}
#endif
