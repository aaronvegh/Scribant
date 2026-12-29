import Observation
import SwiftUI

/// The person's devices in the org (spec 5.3; decisions 0136, 0137): this Mac first, signing
/// another out once they confirm, and a code for the next, offered as they ask and offered
/// again as it runs out while it is shown. While the code is shown the list is read again
/// every few seconds, and once a new device has joined with it the code goes.
@Observable
final class DevicesModel {
    struct Device: Decodable, Equatable, Identifiable {
        let id: String
        let name: String
        /// `macos`, `ios` or `ipados`.
        let platform: String
        let current: Bool
        let lastSeenAt: Date?
    }

    struct Offer: Decodable, Equatable {
        /// The code's squares, row by row, for the new device's camera.
        let modules: [[Bool]]
        let address: String
        let code: String
        let fingerprint: String
        let expiresAt: Date
    }

    /// How often the list is read again while a code is shown.
    static let watching = Duration.seconds(4)

    private(set) var devices: [Device]?
    private(set) var offer: Offer?
    var failure: String?

    private var core: Core?
    private var account: Account?
    private var offering = false
    private var watch: Task<Void, Never>?

    /// Follows `account`'s devices through `core`; with no account, shows nothing.
    func use(_ core: Core?, _ account: Account?) async {
        guard let core, let account else {
            reset()
            return
        }
        guard self.account?.id != account.id || self.core !== core else { return }
        reset()
        self.core = core
        self.account = account
        await read(quietly: false)
    }

    private func reset() {
        watch?.cancel()
        watch = nil
        core = nil
        account = nil
        devices = nil
        offer = nil
        failure = nil
    }

    @discardableResult
    private func read(quietly: Bool) async -> [Device]? {
        guard let core else { return nil }
        do {
            let listed: [Device] = try await core.request("ownDevices")
            devices = listed
            return listed
        } catch {
            if !quietly { failure = error.said }
            return nil
        }
    }

    /// Offers a code for a new device, and watches for it to join.
    func add() async {
        guard let core, !offering else { return }
        offering = true
        defer { offering = false }
        failure = nil
        do {
            offer = try await core.request("offerADevice")
        } catch {
            failure = error.said
            return
        }
        watchForTheNewDevice()
    }

    private func watchForTheNewDevice() {
        watch?.cancel()
        let before = devices?.count ?? 0
        watch = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: Self.watching)
                guard let self, !Task.isCancelled, let offer = self.offer else { return }
                if offer.expiresAt <= .now {
                    await self.add()
                    return
                }
                if let listed = await self.read(quietly: true), listed.count > before {
                    self.offer = nil
                    return
                }
            }
        }
    }

    /// The code is put away.
    func done() {
        watch?.cancel()
        watch = nil
        offer = nil
    }

    /// Signs `device` out: it can never connect again.
    func signOut(_ device: Device) async {
        guard let core else { return }
        do {
            try await core.perform("signOutDevice", ["device": device.id])
        } catch {
            failure = error.said
        }
        await read(quietly: false)
    }

    /// What the person reads under a device's name.
    static func used(_ device: Device, now: Date = .now) -> String {
        if device.current { return ThisDevice.says(mac: String(localized: "This Mac"), pad: String(localized: "This iPad"), phone: String(localized: "This iPhone")) }
        guard let seen = device.lastSeenAt else { return String(localized: "Never used") }
        let ago = RelativeDateTimeFormatter()
        ago.unitsStyle = .full
        ago.dateTimeStyle = .named
        return String(localized: "Last used \(ago.localizedString(for: min(seen, now), relativeTo: now))")
    }

    static func symbol(_ device: Device) -> String {
        switch device.platform {
        case "ios": "iphone"
        case "ipados": "ipad"
        default: "laptopcomputer"
        }
    }

    /// How many whole minutes the code has left, counted up: at least one.
    static func minutes(left offer: Offer, now: Date = .now) -> Int {
        max(1, Int((offer.expiresAt.timeIntervalSince(now) / 60).rounded(.up)))
    }

    /// The key's fingerprint in groups of four, to read aloud or compare.
    static func grouped(_ fingerprint: String) -> String {
        let plain = Array(fingerprint.uppercased().filter { !$0.isWhitespace })
        return stride(from: 0, to: plain.count, by: 4).map { String(plain[$0..<min($0 + 4, plain.count)]) }.joined(separator: " ")
    }
}

#if os(macOS)
/// Settings' Devices tab.
struct DevicesSettingsPane: View {
    @Environment(Org.self) private var org
    @State private var model = DevicesModel()
    @State private var signingOut: DevicesModel.Device?

