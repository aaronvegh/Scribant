#if os(macOS)
import AppKit
#else
import UIKit
#endif
import Observation
import SwiftUI

/// What the person is notified of in the org, and when (spec 8.6; decisions 0033, 0078): their
/// level wherever they have not chosen otherwise, quiet hours, and whether this Mac alerts.
/// The core keeps them, and they are read live, so a change made on another device shows.
@Observable
final class NotificationPreferences {
    enum Level: String, CaseIterable, Identifiable {
        case everything, mentions, nothing

        var id: String { rawValue }
    }

    /// The settings as the core keeps them: quiet hours as `HH:MM`, in a time zone.
    struct Kept: Codable, Equatable {
        var quietFrom: String?
        var quietTo: String?
        var timeZone: String?
        var thisDeviceMuted: Bool
    }

    private struct Root: Decodable {
        struct Entry: Decodable {
            let id: String
            let parent: String?
        }
        let navigation: [Entry]
    }

    private struct LevelView: Decodable {
        let level: String?
        let inherited: String
    }

    /// The level on the org's root, which every container without its own follows.
    private(set) var level: Level?
    private(set) var kept: Kept?
    var failure: String?

    /// Quiet hours, when they are first turned on: ten at night to seven in the morning
    /// (decision 0078).
    static let quietFrom = "22:00"
    static let quietTo = "07:00"

    private var core: Core?
    private var account: Account?
    private var root: String?
    private var watches: [String] = []
    /// The settings on their way to the core, the last sent.
    @ObservationIgnored private var saving: Task<Void, Never>?
    /// How many changes have not reached the core yet. Until they all have, what the core
    /// says is older than what is shown.
    @ObservationIgnored private var unsent = 0

    var ready: Bool { level != nil && kept != nil }

    /// Follows `account`'s settings through `core`; with no account, shows nothing.
    func use(_ core: Core?, _ account: Account?) async {
        guard let core, let account else {
            reset()
            return
        }
        guard self.account?.id != account.id || self.core !== core else { return }
        reset()
        self.core = core
        self.account = account
        do {
            let settings = try await core.watch(["kind": "notificationSettings"], as: Kept.self) { [weak self] in self?.heard($0) }
            watches.append(settings.id)
            kept = settings.first
            // The org's root, once the directory has come: its level is the person's own.
            let directory = try await core.watch(["kind": "directory"], as: Root?.self) { [weak self] found in
                Task { await self?.found(found) }
            }
            watches.append(directory.id)
            await found(directory.first)
        } catch {
            failure = error.said
        }
    }

    private func found(_ directory: Root?) async {
        guard root == nil, let core, let id = directory?.navigation.first(where: { $0.parent == nil })?.id else { return }
        root = id
        do {
            let level = try await core.watch(["kind": "notificationLevel", "container": id], as: LevelView.self) { [weak self] in
                self?.level = Self.level(of: $0)
            }
            watches.append(level.id)
            self.level = Self.level(of: level.first)
        } catch {
            failure = error.said
        }
    }

    private static func level(of view: LevelView) -> Level {
        Level(rawValue: view.level ?? view.inherited) ?? .mentions
    }

    private func reset() {
        for watch in watches { core?.unwatch(watch) }
        watches = []
        core = nil
        account = nil
        root = nil
        level = nil
        kept = nil
        failure = nil
    }

    func choose(_ level: Level) {
        guard let core, let root, level != self.level else { return }
        self.level = level
        Task {
            do {
                try await core.perform("setNotificationLevel", ["container": root, "level": level.rawValue])
            } catch {
                failure = error.said
            }
        }
    }

    /// Quiet hours on, from ten to seven in this Mac's time zone, or off.
    func setQuiet(_ on: Bool) {
        guard var next = kept else { return }
        next.quietFrom = on ? Self.quietFrom : nil
        next.quietTo = on ? Self.quietTo : nil
        if on, next.timeZone == nil { next.timeZone = TimeZone.current.identifier }
        save(next)
    }

    func setFrom(_ time: String) {
        guard var next = kept, next.quietFrom != nil else { return }
        next.quietFrom = time
        save(next)
    }

    func setTo(_ time: String) {
        guard var next = kept, next.quietTo != nil else { return }
        next.quietTo = time
        save(next)
    }

    func setTimeZone(_ zone: String) {
        guard var next = kept else { return }
        next.timeZone = zone
        save(next)
    }

    func setMuted(_ muted: Bool) {
        guard var next = kept else { return }
        next.thisDeviceMuted = muted
        save(next)
    }

    /// Sends the settings, after any sent before them: each holds all of them, so the last
    /// one changed must arrive last.
    private func save(_ next: Kept) {
        guard let core, next != kept else { return }
        kept = next
        unsent += 1
        let before = saving
        saving = Task {
            await before?.value
            do {
                let settings = try JSONSerialization.jsonObject(with: JSONEncoder().encode(next))
                try await core.perform("setNotificationSettings", ["settings": settings])
            } catch {
                failure = error.said
            }
            unsent -= 1
        }
    }

    /// The settings as the core keeps them, shown once every change made here has reached it.
    private func heard(_ settings: Kept) {
        if unsent == 0 { kept = settings }
    }

    /// `HH:MM` as a time today, for a picker of hours and minutes.
    static func date(_ time: String?) -> Date {
        let parts = (time ?? "").split(separator: ":").compactMap { Int($0) }
        let components = DateComponents(hour: parts.first ?? 0, minute: parts.count > 1 ? parts[1] : 0)
        return Calendar.current.date(from: components) ?? .now
    }

