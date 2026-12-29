#if os(macOS)
import AppKit
#else
import UIKit
#endif
import SwiftUI

/// The brand's colours (decision 0195), and what the app makes of them: plum and cream, with red
/// and gold for what stands out. `docs/brand/letters.py` draws the icon and the wordmark in the
/// same ones.
enum Brand {
    /// What is filled to be pressed. Lighter where the page is dark, to stand off it.
    static let plum = adaptive(light: 0x4F2460, dark: 0x7A4390)
    /// Plum on cream, whatever the page: what is chosen on the sidebar.
    static let pressed = Color(hex: 0x4F2460)
    static let red = Color(hex: 0xC93A2B)
    static let blue = Color(hex: 0x2A5A94)
    static let gold = Color(hex: 0xF2A93B)
    static let green = Color(hex: 0x1F7A4D)
    static let cream = Color(hex: 0xFFF4DC)
    static let ink = Color(hex: 0x1E1322)

    /// The page a conversation is written on.
    static let paper = adaptive(light: 0xFFFCF5, dark: 0x19141C)
    /// A tone beside it, for the thread's page and for what sits on the page.
    static let paperShade = adaptive(light: 0xF8F2E6, dark: 0x221B26)
    /// A thread's paper on the iPhone and iPad: cooler than a conversation's, toward the
    /// sidebar's plum, so the two read apart side by side.
    static let threadPaper = adaptive(light: 0xF3EDF6, dark: 0x231A2B)
    static let line = adaptive(light: 0xE8DFD0, dark: 0x3A303F)
    static let text = adaptive(light: 0x1F1524, dark: 0xF5ECDD)
    /// What can be pressed: links, counts of replies.
    static let tint = adaptive(light: 0x6B2C7D, dark: 0xD9B2E6)

    /// A person's colour, the same wherever they appear, and what is written on it.
    static func colour(for id: String) -> (fill: Color, text: Color) {
        people[person(id)]
    }

    /// The colours people are given, one each by their id.
    static let people: [(fill: Color, text: Color)] = [(red, cream), (blue, cream), (green, cream), (Color(hex: 0x8A2A4F), cream), (gold, ink), (Color(hex: 0x6B4A9A), cream), (Color(hex: 0x2F6F7E), cream)]

    /// Which of `people` is the person's.
    static func person(_ id: String) -> Int {
        let hash = id.unicodeScalars.reduce(UInt32(7)) { ($0 &* 31) &+ $1.value }
        return Int(hash % UInt32(people.count))
    }

    /// A colour with a value for light and one for dark. The system resolves a colour wherever
    /// it draws, on SwiftUI's render thread too, so what resolves it is of no actor.
    static func adaptive(light: UInt32, dark: UInt32) -> Color {
        #if os(macOS)
        Color(nsColor: NSColor(name: nil) { @Sendable appearance in
            let isDark = appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
            return NSColor(Color(hex: isDark ? dark : light))
        })
        #else
        Color(uiColor: UIColor { @Sendable traits in
            UIColor(Color(hex: traits.userInterfaceStyle == .dark ? dark : light))
        })
        #endif
    }
}

extension Color {
    nonisolated init(hex: UInt32) {
        self.init(
            .sRGB,
            red: Double((hex >> 16) & 0xFF) / 255,
            green: Double((hex >> 8) & 0xFF) / 255,
            blue: Double(hex & 0xFF) / 255
        )
    }
}

/// The colour of the sidebar, each deep enough to read cream on. The names are kept on the
/// device, so a new colour has a new name.
enum SidebarColour: String, CaseIterable, Identifiable {
    case plum, indigo, red, green, ink

    var id: String { rawValue }

    var title: String {
        switch self {
        case .plum: "Plum"
        case .indigo: "Ink Blue"
        case .red: "Brick Red"
        case .green: "Green"
        case .ink: "Black"
        }
    }

    private var tones: (top: UInt32, foot: UInt32) {
        switch self {
        case .plum: (0x43204F, 0x2B1433)
        case .indigo: (0x23456F, 0x15294A)
        case .red: (0x92301F, 0x6B2015)
        case .green: (0x1A6540, 0x124A2F)
        case .ink: (0x2B2230, 0x1A141E)
        }
    }

    var fill: LinearGradient {
        LinearGradient(colors: [Color(hex: tones.top), foot], startPoint: .top, endPoint: .bottom)
    }

    /// The deepest of its colours, for what lies at the sidebar's foot.
    var foot: Color { Color(hex: tones.foot) }
}

/// Each org's sidebar colour on this Mac, by the org's id, to tell its windows from another
/// org's (2026-12-16, Aaron). An org with none chosen takes the colour chosen for the Mac.
struct SidebarColours: RawRepresentable, Equatable {
    static let key = "sidebarColours"
    /// The colour chosen for the Mac: before an org has its own, and where there is no org.
    static let sharedKey = "sidebarColour"

    var chosen: [String: SidebarColour] = [:]

    init() {}

    init?(rawValue: String) {
        guard let data = rawValue.data(using: .utf8),
              let raw = try? JSONDecoder().decode([String: String].self, from: data) else { return nil }
        chosen = raw.compactMapValues(SidebarColour.init(rawValue:))
    }

    /// The same text for the same colours, since `==` compares it: a dictionary's order is not.
    var rawValue: String {
        let raw = chosen.mapValues(\.rawValue)
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        guard let data = try? encoder.encode(raw) else { return "{}" }
        return String(decoding: data, as: UTF8.self)
    }

    subscript(org: String) -> SidebarColour? {
        get { chosen[org] }
        set { chosen[org] = newValue }
    }
}

/// The sidebar colour of the window's org, or the Mac's where the window has none.
@propertyWrapper
struct OrgSidebarColour: DynamicProperty {
    @AppStorage(SidebarColours.sharedKey) private var shared = SidebarColour.plum
    @AppStorage(SidebarColours.key) private var colours = SidebarColours()
    @Environment(\.org) private var org

    var wrappedValue: SidebarColour {
        org.flatMap { colours[$0.id] } ?? shared
    }
}

/// A short gold rule under a title: the wordmark's bright note.
struct GoldRule: View {
    var body: some View {
        Capsule()
            .fill(Brand.gold)
            .frame(width: 32, height: 3)
            .accessibilityHidden(true)
    }
}

/// A person's picture: their initials on a colour of their own.
struct Avatar: View {
    let id: String
    let name: String
    let size: CGFloat

    private var initials: String {
        name.split(separator: " ").prefix(2).compactMap { $0.first.map(String.init) }.joined().uppercased()
    }

    var body: some View {
        let colour = Brand.colour(for: id)
        RoundedRectangle(cornerRadius: size * 0.3, style: .continuous)
            .fill(colour.fill.gradient)
            .frame(width: size, height: size)
            .overlay {
                Text(initials)
                    .font(.system(size: size * 0.4, weight: .semibold, design: .rounded))
                    .foregroundStyle(colour.text)
            }
            .accessibilityHidden(true)
    }
}
