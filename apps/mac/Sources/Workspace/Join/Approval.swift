import Foundation
import Observation

/// What a device that waits to be approved asks of the core.
protocol Withdrawing {
    /// Takes this device's request to join back: the org removes it from its devices, and the
    /// account goes from here. Nothing changes if the server cannot be reached.
    func withdrawRequest() async throws
}

extension Core: Withdrawing {
    func withdrawRequest() async throws {
        try await perform("withdrawRequest")
    }
}

/// A device waiting for an org that approves each new device (spec 5.3, 10.2): it goes on by
/// itself once an Owner or Admin has approved it, and until then the person may take the
/// request back.
@Observable
final class WaitingModel {
    /// The request is being taken back.
    private(set) var busy = false
    /// Why it could not be taken back: the device still waits.
    private(set) var failure: String?

    private let core: any Withdrawing
    private let withdrawn: () async -> Void

    /// `core` is the org's; `withdrawn` is told once the request has been taken back.
    init(core: any Withdrawing, withdrawn: @escaping () async -> Void) {
        self.core = core
        self.withdrawn = withdrawn
    }

    /// Takes the request back, as the person confirmed.
    func cancel() async {
        guard !busy else { return }
        busy = true
        failure = nil
        defer { busy = false }
        do {
            try await core.withdrawRequest()
            await withdrawn()
        } catch {
            failure = error.said
        }
    }
}

/// What is said to a device that waits to be approved, or that was turned down, each in the
/// words for the device it is.
enum ApprovalWords {
    /// What kind of device this is.
    static var platform: String {
        ThisDevice.says(mac: String(localized: "Mac"), pad: String(localized: "iPad"), phone: String(localized: "iPhone"))
    }

    /// The symbol for this kind of device.
    static var symbol: String {
        ThisDevice.says(mac: "laptopcomputer", pad: "ipad", phone: "iphone")
    }

    static func approves(org: String) -> String {
        String(localized: "\(org) approves each new device before it can connect. Its Owners and Admins have been told about this one.")
    }

    /// What happens next, with nothing for the person to do.
    static func opens(org: String) -> String {
        ThisDevice.says(
            mac: String(localized: "You can leave this window open. \(org) opens here as soon as this Mac is approved."),
            pad: String(localized: "\(org) opens here as soon as this iPad is approved. If you close the app, open it again to see."),
            phone: String(localized: "\(org) opens here as soon as this iPhone is approved. If you close the app, open it again to see.")
        )
    }

    static var hurry: String {
        ThisDevice.says(
            mac: String(localized: "To hurry it along, ask an Owner or Admin to open Admin › Devices, where this Mac waits at the top."),
            pad: String(localized: "To hurry it along, ask an Owner or Admin to open Admin, then Devices, where this iPad waits at the top."),
            phone: String(localized: "To hurry it along, ask an Owner or Admin to open Admin, then Devices, where this iPhone waits at the top.")
        )
    }

    /// What Cancel Request does, said beside it.
    static var stops: String {
        ThisDevice.says(
            mac: String(localized: "Stops waiting and removes this Mac from the org’s devices"),
            pad: String(localized: "Stops waiting and removes this iPad from the org’s devices."),
            phone: String(localized: "Stops waiting and removes this iPhone from the org’s devices.")
        )
    }

    /// What the person is asked before the request is taken back.
    static func cancelling(org: String) -> (title: String, body: String) {
        (
            String(localized: "Cancel the request to join \(org)?"),
            ThisDevice.says(
                mac: String(localized: "This Mac is removed from the org’s devices. You can join again with a new code."),
                pad: String(localized: "This iPad is removed from the org’s devices. You can join again with a new code."),
                phone: String(localized: "This iPhone is removed from the org’s devices. You can join again with a new code.")
            )
        )
    }

    static var notApproved: String {
        ThisDevice.says(mac: String(localized: "This Mac Wasn’t Approved"), pad: String(localized: "This iPad Wasn’t Approved"), phone: String(localized: "This iPhone Wasn’t Approved"))
    }

    static func turnedDown(org: String) -> String {
        ThisDevice.says(
            mac: String(localized: "An Owner or Admin of \(org) turned this Mac down. Nothing of \(org) is kept on it."),
            pad: String(localized: "An Owner or Admin of \(org) turned this iPad down. Nothing of \(org) is kept on it."),
            phone: String(localized: "An Owner or Admin of \(org) turned this iPhone down. Nothing of \(org) is kept on it.")
        )
    }

    static var mistake: String {
        String(localized: "If this is a mistake, ask an Owner or Admin for a new invitation, then join again.")
    }
}