    /// A picked time as `HH:MM`.
    static func time(_ date: Date) -> String {
        let parts = Calendar.current.dateComponents([.hour, .minute], from: date)
        return String(format: "%02d:%02d", parts.hour ?? 0, parts.minute ?? 0)
    }
}

#if os(macOS)
/// Settings' Notifications tab.
struct NotificationSettingsPane: View {
    @Environment(Org.self) private var org
    @Environment(Session.self) private var session
    @State private var preferences = NotificationPreferences()
    /// Whether the person turned the app's alerts off in System Settings: asked again each
    /// time the app comes forward, as they may have been there to change it.
    @State private var turnedOff = false

    var body: some View {
        Group {
            if preferences.ready {
                form
            } else if let failure = preferences.failure {
                ContentUnavailableView("Notification Settings Couldn’t Be Read", systemImage: "bell.slash", description: Text(failure))
            } else {
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .task(id: org.id) { await preferences.use(org.core, org.account) }
        .task { await askWhetherTurnedOff() }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            Task { await askWhetherTurnedOff() }
        }
    }

    private func askWhetherTurnedOff() async {
        turnedOff = await SystemAlerts.shared?.turnedOff() ?? false
    }

    private var form: some View {
        Form {
            if turnedOff {
                Section {
                    HStack(alignment: .firstTextBaseline, spacing: 10) {
                        Image(systemName: "bell.slash")
                            .foregroundStyle(.orange)
                            .accessibilityHidden(true)
                        VStack(alignment: .leading, spacing: 4) {
                            Text("Alerts are off for \(Product.name) on this Mac").bold()
                            Text("Notifications are still kept and listed. To see them as they come, allow them in System Settings.")
                                .foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        Spacer()
                        Button("Open System Settings…") { SystemAlerts.openSystemSettings() }
                    }
                }
            }
            Section {
                Picker("Notify me about", selection: Binding(get: { preferences.level ?? .mentions }, set: { preferences.choose($0) })) {
                    ForEach(NotificationPreferences.Level.allCases) { level in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(Self.title(of: level))
                            Text(Self.note(on: level))
                                .font(.callout)
                                .foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        .tag(level)
                    }
                }
                .pickerStyle(.radioGroup)
            } header: {
                Text(verbatim: org.name)
            } footer: {
                Text("Wherever you haven’t chosen otherwise.")
                    .foregroundStyle(.secondary)
            }
            Section {
                Toggle("Quiet hours", isOn: Binding(get: { preferences.kept?.quietFrom != nil }, set: { preferences.setQuiet($0) }))
                if let kept = preferences.kept, kept.quietFrom != nil {
                    DatePicker("From", selection: Binding(get: { NotificationPreferences.date(kept.quietFrom) }, set: { preferences.setFrom(NotificationPreferences.time($0)) }), displayedComponents: .hourAndMinute)
                    DatePicker("To", selection: Binding(get: { NotificationPreferences.date(kept.quietTo) }, set: { preferences.setTo(NotificationPreferences.time($0)) }), displayedComponents: .hourAndMinute)
                    Picker("Time zone", selection: Binding(get: { kept.timeZone ?? "UTC" }, set: { preferences.setTimeZone($0) })) {
                        ForEach(Self.zones, id: \.self) { Text(verbatim: $0).tag($0) }
                    }
                }
            } footer: {
                Text("During quiet hours, notifications are still kept and listed, but don’t alert.")
                    .foregroundStyle(.secondary)
            }
            Section {
                let others = session.orgs.filter { $0.id != org.id }.map(\.name)
                Toggle(isOn: Binding(get: { preferences.kept?.thisDeviceMuted ?? false }, set: { preferences.setMuted($0) })) {
                    Text(verbatim: NotificationWords.mute(org: org.name, others: others))
                }
            } footer: {
                Text(verbatim: NotificationWords.muted(others: session.orgs.filter { $0.id != org.id }.map(\.name)))
                    .foregroundStyle(.secondary)
            }
            if let failure = preferences.failure {
                Section {
                    Label(failure, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red)
                }
            }
        }
        .formStyle(.grouped)
    }

    /// Every time zone this Mac knows, UTC among them.
    private static let zones: [String] = {
        let known = TimeZone.knownTimeZoneIdentifiers
        return known.contains("UTC") ? known : ["UTC"] + known
    }()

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

/// What muting an org's notifications on this Mac says, once there is more than one org: the
/// org it is, and that the others' alerts stay as they were (spec 9.4).
#endif
enum NotificationWords {
    static func mute(org: String, others: [String]) -> String {
        others.isEmpty ? ThisDevice.says(mac: String(localized: "Mute notifications on this Mac"), pad: String(localized: "Mute notifications on this iPad"), phone: String(localized: "Mute notifications on this iPhone")) : ThisDevice.says(mac: String(localized: "Mute \(org) on this Mac"), pad: String(localized: "Mute \(org) on this iPad"), phone: String(localized: "Mute \(org) on this iPhone"))
    }

    static func muted(others: [String]) -> String {
        let rest = ThisDevice.says(mac: String(localized: "Your other devices keep alerting. Banners and sounds are set in System Settings."), pad: String(localized: "Your other devices keep alerting. Banners and sounds are set in Settings."), phone: String(localized: "Your other devices keep alerting. Banners and sounds are set in Settings."))
        switch others.count {
        case 0: return String(localized: "Notifications still arrive and are listed.") + " " + rest
        case 1: return String(localized: "Its notifications still arrive and are listed. \(others[0])’s alerts are as they were.") + " " + rest
        default:
            let list = others.formatted(.list(type: .and))
            return String(localized: "Its notifications still arrive and are listed. Alerts from \(list) are as they were.") + " " + rest
        }
    }
}
