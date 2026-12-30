import SwiftUI

/// What is said of a demo (decision 0198): a server of the person's own for a day, which the
/// website gives.
enum DemoWords {
    /// When it ends, under the org's name on Home.
    static func ends(_ at: Date, now: Date = .now, calendar: Calendar = .current) -> String {
        var style = Date.FormatStyle(date: .omitted, time: .shortened)
        style.timeZone = calendar.timeZone
        let time = at.formatted(style)
        let days = calendar.dateComponents([.day], from: calendar.startOfDay(for: now), to: calendar.startOfDay(for: at)).day ?? 0
        return switch days {
        case ...0: String(localized: "Demo · ends today at \(time)")
        case 1: String(localized: "Demo · ends tomorrow at \(time)")
        default: String(localized: "Demo · ends \(at.formatted(.dateTime.month(.wide).day())) at \(time)")
        }
    }

    static var ended: String { String(localized: "Your Demo Has Ended") }

    static func deleted(org: String) -> String {
        ThisDevice.says(
            mac: String(localized: "A demo lasts 24 hours. \(org) and everything you added to it are deleted, on the server and on this Mac."),
            pad: String(localized: "A demo lasts 24 hours. \(org) and everything you added to it are deleted, on the server and on this iPad."),
            phone: String(localized: "A demo lasts 24 hours. \(org) and everything you added to it are deleted, on the server and on this iPhone.")
        )
    }

    static var opensSite: String { String(localized: "Both open \(Product.site).") }

    /// Under Try a Demo, on the app's first screen.
    static var gives: String {
        String(localized: "Opens \(Product.site), which gives you a server of your own for a day, with a made-up team in it.")
    }
}

/// When the demo ends, on Home; nothing for any other org.
struct DemoLine: View {
    let account: Account
    var size: CGFloat = 14

    var body: some View {
        if let at = account.endsAt {
            TimelineView(.everyMinute) { time in
                Label(DemoWords.ends(at, now: time.date), systemImage: "clock")
                    .font(.system(size: size, weight: .medium))
                    .foregroundStyle(Brand.text)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 5)
                    .background(Brand.gold.opacity(0.28), in: .capsule)
            }
        }
    }
}

/// Opens one of the website's pages.
func opens(_ page: String, with openURL: OpenURLAction) {
    if let url = URL(string: page) { openURL(url) }
}
