import Foundation
import Testing
@testable import Workspace

/// What Settings' Notifications and Devices tabs say, apart from the core.
@Suite struct SettingsTests {
    private func device(platform: String = "ios", current: Bool = false, seen: Date? = nil) -> DevicesModel.Device {
        DevicesModel.Device(id: "d", name: "Sam’s iPhone", platform: platform, current: current, lastSeenAt: seen)
    }

    @Test func eachDeviceSaysWhenItWasLastUsed() {
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        #expect(DevicesModel.used(device(current: true), now: now) == "This Mac")
        #expect(DevicesModel.used(device(), now: now) == "Never used")
        #expect(DevicesModel.used(device(seen: now.addingTimeInterval(-300)), now: now).hasPrefix("Last used 5 minutes ago"))
        // A clock a little ahead on the server is not "in a minute".
        #expect(DevicesModel.used(device(seen: now.addingTimeInterval(30)), now: now) == "Last used now")
        #expect(DevicesModel.symbol(device(platform: "macos")) == "laptopcomputer")
        #expect(DevicesModel.symbol(device(platform: "ipados")) == "ipad")
        #expect(DevicesModel.symbol(device(platform: "ios")) == "iphone")
    }

    @Test func aCodeSaysHowLongItHasLeftAndItsKeyIsGrouped() {
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        let offer = { (seconds: Double) in
            DevicesModel.Offer(modules: [[true]], address: "acme.example", code: "7K3QD", fingerprint: "9f2c41d077ab", expiresAt: now.addingTimeInterval(seconds))
        }
        #expect(DevicesModel.minutes(left: offer(600), now: now) == 10)
        #expect(DevicesModel.minutes(left: offer(541), now: now) == 10)
        #expect(DevicesModel.minutes(left: offer(540), now: now) == 9)
        #expect(DevicesModel.minutes(left: offer(5), now: now) == 1)
        #expect(DevicesModel.minutes(left: offer(-5), now: now) == 1)
        #expect(DevicesModel.grouped("9f2c41d077ab0e") == "9F2C 41D0 77AB 0E")
    }

    @Test func quietHoursAreKeptAsHoursAndMinutes() {
        #expect(NotificationPreferences.time(NotificationPreferences.date("22:00")) == "22:00")
        #expect(NotificationPreferences.time(NotificationPreferences.date("07:05")) == "07:05")
        #expect(NotificationPreferences.time(NotificationPreferences.date(nil)) == "00:00")
    }

    @Test func theWordmarkFillsItsFrameAndNoMore() {
        let size = CGSize(width: WordmarkOutlines.width, height: WordmarkOutlines.height)
        let frame = CGRect(origin: .zero, size: size)
        let first = OutlineShape(outline: WordmarkOutlines.first).path(in: frame).boundingRect
        let last = OutlineShape(outline: WordmarkOutlines.last).path(in: frame).boundingRect
        #expect(frame.insetBy(dx: -4, dy: -4).contains(first.union(last)))
        #expect(first.union(last).width > size.width * 0.95)
        #expect(first.maxX < last.midX)
    }

    @Test func eachOrgKeepsItsOwnSidebarColour() {
        var colours = SidebarColours()
        colours["northwind"] = .green
        colours["harbour"] = .ink
        let kept = SidebarColours(rawValue: colours.rawValue)
        #expect(kept == colours)
        #expect(colours.rawValue == #"{"harbour":"ink","northwind":"green"}"#, "the same text every time")
        #expect(kept?["northwind"] == .green)
        #expect(kept?["harbour"] == .ink)
        // An org with none chosen takes the Mac's.
        #expect(kept?["another"] == nil)
        // A colour this version doesn't know is left out, and the rest kept.
        #expect(SidebarColours(rawValue: #"{"a":"green","b":"mauve"}"#)?.chosen == ["a": .green])
        #expect(SidebarColours(rawValue: "not json") == nil)
    }
}
