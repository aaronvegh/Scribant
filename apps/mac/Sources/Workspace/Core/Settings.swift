import Foundation

/// Where the core keeps its accounts and its keys.
struct Settings {
    let dataDirectory: URL
    let keys: Core.Keys

    /// A developer names a folder that an enrolled `scribant` CLI keeps, with `SCRIBANT_DATA_DIR`,
    /// and its keys are in files there. Otherwise the app has a folder of its own, and keeps
    /// its keys in the keychain and the Secure Enclave, which needs the app to be signed.
    static func fromEnvironment(_ environment: [String: String] = ProcessInfo.processInfo.environment) -> Settings {
        if let folder = environment["SCRIBANT_DATA_DIR"], !folder.isEmpty {
            return Settings(dataDirectory: URL(fileURLWithPath: folder), keys: .files)
        }
        let identifier = Bundle.main.bundleIdentifier ?? "scribant"
        // The same folder and keychain items as the earlier app with this identifier, on the
        // Mac (decision 0180) and on iOS (decision 0186), so that its update finds its accounts.
        return Settings(
            dataDirectory: URL.applicationSupportDirectory.appending(path: identifier),
            keys: .apple(service: identifier, accessGroup: sharedKeychainGroup())
        )
    }

    /// The keychain group the app shares with its Notification Service Extension: on iOS, as
    /// the build wrote it in Info.plist with the team's prefix, for the device keys and the
    /// extension's sign-in details (spec 5.10). None on the Mac, which is not pushed to, or in
    /// a build that is not signed, which leaves the prefix out.
    static func sharedKeychainGroup(_ bundle: Bundle = .main) -> String? {
        #if os(iOS)
        guard let group = bundle.object(forInfoDictionaryKey: "ScribantKeychainGroup") as? String,
              !group.hasPrefix("com.")
        else { return nil }
        return group
        #else
        nil
        #endif
    }

    /// The app whose window a developer asked for as the app starts, with `SCRIBANT_OPEN`.
    static func windowAsked(_ environment: [String: String] = ProcessInfo.processInfo.environment) -> String? {
        environment["SCRIBANT_OPEN"].flatMap { ScribantApp(rawValue: $0)?.rawValue }
    }

    /// Whether a developer asked for the Settings window as the app starts: `SCRIBANT_OPEN=settings`.
    static func settingsAsked(_ environment: [String: String] = ProcessInfo.processInfo.environment) -> Bool {
        environment["SCRIBANT_OPEN"] == "settings"
    }
}
