import SwiftUI

/// Lays views out in lines, like words: each on the line while it fits, then on the next.
/// A view that fills takes what is left of its line.
struct FlowLayout: Layout {
    var spacing: CGFloat = 6

    /// Whether a view takes the rest of its line.
    struct Fills: LayoutValueKey {
        static let defaultValue = false
    }

    private struct Placed {
        let origin: CGPoint
        let size: CGSize
    }

    private func place(_ subviews: Subviews, in width: CGFloat) -> (placed: [Placed], height: CGFloat) {
        var placed: [Placed] = []
        var x: CGFloat = 0
        var y: CGFloat = 0
        var line: CGFloat = 0
        for view in subviews {
            var size = view.sizeThatFits(.unspecified)
            if view[Fills.self] {
                let least = view.sizeThatFits(ProposedViewSize(width: 0, height: nil)).width
                if x > 0, x + least > width {
                    x = 0
                    y += line + spacing
                    line = 0
                }
                size.width = max(width - x, least)
            } else {
                size.width = min(size.width, width)
                if x > 0, x + size.width > width {
                    x = 0
                    y += line + spacing
                    line = 0
                }
            }
            placed.append(Placed(origin: CGPoint(x: x, y: y), size: size))
            x += size.width + spacing
            line = max(line, size.height)
        }
        return (placed, y + line)
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? 400
        return CGSize(width: width, height: place(subviews, in: width).height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let placed = place(subviews, in: bounds.width).placed
        // Each line's views sit on its middle.
        let lines = Dictionary(grouping: placed, by: \.origin.y).mapValues { $0.map(\.size.height).max() ?? 0 }
        for (view, place) in zip(subviews, placed) {
            let line = lines[place.origin.y] ?? place.size.height
            view.place(
                at: CGPoint(x: bounds.minX + place.origin.x, y: bounds.minY + place.origin.y + (line - place.size.height) / 2),
                proposal: ProposedViewSize(place.size)
            )
        }
    }
}
