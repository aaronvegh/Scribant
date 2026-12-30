#if os(iOS)
import SwiftUI
import UIKit
import VisionKit

/// Joining an org on an iPhone or iPad (spec 5.2, 5.3; decision 0136): an invitation's QR code
/// scanned, its link opened, or the address and code typed; then the org found, its key
/// checked, and this device's name. What a device in no org shows, and the sheet that adds one
/// more.
struct PhoneJoin: View {
    private let session: Session
    @State private var model: JoinModel
    @State private var scanning = false
    /// What Cancel does, while one more org is being added.
    private let cancel: (() -> Void)?

    /// `adding` while this device is in an org already; `joined` is told the org joined.
    init(session: Session, core: Core, adding: Bool = false, cancel: (() -> Void)? = nil, joined: @escaping (Org) -> Void = { _ in }) {
        self.session = session
        self.cancel = cancel
        let others = adding ? session.orgs.map(\.name) : []
        let known = Set(session.orgs.map(\.account.orgFingerprint))
        _model = State(initialValue: JoinModel(core: core, others: others, known: known) { [session] account, name in
            if let org = session.joined(account, as: name) { joined(org) }
        })
    }

    var body: some View {
        NavigationStack {
            Group {
                switch model.step {
                case .details:
                    JoinDetails(model: model, scan: { scanning = true })
                case .org(let org, _, _, let expected):
                    JoinOrg(model: model, org: org, verified: expected != nil)
                }
            }
            .toolbar {
                if let cancel {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Cancel", action: cancel)
                    }
                }
            }
        }
        .tint(Brand.tint)
        .sheet(isPresented: $scanning) {
            InvitationScanner { text in
                scanning = false
                Task { await model.paste(text) }
            }
        }
        // A link opened from outside the app: straight to its org.
        .task(id: session.link) {
            guard let link = session.link else { return }
            session.link = nil
            await model.follow(link)
        }
    }
}

/// What a window shows of an org that approves each new device, while this device waits (spec
/// 5.3, 10.2), in place of the org's apps: the device holds nothing of the org yet. Once an
/// Owner or Admin has approved it the account says so, and the window shows the org.
struct PhoneWaiting: View {
    private let session: Session
    private let org: Org
    /// The name this device asked to join with.
    private let device: String
    @State private var model: WaitingModel
    /// The person is asked whether to take the request back.
    @State private var asking = false
    @Environment(\.chooseOrg) private var chooseOrg
    @Environment(\.addOrg) private var addOrg

    init(session: Session, org: Org) {
        self.session = session
        self.org = org
        device = session.deviceName(in: org)
        _model = State(initialValue: WaitingModel(core: org.core) { [session, id = org.id] in
            await session.left(id, because: "withdrawn")
        })
    }

    var body: some View {
        let cancelling = ApprovalWords.cancelling(org: org.name)
        NavigationStack {
            Form {
                Section {
                    JoinHeading(title: String(localized: "Waiting for Approval"), text: ApprovalWords.approves(org: org.name))
                }
                Section {
                    JoinDevice(name: device)
                } footer: {
                    Text(verbatim: ApprovalWords.hurry)
                }
                Section {
                    HStack(spacing: 12) {
                        ProgressView()
                        Text(verbatim: ApprovalWords.opens(org: org.name))
                            .font(.callout)
                    }
                    .padding(.vertical, 2)
                    .accessibilityElement(children: .combine)
                }
                if let failure = model.failure {
                    Section { JoinFailure(text: failure) }
                }
                Section {
                    Button(role: .destructive) {
                        asking = true
                    } label: {
                        Text("Cancel Request…")
                            .frame(maxWidth: .infinity)
                    }
                    .disabled(model.busy)
                } footer: {
                    Text(verbatim: ApprovalWords.stops)
                }
            }
            .modifier(ReadableForm())
            .navigationTitle(org.name)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                // The device's other orgs are reached from here, as from an app's name.
                if session.orgs.count > 1 {
                    ToolbarItem(placement: .principal) { others }
                }
            }
        }
        .tint(Brand.tint)
        .alert(Text(verbatim: cancelling.title), isPresented: $asking) {
            Button("Cancel Request", role: .destructive) {
                Task { await model.cancel() }
            }
            Button("Keep Waiting", role: .cancel) {}
        } message: {
            Text(verbatim: cancelling.body)
        }
    }

    /// The org's name, which is a menu of this device's orgs.
    private var others: some View {
        Menu {
            ForEach(session.orgs) { other in
                Button {
                    chooseOrg(other)
                } label: {
                    if other.id == org.id {
                        Label(other.name, systemImage: "checkmark")
                    } else {
                        Text(other.name)
                    }
                }
            }
            Divider()
            Button("Add Organisation…", systemImage: "plus") { addOrg() }
        } label: {
            HStack(spacing: 4) {
                Text(verbatim: org.name)
                    .font(.headline)
                    .lineLimit(1)
                Image(systemName: "chevron.down")
                    .font(.system(size: 10, weight: .bold))
                    .accessibilityHidden(true)
            }
            .foregroundStyle(Brand.text)
        }
        .accessibilityLabel("Organisation, \(org.name)")
    }
}

