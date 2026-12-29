#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// The system's clipboard, on the Mac and on an iPhone or iPad.
enum Clipboard {
    /// Puts words on the clipboard, in place of what was there.
    static func copy(_ text: String) {
        #if os(macOS)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        #else
        UIPasteboard.general.string = text
        #endif
    }
}

/// What lies outside the app: a page on the web, or the system's own settings.
enum Outside {
    /// Opens a link outside the app, in the app the system opens it with.
    static func open(_ url: URL) {
        #if os(macOS)
        NSWorkspace.shared.open(url)
        #else
        UIApplication.shared.open(url)
        #endif
    }
}

/// This device, in what a person reads: the Mac, an iPad or an iPhone. Each sentence that names
/// it is written whole for each, as a translator needs it.
nonisolated enum ThisDevice {
    static func says(mac: @autoclosure () -> String, pad: @autoclosure () -> String, phone: @autoclosure () -> String) -> String {
        #if os(macOS)
        mac()
        #else
        isPad ? pad() : phone()
        #endif
    }

    #if os(iOS)
    /// Whether this is an iPad: from the model's name, "iPad16,3", which any thread may read,
    /// as the system's idiom is read on the main thread alone. The simulator names the model
    /// it plays.
    static let isPad: Bool = {
        if let model = ProcessInfo.processInfo.environment["SIMULATOR_MODEL_IDENTIFIER"] {
            return model.hasPrefix("iPad")
        }
        var size = 0
        sysctlbyname("hw.machine", nil, &size, nil, 0)
        var name = [CChar](repeating: 0, count: max(size, 1))
        sysctlbyname("hw.machine", &name, &size, nil, 0)
        return String(decoding: name.prefix { $0 != 0 }.map { UInt8(bitPattern: $0) }, as: UTF8.self).hasPrefix("iPad")
    }()
    #endif
}
