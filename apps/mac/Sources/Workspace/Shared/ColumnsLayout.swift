import SwiftUI

/// Lays views out in columns of one width, as many as fit. Each view goes under the column
/// that is shortest so far, so a tall view moves nothing in the columns beside it, and the
/// first views are along the top.
struct ColumnsLayout: Layout {
    /// The least a column is wide.
    var least: CGFloat = 300
    var spacing: CGFloat = 14

    /// A view's column, and how far down it starts.
    struct Place: Equatable {
        let column: Int
        let top: CGFloat
    }

    /// How many columns fit in a width, and how wide each is.
    static func columns(in width: CGFloat, least: CGFloat, spacing: CGFloat) -> (count: Int, width: CGFloat) {
        guard width.isFinite, least > 0 else { return (1, max(least, 0)) }
        let count = max(1, Int((width + spacing) / (least + spacing)))
        return (count, max(0, (width - CGFloat(count - 1) * spacing) / CGFloat(count)))
    }

    /// Where views of these heights go, and how tall they are together.
    static func places(of heights: [CGFloat], columns: Int, spacing: CGFloat) -> (places: [Place], height: CGFloat) {
        var ends = Array(repeating: CGFloat(0), count: max(1, columns))
        var places: [Place] = []
        for height in heights {
            // The shortest column, and of two as short, the one nearer the start.
            let column = ends.indices.min { ends[$0] < ends[$1] } ?? 0
            let top = ends[column] == 0 ? 0 : ends[column] + spacing
            places.append(Place(column: column, top: top))
            ends[column] = top + height
        }
        return (places, ends.max() ?? 0)
    }

    private func measured(_ subviews: Subviews, in width: CGFloat) -> (column: CGFloat, heights: [CGFloat], places: [Place], height: CGFloat) {
        let columns = Self.columns(in: width, least: least, spacing: spacing)
        let heights = subviews.map { $0.sizeThatFits(ProposedViewSize(width: columns.width, height: nil)).height }
        let placed = Self.places(of: heights, columns: columns.count, spacing: spacing)
        return (columns.width, heights, placed.places, placed.height)
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width.flatMap { $0.isFinite ? $0 : nil } ?? least
        return CGSize(width: width, height: measured(subviews, in: width).height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let measured = measured(subviews, in: bounds.width)
        for (index, view) in subviews.enumerated() {
            let place = measured.places[index]
            view.place(
                at: CGPoint(x: bounds.minX + CGFloat(place.column) * (measured.column + spacing), y: bounds.minY + place.top),
                anchor: .topLeading,
                proposal: ProposedViewSize(width: measured.column, height: measured.heights[index])
            )
        }
    }
}