    var body: some View {
        Form {
            Section {
                if let devices = model.devices {
                    ForEach(devices) { device in row(device) }
                } else if model.failure == nil {
                    ProgressView().frame(maxWidth: .infinity)
                }
            } header: {
                Text("Your Devices in \(org.name)")
            } footer: {
                Text("Sign out a device you no longer have, and it can never connect again.")
                    .foregroundStyle(.secondary)
            }
            Section {
                HStack {
                    Text("Use \(Product.name) on another iPhone, iPad or Mac.")
                    Spacer()
                    Button("Add a Device…") { Task { await model.add() } }
                }
            }
            if let failure = model.failure {
                Section {
                    Label(failure, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red)
                }
            }
        }
        .formStyle(.grouped)
        .task(id: org.id) { await model.use(org.core, org.account) }
        .sheet(isPresented: Binding(get: { model.offer != nil }, set: { if !$0 { model.done() } })) {
            if let offer = model.offer { AddDeviceSheet(offer: offer) { model.done() } }
        }
        .confirmationDialog(
            Text("Sign out “\(signingOut?.name ?? "")”?"),
            isPresented: Binding(get: { signingOut != nil }, set: { if !$0 { signingOut = nil } }),
            presenting: signingOut
        ) { device in
            Button("Sign Out", role: .destructive) { Task { await model.signOut(device) } }
            Button("Cancel", role: .cancel) {}
        } message: { _ in
            Text("It can never connect again. To use it again, add it as a new device.")
        }
    }

    private func row(_ device: DevicesModel.Device) -> some View {
        HStack(spacing: 12) {
            Image(systemName: DevicesModel.symbol(device))
                .font(.title2)
                .foregroundStyle(.secondary)
                .frame(width: 32)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: device.name)
                Text(verbatim: DevicesModel.used(device))
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            Spacer()
            if !device.current {
                Button("Sign Out…") { signingOut = device }
            }
        }
        .padding(.vertical, 2)
        .accessibilityElement(children: .combine)
    }
}

/// The code a new device scans, or types, to join as this person (decision 0136). Admin's
/// Getting Started shows it too, for the person's phone.
struct AddDeviceSheet: View {
    let offer: DevicesModel.Offer
    let done: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            HStack(alignment: .top, spacing: 22) {
                QRCode(modules: offer.modules)
                    .frame(width: 168, height: 168)
                    .padding(10)
                    .background(.white, in: RoundedRectangle(cornerRadius: 10))
                    .accessibilityLabel("A code for your new device to scan")
                VStack(alignment: .leading, spacing: 8) {
                    Text("Add a Device")
                        .font(.title2.bold())
                    Text("On the new device, open \(Product.name) and choose Scan an Invitation, then point its camera at this code.")
                        .fixedSize(horizontal: false, vertical: true)
                    // Counted again each minute, from now.
                    TimelineView(.periodic(from: .now, by: 30)) { context in
                        let minutes = DevicesModel.minutes(left: offer, now: context.date)
                        Text("The code works for \(minutes) more minutes, once.")
                            .foregroundStyle(.secondary)
                    }
                }
            }
            GroupBox("Or type these on the new device") {
                Grid(alignment: .leading, horizontalSpacing: 14, verticalSpacing: 8) {
                    GridRow {
                        Text("Address").foregroundStyle(.secondary)
                        Text(verbatim: offer.address).textSelection(.enabled)
                    }
                    GridRow {
                        Text("Code").foregroundStyle(.secondary)
                        Text(verbatim: offer.code).monospaced().textSelection(.enabled)
                    }
                    GridRow {
                        Text("Key fingerprint").foregroundStyle(.secondary)
                        Text(verbatim: DevicesModel.grouped(offer.fingerprint)).monospaced().textSelection(.enabled)
                    }
                }
                .padding(6)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            HStack {
                Spacer()
                Button("Done", action: done)
                    .keyboardShortcut(.defaultAction)
            }
        }
        .padding(24)
        .frame(width: 520)
    }
}
#endif

/// A QR code's squares, as the core made them, drawn sharp at any size.
struct QRCode: View {
    let modules: [[Bool]]

    var body: some View {
        Canvas { context, size in
            let count = max(modules.count, 1)
            let side = min(size.width, size.height) / CGFloat(count)
            for (row, line) in modules.enumerated() {
                for (column, dark) in line.enumerated() where dark {
                    context.fill(Path(CGRect(x: CGFloat(column) * side, y: CGFloat(row) * side, width: side, height: side)), with: .color(.black))
                }
            }
        }
    }
}
