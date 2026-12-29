#if os(iOS)
import UIKit
import UserNotifications
import os

/// Push on an iPhone or iPad (spec 5.10, decision 0144). Once an org has caught up, iOS asks
/// the person whether the app may notify them, the first time, and registers with Apple, once a
/// launch. Each org's server is then given the token, or an empty one if the person said no, so
/// that it pushes while they use none of their devices. The Notification Service Extension
/// shows what is pushed.
@MainActor
final class PhonePush {
    static let shared = PhonePush()

    private let log = Logger(subsystem: Bundle.main.bundleIdentifier ?? "workspace", category: "push")
    private var answer: PushAnswer?
    private var asking: [CheckedContinuation<PushAnswer, Never>] = []
    /// The orgs given the token this launch, or being given it.
    private var given: Set<String> = []

    /// Gives each org that has caught up the token, once a launch: the first registers.
    func give(to orgs: [Org]) async {
        let ready = orgs.filter { $0.account.connection.kind == "live" && !given.contains($0.id) }
        guard !ready.isEmpty else { return }
        given.formUnion(ready.map(\.id))
        log.notice("registering for push, for \(ready.count) orgs")
        guard let token = await register().given else { return }
        for org in ready {
            do {
                try await org.core.perform("registerPush", ["token": token.token, "environment": token.environment])
                log.notice("gave the server this device's push token, for \(token.environment, privacy: .public)")
            } catch {
                // Asked again the next time it catches up.
                given.remove(org.id)
                log.error("giving the server this device's push token: \(error.said, privacy: .public)")
            }
        }
    }

    /// iOS's answer, asked for once a launch.
    private func register() async -> PushAnswer {
        if let answer { return answer }
        return await withCheckedContinuation { waiting in
            asking.append(waiting)
            if asking.count == 1 {
                Task { await ask() }
            }
        }
    }

    private func ask() async {
        let allowed: Bool
        do {
            allowed = try await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .badge, .sound])
        } catch {
            log.error("asking to notify: \(error.localizedDescription, privacy: .public)")
            allowed = false
        }
        guard allowed else {
            log.notice("the person did not allow notifications")
            answered(.denied)
            return
        }
        UIApplication.shared.registerForRemoteNotifications()
    }

    /// Apple gave the token, through the app's delegate.
    func registered(_ token: Data) {
        let profile = Bundle.main.url(forResource: "embedded", withExtension: "mobileprovision").flatMap { try? Data(contentsOf: $0) }
        #if targetEnvironment(simulator)
        let simulator = true
        #else
        let simulator = false
        #endif
        answered(.of(token: token, profile: profile, simulator: simulator))
    }

    /// Apple gave no token, through the app's delegate.
    func failed(_ error: any Error) {
        log.error("registering for push: \(error.localizedDescription, privacy: .public)")
        answered(.failed)
    }

    private func answered(_ answer: PushAnswer) {
        self.answer = answer
        let waiting = asking
        asking = []
        for one in waiting { one.resume(returning: answer) }
    }
}
#endif