/// What a window shows once its org has gone: why, and what the person can do next.
struct PhoneOrgGone: View {
    let gone: OrgGone
    /// The person has read it.
    let done: () -> Void

    var body: some View {
        switch gone.why {
        case .turnedDown: PhoneNotApproved(turnedDown: gone, startAgain: done)
        case .demoEnded: PhoneDemoEnded(org: gone.org, join: done)
        }
    }
}

/// What a window shows once a demo has ended (decision 0198): nothing of it is kept.
private struct PhoneDemoEnded: View {
    let org: String
    let join: () -> Void
    @Environment(\.openURL) private var openURL

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    JoinHeading(title: DemoWords.ended, text: DemoWords.deleted(org: org))
                }
                Section {
                    Button("Start Another Demo") { opens(Product.tryPage, with: openURL) }
                    Button("Set Up Your Own Server") { opens(Product.installPage, with: openURL) }
                } footer: {
                    Text(verbatim: DemoWords.opensSite)
                }
                Section {
                    Button("Join a Team", action: join)
                } footer: {
                    Text("If someone sent you an invitation.")
                }
            }
            .modifier(ReadableForm())
            .navigationTitle(org)
            .navigationBarTitleDisplayMode(.inline)
        }
        .tint(Brand.tint)
    }
}

/// What a window shows once an org has turned this device down (spec 5.3, 10.2): the account
/// has gone, and nothing of the org is kept. Start Again leads back to joining, or to the
/// device's other orgs.
private struct PhoneNotApproved: View {
    let turnedDown: OrgGone
    let startAgain: () -> Void

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    JoinHeading(title: ApprovalWords.notApproved, text: ApprovalWords.turnedDown(org: turnedDown.org))
                }
                Section {
                    JoinDevice(name: turnedDown.device)
                }
                Section {
                    JoinFailure(text: ApprovalWords.mistake)
                        .listRowBackground(Brand.red.opacity(0.1))
                }
                Section {
                    Button(action: startAgain) {
                        Text("Start Again")
                            .font(.body.weight(.semibold))
                            .frame(maxWidth: .infinity)
                    }
                }
            }
            .modifier(ReadableForm())
            .navigationTitle(turnedDown.org)
            .navigationBarTitleDisplayMode(.inline)
        }
        .tint(Brand.tint)
    }
}

/// A page's heading and what it says under it, on the form's own ground.
private struct JoinHeading: View {
    let title: String
    let text: String

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(verbatim: title)
                .font(.heading(28))
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
            Text(verbatim: text)
                .font(.callout)
                .foregroundStyle(.secondary)
        }
        .listRowBackground(Color.clear)
        .listRowInsets(EdgeInsets(top: 8, leading: 4, bottom: 4, trailing: 4))
    }
}

/// This device, as the org's Owners and Admins see it among the org's devices.
private struct JoinDevice: View {
    let name: String

    var body: some View {
        HStack(spacing: 14) {
            Image(systemName: ApprovalWords.symbol)
                .font(.system(size: 28))
                .foregroundStyle(Brand.tint)
                .frame(width: 36)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                Text(verbatim: name)
                    .font(.headline)
                Text(verbatim: ApprovalWords.platform)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
        }
        .padding(.vertical, 4)
        .accessibilityElement(children: .combine)
    }
}

