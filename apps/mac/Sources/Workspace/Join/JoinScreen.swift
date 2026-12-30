#if os(macOS)
import SwiftUI

/// Joining an org: what a Mac that is in no org shows in place of an app's window, and the
/// window that adds one more. Beside it, whose app this is and where a code comes from.
struct JoinScreen: View {
    private let session: Session
    @State private var model: JoinModel
    /// What Cancel does, while one more org is being added.
    private let cancel: (() -> Void)?

    /// `adding` while this Mac is in an org already; `joined` is told the org joined.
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
        JoinFrame {
            switch model.step {
            case .details:
                JoinDetails(model: model)
            case .org(let org, _, _, let expected):
                JoinOrg(model: model, org: org, verified: expected != nil)
            }
        }
        .environment(\.joinCancel, cancel)
        // A link opened from outside the app: straight to its org.
        .task(id: session.link) {
            guard let link = session.link else { return }
            session.link = nil
            await model.follow(link)
        }
    }
}

/// Joining's window: whose app this is, and beside it a page.
private struct JoinFrame<Page: View>: View {
    @ViewBuilder let page: Page

    var body: some View {
        HStack(spacing: 0) {
            JoinAside()
                .frame(width: 300)
            Group { page }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Brand.paper)
        }
        .tint(Brand.tint)
        .frame(minWidth: 820, minHeight: 560)
        .toolbar(removing: .title)
    }
}

/// What a window shows of an org that approves each new device, while this Mac waits (spec
/// 5.3, 10.2), in place of the org's apps: the Mac holds nothing of the org yet. Once an Owner
/// or Admin has approved it the account says so, and the window shows the org.
struct WaitingScreen: View {
    private let org: Org
    /// The name this Mac asked to join with.
    private let device: String
    @State private var model: WaitingModel
    /// The person is asked whether to take the request back.
    @State private var asking = false

    init(session: Session, org: Org) {
        self.org = org
        device = session.deviceName(in: org)
        _model = State(initialValue: WaitingModel(core: org.core) { [session, id = org.id] in
            await session.left(id, because: "withdrawn")
        })
    }

    var body: some View {
        let cancelling = ApprovalWords.cancelling(org: org.name)
        JoinFrame {
            JoinPage {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Waiting for Approval")
                        .font(.system(size: 30, weight: .bold, design: .serif))
                        .accessibilityAddTraits(.isHeader)
                    Text(verbatim: ApprovalWords.approves(org: org.name))
                        .font(.system(size: 14))
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                JoinDevice(name: device)
                HStack(spacing: 10) {
                    ProgressView().controlSize(.small)
                    Text(verbatim: ApprovalWords.opens(org: org.name))
                        .font(.system(size: 13.5))
                        .fixedSize(horizontal: false, vertical: true)
                }
                .accessibilityElement(children: .combine)
                Text(verbatim: ApprovalWords.hurry)
                    .font(.system(size: 13))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                if let failure = model.failure { JoinFailure(text: failure) }
                HStack {
                    Button("Cancel Request…") { asking = true }
                        .controlSize(.large)
                        .help(Text(verbatim: ApprovalWords.stops))
                        .disabled(model.busy)
                    if model.busy { ProgressView().controlSize(.small) }
                    Spacer()
                }
            }
        }
        .alert(Text(verbatim: cancelling.title), isPresented: $asking) {
            Button("Cancel Request", role: .destructive) {
                Task { await model.cancel() }
            }
            Button("Keep Waiting", role: .cancel) {}
        } message: {
            Text(verbatim: cancelling.body)
        }
    }
}

/// What a window shows once its org has gone: why, and what the person can do next.
struct OrgGoneScreen: View {
    let gone: OrgGone
    /// The person has read it.
    let done: () -> Void

    var body: some View {
        switch gone.why {
        case .turnedDown: NotApprovedScreen(turnedDown: gone, startAgain: done)
        case .demoEnded: DemoEndedScreen(org: gone.org, join: done)
        }
    }
}

/// What a window shows once a demo has ended (decision 0198): nothing of it is kept.
private struct DemoEndedScreen: View {
    let org: String
    let join: () -> Void
    @Environment(\.openURL) private var openURL

