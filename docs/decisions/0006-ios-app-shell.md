# 0006: iOS app shell (Spike 1)

- **Date:** 2026-11-12
- **Status:** Decided
- **Spec sections:** 5.3, 5.10, 5.13, 9.2, 9.3

## Question

Can Tauri 2 carry a production iOS app? If not, the plan's fallback is a native Swift shell that hosts the same React UI in a WKWebView and calls the Rust core through UniFFI.

## Decision

**Spike 1 passed. iOS and iPadOS use Tauri 2, like the Mac app (spec 9.2).** The fallback is not needed. Some pieces need native code inside the Tauri app; the consequences below list them.

## Why

Every condition in the plan's test passed on both devices. The evidence is in `spikes/1-tauri-ios`. Devices: iPhone (iOS 27.2) and iPad Air 11-inch M2 (iPadOS 27.0). Versions: Tauri 2.12.5, tao 0.37.2, wry 0.57.2, `security-framework` 3.7.0, Xcode 27.1.

| Condition | iPhone | iPad |
| --- | --- | --- |
| A key is generated in the Secure Enclave through the Rust core | Pass. The key's attributes confirm the Secure Enclave holds it; the server accepts its signature at sign-in | Pass |
| A push arrives through a Notification Service Extension | Pass. A real APNs push, sent while the device was locked; the extension signed with the shared enclave key in 9 ms | Pass, 11 ms |
| The app reconnects cleanly after being suspended in the background | Pass. 296 s in the background; signed in again in 170 ms and resumed from its cursor with no gap | Pass. 319 s; 81 ms, no gap |
| A build passes TestFlight processing | Pass. Release build 0.1.0, with the extension, uploaded and processed | Same build |

## Consequences

- **Spec 9.2 stands.** One Tauri app, one Rust core and one React UI for macOS, iOS and iPadOS.
- **Some native code lives inside the Tauri app.** The product needs:
  - **A Tauri mobile plugin in Swift for push registration.** Tauri has no remote-push support. The spike's run-time patch of tao's app delegate (`PushBridge.m`) is not product quality (spike finding 2).
  - **The Notification Service Extension in Swift,** as a separate target that shares the device key and an App Group with the app (spec 5.10).
  - **Lifecycle observers of our own.** tao reports `Suspended` on resign-active but `Resumed` only on enter-foreground, so they are not a pair. The core must watch the UIKit pairs itself (spike finding 3, spec 5.13).
- **Device key access through `security-framework`, with narrow `unsafe`** ([decision 0005](0005-unsafe-for-platform-keys.md)). The key needs no user-presence check ([decision 0004](0004-device-key-unlock.md)).
- **The client core must back off properly and treat `EBADF` and `EHOSTUNREACH` as reasons to retry,** not as fatal errors. iOS invalidates sockets while an app is suspended, and refuses LAN connections while the Local Network permission is pending (spike findings 4 and 8).
- **The iOS project is generated.** `cargo tauri ios init` writes an XcodeGen `project.yml`. The extension target, entitlements and Info.plist keys go there. Build with `cargo tauri ios build`, not plain `xcodebuild`, and pass build settings through files, not the environment (spike finding 9).
- **Testing push needs real devices and APNs.** `simctl push` never runs a service extension. CI for iOS (Phase 3) needs a device, or must leave push to a manual release check.
- **Not covered by this spike:** navigation and keyboard handling in the iOS web view, which spec 9.2 lists among the risks. They are UI concerns for Phase 3, when the iOS app's feature UI is built.
- The spec needs no change beyond section 12's row and a note on spec 9.2's risk.