/// What this device's name is called.
private var deviceNameTitle: String {
    ThisDevice.says(mac: String(localized: "This Mac’s name"), pad: String(localized: "This iPad’s name"), phone: String(localized: "This iPhone’s name"))
}

/// The first step: where the code comes from.
private struct JoinDetails: View {
    @Bindable var model: JoinModel
    let scan: () -> Void
    @OrgSidebarColour private var colour
    @Environment(\.openURL) private var openURL

    var body: some View {
        Form {
            Section {
                VStack(alignment: .leading, spacing: 12) {
                    Wordmark(height: 50, onDark: true)
                    Text("A secure workspace for your team: chat, mail, documents and issues, on your own server.")
                        .font(.system(size: 16))
                        .opacity(0.85)
                }
                .foregroundStyle(Brand.cream)
                .padding(.vertical, 12)
                .listRowBackground(colour.fill)
            }
            if model.adding {
                Section {
                    Text(verbatim: ThisDevice.says(
                        mac: String(localized: "Join one more organisation. \(model.others.formatted(.list(type: .and))) stays on this Mac as it is."),
                        pad: String(localized: "Join one more organisation. \(model.others.formatted(.list(type: .and))) stays on this iPad as it is."),
                        phone: String(localized: "Join one more organisation. \(model.others.formatted(.list(type: .and))) stays on this iPhone as it is.")
                    ))
                }
            }
            if DataScannerViewController.isSupported {
                Section {
                    Button("Scan an Invitation", systemImage: "qrcode.viewfinder", action: scan)
                        .font(.body.weight(.semibold))
                } footer: {
                    Text("Scan the QR code in an invitation, or on another of your devices under Settings › Devices.")
                }
            }
            Section {
                TextField("Address", text: $model.address, prompt: Text(verbatim: "scribant.example.com"))
                    .textContentType(.URL)
                    .keyboardType(.URL)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .accessibilityIdentifier("address")
                TextField("Code", text: $model.code, prompt: Text(verbatim: "XXXXX-XXXXX-XXXXX-XXXXX"))
                    .textInputAutocapitalization(.characters)
                    .autocorrectionDisabled()
                    .font(.body.monospaced())
                    .accessibilityIdentifier("code")
            } header: {
                Text("Or Type the Details")
            } footer: {
                Text("Type the address and the code you were given, or paste an invitation’s link.")
            }
            Section {
                Toggle("The org has its own certificate authority", isOn: $model.ownAuthority)
                if model.ownAuthority {
                    TextField("Its certificate (PEM)", text: $model.certificate, axis: .vertical)
                        .font(.footnote.monospaced())
                        .lineLimit(4...10)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                }
            }
            if let failure = model.failure {
                Section { JoinFailure(text: failure) }
            }
            if !model.adding {
                Section {
                    Button("Try a Demo", systemImage: "play.circle") { opens(Product.tryPage, with: openURL) }
                } header: {
                    Text("No Invitation?")
                } footer: {
                    Text(verbatim: DemoWords.gives)
                }
            }
        }
        .modifier(ReadableForm())
        .navigationTitle(model.adding ? "Add Organisation" : "Join")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                if model.busy {
                    ProgressView()
                } else {
                    Button("Continue") { Task { await model.find() } }
                        .disabled(!model.canContinue)
                }
            }
        }
        // An invitation's link pasted where the address or the code goes is followed.
        .onChange(of: model.address) { _, text in pasted(text) }
        .onChange(of: model.code) { _, text in pasted(text) }
    }

    private func pasted(_ text: String) {
        guard JoinModel.looksLikeLink(text) else { return }
        Task { await model.paste(text) }
    }
}

/// The second step: the org found, its key, and this device's name.
private struct JoinOrg: View {
    @Bindable var model: JoinModel
    let org: OrgPreview
    /// The org's key matched the one that came with the code; otherwise the person compares
    /// its fingerprint by eye.
    let verified: Bool

