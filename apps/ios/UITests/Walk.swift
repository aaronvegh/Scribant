import UIKit
import XCTest

/// Walks the app as a list of steps says, keeping pictures (apps/ios/walk.sh): for looking at a
/// change where a person's hand is not there to try it, as on a simulator of the iPhone Duo
/// open, which nothing else can touch. It is no test of the app, and is skipped unless a walk
/// is asked for.
///
/// A step is a line:
///
///     shot NAME            a picture of the screen, NAME.png, which walk.sh takes
///     tap LABEL            taps what has that label, or one that begins with it, or the empty
///                          field whose placeholder it is
///     tapid IDENTIFIER     taps what has that identifier
///     tapin IDENTIFIER X Y taps a place in it, each from 0 to 1 across and down it
///     tapnth N LABEL       taps the Nth (from 0) of those with that label
///     hold LABEL           touches and holds it
///     drag LABEL > LABEL   holds the first and drags it onto the second, which can also be
///                          a place in the window: X Y, each from 0 to 1
///     dragshot NAME LABEL > LABEL
///                          the same, with a picture while it is held over the second
///     pull NAME X Y > X Y  a slow drag between two places in the window, held at its end,
///                          with a picture while it is held: a swipe back stopped part-way
///     type TEXT            types into what has the keys
///     back                 the navigation bar's back button
///     swipe up|down|left|right [LABEL]
///     rotate portrait|left|right
///     wait SECONDS
///     waitfor LABEL        waits up to 30 seconds for it
///     tree NAME            what the app holds, as text, in NAME.txt
///     pause NAME           writes NAME.pause and waits until it is removed: walk.sh does
///                          something from outside meanwhile, as opening the iPhone Duo
final class Walk: XCTestCase {
    @MainActor
    func testWalk() throws {
        let environment = ProcessInfo.processInfo.environment
        guard let steps = environment["WALK_STEPS"], let folder = environment["WALK_PICTURES"], !steps.isEmpty else {
            throw XCTSkip("no walk was asked for")
        }
        let pictures = URL(filePath: folder)
        let lines = try String(contentsOf: URL(filePath: steps), encoding: .utf8).split(separator: "\n").map(String.init)

        let app = XCUIApplication()
        // A data folder of an enrolled CLI's, to walk an org without joining it.
        if let data = environment["WALK_DATA"], !data.isEmpty { app.launchEnvironment["SCRIBANT_DATA_DIR"] = data }
        app.launch()

        let system = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        for line in lines where !line.hasPrefix("#") {
            // The system asks whether the app may notify, over everything: it may.
            if system.buttons["Allow"].exists { system.buttons["Allow"].tap() }
            let parts = line.split(separator: " ", maxSplits: 1).map(String.init)
            let rest = parts.count > 1 ? parts[1] : ""
            guard app.state == .runningForeground || parts[0] == "wait" else {
                print("WALK: the app is not running at: \(line)")
                XCTFail("the app stopped before: \(line)")
                return
            }
            switch parts[0] {
            case "shot":
                // Taken from outside: a test's own picture of the iPhone Duo's inner display
                // comes out black.
                try wait(for: pictures.appending(path: "\(rest).shot"))
            case "tree":
                try app.debugDescription.write(to: pictures.appending(path: "\(rest).txt"), atomically: true, encoding: .utf8)
            case "tap":
                find(rest, in: app)?.tap()
            case "tapid":
                let found = app.descendants(matching: .any).matching(identifier: rest).firstMatch
                if found.waitForExistence(timeout: 10) { found.tap() } else { print("WALK: nothing with the identifier \(rest)") }
            case "tapin":
                // A tap at a place in something, as where in a field the caret is to go.
                let pieces = rest.split(separator: " ").map(String.init)
                let found = app.descendants(matching: .any).matching(identifier: pieces[0]).firstMatch
                if pieces.count == 3, let x = Double(pieces[1]), let y = Double(pieces[2]), found.waitForExistence(timeout: 10) {
                    found.coordinate(withNormalizedOffset: CGVector(dx: x, dy: y)).tap()
                } else {
                    print("WALK: no such \(rest)")
                }
            case "tapnth":
                let pieces = rest.split(separator: " ", maxSplits: 1).map(String.init)
                let all = app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", pieces[1]))
                let found = all.element(boundBy: Int(pieces[0]) ?? 0)
                if found.waitForExistence(timeout: 10) { found.tap() } else { print("WALK: no such \(rest)") }
            case "hold":
                find(rest, in: app)?.press(forDuration: 1.0)
            case "drag", "dragshot":
                var words = rest
                var name: String?
                if parts[0] == "dragshot" {
                    let pieces = rest.split(separator: " ", maxSplits: 1).map(String.init)
                    name = pieces.first
                    words = pieces.count > 1 ? pieces[1] : ""
                }
                let ends = words.components(separatedBy: " > ")
                guard ends.count == 2, let from = find(ends[0], in: app)?.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)), let onto = place(ends[1], in: app) else {
                    print("WALK: no such \(line)")
                    continue
                }
                if let name {
                    // The picture is asked for from beside the touch, which holds meanwhile.
                    let marker = pictures.appending(path: "\(name).shot")
                    DispatchQueue.global().asyncAfter(deadline: .now() + 4) { try? Data().write(to: marker) }
                    from.press(forDuration: 1, thenDragTo: onto, withVelocity: .slow, thenHoldForDuration: 5)
                } else {
                    from.press(forDuration: 1, thenDragTo: onto, withVelocity: .slow, thenHoldForDuration: 1)
                }
            case "pull":
                // A slow drag from a place to a place, held at its end: as a swipe back that
                // is stopped part-way, with a picture of it there.
                let pieces = rest.split(separator: " ", maxSplits: 1).map(String.init)
                let ends = (pieces.count > 1 ? pieces[1] : "").components(separatedBy: " > ")
                guard ends.count == 2, let from = place(ends[0], in: app), let onto = place(ends[1], in: app) else {
                    print("WALK: no such \(line)")
                    continue
                }
                let marker = pictures.appending(path: "\(pieces[0]).shot")
                DispatchQueue.global().asyncAfter(deadline: .now() + 3) { try? Data().write(to: marker) }
                from.press(forDuration: 0.05, thenDragTo: onto, withVelocity: .slow, thenHoldForDuration: 4)
            case "type":
                app.typeText(rest.replacingOccurrences(of: "\\n", with: "\n"))
            case "back":
                // The bar's own back button, wherever its bar is: beside a sidebar, the first
                // bar is the sidebar's.
                let back = app.buttons.matching(identifier: "BackButton").firstMatch
                if back.waitForExistence(timeout: 10) { back.tap() } else { print("WALK: there is no way back") }
            case "swipe":
                let pieces = rest.split(separator: " ", maxSplits: 1).map(String.init)
                let target: XCUIElement = pieces.count > 1 ? (find(pieces[1], in: app) ?? app) : app
                switch pieces.first {
                case "up": target.swipeUp()
                case "down": target.swipeDown()
                case "left": target.swipeLeft()
                default: target.swipeRight()
                }
            case "rotate":
                XCUIDevice.shared.orientation = rest == "portrait" ? .portrait : rest == "left" ? .landscapeLeft : .landscapeRight
            case "wait":
                Thread.sleep(forTimeInterval: Double(rest) ?? 1)
            case "waitfor":
                if find(rest, in: app, timeout: 30) == nil { print("WALK: \(rest) never came") }
            case "pause":
                try wait(for: pictures.appending(path: "\(rest).pause"))
            default:
                print("WALK: no such step: \(line)")
            }
        }
    }

    /// Writes a marker for walk.sh, and waits until it has done what the marker asks and
    /// removed it.
    private func wait(for marker: URL) throws {
        try Data().write(to: marker)
        let deadline = Date().addingTimeInterval(120)
        while FileManager.default.fileExists(atPath: marker.path), Date() < deadline {
            Thread.sleep(forTimeInterval: 0.1)
        }
    }

    /// Where something is dragged to: the middle of what has a label, or a place in the window
    /// written as two numbers.
    @MainActor
    private func place(_ words: String, in app: XCUIApplication) -> XCUICoordinate? {
        let numbers = words.split(separator: " ").compactMap { Double($0) }
        if numbers.count == 2, words.split(separator: " ").count == 2 {
            return app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: numbers[0], dy: numbers[1]))
        }
        return find(words, in: app)?.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
    }

    /// What has the label, or failing that what begins with it: the first that can be touched.
    @MainActor
    private func find(_ label: String, in app: XCUIApplication, timeout: TimeInterval = 10) -> XCUIElement? {
        let exact = app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", label))
        let begins = app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH %@", label))
        // An empty field is known by the words that stand in it.
        let field = app.textFields.matching(NSPredicate(format: "placeholderValue == %@", label))
        let deadline = Date().addingTimeInterval(timeout)
        repeat {
            for query in [exact, begins, field] {
                let count = min(query.count, 8)
                for index in 0..<count {
                    let element = query.element(boundBy: index)
                    if element.exists, element.isHittable { return element }
                }
            }
            Thread.sleep(forTimeInterval: 0.3)
        } while Date() < deadline
        print("WALK: nothing to touch with the label \(label)")
        return nil
    }
}
