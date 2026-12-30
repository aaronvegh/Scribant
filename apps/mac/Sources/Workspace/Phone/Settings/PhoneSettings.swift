#if os(iOS)
import SwiftUI
import UIKit

/// Settings on the iPhone and iPad (mocked in spikes/6-native-mac/iOS, approved by Aaron on
/// 2026-12-22), as the Mac's Settings window laid out as iOS's own Settings: a sheet, opened
/// from the person's mark on Home or from Settings… in the org's menu atop every app. The
/// Mac's tabs are rows that push their panes: Appearance, Notifications, Mail and Devices.
/// Updates are the App Store's, and text follows the size set in the device's own Settings
/// (Dynamic Type), in place of the Mac's text size. What is an org's is set one org at a time,
/// chosen at the top once there are two (spec 9.4).
struct PhoneSettings: View {
    enum Pane: String, Hashable {
        case appearance, notifications, mail, devices
    }

    @Environment(Session.self) private var session
    @Environment(Org.self) private var shown
    @Environment(\.dismiss) private var dismiss
    /// The org whose settings show: the window's, until another is chosen.
    @State private var chosen: String?
    /// The person is asked whether to take the org off this device.
    @State private var removing = false
    /// Why it could not be taken off.
    @State private var failure: String?

    private var org: Org {
        chosen.flatMap { id in session.entered.first { $0.id == id } } ?? shown
    }

    var body: some View {
        let org = org
        NavigationStack {
            List {
                Section {
                    HStack(spacing: 14) {
                        Avatar(id: org.account.user, name: org.account.userName, size: 56)
                        VStack(alignment: .leading, spacing: 4) {
                            Text(verbatim: org.account.userName)
                                .font(.heading(22))
                            HStack(spacing: 6) {
                                OrgMark(org: org, size: 16)
                                Text(verbatim: org.name)
                                    .font(.system(size: 15))
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                    .padding(.vertical, 4)
                    .accessibilityElement(children: .combine)
                    if session.entered.count > 1 {
                        Picker("Organisation", selection: Binding(get: { org.id }, set: { chosen = $0 })) {
                            ForEach(session.entered) { other in
                                Text(verbatim: other.name).tag(other.id)
                            }
                        }
                    }
                } footer: {
                    if session.entered.count > 1 {
                        Text("Notifications, Mail, Devices and the sidebar’s colour are set for each organisation.")
                    }
                }
                Section {
                    row(.appearance, "Appearance", "paintpalette.fill", Brand.plum)
                    row(.notifications, "Notifications", "bell.badge.fill", Brand.red)
                    row(.mail, "Mail", "envelope.fill", Brand.green)
                    row(.devices, "Devices", "laptopcomputer.and.iphone", Color(hex: 0x3E4A5C))
                }
                Section {
                    LabeledContent("Version", value: Self.version)
                } footer: {
                    Text("Updates come from the App Store.")
                }
                Section {
                    Button(role: .destructive) { removing = true } label: {
                        Text(verbatim: OrgRemoval.command(org: org.name))
                    }
                    .foregroundStyle(.red)
                    .accessibilityIdentifier("remove-org")
                }
            }
            .modifier(RemovesOrg(org: org, asking: $removing, failure: $failure) {
                // The window's own org gone, the sheet over it goes too.
                if org.id == shown.id { dismiss() } else { chosen = nil }
            })
            .navigationTitle("Settings")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done", systemImage: "checkmark") { dismiss() }
                }
            }
            .navigationDestination(for: Pane.self) { pane in
                Group {
                    switch pane {
                    case .appearance: PhoneAppearanceSettings()
                    case .notifications: PhoneNotificationSettings()
                    case .mail: PhoneMailSettings()
                    case .devices: PhoneDevicesSettings()
                    }
                }
                .environment(org)
                .environment(\.org, org)
                .environment(org.mail)
                .environment(org.chat)
                .environment(org.names)
                .task(id: org.id) { await org.start(.mail) }
            }
        }
        .tint(Brand.tint)
    }

    private func row(_ pane: Pane, _ title: LocalizedStringKey, _ symbol: String, _ colour: Color) -> some View {
        NavigationLink(value: pane) {
            Label {
                Text(title)
            } icon: {
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .fill(colour.gradient)
                    .frame(width: 30, height: 30)
                    .overlay {
                        Image(systemName: symbol)
                            .font(.system(size: 15, weight: .semibold))
                            .foregroundStyle(.white)
                    }
            }
        }
    }

    /// This build's version and its build, as the App Store names them.
    static var version: String {
        let info = Bundle.main.infoDictionary
        let version = info?["CFBundleShortVersionString"] as? String ?? "?"
        let build = info?["CFBundleVersion"] as? String ?? "?"
        return "\(version) (\(build))"
    }
}

/// Asks before an org is taken off this device, and says so if it could not be.
private struct RemovesOrg: ViewModifier {
    let org: Org
    @Binding var asking: Bool
    @Binding var failure: String?
    /// It is about to go.
    let leaving: () -> Void
    @Environment(Session.self) private var session

