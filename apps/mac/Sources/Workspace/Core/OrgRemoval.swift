import Foundation

/// Taking an org off this device, asked first (spec 5.11): its data and key are deleted here,
/// and the device stays on the org's list of devices until it is signed out there.
enum OrgRemoval {
    /// What the alert says.
    static func words(org: String, pending: Int) -> (title: String, body: String) {
        var body = ThisDevice.says(
            mac: String(localized: "Its messages, mail and files on this Mac are deleted, with this Mac’s key for it."),
            pad: String(localized: "Its messages, mail and files on this iPad are deleted, with this iPad’s key for it."),
            phone: String(localized: "Its messages, mail and files on this iPhone are deleted, with this iPhone’s key for it.")
        )
        if pending > 0 {
            body += " " + String(localized: "\(pending) changes you made haven’t been sent and will be lost.")
        }
        body += "\n\n" + ThisDevice.says(
            mac: String(localized: "This Mac stays on \(org)’s list of devices until it is signed out from another of your devices, or by an admin."),
            pad: String(localized: "This iPad stays on \(org)’s list of devices until it is signed out from another of your devices, or by an admin."),
            phone: String(localized: "This iPhone stays on \(org)’s list of devices until it is signed out from another of your devices, or by an admin.")
        )
        return (
            ThisDevice.says(
                mac: String(localized: "Remove “\(org)” from This Mac?"),
                pad: String(localized: "Remove “\(org)” from This iPad?"),
                phone: String(localized: "Remove “\(org)” from This iPhone?")
            ),
            body
        )
    }

    /// The command that asks.
    static func command(org: String) -> String {
        ThisDevice.says(
            mac: String(localized: "Remove “\(org)” from This Mac…"),
            pad: String(localized: "Remove “\(org)” from This iPad…"),
            phone: String(localized: "Remove “\(org)” from This iPhone…")
        )
    }
}
