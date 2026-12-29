#if os(macOS)
import SwiftUI

/// Getting Started (spec 10.1): what is worth doing in a new org, each step marked done by
/// what the server says, until an Owner or Admin hides the list.
struct AdminGettingStarted: View {
    @Environment(AdminModel.self) private var model
    @Environment(Org.self) private var org
    /// The person's own devices, for the code their phone scans.
    @State private var devices = DevicesModel()

    var body: some View {
        let steps = model.steps
        let done = steps.count(where: \.done)
        let next = steps.first { !$0.done }?.kind
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                VStack(alignment: .leading, spacing: 5) {
                    Text("Welcome to \(org.name)").font(.system(size: 26, weight: .bold, design: .serif))
                    Text("Your server is running. A few things are worth doing now; each takes a few minutes.")
                        .font(.system(size: 13.5))
                        .foregroundStyle(.secondary)
                }
                HStack(spacing: 10) {
                    ProgressView(value: Double(done), total: Double(max(steps.count, 1)))
                        .tint(Brand.plum)
                        .accessibilityLabel("Done")
                    Text("\(done) of \(steps.count) done").font(.system(size: 12.5)).foregroundStyle(.secondary).fixedSize()
                }
                VStack(spacing: 0) {
                    ForEach(steps) { step in
                        if step.kind != steps.first?.kind {
                            Brand.line.frame(height: 1).padding(.leading, 78)
                        }
                        row(step, next: step.kind == next)
                    }
                }
                .card()
                Button("Hide This List") { Task { await model.hideStarted() } }
                    .disabled(model.busy)
                    .help("Takes Getting Started out of Admin, for everyone who runs the org")
            }
            .frame(maxWidth: 760, alignment: .leading)
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .foregroundStyle(Brand.text)
        .background(Brand.paper.ignoresSafeArea())
        .sheet(isPresented: Binding(get: { devices.offer != nil }, set: { if !$0 { put() } })) {
            if let offer = devices.offer { AddDeviceSheet(offer: offer, done: put) }
        }
    }

    private func row(_ step: AdminStep, next: Bool) -> some View {
        HStack(spacing: 12) {
            Image(systemName: step.done ? "checkmark.circle.fill" : "circle")
                .font(.system(size: 18))
                .foregroundStyle(step.done ? AnyShapeStyle(AdminTone.good) : AnyShapeStyle(.tertiary))
                .accessibilityLabel(step.done ? Text("Done") : Text("Not done"))
            Image(systemName: step.kind.symbol)
                .font(.system(size: 17))
                .foregroundStyle(.secondary)
                .frame(width: 28)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: AdminWords.title(of: step.kind, roles: model.roles)).font(.system(size: 14, weight: .semibold))
                Text(verbatim: AdminWords.about(step.kind, version: model.version?.version))
                    .font(.system(size: 12.5))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 10)
            if let title = AdminWords.button(of: step.kind) {
                if next {
                    Button(title) { act(on: step.kind) }
                        .buttonStyle(.borderedProminent)
                        .tint(Brand.plum)
                } else {
                    Button(title) { act(on: step.kind) }
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
    }

    /// What a step's button does: opens the sheet that does it, or the area where it is done.
    private func act(on step: AdminStep.Kind) {
        guard step == .phone else { return model.begin(step) }
        Task {
            await devices.use(org.core, org.account)
            await devices.add()
            if let failure = devices.failure {
                devices.failure = nil
                model.failure = failure
            }
        }
    }

    /// The code is put away, and the steps read again: the phone may have joined.
    private func put() {
        devices.done()
        Task { await model.refresh() }
    }
}
#endif
