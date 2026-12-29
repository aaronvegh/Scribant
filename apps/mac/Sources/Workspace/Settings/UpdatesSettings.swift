#if os(macOS)
import SwiftUI

/// Settings' Updates tab (spec 9.5): this build's version, the release channel this Mac
/// takes, and what the updater is doing. The updater shows nothing of its own.
struct UpdatesSettings: View {
    let updates: UpdatesModel

    var body: some View {
        Form {
            Section {
                LabeledContent("Version") {
                    Text("\(updates.version) (build \(updates.build))")
                        .monospacedDigit()
                        .textSelection(.enabled)
                }
                if !updates.available {
                    Text("This build was made on a developer’s Mac, so it doesn’t update itself.")
                        .foregroundStyle(.secondary)
                }
            }
            Section("Release Channel") {
                Picker("Release channel", selection: Binding(get: { updates.channel }, set: { chosen in
                    Task { await updates.choose(chosen) }
                })) {
                    ForEach(UpdateChannel.allCases) { channel in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(channel.title)
                            Text(channel.note).font(.system(size: 11.5)).foregroundStyle(.secondary)
                        }
                        .padding(.vertical, 2)
                        .tag(channel)
                    }
                }
                .pickerStyle(.radioGroup)
                .labelsHidden()
                .disabled(!updates.available)
            }
            if updates.available {
                Section {
                    HStack(alignment: .center, spacing: 12) {
                        UpdateStatusView(status: updates.status, lastChecked: updates.lastChecked)
                        Spacer(minLength: 12)
                        if case .ready = updates.status {
                            Button("Restart to Update") { updates.restart() }
                                .buttonStyle(.borderedProminent)
                        } else {
                            Button("Check Now") { updates.check() }
                                .disabled(updates.status.isBusy)
                        }
                    }
                    .padding(.vertical, 2)
                }
            }
        }
        .formStyle(.grouped)
    }
}

extension UpdateChannel {
    var title: LocalizedStringKey {
        switch self {
        case .stable: "Stable"
        case .beta: "Beta"
        case .nightly: "Nightly"
        }
    }

    var note: LocalizedStringKey {
        switch self {
        case .stable: "Monthly releases, matching your organisation’s server."
        case .beta: "Releases being tried before they become Stable."
        case .nightly: "Each change as it’s made. Expect rough edges."
        }
    }
}

/// What the updater is doing, in words, with how far along it is where that is known.
private struct UpdateStatusView: View {
    let status: UpdateStatus
    let lastChecked: Date?

    var body: some View {
        switch status {
        case .idle:
            said("\(Product.name) checks for updates every few hours and installs them when you quit.", UpdateWords.lastChecked(lastChecked))
        case .upToDate:
            said("\(Product.name) is up to date.", UpdateWords.automatic(lastChecked))
        case .failed:
            said("\(Product.name) couldn’t check for updates. It will try again later.", UpdateWords.lastChecked(lastChecked))
        case .ready(let version):
            said("\(Product.name) \(version) is ready.", "It installs when you quit \(Product.name), or now if you restart.")
        case .checking:
            HStack(spacing: 8) {
                ProgressView().controlSize(.small)
                Text("Checking for updates…")
            }
        case .downloading(let received, let total):
            if let total, total > 0 {
                ProgressView(value: Double(min(received, total)), total: Double(total)) { Text("Downloading the update") }
            } else {
                busy("Downloading the update")
            }
        case .preparing:
            busy("Preparing the update")
        case .installing:
            busy("Installing the update")
        }
    }

    private func said(_ what: LocalizedStringKey, _ more: String?) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(what)
            if let more {
                Text(more)
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    /// A step whose length is not known.
    private func busy(_ what: LocalizedStringKey) -> some View {
        ProgressView { Text(what) }
            .progressViewStyle(.linear)
    }
}

/// The Updates tab's sentences that hold a time.
enum UpdateWords {
    /// "Last checked today at 9:12 AM.", or nothing before the first check.
    static func lastChecked(_ when: Date?, now: Date = .now, calendar: Calendar = .current, locale: Locale = .current) -> String? {
        guard let when else { return nil }
        return String(localized: "Last checked \(day(when, now: now, calendar: calendar, locale: locale)).")
    }

    /// What the app does by itself, then when it last checked.
    static func automatic(_ when: Date?, now: Date = .now, calendar: Calendar = .current, locale: Locale = .current) -> String {
        let does = String(localized: "It checks for updates every few hours and installs them when you quit.")
        guard let checked = lastChecked(when, now: now, calendar: calendar, locale: locale) else { return does }
        return "\(does) \(checked)"
    }

    /// The day and time inside a sentence: "today at 9:12 AM", "12 Dec 2026 at 4:30 PM".
    private static func day(_ when: Date, now: Date, calendar: Calendar, locale: Locale) -> String {
        let time = when.formatted(Date.FormatStyle(date: .omitted, time: .shortened, locale: locale, calendar: calendar, timeZone: calendar.timeZone))
        if calendar.isDate(when, inSameDayAs: now) {
            return String(localized: "today at \(time)")
        }
        if let yesterday = calendar.date(byAdding: .day, value: -1, to: now), calendar.isDate(when, inSameDayAs: yesterday) {
            return String(localized: "yesterday at \(time)")
        }
        let date = when.formatted(Date.FormatStyle(date: .abbreviated, time: .omitted, locale: locale, calendar: calendar, timeZone: calendar.timeZone))
        return String(localized: "\(date) at \(time)")
    }
}
#endif