    func body(content: Content) -> some View {
        let said = OrgRemoval.words(org: org.name, pending: org.account.pending)
        content
            .alert(Text(verbatim: said.title), isPresented: $asking) {
                Button("Remove", role: .destructive) {
                    Task {
                        do {
                            try await session.remove(org)
                            leaving()
                        } catch {
                            failure = error.said
                        }
                    }
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text(verbatim: said.body)
            }
            .alert("“\(org.name)” Couldn’t Be Removed", isPresented: Binding(get: { failure != nil }, set: { if !$0 { failure = nil } })) {
                Button("OK", role: .cancel) {}
            } message: {
                Text(verbatim: failure ?? "")
            }
    }
}

/// Light or Dark, and the org's sidebar colour. Text follows the size set in the device's own
/// Settings.
private struct PhoneAppearanceSettings: View {
    @Environment(\.org) private var org
    @AppStorage(AppearanceMode.key) private var mode = AppearanceMode.automatic
    @AppStorage(SidebarColours.sharedKey) private var sharedColour = SidebarColour.plum
    @AppStorage(SidebarColours.key) private var colours = SidebarColours()

    private var colour: Binding<SidebarColour> {
        Binding(
            get: { org.flatMap { colours[$0.id] } ?? sharedColour },
            set: { chosen in
                if let org { colours[org.id] = chosen } else { sharedColour = chosen }
            }
        )
    }

    var body: some View {
        List {
            Section {
                Picker("Appearance", selection: $mode) {
                    ForEach(AppearanceMode.allCases) { Text($0.title).tag($0) }
                }
                .pickerStyle(.segmented)
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets())
            } footer: {
                Text(verbatim: ThisDevice.says(
                    mac: "",
                    pad: String(localized: "Automatic follows your iPad. Text follows the size chosen in the iPad’s Settings, under Display & Brightness."),
                    phone: String(localized: "Automatic follows your iPhone. Text follows the size chosen in the iPhone’s Settings, under Display & Brightness.")
                ))
            }
            Section {
                HStack(spacing: 0) {
                    ForEach(SidebarColour.allCases) { choice in
                        let chosen = colour.wrappedValue == choice
                        Button { colour.wrappedValue = choice } label: {
                            Circle()
                                .fill(choice.fill)
                                .frame(width: 34, height: 34)
                                .padding(4)
                                .overlay {
                                    if chosen { Circle().strokeBorder(Brand.tint, lineWidth: 2.5) }
                                }
                        }
                        .buttonStyle(.plain)
                        .frame(maxWidth: .infinity)
                        .accessibilityLabel(choice.title)
                        .accessibilityAddTraits(chosen ? .isSelected : [])
                    }
                }
                .padding(.vertical, 4)
            } header: {
                Text("Sidebar Colour")
            } footer: {
                Text("Each organisation has a colour of its own, to tell them apart.")
            }
        }
        .navigationTitle("Appearance")
    }
}

/// What the person is notified of in the org, and when: their level, quiet hours, and whether
/// this device alerts (spec 8.6; decisions 0033, 0078).
private struct PhoneNotificationSettings: View {
    @Environment(Org.self) private var org
    @Environment(Session.self) private var session
    @Environment(\.scenePhase) private var phase
    @State private var preferences = NotificationPreferences()
    /// Whether the person turned the app's alerts off in the device's Settings: asked again
    /// each time the app comes forward, as they may have been there to change it.
    @State private var turnedOff = false

