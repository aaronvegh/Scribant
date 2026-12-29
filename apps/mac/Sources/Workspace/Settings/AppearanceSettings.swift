#if os(macOS)
import AppKit
#endif
import SwiftUI

/// Light or Dark, whatever the device's own setting, or following it. Kept on the device, like
/// the sidebar's colour.
enum AppearanceMode: String, CaseIterable, Identifiable {
    case automatic, light, dark

    var id: String { rawValue }

    static let key = "appearance"

    /// The one chosen on this device.
    static var chosen: AppearanceMode {
        UserDefaults.standard.string(forKey: key).flatMap(AppearanceMode.init(rawValue:)) ?? .automatic
    }

    var title: LocalizedStringKey {
        switch self {
        case .automatic: "Automatic"
        case .light: "Light"
        case .dark: "Dark"
        }
    }

    #if os(macOS)
    /// Every window takes it, Settings' too.
    func apply() {
        NSApp?.appearance = switch self {
        case .automatic: nil
        case .light: NSAppearance(named: .aqua)
        case .dark: NSAppearance(named: .darkAqua)
        }
    }
    #else
    /// What the iPhone's and iPad's windows take: none follows the device.
    var scheme: ColorScheme? {
        switch self {
        case .automatic: nil
        case .light: .light
        case .dark: .dark
        }
    }
    #endif
}

#if os(macOS)
/// Settings' Appearance tab: how the app looks, in every window, and the colour of the chosen
/// org's sidebars.
struct AppearanceSettings: View {
    /// The org chosen in the window's corner; none before this Mac has joined one.
    let org: Org?
    @AppStorage(AppearanceMode.key) private var mode = AppearanceMode.automatic
    @AppStorage("textSize") private var textSize = 15.0
    @AppStorage(SidebarColours.sharedKey) private var sharedColour = SidebarColour.plum
    @AppStorage(SidebarColours.key) private var colours = SidebarColours()

    /// The org's colour, or the Mac's before there is an org.
    private var sidebarColour: Binding<SidebarColour> {
        Binding(
            get: { org.flatMap { colours[$0.id] } ?? sharedColour },
            set: { colour in
                if let org { colours[org.id] = colour } else { sharedColour = colour }
            }
        )
    }

    var body: some View {
        Form {
            Section {
                Picker("Appearance", selection: $mode) {
                    ForEach(AppearanceMode.allCases) { Text($0.title).tag($0) }
                }
                .pickerStyle(.segmented)
            } footer: {
                Text("Automatic follows your Mac.")
                    .foregroundStyle(.secondary)
            }
            Section("Reading") {
                LabeledContent("Text size") {
                    HStack(spacing: 10) {
                        Slider(value: $textSize, in: 12...22, step: 1) {
                            Text("Text size")
                        } minimumValueLabel: {
                            Text("A").font(.system(size: 11))
                        } maximumValueLabel: {
                            Text("A").font(.system(size: 17))
                        }
                        .labelsHidden()
                        .frame(maxWidth: 260)
                        Button("Reset") { textSize = 15 }
                            .disabled(textSize == 15)
                    }
                }
                Text("The quick brown fox jumps over the lazy dog.")
                    .font(.system(size: textSize))
                    .foregroundStyle(.secondary)
            }
            // The org's own, under its name, as Notifications sets the org's own.
            Section {
                Picker("Sidebar colour", selection: sidebarColour) {
                    ForEach(SidebarColour.allCases) { colour in
                        Text(colour.title).tag(colour)
                    }
                }
                .pickerStyle(.inline)
            } header: {
                if let org {
                    Text(verbatim: org.name)
                } else {
                    Text("Sidebar")
                }
            } footer: {
                if org != nil {
                    Text("Each organisation’s windows have a colour of their own, to tell them apart.")
                        .foregroundStyle(.secondary)
                }
            }
        }
        .formStyle(.grouped)
        .onChange(of: mode) { _, chosen in chosen.apply() }
    }
}
#endif
