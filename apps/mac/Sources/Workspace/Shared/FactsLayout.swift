import SwiftUI

/// A name and its value on each line, given as a name, its value, the next name and so on.
/// The names stand in a column as wide as the widest of them, the values take the rest of
/// the width and wrap in it, and each line sits on its first line of text.
///
/// `Grid` does not do this: it offers a value that can wrap half the width, however short
/// the names are, so values wrap that need not, and the height it then reports is not the
/// height it draws at.
struct FactsLayout: Layout {
    /// The room between the names and the values, and between one line and the next.
    var across: CGFloat = 18
    var down: CGFloat = 8

    /// The widths of the names' column and the values', from the widest of each, for a width
    /// to fit in; and whether both fit in it unwrapped.
    static func columns(names: CGFloat, values: CGFloat, across: CGFloat, in width: CGFloat?) -> (names: CGFloat, values: CGFloat, fit: Bool) {
        guard let width, width.isFinite else { return (names, values, true) }
        let room = max(0, width - across)
        if names + across + values <= width { return (names, room - names, true) }
        // Names wider than half give way, so that the values always have half.
        let name = min(names, room / 2)
        return (name, room - name, false)
    }

    private struct Line {
        let top: CGFloat
        /// How far under the line's top its first line of text sits.
        let baseline: CGFloat
        let name: ViewDimensions
        let value: ViewDimensions
    }

    private func lines(_ subviews: Subviews, in width: CGFloat?) -> (names: CGFloat, values: CGFloat, lines: [Line], size: CGSize) {
        let pairs = stride(from: 0, to: subviews.count - 1, by: 2).map { (name: subviews[$0], value: subviews[$0 + 1]) }
        let widest = pairs.map { $0.name.sizeThatFits(.unspecified).width }.max() ?? 0
        let longest = pairs.map { $0.value.sizeThatFits(.unspecified).width }.max() ?? 0
        let columns = Self.columns(names: widest, values: longest, across: across, in: width)
        var lines: [Line] = []
        var top: CGFloat = 0
        for pair in pairs {
            let name = pair.name.dimensions(in: ProposedViewSize(width: columns.names, height: nil))
            let value = pair.value.dimensions(in: ProposedViewSize(width: columns.values, height: nil))
            let baseline = max(name[.firstTextBaseline], value[.firstTextBaseline])
            let under = max(name.height - name[.firstTextBaseline], value.height - value[.firstTextBaseline])
            lines.append(Line(top: top, baseline: baseline, name: name, value: value))
            top += baseline + under + down
        }
        // As wide as its widest line when nothing wraps, and all the width when something
        // does: either way, given that width again, it lays out the same.
        let wide = columns.fit ? widest + across + longest : width ?? 0
        return (columns.names, columns.values, lines, CGSize(width: wide, height: lines.isEmpty ? 0 : top - down))
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        lines(subviews, in: proposal.width).size
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        // Each is offered what it was measured in, so that it wraps as it was measured.
        let laid = lines(subviews, in: bounds.width)
        for (index, line) in laid.lines.enumerated() {
            let y = bounds.minY + line.top + line.baseline
            subviews[index * 2].place(
                at: CGPoint(x: bounds.minX, y: y - line.name[.firstTextBaseline]),
                anchor: .topLeading,
                proposal: ProposedViewSize(width: laid.names, height: nil)
            )
            subviews[index * 2 + 1].place(
                at: CGPoint(x: bounds.minX + laid.names + across, y: y - line.value[.firstTextBaseline]),
                anchor: .topLeading,
                proposal: ProposedViewSize(width: laid.values, height: nil)
            )
        }
    }
}
