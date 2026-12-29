// swift-tools-version: 6.2
import Foundation
import PackageDescription

// The native apps for the Mac (decision 0174), the iPhone and the iPad (decision 0186): SwiftUI
// on the Rust client core, which is linked in as a static library through crates/scribant-bridge.
// `bridge.sh` builds that library first. The Mac's app is built here; the iPhone and iPad's is
// an Xcode project in apps/ios, for its extension's sake, that uses the `Workspace` library.
//
// The names here are neutral on purpose: the product's name is still to come (decision 0175),
// and is written in one place, Sources/Workspace/Shared/Product.swift.

// Sparkle, the updater (decision 0050), where `scripts/sparkle.sh` unpacks the version it pins:
// `build.sh` runs it. Only the `Updater` target and the app itself are built against it, so
// the tests need none.
let sparkle: String = {
    if let folder = ProcessInfo.processInfo.environment["SCRIBANT_SPARKLE"] { return folder }
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appending(path: "../..").standardizedFileURL
    let script = (try? String(contentsOf: root.appending(path: "scripts/sparkle.sh"), encoding: .utf8)) ?? ""
    let version = script.split(separator: "\n").first { $0.hasPrefix("SPARKLE_VERSION=") }?.dropFirst("SPARKLE_VERSION=".count) ?? ""
    return root.appending(path: "target/sparkle/\(version)").path
}()

let package = Package(
    name: "Workspace",
    defaultLocalization: "en",
    platforms: [.macOS(.v26), .iOS(.v26)],
    products: [
        // For the iPhone and iPad app (apps/ios), which is an Xcode project for its extension's
        // sake: the core's client, each app's model, the shared look, and the iOS screens.
        .library(name: "Workspace", targets: ["Workspace"]),
    ],
    targets: [
        // The library that defines the bridge's C functions, for each platform: `bridge.sh`
        // builds it.
        .binaryTarget(name: "ScribantBridge", path: "Frameworks/ScribantBridge.xcframework"),
        // The bridge's C functions, as Swift sees them.
        .target(
            name: "CBridge",
            dependencies: ["ScribantBridge"],
            linkerSettings: [
                .linkedLibrary("iconv"),
                .linkedFramework("Security"),
                .linkedFramework("CoreFoundation"),
            ]
        ),
        // Everything but the app's entry: the core's client, the shared look, and each app.
        .target(
            name: "Workspace",
            dependencies: ["CBridge"],
            swiftSettings: [.defaultIsolation(MainActor.self)]
        ),
        // What drives Sparkle for the app. The app finds the framework in its bundle.
        .target(
            name: "Updater",
            dependencies: ["Workspace"],
            swiftSettings: [.defaultIsolation(MainActor.self), .unsafeFlags(["-F", sparkle])],
            linkerSettings: [
                .unsafeFlags(["-F", sparkle, "-Xlinker", "-rpath", "-Xlinker", "@executable_path/../Frameworks"]),
                .linkedFramework("Sparkle"),
            ]
        ),
        .executableTarget(
            name: "WorkspaceApp",
            dependencies: ["Workspace", "Updater"],
            // `Updater` says in public that it is Sparkle's driver, so the app sees Sparkle too.
            swiftSettings: [.defaultIsolation(MainActor.self), .unsafeFlags(["-F", sparkle])]
        ),
        .testTarget(
            name: "WorkspaceTests",
            dependencies: ["Workspace"],
            swiftSettings: [.defaultIsolation(MainActor.self)]
        ),
    ]
)