    var body: some View {
        JoinFrame {
            JoinPage {
                VStack(alignment: .leading, spacing: 6) {
                    Text(verbatim: DemoWords.ended)
                        .font(.system(size: 30, weight: .bold, design: .serif))
                        .accessibilityAddTraits(.isHeader)
                    Text(verbatim: DemoWords.deleted(org: org))
                        .font(.system(size: 14))
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                VStack(alignment: .leading, spacing: 12) {
                    Button("Start Another Demo") { opens(Product.tryPage, with: openURL) }
                    Button("Set Up Your Own Server") { opens(Product.installPage, with: openURL) }
                    Text(verbatim: DemoWords.opensSite)
                        .font(.system(size: 12.5))
                        .foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
                .foregroundStyle(Brand.tint)
                .padding(18)
                .frame(maxWidth: .infinity, alignment: .leading)
                .card()
                HStack {
                    Text("If someone sent you an invitation:")
                        .font(.system(size: 13))
                        .foregroundStyle(.secondary)
                    Spacer()
                    Button("Join a Team", action: join)
                        .controlSize(.large)
                }
            }
        }
    }
}

/// What a window shows once an org has turned this Mac down (spec 5.3, 10.2): the account has
/// gone, and nothing of the org is kept. Start Again leads back to joining.
private struct NotApprovedScreen: View {
    let turnedDown: OrgGone
    let startAgain: () -> Void

    var body: some View {
        JoinFrame {
            JoinPage {
                VStack(alignment: .leading, spacing: 6) {
                    Text(verbatim: ApprovalWords.notApproved)
                        .font(.system(size: 30, weight: .bold, design: .serif))
                        .accessibilityAddTraits(.isHeader)
                    Text(verbatim: ApprovalWords.turnedDown(org: turnedDown.org))
                        .font(.system(size: 14))
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                JoinDevice(name: turnedDown.device)
                JoinFailure(text: ApprovalWords.mistake)
                HStack {
                    Spacer()
                    Button("Start Again", action: startAgain)
                        .buttonStyle(.borderedProminent)
                        .tint(Brand.plum)
                        .controlSize(.large)
                        .keyboardShortcut(.defaultAction)
                }
            }
        }
    }
}

/// This Mac, as the org's Owners and Admins see it among the org's devices.
private struct JoinDevice: View {
    let name: String

    var body: some View {
        HStack(spacing: 14) {
            Image(systemName: ApprovalWords.symbol)
                .font(.system(size: 26))
                .foregroundStyle(Brand.tint)
                .frame(width: 44)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                Text(verbatim: name)
                    .font(.system(size: 15, weight: .semibold))
                Text(verbatim: ApprovalWords.platform)
                    .font(.system(size: 12.5))
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
        }
        .padding(18)
        .card()
        .accessibilityElement(children: .combine)
    }
}

/// Beside the form: whose app this is, and where a code comes from.
private struct JoinAside: View {
    @AppStorage("sidebarColour") private var colour = SidebarColour.plum

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Spacer().frame(height: 28)
            Wordmark(height: 42, onDark: true)
            Text("A secure workspace for your team: chat, mail, documents and issues, on your own server.")
                .font(.system(size: 14))
                .opacity(0.8)
                .fixedSize(horizontal: false, vertical: true)
            Spacer()
            VStack(alignment: .leading, spacing: 14) {
                Text("Where a code comes from")
                    .textCase(.uppercase)
                    .font(.system(size: 11, weight: .semibold))
                    .kerning(0.6)
                    .opacity(0.55)
                    .accessibilityAddTraits(.isHeader)
                way("envelope.fill", "An invitation from your team. Opening its link on this Mac fills everything in.")
                way("laptopcomputer.and.iphone", "Another of your devices: there, open Settings, then Devices, and choose Add a Device.")
            }
            Spacer().frame(height: 12)
        }
        .padding(.horizontal, 24)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .foregroundStyle(Brand.cream)
        .background(colour.fill.ignoresSafeArea())
        .environment(\.colorScheme, .dark)
    }

    private func way(_ symbol: String, _ text: LocalizedStringKey) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Image(systemName: symbol)
                .font(.system(size: 13, weight: .semibold))
                .frame(width: 22)
                .opacity(0.8)
                .accessibilityHidden(true)
            Text(text)
                .font(.system(size: 13))
                .opacity(0.85)
                .fixedSize(horizontal: false, vertical: true)
        }
    }
}