    var body: some View {
        Group {
            if preferences.ready {
                form
            } else if let failure = preferences.failure {
                ContentUnavailableView("Notification Settings Couldn’t Be Read", systemImage: "bell.slash", description: Text(verbatim: failure))
            } else {
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .navigationTitle("Notifications")
        .task(id: org.id) { await preferences.use(org.core, org.account) }
        .onChange(of: phase, initial: true) { _, phase in
            guard phase == .active else { return }
            Task { turnedOff = await SystemAlerts.shared?.turnedOff() ?? false }
        }
    }

    private var form: some View {
        let others = session.orgs.filter { $0.id != org.id }.map(\.name)
        return List {
            if turnedOff {
                Section {
                    VStack(alignment: .leading, spacing: 6) {
                        Label(ThisDevice.says(mac: "", pad: String(localized: "Alerts are off on this iPad"), phone: String(localized: "Alerts are off on this iPhone")), systemImage: "bell.slash.fill")
                            .bold()
                        Text("Notifications are still kept and listed on Home. To see them as they come, allow them in Settings.")
                            .font(.system(size: 15))
                            .foregroundStyle(.secondary)
                        Button("Open Settings") { SystemAlerts.openSystemSettings() }
                            .padding(.top, 2)
                    }
                    .padding(.vertical, 4)
                }
            }
            Section {
                Picker("Notify me about", selection: Binding(get: { preferences.level ?? .mentions }, set: { preferences.choose($0) })) {
                    ForEach(NotificationPreferences.Level.allCases) { level in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(Self.title(of: level))
                            Text(Self.note(on: level))
                                .font(.system(size: 14))
                                .foregroundStyle(.secondary)
                        }
                        .tag(level)
                        .accessibilityElement(children: .combine)
                    }
                }
                .pickerStyle(.inline)
                .labelsHidden()
            } header: {
                Text("Notify Me About")
            } footer: {
                Text("Wherever you haven’t chosen otherwise.")
            }
            Section {
                Toggle("Quiet hours", isOn: Binding(get: { preferences.kept?.quietFrom != nil }, set: { preferences.setQuiet($0) }))
                if let kept = preferences.kept, kept.quietFrom != nil {
                    DatePicker("From", selection: Binding(get: { NotificationPreferences.date(kept.quietFrom) }, set: { preferences.setFrom(NotificationPreferences.time($0)) }), displayedComponents: .hourAndMinute)
                    DatePicker("To", selection: Binding(get: { NotificationPreferences.date(kept.quietTo) }, set: { preferences.setTo(NotificationPreferences.time($0)) }), displayedComponents: .hourAndMinute)
                    NavigationLink {
                        PhoneTimeZones(chosen: kept.timeZone ?? "UTC") { preferences.setTimeZone($0) }
                    } label: {
                        LabeledContent("Time Zone", value: Self.place(of: kept.timeZone ?? "UTC"))
                    }
                }
            } footer: {
                Text("During quiet hours, notifications are still kept and listed, but don’t alert.")
            }
            Section {
                Toggle(isOn: Binding(get: { preferences.kept?.thisDeviceMuted ?? false }, set: { preferences.setMuted($0) })) {
                    Text(verbatim: NotificationWords.mute(org: org.name, others: others))
                }
            } footer: {
                Text(verbatim: NotificationWords.muted(others: others))
            }
            if let failure = preferences.failure {
                Section {
                    Label(failure, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red)
                }
            }
        }
    }

    /// A time zone as a person knows it: its city.
    static func place(of zone: String) -> String {
        zone.split(separator: "/").last.map { $0.replacingOccurrences(of: "_", with: " ") } ?? zone
    }

    static func title(of level: NotificationPreferences.Level) -> LocalizedStringKey {
        switch level {
        case .everything: "Everything"
        case .mentions: "Mentions and direct messages"
        case .nothing: "Nothing"
        }
    }

    static func note(on level: NotificationPreferences.Level) -> LocalizedStringKey {
        switch level {
        case .everything: "Every new message in the channels you’ve joined, and all of the below."
        case .mentions: "Messages and mail to you, mentions of you or your groups, @channel and @here, and replies in threads you’re in."
        case .nothing: "Only reminders you set, and when something is shared with you."
        }
    }
}

/// Every time zone the device knows, UTC among them, to choose one, found by its name.
struct PhoneTimeZones: View {
    let chosen: String
    let choose: (String) -> Void
    @State private var filter = ""
    @Environment(\.dismiss) private var dismiss

    private static let zones: [String] = {
        let known = TimeZone.knownTimeZoneIdentifiers
        return known.contains("UTC") ? known : ["UTC"] + known
    }()

