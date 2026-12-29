#if os(macOS)
import SwiftUI

/// The app's settings: one window for every app, a tab for each that has something to set.
/// What belongs to an org, its sidebar's colour, its notifications, its mail and its devices,
/// is set one org at a time, chosen in the window's top-right corner (spec 9.4).
struct SettingsWindow: View {
    @Environment(Session.self) private var session
    /// Which tab shows. Kept, so that the window opens where it was, and so that an app can
    /// open it on its own tab.
    @AppStorage(SettingsTab.key) private var tab = SettingsTab.appearance
    /// The org whose settings show, kept; the one last in front until one is chosen.
    @AppStorage("settings.org") private var chosen = ""

    /// One this Mac has been let into: one it waits to be approved for has no settings yet.
    private var org: Org? {
        let shown = session.entered.first { $0.id == chosen } ?? session.front
        return shown?.waiting == true ? nil : shown
    }

    var body: some View {
        TabView(selection: $tab) {
            Tab("Appearance", systemImage: "paintpalette", value: SettingsTab.appearance) {
                AppearanceSettings(org: session.state == .ready ? org : nil)
            }
            Tab("Notifications", systemImage: "bell.badge", value: SettingsTab.notifications) {
                inOrg("bell.badge", "Join your team in one of the app’s windows, then choose what you’re notified of here.") {
                    NotificationSettingsPane()
                }
            }
            Tab("Mail", systemImage: "envelope", value: SettingsTab.mail) {
                inOrg("envelope", "Join your team in one of the app’s windows, then set up your mail here.") {
                    MailSettingsPane()
                }
            }
            Tab("Devices", systemImage: "laptopcomputer.and.iphone", value: SettingsTab.devices) {
                inOrg("laptopcomputer.and.iphone", "Join your team in one of the app’s windows, then add your other devices here.") {
                    DevicesSettingsPane()
                }
            }
            Tab("Updates", systemImage: "arrow.down.circle", value: SettingsTab.updates) {
                UpdatesSettings(updates: session.updates)
            }
        }
        .tint(Brand.tint)
        .frame(minWidth: 760, idealWidth: 800, minHeight: 560, idealHeight: 600)
        // Which org's settings show, on the tabs that are an org's, once there are two. In the
        // title bar's top-right corner: a toolbar item there makes the tabs an ordinary toolbar.
        .background {
            TitleCorner(shown: tab.isAnOrgs && session.entered.count > 1) {
                Picker("Organisation", selection: Binding(get: { org?.id ?? "" }, set: { chosen = $0 })) {
                    // Names alone: a title bar's menu draws no more of a label.
                    ForEach(session.entered) { org in
                        Text(verbatim: org.name).tag(org.id)
                    }
                }
                .pickerStyle(.menu)
                .labelsHidden()
                .controlSize(.small)
                .fixedSize()
                .help("Whose settings these are")
            }
        }
        .task { await session.start() }
    }

    /// A tab that is about an org: the chosen org's, once this Mac has joined one.
    @ViewBuilder
    private func inOrg(_ symbol: String, _ waiting: LocalizedStringKey, @ViewBuilder content: () -> some View) -> some View {
        if session.state == .ready, let org {
            content()
                .id(org.id)
                .environment(org)
                .environment(\.org, org)
                .environment(org.mail)
                .environment(org.issues)
                .environment(org.chat)
                .task(id: org.account) { await org.start(.mail) }
        } else {
            ContentUnavailableView("Not in an Org Yet", systemImage: symbol, description: Text(waiting))
        }
    }
}

/// Something in its window's top-right corner, across from the window's buttons, while
/// `shown`. Settings' tabs are AppKit's own toolbar, below the title row; a
/// SwiftUI toolbar item beside them would make them an ordinary one, and a titlebar accessory
/// sits at the toolbar's foot.
private struct TitleCorner<Content: View>: NSViewRepresentable {
    let shown: Bool
    @ViewBuilder let content: Content

    func makeNSView(context: Context) -> Placed {
        Placed(hosted: context.coordinator)
    }

    func updateNSView(_ view: Placed, context: Context) {
        let hosted = context.coordinator
        hosted.rootView = AnyView(content)
        if hosted.isHidden == shown { hosted.isHidden = !shown }
    }

    func makeCoordinator() -> NSHostingView<AnyView> {
        let hosted = NSHostingView(rootView: AnyView(EmptyView()))
        hosted.translatesAutoresizingMaskIntoConstraints = false
        hosted.isHidden = true
        return hosted
    }

    static func dismantleNSView(_ view: Placed, coordinator: NSHostingView<AnyView>) {
        coordinator.removeFromSuperview()
    }

    /// Puts the content in the top-right corner of the window it is shown in, as far from the
    /// top as from the right.
    final class Placed: NSView {
        let hosted: NSHostingView<AnyView>

        static var inset: CGFloat { 20 }

        init(hosted: NSHostingView<AnyView>) {
            self.hosted = hosted
            super.init(frame: .zero)
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard let row = window?.standardWindowButton(.closeButton)?.superview,
                  hosted.superview !== row else { return }
            hosted.removeFromSuperview()
            row.addSubview(hosted)
            NSLayoutConstraint.activate([
                hosted.topAnchor.constraint(equalTo: row.topAnchor, constant: Self.inset),
                hosted.trailingAnchor.constraint(equalTo: row.trailingAnchor, constant: -Self.inset),
            ])
        }
    }
}

enum SettingsTab: String {
    case appearance, notifications, mail, devices, updates

    /// Whether the tab sets what belongs to an org.
    var isAnOrgs: Bool {
        [.appearance, .notifications, .mail, .devices].contains(self)
    }

    static let key = "settings.tab"
}

/// A tab's settings, grouped as System Settings groups its own.
struct SettingsForm<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        Form { content }
            .formStyle(.grouped)
    }
}

/// What a group of settings is for, under it.
struct SettingsNote: View {
    let text: LocalizedStringKey

    init(_ text: LocalizedStringKey) {
        self.text = text
    }

    var body: some View {
        Text(text)
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
    }
}

/// A sheet over the settings: its title, its settings grouped as the tab's are, and its buttons.
struct SettingsSheet<Content: View, Buttons: View>: View {
    let title: LocalizedStringKey
    var width: CGFloat = 480
    @ViewBuilder let content: Content
    @ViewBuilder let buttons: Buttons

    var body: some View {
        VStack(spacing: 0) {
            Text(title)
                .font(.headline)
                .padding(.top, 18)
                .accessibilityAddTraits(.isHeader)
            Form { content }
                .formStyle(.grouped)
                .frame(minHeight: 300, idealHeight: 420)
            HStack { buttons }
                .padding(.horizontal, 20)
                .padding(.bottom, 18)
        }
        .frame(width: width)
    }
}

/// A place to type in the settings, framed as a text field is.
struct SettingsEditor: View {
    let title: LocalizedStringKey
    @Binding var text: String
    var height: CGFloat = 130

    var body: some View {
        TextEditor(text: $text)
            .font(.body)
            .scrollContentBackground(.hidden)
            .padding(6)
            .frame(height: height)
            .background(Color(nsColor: .textBackgroundColor), in: RoundedRectangle(cornerRadius: 6, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous).strokeBorder(.separator))
            .accessibilityLabel(title)
    }
}
#endif