extension EnvironmentValues {
    /// What Cancel does, while one more org is being added; none at the first.
    @Entry var joinCancel: (() -> Void)?
}

/// The first step: the org's address and the code.
private struct JoinDetails: View {
    @Bindable var model: JoinModel
    @FocusState private var focused: Field?
    @Environment(\.joinCancel) private var cancel
    @Environment(\.openURL) private var openURL

    private enum Field { case address, code }

    var body: some View {
        JoinPage {
            VStack(alignment: .leading, spacing: 6) {
                Text(model.adding ? "Add an organisation" : "Join your team")
                    .font(.system(size: 30, weight: .bold, design: .serif))
                    .accessibilityAddTraits(.isHeader)
                Group {
                    if model.adding {
                        Text("Type its address and the code you were given, or paste an invitation’s link. \(model.others.formatted(.list(type: .and))) stays on this Mac as it is.")
                    } else {
                        Text("Type the address and the code you were given, or paste an invitation’s link.")
                    }
                }
                .font(.system(size: 14))
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            }
            VStack(alignment: .leading, spacing: 14) {
                JoinField(title: "Address") {
                    TextField("Address", text: $model.address, prompt: Text(verbatim: "scribant.example.com"))
                        .textContentType(.URL)
                        .autocorrectionDisabled()
                        .focused($focused, equals: .address)
                }
                JoinField(title: "Code") {
                    TextField("Code", text: $model.code, prompt: Text(verbatim: "XXXXX-XXXXX-XXXXX-XXXXX"))
                        .font(.system(size: 15, design: .monospaced))
                        .autocorrectionDisabled()
                        .focused($focused, equals: .code)
                }
                Toggle(model.adding ? "This organisation runs its own certificate authority" : "My organisation runs its own certificate authority", isOn: $model.ownAuthority)
                    .toggleStyle(.checkbox)
                    .font(.system(size: 13))
                if model.ownAuthority {
                    JoinField(title: "Its certificate (PEM)") {
                        TextEditor(text: $model.certificate)
                            .font(.system(size: 12, design: .monospaced))
                            .scrollContentBackground(.hidden)
                            .autocorrectionDisabled()
                            .frame(height: 96)
                            .accessibilityLabel("Its certificate (PEM)")
                    }
                }
            }
            .padding(18)
            .card()
            if let failure = model.failure { JoinFailure(text: failure) }
            HStack {
                if let cancel {
                    Button("Cancel", action: cancel)
                        .controlSize(.large)
                        .keyboardShortcut(.cancelAction)
                }
                Spacer()
                if model.busy { ProgressView().controlSize(.small) }
                Button("Continue") {
                    Task { await model.find() }
                }
                .buttonStyle(.borderedProminent)
                .tint(Brand.plum)
                .controlSize(.large)
                .keyboardShortcut(.defaultAction)
                .disabled(!model.canContinue)
            }
            if !model.adding {
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 6) {
                        Text("No invitation?").fontWeight(.semibold)
                        Button("Try a Demo") { opens(Product.tryPage, with: openURL) }
                            .buttonStyle(.plain)
                            .foregroundStyle(Brand.tint)
                    }
                    Text(verbatim: DemoWords.gives)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .font(.system(size: 13))
            }
        }
        .onAppear { focused = .address }
        // An invitation's link pasted where the address or the code goes is followed.
        .onChange(of: model.address) { _, text in pasted(text) }
        .onChange(of: model.code) { _, text in pasted(text) }
    }

    private func pasted(_ text: String) {
        guard JoinModel.looksLikeLink(text) else { return }
        Task { await model.paste(text) }
    }
}

/// The second step: the org found, its key, and this Mac's name.
private struct JoinOrg: View {
    @Bindable var model: JoinModel
    let org: OrgPreview
    /// The org's key matched the one that came with the code; otherwise the person compares
    /// its fingerprint by eye.
    let verified: Bool