    var body: some View {
        List(Self.zones.filter { filter.isEmpty || $0.localizedCaseInsensitiveContains(filter.replacingOccurrences(of: " ", with: "_")) }, id: \.self) { zone in
            Button {
                choose(zone)
                dismiss()
            } label: {
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: PhoneNotificationSettings.place(of: zone))
                        Text(verbatim: zone)
                            .font(.system(size: 14))
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    if zone == chosen {
                        Image(systemName: "checkmark").foregroundStyle(Brand.tint)
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityAddTraits(zone == chosen ? .isSelected : [])
        }
        .searchable(text: $filter, prompt: Text("City or region"))
        .navigationTitle("Time Zone")
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// The person's devices in the org (spec 5.3; decisions 0136, 0137): this one first, another
/// signed out by a swipe once they confirm, and a code for the next.
private struct PhoneDevicesSettings: View {
    @Environment(Org.self) private var org
    @State private var model = DevicesModel()
    @State private var signingOut: DevicesModel.Device?

    var body: some View {
        List {
            Section {
                if let devices = model.devices {
                    ForEach(devices) { device in
                        row(device)
                            .swipeActions {
                                if !device.current {
                                    Button("Sign Out", role: .destructive) { signingOut = device }
                                }
                            }
                            .contextMenu {
                                if !device.current {
                                    Button("Sign Out…", systemImage: "rectangle.portrait.and.arrow.right", role: .destructive) { signingOut = device }
                                }
                            }
                    }
                } else if model.failure == nil {
                    ProgressView().frame(maxWidth: .infinity)
                }
            } header: {
                Text("Your Devices in \(org.name)")
            } footer: {
                Text("Swipe to sign out a device you no longer have. It can never connect again.")
            }
            Section {
                Button("Add a Device…", systemImage: "qrcode") { Task { await model.add() } }
            } footer: {
                Text("Use \(Product.name) on another iPhone, iPad or Mac. This shows a code for the new device to scan.")
            }
            if let failure = model.failure {
                Section {
                    Label(failure, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red)
                }
            }
        }
        .navigationTitle("Devices")
        .task(id: org.id) { await model.use(org.core, org.account) }
        .sheet(isPresented: Binding(get: { model.offer != nil }, set: { if !$0 { model.done() } })) {
            if let offer = model.offer { PhoneAddDevice(offer: offer) { model.done() } }
        }
        .confirmationDialog(
            Text("Sign out “\(signingOut?.name ?? "")”?"),
            isPresented: Binding(get: { signingOut != nil }, set: { if !$0 { signingOut = nil } }),
            titleVisibility: .visible,
            presenting: signingOut
        ) { device in
            Button("Sign Out", role: .destructive) { Task { await model.signOut(device) } }
            Button("Cancel", role: .cancel) {}
        } message: { _ in
            Text("It can never connect again. To use it again, add it as a new device.")
        }
    }

    private func row(_ device: DevicesModel.Device) -> some View {
        Label {
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: device.name)
                Text(verbatim: DevicesModel.used(device))
                    .font(.system(size: 15))
                    .foregroundStyle(.secondary)
            }
        } icon: {
            Image(systemName: DevicesModel.symbol(device))
                .foregroundStyle(Brand.tint)
        }
        .accessibilityElement(children: .combine)
    }
}

/// The code a new device scans, or types, to join as this person (decision 0136).
struct PhoneAddDevice: View {
    let offer: DevicesModel.Offer
    let done: () -> Void

    var body: some View {
        NavigationStack {
            List {
                Section {
                    VStack(spacing: 14) {
                        QRCode(modules: offer.modules)
                            .frame(width: 220, height: 220)
                            .padding(12)
                            .background(.white, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                            .accessibilityLabel("A code for your new device to scan")
                        Text("On the new device, open \(Product.name) and choose Scan an Invitation, then point its camera at this code.")
                            .multilineTextAlignment(.center)
                        // Counted again as it runs, from now.
                        TimelineView(.periodic(from: .now, by: 30)) { context in
                            let minutes = DevicesModel.minutes(left: offer, now: context.date)
                            Text("The code works for \(minutes) more minutes, once.")
                                .font(.system(size: 15))
                                .foregroundStyle(.secondary)
                        }
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 8)
                }
                Section("Or Type These on the New Device") {
                    LabeledContent("Address") { Text(verbatim: offer.address).textSelection(.enabled) }
                    LabeledContent("Code") { Text(verbatim: offer.code).monospaced().textSelection(.enabled) }
                    LabeledContent("Key fingerprint") {
                        Text(verbatim: DevicesModel.grouped(offer.fingerprint))
                            .monospaced()
                            .multilineTextAlignment(.trailing)
                            .textSelection(.enabled)
                    }
                }
            }
            .navigationTitle("Add a Device")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done", systemImage: "checkmark", action: done)
                }
            }
        }
    }
}
#endif
