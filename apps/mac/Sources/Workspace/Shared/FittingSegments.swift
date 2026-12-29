#if os(macOS)
import AppKit
import SwiftUI

/// A segmented control that fills the width it is given, each segment as wide as its label
/// needs and a share of the room left. SwiftUI's segmented picker makes every segment as wide
/// as the widest, and can be wider than a narrow column; this one fits whenever its labels do.
struct FittingSegments<Value: Hashable>: NSViewRepresentable {
    /// What it chooses, to VoiceOver.
    let label: String
    @Binding var selection: Value
    let segments: [(value: Value, title: String)]

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> NSSegmentedControl {
        let control = NSSegmentedControl(labels: [], trackingMode: .selectOne, target: context.coordinator, action: #selector(Coordinator.chose(_:)))
        control.segmentDistribution = .fillProportionally
        control.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        show(in: control)
        return control
    }

    func updateNSView(_ control: NSSegmentedControl, context: Context) {
        context.coordinator.segments = self
        show(in: control)
    }

    private func show(in control: NSSegmentedControl) {
        control.setAccessibilityLabel(label)
        if control.segmentCount != segments.count { control.segmentCount = segments.count }
        for (index, segment) in segments.enumerated() where control.label(forSegment: index) != segment.title {
            control.setLabel(segment.title, forSegment: index)
        }
        let chosen = segments.firstIndex { $0.value == selection } ?? -1
        if control.selectedSegment != chosen { control.selectedSegment = chosen }
    }

    func sizeThatFits(_ proposal: ProposedViewSize, nsView control: NSSegmentedControl, context: Context) -> CGSize? {
        let natural = control.intrinsicContentSize
        guard let width = proposal.width, width.isFinite else { return natural }
        return CGSize(width: width, height: natural.height)
    }

    final class Coordinator: NSObject {
        var segments: FittingSegments

        init(_ segments: FittingSegments) {
            self.segments = segments
        }

        @objc func chose(_ control: NSSegmentedControl) {
            guard segments.segments.indices.contains(control.selectedSegment) else { return }
            segments.selection = segments.segments[control.selectedSegment].value
        }
    }
}
#endif