    var body: some View {
        JoinPage {
            HStack(spacing: 14) {
                Avatar(id: org.fingerprint, name: org.name, size: 52)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Join \(org.name)")
                        .font(.system(size: 30, weight: .bold, design: .serif))
                        .accessibilityAddTraits(.isHeader)
                    Text(org.host)
                        .font(.system(size: 14))
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                }
            }
            if verified {
                HStack(spacing: 10) {
                    Image(systemName: "checkmark.seal.fill")
                        .font(.system(size: 20))
                        .foregroundStyle(Brand.green)
                        .accessibilityHidden(true)
                    Text("The org’s key matches the one in the code.")
                        .font(.system(size: 14))
                }
                .padding(18)
                .frame(maxWidth: .infinity, alignment: .leading)
                .card()
            } else {
                VStack(alignment: .leading, spacing: 10) {
                    Text("Check that this is the key fingerprint you were given:")
                        .font(.system(size: 13.5))
                    Text(verbatim: Fingerprint.grouped(org.fingerprint))
                        .font(.system(size: 14, weight: .medium, design: .monospaced))
                        .lineSpacing(5)
                        .textSelection(.enabled)
                        .fixedSize()
                        .accessibilityLabel(Fingerprint.spoken(org.fingerprint))
                    Toggle("It matches", isOn: $model.matches)
                        .toggleStyle(.checkbox)
                        .font(.system(size: 13.5, weight: .medium))
                }
                .padding(18)
                .frame(maxWidth: .infinity, alignment: .leading)
                .card()
            }
            VStack(alignment: .leading, spacing: 6) {
                JoinField(title: "This Mac’s name") {
                    TextField("This Mac’s name", text: $model.deviceName)
                }
                Text("It shows in your list of devices.")
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
            }
            .padding(18)
            .card()
            if let failure = model.failure { JoinFailure(text: failure) }
            HStack {
                Button("Back") { model.back() }
                    .controlSize(.large)
                    .disabled(model.busy)
                Spacer()
                if model.busy { ProgressView().controlSize(.small) }
                Button("Join \(org.name)") {
                    Task { await model.join() }
                }
                .buttonStyle(.borderedProminent)
                .tint(Brand.plum)
                .controlSize(.large)
                .keyboardShortcut(.defaultAction)
                .disabled(!model.canJoin)
            }
        }
    }
}

#endif
/// An org key's fingerprint, as people compare it.
enum Fingerprint {
    private static func groups(_ fingerprint: String) -> [String] {
        stride(from: 0, to: fingerprint.count, by: 4).map { String(fingerprint.dropFirst($0).prefix(4)) }
    }

    /// In groups of four, eight to a line.
    static func grouped(_ fingerprint: String) -> String {
        let groups = groups(fingerprint)
        return stride(from: 0, to: groups.count, by: 8)
            .map { groups[$0..<min($0 + 8, groups.count)].joined(separator: " ") }
            .joined(separator: "\n")
    }

    /// For VoiceOver: each character by itself, with a pause between groups.
    static func spoken(_ fingerprint: String) -> String {
        groups(fingerprint).map { $0.map(String.init).joined(separator: " ") }.joined(separator: ", ")
    }
}
#if os(macOS)

/// A step's page: its parts in a column of a width that reads well.
private struct JoinPage<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) { content }
                .frame(maxWidth: 440, alignment: .leading)
                .padding(.horizontal, 40)
                .padding(.vertical, 36)
                .frame(maxWidth: .infinity)
        }
        .scrollBounceBehavior(.basedOnSize)
    }
}

/// A field with its name above it.
private struct JoinField<Content: View>: View {
    let title: LocalizedStringKey
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(title)
                .font(.system(size: 12.5, weight: .semibold))
                .accessibilityHidden(true)
            content
                .textFieldStyle(.plain)
                .labelsHidden()
                // A plain field with its label hidden has no name of its own to read out.
                .accessibilityLabel(title)
                .font(.system(size: 15))
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
                .background(Brand.paper, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(Brand.line))
        }
    }
}

/// Why a step went no further.
private struct JoinFailure: View {
    let text: String

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(Brand.red)
                .accessibilityHidden(true)
            Text(verbatim: text)
                .font(.system(size: 13.5))
                .fixedSize(horizontal: false, vertical: true)
                .textSelection(.enabled)
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Brand.red.opacity(0.09), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Brand.red.opacity(0.35)))
        .onAppear {
            AccessibilityNotification.Announcement(text).post()
        }
        .onChange(of: text) { _, text in
            AccessibilityNotification.Announcement(text).post()
        }
    }
}
#endif