    var body: some View {
        Form {
            Section {
                HStack(spacing: 14) {
                    Avatar(id: org.fingerprint, name: org.name, size: 52)
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Join \(org.name)")
                            .font(.heading(26))
                            .accessibilityAddTraits(.isHeader)
                        Text(org.host)
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                    }
                }
                .padding(.vertical, 6)
            }
            Section {
                if verified {
                    Label {
                        Text("The org’s key matches the one in the code.")
                    } icon: {
                        Image(systemName: "checkmark.seal.fill").foregroundStyle(Brand.green)
                    }
                } else {
                    VStack(alignment: .leading, spacing: 10) {
                        Text("Check that this is the key fingerprint you were given:")
                        Text(verbatim: Fingerprint.grouped(org.fingerprint))
                            .font(.system(.footnote, design: .monospaced).weight(.medium))
                            .lineSpacing(5)
                            .textSelection(.enabled)
                            .accessibilityLabel(Fingerprint.spoken(org.fingerprint))
                    }
                    Toggle("It matches", isOn: $model.matches)
                        .accessibilityIdentifier("matches")
                }
            }
            Section {
                TextField(deviceNameTitle, text: $model.deviceName)
            } header: {
                Text(verbatim: deviceNameTitle)
            } footer: {
                Text("It shows in your list of devices.")
            }
            if let failure = model.failure {
                Section { JoinFailure(text: failure) }
            }
        }
        .modifier(ReadableForm())
        .navigationTitle(org.name)
        .navigationBarTitleDisplayMode(.inline)
        .navigationBarBackButtonHidden()
        .toolbar {
            ToolbarItem(placement: .topBarLeading) {
                Button("Back") { model.back() }
                    .disabled(model.busy)
            }
            ToolbarItem(placement: .confirmationAction) {
                if model.busy {
                    ProgressView()
                } else {
                    Button("Join") { Task { await model.join() } }
                        .disabled(!model.canJoin)
                }
            }
        }
    }
}

/// A form no wider than reads well, in the middle of a wide window, such as a whole iPad's.
private struct ReadableForm: ViewModifier {
    @State private var width: CGFloat = 0

    func body(content: Content) -> some View {
        content
            // None of its own in a narrow window, where the system's margins are right.
            .contentMargins(.horizontal, width > 680 ? (width - 640) / 2 : nil, for: .scrollContent)
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
    }
}

/// Why the last step failed.
private struct JoinFailure: View {
    let text: String

    var body: some View {
        Label {
            Text(verbatim: text)
        } icon: {
            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(Brand.red)
        }
        .font(.callout)
    }
}

/// The camera, reading an invitation's QR code: what it holds goes to `found`, once.
private struct InvitationScanner: View {
    let found: (String) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Group {
                if DataScannerViewController.isAvailable {
                    Scanner(found: found)
                        .ignoresSafeArea()
                } else {
                    ContentUnavailableView("The Camera Is Not Available", systemImage: "camera", description: Text("Allow \(Product.name) to use the camera in Settings, or type the details instead."))
                }
            }
            .navigationTitle("Scan an Invitation")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
            }
        }
    }

    private struct Scanner: UIViewControllerRepresentable {
        let found: (String) -> Void

        func makeUIViewController(context: Context) -> DataScannerViewController {
            let scanner = DataScannerViewController(recognizedDataTypes: [.barcode(symbologies: [.qr])], qualityLevel: .balanced, isHighlightingEnabled: true)
            scanner.delegate = context.coordinator
            try? scanner.startScanning()
            return scanner
        }

        func updateUIViewController(_ scanner: DataScannerViewController, context: Context) {}

        static func dismantleUIViewController(_ scanner: DataScannerViewController, coordinator: Coordinator) {
            scanner.stopScanning()
        }

        func makeCoordinator() -> Coordinator {
            Coordinator(found: found)
        }

        final class Coordinator: NSObject, DataScannerViewControllerDelegate {
            private let found: (String) -> Void
            private var done = false

            init(found: @escaping (String) -> Void) {
                self.found = found
            }

            func dataScanner(_ scanner: DataScannerViewController, didAdd items: [RecognizedItem], allItems: [RecognizedItem]) {
                for item in items {
                    guard !done, case .barcode(let code) = item, let text = code.payloadStringValue, JoinModel.looksLikeLink(text) else { continue }
                    done = true
                    found(text)
                }
            }
        }
    }
}
#endif
