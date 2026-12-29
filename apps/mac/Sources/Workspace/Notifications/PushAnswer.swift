import Foundation

/// What iOS answers when the app registers for push (spec 5.10, decision 0144): Apple's token
/// and the environment the app is signed for, the person's no, or a failure.
enum PushAnswer: Equatable {
    case token(String, environment: String)
    case denied
    case failed

    /// The answer for the token Apple gave, to an app signed as `profile`, its embedded
    /// provisioning profile if it has one, running in the simulator or not.
    static func of(token: Data, profile: Data?, simulator: Bool) -> PushAnswer {
        .token(token.map { String(format: "%02x", $0) }.joined(), environment: environment(profile: profile, simulator: simulator))
    }

    /// The push environment, `production` or `development`. A build from Xcode embeds its
    /// profile, which says. A build from TestFlight or the App Store embeds none, since Apple
    /// takes it out, and is always `production`: taking no profile for a development build
    /// sent the first TestFlight build's token to the wrong service (decision 0144). The
    /// simulator, with no profile, is `development`.
    static func environment(profile: Data?, simulator: Bool) -> String {
        guard let profile else { return simulator ? "development" : "production" }
        guard let start = profile.range(of: Data("<?xml".utf8)),
              let end = profile.range(of: Data("</plist>".utf8), in: start.lowerBound..<profile.endIndex),
              let plist = try? PropertyListSerialization.propertyList(from: profile.subdata(in: start.lowerBound..<end.upperBound), format: nil) as? [String: Any],
              let entitlements = plist["Entitlements"] as? [String: Any],
              entitlements["aps-environment"] as? String == "production"
        else { return "development" }
        return "production"
    }

    /// What each org's server is given: the token and its environment, or an empty token once
    /// the person said no, so that nothing is pushed. After a failure, nothing: the next launch
    /// asks again.
    var given: (token: String, environment: String)? {
        switch self {
        case .token(let token, let environment): (token, environment)
        case .denied: ("", "")
        case .failed: nil
        }
    }
}
