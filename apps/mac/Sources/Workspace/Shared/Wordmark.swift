import SwiftUI

/// The product's name as it is drawn (decision 0195), in the colours for a dark ground or for the
/// page. Its height is the one asked for. VoiceOver reads the name.
struct Wordmark: View {
    let height: CGFloat
    var onDark = false

    var body: some View {
        ZStack {
            OutlineShape(outline: WordmarkOutlines.first).fill(onDark ? Brand.cream : Brand.text)
            OutlineShape(outline: WordmarkOutlines.last).fill(onDark ? Brand.gold : Brand.red)
        }
        .frame(width: height * WordmarkOutlines.width / WordmarkOutlines.height, height: height)
        .accessibilityElement()
        .accessibilityLabel(Product.name)
        .accessibilityAddTraits(.isHeader)
    }
}

/// A shape read from `WordmarkOutlines`' lines, fitted to its frame.
nonisolated struct OutlineShape: Shape {
    let outline: String

    func path(in rect: CGRect) -> Path {
        let scale = rect.height / WordmarkOutlines.height
        var path = Path()
        for line in outline.split(separator: "\n") {
            let parts = line.split(separator: " ")
            guard let step = parts.first else { continue }
            let numbers = parts.dropFirst().compactMap { Double($0) }
            let points = stride(from: 0, to: numbers.count - 1, by: 2).map {
                CGPoint(x: rect.minX + numbers[$0] * scale, y: rect.minY + (numbers[$0 + 1] - WordmarkOutlines.top) * scale)
            }
            switch (step, points.count) {
            case ("M", 1): path.move(to: points[0])
            case ("L", 1): path.addLine(to: points[0])
            case ("Q", 2): path.addQuadCurve(to: points[1], control: points[0])
            case ("C", 3): path.addCurve(to: points[2], control1: points[0], control2: points[1])
            case ("Z", 0): path.closeSubpath()
            default: assertionFailure("not a step of an outline: \(line)")
            }
        }
        return path
    }
}
