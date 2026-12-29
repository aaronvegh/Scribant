#if os(macOS)
import SwiftUI

/// When the server's backups are taken, where they go and how long they are kept (spec 6.9,
/// decision 0190). The server checks what is written, and a bucket's secret is only ever sent
/// to it: it is never read back.
struct AdminBackupsSheet: View {
    @Environment(AdminModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var written = AdminBackupsWritten()
    /// Whether the server holds a bucket's secret already, which it keeps unless one is typed.
    @State private var kept = false
    @State private var working = false

    var body: some View {
        AdminSheet(
            title: String(localized: "Backup Settings"),
            about: String(localized: "The server takes its own backups and checks each one after it is made. The newest good backup is never removed."),
            height: written.toBucket ? 500 : 310
        ) {
            Section("When") {
                Picker("Back up", selection: $written.everyHours) {
                    ForEach(AdminBackupsWritten.schedules, id: \.self) { hours in
                        Text(verbatim: AdminWords.every(hours)).tag(hours)
                    }
                }
                Picker(written.everyHours == 24 ? String(localized: "At") : String(localized: "Counted from"), selection: $written.atHour) {
                    ForEach(0..<24, id: \.self) { hour in
                        Text(verbatim: AdminWords.hour(hour)).tag(hour)
                    }
                }
                .disabled(written.everyHours == 0)
                Picker("Time zone", selection: $written.timeZone) {
                    ForEach(zones, id: \.self) { zone in
                        Text(verbatim: zone).tag(zone)
                    }
                }
                .disabled(written.everyHours == 0)
                Picker("Keep backups for", selection: $written.keepDays) {
                    ForEach(written.keeps, id: \.self) { days in
                        Text(verbatim: AdminWords.keep(days)).tag(days)
                    }
                }
            }
            Section("Where") {
                Picker("Backups go to", selection: $written.toBucket) {
                    Text("A folder on the server").tag(false)
                    Text("An S3 bucket").tag(true)
                }
                if written.toBucket {
                    TextField("Bucket", text: $written.bucket)
                    TextField("Region", text: $written.region)
                    TextField("Service address", text: $written.endpoint, prompt: Text(verbatim: "AWS"))
                    TextField("Access key ID", text: $written.accessKeyID)
                        .font(.system(size: 12, design: .monospaced))
                    SecureField("Secret", text: $written.secret, prompt: kept ? Text("Kept. Type a new one to change it.") : nil)
                }
            }
        } buttons: {
            Button("Cancel", role: .cancel) { dismiss() }
                .keyboardShortcut(.cancelAction)
            Button("Save", action: save)
                .keyboardShortcut(.defaultAction)
                .disabled(!written.valid || working || model.backups == nil)
        }
        .onAppear {
            guard let settings = model.backups?.settings else { return }
            written = AdminBackupsWritten(settings)
            kept = settings.place.kind == "s3"
        }
    }

    /// The time zones a schedule can count in: the system's, with the one that is set.
    private var zones: [String] {
        let known = TimeZone.knownTimeZoneIdentifiers
        return known.contains(written.timeZone) ? known : [written.timeZone] + known
    }

    private func save() {
        working = true
        Task {
            let saved = await model.setBackups(written)
            working = false
            if saved { dismiss() }
        }
    }
}
#endif
